use std::sync::Arc;
use std::time::Duration;

use crate::session::{Cutoff, Generation, Source};
use crate::speech::{SHORT_LOSS, Speech, SpeechEvent, SpeechGap, SpeechSink};
use crate::transcript::{
    Gap, GapReason, Language, SegmentId, SourceClock, Transcript, TranscriptPart, TranscriptView,
    Update,
};

pub(super) struct Words {
    speech: Option<Arc<dyn Speech>>,
    generation: Generation,
    transcript: Transcript,
    inputs: Vec<Input>,
    pub(super) ended: bool,
    stopped: bool,
    closed: bool,
    changed: bool,
    shown_at: u64,
}

struct Input {
    source: Source,
    clock: SourceClock,
    fed: u64,
    open: Option<(u32, SegmentId)>,
}

const MEETING_LANGUAGE: &str = "en";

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
            changed: true,
            shown_at: 0,
            speech,
        };
        for source in missing {
            words.gap(*source, (0, 0), None, GapReason::NotOpened);
        }
        match &words.speech {
            Some(speech) => speech.begin(generation, opened, Some(MEETING_LANGUAGE), sink),
            None => {
                for (source, _) in opened {
                    words.gap(*source, (0, 0), None, GapReason::NoEngine);
                }
            }
        }
        words
    }

    pub(super) fn feed(
        &mut self,
        source: Source,
        lost: Duration,
        samples: &[f32],
        (start_ns, end_ns): (i64, i64),
    ) {
        let generation = self.generation;
        if let Some(input) = self.inputs.iter_mut().find(|input| input.source == source) {
            let frame = input.fed;
            input.fed += samples.len() as u64;
            input.clock.mark(input.fed, end_ns);
            if let Some(speech) = &self.speech {
                speech.feed(generation, source, frame, start_ns, lost, samples);
            }
        }
    }

    pub(super) fn audio_lost(&mut self, source: Source, start: (u64, i64), end: (u64, i64)) {
        if let Some(input) = self.input(source) {
            input.clock.gap(start, end);
        }
        self.gap(source, start, Some(end), GapReason::AudioLost);
    }

    pub(super) fn input_away(&mut self, source: Source, start: (u64, i64)) {
        if let Some(speech) = &self.speech {
            speech.feed(self.generation, source, start.0, start.1, SHORT_LOSS, &[]);
        }
        self.gap(source, start, None, GapReason::InputLost);
    }

    pub(super) fn input_back(&mut self, source: Source, start: (u64, i64), end: (u64, i64)) {
        if let Some(input) = self.input(source) {
            input.clock.gap(start, end);
        }
        self.transcript.drop_open_loss(source);
        self.gap(source, start, Some(end), GapReason::InputLost);
    }

    pub(super) fn input_lost(&mut self, cutoff: Cutoff, start: (u64, i64)) {
        if let Some(speech) = &self.speech {
            speech.end_input(self.generation, cutoff);
        }
        self.transcript.drop_open_loss(cutoff.source);
        self.gap(cutoff.source, start, None, GapReason::InputLost);
    }

    pub(super) fn stop(&mut self, cutoffs: &[Cutoff], within: Duration) {
        self.stopped = true;
        let began = |cutoff: &&Cutoff| self.inputs.iter().any(|i| i.source == cutoff.source);
        let cutoffs: Vec<_> = cutoffs.iter().filter(began).copied().collect();
        if let Some(speech) = &self.speech {
            speech.stop(self.generation, &cutoffs, within);
        }
    }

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
            SpeechEvent::Engine { .. } => {}
            SpeechEvent::Ended { .. } => self.ended = true,
        }
    }

    pub(super) fn unsaved(&mut self, committed: &[(Source, u64)]) -> Vec<TranscriptPart> {
        self.transcript.take_unsaved(committed)
    }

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
