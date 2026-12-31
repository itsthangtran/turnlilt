use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use turnlilt_core::audio::{
    CaptureInput, Consumer, EndCause, Gate, InputAccess, InputEvent, InputProblem,
};

use crate::Report;

pub(crate) const TICK: Duration = Duration::from_millis(100);

pub(crate) struct Opened {
    pub(crate) rate: u32,
    pub(crate) consumer: Consumer,
    pub(crate) gate: Gate,
}

pub(crate) trait Work: Send + 'static {
    fn check(&mut self) -> Option<Result<InputAccess, InputProblem>>;
    fn look(&mut self) -> Result<InputAccess, InputProblem>;
    fn probably_waits_for_the_user(&self) -> bool;
    fn open(&mut self) -> Result<Opened, InputProblem>;
    fn ended(&mut self) -> Option<EndCause>;
    fn away(&self) -> Option<EndCause> {
        None
    }
    fn tick(&self) -> Duration {
        TICK
    }
    fn silent_since(&self) -> Option<u64>;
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
        let _without_a_worker_the_callers_deadlines_apply = thread::Builder::new()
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
    OpenButEnded,
    Closing,
    Finished,
}

fn run(mut work: impl Work, mut report: Report, commands: &Receiver<Command>) {
    let mut state = State::New;
    let mut open_gate: Option<Gate> = None;
    let mut asked_for_access = false;
    let mut is_silent = false;
    let mut away = None;
    let mut tick_at_once = false;
    let mut open_after_check = false;
    loop {
        let waits = matches!(state, State::Checking | State::Open | State::Closing);
        let command = if waits {
            let tick = if tick_at_once {
                Duration::ZERO
            } else {
                work.tick()
            };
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
                open_after_check = matches!(state, State::New | State::Checking);
            }
            Ok(Command::Close) => match state {
                State::Checking | State::Open | State::OpenButEnded => state = State::Closing,
                State::New | State::Finished => {
                    state = State::Finished;
                    report(InputEvent::Closed { overloads: 0 });
                }
                State::Closing => {}
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => match state {
                State::New | State::Finished => return,
                State::Checking | State::Open | State::OpenButEnded => state = State::Closing,
                State::Closing => thread::sleep(TICK),
            },
        }
        if state == State::Checking {
            if let Some(result) = work.check() {
                state = State::New;
                report(InputEvent::Checked(result));
            } else if work.probably_waits_for_the_user() && !asked_for_access {
                asked_for_access = true;
                report(InputEvent::NeedsAccess);
            }
        }
        if state == State::New && open_after_check {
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
            state = State::OpenButEnded;
            if let Some(gate) = &open_gate {
                gate.close();
            }
            report(InputEvent::Ended(cause));
        }
        tick_at_once = state == State::Open && work.away() != away;
        if tick_at_once {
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
    use std::sync::mpsc::channel;

    use turnlilt_core::audio::audio_port;

    use super::*;

    pub(crate) fn events() -> (Report, Receiver<InputEvent>) {
        let (sender, receiver) = channel();
        (Box::new(move |event| drop(sender.send(event))), receiver)
    }

    pub(crate) const WAIT: Duration = Duration::from_secs(60);

    pub(crate) fn next(events: &Receiver<InputEvent>) -> String {
        let event = events.recv_timeout(WAIT);
        format!("{:?}", event.expect("an event"))
    }

    const LONGER_THAN_THIS_TEST_WAITS: Duration = Duration::from_secs(3_600);

    #[derive(Default)]
    struct LostAtOnce {
        looks: u32,
    }

    impl Work for LostAtOnce {
        fn check(&mut self) -> Option<Result<InputAccess, InputProblem>> {
            Some(Ok(InputAccess::Works))
        }
        fn look(&mut self) -> Result<InputAccess, InputProblem> {
            Ok(InputAccess::Works)
        }
        fn probably_waits_for_the_user(&self) -> bool {
            false
        }
        fn open(&mut self) -> Result<Opened, InputProblem> {
            let rate = 8_000;
            let (_, consumer, gate) = audio_port(rate).map_err(|_| InputProblem::Failed)?;
            Ok(Opened {
                rate,
                consumer,
                gate,
            })
        }
        fn ended(&mut self) -> Option<EndCause> {
            self.looks += 1;
            (self.looks == 2).then_some(EndCause::Stopped)
        }
        fn away(&self) -> Option<EndCause> {
            Some(EndCause::Stopped)
        }
        fn tick(&self) -> Duration {
            LONGER_THAN_THIS_TEST_WAITS
        }
        fn silent_since(&self) -> Option<u64> {
            None
        }
        fn close(&mut self) -> Option<u32> {
            Some(0)
        }
    }

    #[test]
    fn a_device_that_is_away_is_looked_at_again_without_a_pause() {
        let (report, received) = events();
        let mut input = Input::start(LostAtOnce::default(), report);
        input.check();
        input.open();
        assert_eq!(next(&received), "Checked(Ok(Works))");
        assert_eq!(next(&received), "Opened(8000)");
        assert_eq!(next(&received), "Away(Some(Stopped))");
        assert_eq!(next(&received), "Ended(Stopped)");
    }
}
