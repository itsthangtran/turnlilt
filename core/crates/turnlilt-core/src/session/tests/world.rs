//! Drives the real [`Coordinator`] one step at a time against the fake host, and checks every
//! property after each event.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use super::history::{History, InputSeen, SessionSeen};
use super::host::{self, Device, Host, RowState, Timer, Words};
use super::messages;
use super::properties::{Change, SAFETY, Violation, may_accept};
use crate::audio::EndCause;
use crate::session::*;

/// One thing that happens. A step that is not possible at that moment does nothing, so that any
/// step can be deleted from a list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Start(Inputs),
    /// Into the note of the newest recorded session.
    Resume(Inputs),
    ResumeMissingNote,
    Switch(SwitchKind, Inputs),
    /// A confirmation that names an older meeting.
    SwitchFromOlder,
    KeepRecording,
    /// Keep Recording for a switch that is over.
    KeepRecordingLate,
    Acknowledge,
    /// Of the state before the current one.
    AcknowledgeOlder,
    Stop,
    Sleep,
    Quit,

    /// The permission check answers.
    InputsChecked(bool),
    DestinationChecked(bool),
    /// The system opens the input or refuses. The coordinator learns it at `DeviceReplies`.
    Opens(Source, bool),
    Closes(Source),
    Ends(Source),
    /// The check reports, or the open input is silent or not any more.
    Access(Source, Access),
    Silent(Source, bool),
    Away(Source, bool),
    DeviceReplies(Source),
    Frame(Source),
    CommitBegins(Inputs),
    CommitEnds(bool),
    /// The store performs its next job, or fails to.
    StoreRuns(bool),
    StoreReplies,
    SpeechEnds(Words),

    /// The newest deadline of this kind passes.
    Deadline(Timer),
    /// The oldest deadline of any kind passes.
    OldestDeadline,
    /// An earlier reply arrives again, counted back from the last.
    Repeat(usize),
    /// Reports about an input and a store write that name another session.
    WrongGeneration(Source),
    UnknownOperation,
}

/// How the devices behave while [`World::settle`] waits for everything to end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Devices {
    Prompt,
    /// Everything answers, but only after its deadline.
    Late,
    /// No device and no permission prompt ever answers, and nothing more is committed.
    Silent,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Store {
    Works,
    /// Like a disk that hangs: it finishes nothing and answers nothing.
    Stuck,
}

/// How a run ends. The last thing is always Quit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ending {
    pub devices: Devices,
    pub store: Store,
    /// Whether everything ends and is stopped before Quit.
    pub stops_first: bool,
}

#[derive(Clone)]
pub struct World {
    coordinator: Coordinator,
    pub host: Host,
    pub history: History,
    replies: Vec<Event>,
    clock: Duration,
    /// Speech has always caught up, so it ends in the moment of the cutoff.
    pub caught_up: bool,
    pub reached: BTreeMap<&'static str, u64>,
    /// Checks only this property. The mutation script uses it.
    only: Option<&'static str>,
    pub violation: Option<Violation>,
    /// The `Debug` text of every event, its effects and the state after it, if wanted.
    pub log: Option<String>,
}

/// Every title begins with this word.
pub const PRIVATE: &str = "Private";

fn setup(title: &str, inputs: Inputs) -> MeetingSetup {
    MeetingSetup {
        title: format!("{PRIVATE} {title}").into(),
        inputs,
    }
}

impl World {
    pub fn new(only: Option<&'static str>) -> Self {
        let coordinator = Coordinator::new();
        Self {
            history: History::new(coordinator.state().clone()),
            coordinator,
            host: Host::default(),
            replies: Vec::new(),
            clock: Duration::ZERO,
            caught_up: false,
            reached: BTreeMap::new(),
            only,
            violation: None,
            log: None,
        }
    }

    pub fn run(only: Option<&'static str>, steps: &[Step]) -> Self {
        let mut world = Self::new(only);
        for step in steps {
            if world.violation.is_some() {
                break;
            }
            world.step(*step);
        }
        world
    }

    pub fn state(&self) -> &MeetingState {
        &self.history.state
    }

    /// Keeps the first violation of a property that is being checked.
    fn require(&mut self, property: &'static str, holds: bool, detail: impl FnOnce() -> String) {
        let checked = self.only.is_none_or(|only| only == property);
        if !holds && checked && self.violation.is_none() {
            self.violation = Some(Violation {
                property,
                detail: detail(),
            });
        }
    }

    /// Delivers one event to the coordinator.
    pub fn send(&mut self, event: Event) -> Vec<Effect> {
        self.clock += Duration::from_millis(10);
        self.host.gates.calls.clear();
        let now = SystemTime::UNIX_EPOCH + self.clock;
        let effects = self
            .coordinator
            .apply(event.clone(), now, &mut self.host.gates);
        self.host.accept(&effects);
        let before = self.history.clone();
        let timers = &self.host.timers;
        self.history
            .record(&event, now, &effects, &self.host.gates.calls, |operation| {
                let mut timers = timers.iter();
                let timer = timers.find(|(id, _)| *id == operation);
                timer.map_or(Timer::Drain, |(_, timer)| *timer)
            });
        self.history.messages = messages::after(&before, &self.history, &event);
        if let Some(log) = &mut self.log {
            let state = self.coordinator.state();
            log.push_str(&format!("{event:?} {effects:?} {state:?}\n"));
        }
        let change = Change {
            before: &before,
            after: &self.history,
            event: &event,
            effects: &effects,
            host: &self.host,
        };
        let broken = SAFETY
            .iter()
            .find(|(name, holds)| self.only.is_none_or(|only| only == *name) && !holds(&change));
        let broken = broken.map(|(name, _)| *name);
        super::reachability::count(&change, &mut self.reached);
        if let Some(property) = broken {
            self.require(property, false, || {
                format!("after {event:?}\neffects: {effects:#?}")
            });
        }
        let same = self.coordinator.state() == &self.history.state;
        self.require("EveryChangeIsPublished", same, || {
            format!("the state differs from the last published one after {event:?}")
        });
        if self.caught_up && effects.iter().any(|e| matches!(e, Effect::Drain { .. })) {
            self.step(Step::SpeechEnds(Words::All));
        }
        effects
    }

    /// Delivers a reply and remembers it, so that it can arrive twice.
    fn reply(&mut self, event: Event) -> bool {
        self.replies.push(event.clone());
        self.send(event);
        true
    }

    fn user(&mut self, event: Event) -> bool {
        self.send(event);
        true
    }

    /// Performs one step. Returns false if it is not possible now.
    pub fn step(&mut self, step: Step) -> bool {
        let generation = self.state().generation;
        match step {
            Step::Start(inputs) => self.user(Event::Start {
                setup: setup("start", inputs),
            }),
            Step::Resume(inputs) => {
                let recorded = |row: &&host::Row| matches!(row.state, RowState::Finished(_));
                let Some(row) = self.host.rows.iter().rev().find(recorded) else {
                    return false;
                };
                let note = row.saved.note;
                self.user(Event::Resume {
                    note,
                    setup: setup("resumed", inputs),
                })
            }
            Step::ResumeMissingNote => self.user(Event::Resume {
                note: NoteId([255; 16]),
                setup: setup("missing", Inputs::Both),
            }),
            Step::Switch(kind, inputs) => self.user(Event::Switch {
                from: generation,
                destination: Destination {
                    kind,
                    setup: setup(&format!("switch {}", self.replies.len()), inputs),
                },
            }),
            Step::SwitchFromOlder => {
                let Some(older) = generation.0.checked_sub(1) else {
                    return false;
                };
                self.user(Event::Switch {
                    from: Generation(older),
                    destination: Destination {
                        kind: SwitchKind::Meeting,
                        setup: setup("older", Inputs::Both),
                    },
                })
            }
            Step::KeepRecording => {
                let Some(switch) = self.state().switch.as_ref().map(|switch| switch.id) else {
                    return false;
                };
                self.user(Event::KeepRecording { switch })
            }
            Step::KeepRecordingLate => self.user(Event::KeepRecording {
                switch: OperationId(0),
            }),
            Step::Acknowledge => {
                let revision = self.state().revision;
                self.user(Event::Acknowledge { revision })
            }
            Step::AcknowledgeOlder => {
                let Some(revision) = self.state().revision.checked_sub(1) else {
                    return false;
                };
                self.user(Event::Acknowledge { revision })
            }
            Step::Stop => self.user(Event::Stop),
            Step::Sleep => self.user(Event::Sleep),
            Step::Quit => self.user(Event::Quit),

            Step::InputsChecked(allowed) => {
                let Some(operation) = self.host.input_checks.pop_front() else {
                    return false;
                };
                let source = Source::Microphone;
                let denied = Err(Blocker::PermissionDenied { source });
                let result = if allowed { Ok(()) } else { denied };
                self.reply(Event::InputsChecked { operation, result })
            }
            Step::DestinationChecked(ready) => {
                let Some(operation) = self.host.destination_checks.pop_front() else {
                    return false;
                };
                let result = if ready {
                    Ok(())
                } else {
                    Err(Blocker::PlaceMissing)
                };
                self.reply(Event::DestinationChecked { operation, result })
            }
            Step::Opens(source, opened) => self.host.open_ends(source, opened),
            Step::Closes(source) => self.host.close_ends(source),
            Step::Ends(source) => self.host.input_ends(source),
            Step::Access(source, access) => {
                let generation = self.state().generation;
                self.send(Event::Access {
                    generation,
                    source,
                    access,
                });
                true
            }
            Step::Silent(source, silent) => {
                let generation = self.state().generation;
                let since = silent.then_some(SystemTime::UNIX_EPOCH);
                self.send(Event::Silent {
                    generation,
                    source,
                    since,
                });
                true
            }
            Step::Away(source, away) => {
                let generation = self.state().generation;
                self.send(Event::InputAway {
                    generation,
                    source,
                    cause: away.then_some(EndCause::DeviceGone),
                });
                true
            }
            Step::DeviceReplies(source) => {
                let replies = self.host.device_replies.get_mut(&source);
                let Some(event) = replies.and_then(|replies| replies.pop_front()) else {
                    return false;
                };
                self.reply(event)
            }
            Step::Frame(source) => {
                let accepted = self.host.frame(source);
                if let Some(key) = accepted {
                    let allowed = may_accept(&self.history, key);
                    self.require("NoFrameAfterCutoff", allowed, || {
                        format!("a frame of {key:?} was accepted")
                    });
                }
                accepted.is_some()
            }
            Step::CommitBegins(inputs) => {
                let began = self.host.commit_begins(inputs);
                if began && self.host.commit_skipped_input {
                    self.reached.insert("NeverCommitSkipsAnInput", 1);
                }
                began
            }
            Step::CommitEnds(landed) => {
                let ended = self.host.commit_ends(landed);
                if self.host.only_late_commit {
                    self.reached.insert("NeverOnlyLateCommitIsKept", 1);
                }
                if self.host.late_commit_failed {
                    self.reached.insert("NeverLateCommitFails", 1);
                }
                ended
            }
            Step::StoreRuns(works) => self.host.store_runs(works),
            Step::StoreReplies => {
                let Some(event) = self.host.store_replies.pop_front() else {
                    return false;
                };
                self.reply(event)
            }
            Step::SpeechEnds(words) => {
                let Some(generation) = self.host.speech.pop_front() else {
                    return false;
                };
                self.host.hear_words(generation, words);
                self.reply(Event::SpeechEnded { generation })
            }

            Step::Deadline(kind) => {
                let newest = self
                    .host
                    .timers
                    .iter()
                    .rposition(|(_, timer)| *timer == kind);
                newest.is_some_and(|index| self.deadline(index))
            }
            Step::OldestDeadline => !self.host.timers.is_empty() && self.deadline(0),
            Step::Repeat(back) => {
                let index = self.replies.len().checked_sub(back + 1);
                let Some(event) = index.map(|index| self.replies[index].clone()) else {
                    return false;
                };
                self.user(event)
            }
            Step::WrongGeneration(source) => {
                for generation in [
                    Generation(generation.0.saturating_sub(1)),
                    Generation(generation.0 + 1),
                ] {
                    self.send(Event::InputEnded {
                        generation,
                        source,
                        cause: EndCause::Stopped,
                    });
                    self.send(Event::Access {
                        generation,
                        source,
                        access: Access::Unknown,
                    });
                    self.send(Event::Silent {
                        generation,
                        source,
                        since: Some(SystemTime::UNIX_EPOCH),
                    });
                    self.send(Event::InputAway {
                        generation,
                        source,
                        cause: Some(EndCause::DeviceGone),
                    });
                    self.send(Event::WriteFailed { generation });
                    self.send(Event::SpeechEnded { generation });
                    self.send(Event::Committed {
                        generation,
                        source,
                        through: 1000,
                    });
                }
                true
            }
            Step::UnknownOperation => {
                let operation = OperationId(u64::MAX);
                let result = Ok(());
                self.send(Event::OpenAnswered { operation, result });
                self.send(Event::Closed {
                    operation,
                    overloads: 7,
                });
                self.send(Event::Deadline { operation });
                let result = Ok(());
                self.send(Event::DestinationChecked { operation, result });
                self.send(Event::InputsChecked { operation, result });
                true
            }
        }
    }

    fn deadline(&mut self, index: usize) -> bool {
        // Keep it listed while the event is checked.
        let (operation, _) = self.host.timers[index];
        self.reply(Event::Deadline { operation });
        self.host.timers.retain(|(id, _)| *id != operation);
        true
    }

    /// Lets everything that is under way answer or time out, then checks that nothing hangs.
    pub fn settle(&mut self, ending: Ending) {
        let Ending {
            devices,
            store,
            stops_first,
        } = ending;
        if stops_first {
            self.finish(devices, store);
            self.check_ended(devices, Phase::Recording);
            self.step(Step::Stop);
            self.finish(devices, store);
            self.check_ended(devices, Phase::Idle);
        }
        self.step(Step::Quit);
        self.finish(devices, store);
        if store == Store::Works {
            self.check_ended(devices, Phase::Idle);
        }
        let quits = self.history.ready_to_quit == 1;
        self.require("QuitEnds", quits, || {
            format!("{ending:?}: the app never quits")
        });
    }

    fn finish(&mut self, devices: Devices, store: Store) {
        for _ in 0..100 {
            if self.violation.is_some() {
                return;
            }
            let mut moved = false;
            if devices != Devices::Prompt {
                while self.step(Step::OldestDeadline) {
                    moved = true;
                }
            }
            if devices != Devices::Silent {
                moved |= self.step(Step::InputsChecked(true));
                for source in Source::ALL {
                    moved |= self.step(Step::Opens(source, true));
                    moved |= self.step(Step::Closes(source));
                    while self.step(Step::DeviceReplies(source)) {
                        moved = true;
                    }
                }
                moved |= self.step(Step::CommitBegins(Inputs::Both));
                moved |= self.step(Step::SpeechEnds(Words::All));
            }
            if store == Store::Works {
                moved |= self.step(Step::CommitEnds(true));
                moved |= self.step(Step::StoreRuns(true));
                moved |= self.step(Step::StoreReplies);
            }
            moved |= self.step(Step::DestinationChecked(true));
            if !moved && store == Store::Stuck {
                // Everything else has answered, so only time still passes.
                moved = self.step(Step::OldestDeadline);
            }
            if !moved {
                return;
            }
        }
    }

    fn check_ended(&mut self, devices: Devices, allowed: Phase) {
        let state = self.state();
        let phase = state.phase;
        let ends = |phase, unwanted| phase != unwanted;
        let stuck = format!("{devices:?}: still {phase:?}");
        let switch = state.switch.clone();
        self.require("PreparingEnds", ends(phase, Phase::Preparing), || {
            stuck.clone()
        });
        self.require("StopTerminates", ends(phase, Phase::Stopping), || stuck);
        self.require("SwitchEnds", switch.is_none(), || {
            format!("{devices:?}: still pending: {switch:?}")
        });
        let live = |session: &SessionSeen| {
            phase == Phase::Recording && session.generation == self.state().generation
        };
        let over = |input: &InputSeen| {
            input.resolved() || (devices == Devices::Silent && input.in_doubt())
        };
        let mut sessions = self.history.sessions.iter();
        let closed = sessions.all(|session| live(session) || session.all(over));
        let really = |(key, device): (&(Generation, Source), &Device)| {
            *device == Device::Off
                || (phase == Phase::Recording && key.0 == self.state().generation)
        };
        let off = devices == Devices::Silent || self.host.devices.iter().all(really);
        self.require("InputsEventuallyClose", closed && off, || {
            format!("{devices:?}: an input was left open")
        });
        if phase == allowed && allowed == Phase::Idle {
            let clean = |row: &host::Row| matches!(row.state, RowState::Finished(_));
            let clean = self.host.rows.iter().all(clean);
            self.require("EmptyAttemptLeavesNothing", clean, || {
                format!("{devices:?}: an attempt that never recorded is still stored")
            });
        }
    }
}
