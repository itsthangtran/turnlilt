//! What the core asks of a speech engine, and what it gets back. `turnlilt-speech` implements it.
//!
//! Frames are offsets within one source at the rate given to [`Speech::begin`], as in
//! [`crate::session::Cutoff`].

use std::time::Duration;

use crate::UserText;
use crate::session::{Cutoff, Generation, Source};

/// How long speech usually may take after the cutoff. Then the transcript has an incomplete tail.
pub const SPEECH_DEADLINE: Duration = Duration::from_secs(10);

/// A loss of this much audio, or several that add up to it within [`NEAR_LOSS`], can cost a word. One
/// lost buffer of an input is shorter, and speech goes on across it.
pub const SHORT_LOSS: Duration = Duration::from_millis(100);

/// Losses that begin within this time can hit the same words, so they count together.
pub const NEAR_LOSS: Duration = Duration::from_secs(1);

/// Turns the audio of a meeting into text on its own thread. No method waits for the engine, and a
/// slow or broken engine never holds up recording. Dropping it during a session sends no
/// [`SpeechEvent::Ended`].
pub trait Speech: Send + Sync {
    /// Loads the engine for the next session and answers whether it works. It stays loaded until that
    /// session ends or [`Self::release`]. Dropping the engine drops the answer unsent.
    fn prepare(&self, answer: SpeechAnswer);
    /// No session follows the last `prepare`. Gives the memory back, but not before a running session
    /// has ended.
    fn release(&self);
    /// Starts listening to these inputs. `language` is a code such as `vi`. `None` detects it.
    /// Audio waits while the engine loads. A session waits until the one before has ended.
    fn begin(
        &self,
        generation: Generation,
        inputs: &[(Source, u32)],
        language: Option<&str>,
        sink: SpeechSink,
    );
    /// Offers the next accepted frames. `frame` is the number of accepted frames before them, so
    /// dropped audio does not show in it. `lost` is how much was dropped right before. A segment
    /// can go on across less than [`SHORT_LOSS`], but not across more. When speech is too far
    /// behind, these frames are left out and reported as a gap.
    fn feed(
        &self,
        generation: Generation,
        source: Source,
        frame: u64,
        lost: Duration,
        samples: &[f32],
    );
    /// One input ended and the meeting goes on. Feed the rest up to the cutoff, before or after.
    fn end_input(&self, generation: Generation, cutoff: Cutoff);
    /// Stop: ends every input. Feed the rest up to each cutoff, before or after.
    /// [`SpeechEvent::Ended`] arrives `within` this time, also while the engine is stuck. Zero gives
    /// up now. A second call can shorten the time and never extends it.
    fn stop(&self, generation: Generation, cutoffs: &[Cutoff], within: Duration);
}

/// Whether speech can become text now, for the clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpeechState {
    /// The engine loads, or nobody has asked for it yet. A meeting can start: its audio waits.
    Loading,
    /// It worked when it was last asked.
    Ready,
    /// There is no engine or no model, or it failed. During a meeting it goes on trying.
    NotWorking,
}

/// Receives the events of one session in order, from one thread. It must not wait.
pub type SpeechSink = Box<dyn Fn(SpeechEvent) + Send>;

/// Receives whether the engine works, on the thread of the engine. It must not wait.
pub type SpeechAnswer = Box<dyn FnOnce(bool) + Send>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeechEvent {
    /// Whether the engine works. Sent once at the start of each session, as soon as that is known,
    /// and then on each change. A retry alone is no change.
    Engine { works: bool },
    /// Someone started to speak. `segment` counts the segments of this source. At most one per
    /// source is open.
    Opened {
        source: Source,
        segment: u32,
        start_frame: u64,
    },
    /// The whole text of the open segment, instead of any text before. `revision` rises from 1.
    /// Exactly one final closes the segment. It is empty if there were no words.
    Revised {
        source: Source,
        segment: u32,
        revision: u32,
        end_frame: u64,
        text: UserText,
        /// Only if the engine reports one.
        language: Option<String>,
        is_final: bool,
        /// Read when the speaker had just paused, so it has every word up to now, and the sentence
        /// may be over. The same text can come again only for this. Once per pause. The next text
        /// says it again or not: speech that goes on sends nothing by itself. With a final: the
        /// segment ended because the speaker was quiet, not after a finished sentence, at its
        /// longest or with the audio.
        at_pause: bool,
    },
    /// Nothing before this frame is still to come. Not sent while a segment is open.
    Heard { source: Source, through_frame: u64 },
    /// Words may be missing here: someone spoke and it was not recognized, or nobody knows whether
    /// someone spoke. Gaps of one source never overlap. For a segment that failed, an empty final
    /// follows. While the engine does not work, one gap grows and is sent when it ends.
    Gap {
        source: Source,
        start_frame: u64,
        end_frame: u64,
        reason: SpeechGap,
    },
    /// The last event. Without `complete` the deadline passed: what was not heard and not final
    /// by now is missing, and a segment may still be open.
    Ended { complete: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpeechGap {
    /// Speech was too far behind.
    QueueFull,
    EngineFailed,
    /// The engine could not start.
    NoEngine,
}
