//! Local translation of captions: [`CaptionWorker`] implements [`turnlilt_core::caption::Translate`]
//! and [`EngineProcess`] runs the model.
//!
//! The model runs in a helper process, `turnlilt-caption-engine`. Native code that crashes or hangs
//! then costs one line, never the recording, and can be stopped at any moment.
//!
//! The example `captions` reads rows of an ID, a line and up to three earlier lines, separated by
//! tabs. It prints the ID, the translation, the seconds it took and the seconds to its first words.
//! The example `broken` tries what can go wrong, with copies of the model in a new folder.

mod process;
mod prompt;
mod worker;

pub use process::{CAPTION_MODEL, EngineProcess};
pub use turnlilt_helper::{Deadline, Limit};
pub use worker::CaptionWorker;

use turnlilt_core::UserText;
use turnlilt_core::caption::Unavailable;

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
