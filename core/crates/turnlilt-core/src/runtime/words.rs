//! The words of the running session: between the speech engine, the clients and the store.

use std::sync::Arc;
use std::time::Duration;

use crate::session::{Cutoff, Generation, Source};
use crate::speech::{SHORT_LOSS, Speech, SpeechEvent, SpeechGap, SpeechSink};
use crate::transcript::{
    Gap, GapReason, Language, SegmentId, SourceClock, Transcript, TranscriptPart, TranscriptView,
    Update,
};

/// Dropping it stops the engine for this session.
pub(super) struct Words {
    /// `None` without an engine. Then the whole meeting is a gap.
    speech: Option<Arc<dyn Speech>>,
    generation: Generation,
    transcript: Transcript,
    inputs: Vec<Input>,
    /// The engine sends no more. That may come before the capture ends.
    pub(super) ended: bool,
    stopped: bool,
    /// The wait for words is over.
    closed: bool,
    changed: bool,
    shown_at: u64,
}

struct Input {
    source: Source,
    clock: SourceClock,
    /// Frames that the engine got.
    fed: u64,
    /// The number that the engine gave to the open segment, and ours.
    open: Option<(u32, SegmentId)>,
}

impl Words {
    pub(super) fn begin(
        speech: Option<Arc<dyn Speech>>,
        generation: Generation,
        opened: &[(Source, u32)],
        missing: &[Source],
        sink: SpeechSink,
    ) -> Self {
        let mut words = Self {
            generation,
            transcript: Transcript::default(),
            inputs: opened
                .iter()
                .map(|&(source, rate)| Input {
                    source,
                    clock: SourceClock::new(rate),
                    fed: 0,
                    open: None,
                })
                .collect(),
            ended: speech.is_none(),
            stopped: false,
            closed: false,
            // Shows at once that words will come.
            changed: true,
            shown_at: 0,
            speech,
        };
        for source in missing {
            words.gap(*source, (0, 0), None, GapReason::NotOpened);
        }
        match &words.speech {
            Some(speech) => speech.begin(generation, opened, None, sink),
            None => {
                for (source, _) in opened {
                    words.gap(*source, (0, 0), None, GapReason::NoEngine);
                }
            }
        }
        words
    }

    /// Takes the next accepted frames, which end at `end_ns`. `lost` as in [`Speech::feed`].
    pub(super) fn feed(&mut self, source: Source, lost: Duration, samples: &[f32], end_ns: i64) {
        let generation = self.generation;
        if let Some(input) = self.inputs.iter_mut().find(|input| input.source == source) {
            let frame = input.fed;
            input.fed += samples.len() as u64;
            input.clock.mark(input.fed, end_ns);
            if let Some(speech) = &self.speech {
                speech.feed(generation, source, frame, lost, samples);
            }
        }
    }

    /// No audio arrived from `start` to `end`, each a frame and a time.
    pub(super) fn audio_lost(&mut self, source: Source, start: (u64, i64), end: (u64, i64)) {
        if let Some(input) = self.input(source) {
            input.clock.gap(start, end);
        }
        self.gap(source, start, Some(end), GapReason::AudioLost);
    }

    /// The input gives nothing since `start`, a frame and a time, and may come back.
    pub(super) fn input_away(&mut self, source: Source, start: (u64, i64)) {
        // Ends the sentence. Otherwise its words would stay open until the input is back.
        if let Some(speech) = &self.speech {
            speech.feed(self.generation, source, start.0, SHORT_LOSS, &[]);
        }
        self.gap(source, start, None, GapReason::InputLost);
    }

    /// The input that was away gives audio again.
    pub(super) fn input_back(&mut self, source: Source, start: (u64, i64), end: (u64, i64)) {
        if let Some(input) = self.input(source) {
            input.clock.gap(start, end);
        }
        self.transcript.drop_open_loss(source);
        self.gap(source, start, Some(end), GapReason::InputLost);
    }

    /// `start` is the frame and time from which it gave nothing.
    pub(super) fn input_lost(&mut self, cutoff: Cutoff, start: (u64, i64)) {
        if let Some(speech) = &self.speech {
            speech.end_input(self.generation, cutoff);
        }
        self.transcript.drop_open_loss(cutoff.source);
        self.gap(cutoff.source, start, None, GapReason::InputLost);
    }

    /// The capture has ended. What was accepted before may still come through [`Words::feed`].
    pub(super) fn stop(&mut self, cutoffs: &[Cutoff], within: Duration) {
        self.stopped = true;
        let began = |cutoff: &&Cutoff| self.inputs.iter().any(|i| i.source == cutoff.source);
        let cutoffs: Vec<_> = cutoffs.iter().filter(began).copied().collect();
        if let Some(speech) = &self.speech {
            speech.stop(self.generation, &cutoffs, within);
        }
    }

    /// Nothing that the engine says after this counts.
    pub(super) fn close(&mut self) {
        self.closed = true;
    }

    pub(super) fn hear(&mut self, event: SpeechEvent) {
        if self.closed {
            return;
        }
        match event {
            SpeechEvent::Opened {
                source,
                segment,
                start_frame,
            } => {
                let mut inputs = self.inputs.iter_mut();
                if let Some(input) = inputs.find(|input| input.source == source) {
                    let start = input.clock.start_ns(start_frame);
                    let id = self.transcript.open(source, start_frame, start);
                    input.open = Some((segment, id));
                }
            }
            SpeechEvent::Revised {
                source,
                segment,
                revision,
                end_frame,
                text,
                language,
                is_final,
                at_pause,
            } => {
                let mut inputs = self.inputs.iter_mut();
                if let Some(input) = inputs.find(|input| input.source == source)
                    && let Some((open, id)) = input.open
                    && open == segment
                {
                    self.transcript.apply(Update {
                        segment: id,
                        revision,
                        end_frame,
                        end_ns: input.clock.end_ns(end_frame),
                        text,
                        language: language.as_deref().and_then(Language::new),
                        is_final,
                        at_pause,
                    });
                    if is_final {
                        input.open = None;
                    }
                    self.changed = true;
                }
            }
            SpeechEvent::Heard {
                source,
                through_frame,
            } => self.transcript.heard(source, through_frame),
            SpeechEvent::Gap {
                source,
                start_frame,
                end_frame,
                reason,
            } => {
                let reason = match reason {
                    SpeechGap::QueueFull => GapReason::QueueFull,
                    SpeechGap::EngineFailed => GapReason::EngineFailed,
                    SpeechGap::NoEngine => GapReason::NoEngine,
                };
                // Lost audio is not missing words, so its time must not count as such.
                let mut from = start_frame;
                while from < end_frame {
                    let loss = self.transcript.next_loss(source, from);
                    let to = loss.map_or(end_frame, |loss| loss.min(end_frame));
                    let Some(input) = self.input(source) else {
                        return;
                    };
                    let start = (from, input.clock.start_ns(from));
                    let end = (to, input.clock.end_ns(to));
                    self.gap(source, start, Some(end), reason);
                    from = to;
                }
            }
            // Says nothing about words. The recorder shows it.
            SpeechEvent::Engine { .. } => {}
            // What was not heard is missing, and the store sees that.
            SpeechEvent::Ended { .. } => self.ended = true,
        }
    }

    /// What the store can take once it holds this much audio of each source.
    pub(super) fn unsaved(&mut self, committed: &[(Source, u64)]) -> Vec<TranscriptPart> {
        self.transcript.take_unsaved(committed)
    }

    /// The same after the capture ended. Without an engine it says so for everything that was heard.
    pub(super) fn last(&mut self, committed: &[(Source, u64)]) -> Vec<TranscriptPart> {
        if self.speech.is_none() {
            for &(source, frames) in committed {
                let end = self.input(source).map(|input| input.clock.end_ns(frames));
                let end = Some((frames, end.unwrap_or_default()));
                self.gap(source, (0, 0), end, GapReason::NoEngine);
                self.transcript.heard(source, frames);
            }
        }
        self.unsaved(committed)
    }

    /// The transcript, if it changed and the last one was shown `interval` nanoseconds ago.
    pub(super) fn show(&mut self, now: u64, interval: u64) -> Option<TranscriptView> {
        if !self.changed || now.saturating_sub(self.shown_at) < interval {
            return None;
        }
        self.changed = false;
        self.shown_at = now;
        Some(self.transcript.view())
    }

    fn input(&mut self, source: Source) -> Option<&mut Input> {
        self.inputs.iter_mut().find(|input| input.source == source)
    }

    fn gap(
        &mut self,
        source: Source,
        (start_frame, start_ns): (u64, i64),
        end: Option<(u64, i64)>,
        reason: GapReason,
    ) {
        self.transcript.gap(Gap {
            source,
            start_frame,
            start_ns,
            end,
            reason,
        });
        self.changed = true;
    }
}

impl Drop for Words {
    /// After a failed write the capture ends without a wait for words, and nobody else stops the
    /// engine then.
    fn drop(&mut self) {
        if !self.stopped {
            let cutoff = |input: &Input| Cutoff {
                source: input.source,
                frames: input.fed,
            };
            let cutoffs: Vec<_> = self.inputs.iter().map(cutoff).collect();
            self.stop(&cutoffs, Duration::ZERO);
        }
    }
}
