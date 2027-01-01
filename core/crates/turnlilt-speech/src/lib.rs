//! Local speech recognition: [`SpeechWorker`] implements [`turnlilt_core::speech::Speech`] and
//! [`EngineProcess`] runs the model.
//!
//! The model runs in a helper process, `turnlilt-speech-engine`. Native code that crashes or hangs
//! then costs one segment, never the recording, and can be stopped at any moment.
//!
//! The example `meeting` plays two recordings, 16-bit mono with the same rate, through the core. It
//! needs the helper from `cargo build --release -p turnlilt-speech --bins`. The example
//! `recognition_times` prints the seconds of audio, the seconds it took and the letters it found.
//! Both use no audio device.

mod echo;
mod process;
mod worker;

pub use process::{EngineProcess, SPEECH_MODEL, VOICE_MODEL};
pub use turnlilt_helper::{Deadline, Limit};
pub use worker::SpeechWorker;

#[doc(hidden)]
pub use process::protocol;

use turnlilt_core::UserText;

/// All engines take mono audio at this rate.
pub const RATE: u32 = 16_000;
/// The voice detector judges this many samples at a time.
pub const DETECTOR_FRAME: usize = 512;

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
