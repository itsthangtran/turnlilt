//! Sentences that a pause cut in two.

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
    // It is not written over the old one word by word.
    let (line, text) = (request.line, "Cần người biết".into());
    rig.hear(TranslationEvent::Partial { line, text });
    assert_eq!(rig.shows(), before);
    rig.translate(2, "Cần người biết cả hai.");
    assert_eq!(rig.shows(), "Cần người biết cả hai.");
    let view = rig.view();
    assert_eq!(view.sentences.len(), 1);
    assert_eq!(view.sentences[0].english.as_str(), BOTH);
    assert_eq!(view.sentences[0].id.segment, SegmentId(1), "its place");
    assert_eq!(view.sentences[0].joined.len(), 1);

    // It has changed once, so what goes on from it changes nothing more.
    let request = rig.finish(3, "to help us.");
    assert_eq!(request.text.as_str(), "to help us.");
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
    // The live view still empties.
    assert_eq!(rig.run(60_000).last().unwrap().1, "");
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
fn a_part_that_may_be_a_sentence_keeps_its_own_translation() {
    let mut rig = Rig::new();
    rig.finish(1, "We moved the meeting.");
    rig.translate(1, "Mình dời cuộc họp.");
    rig.quiet();
    let request = rig.finish(2, "Because they were late.");
    assert_eq!(request.text.as_str(), "Because they were late.");
    assert_eq!(rig.shows(), "Mình dời cuộc họp. | ~Because they were late.");
    let (line, text) = (request.line, "Vì họ".into());
    rig.hear(TranslationEvent::Partial { line, text });
    assert_eq!(rig.shows(), "Mình dời cuộc họp vì họ");
    assert_eq!(rig.translate(2, "Vì họ trễ."), None);
    assert_eq!(rig.history(), ["Mình dời cuộc họp vì họ trễ."]);
    rig.captions.set_vietnamese(false);
    let view = rig.view();
    let english = "We moved the meeting because they were late.";
    assert_eq!(view.sentences[0].english.as_str(), english);
}

#[test]
fn only_direct_neighbors_are_joined() {
    // Nobody stands between, or an answer of the user, or a long silence, or no sign.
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
    // Two sentences that were spoken without a pause.
    let mut rig = Rig::new();
    rig.finish(1, "We need one more person. Who knows both systems?");
    assert_eq!(rig.view().sentences.len(), 2);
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
    // The second part is translated while the end of the first one is still open.
    let request = rig.answer(&busy).unwrap();
    rig.say(Source::SystemAudio, 2, "We need two more persons.", true);
    let next = rig.answer(&request);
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

/// Many meetings with pauses at random places, corrections and refusals. In the end each word is
/// there once, in its order, and so is its translation.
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
            if random(2) == 0 {
                rig.quiet();
            }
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
            // The final text can come after the next segment has begun.
            texts.extend(late.take());
            let end = (source, id, format!("{last} {two}"), true);
            if id < 12 && random(3) == 0 {
                late = Some(end);
            } else {
                texts.push(end);
            }
            for (source, id, text, is_final) in texts {
                let next = if !is_final && source == Source::SystemAudio && random(2) == 0 {
                    // The engine makes up a first word there, and drops it later.
                    let made_up = ["", "But "][random(2)];
                    rig.pause(id, &format!("{made_up}{text}"))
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
        // More sentences, so that each one that failed gets its other try.
        for id in 13..40 {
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
        // A refused correction leaves the made-up word.
        let shown: Vec<_> = shown.filter(|it| it != "vi" && it != "but").collect();
        assert_eq!(shown, said, "translations of meeting {meeting}");
    }
}

/// Without a pause the engine ended the sentence because it had heard the next words.
#[test]
fn a_weak_sign_joins_only_after_a_quiet() {
    for (after_quiet, count) in [(true, 1), (false, 2)] {
        let mut rig = Rig::new();
        rig.captions.set_vietnamese(false);
        rig.say(Source::SystemAudio, 1, "He told me yesterday.", true);
        rig.transcript.segments[0].at_pause = after_quiet;
        rig.say(
            Source::SystemAudio,
            2,
            "That two of their vans broke.",
            true,
        );
        assert_eq!(rig.view().sentences.len(), count);
    }
}

/// They began a sentence of their own in most places of the recorded calls.
#[test]
fn a_word_that_often_begins_a_sentence_joins_nothing() {
    for word in ["But", "For", "If", "Or", "Then", "Until", "When"] {
        let mut rig = Rig::new();
        rig.captions.set_vietnamese(false);
        rig.say(Source::SystemAudio, 1, "We wait for the answer.", true);
        rig.quiet();
        let next = format!("{word} some of them we have a plan.");
        rig.say(Source::SystemAudio, 2, &next, true);
        assert_eq!(rig.view().sentences.len(), 2, "{word}");
    }
}

/// Most sentences after one were new ones in recorded meetings.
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
        rig.quiet();
        let next = rig.finish(2, rest);
        assert_eq!(next.text.as_str(), rest);
        rig.answer(&next);
        let expected = [
            "vi We need one more person,".to_owned(),
            format!("vi {rest}"),
        ];
        assert_eq!(rig.history(), expected);
    }
    // Without any mark the engine had not heard an end.
    let mut rig = Rig::new();
    rig.captions.set_vietnamese(false);
    rig.say(Source::SystemAudio, 1, "We need one more person", true);
    rig.say(Source::SystemAudio, 2, "The first one waits.", true);
    assert_eq!(rig.view().sentences.len(), 1);
}
