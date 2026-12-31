use super::*;

const FIRST: &str = "We need one more person.";
const REST: &str = "Who knows both systems.";
const BOTH: &str = "We need one more person who knows both systems.";

#[test]
fn the_translation_of_both_parts_takes_the_place_of_the_first_one_once() {
    let mut rig = Rig::new();
    rig.finish(1, FIRST);
    rig.translate(1, "Cần người.");
    let request = rig.finish(2, REST);
    assert_eq!(request.text.as_str(), BOTH);
    assert!(request.context.is_empty(), "not the first part again");
    let before = "Cần người. | ~Who knows both systems.";
    assert_eq!(rig.shows(), before);
    let (line, text) = (request.line, "Cần người biết".into());
    rig.hear(TranslationEvent::Partial { line, text });
    assert_eq!(rig.shows(), before, "not word by word");
    rig.translate(2, "Cần người biết cả hai.");
    assert_eq!(rig.shows(), "Cần người biết cả hai.");
    let view = rig.view();
    assert_eq!(view.sentences.len(), 1);
    assert_eq!(view.sentences[0].english.as_str(), BOTH);
    assert_eq!(view.sentences[0].id.segment, SegmentId(1), "its place");
    assert_eq!(view.sentences[0].joined.len(), 1);

    let request = rig.finish(3, "to help us.");
    let alone = "to help us.";
    assert_eq!(request.text.as_str(), alone, "the line has changed once");
    let (line, text) = (request.line, "Để".into());
    rig.hear(TranslationEvent::Partial { line, text });
    assert_eq!(rig.shows(), "Cần người biết cả hai để");
    rig.translate(3, "Để giúp.");
    assert_eq!(rig.history(), ["Cần người biết cả hai để giúp."]);
}

#[test]
fn parts_that_wait_together_are_one_request() {
    let mut rig = Rig::new();
    let busy = rig.finish(1, "The first one takes long.");
    rig.say(Source::SystemAudio, 2, FIRST, true);
    rig.say(Source::SystemAudio, 3, REST, true);
    let request = rig.answer(&busy).unwrap();
    assert_eq!(request.text.as_str(), BOTH);
    assert_eq!(
        rig.answer(&request),
        None,
        "the first part is not asked again"
    );
    let expected = [
        "vi The first one takes long.".to_owned(),
        format!("vi {BOTH}"),
    ];
    assert_eq!(rig.history(), expected);
    let later = rig.run(60_000);
    assert_eq!(later.last().unwrap().1, "", "the live view still empties");
}

#[test]
fn a_translation_on_its_way_ends_before_the_one_for_both() {
    let mut rig = Rig::new();
    let first = rig.finish(1, FIRST);
    assert_eq!(rig.say(Source::SystemAudio, 2, REST, true), None);
    let both = rig.answer(&first).unwrap();
    assert_eq!(both.text.as_str(), BOTH);
    assert_eq!(rig.shows(), format!("vi {FIRST} | ~{REST}"));
    rig.answer(&both);
    assert_eq!(rig.shows(), format!("vi {BOTH}"));
}

#[test]
fn only_direct_neighbors_are_joined() {
    for (answer, silence, rest, count) in [
        ("", 0, REST, 1),
        ("Yes.", 0, REST, 2),
        ("", 4_000_000_000, REST, 2),
        ("", 0, "Android is next in line.", 2),
    ] {
        let mut rig = Rig::new();
        rig.captions.set_vietnamese(false);
        rig.say(Source::SystemAudio, 1, FIRST, true);
        rig.transcript.segments[0].end_ns -= silence;
        rig.say(Source::Microphone, 2, answer, true);
        rig.say(Source::SystemAudio, 3, rest, true);
        assert_eq!(
            rig.view().sentences.len(),
            count,
            "{answer} {silence} {rest}"
        );
    }
    let mut rig = Rig::new();
    rig.finish(1, "We need one more person. Who knows both systems?");
    assert_eq!(rig.view().sentences.len(), 2, "no pause cut them");
}

#[test]
fn a_translation_of_both_parts_is_kept_with_the_words_of_both() {
    let mut rig = Rig::new();
    rig.finish(1, FIRST);
    rig.translate(1, "Cần người.");
    rig.captions.take_whole();
    rig.finish(2, REST);
    rig.translate(2, "Cần người biết cả hai.");
    let whole = rig.captions.take_whole();
    assert_eq!(whole.len(), 1);
    let parts = whole[0].parts.iter().map(|it| it.english.as_str());
    assert_eq!(parts.collect::<Vec<_>>(), [FIRST, REST]);
}

#[test]
fn a_changed_first_part_drops_the_translation_of_both() {
    for is_answered in [true, false] {
        let mut rig = Rig::new();
        rig.finish(1, FIRST);
        rig.translate(1, "Cần người.");
        let both = rig.finish(2, REST);
        if is_answered {
            assert_eq!(rig.answer(&both), None);
        }
        let changed = "We need two more persons.";
        let mut next = rig.say(Source::SystemAudio, 1, changed, true);
        if !is_answered {
            assert_eq!(next, None, "one at a time");
            next = rig.answer(&both);
        }
        while let Some(request) = next {
            next = rig.answer(&request);
        }
        let expected = "vi We need two more persons who knows both systems.";
        assert_eq!(rig.history(), [expected], "answered: {is_answered}");
    }
}

#[test]
fn a_changed_first_part_drops_the_translation_of_all_three() {
    let mut rig = Rig::new();
    let busy = rig.finish(1, "The first one takes long.");
    rig.say(Source::SystemAudio, 2, &format!("{FIRST} And"), false);
    rig.say(Source::SystemAudio, 2, FIRST, false);
    rig.say(Source::SystemAudio, 3, REST, true);
    rig.say(Source::SystemAudio, 4, "to help us.", true);
    let all = rig.answer(&busy).unwrap();
    let text = "We need one more person who knows both systems to help us.";
    assert_eq!(all.text.as_str(), text);
    assert_eq!(rig.answer(&all), None);
    let mut next = rig.say(Source::SystemAudio, 2, "We need two more persons.", true);
    while let Some(request) = next {
        next = rig.answer(&request);
    }
    let expected = [
        "vi The first one takes long.",
        "vi We need two more persons who knows both systems to help us.",
    ];
    assert_eq!(rig.history(), expected);
}

#[test]
fn a_third_part_does_not_join_a_replacement_on_its_way() {
    let mut rig = Rig::new();
    rig.finish(1, FIRST);
    rig.translate(1, "Cần người.");
    let both = rig.finish(2, REST);
    assert_eq!(
        rig.say(Source::SystemAudio, 3, "to help us.", true),
        None,
        "one at a time"
    );
    let third = rig.answer(&both).unwrap();
    assert_eq!(third.text.as_str(), "to help us.");
}

#[test]
fn a_sentence_shows_whole_once_its_first_part_waited_long() {
    let mut rig = Rig::new();
    rig.finish(1, "The first one takes long.");
    rig.say(Source::SystemAudio, 2, FIRST, true);
    rig.wait(2000);
    rig.say(Source::SystemAudio, 3, REST, true);
    rig.wait(1000);
    let expected = format!("[The first one takes long.] | [{BOTH}]");
    assert_eq!(rig.shows(), expected);
}

#[test]
fn a_full_history_drops_both_parts_of_a_sentence_together() {
    let mut rig = Rig::new();
    rig.captions.set_vietnamese(false);
    rig.say(Source::SystemAudio, 1, FIRST, true);
    rig.say(Source::SystemAudio, 2, REST, true);
    let fills_all_but_one_line = "This is one more sentence. ".repeat(HISTORY - 1);
    rig.say(Source::SystemAudio, 3, &fills_all_but_one_line, true);
    let view = rig.view();
    assert_eq!(view.sentences.len(), HISTORY - 1);
    assert_eq!(view.sentences[0].id.segment, SegmentId(3));
}

#[test]
fn a_correction_of_the_second_part_loses_and_doubles_nothing() {
    let mut rig = Rig::new();
    rig.finish(1, FIRST);
    rig.translate(1, "Một.");
    let text = "Who knows both systems. And";
    let both = rig.say(Source::SystemAudio, 2, text, false).unwrap();
    rig.answer(&both);
    assert_eq!(rig.shows(), format!("vi {BOTH} | ~And"));
    let request = rig.finish(2, "Who knows both of them.");
    assert_eq!(request.text.as_str(), "Who knows both of them.");
    rig.hear(TranslationEvent::Translated {
        line: request.line,
        text: "Người biết cả hai.".into(),
    });
    let view = rig.view();
    assert_eq!(view.sentences.len(), 1);
    let english = "We need one more person who knows both of them.";
    assert_eq!(view.sentences[0].english.as_str(), english);
    assert_eq!(rig.history(), ["Một Người biết cả hai."]);
}

#[test]
fn an_answer_for_other_words_of_the_first_part_is_not_shown() {
    let mut rig = Rig::new();
    let busy = rig.finish(1, "The first one takes long.");
    let text = "We need one more person. And";
    rig.say(Source::SystemAudio, 2, text, false);
    rig.say(Source::SystemAudio, 3, REST, true);
    let second_part = rig.answer(&busy).unwrap();
    rig.say(Source::SystemAudio, 2, "We need two more persons.", true);
    let next = rig.answer(&second_part);
    let mut next = next.or_else(|| rig.captions.next_request());
    while let Some(request) = next {
        next = rig.answer(&request);
    }
    let history = rig.history();
    assert_eq!(history.len(), 2, "{history:?}");
    assert_eq!(
        history[1],
        "vi We need two more persons vi Who knows both systems."
    );
}

#[test]
fn a_corrected_line_does_not_change_a_second_time() {
    let mut rig = Rig::new();
    let text = "We need two persons. And";
    let request = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    rig.answer(&request);
    let request = rig.finish(1, FIRST);
    rig.answer(&request);
    let request = rig.finish(2, REST);
    assert_eq!(request.text.as_str(), REST);
}

#[test]
fn a_refused_sentence_is_asked_again_in_its_parts() {
    let mut rig = Rig::new();
    let busy = rig.finish(1, "The first one takes long.");
    rig.say(Source::SystemAudio, 2, FIRST, true);
    rig.say(Source::SystemAudio, 3, REST, true);
    let both = rig.answer(&busy).unwrap();
    let first = rig
        .hear(TranslationEvent::Failed { line: both.line })
        .unwrap();
    assert_eq!(first.text.as_str(), FIRST);
    let rest = rig.answer(&first).unwrap();
    assert_eq!(rest.text.as_str(), REST);
    assert_eq!(rig.answer(&rest), None);
    assert_eq!(
        rig.history()[1],
        format!("vi {FIRST} vi {REST}").replacen(". ", " ", 1)
    );
}

#[test]
fn someone_who_goes_on_and_on_gets_more_than_one_paragraph() {
    let mut rig = Rig::new();
    rig.captions.set_vietnamese(false);
    let part = "and so it goes on with ten words each time";
    for id in 1..=20 {
        rig.say(Source::SystemAudio, id, part, true);
    }
    let view = rig.view();
    let count = |it: &Arc<Caption>| it.english.as_str().split_whitespace().count();
    let words: Vec<_> = view.sentences.iter().map(count).collect();
    assert_eq!(words, [60, 60, 60, 20]);
}

#[test]
fn no_word_is_lost_or_doubled() {
    let mut state = 7_u64;
    let mut random = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        usize::try_from(state >> 33).unwrap() % below
    };
    let starts = ["Who", "and", "Because", "Android", "The", "to"];
    for meeting in 0..400 {
        let mut rig = Rig::new();
        let (mut request, mut refused) = (None::<TranslationRequest>, Vec::new());
        let mut late = None;
        for id in 1..=12 {
            let mut sentence = |part: usize| {
                let end = [".", ".", ",", "?"][random(4)];
                format!("{} w{id}x{part} runs here now{end}", starts[random(6)])
            };
            let (one, two, other) = (sentence(1), sentence(2), sentence(3));
            let source = if random(5) == 0 {
                Source::Microphone
            } else {
                Source::SystemAudio
            };
            let last = [&one, &other][random(2)];
            let mut texts = vec![(source, id, one.clone(), false)];
            texts.push((source, id, format!("{one} {two}"), false));
            texts.extend(late.take());
            let end = (source, id, format!("{last} {two}"), true);
            let ends_after_the_next_begins = id < 12 && random(3) == 0;
            if ends_after_the_next_begins {
                late = Some(end);
            } else {
                texts.push(end);
            }
            for (source, id, text, is_final) in texts {
                let next = if !is_final && source == Source::SystemAudio && random(2) == 0 {
                    let made_up_first_word = ["", "But "][random(2)];
                    rig.pause(id, &format!("{made_up_first_word}{text}"))
                } else {
                    rig.say(source, id, &text, is_final)
                };
                request = next.or(request);
                if random(2) == 0
                    && let Some(asked) = request.take()
                {
                    let line = asked.line;
                    request = if random(6) == 0 && !refused.contains(&line) {
                        refused.push(line);
                        rig.hear(TranslationEvent::Failed { line })
                    } else {
                        rig.answer(&asked)
                    };
                }
            }
        }
        let more_so_that_failed_ones_get_their_other_try = 13..40;
        for id in more_so_that_failed_ones_get_their_other_try {
            request = rig
                .say(
                    Source::SystemAudio,
                    id,
                    &format!("Number {id} is a new one."),
                    true,
                )
                .or(request);
            while let Some(asked) = request.take() {
                request = rig.answer(&asked);
            }
        }
        let said = rig.transcript.segments.iter();
        let said = said.filter(|it| it.source == Source::SystemAudio);
        let said: Vec<_> = said.flat_map(|it| words(it.text.as_str())).collect();
        let sentences = rig.view().sentences;
        let shown = sentences.iter().flat_map(|it| words(it.english.as_str()));
        assert_eq!(shown.collect::<Vec<_>>(), said, "meeting {meeting}");
        let shown = sentences.iter().filter_map(|it| it.translation());
        let shown = shown.flat_map(|it| words(it.as_str()));
        let made_up_in_a_draft_that_stayed = "but";
        let shown = shown.filter(|it| it != "vi" && it != made_up_in_a_draft_that_stayed);
        let shown: Vec<_> = shown.collect();
        assert_eq!(shown, said, "translations of meeting {meeting}");
    }
}

#[test]
fn a_word_that_mostly_begins_a_sentence_joins_nothing() {
    for word in [
        "And", "Because", "That", "So", "Where", "While", "But", "For", "If", "Or", "Then",
        "Until", "When",
    ] {
        let mut rig = Rig::new();
        rig.captions.set_vietnamese(false);
        rig.say(Source::SystemAudio, 1, "We wait for the answer.", true);
        let next = format!("{word} some of them we have a plan.");
        rig.say(Source::SystemAudio, 2, &next, true);
        assert_eq!(rig.view().sentences.len(), 2, "{word}");
    }
}

#[test]
fn a_comma_joins_nothing_and_ends_the_line_at_a_pause() {
    for rest in [
        "The first one waits.",
        "which is a lot.",
        "Because they were late.",
    ] {
        let mut rig = Rig::new();
        let first = rig.finish(1, "We need one more person,");
        assert_eq!(first.text.as_str(), "We need one more person,");
        rig.answer(&first);
        let next = rig.finish(2, rest);
        assert_eq!(next.text.as_str(), rest);
        rig.answer(&next);
        let expected = [
            "vi We need one more person,".to_owned(),
            format!("vi {rest}"),
        ];
        assert_eq!(rig.history(), expected);
    }
    let mut rig = Rig::new();
    rig.captions.set_vietnamese(false);
    rig.say(Source::SystemAudio, 1, "We need one more person", true);
    rig.say(Source::SystemAudio, 2, "The first one waits.", true);
    assert_eq!(rig.view().sentences.len(), 1, "no mark, so no end");
}
