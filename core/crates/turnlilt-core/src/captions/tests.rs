mod early;
mod joined;
mod open;

use super::*;
use crate::caption::Unavailable;

struct Rig {
    captions: Captions,
    now: Instant,
    generation: Generation,
    transcript: TranscriptView,
    answers: u32,
}

impl Rig {
    fn new() -> Self {
        let mut captions = Captions::default();
        captions.set_vietnamese(true);
        Self {
            captions,
            now: Instant::now(),
            generation: Generation(1),
            transcript: TranscriptView::default(),
            answers: 0,
        }
    }

    fn wait(&mut self, millis: u64) {
        self.now += Duration::from_millis(millis);
    }

    fn say(
        &mut self,
        source: Source,
        id: u64,
        text: &str,
        is_final: bool,
    ) -> Option<TranslationRequest> {
        let id = SegmentId(id);
        let segments = &mut self.transcript.segments;
        let known = segments.iter().position(|segment| segment.id == id);
        let revision = known.map_or(0, |index| segments.remove(index).revision) + 1;
        segments.push(Segment {
            id,
            source,
            revision,
            start_frame: id.0 * 100,
            end_frame: id.0 * 100 + 50,
            start_ns: id.0.cast_signed() * 100,
            end_ns: id.0.cast_signed() * 100 + 50,
            text: text.into(),
            language: None,
            is_final,
            at_pause: false,
        });
        segments.sort_by_key(|segment| segment.start_ns);
        self.follow()
    }

    fn follow(&mut self) -> Option<TranslationRequest> {
        self.captions
            .follow(self.generation, Some(&self.transcript), self.now);
        let request = self.captions.next_request();
        self.shows();
        request
    }

    fn partial(&mut self, id: u64, text: &str) {
        assert_eq!(self.say(Source::SystemAudio, id, text, false), None);
    }

    fn finish(&mut self, id: u64, text: &str) -> TranslationRequest {
        let request = self.say(Source::SystemAudio, id, text, true);
        request.expect("a finished line is translated")
    }

    fn line(&self, id: u64) -> LineId {
        LineId {
            generation: self.generation,
            source: Source::SystemAudio,
            segment: SegmentId(id),
            sentence: 0,
        }
    }

    fn translate(&mut self, id: u64, text: &str) -> Option<TranslationRequest> {
        let (line, text) = (self.line(id), text.into());
        self.hear(TranslationEvent::Translated { line, text })
    }

    fn answer(&mut self, request: &TranslationRequest) -> Option<TranslationRequest> {
        self.answers += 1;
        assert!(self.answers < 50_000, "asks without end");
        self.hear(TranslationEvent::Translated {
            line: request.line,
            text: format!("vi {}", request.text.as_str()).into(),
        })
    }

    fn hear(&mut self, event: TranslationEvent) -> Option<TranslationRequest> {
        self.captions.hear(event, self.now);
        let request = self.captions.next_request();
        self.shows();
        request
    }

    fn view(&mut self) -> CaptionView {
        self.captions.view(true, self.now).0
    }

    fn shows(&mut self) -> String {
        let view = self.view();
        let live = view.sentences[view.live.clone()].iter();
        let mut shown: Vec<_> = live.map(|it| words_of(it)).collect();
        if !view.speaking.as_str().is_empty() {
            shown.push(format!("~{}", view.speaking.as_str().replace('\n', " / ")));
        }
        shown.join(" | ")
    }

    fn history(&mut self) -> Vec<String> {
        let view = self.view();
        view.sentences.iter().map(|it| words_of(it)).collect()
    }

    fn run(&mut self, millis: u64) -> Vec<(u128, String)> {
        let (start, end) = (self.now, self.now + Duration::from_millis(millis));
        let mut changes = vec![(0, self.shows())];
        while let Some(next) = self.captions.view(true, self.now).1
            && next <= end
        {
            assert!(next > self.now, "asks for the same moment again");
            self.now = next;
            let shows = self.shows();
            if changes.last().unwrap().1 != shows {
                changes.push(((next - start).as_millis(), shows));
            }
        }
        self.now = end;
        changes
    }
}

fn words_of(caption: &Caption) -> String {
    match &caption.vietnamese {
        Vietnamese::Partial(text) | Vietnamese::Text(text) => text.as_str().to_owned(),
        Vietnamese::Awaited => format!("[{}]", caption.english.as_str()),
        Vietnamese::None => format!("[{}!]", caption.english.as_str()),
    }
}

fn after(changes: &[(u128, &str)]) -> Vec<(u128, String)> {
    let owned = changes.iter().map(|&(at, text)| (at, text.to_owned()));
    owned.collect()
}

#[test]
fn a_new_sentence_pushes_the_one_before_up() {
    let mut rig = Rig::new();
    assert_eq!(rig.shows(), "");
    rig.partial(1, "Good");
    assert_eq!(rig.shows(), "~Good");
    let request = rig.finish(1, "Good morning.");
    assert_eq!(request.line, rig.line(1));
    assert_eq!(request.text.as_str(), "Good morning.");
    assert_eq!(rig.shows(), "~Good morning.");
    rig.translate(1, "Chào.");
    assert_eq!(rig.shows(), "Chào.");
    assert_eq!(rig.follow(), None, "asked once");
    rig.partial(2, "Two");
    assert_eq!(rig.shows(), "Chào. | ~Two");
    rig.finish(2, "Two.");
    assert_eq!(rig.shows(), "Chào. | ~Two.", "it can still be read");
    rig.partial(3, "Three");
    assert_eq!(rig.shows(), "Chào. | ~Two. / Three");
    rig.translate(2, "Hai.");
    assert_eq!(rig.shows(), "Chào. | Hai. | ~Three");
    rig.finish(3, "Three.");
    rig.translate(3, "Ba.");
    assert_eq!(rig.shows(), "Hai. | Ba.");
    assert_eq!(rig.history(), ["Chào.", "Hai.", "Ba."]);
}

#[test]
fn vietnamese_shows_as_soon_as_it_begins() {
    let mut rig = Rig::new();
    let line = rig.finish(1, "Good morning.").line;
    for text in ["Chào", "Chào buổi"] {
        let text: UserText = text.into();
        let part = TranslationEvent::Partial {
            line,
            text: text.clone(),
        };
        assert_eq!(rig.hear(part), None, "the line is still being translated");
        assert_eq!(rig.shows(), text.as_str());
    }
    rig.translate(1, "Chào buổi sáng.");
    assert_eq!(rig.shows(), "Chào buổi sáng.");
    let line = rig.finish(2, "Two.").line;
    let text = "Ha".into();
    rig.hear(TranslationEvent::Partial { line, text });
    rig.hear(TranslationEvent::Failed { line });
    assert_eq!(
        rig.shows(),
        "Chào buổi sáng. | [Two.!]",
        "a failure half way goes back to English"
    );
}

#[test]
fn only_the_call_is_captioned_but_both_sides_are_context() {
    let mut rig = Rig::new();
    for id in 1..=3 {
        rig.finish(id, &format!("Call {id}."));
        rig.translate(id, "Gọi.");
        rig.wait(2000);
    }
    assert_eq!(rig.say(Source::Microphone, 4, "Mine.", true), None);
    assert_eq!(rig.shows(), "Gọi. | Gọi.");
    rig.say(Source::Microphone, 5, "Not finished", false);
    let request = rig.finish(6, "Call 6.");
    let context = request.context.iter();
    let context: Vec<_> = context
        .map(|(source, text)| (*source, text.as_str()))
        .collect();
    assert_eq!(
        context,
        [
            (Source::SystemAudio, "Call 2."),
            (Source::SystemAudio, "Call 3."),
            (Source::Microphone, "Mine."),
        ]
    );
}

#[test]
fn every_sentence_is_translated_the_newest_first() {
    let mut rig = Rig::new();
    let text = "Line number one is here. Line number two is here. Line number three is here. \
                Line number four is here.";
    let mut request = rig.say(Source::SystemAudio, 1, text, true);
    let newer = rig.say(Source::SystemAudio, 2, "A new one comes too.", true);
    assert_eq!(newer, None, "one at a time");
    let mut order = Vec::new();
    while let Some(asked) = request {
        order.push((asked.line.segment.0, asked.line.sentence));
        rig.wait(400);
        request = rig.answer(&asked);
    }
    assert_eq!(order, [(1, 3), (2, 0), (1, 2), (1, 1), (1, 0)]);
    let history = rig.history();
    assert_eq!(history.len(), 5);
    assert!(
        history.iter().all(|it| it.starts_with("vi ")),
        "{history:?}"
    );
    assert_eq!(
        rig.shows(),
        "vi Line number four is here. | vi A new one comes too."
    );
}

#[test]
fn segments_that_come_together_after_a_hold_up_are_all_there() {
    let mut rig = Rig::new();
    for id in 1..=6 {
        rig.say(Source::SystemAudio, id, &format!("Number {id}."), true);
    }
    let mut late = Rig::new();
    late.transcript.segments = rig.transcript.segments[..1].to_vec();
    let mut request = late.follow();
    late.transcript = rig.transcript.clone();
    late.follow();
    while let Some(asked) = request {
        request = late.answer(&asked);
    }
    let expected: Vec<_> = (1..=6).map(|id| format!("vi Number {id}.")).collect();
    assert_eq!(late.history(), expected);
    late.follow();
    assert_eq!(late.history(), expected, "and only once");
}

#[test]
fn an_older_translation_fills_its_place_and_does_not_come_back() {
    let mut rig = Rig::new();
    let text = "Line number one is here. Line number two is here. Line number three is here.";
    let newest = rig.say(Source::SystemAudio, 1, text, true).unwrap();
    let second = rig.answer(&newest).unwrap();
    let three = "vi Line number three is here.";
    assert_eq!(rig.shows(), format!("[Line number two is here.] | {three}"));
    let first = rig.answer(&second).unwrap();
    let shows = format!("vi Line number two is here. | {three}");
    assert_eq!(rig.shows(), shows);
    rig.wait(14_000);
    rig.answer(&first);
    assert_eq!(rig.shows(), shows, "only the history has it");
    rig.wait(1000);
    assert_eq!(rig.shows(), "", "it does not keep the live view open");
    assert_eq!(rig.history()[0], "vi Line number one is here.");
}

#[test]
fn a_sentence_that_waits_long_takes_its_place_in_english() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.translate(1, "Một.");
    rig.finish(2, "Two.");
    assert_eq!(
        rig.run(20_000),
        after(&[(0, "Một. | ~Two."), (3000, "Một. | [Two.]")]),
        "and it stays until its Vietnamese came"
    );
    assert_eq!(rig.shows(), "Một. | [Two.]");
    rig.translate(2, "Hai.");
    assert_eq!(rig.shows(), "Một. | Hai.");
}

#[test]
fn no_more_than_three_spoken_lines_are_given() {
    let mut rig = Rig::new();
    let text = "Number one is here. Number two is here. Number three is here. And";
    rig.say(Source::SystemAudio, 1, text, false);
    let expected = "~Number two is here. / Number three is here. / And";
    assert_eq!(rig.shows(), expected);
}

#[test]
fn english_does_not_wait_for_a_translator_that_loads() {
    let mut rig = Rig::new();
    rig.captions.set_preparing();
    rig.finish(1, "One.");
    rig.partial(2, "Two");
    assert_eq!(rig.shows(), "[One.] | ~Two");
}

#[test]
fn a_translation_never_shows_under_other_words() {
    let mut rig = Rig::new();
    rig.finish(1, "Ship it.");
    rig.say(Source::SystemAudio, 1, "Do not ship it.", true);
    let again = rig.translate(1, "Phát hành đi.").unwrap();
    assert_eq!(again.text.as_str(), "Do not ship it.");
    assert_eq!(rig.shows(), "~Do not ship it.");
    rig.answer(&again);
    assert_eq!(rig.shows(), "vi Do not ship it.");

    let of_last_meeting = rig.line(1);
    rig.generation = Generation(2);
    rig.transcript = TranscriptView::default();
    rig.finish(1, "Hello.");
    rig.hear(TranslationEvent::Translated {
        line: of_last_meeting,
        text: "Phát hành đi.".into(),
    });
    assert_eq!(rig.shows(), "~Hello.");
}

#[test]
fn a_late_answer_for_one_line_never_shows_under_another() {
    let mut rig = Rig::new();
    let first = rig.finish(1, "One.").line;
    rig.captions.set_vietnamese(false);
    rig.say(Source::SystemAudio, 2, "Two.", true);
    rig.captions.set_vietnamese(true);
    let second = rig.follow().unwrap();
    assert_eq!(second.line, rig.line(2));
    let text = "Một.".into();
    rig.hear(TranslationEvent::Translated { line: first, text });
    assert!(!rig.history().contains(&"Một.".to_owned()));
    rig.answer(&second);
    assert_eq!(rig.history().last().unwrap(), "vi Two.");
}

#[test]
fn a_corrected_sentence_keeps_its_place() {
    let mut rig = Rig::new();
    let start = "We move the team in May. The rest can wait a week. And";
    let second = rig.say(Source::SystemAudio, 1, start, false).unwrap();
    let first = rig.answer(&second).unwrap();
    rig.answer(&first);
    let last = "We move the team in May. The rest can wait a month.";
    let request = rig.say(Source::SystemAudio, 1, last, true).unwrap();
    assert_eq!(
        rig.shows(),
        "vi We move the team in May. | [The rest can wait a month.]",
        "nothing moves back down"
    );
    rig.answer(&request);
    assert_eq!(
        rig.shows(),
        "vi We move the team in May. | vi The rest can wait a month."
    );
}

#[test]
fn a_line_that_gets_no_translation_goes_on_in_english() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.hear(TranslationEvent::Failed { line: rig.line(1) });
    assert_eq!(rig.shows(), "[One.!]");
    rig.finish(2, "Two.");
    rig.translate(2, " ");
    assert_eq!(rig.shows(), "[One.!] | [Two.!]");
    assert!(!rig.view().says_unavailable, "the translator still works");
}

#[test]
fn an_outage_without_a_try_costs_no_try() {
    let mut rig = Rig::new();
    for id in 1..=5 {
        rig.hear(TranslationEvent::Unavailable(Unavailable::NotWorking));
        let on_its_way = rig.finish(id, &format!("Number {id}."));
        rig.hear(TranslationEvent::Ready);
        rig.hear(TranslationEvent::Unavailable(Unavailable::NotWorking));
        let mut request = Some(on_its_way);
        let mut refused = 0;
        while let Some(asked) = request {
            request = rig.hear(TranslationEvent::Failed { line: asked.line });
            refused += 1;
        }
        assert_eq!(refused, id, "each of them is asked again");
    }
    let mut request = rig.hear(TranslationEvent::Ready);
    while let Some(asked) = request {
        request = rig.answer(&asked);
    }
    let expected: Vec<_> = (1..=5).map(|id| format!("vi Number {id}.")).collect();
    assert_eq!(rig.history(), expected);
}

#[test]
fn a_failed_line_gets_one_more_try_after_the_others() {
    let mut rig = Rig::new();
    let text = "Line number one is here. Line number two is here. Line number three is here. \
                Line number four is here.";
    let mut request = rig.say(Source::SystemAudio, 1, text, true);
    let mut order = Vec::new();
    while let Some(asked) = request {
        order.push(asked.line.sentence);
        request = match asked.line.sentence {
            3 | 2 => rig.hear(TranslationEvent::Failed { line: asked.line }),
            _ => rig.answer(&asked),
        };
    }
    assert_eq!(order, [3, 2, 1, 0, 3], "never two that failed in a row");
    let request = rig.finish(2, "A new one comes too.");
    let again = rig.answer(&request).unwrap();
    assert_eq!(again.line.sentence, 2);
    assert_eq!(rig.answer(&again), None, "line 3 had its second try");
    let history = rig.history();
    assert_eq!(history[2], "vi Line number three is here.");
    assert_eq!(history[3], "[Line number four is here.!]");
}

#[test]
fn a_line_that_stops_the_translator_is_not_tried_forever() {
    let mut rig = Rig::new();
    let mut request = rig.finish(1, "One.");
    let mut tries = 0;
    for id in 2..=9 {
        if request.line == rig.line(1) {
            tries += 1;
            rig.hear(TranslationEvent::Unavailable(Unavailable::NotWorking));
            rig.hear(TranslationEvent::Failed { line: request.line });
            request = rig.finish(id, &format!("Number {id}."));
            rig.hear(TranslationEvent::Ready);
        }
        let next = rig.answer(&request);
        let Some(next) = next else { break };
        request = next;
    }
    assert_eq!(tries, 3);
}

#[test]
fn the_live_view_empties_after_the_last_change() {
    let mut rig = Rig::new();
    rig.partial(1, "One");
    rig.wait(14_000);
    rig.finish(1, "One.");
    rig.wait(14_000);
    rig.translate(1, "Một.");
    assert_eq!(
        rig.run(20_000),
        after(&[(0, "Một."), (15_000, "")]),
        "each change starts the time anew"
    );
    rig.say(Source::Microphone, 2, "Mine.", true);
    for wanted in [false, true] {
        rig.captions.set_vietnamese(wanted);
        rig.follow();
        assert_eq!(rig.shows(), "", "nothing changed in the call, {wanted}");
    }
    assert_eq!(rig.history(), ["Một."], "only the live view is empty");
    rig.partial(3, "Three");
    assert_eq!(rig.shows(), "~Three");
    rig.finish(3, "Three.");
    rig.translate(3, "Ba.");
    assert_eq!(rig.shows(), "Ba.", "what left does not come back");
    rig.partial(4, "So");
    rig.run(20_000);
    assert_eq!(rig.shows(), "");
    rig.partial(4, "So we go");
    assert_eq!(rig.shows(), "~So we go", "words after a break show again");
}

#[test]
fn a_segment_that_had_no_words_after_all_leaves_the_line_before() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.translate(1, "Một.");
    rig.partial(2, "Hm");
    rig.wait(500);
    rig.transcript.segments.pop();
    assert_eq!(rig.follow(), None);
    assert_eq!(rig.shows(), "Một.");
}

#[test]
fn a_sentence_is_finished_once_more_words_follow() {
    let mut rig = Rig::new();
    let with_the_full_stop_of_the_engine = "We ship version 1.2.";
    rig.partial(1, with_the_full_stop_of_the_engine);
    rig.partial(1, "We ship version 1.2 on Monday.");
    let text = "We ship version 1.2 on Monday. Then.";
    let request = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    assert_eq!(request.line, rig.line(1));
    assert_eq!(request.text.as_str(), "We ship version 1.2 on Monday.");
    rig.answer(&request);
    assert_eq!(rig.shows(), "vi We ship version 1.2 on Monday. | ~Then.");
    let corrected = "We shipped it, version 1.2 on Monday, then we can test it. So.";
    let request = rig.say(Source::SystemAudio, 1, corrected, false).unwrap();
    assert_eq!(request.text.as_str(), "then we can test it.");
}

#[test]
fn a_segment_that_ends_inside_a_sentence_keeps_the_whole_one() {
    let mut rig = Rig::new();
    let text = "It was a good week until one came late. The";
    let request = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    rig.answer(&request);
    let end = rig.say(Source::SystemAudio, 1, "It was a good week.", true);
    assert_eq!(end, None);
    assert_eq!(rig.shows(), "vi It was a good week until one came late.");
}

#[test]
fn a_clause_that_moves_to_the_next_segment_is_shown_once() {
    let mut rig = Rig::new();
    let text = "It was a good week, but one came late. The";
    let second = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    let first = rig.answer(&second).unwrap();
    rig.answer(&first);
    let end = rig.say(Source::SystemAudio, 1, "It was a good week.", true);
    assert_eq!(end, None);
    let again = rig.finish(2, "But one came late.");
    rig.answer(&again);
    assert_eq!(
        rig.shows(),
        "vi It was a good week, | vi But one came late."
    );
}

#[test]
fn a_clause_does_not_wait_for_the_end_of_a_long_sentence() {
    let mut rig = Rig::new();
    rig.partial(1, "We start with something very basic.");
    let text = "We start with something very basic, so you know";
    let request = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    assert_eq!(request.text.as_str(), "We start with something very basic,");
    rig.answer(&request);
    let clause = "vi We start with something very basic,";
    assert_eq!(rig.shows(), format!("{clause} | ~so you know"));
    let whole = "We start with something very basic. So you know what comes.";
    let end = rig.finish(1, whole);
    assert_eq!(end.text.as_str(), "So you know what comes.");
    assert_eq!(rig.shows(), format!("{clause} | ~So you know what comes."));
    rig.answer(&end);
    assert_eq!(
        rig.shows(),
        format!("{clause} | vi So you know what comes.")
    );
}

#[test]
fn the_final_text_translates_again_only_what_has_other_words() {
    let start = "We move the team in May. The rest can wait a week. And";
    for (last, asked) in [
        ("We move the team, in May. The rest can wait a week!", None),
        (
            "We move the team in March. The rest can wait a week.",
            Some("We move the team in March."),
        ),
    ] {
        let mut rig = Rig::new();
        let second = rig.say(Source::SystemAudio, 1, start, false).unwrap();
        assert_eq!(second.line.sentence, 1);
        let first = rig.answer(&second).unwrap();
        assert_eq!(first.line.sentence, 0);
        let request = rig.say(Source::SystemAudio, 1, last, true);
        assert_eq!(request, None, "one at a time");
        let again = rig.answer(&first);
        let again = again.map(|request| (request.text, request.line.sentence > 1));
        assert_eq!(again, asked.map(|text| (text.into(), true)), "{last}");
    }
}

#[test]
fn a_speaker_without_punctuation_gets_the_whole_segment() {
    let mut rig = Rig::new();
    rig.partial(1, "so we start with the tests and then");
    rig.partial(1, "so we start with the tests and then we look at");
    let request = rig.finish(1, "so we start with the tests and then we look at it");
    assert_eq!(
        request.text.as_str(),
        "so we start with the tests and then we look at it"
    );
}

#[test]
fn without_vietnamese_english_moves_up_at_once() {
    let mut rig = Rig::new();
    let line = rig.finish(1, "One.").line;
    let text = "Mộ".into();
    rig.hear(TranslationEvent::Partial { line, text });
    rig.captions.set_vietnamese(false);
    assert_eq!(rig.say(Source::SystemAudio, 2, "Two.", true), None);
    rig.partial(3, "Three");
    assert_eq!(rig.shows(), "[One.] | [Two.] | ~Three");
    rig.captions.set_unavailable();
    let view = rig.view();
    assert!(!view.says_unavailable && !view.translates);

    rig.captions.set_vietnamese(true);
    rig.captions.set_preparing();
    let request = rig.follow().unwrap();
    assert_eq!(request.text.as_str(), "Two.", "the one on the screen");
    assert_eq!(rig.answer(&request), None, "nobody wanted the older one");
    rig.captions.set_unavailable();
    assert_eq!(rig.hear(TranslationEvent::Ready), None, "also not later");
    assert_eq!(rig.shows(), "[One.!] | vi Two. | ~Three");
    rig.finish(3, "Three.");
    rig.translate(3, "Ba.");

    rig.captions.set_vietnamese(false);
    rig.say(Source::SystemAudio, 4, "Four.", true);
    rig.run(20_000);
    rig.captions.set_vietnamese(true);
    assert_eq!(rig.follow(), None, "the screen is empty after a pause");
    assert_eq!(rig.finish(5, "Five.").text.as_str(), "Five.");
}

#[test]
fn the_end_of_an_open_segment_is_not_lost_in_a_burst() {
    let mut rig = Rig::new();
    let start = "This is the first sentence. And it goes";
    let mut request = rig.say(Source::SystemAudio, 1, start, false);
    let mut burst = Rig::new();
    burst.say(Source::SystemAudio, 1, start, false);
    let whole = "This is the first sentence. And it goes on for long.";
    for (id, text) in [(1, whole), (2, "Number two."), (3, "Number three.")] {
        burst.say(Source::SystemAudio, id, text, true);
    }
    rig.transcript = burst.transcript;
    rig.follow();
    while let Some(asked) = request {
        request = rig.answer(&asked);
    }
    let expected = [
        "vi This is the first sentence.",
        "vi And it goes on for long.",
        "vi Number two.",
        "vi Number three.",
    ];
    assert_eq!(rig.history(), expected);
}

#[test]
fn a_very_long_meeting_keeps_the_newest_sentences() {
    let mut rig = Rig::new();
    let last = HISTORY as u64 + 3;
    for id in 1..=last {
        rig.transcript.segments.clear();
        let request = rig.finish(id, &format!("Number {id}."));
        rig.translate(id, "Số.");
        assert_eq!(request.line, rig.line(id));
    }
    let view = rig.view();
    assert_eq!(view.sentences.len(), HISTORY);
    assert_eq!(view.sentences[0].id.segment, SegmentId(4));
    assert_eq!(view.live, HISTORY - 2..HISTORY);
    rig.finish(last + 1, "The next one.");
    let view = rig.view();
    assert_eq!(view.live, HISTORY - 3..HISTORY - 1, "the same two");
}

#[test]
fn the_history_goes_with_the_meeting() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.translate(1, "Một.");
    rig.captions.follow(rig.generation, None, rig.now);
    assert_eq!((rig.shows(), rig.history().len()), (String::new(), 0));
}

#[test]
fn a_missing_translator_is_told_once_and_english_goes_on() {
    let mut rig = Rig::new();
    let event = TranslationEvent::Unavailable(Unavailable::NoModel);
    rig.captions.hear(event, rig.now);
    let hidden = rig.captions.view(false, rig.now).0;
    assert!(!hidden.says_unavailable);
    rig.wait(60_000);
    assert!(rig.view().says_unavailable, "nobody could see it before");
    rig.finish(1, "One.");
    assert_eq!(rig.shows(), "[One.]", "it does not wait");
    rig.wait(10_000);
    assert!(!rig.view().says_unavailable);
    rig.hear(TranslationEvent::Unavailable(Unavailable::NotWorking));
    assert!(!rig.view().says_unavailable, "once is enough");

    rig.generation = Generation(2);
    rig.follow();
    assert!(rig.view().says_unavailable, "the next meeting says it anew");
    rig.hear(TranslationEvent::Ready);
    let view = rig.view();
    assert!(!view.says_unavailable && view.translates, "it works again");
}

#[test]
fn a_translator_that_still_loads_is_told_until_it_answers() {
    let mut rig = Rig::new();
    rig.captions.set_preparing();
    rig.partial(1, "One");
    assert!(rig.view().prepares, "also in the first meeting");
    rig.captions.set_vietnamese(false);
    assert!(!rig.view().prepares, "nobody waits for it");
    rig.captions.set_vietnamese(true);
    rig.hear(TranslationEvent::Ready);
    assert!(!rig.view().prepares);
    rig.captions.set_preparing();
    rig.hear(TranslationEvent::Unavailable(Unavailable::NoModel));
    let view = rig.view();
    assert!(!view.prepares && view.says_unavailable);
}

#[test]
fn a_translator_that_loads_again_is_not_called_unavailable() {
    let mut rig = Rig::new();
    rig.captions.set_preparing();
    rig.hear(TranslationEvent::Unavailable(Unavailable::NotWorking));
    assert!(rig.view().says_unavailable);

    rig.generation = Generation(2);
    rig.captions.set_preparing();
    rig.partial(1, "One");
    let view = rig.view();
    assert!(view.prepares && !view.says_unavailable && view.translates);
    rig.hear(TranslationEvent::Unavailable(Unavailable::NotWorking));
    assert!(rig.view().says_unavailable, "it is still true");
}

#[test]
fn debug_output_has_no_words_of_the_call() {
    let mut rig = Rig::new();
    let text = "The secret zirkon plan is done. Zirkon costs more.";
    let request = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    rig.answer(&request);
    let view = rig.view();
    let debug = format!("{:?} {view:?}", rig.captions);
    assert!(!debug.to_lowercase().contains("zirkon"), "{debug}");
}

#[test]
fn every_whole_translation_is_given_once_with_the_words_that_it_stands_under() {
    const TEXT: &str = "We can start the rollout.";
    let mut rig = Rig::new();
    let taken = move |rig: &mut Rig| {
        let whole = rig.captions.take_whole().into_iter();
        let show = |it: WholeTranslation| {
            let parts = it.parts.iter();
            let parts =
                parts.map(|it| format!("{}+{} {}", it.segment.0, it.before, it.english.as_str()));
            (
                parts.collect::<Vec<_>>().join(" | "),
                it.vietnamese.as_str().to_owned(),
            )
        };
        whole.map(show).collect::<Vec<_>>()
    };
    let own = |place: &str, english: &str, vietnamese: &str| {
        vec![(format!("{place} {english}"), vietnamese.to_owned())]
    };
    let early = rig.pause(1, &format!("Good morning to everyone. But {TEXT}"));
    let first = early.unwrap();
    assert_eq!(taken(&mut rig), [], "nothing is whole");
    let draft = rig.answer(&first).unwrap();
    assert_eq!(
        taken(&mut rig),
        own(
            "1+0",
            "Good morning to everyone.",
            "vi Good morning to everyone."
        )
    );
    assert_eq!(rig.answer(&draft), None);
    assert_eq!(taken(&mut rig), [], "nothing said it yet");
    let text = format!("Good morning to everyone. {TEXT}");
    let right = rig.say(Source::SystemAudio, 1, &text, true).unwrap();
    assert_eq!(taken(&mut rig), own("1+4", TEXT, &format!("vi But {TEXT}")));
    let (line, text) = (right.line, "Mình".into());
    rig.hear(TranslationEvent::Partial { line, text });
    assert_eq!(taken(&mut rig), [], "it is still written");
    rig.answer(&right);
    assert_eq!(taken(&mut rig), own("1+4", TEXT, &format!("vi {TEXT}")));
    assert!(!rig.captions.waits());
    let last = rig.finish(2, "That is all for today.");
    assert!(rig.captions.waits());
    rig.answer(&last);
    rig.captions.follow(Generation(2), None, rig.now);
    let expected = own("2+0", "That is all for today.", "vi That is all for today.");
    assert_eq!(taken(&mut rig), expected, "a new meeting does not lose it");
}
