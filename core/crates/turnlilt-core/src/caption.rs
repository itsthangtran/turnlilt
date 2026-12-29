//! What the app asks of a translator for captions, and what it gets back. `turnlilt-caption`
//! implements it.
//!
//! A line is a sentence of the call, or a few very short ones. Only finished lines are translated,
//! and translations are only shown: nothing here is stored.

use crate::UserText;
use crate::session::{Generation, Source};
use crate::transcript::SegmentId;

/// How many earlier lines a request brings along at most.
pub const CONTEXT_LINES: usize = 3;

/// Which finished line of which session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineId {
    /// Segment numbers start again in every session.
    pub generation: Generation,
    pub source: Source,
    pub segment: SegmentId,
    /// Counts from 0 in each segment. A line whose words the final text of the segment changed comes
    /// again with a number of its own.
    pub sentence: u32,
}

/// One line to translate into Vietnamese.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationRequest {
    pub line: LineId,
    pub text: UserText,
    /// The lines right before it, oldest first. Only the last [`CONTEXT_LINES`] count. They say
    /// what the talk is about and are not translated.
    pub context: Vec<(Source, UserText)>,
}

/// Translates lines on its own thread. No method waits for the model, and a slow or broken model
/// never holds up speech or recording.
pub trait Translate: Send + Sync {
    /// Loads the model. From now on `sink` gets every event, instead of any sink before. It hears
    /// [`TranslationEvent::Ready`] or [`TranslationEvent::Unavailable`] and then each change: soon
    /// when the model is already loaded or missing, otherwise after the load, which can take minutes
    /// the first time. The model stays loaded until [`Self::release`].
    fn prepare(&self, sink: TranslateSink);
    /// Ends whatever runs and gives the memory back. Waiting lines get no event.
    fn release(&self);
    /// Takes a finished line. One line waits at most: a newer one replaces it, and the replaced one
    /// is [`TranslationEvent::Skipped`]. Without `prepare` before, the line is dropped.
    fn translate(&self, request: TranslationRequest);
    /// The meeting stopped. Lines given before get no further event. One already on its way can
    /// still arrive, and its [`LineId::generation`] tells it apart. The model stays loaded.
    fn stop(&self);
}

/// Receives events in order, from one thread. It must not wait.
pub type TranslateSink = Box<dyn Fn(TranslationEvent) + Send>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslationEvent {
    /// Lines can be translated.
    Ready,
    /// No line can be translated now. Captions go on in English.
    Unavailable(Unavailable),
    /// The answer so far, while it is written: whole words, each time the whole text, longer than
    /// the one before and beginning with it. [`Self::Translated`] or [`Self::Failed`] ends the
    /// line, also without any partial before. After `Failed` the partial text is no translation,
    /// because its end may be missing: show the English line alone. After `stop` or `release` a
    /// line ends without either.
    /// `Translated` can, rarely, have other words than the last partial: after a crash the line is
    /// translated again, and no partial takes words back. It replaces what is shown.
    Partial { line: LineId, text: UserText },
    /// The whole caption.
    Translated { line: LineId, text: UserText },
    /// A newer line took its place before its turn.
    Skipped { line: LineId },
    /// It was tried and not translated, or there is no model to try with.
    Failed { line: LineId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unavailable {
    /// This build or this folder has no translation model.
    NoModel,
    /// The model or its program failed. It is tried again with a later line or `prepare`.
    NotWorking,
}
