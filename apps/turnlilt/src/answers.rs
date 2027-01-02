//! Brings the captions, the project that the user chose and what answers his questions together.
//! [`Answers`] decides when something may be sent. Runs on the main thread, and nothing here waits.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use turnlilt_core::answers::{
    AnswerEvent, AnswerSink, AnswerView, Answerer, Answers, Request, talk_before,
};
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
}

impl Answering {
    /// Without an `answerer` nothing can be asked, and the panel offers nothing.
    pub fn new(answerer: Option<Arc<dyn Answerer>>) -> Self {
        Self {
            answerer,
            ..Self::default()
        }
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
        let project = state.preferences.answers.project();
        if self.answers.follow(recording, project) {
            answerer.forget();
            self.source_missing = false;
        }
        self.folder = project.map(|it| it.folder.clone());
    }

    /// The user wants an answer to this sentence. Without his consent it is only shown what would be
    /// sent.
    pub fn find(&mut self, caption: &Caption, state: &State, now: Instant) {
        let transcript = state.transcript.as_deref();
        let talk = transcript.map(|it| talk_before(it, caption.id.segment, &caption.english));
        let instruction = state.preferences.answers.instruction.clone();
        self.source_missing = false;
        let sentence = caption.english.clone();
        let talk = talk.unwrap_or_default();
        let request = self.answers.find(sentence, talk, instruction, now);
        self.request(request);
    }

    /// A button of the card. Returns what is left to do for it.
    pub fn press(&mut self, action: AnswerAction, now: Instant) -> Option<Outside> {
        self.source_missing = false;
        match action {
            AnswerAction::Send => {
                let request = self.answers.agree(now);
                self.request(request);
            }
            AnswerAction::Style(style) => {
                let request = self.answers.reword(style);
                self.request(request);
            }
            AnswerAction::Stop => {
                if self.answers.stop() {
                    self.stop_request();
                }
            }
            AnswerAction::NotNow | AnswerAction::Close => {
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

    fn request(&self, request: Option<Request>) {
        match (&self.answerer, request) {
            (Some(answerer), Some(Request::Ask(question))) => answerer.ask(question),
            (Some(answerer), Some(Request::Reword(rewording))) => answerer.reword(rewording),
            _ => {}
        }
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
        AnswerId, AnswerProblem, Certainty, Facts, Project, ProjectId, Proof, Question, Rewording,
        SpeakingStyle, Wording,
    };
    use turnlilt_core::captions::Vietnamese;
    use turnlilt_core::session::{Generation, Source};
    use turnlilt_core::transcript::{Segment, SegmentId, TranscriptView};

    use super::*;

    #[derive(Debug, PartialEq)]
    enum Call {
        Listen,
        Ask(Question),
        Reword(Rewording),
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

        fn reword(&self, rewording: Rewording) {
            self.note(Call::Reword(rewording));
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
            id: ProjectId(1),
            name: "Parcel tracker".into(),
            folder: "/made-up/parcel".into(),
            style: SpeakingStyle::Professional,
        }];
        answers.chosen = Some(ProjectId(1));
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
    fn nothing_is_asked_before_the_user_agreed_in_this_meeting() {
        let now = Instant::now();
        let first = recording(1);
        let (mut answering, recorder) = started(&first);
        answering.find(&question(), &first, now);
        assert!(matches!(
            answering.card(now).view,
            AnswerView::Consent { .. }
        ));
        answering.press(AnswerAction::NotNow, now);
        answering.press(AnswerAction::Send, now);
        answering.press(AnswerAction::Style(SpeakingStyle::Casual), now);
        assert_eq!(answering.card(now).view, AnswerView::Closed);
        assert_eq!(recorder.take(), [], "nothing was asked");

        answering.find(&question(), &first, now);
        answering.press(AnswerAction::Send, now);
        let [Call::Ask(asked)] = &recorder.take()[..] else {
            panic!("no question");
        };
        let talk: Vec<_> = asked.talk.iter().map(|it| it.text.as_str()).collect();
        assert_eq!(talk, ["Now the tracker.", "Sure."]);
        assert_eq!(asked.sentence.as_str(), "How many tries?");
        assert_eq!(asked.folder, PathBuf::from("/made-up/parcel"));
        assert_eq!(asked.style, SpeakingStyle::Professional);
        assert_eq!(asked.instruction.as_str(), "Say pickup, not delivery.");
        answering.find(&question(), &first, now);
        assert!(matches!(recorder.take()[..], [Call::Ask(_)]), "no consent");

        let next = recording(2);
        answering.follow(&next, || unreachable!("it listens already"));
        assert_eq!(recorder.take(), [Call::Forget]);
        answering.find(&question(), &next, now);
        assert_eq!(recorder.take(), [], "a new meeting asks again");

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
        answering.press(AnswerAction::Send, now);
        let later = now + Duration::from_millis(8300);
        assert_eq!(answering.card(later).seconds, 8);
        let left = answering.until_next_second(later);
        assert_eq!(left, Some(Duration::from_millis(700)));
        answered(&mut answering, AnswerId(1));
        assert_eq!(answering.until_next_second(later), None);
        recorder.take();

        let copied = answering.press(AnswerAction::Copy, now);
        assert_eq!(copied, Some(Outside::Copy("Three times.".into())));
        let shown = answering.press(AnswerAction::Source(0), now);
        let file = Outside::ShowFile {
            folder: "/made-up/parcel".into(),
            file: "src/notify.ts".into(),
        };
        assert_eq!(shown, Some(file));
        let printed = format!("{shown:?}");
        assert!(!printed.contains("parcel") && !printed.contains("notify"));
        assert_eq!(answering.press(AnswerAction::Source(1), now), None);
        answering.source_is_missing();
        assert!(answering.card(now).source_missing);
        answering.press(AnswerAction::Style(SpeakingStyle::Casual), now);
        assert!(!answering.card(now).source_missing);
        assert!(matches!(recorder.take()[..], [Call::Reword(_)]));
        answering.press(AnswerAction::Close, now);
        assert_eq!(recorder.take(), [Call::Stop], "the new style is not wanted");

        answering.find(&question(), &state, now);
        answering.press(AnswerAction::Stop, now);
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
