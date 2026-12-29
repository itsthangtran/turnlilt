//! A made-up speech engine for the sample meeting. It hears a fixed talk, whatever the inputs give,
//! so that the note window has words without a model, a microphone or anyone who speaks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use turnlilt_core::session::{Cutoff, Generation, Source};
use turnlilt_core::speech::{Speech, SpeechAnswer, SpeechEvent, SpeechGap, SpeechSink};

use crate::sample_translation::LINES;

/// Who speaks from which second of a round, and the sentences. Both can speak at once. The call says
/// its last two sentences without a pause, so they are one segment, and the last one takes many rows.
const TALK: [(Source, f64, &[&str]); 5] = [
    (Source::SystemAudio, 0.4, &[LINES[0].0]),
    (
        Source::Microphone,
        3.4,
        &["Yes. Nguyễn Thị Phương Thảo sent the numbers yesterday."],
    ),
    (
        Source::Microphone,
        7.0,
        &["Chị Thảo nói rằng ngân sách quý tới sẽ được duyệt trước thứ Sáu."],
    ),
    (Source::SystemAudio, 9.0, &[LINES[1].0, LINES[2].0]),
    (
        Source::Microphone,
        15.0,
        &["I can check with her this afternoon."],
    ),
];
/// The talk repeats after this many seconds. The pause at the end is long enough for the last captions
/// to leave the panel.
const ROUND: f64 = 44.0;
const SECONDS_PER_WORD: f64 = 0.25;

/// Whether the engine is out of order. The sample menu changes it.
#[derive(Debug, Clone, Default)]
pub struct Outage(Arc<AtomicBool>);

impl Outage {
    pub fn set(&self, out: bool) {
        self.0.store(out, Ordering::Relaxed);
    }

    pub fn is_on(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

pub struct SampleSpeech {
    outage: Outage,
    session: Mutex<Option<Session>>,
}

struct Session {
    generation: Generation,
    sink: SpeechSink,
    /// What was said last about the engine.
    works: bool,
    inputs: Vec<Input>,
}

struct Input {
    source: Source,
    rate: f64,
    /// Everything before this frame was offered.
    heard: u64,
    /// The number of the open segment, or of the next one.
    segment: u32,
    open: Option<Open>,
    /// The first frame that nobody judged.
    missing_from: Option<u64>,
    /// The index of the next line, counted over all rounds.
    next: usize,
}

struct Open {
    sentences: &'static [&'static str],
    start: u64,
    said: usize,
    revision: u32,
}

impl SampleSpeech {
    pub fn new(outage: Outage) -> Self {
        Self {
            outage,
            session: Mutex::default(),
        }
    }

    /// Changes the session, unless another one has begun.
    fn with(&self, generation: Generation, change: impl FnOnce(&mut Session)) {
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(session) = session.as_mut().filter(|it| it.generation == generation) {
            change(session);
        }
    }
}

impl Speech for SampleSpeech {
    fn prepare(&self, answer: SpeechAnswer) {
        answer(!self.outage.is_on());
    }

    fn release(&self) {}

    fn begin(
        &self,
        generation: Generation,
        inputs: &[(Source, u32)],
        _: Option<&str>,
        sink: SpeechSink,
    ) {
        let works = !self.outage.is_on();
        sink(SpeechEvent::Engine { works });
        let inputs = inputs.iter().map(|&(source, rate)| Input {
            source,
            rate: f64::from(rate),
            heard: 0,
            segment: 0,
            open: None,
            missing_from: (!works).then_some(0),
            next: 0,
        });
        *self.session.lock().unwrap_or_else(PoisonError::into_inner) = Some(Session {
            generation,
            sink,
            works,
            inputs: inputs.collect(),
        });
    }

    fn feed(
        &self,
        generation: Generation,
        source: Source,
        frame: u64,
        _: Duration,
        samples: &[f32],
    ) {
        self.with(generation, |session| {
            session.follow(!self.outage.is_on());
            session.hear(source, frame + samples.len() as u64);
        });
    }

    fn end_input(&self, generation: Generation, cutoff: Cutoff) {
        self.with(generation, |session| session.end(cutoff));
    }

    fn stop(&self, generation: Generation, cutoffs: &[Cutoff], _: Duration) {
        self.with(generation, |session| {
            for &cutoff in cutoffs {
                session.end(cutoff);
            }
            (session.sink)(SpeechEvent::Ended { complete: true });
            session.inputs.clear();
        });
    }
}

impl Session {
    /// The engine failed or works again.
    fn follow(&mut self, works: bool) {
        if self.works == works {
            return;
        }
        self.works = works;
        for input in &mut self.inputs {
            if works {
                input.report_gap(input.heard, &self.sink);
            } else {
                let lost = input.open.as_ref().map_or(input.heard, |open| open.start);
                if input.open.is_some() {
                    input.revise(lost, "", true, &self.sink);
                }
                input.missing_from = Some(lost);
            }
        }
        (self.sink)(SpeechEvent::Engine { works });
    }

    fn hear(&mut self, source: Source, until: u64) {
        let Some(input) = self.inputs.iter_mut().find(|it| it.source == source) else {
            return;
        };
        input.heard = input.heard.max(until);
        if self.works {
            input.speak(&self.sink);
        } else {
            input.skip();
        }
    }

    /// Everything up to the cutoff is judged.
    fn end(&mut self, cutoff: Cutoff) {
        let Some(at) = self.inputs.iter().position(|it| it.source == cutoff.source) else {
            return;
        };
        let mut input = self.inputs.swap_remove(at);
        input.heard = cutoff.frames;
        if let Some(open) = &input.open {
            let said = first_words(open.sentences, open.said);
            input.revise(cutoff.frames, &said, true, &self.sink);
        }
        input.report_gap(cutoff.frames, &self.sink);
        (self.sink)(SpeechEvent::Heard {
            source: input.source,
            through_frame: cutoff.frames,
        });
    }
}

impl Input {
    /// The line with this number, and the frame at which it begins.
    fn line(&self, number: usize) -> (u64, &'static [&'static str]) {
        let lines = TALK.iter().filter(|line| line.0 == self.source);
        let count = lines.clone().count();
        let (_, second, sentences) = lines.into_iter().nth(number % count).expect("a line");
        let start = (number / count) as f64 * ROUND + second;
        ((start * self.rate) as u64, *sentences)
    }

    /// Says what fits before `heard`: one word after the other, then the final.
    fn speak(&mut self, sink: &SpeechSink) {
        loop {
            if self.open.is_none() {
                let (start, sentences) = self.line(self.next);
                if start >= self.heard {
                    return;
                }
                self.next += 1;
                self.open = Some(Open {
                    sentences,
                    start,
                    said: 0,
                    revision: 0,
                });
                sink(SpeechEvent::Opened {
                    source: self.source,
                    segment: self.segment,
                    start_frame: start,
                });
            }
            let Some(open) = &mut self.open else { return };
            let (start, sentences) = (open.start, open.sentences);
            let count = words(sentences).count();
            let spoken = (self.heard - start) as f64 / self.rate / SECONDS_PER_WORD;
            let said = (spoken as usize).min(count);
            if said == open.said {
                return;
            }
            open.said = said;
            let end = start + (said as f64 * SECONDS_PER_WORD * self.rate) as u64;
            self.revise(end, &first_words(sentences, said), said == count, sink);
            if said < count {
                return;
            }
            sink(SpeechEvent::Heard {
                source: self.source,
                through_frame: end,
            });
        }
    }

    /// Leaves out the lines that began while the engine did not work.
    fn skip(&mut self) {
        while self.line(self.next).0 < self.heard {
            self.next += 1;
        }
    }

    fn revise(&mut self, end: u64, words: &str, is_final: bool, sink: &SpeechSink) {
        let Some(open) = &mut self.open else { return };
        open.revision += 1;
        sink(SpeechEvent::Revised {
            source: self.source,
            segment: self.segment,
            revision: open.revision,
            end_frame: end,
            text: words.into(),
            language: None,
            is_final,
            at_pause: false,
        });
        if is_final {
            self.open = None;
            self.segment += 1;
        }
    }

    fn report_gap(&mut self, end: u64, sink: &SpeechSink) {
        if let Some(start) = self.missing_from.take()
            && start < end
        {
            sink(SpeechEvent::Gap {
                source: self.source,
                start_frame: start,
                end_frame: end,
                reason: SpeechGap::EngineFailed,
            });
        }
    }
}

fn words(sentences: &[&'static str]) -> impl Iterator<Item = &'static str> {
    sentences.iter().flat_map(|sentence| sentence.split(' '))
}

fn first_words(sentences: &[&'static str], count: usize) -> String {
    words(sentences).take(count).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 1000;
    const BOTH: [(Source, u32); 2] = [(Source::Microphone, RATE), (Source::SystemAudio, RATE)];

    /// Runs a session of this many seconds, with the engine out of order during `outage`.
    fn hear(seconds: u64, outage: std::ops::Range<u64>) -> Vec<SpeechEvent> {
        let out = Outage::default();
        let speech = SampleSpeech::new(out.clone());
        let events = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&events);
        let sink = Box::new(move |event| heard.lock().unwrap().push(event));
        speech.begin(Generation(1), &BOTH, None, sink);
        for second in 0..seconds {
            out.set(outage.contains(&second));
            for (source, _) in BOTH {
                speech.feed(
                    Generation(1),
                    source,
                    second * 1000,
                    Duration::ZERO,
                    &[0.0; 1000],
                );
            }
        }
        let cutoffs = BOTH.map(|(source, _)| Cutoff {
            source,
            frames: seconds * 1000,
        });
        speech.stop(Generation(1), &cutoffs, Duration::ZERO);
        std::mem::take(&mut *events.lock().unwrap())
    }

    fn finals(events: &[SpeechEvent]) -> Vec<&str> {
        let texts = events.iter().filter_map(|event| match event {
            SpeechEvent::Revised {
                text,
                is_final: true,
                ..
            } => Some(text.as_str()),
            _ => None,
        });
        texts.collect()
    }

    #[test]
    fn a_whole_round_is_heard_word_by_word_and_then_repeats() {
        let events = hear(ROUND as u64 + 1, 0..0);
        let mut all: Vec<_> = TALK.iter().map(|line| line.2.join(" ")).collect();
        all.push("Good morning.".into()); // of the second round, cut by the end
        let mut heard = finals(&events);
        heard.sort_unstable();
        all.sort_unstable();
        assert_eq!(heard, all);
        let partials = events.iter().filter(|event| {
            matches!(
                event,
                SpeechEvent::Revised {
                    is_final: false,
                    ..
                }
            )
        });
        assert!(partials.count() > 5);
        assert_eq!(events.last(), Some(&SpeechEvent::Ended { complete: true }));
    }

    #[test]
    fn an_outage_leaves_one_gap_for_each_input() {
        let events = hear(12, 4..8);
        let gaps: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                SpeechEvent::Gap {
                    source,
                    start_frame,
                    end_frame,
                    ..
                } => Some((*source, *start_frame, *end_frame)),
                _ => None,
            })
            .collect();
        // The microphone had begun a sentence, which is lost from its start.
        assert_eq!(
            gaps,
            [
                (Source::Microphone, 3400, 8000),
                (Source::SystemAudio, 4000, 8000)
            ]
        );
        let works = events.iter().filter_map(|event| match event {
            SpeechEvent::Engine { works } => Some(*works),
            _ => None,
        });
        assert_eq!(works.collect::<Vec<_>>(), [true, false, true]);
    }
}
