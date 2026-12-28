use super::*;
use crate::caption::Unavailable;

/// Captions with a clock that only moves when told, and a transcript that is written by hand.
struct Rig {
    captions: Captions,
    now: Instant,
    generation: Generation,
    transcript: TranscriptView,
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
        }
    }

    fn wait(&mut self, millis: u64) {
        self.now += Duration::from_millis(millis);
    }

    /// Someone says this. The same segment again replaces its words.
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
        self.shows(); // as the client does after each change
        request
    }

    fn partial(&mut self, id: u64, text: &str) {
        assert_eq!(self.say(Source::SystemAudio, id, text, false), None);
    }

    fn finish(&mut self, id: u64, text: &str) -> TranslationRequest {
        let request = self.say(Source::SystemAudio, id, text, true);
        request.expect("a finished line is translated")
    }

    /// The first sentence of a segment.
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

    /// Answers with the words themselves, marked.
    fn answer(&mut self, request: &TranslationRequest) -> Option<TranslationRequest> {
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

    /// "English | Vietnamese", with "?" while the translation may still come.
    fn shows(&mut self) -> String {
        let Some(caption) = self.view().caption else {
            return String::new();
        };
        let english = caption.english.as_str();
        match caption.vietnamese {
            Vietnamese::None => english.to_owned(),
            Vietnamese::Awaited => format!("{english} | ?"),
            Vietnamese::Text(text) => format!("{english} | {}", text.as_str()),
        }
    }

    /// Asks again exactly when the last view said so, for this long.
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

fn after(changes: &[(u128, &str)]) -> Vec<(u128, String)> {
    let owned = changes.iter().map(|&(at, text)| (at, text.to_owned()));
    owned.collect()
}

#[test]
fn english_follows_the_speaker_and_vietnamese_comes_once() {
    let mut rig = Rig::new();
    assert_eq!(rig.shows(), "");
    rig.partial(1, "Good");
    assert_eq!(rig.shows(), "Good | ?");
    rig.partial(1, "Good morning");
    assert_eq!(rig.shows(), "Good morning | ?");
    let request = rig.finish(1, "Good morning.");
    assert_eq!(request.line, rig.line(1));
    assert_eq!(request.text.as_str(), "Good morning.");
    assert_eq!(rig.shows(), "Good morning. | ?");
    rig.translate(1, "Chào buổi sáng.");
    assert_eq!(rig.shows(), "Good morning. | Chào buổi sáng.");
    assert_eq!(rig.follow(), None, "asked once");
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
    assert_eq!(rig.shows(), "Call 3. | Gọi.");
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
fn a_translated_line_is_held_for_a_moment_and_then_english_goes_on() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.translate(1, "Một.");
    rig.wait(1000);
    rig.partial(2, "Two");
    assert_eq!(rig.shows(), "One. | Một.", "its own English stays with it");
    rig.wait(1000);
    rig.partial(2, "Two and");
    assert_eq!(rig.shows(), "One. | Một.");
    let changes = rig.run(3000);
    assert_eq!(changes, after(&[(0, "One. | Một."), (1500, "Two and | ?")]));
}

#[test]
fn the_next_translation_replaces_a_line_once_that_could_be_read() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.translate(1, "Một.");
    rig.partial(2, "Two");
    rig.finish(2, "Two.");
    rig.wait(300);
    rig.translate(2, "Hai.");
    let changes = rig.run(2000);
    assert_eq!(changes, after(&[(0, "One. | Một."), (900, "Two. | Hai.")]));
}

#[test]
fn newer_words_do_not_shorten_the_time_of_a_held_line() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.translate(1, "Một.");
    rig.finish(2, "Two.");
    rig.partial(3, "Three");
    let changes = rig.run(3000);
    assert_eq!(changes, after(&[(0, "One. | Một."), (2500, "Three | ?")]));
}

#[test]
fn a_held_line_does_not_leave_a_hole_before_the_next_one() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.translate(1, "Một.");
    rig.wait(4900);
    rig.partial(2, "Two");
    let changes = rig.run(10_000);
    assert_eq!(
        changes,
        after(&[(0, "One. | Một."), (2500, "Two | ?"), (7500, "")])
    );
}

#[test]
fn a_translation_that_comes_after_the_next_line_began_can_still_be_read() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.wait(500);
    rig.partial(2, "Two");
    assert_eq!(rig.shows(), "Two | ?");
    rig.wait(400);
    rig.translate(1, "Một.");
    let changes = rig.run(3000);
    assert_eq!(changes, after(&[(0, "One. | Một."), (2500, "Two | ?")]));
}

#[test]
fn a_translation_that_comes_much_later_does_not_bring_its_line_back() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.partial(2, "Two");
    rig.wait(2500);
    rig.translate(1, "Một.");
    assert_eq!(rig.shows(), "Two | ?");
    rig.finish(2, "Two.");
    rig.say(Source::SystemAudio, 3, "Three.", true);
    rig.translate(1, "Một.");
    assert_eq!(rig.shows(), "Three. | ?", "the line is gone");
}

#[test]
fn a_translation_never_shows_under_other_words() {
    let mut rig = Rig::new();
    rig.finish(1, "Ship it.");
    rig.say(Source::SystemAudio, 1, "Do not ship it.", true);
    let again = rig.translate(1, "Phát hành đi.").unwrap();
    assert_eq!(again.text.as_str(), "Do not ship it.");
    assert_eq!(rig.shows(), "Do not ship it. | ?");
    rig.answer(&again);
    assert_eq!(rig.shows(), "Do not ship it. | vi Do not ship it.");

    // A meeting later, with the same number for its first line.
    let old = rig.line(1);
    rig.generation = Generation(2);
    rig.transcript = TranscriptView::default();
    rig.finish(1, "Hello.");
    let text = "Phát hành đi.".into();
    rig.hear(TranslationEvent::Translated { line: old, text });
    assert_eq!(rig.shows(), "Hello. | ?");
}

#[test]
fn a_line_that_gets_no_translation_goes_on_in_english() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.hear(TranslationEvent::Failed { line: rig.line(1) });
    assert_eq!(rig.shows(), "One.");
    rig.finish(2, "Two.");
    assert_eq!(rig.shows(), "Two. | ?");
    rig.hear(TranslationEvent::Skipped { line: rig.line(2) });
    assert_eq!(rig.shows(), "Two.");
    rig.finish(3, "Three.");
    rig.translate(3, " ");
    assert_eq!(rig.shows(), "Three.");
    assert!(!rig.view().says_unavailable, "the translator still works");
}

#[test]
fn captions_clear_after_the_last_change() {
    let mut rig = Rig::new();
    rig.partial(1, "One");
    rig.wait(4000);
    rig.finish(1, "One.");
    rig.wait(4000);
    rig.translate(1, "Một.");
    assert_eq!(
        rig.run(9000),
        after(&[(0, "One. | Một."), (5000, "")]),
        "each change starts the time anew"
    );
    // My own words and the same transcript again are no change.
    rig.say(Source::Microphone, 2, "Mine.", true);
    assert_eq!(rig.shows(), "");
    // The cleared line is not held, so the next one shows at once.
    rig.partial(3, "Three");
    assert_eq!(rig.shows(), "Three | ?");
}

#[test]
fn a_late_translation_brings_its_own_cleared_line_back() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.wait(6000);
    assert_eq!(rig.shows(), "");
    rig.translate(1, "Một.");
    assert_eq!(rig.shows(), "One. | Một.");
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
    assert_eq!(rig.shows(), "One. | Một.");
}

#[test]
fn a_sentence_is_finished_once_more_words_follow() {
    let mut rig = Rig::new();
    // The engine ends every text with a full stop.
    rig.partial(1, "We ship version 1.2.");
    rig.partial(1, "We ship version 1.2 on Monday.");
    let text = "We ship version 1.2 on Monday. Then.";
    let request = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    assert_eq!(request.line, rig.line(1));
    assert_eq!(request.text.as_str(), "We ship version 1.2 on Monday.");
    rig.answer(&request);
    assert!(
        rig.shows()
            .starts_with("We ship version 1.2 on Monday. | vi")
    );
    // Another sign and a corrected word before it do not move the next line.
    let text = "We shipped it, version 1.2 on Monday, then we can test it. So.";
    let request = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    assert_eq!(request.text.as_str(), "then we can test it.");
}

#[test]
fn a_segment_that_ends_inside_a_sentence_keeps_the_whole_one() {
    let mut rig = Rig::new();
    let text = "It was a good week, but one came late. The";
    let request = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    rig.answer(&request);
    let whole =
        "It was a good week, but one came late. | vi It was a good week, but one came late.";
    assert_eq!(rig.shows(), whole);
    assert_eq!(
        rig.say(Source::SystemAudio, 1, "It was a good week.", true),
        None
    );
    assert_eq!(rig.shows(), whole);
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
        let first = rig.say(Source::SystemAudio, 1, start, false).unwrap();
        let second = rig.hear(TranslationEvent::Failed { line: first.line });
        assert_eq!(second.unwrap().line.sentence, 1);
        let request = rig.say(Source::SystemAudio, 1, last, true);
        assert_eq!(request, None, "one at a time");
        let line = LineId {
            sentence: 1,
            ..first.line
        };
        let again = rig.hear(TranslationEvent::Failed { line });
        let again = again.map(|request| (request.text, request.line.sentence > 1));
        assert_eq!(again, asked.map(|text| (text.into(), true)), "{last}");
    }
}

#[test]
fn what_the_reader_has_passed_does_not_come_back() {
    let mut rig = Rig::new();
    let start = "We move the team in May. The rest can wait a week. And";
    let first = rig.say(Source::SystemAudio, 1, start, false).unwrap();
    let second = rig.answer(&first).unwrap();
    rig.wait(2000);
    rig.answer(&second);
    let shown = "The rest can wait a week. | vi The rest can wait a week.";
    assert_eq!(rig.shows(), shown);
    let last = "We move the team in March. The rest can wait a week.";
    assert_eq!(rig.say(Source::SystemAudio, 1, last, true), None);
    assert_eq!(rig.shows(), shown);
}

/// A speaker without a pause and an engine without signs: everything comes at once.
#[test]
fn of_many_sentences_at_once_the_newest_can_be_read() {
    let mut rig = Rig::new();
    let text = "Line number one is here. Line number two is here. Line number three is here. \
                Line number four is here.";
    let mut request = rig.say(Source::SystemAudio, 1, text, true);
    let mut shown = Vec::new();
    while let Some(asked) = request {
        shown.extend(rig.run(400));
        request = rig.answer(&asked);
    }
    shown.extend(rig.run(6000));
    let translated = shown.iter().filter(|(_, text)| text.contains("| vi"));
    let mut translated: Vec<_> = translated.map(|(_, text)| &text[..17]).collect();
    translated.dedup();
    assert_eq!(translated, ["Line number three", "Line number four "]);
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
fn without_vietnamese_nothing_is_translated_or_held() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.translate(1, "Một.");
    rig.partial(2, "Two");
    rig.captions.set_vietnamese(false);
    assert_eq!(rig.shows(), "Two");
    assert_eq!(rig.say(Source::SystemAudio, 2, "Two.", true), None);
    rig.captions.set_unavailable();
    assert!(!rig.view().says_unavailable);

    // Turned on again, the line on the screen is translated.
    rig.wait(3000);
    rig.captions.set_vietnamese(true);
    let request = rig.follow().unwrap();
    assert_eq!(request.text.as_str(), "Two.");
}

#[test]
fn a_changed_setting_brings_no_cleared_caption_back() {
    let mut rig = Rig::new();
    rig.finish(1, "One.");
    rig.translate(1, "Một.");
    rig.wait(6000);
    assert_eq!(rig.shows(), "");
    for wanted in [false, true] {
        rig.captions.set_vietnamese(wanted);
        rig.follow();
        assert_eq!(rig.shows(), "", "{wanted}");
    }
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
    rig.partial(1, "One");
    assert_eq!(rig.shows(), "One", "no room is kept for a translation");
    rig.wait(10_000);
    assert!(!rig.view().says_unavailable);
    rig.hear(TranslationEvent::Unavailable(Unavailable::NotWorking));
    assert!(!rig.view().says_unavailable, "once is enough");

    rig.generation = Generation(2);
    rig.follow();
    assert!(rig.view().says_unavailable, "the next meeting says it anew");
    rig.hear(TranslationEvent::Ready);
    assert!(!rig.view().says_unavailable, "it works again");
    rig.partial(2, "Two");
    assert_eq!(rig.shows(), "Two | ?");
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
    // The app asks before it passes the new meeting on.
    rig.captions.set_preparing();
    rig.partial(1, "One");
    let view = rig.view();
    assert!(view.prepares && !view.says_unavailable);
    assert_eq!(view.caption.unwrap().vietnamese, Vietnamese::Awaited);
    rig.hear(TranslationEvent::Unavailable(Unavailable::NotWorking));
    assert!(rig.view().says_unavailable, "it is still true");
}

#[test]
fn debug_output_has_no_words_of_the_call() {
    let mut rig = Rig::new();
    let text = "The secret zirkon plan is done. Zirkon costs more.";
    let request = rig.say(Source::SystemAudio, 1, text, false).unwrap();
    rig.answer(&request);
    rig.view();
    let view = rig.view();
    let debug = format!("{:?} {view:?}", rig.captions);
    assert!(!debug.to_lowercase().contains("zirkon"), "{debug}");
}
