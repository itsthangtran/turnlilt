use super::*;
use crate::transcript::Segment;

fn project(id: i64) -> Project {
    Project {
        id: ProjectId(id),
        name: "Parcel tracker".into(),
        folder: format!("/projects/{id}").into(),
        style: SpeakingStyle::Professional,
    }
}

fn following(generation: u64, id: i64) -> Answers {
    let mut answers = Answers::default();
    assert!(answers.follow(Some(Generation(generation)), Some(&project(id))));
    answers
}

fn find(answers: &mut Answers) -> Option<Request> {
    answers.find("How often?".into(), Vec::new(), "".into(), Instant::now())
}

fn sent_id(request: Option<Request>) -> AnswerId {
    match request {
        Some(Request::Ask(question)) => question.id,
        other => panic!("not a question: {other:?}"),
    }
}

fn facts() -> Arc<Facts> {
    Arc::new(Facts {
        meant: "How often?".into(),
        certainty: Certainty::FoundInCode,
        points: vec!["Three times.".into()],
        proofs: Vec::new(),
    })
}

fn wording(style: SpeakingStyle) -> Wording {
    Wording {
        style,
        english: "Three times.".into(),
        vietnamese: "Ba lần.".into(),
    }
}

fn answer(answers: &mut Answers, id: AnswerId) {
    answers.hear(AnswerEvent::Sending(id));
    answers.hear(AnswerEvent::Found(id, facts()));
    answers.hear(AnswerEvent::Worded(
        id,
        wording(SpeakingStyle::Professional),
    ));
}

#[test]
fn nothing_goes_before_the_user_agrees_and_later_questions_go_at_once() {
    let mut answers = following(1, 1);
    assert_eq!(answers.agree(Instant::now()), None, "nothing was asked");
    assert_eq!(find(&mut answers), None);
    assert!(matches!(answers.view(), AnswerView::Consent { .. }));
    sent_id(answers.agree(Instant::now()));
    sent_id(find(&mut answers));
}

#[test]
fn not_now_gives_no_consent() {
    let mut answers = following(1, 1);
    find(&mut answers);
    assert!(!answers.close());
    assert_eq!(answers.agree(Instant::now()), None);
    assert_eq!(find(&mut answers), None);
}

#[test]
fn consent_ends_with_the_recording_the_project_and_its_folder() {
    let mut moved = project(1);
    moved.folder = "/projects/elsewhere".into();
    for (generation, next) in [
        (Some(2), Some(project(1))),
        (None, Some(project(1))),
        (Some(1), Some(project(2))),
        (Some(1), Some(moved)),
        (Some(1), None),
    ] {
        let mut answers = following(1, 1);
        find(&mut answers);
        let id = sent_id(answers.agree(Instant::now()));
        assert!(answers.follow(generation.map(Generation), next.as_ref()));
        answer(&mut answers, id);
        assert_eq!(answers.view(), &AnswerView::Closed, "a late answer");
        assert!(answers.follow(Some(Generation(1)), Some(&project(1))));
        assert_eq!(find(&mut answers), None, "asks again");
    }
}

#[test]
fn another_style_of_the_project_keeps_the_consent() {
    let mut answers = following(1, 1);
    find(&mut answers);
    answers.agree(Instant::now());
    let restyled = Project {
        style: SpeakingStyle::Casual,
        ..project(1)
    };
    assert!(!answers.follow(Some(Generation(1)), Some(&restyled)));
    match find(&mut answers) {
        Some(Request::Ask(question)) => assert_eq!(question.style, SpeakingStyle::Casual),
        other => panic!("not a question: {other:?}"),
    }
}

#[test]
fn nothing_can_be_asked_without_a_recording_or_a_project() {
    for (recording, project) in [(None, Some(project(1))), (Some(Generation(1)), None)] {
        let mut answers = Answers::default();
        let _ = answers.follow(recording, project.as_ref());
        assert!(!answers.is_possible());
        assert_eq!(find(&mut answers), None);
        assert_eq!(answers.view(), &AnswerView::Closed);
    }
}

#[test]
fn a_result_for_an_earlier_question_is_dropped() {
    let mut answers = following(1, 1);
    find(&mut answers);
    let old = sent_id(answers.agree(Instant::now()));
    let new = sent_id(find(&mut answers));
    answer(&mut answers, old);
    assert!(matches!(answers.view(), AnswerView::Looking { .. }));
    answer(&mut answers, new);
    assert!(matches!(answers.view(), AnswerView::Ready { .. }));
}

#[test]
fn a_stop_says_whether_something_may_have_gone() {
    for (sends, delivery) in [(false, Delivery::NotSent), (true, Delivery::MaySent)] {
        let mut answers = following(1, 1);
        find(&mut answers);
        let id = sent_id(answers.agree(Instant::now()));
        if sends {
            answers.hear(AnswerEvent::Sending(id));
        }
        assert!(answers.stop());
        let late = wording(SpeakingStyle::Professional);
        answers.hear(AnswerEvent::Found(id, facts()));
        answers.hear(AnswerEvent::Worded(id, late));
        let sentence = "How often?".into();
        assert_eq!(answers.view(), &AnswerView::Stopped { sentence, delivery });
    }
}

#[test]
fn a_sending_that_was_on_its_way_at_the_stop_still_counts() {
    let mut answers = following(1, 1);
    find(&mut answers);
    let id = sent_id(answers.agree(Instant::now()));
    assert!(answers.stop());
    answer(&mut answers, id);
    let (sentence, delivery) = ("How often?".into(), Delivery::MaySent);
    assert_eq!(answers.view(), &AnswerView::Stopped { sentence, delivery });
    assert!(!answers.stop());
}

#[test]
fn closing_ends_a_request_that_is_not_sent_yet() {
    let mut answers = following(1, 1);
    find(&mut answers);
    let id = sent_id(answers.agree(Instant::now()));
    assert!(answers.close());
    answer(&mut answers, id);
    assert_eq!(answers.view(), &AnswerView::Closed);
    assert!(!answers.close(), "nothing runs any more");
}

#[test]
fn another_style_keeps_the_facts_and_a_failure_keeps_the_words() {
    let mut answers = following(1, 1);
    find(&mut answers);
    let id = sent_id(answers.agree(Instant::now()));
    answer(&mut answers, id);
    assert_eq!(answers.reword(SpeakingStyle::Professional), None);
    let mut reword = |style| match answers.reword(style) {
        Some(Request::Reword(rewording)) => {
            assert_eq!(rewording.facts, facts());
            rewording.id
        }
        other => panic!("not a rewording: {other:?}"),
    };
    let earlier = reword(SpeakingStyle::Casual);
    let id = reword(SpeakingStyle::Natural);
    answers.hear(AnswerEvent::Worded(earlier, wording(SpeakingStyle::Casual)));
    let waits = |answers: &Answers| {
        matches!(
            answers.view(),
            AnswerView::Ready {
                next: Some(SpeakingStyle::Natural),
                ..
            }
        )
    };
    assert!(waits(&answers), "the style before the last click came late");
    answers.hear(AnswerEvent::Failed(id, AnswerProblem::TookTooLong));
    match answers.view() {
        AnswerView::Ready {
            wording: shown,
            next: None,
            style_failed: true,
            ..
        } => assert_eq!(shown, &wording(SpeakingStyle::Professional)),
        other => panic!("the answer is gone: {other:?}"),
    }
}

fn segment(id: u64, source: Source, seconds: (i64, i64), is_final: bool) -> Segment {
    Segment {
        id: SegmentId(id),
        source,
        revision: 1,
        start_frame: 0,
        end_frame: 1,
        start_ns: seconds.0 * 1_000_000_000,
        end_ns: seconds.1 * 1_000_000_000,
        text: id.to_string().into(),
        language: None,
        is_final,
        at_pause: false,
    }
}

#[test]
fn the_talk_is_finished_words_of_both_sides_from_the_three_minutes_before() {
    let transcript = TranscriptView {
        revision: 1,
        segments: vec![
            segment(1, Source::SystemAudio, (0, 99), true),
            segment(2, Source::SystemAudio, (110, 130), true),
            segment(4, Source::SystemAudio, (250, 260), false),
            segment(5, Source::SystemAudio, (290, 300), true),
            segment(6, Source::SystemAudio, (310, 320), true),
            segment(3, Source::Microphone, (200, 210), true),
            segment(7, Source::Microphone, (289, 314), true),
        ],
        gaps: Vec::new(),
    };
    let talk = talk_before(&transcript, SegmentId(5), &"5".into());
    let words: Vec<_> = talk.iter().map(|it| it.text.as_str()).collect();
    assert_eq!(words, ["2", "3"]);
    assert_eq!(talk[1].source, Source::Microphone);
    assert!(talk_before(&transcript, SegmentId(9), &"5".into()).is_empty());
}

#[test]
fn what_the_same_speaker_said_right_before_the_question_goes_with_it() {
    let mut asked = segment(1, Source::SystemAudio, (0, 9), false);
    asked.text = "The tracker is slow. How often does it try? I need to".into();
    let transcript = TranscriptView {
        revision: 1,
        segments: vec![asked],
        gaps: Vec::new(),
    };
    for (sentence, expected) in [
        ("How often does it try?", vec!["The tracker is slow."]),
        ("The tracker is slow.", vec![]),
        ("Corrected words.", vec![]),
    ] {
        let talk = talk_before(&transcript, SegmentId(1), &sentence.into());
        let words: Vec<_> = talk.iter().map(|it| it.text.as_str()).collect();
        assert_eq!(words, expected, "{sentence}");
    }
}

#[test]
fn debug_output_has_no_path_and_no_words() {
    let mut answers = following(1, 1);
    find(&mut answers);
    let request = answers.agree(Instant::now());
    let proof = Proof {
        file: "secret/file.rs".into(),
        line: 7,
        quote: "secret".into(),
    };
    let output = format!("{answers:?} {request:?} {proof:?}");
    for private in ["/projects", "Parcel", "How often", "secret"] {
        assert!(!output.contains(private), "{private} in {output}");
    }
}
