//! Local speech recognition: [`SpeechWorker`] implements [`turnlilt_core::speech::Speech`] and
//! [`EngineProcess`] runs the model.
//!
//! The model runs in a helper process, `turnlilt-speech-engine`. Native code that crashes or hangs
//! then costs one segment, never the recording, and can be stopped at any moment.

mod process;
mod worker;

pub use process::{EngineProcess, SPEECH_MODEL, VOICE_MODEL};
pub use worker::SpeechWorker;

#[doc(hidden)]
pub use process::protocol;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use turnlilt_core::UserText;

/// All engines take mono audio at this rate.
pub const RATE: u32 = 16_000;
/// The voice detector judges this many samples at a time.
pub const DETECTOR_FRAME: usize = 512;

/// When the time of a session is over. Open until Stop. All clones are the same deadline.
#[derive(Clone, Default)]
pub struct Deadline(Arc<Mutex<Option<Instant>>>);

impl Deadline {
    pub fn get(&self) -> Option<Instant> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sets the deadline, or moves it to an earlier time. Never to a later one.
    pub fn set(&self, at: Instant) {
        let mut deadline = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *deadline = Some(deadline.map_or(at, |known| known.min(at)));
    }
}

/// When a call has to be over. Stop can bring this forward while the call runs.
#[derive(Clone)]
pub struct Limit {
    latest: Instant,
    deadline: Deadline,
}

impl Limit {
    pub fn new(latest: Instant, deadline: Deadline) -> Self {
        Self { latest, deadline }
    }

    pub fn left(&self) -> Duration {
        let end = self.deadline.get().unwrap_or(self.latest);
        end.min(self.latest)
            .saturating_duration_since(Instant::now())
    }
}

/// Finds speech and turns it into text. Every call returns soon after nothing of its limit is left.
pub trait Engine: Send {
    /// Waits until the engine can answer calls. `false` if it cannot start or that takes too long.
    /// Called before the first call, and again after [`Failure::Lost`].
    fn load(&mut self, limit: &Limit) -> bool;
    /// The probability of speech in each whole [`DETECTOR_FRAME`]. A detector remembers what it
    /// heard before, unless `fresh`.
    fn detect(
        &mut self,
        detector: u32,
        fresh: bool,
        audio: &[f32],
        limit: &Limit,
    ) -> Result<Vec<f32>, Failure>;
    fn transcribe(
        &mut self,
        audio: &[f32],
        language: Option<&str>,
        limit: &Limit,
    ) -> Result<Words, Failure>;
    /// No meeting is left. Gives the memory back.
    fn release(&mut self);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub text: UserText,
    pub language: Option<String>,
    /// When each word of the text begins and ends, in milliseconds from the start of the audio.
    /// Empty if the engine does not know.
    pub times: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The engine gave up on this audio and can go on with other audio.
    Refused,
    /// It crashed or took too long, and has to load again.
    Lost,
}
