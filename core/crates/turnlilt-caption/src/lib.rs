//! Local translation of captions: [`CaptionWorker`] implements [`turnlilt_core::caption::Translate`]
//! and [`EngineProcess`] runs the model.
//!
//! The model runs in a helper process, `turnlilt-caption-engine`. Native code that crashes or hangs
//! then costs one line, never the recording, and can be stopped at any moment.

mod process;
mod prompt;
mod worker;

pub use process::{CAPTION_MODEL, EngineProcess};
pub use worker::CaptionWorker;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use turnlilt_core::UserText;
use turnlilt_core::caption::Unavailable;

/// Ends calls before their own time is over. Open until it is set. All clones are the same.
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

/// When a call has to be over.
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

/// Answers a message as the instructions say. Every call returns soon after nothing of its limit is
/// left.
pub trait Engine: Send {
    /// Waits until the engine can answer calls. Called before the first call, and again after
    /// [`Failure::Lost`] or [`Self::release`].
    fn load(&mut self, limit: &Limit) -> Result<(), Unavailable>;
    /// `so_far` gets the whole answer as it is, again and again while it is written. It must not
    /// wait. What it saw is no answer if the call fails.
    fn answer(
        &mut self,
        system: &str,
        user: &str,
        limit: &Limit,
        so_far: &mut dyn FnMut(&str),
    ) -> Result<UserText, Failure>;
    /// Gives the memory back.
    fn release(&mut self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The engine gave up on this text and can go on with another.
    Refused,
    /// It crashed or took too long, and has to load again.
    Lost,
}
