use std::mem;
use std::time::{Duration, SystemTime};

use super::types::*;
use crate::PanelEvent;
use crate::audio::{EndCause, InputProblem};

/// The one state machine that admits capture. See the [module](super) for how to drive it.
#[cfg_attr(test, derive(Clone))]
pub struct Coordinator {
    out: Outbox,
    /// The newest session, also after it ended.
    session: Option<Session>,
    last_generation: Generation,
    /// Inputs of older sessions that the system has not answered or closed yet.
    earlier: Vec<Input>,
    /// Setup writes of attempts that ended before the store answered.
    abandoned: Vec<OperationId>,
    switch: Option<Switch>,
    outcome: Option<Outcome>,
    /// May wait behind an input that may be open.
    problem: Option<Problem>,
    /// The revisions that first showed the current outcome and the current visible problem.
    outcome_since: u64,
    problem_since: u64,
    /// The session that the panel belongs to.
    panel: Option<Generation>,
    quit: Quit,
    state: MeetingState,
}

/// Effects in the order they must be performed.
#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
struct Outbox {
    effects: Vec<Effect>,
    last_operation: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quit {
    No,
    Asked,
    Reported,
}

#[cfg_attr(test, derive(Clone))]
struct Switch {
    id: OperationId,
    destination: Destination,
    step: SwitchStep,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SwitchStep {
    Checking(OperationId),
    Finishing,
    Rechecking(OperationId),
}

#[cfg_attr(test, derive(Clone))]
struct Session {
    generation: Generation,
    /// Set for the destination of a switch.
    switched: bool,
    note: NoteChoice,
    details: MeetingSetup,
    stage: Stage,
    setup: Setup,
    inputs: Vec<Input>,
    /// `None` until it records.
    capture: Option<Capture>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Preparing,
    /// Preparing, but it will not record. Waits for its open inputs to close.
    GivenUp(Blocker),
    Recording,
    Stopping,
    Ended,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Setup {
    Checking {
        check: OperationId,
    },
    /// The deadline that began with the check also bounds this write.
    Saving {
        check: OperationId,
        prepare: OperationId,
    },
    Saved(SavedSetup),
    /// The attempt ended before it recorded.
    Dropped,
}

#[cfg_attr(test, derive(Clone))]
struct Capture {
    saved: SavedSetup,
    started_at: SystemTime,
    /// False once a write failed, the drain deadline passed or the last input ended by itself.
    complete: bool,
    /// False once no further commit may begin.
    commits: bool,
    end: Option<CaptureEnd>,
}

#[cfg_attr(test, derive(Clone))]
struct CaptureEnd {
    at: SystemTime,
    reason: EndReason,
    drain: OperationId,
    drain_deadline_passed: bool,
    /// The deadline of the last words, while they may still come.
    speech: Option<OperationId>,
    finalize: Option<OperationId>,
}

#[cfg_attr(test, derive(Clone))]
struct Input {
    generation: Generation,
    source: Source,
    handle: Handle,
    /// Why the meeting has a gap here.
    gap: Option<InputState>,
    cause: Option<InputCause>,
    access: Option<Access>,
    silent_since: Option<SystemTime>,
    overloads: u32,
    /// Set when the gate closed, or at the start of recording for an input that is not open.
    cutoff: Option<u64>,
    committed: u64,
}

/// The native input. Each request is answered once, in time or late.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Handle {
    None,
    Opening(OperationId),
    /// The open deadline passed without an answer.
    Unanswered(OperationId),
    Failed,
    Open,
    Closing(OperationId),
    /// The close deadline passed without an answer.
    Unconfirmed(OperationId),
    Closed,
}

impl Handle {
    const fn in_use(self) -> bool {
        matches!(self, Self::Open | Self::Closing(_))
    }

    const fn may_be_open(self) -> bool {
        matches!(self, Self::Unanswered(_) | Self::Unconfirmed(_))
    }

    const fn resolved(self) -> bool {
        matches!(self, Self::None | Self::Failed | Self::Closed)
    }
}

impl Outbox {
    fn push(&mut self, effect: Effect) {
        self.effects.push(effect);
    }

    fn operation(&mut self) -> OperationId {
        self.last_operation += 1;
        OperationId(self.last_operation)
    }

    fn deadline(&mut self, operation: OperationId, after: Duration) {
        self.push(Effect::SetDeadline { operation, after });
    }
}

impl Input {
    fn open(&mut self, out: &mut Outbox) {
        let operation = out.operation();
        self.handle = Handle::Opening(operation);
        out.push(Effect::OpenInput {
            operation,
            generation: self.generation,
            source: self.source,
        });
        out.deadline(operation, OPEN_DEADLINE);
    }

    fn close(&mut self, out: &mut Outbox) {
        let operation = out.operation();
        self.handle = Handle::Closing(operation);
        out.push(Effect::CloseInput {
            operation,
            generation: self.generation,
            source: self.source,
        });
        out.deadline(operation, CLOSE_DEADLINE);
    }

    /// Closes the gate. A cutoff never moves.
    fn cut_off(&mut self, gates: &mut dyn Gates) {
        if self.cutoff.is_none() {
            self.cutoff = Some(gates.close(self.generation, self.source));
        }
    }

    fn state(&self) -> InputState {
        if self.handle.may_be_open() {
            return InputState::MayBeOpen;
        }
        self.gap.unwrap_or(match self.handle {
            Handle::None | Handle::Opening(_) => InputState::Waiting,
            Handle::Open => InputState::Open,
            _ => InputState::Closed,
        })
    }

    fn status(&self) -> InputStatus {
        InputStatus {
            source: self.source,
            state: self.state(),
            cause: self.cause,
            access: self.access,
            overloads: self.overloads,
        }
    }
}

impl Session {
    fn preparing(&self) -> bool {
        matches!(self.stage, Stage::Preparing | Stage::GivenUp(_))
    }

    /// Every input is closed or past its close deadline. An open without an answer does not hold
    /// up the user.
    fn settled(&self) -> bool {
        !self.inputs.iter().any(|input| input.handle.in_use())
    }

    fn close_open_inputs(&mut self, out: &mut Outbox) {
        for input in &mut self.inputs {
            if input.handle == Handle::Open {
                input.close(out);
            }
        }
    }

    fn cutoffs(&self) -> Vec<Cutoff> {
        let cutoff = |input: &Input| Cutoff {
            source: input.source,
            frames: input.cutoff.unwrap_or(0),
        };
        self.inputs.iter().map(cutoff).collect()
    }

    fn drained(&self) -> bool {
        let done = |input: &Input| input.cutoff == Some(input.committed);
        self.inputs.iter().all(done)
    }

    /// Speech may still answer, and the store may still take the answer.
    fn awaits_words(&self) -> bool {
        let end = self.capture.as_ref().and_then(|c| c.end.as_ref());
        self.commits() && end.is_some_and(|end| end.speech.is_some())
    }

    /// Leaves nothing in the store of an attempt that never recorded.
    fn drop_setup(&mut self, abandoned: &mut Vec<OperationId>, out: &mut Outbox) {
        match mem::replace(&mut self.setup, Setup::Dropped) {
            Setup::Saving { prepare, .. } => abandoned.push(prepare),
            Setup::Saved(saved) => out.push(Effect::Discard {
                session: saved.session,
            }),
            Setup::Checking { .. } | Setup::Dropped => {}
        }
    }

    /// Records with the inputs that opened.
    fn record(
        &mut self,
        saved: SavedSetup,
        now: SystemTime,
        gates: &mut dyn Gates,
        out: &mut Outbox,
    ) {
        self.stage = Stage::Recording;
        self.capture = Some(Capture {
            saved,
            started_at: now,
            complete: true,
            commits: true,
            end: None,
        });
        let mut missing = Vec::new();
        for input in &mut self.inputs {
            if input.handle == Handle::Open {
                gates.open(self.generation, input.source);
            } else {
                input.cutoff = Some(0);
                missing.push(input.source);
            }
        }
        out.push(Effect::RecordingStarted {
            generation: self.generation,
            session: saved.session,
            at: now,
            missing,
        });
    }

    /// The Stop cutoff: closes every gate, then asks every input to close.
    fn end_capture(
        &mut self,
        reason: EndReason,
        now: SystemTime,
        gates: &mut dyn Gates,
        out: &mut Outbox,
    ) {
        self.stage = Stage::Stopping;
        for input in &mut self.inputs {
            input.cut_off(gates);
        }
        self.close_open_inputs(out);
        let cutoffs = self.cutoffs();
        let Some(capture) = &mut self.capture else {
            return;
        };
        let (drain, speech) = (out.operation(), out.operation());
        capture.end = Some(CaptureEnd {
            at: now,
            reason,
            drain,
            drain_deadline_passed: false,
            speech: Some(speech),
            finalize: None,
        });
        out.deadline(drain, DRAIN_DEADLINE);
        if capture.commits {
            out.deadline(speech, reason.speech_deadline());
            out.push(Effect::Drain {
                generation: self.generation,
                session: capture.saved.session,
                cutoffs,
                ended_at: now,
                reason,
            });
        }
    }

    /// Gives up on whatever is not committed yet.
    fn end_commits(&mut self, out: &mut Outbox) {
        if let Some(capture) = &mut self.capture {
            capture.commits = false;
            capture.complete = false;
            out.push(Effect::EndCommits {
                generation: self.generation,
            });
        }
    }

    fn finalize_when_ready(&mut self, out: &mut Outbox) {
        let saved = self.drained() && !self.awaits_words();
        let ready = self.settled() && (saved || !self.commits());
        let cutoffs = ready.then(|| self.cutoffs());
        if let Some(capture) = &mut self.capture
            && let Some(end) = &mut capture.end
            && end.finalize.is_none()
            && let Some(cutoffs) = cutoffs
        {
            let operation = out.operation();
            end.finalize = Some(operation);
            out.push(Effect::Finalize {
                operation,
                generation: self.generation,
                session: capture.saved.session,
                complete: capture.complete,
                cutoffs,
                ended_at: end.at,
                reason: end.reason,
            });
        }
    }

    /// Commits may still begin, and nothing was finalized.
    fn commits(&self) -> bool {
        self.capture.as_ref().is_some_and(|capture| {
            let finalizing = |end: &CaptureEnd| end.finalize.is_some();
            capture.commits && !capture.end.as_ref().is_some_and(finalizing)
        })
    }
}

impl Default for Coordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl Coordinator {
    pub fn new() -> Self {
        Self {
            out: Outbox::default(),
            session: None,
            last_generation: Generation(0),
            earlier: Vec::new(),
            abandoned: Vec::new(),
            switch: None,
            outcome: None,
            problem: None,
            outcome_since: 0,
            problem_since: 0,
            panel: None,
            quit: Quit::No,
            state: MeetingState {
                revision: 0,
                generation: Generation(0),
                phase: Phase::Idle,
                meeting: None,
                inputs: Vec::new(),
                indicator: false,
                can_start: true,
                silent_since: None,
                problem: None,
                outcome: None,
                switch: None,
            },
        }
    }

    /// The state after the last event.
    pub fn state(&self) -> &MeetingState {
        &self.state
    }

    /// Applies one event and returns what to do, in order. `now` is only recorded, never compared.
    #[must_use = "the effects must be performed"]
    pub fn apply(&mut self, event: Event, now: SystemTime, gates: &mut dyn Gates) -> Vec<Effect> {
        match event {
            Event::Start { setup } => self.start(NoteChoice::New, setup),
            Event::Resume { note, setup } => self.start(NoteChoice::Existing(note), setup),
            Event::Stop => self.stop(EndReason::Stopped, now, gates),
            Event::Switch { from, destination } => self.request_switch(from, destination),
            Event::KeepRecording { switch } => {
                let checking = |pending: &mut Switch| {
                    pending.id == switch && matches!(pending.step, SwitchStep::Checking(_))
                };
                self.switch.take_if(checking);
            }
            Event::Acknowledge { revision } => self.acknowledge(revision),
            Event::Sleep => {
                // Cancelled as by Stop, not dropped because the meeting ended by a fault.
                self.switch = None;
                for source in Source::ALL {
                    self.lose_input(
                        self.last_generation,
                        source,
                        None,
                        EndReason::Slept,
                        now,
                        gates,
                    );
                }
                self.stop(EndReason::Slept, now, gates);
            }
            Event::Quit => {
                if self.quit == Quit::No {
                    self.quit = Quit::Asked;
                }
                self.stop(EndReason::Quit, now, gates);
            }
            Event::InputsChecked { operation, result } => self.inputs_checked(operation, result),
            Event::Prepared { operation, result } => self.prepared(operation, result),
            Event::OpenAnswered { operation, result } => self.open_answered(operation, result),
            Event::Closed {
                operation,
                overloads,
            } => {
                let waiting = [Handle::Closing(operation), Handle::Unconfirmed(operation)];
                if let Some(input) = self.input(waiting) {
                    input.handle = Handle::Closed;
                    input.overloads = overloads;
                }
            }
            Event::Access {
                generation,
                source,
                access,
            } => {
                if let Some(input) = self.input_of(generation, source) {
                    input.access = Some(access);
                }
            }
            Event::Silent {
                generation,
                source,
                since,
            } => {
                if let Some(input) = self.input_of(generation, source) {
                    input.silent_since = since;
                }
            }
            Event::InputAway {
                generation,
                source,
                cause,
            } => {
                if let Some(input) = self.input_of(generation, source)
                    && input.handle == Handle::Open
                {
                    input.gap = cause.map(|_| InputState::Lost);
                    input.cause = cause.map(InputCause::Ended);
                }
            }
            Event::InputEnded {
                generation,
                source,
                cause,
            } => {
                let reason = EndReason::InputsLost;
                self.lose_input(generation, source, Some(cause), reason, now, gates);
            }
            Event::Committed {
                generation,
                source,
                through,
            } => {
                if let Some(session) = self.current(generation)
                    && let Some(input) = session.inputs.iter_mut().find(|i| i.source == source)
                {
                    input.committed = input.committed.max(through);
                }
            }
            Event::SpeechEnded { generation } => {
                if let Some(end) = self.capture_end(generation) {
                    end.speech = None;
                }
            }
            Event::WriteFailed { generation } => self.write_failed(generation, now, gates),
            Event::Finalized {
                operation,
                result,
                length,
                audio,
                missing,
            } => self.finalized(operation, result, length, audio, missing),
            Event::DestinationChecked { operation, result } => {
                self.destination_checked(operation, result, now, gates);
            }
            Event::Deadline { operation } => self.deadline(operation, now, gates),
        }
        self.advance(now, gates);
        self.publish();
        mem::take(&mut self.out.effects)
    }

    // User actions

    fn can_start(&self) -> bool {
        self.quit == Quit::No
            && self.switch.is_none()
            && !self.active()
            && self.possibly_open().is_none()
    }

    fn start(&mut self, note: NoteChoice, setup: MeetingSetup) {
        if self.can_start() {
            self.outcome = None;
            self.begin(note, setup, false);
        }
    }

    fn begin(&mut self, note: NoteChoice, details: MeetingSetup, switched: bool) {
        self.last_generation.0 += 1;
        let generation = self.last_generation;
        self.problem = None;
        if let Some(ended) = self.session.take() {
            self.earlier.extend(ended.inputs);
        }
        self.earlier.retain(|input| !input.handle.resolved());

        let meeting = generation.to_string();
        let panel = match self.panel.take() {
            Some(from) if switched => PanelEvent::MeetingSwitched {
                from: from.to_string(),
                to: meeting,
            },
            before => {
                self.end_panel(before);
                PanelEvent::MeetingStarted { meeting }
            }
        };
        self.out.push(Effect::Panel(panel));
        self.panel = Some(generation);

        let check = self.out.operation();
        self.out.push(Effect::CheckInputs {
            operation: check,
            generation,
            inputs: details.inputs,
        });
        self.out.deadline(check, SETUP_DEADLINE);
        let input = |source| Input {
            generation,
            source,
            handle: Handle::None,
            gap: None,
            cause: None,
            access: None,
            silent_since: None,
            overloads: 0,
            cutoff: None,
            committed: 0,
        };
        let selected = Source::ALL.into_iter();
        let selected = selected.filter(|source| details.inputs.contains(*source));
        self.session = Some(Session {
            generation,
            switched,
            note,
            inputs: selected.map(input).collect(),
            details,
            stage: Stage::Preparing,
            setup: Setup::Checking { check },
            capture: None,
        });
    }

    /// Also cancels whatever waits to start.
    fn stop(&mut self, reason: EndReason, now: SystemTime, gates: &mut dyn Gates) {
        self.switch = None;
        let Some(session) = &mut self.session else {
            return;
        };
        if session.stage == Stage::Recording {
            session.end_capture(reason, now, gates, &mut self.out);
        } else if session.preparing() {
            session.stage = Stage::Stopping;
            session.close_open_inputs(&mut self.out);
            session.drop_setup(&mut self.abandoned, &mut self.out);
        }
    }

    fn request_switch(&mut self, from: Generation, destination: Destination) {
        let recording = self
            .current(from)
            .is_some_and(|session| session.stage == Stage::Recording);
        if !recording || self.switch.is_some() {
            return;
        }
        self.problem = None;
        let id = self.check_destination(&destination);
        self.switch = Some(Switch {
            id,
            destination,
            step: SwitchStep::Checking(id),
        });
    }

    fn acknowledge(&mut self, revision: u64) {
        if self.outcome_since <= revision {
            self.outcome = None;
        }
        // A message that waits behind an open input has not been seen.
        if self.problem_since <= revision && self.problem == self.state.problem {
            self.problem = None;
        }
    }

    // Preparing

    fn inputs_checked(&mut self, operation: OperationId, result: Result<(), Blocker>) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.setup != (Setup::Checking { check: operation }) {
            return;
        }
        if let Err(blocker) = result {
            return self.not_started(blocker);
        }
        let prepare = self.out.operation();
        session.setup = Setup::Saving {
            check: operation,
            prepare,
        };
        self.out.push(Effect::Prepare {
            operation: prepare,
            generation: session.generation,
            note: session.note,
            switched: session.switched,
            setup: session.details.clone(),
        });
    }

    fn prepared(&mut self, operation: OperationId, result: Result<SavedSetup, Blocker>) {
        if let Some(index) = self.abandoned.iter().position(|id| *id == operation) {
            self.abandoned.swap_remove(index);
            if let Ok(saved) = result {
                self.out.push(Effect::Discard {
                    session: saved.session,
                });
            }
            return;
        }
        if let Some(session) = &mut self.session
            && matches!(session.setup, Setup::Saving { prepare, .. } if prepare == operation)
        {
            match result {
                Ok(saved) => session.setup = Setup::Saved(saved),
                Err(blocker) => {
                    session.setup = Setup::Dropped;
                    self.not_started(blocker);
                }
            }
        }
    }

    fn open_answered(&mut self, operation: OperationId, result: Result<(), InputProblem>) {
        let preparing = self
            .session
            .as_ref()
            .filter(|session| session.stage == Stage::Preparing)
            .map(|session| session.generation);
        let waiting = [Handle::Opening(operation), Handle::Unanswered(operation)];
        let inputs = self.session.iter_mut().flat_map(|s| &mut s.inputs);
        let mut inputs = inputs.chain(&mut self.earlier);
        let Some(input) = inputs.find(|input| waiting.contains(&input.handle)) else {
            return;
        };
        if let Err(problem) = result {
            input.handle = Handle::Failed;
            input.cause = Some(InputCause::NotOpened(problem));
            input.gap = Some(InputState::Missing);
        } else if input.handle == waiting[0] && preparing == Some(input.generation) {
            input.handle = Handle::Open;
        } else {
            // Late or unwanted. It is only ever closed.
            input.close(&mut self.out);
        }
    }

    /// Ends an attempt that never recorded. Its inputs are settled.
    fn not_started(&mut self, blocker: Blocker) {
        let Some(session) = &mut self.session else {
            return;
        };
        session.stage = Stage::Ended;
        session.drop_setup(&mut self.abandoned, &mut self.out);
        self.problem = Some(if session.switched {
            Problem::NextNotStarted {
                title: session.details.title.clone(),
                blocker,
            }
        } else {
            Problem::NotStarted { blocker }
        });
    }

    // Recording and saving

    fn lose_input(
        &mut self,
        generation: Generation,
        source: Source,
        cause: Option<EndCause>,
        reason: EndReason,
        now: SystemTime,
        gates: &mut dyn Gates,
    ) {
        let Some(session) = self.session.as_mut().filter(|s| s.generation == generation) else {
            return;
        };
        let open = |input: &&mut Input| input.source == source && input.handle == Handle::Open;
        let Some(input) = session.inputs.iter_mut().find(open) else {
            return;
        };
        input.cause = cause.map(InputCause::Ended);
        if session.stage != Stage::Recording {
            input.gap = Some(InputState::Missing);
            input.close(&mut self.out);
            return;
        }
        input.gap = Some(InputState::Lost);
        input.cut_off(gates);
        input.close(&mut self.out);
        let frames = input.cutoff.unwrap_or(0);
        if let Some(capture) = &mut session.capture {
            self.out.push(Effect::InputLost {
                generation,
                session: capture.saved.session,
                cutoff: Cutoff { source, frames },
            });
            if session.inputs.iter().any(|i| i.handle == Handle::Open) {
                return;
            }
            capture.complete = false;
        }
        session.end_capture(reason, now, gates, &mut self.out);
        self.drop_unready_switch();
    }

    fn write_failed(&mut self, generation: Generation, now: SystemTime, gates: &mut dyn Gates) {
        let Some(session) = self.session.as_mut().filter(|s| s.generation == generation) else {
            return;
        };
        if !session.commits() {
            return;
        }
        session.end_commits(&mut self.out);
        if session.stage == Stage::Recording {
            session.end_capture(EndReason::WriteFailed, now, gates, &mut self.out);
            self.drop_unready_switch();
        }
    }

    fn finalized(
        &mut self,
        operation: OperationId,
        result: SaveResult,
        length: Duration,
        audio: KeptAudio,
        missing: Vec<MissingAudio>,
    ) {
        let Some(session) = &mut self.session else {
            return;
        };
        let Some(capture) = &session.capture else {
            return;
        };
        let expected = capture.end.as_ref().and_then(|end| end.finalize);
        if session.stage != Stage::Stopping || expected != Some(operation) {
            return;
        }
        session.stage = Stage::Ended;
        self.outcome = Some(Outcome {
            generation: session.generation,
            saved: capture.saved,
            title: session.details.title.clone(),
            kind: match result {
                SaveResult::Complete => OutcomeKind::Saved,
                SaveResult::WordsMissing => OutcomeKind::WordsMissing,
                SaveResult::NothingTranscribed => OutcomeKind::NothingTranscribed,
                SaveResult::Partial => OutcomeKind::Incomplete,
                SaveResult::Nothing => OutcomeKind::NotSaved,
            },
            length,
            audio,
            missing,
            inputs: session.inputs.iter().map(Input::status).collect(),
        });
        let Some(mut switch) = self.switch.take() else {
            return;
        };
        if let Some(source) = self.possibly_open() {
            self.next_not_started(switch.destination, Blocker::InputMayBeOpen { source });
        } else if matches!(result, SaveResult::Partial | SaveResult::Nothing) {
            // Something is wrong with the capture or the store. Late speech is not such a sign.
            self.next_not_started(switch.destination, Blocker::PreviousNotSaved);
        } else {
            switch.step = SwitchStep::Rechecking(self.check_destination(&switch.destination));
            self.switch = Some(switch);
        }
    }

    // Switching

    fn check_destination(&mut self, destination: &Destination) -> OperationId {
        let operation = self.out.operation();
        self.out.push(Effect::CheckDestination {
            operation,
            destination: destination.clone(),
        });
        self.out.deadline(operation, SWITCH_CHECK_DEADLINE);
        operation
    }

    fn destination_checked(
        &mut self,
        operation: OperationId,
        result: Result<(), Blocker>,
        now: SystemTime,
        gates: &mut dyn Gates,
    ) {
        let asked = |switch: &mut Switch| match switch.step {
            SwitchStep::Checking(check) | SwitchStep::Rechecking(check) => check == operation,
            SwitchStep::Finishing => false,
        };
        let Some(mut switch) = self.switch.take_if(asked) else {
            return;
        };
        let result = result.and_then(|()| match self.possibly_open() {
            Some(source) => Err(Blocker::InputMayBeOpen { source }),
            None => Ok(()),
        });
        let rechecked = matches!(switch.step, SwitchStep::Rechecking(_));
        match result {
            Ok(()) if rechecked => {
                let note = match switch.destination.kind {
                    SwitchKind::Meeting => NoteChoice::New,
                    SwitchKind::Folder => self.current_note(),
                };
                self.begin(note, switch.destination.setup, true);
            }
            Ok(()) => {
                switch.step = SwitchStep::Finishing;
                self.switch = Some(switch);
                if let Some(session) = &mut self.session {
                    session.end_capture(EndReason::Switched, now, gates, &mut self.out);
                }
            }
            Err(blocker) if rechecked => self.next_not_started(switch.destination, blocker),
            Err(blocker) => {
                self.problem = Some(Problem::SwitchBlocked {
                    title: switch.destination.setup.title,
                    blocker,
                });
            }
        }
    }

    fn current_note(&self) -> NoteChoice {
        let capture = self.session.as_ref().and_then(|s| s.capture.as_ref());
        capture.map_or(NoteChoice::New, |c| NoteChoice::Existing(c.saved.note))
    }

    /// The meeting ended without the user while the destination was still being checked, or before
    /// the user acknowledged that it was refused.
    fn drop_unready_switch(&mut self) {
        if let Some(switch) = self.switch.take() {
            self.next_not_started(switch.destination, Blocker::PreviousNotSaved);
        } else if let Some(Problem::SwitchBlocked { title, blocker }) = self.problem.take() {
            self.problem = Some(Problem::NextNotStarted { title, blocker });
        }
    }

    fn next_not_started(&mut self, destination: Destination, blocker: Blocker) {
        self.problem = Some(Problem::NextNotStarted {
            title: destination.setup.title,
            blocker,
        });
    }

    // Steps that follow by themselves

    fn deadline(&mut self, operation: OperationId, now: SystemTime, gates: &mut dyn Gates) {
        if let Some(input) = self.input([Handle::Opening(operation), Handle::Closing(operation)]) {
            if input.handle == Handle::Opening(operation) {
                input.handle = Handle::Unanswered(operation);
                input.gap = Some(InputState::Missing);
            } else {
                input.handle = Handle::Unconfirmed(operation);
            }
            return;
        }
        // Does nothing unless this was a check.
        self.destination_checked(operation, Err(Blocker::CheckTimedOut), now, gates);
        let Some(session) = &mut self.session else {
            return;
        };
        match session.setup {
            Setup::Checking { check } if check == operation => {
                return self.not_started(Blocker::CheckTimedOut);
            }
            Setup::Saving { check, .. } if check == operation => {
                return self.not_started(Blocker::SetupNotSaved);
            }
            _ => {}
        }
        // What is committed already stays complete, while the last words are still to come.
        let late = session.commits() && !session.drained();
        if let Some(capture) = &mut session.capture
            && let Some(end) = &mut capture.end
        {
            if end.speech.take_if(|speech| *speech == operation).is_some() {
                let generation = session.generation;
                self.out.push(Effect::EndWords { generation });
            }
            if end.drain == operation {
                end.drain_deadline_passed = true;
                if late {
                    session.end_commits(&mut self.out);
                }
            }
        }
    }

    /// Takes the next step once nothing holds it up.
    fn advance(&mut self, now: SystemTime, gates: &mut dyn Gates) {
        match self.session.as_ref().map(|session| session.stage) {
            Some(Stage::Preparing | Stage::GivenUp(_)) => self.advance_preparation(now, gates),
            Some(Stage::Stopping) => {
                if let Some(session) = &mut self.session {
                    if session.capture.is_some() {
                        session.finalize_when_ready(&mut self.out);
                    } else if session.settled() {
                        session.stage = Stage::Ended;
                    }
                }
            }
            Some(Stage::Recording | Stage::Ended) | None => {}
        }
        if !self.panel_is_needed() {
            let shown = self.panel.take();
            self.end_panel(shown);
        }
        if self.quit == Quit::Asked && self.may_exit() {
            self.quit = Quit::Reported;
            self.out.push(Effect::ReadyToQuit);
        }
    }

    fn advance_preparation(&mut self, now: SystemTime, gates: &mut dyn Gates) {
        let possibly_open = self.possibly_open();
        let Some(session) = &mut self.session else {
            return;
        };
        let requested = session.inputs.iter().any(|i| i.handle != Handle::None);
        if !requested {
            if let Some(source) = possibly_open {
                self.not_started(Blocker::InputMayBeOpen { source });
            } else if matches!(session.setup, Setup::Saved(_))
                && self.earlier.iter().all(|input| input.handle.resolved())
            {
                for input in &mut session.inputs {
                    input.open(&mut self.out);
                }
            }
            return;
        }
        if session.stage == Stage::Preparing {
            let waits = |i: &Input| matches!(i.handle, Handle::Opening(_));
            let open = |i: &Input| i.handle == Handle::Open;
            let gone = session.inputs.iter().find(|i| !waits(i) && !open(i));
            let remaining = session.inputs.iter().any(|i| waits(i) || open(i));
            if let Some(gone) = gone
                && (session.switched || !remaining)
            {
                let problem = match gone.cause {
                    Some(InputCause::NotOpened(problem)) => problem,
                    _ => InputProblem::Failed,
                };
                session.stage = Stage::GivenUp(Blocker::new(problem, gone.source));
                session.close_open_inputs(&mut self.out);
            } else if !session.inputs.iter().any(waits)
                && let Setup::Saved(saved) = session.setup
            {
                session.record(saved, now, gates, &mut self.out);
                self.outcome = None;
            }
        }
        if let Stage::GivenUp(blocker) = session.stage
            && session.settled()
        {
            self.not_started(blocker);
        }
    }

    /// The close, drain and speech limits are met or have passed.
    fn may_exit(&self) -> bool {
        let Some(session) = &self.session else {
            return true;
        };
        let end = session.capture.as_ref().and_then(|c| c.end.as_ref());
        let overdue = end.is_some_and(|e| e.drain_deadline_passed) && !session.awaits_words();
        let saved = session.stage == Stage::Ended || overdue;
        saved && !self.inputs().any(|input| input.handle.in_use())
    }

    // Lookups

    /// Something prepares, records or stops.
    fn active(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.stage != Stage::Ended)
    }

    fn current(&mut self, generation: Generation) -> Option<&mut Session> {
        self.session
            .as_mut()
            .filter(|session| session.generation == generation)
    }

    fn input_of(&mut self, generation: Generation, source: Source) -> Option<&mut Input> {
        let session = self.current(generation)?;
        session.inputs.iter_mut().find(|i| i.source == source)
    }

    fn capture_end(&mut self, generation: Generation) -> Option<&mut CaptureEnd> {
        let session = self.current(generation)?;
        session.capture.as_mut()?.end.as_mut()
    }

    /// The inputs of every session, older ones first.
    fn inputs(&self) -> impl Iterator<Item = &Input> {
        let newest = self.session.iter().flat_map(|session| &session.inputs);
        self.earlier.iter().chain(newest)
    }

    fn input(&mut self, handles: [Handle; 2]) -> Option<&mut Input> {
        let newest = self.session.iter_mut().flat_map(|s| &mut s.inputs);
        let mut inputs = newest.chain(&mut self.earlier);
        inputs.find(|input| handles.contains(&input.handle))
    }

    fn possibly_open(&self) -> Option<Source> {
        self.inputs()
            .find(|input| input.handle.may_be_open())
            .map(|input| input.source)
    }

    // What clients see

    /// The panel stays with its meeting until the outcome is acknowledged. A Start that never
    /// recorded leaves it at once. A switch leaves it to say that the next meeting did not start.
    fn panel_is_needed(&self) -> bool {
        self.active()
            || self.switch.is_some()
            || self.outcome.is_some()
            || matches!(self.problem, Some(Problem::NextNotStarted { .. }))
    }

    fn end_panel(&mut self, shown: Option<Generation>) {
        if let Some(generation) = shown {
            self.out.push(Effect::Panel(PanelEvent::MeetingEnded {
                meeting: generation.to_string(),
            }));
        }
    }

    fn publish(&mut self) {
        let mut state = MeetingState {
            revision: self.state.revision,
            generation: self.last_generation,
            phase: Phase::Idle,
            meeting: None,
            inputs: Vec::new(),
            indicator: self
                .inputs()
                .any(|input| input.handle.in_use() || input.handle.may_be_open()),
            can_start: self.can_start(),
            silent_since: None,
            problem: self.visible_problem(),
            outcome: self.outcome.clone(),
            switch: self.switch.as_ref().map(|switch| PendingSwitch {
                id: switch.id,
                kind: switch.destination.kind,
                title: switch.destination.setup.title.clone(),
                phase: match switch.step {
                    SwitchStep::Checking(_) => SwitchPhase::Checking,
                    SwitchStep::Finishing => SwitchPhase::Finishing,
                    SwitchStep::Rechecking(_) => SwitchPhase::Rechecking,
                },
            }),
        };
        if let Some(session) = self.session.as_ref().filter(|_| self.active()) {
            state.phase = match session.stage {
                Stage::Recording => Phase::Recording,
                Stage::Stopping => Phase::Stopping,
                _ => Phase::Preparing,
            };
            state.meeting = Some(Meeting {
                title: session.details.title.clone(),
                saved: match session.setup {
                    Setup::Saved(saved) => Some(saved),
                    _ => None,
                },
                started_at: session.capture.as_ref().map(|capture| capture.started_at),
            });
            state.inputs = session.inputs.iter().map(Input::status).collect();
            let mut open = session.inputs.iter().filter(|i| i.handle == Handle::Open);
            state.silent_since = open.find_map(|input| input.silent_since);
        }
        if state != self.state {
            state.revision += 1;
            if state.outcome != self.state.outcome {
                self.outcome_since = state.revision;
            }
            if state.problem != self.state.problem {
                self.problem_since = state.revision;
            }
            self.out.push(Effect::Publish(Box::new(state.clone())));
            self.state = state;
        }
    }

    fn visible_problem(&self) -> Option<Problem> {
        if let Some(source) = self.possibly_open() {
            return Some(Problem::InputMayBeOpen { source });
        }
        let recording = self
            .session
            .as_ref()
            .filter(|session| session.stage == Stage::Recording);
        // A refused switch says that the meeting still records.
        let over = |problem: &&Problem| {
            matches!(problem, Problem::SwitchBlocked { .. }) && recording.is_none()
        };
        if let Some(problem) = self.problem.as_ref().filter(|p| !over(p)) {
            return Some(problem.clone());
        }
        let mut inputs = recording.iter().flat_map(|session| &session.inputs);
        let missing = inputs.find(|input| input.gap.is_some())?;
        Some(Problem::InputMissing {
            source: missing.source,
        })
    }
}
