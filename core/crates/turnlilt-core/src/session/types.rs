use std::fmt;
use std::time::{Duration, SystemTime};

use crate::UserText;

/// How long a permission check, with its prompts, and the first save may take together. Then the
/// attempt ends as blocked.
pub const SETUP_DEADLINE: Duration = Duration::from_secs(120);
/// How long one input may take to open. Then it counts as failed, and as possibly open.
pub const OPEN_DEADLINE: Duration = Duration::from_secs(5);
/// How long one input may take to close. Then it counts as possibly open.
pub const CLOSE_DEADLINE: Duration = Duration::from_secs(2);
/// How long accepted frames may take to commit after the cutoff. Then the save is incomplete.
pub const DRAIN_DEADLINE: Duration = Duration::from_secs(5);
/// How long the local check of a switch destination may take. Then the switch is blocked.
pub const SWITCH_CHECK_DEADLINE: Duration = Duration::from_secs(2);

/// Numbers the sessions of this process from 1, in the order they were admitted. Never reused.
/// Replies about an older generation cannot change a newer session. The stored identity is
/// [`SessionId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Generation(pub u64);

impl fmt::Display for Generation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Identifies one requested operation. Never reused in this process. A reply carries the ID of
/// the effect that asked for it, and a reply that nobody waits for changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OperationId(pub u64);

/// The stored identity of a session. The store allocates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(pub [u8; 16]);

/// The stored identity of a note. The store allocates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NoteId(pub [u8; 16]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    Microphone,
    SystemAudio,
}

impl Source {
    pub const ALL: [Self; 2] = [Self::Microphone, Self::SystemAudio];
}

/// The selected inputs. A meeting has at least one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Inputs {
    Microphone,
    SystemAudio,
    Both,
}

impl Inputs {
    pub const fn contains(self, source: Source) -> bool {
        matches!(
            (self, source),
            (Self::Both, _)
                | (Self::Microphone, Source::Microphone)
                | (Self::SystemAudio, Source::SystemAudio)
        )
    }
}

/// What the user saw and started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingSetup {
    pub title: UserText,
    pub inputs: Inputs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwitchKind {
    /// Another meeting, in a new note.
    Meeting,
    /// Another Folder, in the note of the current meeting.
    Folder,
}

/// Where a switch goes, as displayed when the user confirmed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    pub kind: SwitchKind,
    pub setup: MeetingSetup,
}

/// Why a session or a switch could not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Blocker {
    PermissionDenied {
        source: Source,
    },
    NotConnected {
        source: Source,
    },
    /// This version of the system cannot record the input.
    Unsupported {
        source: Source,
    },
    /// Nobody answered the permission prompt, or a check did not finish.
    CheckTimedOut,
    /// The note, Space or Folder is gone or no longer matches what was displayed.
    PlaceMissing,
    /// The store could not save the setup, so no input was opened.
    SetupNotSaved,
    /// The input did not open or ended before recording began.
    DidNotOpen {
        source: Source,
    },
    /// An earlier recording may still be using this input.
    InputMayBeOpen {
        source: Source,
    },
    /// The meeting before a switch was not saved completely.
    PreviousNotSaved,
}

/// What the store allocated for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedSetup {
    pub session: SessionId,
    pub note: NoteId,
}

/// What the store really holds after [`Effect::Finalize`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveResult {
    /// Every accepted frame. Only possible when `Finalize` said `complete`.
    Complete,
    /// A committed part.
    Partial,
    /// Nothing that can be recovered.
    Nothing,
}

/// A user action, a reply to an [`Effect`], or something that happened to a device or the Mac.
///
/// Every event is safe to repeat and to deliver late. One that does not fit the current state
/// changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The user starts a meeting in a new note. Ignored unless [`MeetingState::can_start`].
    Start { setup: MeetingSetup },
    /// The user records again into a finished note. Ignored like `Start`.
    Resume { note: NoteId, setup: MeetingSetup },
    /// The user stops whatever records, prepares or waits to start. Names no meeting, so that it
    /// can never miss.
    Stop,
    /// The user confirmed a switch away from the meeting `from`. Ignored unless that meeting is
    /// recording and no other switch is pending.
    Switch {
        from: Generation,
        destination: Destination,
    },
    /// The user keeps the current meeting. Ignored once that meeting is ending.
    KeepRecording { switch: OperationId },
    /// The user has seen the outcome and problem of the state with this
    /// [`MeetingState::revision`], or a panel that showed exactly them closed by itself. Removes
    /// nothing that appeared later or that was hidden, and no problem that still exists.
    Acknowledge { revision: u64 },
    /// The Mac is about to sleep. Every open input counts as lost, and nothing starts on wake.
    Sleep,
    /// The app is quitting. Applies Stop and admits nothing more. [`Effect::ReadyToQuit`] answers.
    Quit,

    /// Answers [`Effect::CheckInputs`].
    InputsChecked {
        operation: OperationId,
        result: Result<(), Blocker>,
    },
    /// Answers [`Effect::Prepare`].
    Prepared {
        operation: OperationId,
        result: Result<SavedSetup, Blocker>,
    },
    /// Answers [`Effect::OpenInput`], also after its deadline.
    OpenAnswered {
        operation: OperationId,
        opened: bool,
    },
    /// Answers [`Effect::CloseInput`], also after its deadline. The input is released and no
    /// callback runs.
    Closed { operation: OperationId },
    /// An input ended by itself. Send it after the `OpenAnswered` of the same input. The input
    /// still needs its `CloseInput`. Silence is not an end.
    InputEnded {
        generation: Generation,
        source: Source,
    },
    /// The store holds every accepted frame of this source before the offset `through`.
    Committed {
        generation: Generation,
        source: Source,
        through: u64,
    },
    /// A store write of this session failed. Nothing more of it will be committed.
    WriteFailed { generation: Generation },
    /// Answers [`Effect::Finalize`]. `length` is how much of the meeting is saved.
    Finalized {
        operation: OperationId,
        result: SaveResult,
        length: Duration,
    },
    /// Answers [`Effect::CheckDestination`].
    DestinationChecked {
        operation: OperationId,
        result: Result<(), Blocker>,
    },
    /// The time given by [`Effect::SetDeadline`] has passed.
    Deadline { operation: OperationId },
}

/// Which note a session goes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoteChoice {
    New,
    Existing(NoteId),
}

/// Why a recording ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EndReason {
    Stopped,
    Switched,
    /// The last open input ended.
    InputsLost,
    WriteFailed,
    Slept,
    Quit,
}

/// The offset after the last frame that a source accepted. Zero for one that never recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cutoff {
    pub source: Source,
    pub frames: u64,
}

/// Work for the runtime, performed once each and in the order given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Capture: check permission and presence of every input, with prompts if needed. Open none.
    CheckInputs {
        operation: OperationId,
        generation: Generation,
        inputs: Inputs,
    },
    /// Capture: open one input. Its gate stays shut until [`Gates::open`].
    OpenInput {
        operation: OperationId,
        generation: Generation,
        source: Source,
    },
    /// Capture: close and release one input.
    CloseInput {
        operation: OperationId,
        generation: Generation,
        source: Source,
    },
    /// Capture and store: check locally that the destination could start now. Open no input, send
    /// nothing and change nothing.
    CheckDestination {
        operation: OperationId,
        destination: Destination,
    },
    /// Timer: report [`Event::Deadline`] once after this time. Never cancelled, because a deadline
    /// that nobody waits for changes nothing.
    SetDeadline {
        operation: OperationId,
        after: Duration,
    },

    /// Store: save a new session, and its note if new, before any input opens. Resolves Keep Audio
    /// and pins it to the session.
    Prepare {
        operation: OperationId,
        generation: Generation,
        note: NoteChoice,
        /// The user switched here from another meeting or Folder.
        switched: bool,
        setup: MeetingSetup,
    },
    /// Store: remove a session that never recorded, and its note if it has no other session.
    Discard { session: SessionId },
    /// Store: the session records from now on, with a gap from the start for each missing input.
    RecordingStarted {
        generation: Generation,
        session: SessionId,
        at: SystemTime,
        missing: Vec<Source>,
    },
    /// Store: one input ended while the meeting recorded. A gap starts at the cutoff.
    InputLost {
        generation: Generation,
        session: SessionId,
        cutoff: Cutoff,
    },
    /// Pump and store: the gates are closed. Commit what was accepted now, without waiting for the
    /// next interval, and report it with [`Event::Committed`].
    Drain {
        generation: Generation,
        session: SessionId,
        cutoffs: Vec<Cutoff>,
        ended_at: SystemTime,
        reason: EndReason,
    },
    /// Pump and store: begin no further commit for this session, after a failed write or the drain
    /// deadline. One that is already running may still land.
    EndCommits { generation: Generation },
    /// Store: after a running commit ends, finish the session in one transaction that reads its own
    /// offsets, so that a commit that landed after the drain deadline counts. `complete` is false when frames may be missing or the
    /// capture ended early. Report [`SaveResult::Complete`] only if it is true and every cutoff is
    /// reached. Commit nothing for this session afterwards.
    Finalize {
        operation: OperationId,
        generation: Generation,
        session: SessionId,
        complete: bool,
        cutoffs: Vec<Cutoff>,
        ended_at: SystemTime,
        reason: EndReason,
    },

    /// Panel: the meeting that the panel belongs to began, was switched or ended.
    Panel(crate::PanelEvent),
    /// Clients: the state changed.
    Publish(Box<MeetingState>),
    /// App: exit now. Sent once after Quit, when both of these hold:
    /// - Each input that answered its open is closed or past its close deadline.
    /// - The save has finished or its drain deadline has passed. The next launch recovers an
    ///   unfinished save.
    ///
    /// An open without an answer does not delay it, and an input that did not confirm its close may
    /// still be on. The system releases both when the process ends, so the app must exit now.
    ReadyToQuit,
}

/// The gate of each input. Implemented with one atomic operation each, because
/// `Coordinator::apply` calls it under its lock.
pub trait Gates {
    /// Accepts frames from now on. Called at most once per input, when recording begins.
    fn open(&mut self, generation: Generation, source: Source);
    /// Accepts nothing from now on and returns the offset after the last accepted frame. Called
    /// once per opened gate.
    fn close(&mut self, generation: Generation, source: Source) -> u64;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Nothing records. An outcome or a problem may still be shown.
    Idle,
    /// Started and not recording yet. Stop is available.
    Preparing,
    Recording,
    /// Stopped, and closing inputs or saving.
    Stopping,
}

/// The meeting that prepares, records or stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meeting {
    pub title: UserText,
    /// `None` until the setup is saved.
    pub saved: Option<SavedSetup>,
    /// `None` until it records.
    pub started_at: Option<SystemTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputState {
    /// Not asked for yet, or opening.
    Waiting,
    Open,
    /// It did not open. The meeting has a gap from the start.
    Missing,
    /// It ended by itself. The meeting has a gap from there.
    Lost,
    /// It is closing or closed as asked.
    Closed,
    /// It missed a deadline, so nobody knows. Never call this off.
    MayBeOpen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InputStatus {
    pub source: Source,
    pub state: InputState,
}

/// The first thing the user should know about. One at a time: an input that may be open, until
/// it closes. Then a failed Start or switch, until it is acknowledged. Then a missing input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// An input missed a deadline. Nothing can start until it closes or the app restarts.
    InputMayBeOpen { source: Source },
    /// The meeting records without this input.
    InputMissing { source: Source },
    /// The meeting did not start.
    NotStarted { blocker: Blocker },
    /// The switch was refused and the current meeting still records.
    SwitchBlocked { title: UserText, blocker: Blocker },
    /// The user asked for this meeting, and it did not start. The one before has ended, for the
    /// switch, by a fault or because the Mac slept. [`MeetingState::outcome`] says what happened to it.
    NextNotStarted { title: UserText, blocker: Blocker },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutcomeKind {
    Saved,
    /// Recording ended early or the end is missing. Everything up to `length` is saved.
    Incomplete,
    NotSaved,
}

/// How a recorded meeting ended. Stays until it is acknowledged, the user starts another meeting or
/// the destination of a switch records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub generation: Generation,
    pub saved: SavedSetup,
    pub title: UserText,
    pub kind: OutcomeKind,
    pub length: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwitchPhase {
    /// The destination is being checked while the current meeting records.
    Checking,
    /// The current meeting is ending.
    Finishing,
    /// The current meeting is saved, and the destination is being checked again.
    Rechecking,
}

/// A switch that the user confirmed and that has not started its destination yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingSwitch {
    /// Identifies this switch in [`Event::KeepRecording`].
    pub id: OperationId,
    pub kind: SwitchKind,
    pub title: UserText,
    pub phase: SwitchPhase,
}

/// Everything a client shows about recording. Contains no audio levels, which change too often.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingState {
    /// Increases with every change. Clients drop states older than the one shown.
    pub revision: u64,
    /// The newest session, also after it ended. `Generation(0)` before the first.
    pub generation: Generation,
    pub phase: Phase,
    /// `None` when idle.
    pub meeting: Option<Meeting>,
    /// The selected inputs of `meeting`.
    pub inputs: Vec<InputStatus>,
    /// Show the capture indicator: an input of any session is open or may be. The only source for
    /// that indicator.
    pub indicator: bool,
    /// False while anything prepares, records, stops, switches or may be open, and at quit.
    pub can_start: bool,
    pub problem: Option<Problem>,
    pub outcome: Option<Outcome>,
    pub switch: Option<PendingSwitch>,
}
