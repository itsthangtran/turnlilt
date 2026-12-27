//! Brings the transcript, the translator and the captions together. Runs on the main thread and
//! works from published state, so nothing here can hold up sound, speech or saving.

use std::sync::Arc;
use std::time::Instant;

use turnlilt_core::State;
use turnlilt_core::caption::{Translate, TranslateSink, TranslationEvent};
use turnlilt_core::captions::{CaptionView, Captions};
use turnlilt_core::session::{Generation, Phase};

#[derive(Default)]
pub struct Captioner {
    captions: Captions,
    /// `None` when this Mac cannot translate.
    translator: Option<Arc<dyn Translate>>,
    /// The model was asked for and not given back.
    prepared: bool,
    /// The meeting whose lines the translator may work on.
    meeting: Option<Generation>,
}

impl Captioner {
    pub fn new(translator: Option<Arc<dyn Translate>>) -> Self {
        Self {
            translator,
            ..Self::default()
        }
    }

    /// Follows the newest state. `sink` is what the translator answers to.
    pub fn follow(&mut self, state: &State, sink: impl FnOnce() -> TranslateSink, now: Instant) {
        let (meeting, wanted) = (&state.meeting, state.preferences.captions.vietnamese);
        let records = meeting.phase == Phase::Recording;
        self.captions.set_vietnamese(wanted);
        if wanted && (records || meeting.phase == Phase::Preparing) {
            self.prepare(sink);
        } else if !wanted || meeting.phase == Phase::Idle {
            self.release();
        }
        let current = records.then_some(meeting.generation);
        if self.meeting != current {
            if self.meeting.is_some()
                && let Some(translator) = self.translator.as_ref().filter(|_| self.prepared)
            {
                translator.stop();
            }
            self.meeting = current;
        }
        let transcript = state.transcript.as_deref().filter(|_| records);
        self.captions.follow(meeting.generation, transcript, now);
        self.translate();
    }

    fn prepare(&mut self, sink: impl FnOnce() -> TranslateSink) {
        match &self.translator {
            Some(translator) if !self.prepared => {
                self.captions.set_preparing();
                translator.prepare(sink());
            }
            Some(_) => {}
            None => self.captions.set_unavailable(),
        }
        self.prepared = true;
    }

    /// Gives the memory of the model back.
    pub fn release(&mut self) {
        if self.prepared
            && let Some(translator) = &self.translator
        {
            translator.release();
        }
        self.prepared = false;
    }

    /// Gives the translator its next line once it is done with the one before.
    fn translate(&mut self) {
        if let Some(translator) = &self.translator
            && let Some(request) = self.captions.next_request()
        {
            translator.translate(request);
        }
    }

    pub fn hear(&mut self, event: TranslationEvent, now: Instant) {
        // One that was on its way when the model went says nothing about the next meeting.
        if self.prepared {
            self.captions.hear(event, now);
            self.translate();
        }
    }

    /// What to show, and when to ask again.
    pub fn view(&mut self, visible: bool, now: Instant) -> (CaptionView, Option<Instant>) {
        self.captions.view(visible, now)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use turnlilt_core::Core;
    use turnlilt_core::caption::TranslationRequest;
    use turnlilt_core::session::Source;
    use turnlilt_core::transcript::{Segment, SegmentId, TranscriptView};

    use super::*;

    /// Writes down what it is asked.
    #[derive(Default)]
    struct Recorder(Mutex<Vec<String>>);

    impl Recorder {
        fn note(&self, call: impl Into<String>) {
            self.0.lock().unwrap().push(call.into());
        }

        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
    }

    impl Translate for Recorder {
        fn prepare(&self, _: TranslateSink) {
            self.note("prepare");
        }

        fn release(&self) {
            self.note("release");
        }

        fn translate(&self, request: TranslationRequest) {
            self.note(format!("translate {}", request.text.as_str()));
        }

        fn stop(&self) {
            self.note("stop");
        }
    }

    fn state() -> State {
        let profile = tempfile::tempdir().unwrap();
        let core = Core::open(profile.path()).unwrap();
        (*core.state()).clone()
    }

    fn enter(state: &mut State, phase: Phase, generation: u64, line: Option<&str>) {
        state.meeting.phase = phase;
        state.meeting.generation = Generation(generation);
        let segment = line.map(|text| Segment {
            id: SegmentId(1),
            source: Source::SystemAudio,
            revision: 1,
            start_frame: 0,
            end_frame: 10,
            start_ns: 0,
            end_ns: 10,
            text: text.into(),
            language: None,
            is_final: true,
        });
        state.transcript = Some(Arc::new(TranscriptView {
            revision: 1,
            segments: segment.into_iter().collect(),
            gaps: Vec::new(),
        }));
    }

    #[test]
    fn the_model_is_loaded_from_start_to_the_end_of_stop() {
        let translator = Arc::new(Recorder::default());
        let mut captioner = Captioner::new(Some(Arc::clone(&translator) as _));
        let mut state = state();
        for (phase, generation, line, expected) in [
            (Phase::Idle, 0, None, vec![]),
            (Phase::Preparing, 1, None, vec!["prepare"]),
            (Phase::Recording, 1, None, vec![]),
            (Phase::Recording, 1, Some("One."), vec!["translate One."]),
            (Phase::Recording, 1, Some("One."), vec![]),
            // Straight to another meeting, which has a first line too.
            (
                Phase::Recording,
                2,
                Some("Two."),
                vec!["stop", "translate Two."],
            ),
            (Phase::Stopping, 2, Some("Late."), vec!["stop"]),
            (Phase::Idle, 2, None, vec!["release"]),
            (Phase::Idle, 2, None, vec![]),
        ] {
            enter(&mut state, phase, generation, line);
            captioner.follow(&state, || Box::new(|_| {}), Instant::now());
            assert_eq!(translator.take(), expected, "{phase:?} {generation}");
        }
    }

    #[test]
    fn without_vietnamese_no_model_is_loaded() {
        let translator = Arc::new(Recorder::default());
        let mut captioner = Captioner::new(Some(Arc::clone(&translator) as _));
        let mut state = state();
        enter(&mut state, Phase::Recording, 1, Some("One."));
        for (wanted, expected) in [
            (false, vec![]),
            (true, vec!["prepare", "translate One."]),
            (false, vec!["release"]),
        ] {
            state.preferences.captions.vietnamese = wanted;
            captioner.follow(&state, || Box::new(|_| {}), Instant::now());
            assert_eq!(translator.take(), expected, "{wanted}");
        }
    }

    #[test]
    fn a_mac_without_a_translator_says_so_and_shows_english() {
        let mut captioner = Captioner::new(None);
        let mut state = state();
        enter(&mut state, Phase::Recording, 1, Some("One."));
        let now = Instant::now();
        captioner.follow(&state, || unreachable!("nobody would answer"), now);
        let view = captioner.view(true, now).0;
        assert!(view.says_unavailable);
        assert_eq!(view.caption.unwrap().english.as_str(), "One.");
    }
}
