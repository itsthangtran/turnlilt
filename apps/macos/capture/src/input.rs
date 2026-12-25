//! The worker thread of an input. It runs calls that may block, one at a time and in order.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use turnlilt_core::audio::{CaptureInput, Consumer, EndCause, Gate, InputEvent, InputProblem};

use crate::Report;

/// How soon the worker notices what a listener has marked, or that the callbacks have ended.
const TICK: Duration = Duration::from_millis(100);

pub(crate) struct Opened {
    pub(crate) rate: u32,
    pub(crate) consumer: Consumer,
    pub(crate) gate: Gate,
}

/// What a device does on the worker thread. Every call may block.
pub(crate) trait Work: Send + 'static {
    fn check(&mut self) -> Result<(), InputProblem>;
    /// Leaves nothing behind when it fails.
    fn open(&mut self) -> Result<Opened, InputProblem>;
    /// Called on every tick while open, until it returns a cause.
    fn ended(&mut self) -> Option<EndCause>;
    /// Returns the number of overloads once the device is released and no callback runs. Called
    /// again on every tick until then.
    fn close(&mut self) -> Option<u32>;
}

#[derive(Debug, Clone, Copy)]
enum Command {
    Check,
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
    Open,
    /// Open, and no more frames come.
    Ended,
    Closing,
    Finished,
}

fn run(mut work: impl Work, mut report: Report, commands: &Receiver<Command>) {
    let mut state = State::New;
    let mut open_gate: Option<Gate> = None;
    loop {
        let waits = matches!(state, State::Open | State::Closing);
        let command = if waits {
            commands.recv_timeout(TICK)
        } else {
            commands.recv().map_err(RecvTimeoutError::from)
        };
        match command {
            Ok(Command::Check) => {
                if state == State::New {
                    report(InputEvent::Checked(work.check()));
                }
            }
            Ok(Command::Open) => {
                if state == State::New {
                    let (next, event) = match work.open() {
                        Ok(Opened {
                            rate,
                            consumer,
                            gate,
                        }) => {
                            open_gate = Some(gate.clone());
                            (
                                State::Open,
                                InputEvent::Opened {
                                    rate,
                                    consumer,
                                    gate,
                                },
                            )
                        }
                        Err(problem) => (State::Finished, InputEvent::NotOpened(problem)),
                    };
                    state = next;
                    report(event);
                }
            }
            Ok(Command::Close) => match state {
                State::Open | State::Ended => state = State::Closing,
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
                State::Open | State::Ended => state = State::Closing,
                State::Closing => thread::sleep(TICK),
            },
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
