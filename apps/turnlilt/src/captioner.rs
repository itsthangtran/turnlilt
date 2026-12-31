//! Brings the transcript, the translator and the captions together. Runs on the main thread and
//! works from published state, so nothing here can hold up sound, speech or saving.
//!
//! After Stop the screen is empty at once, but the sentences that still wait get their Vietnamese for
//! the note, as long as no other meeting starts and it does not take long.

use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use turnlilt_core::caption::{Translate, TranslateSink, TranslationEvent};
use turnlilt_core::captions::{CaptionView, Captions, WholeTranslation};
use turnlilt_core::session::{Generation, OutcomeKind, Phase};
use turnlilt_core::transcript::TranscriptView;
use turnlilt_core::{Presentation, State};

/// The last sentences of a meeting may take this long after Stop. Then the model goes.
const FINISH: Duration = Duration::from_secs(30);

/// A meeting that was stopped, and whose last sentences may still get their Vietnamese.
struct Finishing {
    generation: Generation,
    until: Instant,
    /// The stored words were read, so no more come.
    has_all: bool,
}

#[derive(Default)]
pub struct Captioner {
    captions: Captions,
    /// `None` when this Mac cannot translate.
    translator: Option<Arc<dyn Translate>>,
    /// The model was asked for and not given back.
    prepared: bool,
    /// It was asked for only to have it loaded once, not for a meeting.
    warming: bool,
    /// The meeting whose lines the translator may work on.
    meeting: Option<Generation>,
    finishing: Option<Finishing>,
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
        let current = records.then_some(meeting.generation);
        self.captions.set_vietnamese(wanted);
        if let Some(before) = self.meeting.filter(|_| wanted && !records) {
            self.finishing = Some(Finishing {
                generation: before,
                until: now + FINISH,
                has_all: false,
            });
            self.meeting = None;
        }
        if let Some(finishing) = &mut self.finishing {
            let is_same = finishing.generation == meeting.generation;
            let ends = matches!(meeting.phase, Phase::Stopping | Phase::Idle);
            if wanted && is_same && ends {
                let outcome = meeting.outcome.as_ref();
                let stores = outcome.is_none_or(|it| it.kind != OutcomeKind::NotSaved);
                finishing.has_all |= meeting.phase == Phase::Idle && !stores;
                if let Some(words) = &state.transcript {
                    self.captions.follow(meeting.generation, Some(words), now);
                }
                self.translate();
                return self.finish_if_done(now);
            }
            self.stop_finishing();
        }
        if wanted && (records || meeting.phase == Phase::Preparing) {
            if mem::take(&mut self.warming) {
                self.captions.set_preparing(); // the meeting takes the load that runs
            }
            self.prepare(sink);
        } else if !wanted || (meeting.phase == Phase::Idle && !self.warming) {
            self.release();
        }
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

    /// Takes the stored words of the meeting that was stopped, or nothing when they cannot be read. The
    /// last ones can be only there.
    pub fn finish(&mut self, generation: Generation, words: Option<&TranscriptView>, now: Instant) {
        let finishing = self.finishing.as_mut();
        let Some(finishing) = finishing.filter(|it| it.generation == generation) else {
            return;
        };
        finishing.has_all = true;
        if let Some(words) = words {
            self.captions.follow(generation, Some(words), now);
        }
        self.translate();
        self.finish_if_done(now);
    }

    fn finish_if_done(&mut self, now: Instant) {
        let finishing = self.finishing.as_ref();
        let is_done = |it: &Finishing| now >= it.until || (it.has_all && !self.captions.waits());
        if finishing.is_some_and(is_done) {
            self.stop_finishing();
            self.release();
        }
    }

    /// What is not translated by now stays in English.
    fn stop_finishing(&mut self) {
        if let Some(finishing) = self.finishing.take() {
            if let Some(translator) = self.translator.as_ref().filter(|_| self.prepared) {
                translator.stop();
            }
            let now = Instant::now();
            self.captions.follow(finishing.generation, None, now);
        }
    }

    /// What became whole since the last call, for the note.
    pub fn take_whole(&mut self) -> Vec<WholeTranslation> {
        self.captions.take_whole()
    }

    /// Loads the model once and gives it back, so that the first meeting does not wait. macOS needs
    /// most of a minute for the first load of a new app, and a few seconds for later ones.
    pub fn warm_up(&mut self, state: &State, sink: impl FnOnce() -> TranslateSink) {
        let wanted = state.preferences.captions.vietnamese;
        if let Some(translator) = &self.translator
            && wanted
            && !self.prepared
        {
            (self.prepared, self.warming) = (true, true);
            translator.prepare(sink());
        }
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
        (self.prepared, self.warming) = (false, false);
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
        if self.warming {
            return self.release(); // it is loaded, or cannot be
        }
        // One that was on its way when the model went says nothing about the next meeting.
        if self.prepared {
            self.captions.hear(event, now);
            self.translate();
            self.finish_if_done(now);
        }
    }

    /// What to show, and when to ask again. Only what shows on the screen counts as told.
    pub fn view(
        &mut self,
        presentation: Presentation,
        now: Instant,
    ) -> (CaptionView, Option<Instant>) {
        self.finish_if_done(now);
        if let Some(finishing) = &self.finishing {
            // Nothing of the meeting is left on the screen after Stop.
            return (CaptionView::default(), Some(finishing.until));
        }
        let visible = presentation == Presentation::Visible;
        self.captions.view(visible, now)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::Duration;

    use turnlilt_caption::{CaptionWorker, Engine, Failure, Limit};
    use turnlilt_core::caption::{TranslationRequest, Unavailable};
    use turnlilt_core::captions::{Caption, Vietnamese};
    use turnlilt_core::session::Source;
    use turnlilt_core::transcript::{Segment, SegmentId, TranscriptView};
    use turnlilt_core::{Core, UserText};

    use super::*;

    fn read_now(view: &CaptionView) -> &Caption {
        view.sentences[view.live.clone()].last().unwrap()
    }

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
            at_pause: false,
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
            // The last words get their Vietnamese after Stop, for the note.
            (Phase::Stopping, 2, Some("Late."), vec![]),
            (Phase::Idle, 2, None, vec![]),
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
        let view = captioner.view(Presentation::Visible, now).0;
        assert!(view.says_unavailable);
        assert_eq!(read_now(&view).english.as_str(), "One.");
    }

    #[test]
    fn a_failure_is_told_only_once_the_panel_shows() {
        let mut captioner = Captioner::new(None);
        let mut state = state();
        enter(&mut state, Phase::Recording, 1, None);
        let now = Instant::now();
        captioner.follow(&state, || unreachable!("nobody would answer"), now);
        for presentation in [
            Presentation::HiddenByUser,
            Presentation::HiddenForSharing,
            Presentation::Visible,
        ] {
            let view = captioner.view(presentation, now).0;
            let shows = presentation == Presentation::Visible;
            assert_eq!(view.says_unavailable, shows, "{presentation:?}");
        }
    }

    #[test]
    fn an_answer_after_the_release_counts_for_nothing() {
        let translator = Arc::new(Recorder::default());
        let mut captioner = Captioner::new(Some(translator as _));
        let mut state = state();
        for phase in [Phase::Recording, Phase::Idle] {
            enter(&mut state, phase, 1, None);
            captioner.follow(&state, || Box::new(|_| {}), Instant::now());
        }
        let late = TranslationEvent::Unavailable(Unavailable::NotWorking);
        captioner.hear(late, Instant::now());
        let view = captioner.view(Presentation::Visible, Instant::now()).0;
        assert!(!view.says_unavailable);
    }

    /// A model that loads when the test says so, and writes down the lines it translates.
    struct Scripted {
        gate: Receiver<Result<(), Unavailable>>,
        done: Sender<String>,
    }

    impl Engine for Scripted {
        fn load(&mut self, limit: &Limit) -> Result<(), Unavailable> {
            let answer = self.gate.recv_timeout(limit.left());
            answer.unwrap_or(Err(Unavailable::NotWorking))
        }

        fn answer(
            &mut self,
            _: &str,
            user: &str,
            _: &Limit,
            _: &mut dyn FnMut(&str),
        ) -> Result<UserText, Failure> {
            let line = user.rsplit_once("\nLINE: ").unwrap().1;
            self.done.send(line.into()).unwrap();
            Ok(format!("VI {line}").into())
        }

        fn release(&mut self) {
            self.done.send("release".into()).unwrap();
        }
    }

    struct Rig {
        captioner: Captioner,
        state: State,
        events: (Sender<TranslationEvent>, Receiver<TranslationEvent>),
        load: Sender<Result<(), Unavailable>>,
        done: Receiver<String>,
    }

    impl Rig {
        fn new() -> Self {
            let ((load, gate), (done, lines)) = (mpsc::channel(), mpsc::channel());
            let worker = CaptionWorker::new(Scripted { gate, done }).unwrap();
            Self {
                captioner: Captioner::new(Some(Arc::new(worker))),
                state: state(),
                events: mpsc::channel(),
                load,
                done: lines,
            }
        }

        fn enter(&mut self, phase: Phase, line: Option<&str>) {
            enter(&mut self.state, phase, 1, line);
            let events = self.events.0.clone();
            let sink = || -> TranslateSink { Box::new(move |event| drop(events.send(event))) };
            self.captioner.follow(&self.state, sink, Instant::now());
        }

        fn warm_up(&mut self) {
            let events = self.events.0.clone();
            let sink = || -> TranslateSink { Box::new(move |event| drop(events.send(event))) };
            self.captioner.warm_up(&self.state, sink);
        }

        /// Passes the next event of the translator on, like the main thread of the app.
        fn hear(&mut self) -> TranslationEvent {
            let event = self.events.1.recv_timeout(SOON).unwrap();
            self.captioner.hear(event.clone(), Instant::now());
            event
        }

        fn view(&mut self) -> CaptionView {
            self.captioner.view(Presentation::Visible, Instant::now()).0
        }
    }

    const SOON: Duration = Duration::from_secs(5);

    #[test]
    fn a_slow_load_is_told_and_every_sentence_of_a_burst_is_translated() {
        let mut rig = Rig::new();
        rig.enter(Phase::Preparing, None);
        rig.enter(
            Phase::Recording,
            Some("We ship it on Monday. Then we test it all. Nobody works on Friday."),
        );
        let view = rig.view();
        assert!(view.prepares && !view.says_unavailable);
        let shown = read_now(&view).english.as_str();
        assert_eq!(shown, "Nobody works on Friday.", "English does not wait");

        rig.load.send(Ok(())).unwrap();
        assert_eq!(rig.hear(), TranslationEvent::Ready);
        assert!(!rig.view().prepares);
        for (index, text) in [
            (2, "Nobody works on Friday."),
            (1, "Then we test it all."),
            (0, "We ship it on Monday."),
        ] {
            let TranslationEvent::Translated { line, text: answer } = rig.hear() else {
                panic!("not translated: {text}");
            };
            assert_eq!(line.sentence, index);
            assert_eq!(answer.as_str(), format!("VI {text}"));
        }
        let view = rig.view();
        let all = |it: &Arc<Caption>| matches!(it.vietnamese, Vietnamese::Text(_));
        assert!(view.sentences.iter().all(all));
        rig.enter(Phase::Stopping, None);
        rig.enter(Phase::Idle, None);
        rig.captioner.finish(Generation(1), None, Instant::now());
        let mut done = Vec::new();
        while done.last().map(String::as_str) != Some("release") {
            done.push(rig.done.recv_timeout(SOON).unwrap());
        }
        assert_eq!(done.len(), 5, "the warm-up, three sentences, the release");
    }

    #[test]
    fn an_early_load_is_given_back_at_once() {
        let mut rig = Rig::new();
        rig.warm_up();
        rig.enter(Phase::Idle, None);
        rig.load.send(Ok(())).unwrap();
        assert_eq!(rig.hear(), TranslationEvent::Ready);
        let done: Vec<_> = (0..2)
            .map(|_| rig.done.recv_timeout(SOON).unwrap())
            .collect();
        assert_eq!(done[1], "release", "after the line that warms it up");
    }

    #[test]
    fn a_meeting_that_starts_takes_the_early_load_over() {
        let mut rig = Rig::new();
        rig.warm_up();
        rig.enter(Phase::Preparing, None);
        rig.enter(Phase::Recording, Some("We ship it on Monday."));
        assert!(rig.view().prepares);
        rig.load.send(Ok(())).unwrap(); // only one load gets an answer
        assert_eq!(rig.hear(), TranslationEvent::Ready);
        assert!(!rig.view().prepares);
        assert!(matches!(rig.hear(), TranslationEvent::Translated { .. }));
    }

    #[test]
    fn without_vietnamese_nothing_loads_early() {
        let translator = Arc::new(Recorder::default());
        let mut captioner = Captioner::new(Some(Arc::clone(&translator) as _));
        let mut state = state();
        captioner.warm_up(&state, || Box::new(|_| {}));
        state.preferences.captions.vietnamese = false;
        captioner.follow(&state, || Box::new(|_| {}), Instant::now());
        captioner.warm_up(&state, || Box::new(|_| {}));
        assert_eq!(translator.take(), ["prepare", "release"]);
    }

    #[test]
    fn a_missing_model_is_told_and_english_goes_on() {
        let mut rig = Rig::new();
        rig.load.send(Err(Unavailable::NoModel)).unwrap();
        rig.enter(Phase::Recording, None);
        let missing = TranslationEvent::Unavailable(Unavailable::NoModel);
        assert_eq!(rig.hear(), missing);
        rig.enter(Phase::Recording, Some("We ship it on Monday."));
        let view = rig.view();
        assert!(view.says_unavailable && !view.prepares);
        let caption = read_now(&view);
        assert_eq!(caption.english.as_str(), "We ship it on Monday.");
        assert!(!view.translates && caption.translation().is_none());
    }
}
