//! Translations that are asked for before the end of the sentence is sure.

use super::*;

const TEXT: &str = "We can start the rollout.";

impl Rig {
    /// A text that was read in the first moment of a pause.
    pub(super) fn pause(&mut self, id: u64, text: &str) -> Option<TranslationRequest> {
        let confirmed = self.say(Source::SystemAudio, id, text, false);
        let of_segment = |it: &&mut Segment| it.id == SegmentId(id);
        let segment = self.transcript.segments.iter_mut().find(of_segment);
        let segment = segment.unwrap();
        segment.at_pause = true;
        segment.revision += 1;
        confirmed.or(self.follow())
    }

    fn part(&mut self, request: &TranslationRequest, text: &str) {
        let (line, text) = (request.line, text.into());
        assert_eq!(self.hear(TranslationEvent::Partial { line, text }), None);
    }
}

#[test]
fn an_early_answer_shows_when_its_words_are_confirmed() {
    let mut rig = Rig::new();
    let request = rig.pause(1, TEXT).unwrap();
    assert_eq!(request.text.as_str(), TEXT);
    let before = rig.view();
    rig.part(&request, "Mình có thể");
    assert_eq!(rig.view(), before, "nobody can see it");
    assert_eq!(rig.answer(&request), None);
    assert_eq!(rig.view(), before);
    assert!(before.sentences.is_empty());
    assert_eq!(rig.pause(1, TEXT), None, "the same words once");
    // Another case or sign is not another sentence.
    let next = rig.say(Source::SystemAudio, 1, "we can start, the rollout!", true);
    assert_eq!(next, None);
    assert_eq!(rig.shows(), format!("vi {TEXT}"));
}

#[test]
fn a_running_early_request_goes_on_for_the_confirmed_line() {
    let mut rig = Rig::new();
    let request = rig.pause(1, TEXT).unwrap();
    rig.part(&request, "Mình");
    let more = format!("{TEXT} And then");
    assert_eq!(rig.say(Source::SystemAudio, 1, &more, false), None);
    assert_eq!(rig.shows(), "Mình | ~And then");
    rig.part(&request, "Mình có thể");
    assert_eq!(rig.shows(), "Mình có thể | ~And then");
    assert_eq!(rig.answer(&request), None);
    assert_eq!(rig.shows(), format!("vi {TEXT} | ~And then"));
}

#[test]
fn an_early_answer_for_other_words_never_shows() {
    for answers_first in [true, false] {
        let mut rig = Rig::new();
        let early = rig.pause(1, TEXT).unwrap();
        let mut next = None;
        if answers_first {
            assert_eq!(rig.answer(&early), None);
            next = rig.say(
                Source::SystemAudio,
                1,
                "We can start the rollout now.",
                true,
            );
        } else {
            rig.part(&early, "Mình");
            let confirmed = rig.say(
                Source::SystemAudio,
                1,
                "We can start the rollout now.",
                true,
            );
            assert_eq!(confirmed, None, "one at a time");
            assert_eq!(rig.shows(), "~We can start the rollout now.");
            rig.part(&early, "Mình có");
            next = next.or(rig.answer(&early));
            assert_eq!(rig.shows(), "~We can start the rollout now.");
        }
        let request = next.expect("asked as usual");
        assert_eq!(request.text.as_str(), "We can start the rollout now.");
        rig.answer(&request);
        assert_eq!(rig.history(), ["vi We can start the rollout now."]);
    }
}

/// The engine often begins a text with a word that nobody said, and drops it later.
#[test]
fn an_early_answer_with_a_made_up_first_word_stays_until_the_right_one() {
    for answers_first in [true, false] {
        let mut rig = Rig::new();
        let early = rig.pause(1, &format!("But {TEXT}")).unwrap();
        let right = if answers_first {
            assert_eq!(rig.answer(&early), None);
            rig.say(Source::SystemAudio, 1, TEXT, true).unwrap()
        } else {
            rig.part(&early, "Nhưng");
            assert_eq!(rig.say(Source::SystemAudio, 1, TEXT, true), None);
            assert_eq!(rig.shows(), "Nhưng");
            rig.answer(&early).unwrap()
        };
        let draft = format!("vi But {TEXT}");
        assert_eq!(rig.shows(), draft);
        assert_eq!(right.text.as_str(), TEXT);
        rig.part(&right, "vi We");
        assert_eq!(rig.shows(), draft, "not word by word");
        assert_eq!(rig.answer(&right), None);
        assert_eq!(rig.history(), [format!("vi {TEXT}")]);

        // The line has changed once, so what goes on from it does not change it again.
        let next = rig.finish(2, "To the first ten teams.");
        assert_eq!(next.text.as_str(), "To the first ten teams.");
    }
}

#[test]
fn a_draft_that_is_right_is_no_change() {
    let mut rig = Rig::new();
    let early = rig.pause(1, &format!("So {TEXT}")).unwrap();
    rig.answer(&early);
    let right = rig.say(Source::SystemAudio, 1, TEXT, true).unwrap();
    let draft = rig.shows();
    let (line, text) = (right.line, draft.as_str().into());
    rig.hear(TranslationEvent::Translated { line, text });
    assert_eq!(rig.shows(), draft);
    let next = rig.finish(2, "To the first ten teams.");
    assert!(
        next.text
            .as_str()
            .ends_with("rollout to the first ten teams.")
    );
}

/// One replacement is for both reasons.
#[test]
fn a_draft_and_its_rest_are_replaced_together() {
    let mut rig = Rig::new();
    let early = rig.pause(1, &format!("But {TEXT}")).unwrap();
    rig.say(Source::SystemAudio, 1, TEXT, true);
    rig.say(Source::SystemAudio, 2, "To the first ten teams.", true);
    let both = rig.answer(&early).unwrap();
    let draft = format!("vi But {TEXT} | ~To the first ten teams.");
    assert_eq!(rig.shows(), draft, "it can be read until then");
    assert_eq!(
        both.text.as_str(),
        "We can start the rollout to the first ten teams."
    );
    assert_eq!(rig.answer(&both), None);
    assert_eq!(rig.history(), [format!("vi {}", both.text.as_str())]);
}

#[test]
fn a_word_with_a_meaning_never_keeps_the_early_answer() {
    for (early, last, keeps) in [
        ("We need 1 of ten vans.", "We need one of 10 vans.", true),
        ("So we need 2 vans.", "We need two vans.", true),
        ("We need 15 more vans.", "We need 50 more vans.", false),
        ("We need 1.5 more vans.", "We need 15 more vans.", false),
        (
            "We need two of ten vans.",
            "We need three of ten vans.",
            false,
        ),
        ("We can start it.", "We can not start it.", false),
        ("Not all of them start.", "All of them start.", false),
        ("Now all of them start.", "All of them start.", false),
        ("Tom can start it now.", "Tim can start it now.", false),
        ("We can start it.", "But we can start it.", false),
        ("But and so we start.", "So we start.", false),
    ] {
        let mut rig = Rig::new();
        let request = rig.pause(1, early).unwrap();
        rig.answer(&request);
        let right = rig.say(Source::SystemAudio, 1, last, true).unwrap();
        assert_eq!(right.text.as_str(), last);
        assert_eq!(rig.shows().starts_with("vi"), keeps, "{last}");
        // The words are never those of the early text for good.
        assert_eq!(rig.answer(&right), None);
        assert_eq!(rig.history(), [format!("vi {last}")]);
    }
}

#[test]
fn only_a_whole_sentence_is_asked_early_and_after_all_others() {
    let mut rig = Rig::new();
    for text in [
        "We can start the",
        "Yes. Okay then.",
        "We can start the rollout,",
    ] {
        assert_eq!(rig.pause(1, text), None, "{text}");
    }
    let running = rig.finish(1, "The first one takes long.");
    assert_eq!(rig.pause(2, TEXT), None, "one at a time");
    let waiting = rig.say(
        Source::SystemAudio,
        2,
        &format!("{TEXT} Android is the next one."),
        false,
    );
    assert_eq!(waiting, None);
    assert_eq!(
        rig.pause(2, &format!("{TEXT} Android is the next one.")),
        None
    );
    let next = rig.answer(&running).unwrap();
    assert_eq!(next.text.as_str(), TEXT, "the finished one first");
    let early = rig.answer(&next).unwrap();
    assert_eq!(early.text.as_str(), "Android is the next one.");
    let context = early.context.iter().map(|it| it.1.as_str());
    let expected = ["The first one takes long.", TEXT];
    assert_eq!(context.collect::<Vec<_>>(), expected);
    // Nothing early for a translator that does not work, or for nobody.
    rig.hear(TranslationEvent::Unavailable(Unavailable::NotWorking));
    rig.answer(&early);
    assert_eq!(rig.pause(3, "Another one is said here."), None);
    rig.hear(TranslationEvent::Ready);
    rig.captions.set_vietnamese(false);
    assert_eq!(rig.pause(3, "Another two are said here."), None);
}

#[test]
fn an_early_line_joins_the_one_before_it_once() {
    let mut rig = Rig::new();
    let first = rig.finish(1, "We need one more person.");
    rig.answer(&first);
    let both = rig.pause(2, "Who knows both systems.").unwrap();
    let text = "We need one more person who knows both systems.";
    assert_eq!(both.text.as_str(), text);
    rig.part(&both, "Cần");
    assert_eq!(rig.answer(&both), None);
    let waits = "vi We need one more person. | ~Who knows both systems.";
    assert_eq!(rig.shows(), waits);
    let next = rig.say(Source::SystemAudio, 2, "Who knows both systems.", true);
    assert_eq!(next, None);
    assert_eq!(rig.history(), [format!("vi {text}")]);
    // It has changed once.
    let next = rig.pause(3, "Who has some time for us.").unwrap();
    assert_eq!(next.text.as_str(), "Who has some time for us.");
}

/// The end of a cut segment can be confirmed with the next one, under another number.
#[test]
fn the_words_count_and_not_the_number() {
    let mut rig = Rig::new();
    let request = rig
        .pause(1, &format!("Android is the first one. {TEXT}"))
        .unwrap();
    let early = rig.answer(&request).unwrap();
    assert_eq!(early.text.as_str(), TEXT);
    assert_eq!(
        rig.say(Source::SystemAudio, 1, "Android is the first one.", true),
        None
    );
    assert_eq!(
        rig.say(Source::SystemAudio, 2, TEXT, true),
        None,
        "not again"
    );
    rig.part(&early, "Mình");
    assert_eq!(rig.shows(), "vi Android is the first one. | Mình");
    rig.answer(&early);
    assert_eq!(
        rig.shows(),
        format!("vi Android is the first one. | vi {TEXT}")
    );
}

/// Two failures in a row would make the translator say that it does not work.
#[test]
fn an_early_failure_is_the_first_try_of_the_line() {
    let mut rig = Rig::new();
    let early = rig.pause(1, TEXT).unwrap();
    assert_eq!(
        rig.hear(TranslationEvent::Failed { line: early.line }),
        None
    );
    assert_eq!(rig.say(Source::SystemAudio, 1, TEXT, true), None);
    assert_eq!(rig.shows(), format!("[{TEXT}!]"));
    let other = rig.finish(2, "Another one is said here.");
    let again = rig.answer(&other).unwrap();
    assert_eq!(again.text.as_str(), TEXT);
}

#[test]
fn nothing_early_is_in_a_log() {
    let mut rig = Rig::new();
    let early = rig.pause(1, TEXT).unwrap();
    rig.part(&early, "Bí mật");
    let running = format!("{:?}", rig.captions);
    rig.answer(&early);
    for text in [running, format!("{:?}", rig.captions)] {
        assert!(!text.contains("rollout") && !text.contains("mật"), "{text}");
    }
}

/// Otherwise a finished line could wait for two requests that nobody needs.
#[test]
fn a_pause_while_an_early_request_runs_gets_none() {
    let mut rig = Rig::new();
    let early = rig.pause(1, TEXT).unwrap();
    assert_eq!(rig.pause(1, "We can start the rollout today."), None);
    assert_eq!(rig.answer(&early), None);
    assert_eq!(rig.follow(), None, "the same pause");
    let next = rig
        .pause(1, "We can start the rollout today at noon.")
        .unwrap();
    assert_eq!(
        next.text.as_str(),
        "We can start the rollout today at noon."
    );
}

/// The right words were asked for already when the next part came.
#[test]
fn a_running_correction_does_not_change_a_line_that_goes_on() {
    let mut rig = Rig::new();
    let early = rig.pause(1, &format!("But {TEXT}")).unwrap();
    rig.answer(&early);
    let right = rig.say(Source::SystemAudio, 1, TEXT, true).unwrap();
    rig.say(Source::SystemAudio, 2, "To the first ten teams.", true);
    let both = rig.answer(&right).unwrap();
    let draft = format!("vi But {TEXT}");
    assert_eq!(rig.shows(), format!("{draft} | ~To the first ten teams."));
    assert_eq!(rig.answer(&both), None);
    assert_eq!(rig.history(), [format!("vi {}", both.text.as_str())]);
}

#[test]
fn a_draft_without_a_better_one_stays() {
    let mut rig = Rig::new();
    let early = rig.pause(1, &format!("But {TEXT}")).unwrap();
    rig.answer(&early);
    let right = rig.say(Source::SystemAudio, 1, TEXT, true).unwrap();
    let line = right.line;
    assert_eq!(rig.hear(TranslationEvent::Failed { line }), None);
    assert_eq!(rig.history(), [format!("vi But {TEXT}")]);
    let next = rig.finish(2, "Another one is said here.");
    assert_eq!(rig.answer(&next), None, "not asked again");
}

/// Someone reads the draft, but nothing of the next line yet.
#[test]
fn a_draft_is_corrected_after_the_lines_that_have_nothing() {
    let mut rig = Rig::new();
    let early = rig.pause(1, &format!("But {TEXT}")).unwrap();
    rig.say(Source::SystemAudio, 1, TEXT, true);
    rig.say(Source::SystemAudio, 2, "Another one is said here.", true);
    let next = rig.answer(&early).unwrap();
    assert_eq!(next.text.as_str(), "Another one is said here.");
    assert_eq!(rig.answer(&next).unwrap().text.as_str(), TEXT);
}

/// A line that failed gets its other try before a draft is corrected.
#[test]
fn a_draft_that_waits_stays_when_the_next_part_comes() {
    let mut rig = Rig::new();
    let failed = rig.finish(1, "The first one takes long.");
    rig.hear(TranslationEvent::Failed { line: failed.line });
    let early = rig.pause(2, &format!("But {TEXT}")).unwrap();
    rig.answer(&early);
    let again = rig.say(Source::SystemAudio, 2, TEXT, true).unwrap();
    assert_eq!(again.line, failed.line);
    rig.say(Source::SystemAudio, 3, "To the first ten teams.", true);
    let draft = format!("vi But {TEXT} | ~To the first ten teams.");
    assert!(rig.shows().ends_with(&draft), "{}", rig.shows());
    let both = rig.answer(&again).unwrap();
    assert_eq!(rig.answer(&both), None);
    assert_eq!(rig.history()[1], format!("vi {}", both.text.as_str()));
}
