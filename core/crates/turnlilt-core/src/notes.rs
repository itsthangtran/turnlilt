//! Stored notes, for lists and for reopening. Times of day are milliseconds since 1970.

use crate::UserText;
pub use crate::session::{KeptAudio, MissingAudio, NoteId, SessionId, Source};
use crate::transcript::TranscriptView;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteSummary {
    pub id: NoteId,
    pub title: UserText,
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
    /// Everything before this time is saved, in nanoseconds from the start of the recording. Words
    /// can end earlier if audio was kept or if only words are missing. A part that speech left out
    /// never changes it, in the middle or up to the end: the gaps of the transcript show it.
    pub saved_ns: i64,
    pub audio: KeptAudio,
    /// At most one for each source, the microphone first. A missing end is not here, because
    /// `saved_ns` shows it.
    pub missing: Vec<MissingAudio>,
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
    /// All audio was committed, but some words are missing: the end, or a second or more of one
    /// source.
    WordsMissing,
    /// Speech could not be transcribed, and the audio was not kept. So nothing of the content is
    /// there, although nothing failed to save.
    NothingTranscribed,
    /// The audio is incomplete, and there is nothing to show: no committed audio, or no word of a
    /// transcript whose audio was not kept.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub summary: NoteSummary,
    /// One for each session of the summary, in the same order.
    pub transcripts: Vec<TranscriptView>,
}
