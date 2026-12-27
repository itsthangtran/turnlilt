//! The worker thread of an input. It runs calls that may block, one at a time and in order.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use turnlilt_core::audio::{
    CaptureInput, Consumer, EndCause, Gate, InputAccess, InputEvent, InputProblem,
};

use crate::Report;

/// How soon the worker notices what a listener has marked, or that the callbacks have ended.
pub(crate) const TICK: Duration = Duration::from_millis(100);

pub(crate) struct Opened {
    pub(crate) rate: u32,
    pub(crate) consumer: Consumer,
    pub(crate) gate: Gate,
}

/// What a device does on the worker thread. Every call may block.
pub(crate) trait Work: Send + 'static {
    /// `None` while the answer is unknown. Then it is called again on every tick.
    fn check(&mut self) -> Option<Result<InputAccess, InputProblem>>;
    /// A check that plays, taps and opens nothing.
    fn look(&mut self) -> Result<InputAccess, InputProblem>;
    /// Whether a check that has no answer yet probably waits for the user.
    fn needs_access(&self) -> bool;
    /// Leaves nothing behind when it fails.
    fn open(&mut self) -> Result<Opened, InputProblem>;
    /// Called on every tick while open, until it returns a cause.
    fn ended(&mut self) -> Option<EndCause>;
    /// Why the open device gives nothing for now, for [`InputEvent::Away`].
    fn away(&self) -> Option<EndCause> {
        None
    }
    /// How long to wait until the next tick.
    fn tick(&self) -> Duration {
        TICK
    }
    /// Since when the open device has delivered only zeros, for [`InputEvent::Silent`].
    fn silent_since(&self) -> Option<u64>;
    /// Returns the number of overloads once the device is released and no callback runs. Called
    /// again on every tick until then.
    fn close(&mut self) -> Option<u32>;
}

#[derive(Debug, Clone, Copy)]
enum Command {
    Check,
    Look,
    Open,
    Close,
}

pub(crate) struct Input {
    commands: Sender<Command>,
}

impl Input {
    pub(crate) fn start(work: impl Work, report: Report) -> Self {
        let (commands, receiver) = mpsc::channel();
        // Without a thread the receiver is gone, and no answer comes. The caller's deadlines apply.
        let _ = thread::Builder::new()
            .name("turnlilt-input".into())
            .spawn(move || run(work, report, &receiver));
        Self { commands }
    }
}

impl CaptureInput for Input {
    fn check(&mut self) {
        let _ = self.commands.send(Command::Check);
    }

    fn look(&mut self) {
        let _ = self.commands.send(Command::Look);
    }

    fn open(&mut self) {
        let _ = self.commands.send(Command::Open);
    }

    fn close(&mut self) {
        let _ = self.commands.send(Command::Close);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    New,
    Checking,
    Open,
    /// Open, and no more frames come.
    Ended,
    Closing,
    Finished,
}

fn run(mut work: impl Work, mut report: Report, commands: &Receiver<Command>) {
    let mut state = State::New;
    let mut open_gate: Option<Gate> = None;
    let mut asked_for_access = false;
    let mut is_silent = false;
    let mut away = None;
    let mut at_once = false;
    // An `open` that came during the check.
    let mut open_next = false;
    loop {
        let waits = matches!(state, State::Checking | State::Open | State::Closing);
        let command = if waits {
            let tick = if at_once { Duration::ZERO } else { work.tick() };
            commands.recv_timeout(tick)
        } else {
            commands.recv().map_err(RecvTimeoutError::from)
        };
        match command {
            Ok(Command::Check) => {
                if state == State::New {
                    state = State::Checking;
                }
            }
            Ok(Command::Look) => {
                if state == State::New {
                    report(InputEvent::Checked(work.look()));
                }
            }
            Ok(Command::Open) => {
                open_next = matches!(state, State::New | State::Checking);
            }
            Ok(Command::Close) => match state {
                State::Checking | State::Open | State::Ended => state = State::Closing,
                State::New | State::Finished => {
                    state = State::Finished;
                    report(InputEvent::Closed { overloads: 0 });
                }
                State::Closing => {}
            },
            Err(RecvTimeoutError::Timeout) => {}
            // The owner dropped the input. Close what is open, then end.
            Err(RecvTimeoutError::Disconnected) => match state {
                State::New | State::Finished => return,
                State::Checking | State::Open | State::Ended => state = State::Closing,
                State::Closing => thread::sleep(TICK),
            },
        }
        if state == State::Checking {
            if let Some(result) = work.check() {
                state = State::New;
                report(InputEvent::Checked(result));
            } else if work.needs_access() && !asked_for_access {
                asked_for_access = true;
                report(InputEvent::NeedsAccess);
            }
        }
        if state == State::New && open_next {
            let (next, event) = match work.open() {
                Ok(Opened {
                    rate,
                    consumer,
                    gate,
                }) => {
                    open_gate = Some(gate.clone());
                    let event = InputEvent::Opened {
                        rate,
                        consumer,
                        gate,
                    };
                    (State::Open, event)
                }
                Err(problem) => (State::Finished, InputEvent::NotOpened(problem)),
            };
            state = next;
            report(event);
        }
        if state == State::Open {
            let since = work.silent_since();
            if since.is_some() != is_silent {
                is_silent = since.is_some();
                report(InputEvent::Silent { since });
            }
        }
        if state == State::Open
            && let Some(cause) = work.ended()
        {
            state = State::Ended;
            // The frames that still come may have another rate or time.
            if let Some(gate) = &open_gate {
                gate.close();
            }
            report(InputEvent::Ended(cause));
        }
        at_once = state == State::Open && work.away() != away;
        if at_once {
            // The next look then releases the device, before more of its frames come.
            away = work.away();
            report(InputEvent::Away { cause: away });
        }
        if state == State::Closing
            && let Some(overloads) = work.close()
        {
            state = State::Finished;
            report(InputEvent::Closed { overloads });
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use turnlilt_core::audio::InputEvent;

    use crate::Report;

    /// A report that forwards events, and the end that receives them.
    pub(crate) fn events() -> (Report, Receiver<InputEvent>) {
        let (sender, receiver) = channel();
        (Box::new(move |event| drop(sender.send(event))), receiver)
    }

    /// Only a failure takes this long, also on a busy Mac.
    pub(crate) const WAIT: Duration = Duration::from_secs(60);

    /// The next event as text, because the parts of `Opened` do not compare.
    pub(crate) fn next(events: &Receiver<InputEvent>) -> String {
        let event = events.recv_timeout(WAIT);
        format!("{:?}", event.expect("an event"))
    }
}
