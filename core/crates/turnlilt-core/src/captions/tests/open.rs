use super::*;

const LONG: &str = "The first one takes long.";
const FIRST: &str = "We need one more person.";
const REST: &str = "Who knows both systems.";
const BOTH: &str = "We need one more person who knows both systems.";
const NEXT: &str = "Android is the next one.";

impl Rig {
    fn call(&mut self, id: u64, text: &str, is_final: bool) -> Option<TranslationRequest> {
        self.say(Source::SystemAudio, id, text, is_final)
    }

    fn answer_all(&mut self, mut next: Option<TranslationRequest>) -> Vec<String> {
        let mut asked = Vec::new();
        while let Some(request) = next {
            asked.push(request.text.as_str().to_owned());
            next = self.answer(&request);
        }
        asked
    }
}

#[test]
fn the_lines_before_an_open_one_wait_while_two_segments_are_open() {
    for older_ends_first in [true, false] {
        let mut rig = Rig::new();
        let busy = rig.finish(1, LONG);
        rig.call(2, &format!("{FIRST} Who"), false);
        rig.partial(3, "Android");
        assert_eq!(rig.shows(), format!("~{FIRST} / Who / Android"));
        let finished = [format!("[{LONG}]"), format!("[{FIRST}]")];
        assert_eq!(rig.history(), finished);

        let older = (2, format!("{FIRST} {REST}"));
        let newer = (3, NEXT.to_owned());
        let (one, other) = if older_ends_first {
            (older, newer)
        } else {
            (newer, older)
        };
        rig.call(one.0, &one.1, true);
        if older_ends_first {
            assert_eq!(rig.shows(), format!("~{FIRST} / {REST} / Android"));
        } else {
            assert_eq!(rig.shows(), format!("~{FIRST} / Who / {NEXT}"));
            assert_eq!(rig.history(), finished);
        }
        rig.call(other.0, &other.1, true);
        assert_eq!(rig.shows(), format!("~{FIRST} / {REST} / {NEXT}"));

        assert_eq!(rig.answer_all(Some(busy)), [LONG, NEXT, REST, FIRST]);
        let expected = [LONG, FIRST, REST, NEXT].map(|it| format!("vi {it}"));
        assert_eq!(rig.history(), expected);
    }
}

#[test]
fn a_line_after_an_open_one_keeps_its_place_and_asks_for_no_past_moment() {
    let mut rig = Rig::new();
    rig.partial(1, "Who");
    let request = rig.finish(2, NEXT);
    let spoken = format!("~Who / {NEXT}");
    assert_eq!(rig.run(20_000), after(&[(0, &spoken)]));
    rig.answer(&request);
    assert_eq!(rig.shows(), spoken);
    let request = rig.finish(1, REST);
    assert_eq!(rig.shows(), format!("[{REST}] | vi {NEXT}"));
    rig.answer(&request);
    assert_eq!(rig.shows(), format!("vi {REST} | vi {NEXT}"));
}

#[test]
fn an_open_part_joins_only_with_its_final_words() {
    for begins_with in ["Who", "The"] {
        let mut rig = Rig::new();
        let busy = rig.finish(1, LONG);
        rig.call(2, FIRST, true);
        rig.partial(3, begins_with);
        rig.partial(4, "Android");
        let finished = [format!("[{LONG}]"), format!("[{FIRST}]")];
        assert_eq!(rig.history(), finished, "{begins_with}");
        rig.call(3, REST, true);
        assert_eq!(rig.answer_all(Some(busy)), [LONG, BOTH], "{begins_with}");
        assert_eq!(rig.shows(), format!("vi {LONG} | vi {BOTH} | ~Android"));
    }
}

#[test]
fn a_finished_part_is_translated_while_the_next_one_is_open() {
    let mut rig = Rig::new();
    let busy = rig.finish(1, LONG);
    rig.call(2, FIRST, true);
    rig.partial(3, "Who");
    rig.partial(4, "Android");
    assert_eq!(rig.answer_all(Some(busy)), [LONG, FIRST]);
    let request = rig.call(3, REST, true);
    assert_eq!(rig.answer_all(request), [BOTH]);
}

#[test]
fn finished_parts_after_an_open_line_are_one_request() {
    let mut rig = Rig::new();
    let busy = rig.finish(1, LONG);
    rig.partial(2, "Hm");
    rig.call(3, FIRST, true);
    rig.call(4, REST, true);
    assert_eq!(rig.answer_all(Some(busy)), [LONG, BOTH]);
}

#[test]
fn the_newest_open_line_is_asked_early_also_after_an_older_open_one() {
    let mut rig = Rig::new();
    rig.partial(1, "That was the last one.");
    let early = rig.pause(2, NEXT).unwrap();
    assert_eq!(early.text.as_str(), NEXT);
    assert_eq!(rig.answer(&early), None);
    assert_eq!(rig.call(2, NEXT, true), None, "not again");
    let request = rig.finish(1, "That was the last one.");
    rig.answer(&request);
    let expected = ["That was the last one.", NEXT].map(|it| format!("vi {it}"));
    assert_eq!(rig.history(), expected);
}

#[test]
fn an_open_line_without_words_after_all_holds_nothing_back() {
    let mut rig = Rig::new();
    rig.captions.set_vietnamese(false);
    rig.call(1, FIRST, true);
    rig.partial(2, "Hm");
    rig.call(3, REST, true);
    assert_eq!(rig.history(), [format!("[{FIRST}]")]);
    rig.transcript.segments.remove(1);
    rig.follow();
    assert_eq!(rig.history(), [format!("[{BOTH}]")]);
    assert_eq!(rig.shows(), format!("[{BOTH}]"));
}

#[test]
fn an_open_segment_of_the_microphone_changes_no_caption() {
    for microphone_opens_first in [true, false] {
        let mut rig = Rig::new();
        let busy = rig.finish(1, LONG);
        let (mine, call) = if microphone_opens_first {
            (2, 3)
        } else {
            (3, 2)
        };
        let mut open = [(mine, Source::Microphone), (call, Source::SystemAudio)];
        open.sort_by_key(|(id, _)| *id);
        for (id, source) in open {
            rig.say(source, id, &format!("{FIRST} Who"), false);
        }
        let waits = format!("~{LONG} / {FIRST} / Who");
        assert_eq!(rig.shows(), waits);
        rig.say(Source::Microphone, mine, "Mine.", true);
        assert_eq!(rig.shows(), waits);
        rig.call(call, &format!("{FIRST} {REST}"), true);
        assert_eq!(rig.answer_all(Some(busy)), [LONG, REST, FIRST]);
    }
}
