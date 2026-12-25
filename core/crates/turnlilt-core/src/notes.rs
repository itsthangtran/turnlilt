//! Stored notes, for lists and for reopening. Times of day are milliseconds since 1970.

pub use crate::store::{NoteId, SessionId};
use crate::transcript::{Text, TranscriptView};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteSummary {
    pub id: NoteId,
    /// As private as the words, so `Debug` hides it too.
    pub title: Text,
    pub created_at: i64,
    /// In the order they were recorded.
    pub sessions: Vec<SessionSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: SessionId,
    pub state: SessionState,
    pub started_at: i64,
    /// `None` until the recording stops.
    pub ended_at: Option<i64>,
    /// Everything before this time is saved, in nanoseconds from the start of the recording.
    pub saved_ns: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    Preparing,
    Recording,
    /// Stopped, and still saving.
    Stopping,
    Saved,
    /// Something is missing. Everything up to [`SessionSummary::saved_ns`] is there.
    Recoverable,
    /// Nothing was saved.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub summary: NoteSummary,
    /// One for each session of the summary, in the same order.
    pub transcripts: Vec<TranscriptView>,
}
