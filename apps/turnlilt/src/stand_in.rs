//! Exactly the types that the core will publish. Goes away when they land there.

use std::fmt;
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptAudio {
    pub last_written: Option<SystemTime>,
    pub bytes: u64,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct UserText(Arc<str>);

impl UserText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for UserText {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

impl From<String> for UserText {
    fn from(text: String) -> Self {
        Self(text.into())
    }
}

impl fmt::Debug for UserText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "UserText({} bytes)", self.0.len())
    }
}

pub mod notes {
    use super::UserText;
    use super::transcript::TranscriptView;
    use turnlilt_core::session::{NoteId, SessionId};

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct NoteSummary {
        pub id: NoteId,
        pub title: UserText,
        pub created_at: i64,
        pub sessions: Vec<SessionSummary>,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SessionSummary {
        pub id: SessionId,
        pub state: SessionState,
        pub started_at: i64,
        pub ended_at: Option<i64>,
        pub saved_ns: i64,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum SessionState {
        Preparing,
        Recording,
        Stopping,
        Saved,
        Recoverable,
        Failed,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Note {
        pub summary: NoteSummary,
        pub transcripts: Vec<TranscriptView>,
    }
}

pub mod transcript {
    use super::UserText;
    pub use turnlilt_core::session::Source;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Language(String);

    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct SegmentId(pub u64);

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Segment {
        pub id: SegmentId,
        pub source: Source,
        pub revision: u32,
        pub start_frame: u64,
        pub end_frame: u64,
        pub start_ns: i64,
        pub end_ns: i64,
        pub text: UserText,
        pub language: Option<Language>,
        pub is_final: bool,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum GapReason {
        AudioLost,
        InputLost,
        NotOpened,
        QueueFull,
        EngineFailed,
        NoEngine,
        Incomplete,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Gap {
        pub source: Source,
        pub start_frame: u64,
        pub start_ns: i64,
        /// End frame and time. `None` until the end of the session.
        pub end: Option<(u64, i64)>,
        pub reason: GapReason,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct TranscriptView {
        pub revision: u64,
        pub segments: Vec<Segment>,
        pub gaps: Vec<Gap>,
    }
}
