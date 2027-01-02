//! Brings the captions, the project that the user chose and what answers his questions together.
//! [`Answers`] decides when something may be sent. Runs on the main thread, and nothing here waits.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use turnlilt_core::answers::{AnswerEvent, AnswerSink, AnswerView, Answerer, Answers, talk_before};
use turnlilt_core::captions::{Caption, CaptionId};
use turnlilt_core::session::Phase;
use turnlilt_core::{State, UserText};

use crate::panel_content::{AnswerAction, AnswerCard};

/// What a button of the card does outside Turnlilt.
#[derive(Clone, PartialEq, Eq)]
pub enum Outside {
    Copy(UserText),
    ShowFile { folder: PathBuf, file: PathBuf },
}

impl fmt::Debug for Outside {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Copy(text) => f.debug_tuple("Copy").field(text).finish(),
            Self::ShowFile { .. } => f.debug_struct("ShowFile").finish_non_exhaustive(),
        }
    }
}

#[derive(Default)]
pub struct Answering {
    answers: Answers,
    answerer: Option<Arc<dyn Answerer>>,
    listens: bool,
    folder: Option<PathBuf>,
    source_missing: bool,
    is_turned_off: bool,
}

impl Answering {
    /// Without an `answerer` nothing can be asked, and the panel offers nothing.
    pub fn new(answerer: Option<Arc<dyn Answerer>>) -> Self {
        Self {
            answerer,
            ..Self::default()
        }
    }

    /// The user turned answers off. That holds from now on, whatever the store says, until
    /// [`Self::allow`].
    pub const fn turn_off(&mut self) {
        self.is_turned_off = true;
    }

    /// The store has what the user chose last, so that it decides again.
    pub const fn allow(&mut self) {
        self.is_turned_off = false;
    }

    pub const fn is_turned_off(&self) -> bool {
        self.is_turned_off
    }

    /// Follows the newest state. `sink` is what the answerer answers to.
    pub fn follow(&mut self, state: &State, sink: impl FnOnce() -> AnswerSink) {
        let Some(answerer) = &self.answerer else {
            return;
        };
        if !self.listens {
            answerer.listen(sink());
            self.listens = true;
        }
        let meeting = &state.meeting;
        let recording = (meeting.phase == Phase::Recording).then_some(meeting.generation);
        let project = state.preferences.answers.project_to_ask();
        let project = project.filter(|_| !self.is_turned_off);
        self.folder = project.as_ref().map(|it| it.code.clone());
        if self.answers.follow(recording, project) {
            answerer.forget();
            self.source_missing = false;
        }
    }

    /// The user wants an answer to this sentence.
    pub fn find(&mut self, caption: &Caption, state: &State, now: Instant) {
        let transcript = state.transcript.as_deref();
        let talk = transcript.map(|it| talk_before(it, caption.id.segment, &caption.english));
        let instruction = state.preferences.answers.instruction.clone();
        self.source_missing = false;
        let sentence = caption.english.clone();
        let talk = talk.unwrap_or_default();
        let question = self.answers.find(sentence, talk, instruction, now);
        if let (Some(answerer), Some(question)) = (&self.answerer, question) {
            answerer.ask(question);
        }
    }

    /// A button of the card. Returns what is left to do for it.
    pub fn press(&mut self, action: AnswerAction) -> Option<Outside> {
        self.source_missing = false;
        match action {
            AnswerAction::Stop => {
                if self.answers.stop() {
                    self.stop_request();
                }
            }
            AnswerAction::Close => {
                if self.answers.close() {
                    self.stop_request();
                }
            }
            AnswerAction::Copy => {
                if let AnswerView::Ready { wording, .. } = self.answers.view() {
                    return Some(Outside::Copy(wording.english.clone()));
                }
            }
            AnswerAction::Source(index) => {
                if let AnswerView::Ready { facts, .. } = self.answers.view() {
                    let file = facts.proofs.get(index)?.file.clone();
                    let folder = self.folder.clone()?;
                    return Some(Outside::ShowFile { folder, file });
                }
            }
        }
        None
    }

    /// The Finder could not show the source that the user chose.
    pub const fn source_is_missing(&mut self) {
        self.source_missing = true;
    }

    pub fn hear(&mut self, event: AnswerEvent) {
        self.answers.hear(event);
    }

    pub fn card(&self, now: Instant) -> AnswerCard {
        AnswerCard {
            is_possible: self.answerer.is_some() && self.answers.is_possible(),
            view: self.answers.view().clone(),
            seconds: self.looked_for(now).map_or(0, |it| it.as_secs()),
            source_missing: self.source_missing,
        }
    }

    /// When the card says another number of seconds.
    pub fn until_next_second(&self, now: Instant) -> Option<Duration> {
        let begun = u64::from(self.looked_for(now)?.subsec_nanos());
        Some(Duration::from_nanos(1_000_000_000 - begun))
    }

    fn looked_for(&self, now: Instant) -> Option<Duration> {
        match self.answers.view() {
            AnswerView::Looking { since, .. } => Some(now.saturating_duration_since(*since)),
            _ => None,
        }
    }

    /// Ends the request that runs, and has the copy of the project deleted.
    pub fn release(&mut self) {
        if let Some(answerer) = self.answerer.take() {
            answerer.forget();
        }
        *self = Self::default();
    }

    fn stop_request(&self) {
        if let Some(answerer) = &self.answerer {
            answerer.stop();
        }
    }
}

/// The sentence that now has this number, also as a part of a longer one.
pub fn caption(sentences: &[Arc<Caption>], id: CaptionId) -> Option<&Caption> {
    let has = |it: &&Arc<Caption>| it.id == id || it.joined.contains(&id);
    sentences.iter().rev().find(has).map(|it| &**it)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use turnlilt_core::Core;
    use turnlilt_core::answers::{
        AnswerId, AnswerProblem, Certainty, Facts, Proof, Question, SpeakingStyle, Wording,
    };
    use turnlilt_core::captions::Vietnamese;
    use turnlilt_core::notes::{Project, ProjectId};
    use turnlilt_core::session::{Generation, Source};
    use turnlilt_core::transcript::{Segment, SegmentId, TranscriptView};

    use super::*;

    #[derive(Debug, PartialEq)]
    enum Call {
        Listen,
        Ask(Question),
        Stop,
        Forget,
    }

    #[derive(Default)]
    struct Recorder(Mutex<Vec<Call>>);

    impl Recorder {
        fn note(&self, call: Call) {
            self.0.lock().unwrap().push(call);
        }

        fn take(&self) -> Vec<Call> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
    }

    impl Answerer for Recorder {
        fn listen(&self, _: AnswerSink) {
            self.note(Call::Listen);
        }

        fn ask(&self, question: Question) {
            self.note(Call::Ask(question));
        }

        fn stop(&self) {
            self.note(Call::Stop);
        }

        fn forget(&self) {
            self.note(Call::Forget);
        }
    }

    const SECOND: i64 = 1_000_000_000;

    fn said(id: u64, source: Source, second: i64, text: &str) -> Segment {
        Segment {
            id: SegmentId(id),
            source,
            revision: 1,
            start_frame: 0,
            end_frame: 10,
            start_ns: second * SECOND,
            end_ns: (second + 2) * SECOND,
            text: text.into(),
            language: None,
            is_final: true,
            at_pause: false,
        }
    }

    fn recording(generation: u64) -> State {
        let profile = tempfile::tempdir().unwrap();
        let mut state = (*Core::open(profile.path()).unwrap().state()).clone();
        state.meeting.phase = Phase::Recording;
        state.meeting.generation = Generation(generation);
        state.transcript = Some(Arc::new(TranscriptView {
            segments: vec![
                said(1, Source::SystemAudio, 0, "Too long ago."),
                said(2, Source::SystemAudio, 300, "Now the tracker."),
                said(3, Source::Microphone, 304, "Sure."),
                said(4, Source::SystemAudio, 308, "How many tries?"),
                said(5, Source::SystemAudio, 312, "After the question."),
            ],
            ..TranscriptView::default()
        }));
        let answers = &mut state.preferences.answers;
        answers.projects = vec![Project {
            id: ProjectId([1; 16]),
            name: "Parcel tracker".into(),
            code: Some("/made-up/parcel".into()),
            style: Some(SpeakingStyle::Professional),
        }];
        answers.is_on = true;
        answers.chosen = Some(ProjectId([1; 16]));
        answers.instruction = "Say pickup, not delivery.".into();
        state
    }

    fn question() -> Caption {
        Caption {
            id: CaptionId {
                segment: SegmentId(4),
                sentence: 0,
            },
            joined: Vec::new(),
            english: "How many tries?".into(),
            vietnamese: Vietnamese::None,
        }
    }

    fn started(state: &State) -> (Answering, Arc<Recorder>) {
        let recorder = Arc::new(Recorder::default());
        let mut answering = Answering::new(Some(Arc::clone(&recorder) as _));
        answering.follow(state, || Box::new(|_| {}));
        assert_eq!(recorder.take(), [Call::Listen, Call::Forget]);
        (answering, recorder)
    }

    fn answered(answering: &mut Answering, id: AnswerId) {
        let facts = Facts {
            meant: "How many tries?".into(),
            certainty: Certainty::FoundInCode,
            points: Vec::new(),
            proofs: vec![Proof {
                file: "src/notify.ts".into(),
                line: 5,
                quote: "retries: 2".into(),
            }],
        };
        answering.hear(AnswerEvent::Found(id, Arc::new(facts)));
        let wording = Wording {
            style: SpeakingStyle::Professional,
            english: "Three times.".into(),
            vietnamese: "Ba lần.".into(),
        };
        answering.hear(AnswerEvent::Worded(id, wording));
    }

    #[test]
    fn a_click_asks_at_once_and_the_switch_ends_it() {
        let now = Instant::now();
        let first = recording(1);
        let (mut answering, recorder) = started(&first);
        answering.find(&question(), &first, now);
        let [Call::Ask(asked)] = &recorder.take()[..] else {
            panic!("no question");
        };
        let talk: Vec<_> = asked.talk.iter().map(|it| it.text.as_str()).collect();
        assert_eq!(talk, ["Now the tracker.", "Sure."]);
        assert_eq!(asked.sentence.as_str(), "How many tries?");
        assert_eq!(asked.folder, PathBuf::from("/made-up/parcel"));
        assert_eq!(asked.style, SpeakingStyle::Professional);
        assert_eq!(asked.instruction.as_str(), "Say pickup, not delivery.");
        assert!(matches!(
            answering.card(now).view,
            AnswerView::Looking { .. }
        ));

        let mut off = recording(1);
        off.preferences.answers.is_on = false;
        answering.follow(&off, || unreachable!("it listens already"));
        assert_eq!(recorder.take(), [Call::Forget], "the request ends");
        let card = answering.card(now);
        assert!(!card.is_possible && card.view == AnswerView::Closed);
        answering.find(&question(), &off, now);
        assert_eq!(recorder.take(), [], "nothing is asked while it is off");
        answering.follow(&first, || unreachable!());
        assert!(answering.card(now).is_possible);
        assert_eq!(recorder.take(), [Call::Forget]);

        let next = recording(2);
        answering.follow(&next, || unreachable!("it listens already"));
        assert_eq!(recorder.take(), [Call::Forget]);
        assert_eq!(answering.card(now).view, AnswerView::Closed);

        let mut stopped = recording(2);
        stopped.meeting.phase = Phase::Stopping;
        answering.follow(&stopped, || unreachable!());
        assert!(!answering.card(now).is_possible);
        assert_eq!(answering.card(now).view, AnswerView::Closed);
        assert_eq!(recorder.take(), [Call::Forget]);
    }

    #[test]
    fn the_buttons_of_an_answer_do_what_they_say() {
        let now = Instant::now();
        let state = recording(1);
        let (mut answering, recorder) = started(&state);
        answering.find(&question(), &state, now);
        let later = now + Duration::from_millis(8300);
        assert_eq!(answering.card(later).seconds, 8);
        let left = answering.until_next_second(later);
        assert_eq!(left, Some(Duration::from_millis(700)));
        answered(&mut answering, AnswerId(1));
        assert_eq!(answering.until_next_second(later), None);
        recorder.take();

        let copied = answering.press(AnswerAction::Copy);
        assert_eq!(copied, Some(Outside::Copy("Three times.".into())));
        let shown = answering.press(AnswerAction::Source(0));
        let file = Outside::ShowFile {
            folder: "/made-up/parcel".into(),
            file: "src/notify.ts".into(),
        };
        assert_eq!(shown, Some(file));
        let printed = format!("{shown:?}");
        assert!(!printed.contains("parcel") && !printed.contains("notify"));
        assert_eq!(answering.press(AnswerAction::Source(1)), None);
        answering.source_is_missing();
        assert!(answering.card(now).source_missing);
        answering.press(AnswerAction::Copy);
        assert!(!answering.card(now).source_missing);
        answering.press(AnswerAction::Close);
        assert_eq!(recorder.take(), [], "nothing runs");

        answering.find(&question(), &state, now);
        answering.press(AnswerAction::Stop);
        assert!(matches!(recorder.take()[..], [Call::Ask(_), Call::Stop]));
        answering.hear(AnswerEvent::Failed(AnswerId(2), AnswerProblem::NotWorking));
        let view = answering.card(now).view;
        assert!(matches!(view, AnswerView::Stopped { .. }), "a late result");
    }

    #[test]
    fn an_app_that_cannot_answer_offers_nothing() {
        let mut answering = Answering::new(None);
        answering.follow(&recording(1), || unreachable!("nobody answers"));
        assert!(!answering.card(Instant::now()).is_possible);
    }

    #[test]
    fn a_sentence_is_found_after_it_became_part_of_another() {
        let mut whole = question();
        let end = CaptionId {
            segment: SegmentId(5),
            sentence: 0,
        };
        whole.joined.push(end);
        let sentences = [Arc::new(whole)];
        assert_eq!(caption(&sentences, end), Some(&*sentences[0]));
        let other = CaptionId {
            segment: SegmentId(9),
            sentence: 0,
        };
        assert_eq!(caption(&sentences, other), None);
    }
}
