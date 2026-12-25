//! What a run has shown so far, rebuilt from the delivered events, the effects, the gate calls and
//! the published states only.

use super::host::{GateCall, Timer};
use crate::PanelEvent;
use crate::session::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    Start,
    Resume(NoteId),
    Switch(SwitchKind),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GateSeen {
    #[default]
    NeverOpened,
    Open,
    Closed,
}

/// One selected input of one session, as far as the coordinator was told.
#[derive(Clone, Default, Debug)]
pub struct InputSeen {
    pub asked: Option<OperationId>,
    pub open_deadline: bool,
    pub opened: Option<bool>,
    pub ended: bool,
    pub close: Option<OperationId>,
    pub close_deadline: bool,
    pub closed: bool,
    pub gate: GateSeen,
    pub committed: u64,
}

impl InputSeen {
    /// Requested, without an answer or a deadline.
    pub fn waiting(&self) -> bool {
        self.asked.is_some() && self.opened.is_none() && !self.open_deadline
    }

    /// Opened in time and not given back.
    pub fn usable(&self) -> bool {
        self.opened == Some(true) && !self.open_deadline && !self.ended && self.close.is_none()
    }

    /// A deadline passed and the system still has not answered.
    pub fn in_doubt(&self) -> bool {
        (self.open_deadline && self.opened.is_none()) || (self.close_deadline && !self.closed)
    }

    /// The coordinator knows that it is or may be open.
    pub fn held(&self) -> bool {
        (self.opened == Some(true) && !self.closed) || self.in_doubt()
    }

    /// Open or closing, and still within its deadline.
    pub fn in_use(&self) -> bool {
        self.held() && !self.in_doubt()
    }

    pub fn resolved(&self) -> bool {
        self.asked.is_none() || self.opened == Some(false) || self.closed
    }
}

#[derive(Clone, Debug)]
pub struct SessionSeen {
    pub generation: Generation,
    pub origin: Origin,
    pub setup: MeetingSetup,
    pub inputs: Vec<(Source, InputSeen)>,
    pub check: Option<OperationId>,
    pub checked: Option<bool>,
    pub prepare: Option<OperationId>,
    pub prepared: Option<Result<SavedSetup, Blocker>>,
    pub setup_deadline: bool,
    /// The user stopped it, the Mac slept or the app quit before it ended.
    pub stopped: bool,
    pub recorded: bool,
    pub write_failed: bool,
    pub drain: Option<OperationId>,
    /// The drain deadline passed before the final save began.
    pub drain_deadline: bool,
    /// The drain deadline passed.
    pub drain_over: bool,
    /// The last usable input ended by itself while recording.
    pub lost_last: bool,
    pub finalize: Option<OperationId>,
    pub finalized: Option<SaveResult>,
    pub ended: bool,
}

impl SessionSeen {
    pub fn input(&mut self, source: Source) -> Option<&mut InputSeen> {
        let mut inputs = self.inputs.iter_mut();
        inputs.find(|(s, _)| *s == source).map(|(_, input)| input)
    }

    pub fn all(&self, test: impl Fn(&InputSeen) -> bool + Copy) -> bool {
        self.inputs.iter().all(|(_, input)| test(input))
    }

    pub fn any(&self, test: impl Fn(&InputSeen) -> bool + Copy) -> bool {
        self.inputs.iter().any(|(_, input)| test(input))
    }

    pub fn saved(&self) -> Option<SavedSetup> {
        self.prepared.and_then(Result::ok)
    }

    pub fn switched(&self) -> bool {
        matches!(self.origin, Origin::Switch(_))
    }

    /// No further commit may begin.
    pub fn expired(&self) -> bool {
        self.write_failed || self.drain_deadline
    }

    pub fn blocked(&self) -> bool {
        self.checked == Some(false) || matches!(self.prepared, Some(Err(_))) || self.setup_deadline
    }
}

#[derive(Clone)]
pub struct History {
    pub state: MeetingState,
    pub sessions: Vec<SessionSeen>,
    pub destination: Option<Destination>,
    pub destination_check: Option<OperationId>,
    /// Stop, sleep or Quit was the last thing the user or the Mac did.
    pub stopped: bool,
    pub quit: bool,
    pub ready_to_quit: u32,
    pub panel: Option<String>,
}

impl History {
    pub fn new(state: MeetingState) -> Self {
        Self {
            state,
            sessions: Vec::new(),
            destination: None,
            destination_check: None,
            stopped: false,
            quit: false,
            ready_to_quit: 0,
            panel: None,
        }
    }

    pub fn newest(&self) -> Option<&SessionSeen> {
        self.sessions.last()
    }

    pub fn session(&mut self, generation: Generation) -> Option<&mut SessionSeen> {
        self.sessions
            .iter_mut()
            .find(|session| session.generation == generation)
    }

    pub fn any_input(&self, test: impl Fn(&InputSeen) -> bool + Copy) -> bool {
        self.sessions.iter().any(|session| session.any(test))
    }

    pub fn input_in_doubt(&self) -> bool {
        self.any_input(InputSeen::in_doubt)
    }

    /// Adds one event and everything it caused.
    pub fn record(
        &mut self,
        event: &Event,
        effects: &[Effect],
        calls: &[GateCall],
        timer: impl Fn(OperationId) -> Timer,
    ) {
        let phase = self.state.phase;
        self.delivered(event, phase);
        for effect in effects {
            if let Effect::Publish(state) = effect {
                self.published(event, state);
            }
        }
        for call in calls {
            let (GateCall::Open(key) | GateCall::Close(key)) = *call;
            if let Some(input) = self.session(key.0).and_then(|s| s.input(key.1)) {
                input.gate = match call {
                    GateCall::Open(_) => GateSeen::Open,
                    GateCall::Close(_) => GateSeen::Closed,
                };
            }
        }
        for effect in effects {
            self.requested(effect, &timer);
        }
        let phase = self.state.phase;
        if let Some(session) = self.sessions.last_mut() {
            session.recorded |= phase == Phase::Recording;
            session.ended |= phase == Phase::Idle;
        }
    }

    fn delivered(&mut self, event: &Event, phase: Phase) {
        match event {
            Event::Stop | Event::Sleep | Event::Quit => {
                self.stopped = true;
                self.quit |= *event == Event::Quit;
                if let Some(session) = self.sessions.last_mut() {
                    session.stopped |= !session.ended;
                    if *event == Event::Sleep && phase == Phase::Recording {
                        for (_, input) in &mut session.inputs {
                            input.ended |= input.usable();
                        }
                        session.lost_last = true;
                    }
                }
            }
            Event::Switch { destination, .. } if self.state.switch.is_none() => {
                self.destination = Some(destination.clone());
            }
            Event::InputEnded { generation, source } => {
                let recording = phase == Phase::Recording;
                if let Some(session) = self.session(*generation)
                    && let Some(input) = session.input(*source)
                    && input.usable()
                {
                    input.ended = true;
                    session.lost_last |= recording && !session.any(InputSeen::usable);
                }
            }
            Event::Committed {
                generation,
                source,
                through,
            } => {
                if let Some(input) = self.session(*generation).and_then(|s| s.input(*source)) {
                    input.committed = input.committed.max(*through);
                }
            }
            Event::WriteFailed { generation } => {
                if let Some(session) = self.session(*generation) {
                    session.write_failed |=
                        session.recorded && session.finalize.is_none() && !session.expired();
                }
            }
            Event::InputsChecked { operation, result } => self.each(|session| {
                if session.check == Some(*operation) && !session.setup_deadline && !session.ended {
                    session.checked.get_or_insert(result.is_ok());
                }
            }),
            Event::Prepared { operation, result } => self.each(|session| {
                if session.prepare == Some(*operation) {
                    session.prepared.get_or_insert(*result);
                }
            }),
            Event::Finalized {
                operation, result, ..
            } => self.each(|session| {
                if session.finalize == Some(*operation) {
                    session.finalized.get_or_insert(*result);
                }
            }),
            Event::OpenAnswered { operation, opened } => self.each(|session| {
                for (_, input) in &mut session.inputs {
                    if input.asked == Some(*operation) {
                        input.opened.get_or_insert(*opened);
                    }
                }
            }),
            Event::Closed { operation } => self.each(|session| {
                for (_, input) in &mut session.inputs {
                    input.closed |= input.close == Some(*operation);
                }
            }),
            Event::Deadline { operation } => self.each(|session| {
                session.setup_deadline |= session.check == Some(*operation)
                    && !session.ended
                    && !session.stopped
                    && session.checked != Some(false)
                    && session.prepared.is_none();
                session.drain_over |= session.drain == Some(*operation);
                session.drain_deadline |= session.drain == Some(*operation)
                    && session.finalize.is_none()
                    && !session.write_failed;
                for (_, input) in &mut session.inputs {
                    input.open_deadline |=
                        input.asked == Some(*operation) && input.opened.is_none();
                    input.close_deadline |= input.close == Some(*operation) && !input.closed;
                }
            }),
            Event::Start { .. }
            | Event::Resume { .. }
            | Event::Switch { .. }
            | Event::KeepRecording { .. }
            | Event::Acknowledge { .. }
            | Event::DestinationChecked { .. } => {}
        }
    }

    fn each(&mut self, change: impl FnMut(&mut SessionSeen)) {
        self.sessions.iter_mut().for_each(change);
    }

    fn published(&mut self, event: &Event, state: &MeetingState) {
        if state.generation > self.state.generation {
            let (origin, setup) = match event {
                Event::Start { setup } => (Origin::Start, Some(setup)),
                Event::Resume { note, setup } => (Origin::Resume(*note), Some(setup)),
                _ => {
                    let kind = self.destination.as_ref().map(|d| d.kind);
                    let kind = kind.unwrap_or(SwitchKind::Meeting);
                    let setup = self.destination.as_ref().map(|d| &d.setup);
                    (Origin::Switch(kind), setup)
                }
            };
            self.stopped &= self.quit || matches!(origin, Origin::Switch(_));
            let setup = setup.cloned().unwrap_or(MeetingSetup {
                title: String::new(),
                inputs: Inputs::Both,
            });
            let selected = Source::ALL.into_iter();
            self.sessions.push(SessionSeen {
                generation: state.generation,
                origin,
                inputs: selected
                    .filter(|source| setup.inputs.contains(*source))
                    .map(|source| (source, InputSeen::default()))
                    .collect(),
                setup,
                check: None,
                checked: None,
                prepare: None,
                prepared: None,
                setup_deadline: false,
                stopped: false,
                recorded: false,
                write_failed: false,
                drain: None,
                drain_deadline: false,
                drain_over: false,
                lost_last: false,
                finalize: None,
                finalized: None,
                ended: false,
            });
        }
        self.state = state.clone();
    }

    fn requested(&mut self, effect: &Effect, timer: &impl Fn(OperationId) -> Timer) {
        match effect {
            Effect::CheckInputs {
                operation,
                generation,
                ..
            } => {
                if let Some(session) = self.session(*generation) {
                    session.check = Some(*operation);
                }
            }
            Effect::Prepare {
                operation,
                generation,
                ..
            } => {
                if let Some(session) = self.session(*generation) {
                    session.prepare = Some(*operation);
                }
            }
            Effect::OpenInput {
                operation,
                generation,
                source,
            } => {
                if let Some(input) = self.session(*generation).and_then(|s| s.input(*source)) {
                    input.asked = Some(*operation);
                }
            }
            Effect::CloseInput {
                operation,
                generation,
                source,
            } => {
                if let Some(input) = self.session(*generation).and_then(|s| s.input(*source)) {
                    input.close = Some(*operation);
                }
            }
            Effect::Finalize {
                operation,
                generation,
                ..
            } => {
                if let Some(session) = self.session(*generation) {
                    session.finalize = Some(*operation);
                }
            }
            Effect::CheckDestination { operation, .. } => {
                self.destination_check = Some(*operation);
            }
            Effect::SetDeadline { operation, .. } => {
                if timer(*operation) == Timer::Drain
                    && let Some(session) = self.sessions.last_mut()
                {
                    session.drain = Some(*operation);
                }
            }
            Effect::Panel(event) => match event {
                PanelEvent::MeetingStarted { meeting }
                | PanelEvent::MeetingSwitched { to: meeting, .. } => {
                    self.panel = Some(meeting.clone());
                }
                PanelEvent::MeetingEnded { .. } => self.panel = None,
                _ => {}
            },
            Effect::ReadyToQuit => self.ready_to_quit += 1,
            Effect::Discard { .. }
            | Effect::RecordingStarted { .. }
            | Effect::InputLost { .. }
            | Effect::Drain { .. }
            | Effect::EndCommits { .. }
            | Effect::Publish(_) => {}
        }
    }
}
