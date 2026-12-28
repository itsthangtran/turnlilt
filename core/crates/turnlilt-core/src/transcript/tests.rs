use super::*;

const SECRET: &str = "the merger is on Friday";

fn update(segment: SegmentId, revision: u32, end: u64, text: &str, is_final: bool) -> Update {
    Update {
        segment,
        revision,
        end_frame: end,
        end_ns: end as i64,
        text: text.into(),
        language: Language::new("en"),
        is_final,
        at_pause: false,
    }
}

/// Opens a segment and gives it its final at once.
fn say(transcript: &mut Transcript, source: Source, frames: std::ops::Range<u64>, text: &str) {
    let id = transcript.open(source, frames.start, frames.start as i64);
    transcript.apply(update(id, 1, frames.end, text, true));
}

fn texts(view: &TranscriptView) -> Vec<&str> {
    let texts = view.segments.iter().map(|segment| segment.text.as_str());
    texts.collect()
}

fn speech_gap(source: Source, frames: std::ops::Range<u64>) -> Gap {
    Gap {
        source,
        start_frame: frames.start,
        start_ns: frames.start as i64,
        end: Some((frames.end, frames.end as i64)),
        reason: GapReason::EngineFailed,
    }
}

#[test]
fn a_newer_result_replaces_the_text_until_the_final() {
    let mut transcript = Transcript::default();
    let id = transcript.open(Source::Microphone, 10, 10);
    assert_eq!(texts(&transcript.view()), [""; 0], "nothing to show yet");
    assert_eq!(
        transcript.apply(update(id, 1, 20, "ship", false)),
        Applied::Changed
    );
    assert_eq!(
        transcript.apply(update(id, 3, 30, "ship it", false)),
        Applied::Changed
    );
    let before = transcript.view();
    assert!(!before.segments[0].is_final);
    for old in [1, 2, 3] {
        let late = update(id, old, 20, "shop", old == 2);
        assert_eq!(transcript.apply(late), Applied::Stale);
    }
    assert_eq!(transcript.view(), before);

    assert_eq!(
        transcript.apply(update(id, 4, 40, "do not ship it", true)),
        Applied::Changed
    );
    let settled = transcript.view();
    assert_eq!(settled.segments[0].id, id, "the row keeps its key");
    assert!(settled.segments[0].is_final && settled.revision > before.revision);
    for (revision, is_final) in [(5, false), (6, true), (4, true)] {
        let late = update(id, revision, 50, "ship it", is_final);
        assert_eq!(transcript.apply(late), Applied::AfterFinal);
    }
    assert_eq!(transcript.view(), settled);
    assert_eq!(transcript.faults(), 3);
    for unknown in [0, id.0 + 1] {
        let stray = update(SegmentId(unknown), 9, 50, "x", true);
        assert_eq!(transcript.apply(stray), Applied::Unknown);
    }
    assert_eq!(transcript.faults(), 3);
}

#[test]
fn the_order_is_meeting_time_whichever_source_is_later() {
    let mut transcript = Transcript::default();
    let first = transcript.open(Source::SystemAudio, 0, 5);
    say(&mut transcript, Source::Microphone, 10..20, "second");
    say(&mut transcript, Source::Microphone, 30..40, "third");
    transcript.apply(update(first, 1, 9, "first", false));
    assert_eq!(texts(&transcript.view()), ["first", "second", "third"]);
    transcript.apply(update(first, 2, 9, "first!", true));
    assert_eq!(texts(&transcript.view()), ["first!", "second", "third"]);
}

#[test]
fn text_waits_for_its_audio_and_for_earlier_segments() {
    let mut transcript = Transcript::default();
    let open = transcript.open(Source::Microphone, 10, 10);
    say(&mut transcript, Source::Microphone, 30..40, "later");
    say(&mut transcript, Source::SystemAudio, 5..90, "other");
    transcript.heard(Source::Microphone, 60);
    transcript.heard(Source::SystemAudio, 95);
    let both = |mic, system| [(Source::Microphone, mic), (Source::SystemAudio, system)];

    // Quiet before the open segment, and nothing of the other source, whose audio is not there.
    let parts = transcript.take_unsaved(&both(100, 80));
    let reach: Vec<_> = parts
        .iter()
        .map(|part| (part.source, part.through))
        .collect();
    assert_eq!(reach, [(Source::Microphone, 10), (Source::SystemAudio, 5)]);
    assert!(parts.iter().all(|part| part.segments.is_empty()));

    transcript.apply(update(open, 1, 20, "earlier", true));
    let parts = transcript.take_unsaved(&both(35, 100));
    assert_eq!((parts[0].through, parts[1].through), (30, 95));
    assert_eq!(parts[0].segments[0].text.as_str(), "earlier");
    assert_eq!(parts[1].segments[0].text.as_str(), "other");

    let parts = transcript.take_unsaved(&both(100, 100));
    assert_eq!(parts.len(), 1, "each result is given out once");
    assert_eq!(parts[0].segments[0].text.as_str(), "later");
    assert_eq!(parts[0].through, 60, "only what was judged");
    assert!(transcript.take_unsaved(&both(100, 100)).is_empty());

    // Speech that turns out to begin earlier cannot reach into what is stored.
    let id = transcript.open(Source::Microphone, 50, 50);
    transcript.apply(update(id, 1, 55, "again", true));
    transcript.heard(Source::Microphone, 80);
    let parts = transcript.take_unsaved(&both(100, 100));
    let segment = &parts[0].segments[0];
    assert!(segment.start_frame == 60 && segment.end_frame > 60);
}

#[test]
fn speech_without_a_pause_is_stored_part_by_part() {
    let mut transcript = Transcript::default();
    let sources = [Source::Microphone, Source::SystemAudio];
    let mut open = sources.map(|source| transcript.open(source, 0, 0));
    for part in 1..=6 {
        let cut = part * 100;
        // One source after the other, as the parts of two people end at different times.
        for source in sources {
            let id = &mut open[source as usize];
            transcript.apply(update(*id, 1, cut, "words", true));
            transcript.heard(source, cut);
            *id = transcript.open(source, cut, cut as i64);
            let parts = transcript.take_unsaved(&sources.map(|source| (source, cut + 50)));
            let [stored] = &parts[..] else {
                panic!("{parts:?}");
            };
            assert_eq!((stored.source, stored.through), (source, cut));
            let frames: Vec<_> = (stored.segments.iter())
                .map(|segment| (segment.start_frame, segment.end_frame))
                .collect();
            assert_eq!(frames, [(cut - 100, cut)]);
        }
    }
}

#[test]
fn a_segment_without_words_or_with_a_failed_engine_is_finished() {
    let mut transcript = Transcript::default();
    let id = transcript.open(Source::Microphone, 10, 10);
    transcript.gap(speech_gap(Source::Microphone, 10..20));
    transcript.heard(Source::Microphone, 50);
    let committed = [(Source::Microphone, 50)];
    assert_eq!(transcript.take_unsaved(&committed)[0].through, 10);
    transcript.apply(update(id, 1, 20, " ", true));
    let parts = transcript.take_unsaved(&committed);
    assert_eq!((parts[0].through, parts[0].gaps.len()), (50, 1));
    assert!(parts[0].segments.is_empty() && transcript.view().segments.is_empty());
    assert_eq!(
        transcript.apply(update(id, 2, 20, "late", true)),
        Applied::AfterFinal
    );
}

#[test]
fn lost_audio_is_shown_and_left_to_the_capture_to_store() {
    let mut transcript = Transcript::default();
    transcript.gap(Gap {
        reason: GapReason::InputLost,
        end: None,
        ..speech_gap(Source::Microphone, 10..20)
    });
    transcript.gap(Gap {
        reason: GapReason::AudioLost,
        ..speech_gap(Source::SystemAudio, 4..4)
    });
    transcript.heard(Source::Microphone, 50);
    let parts = transcript.take_unsaved(&[(Source::Microphone, 50)]);
    assert!(parts[0].gaps.is_empty());
    let starts: Vec<_> = transcript
        .view()
        .gaps
        .iter()
        .map(|gap| gap.start_ns)
        .collect();
    assert_eq!(starts, [4, 10]);
}

/// Random speech, with finals and commits in any order. Checks what the store may rely on.
#[test]
fn every_final_reaches_the_store_once_and_in_order() {
    for seed in 0..3_000_u64 {
        let mut state = seed;
        let mut random = |below: u64| {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            (z ^ (z >> 31)) % below
        };
        let mut transcript = Transcript::default();
        // Per source: how far it is heard, committed and taken.
        let (mut heard, mut committed, mut taken) = ([0; 2], [0; 2], [0; 2]);
        let mut open: Vec<(SegmentId, u64)> = Vec::new();
        let (mut expected, mut stored) = (Vec::new(), Vec::new());
        let sources = [Source::Microphone, Source::SystemAudio];
        for step in 0..60 {
            let source = sources[random(2) as usize];
            let at = source as usize;
            match random(6) {
                0 => {
                    let start = heard[at] + random(5);
                    let end = start + 1 + random(20);
                    open.push((transcript.open(source, start, start as i64), end));
                    // Neighbours may overlap a little, as with a padded voice detector.
                    heard[at] = end - random(2);
                    transcript.heard(source, heard[at]);
                }
                1 => {
                    let start = heard[at];
                    heard[at] += 1 + random(9);
                    transcript.gap(speech_gap(source, start..heard[at]));
                    transcript.heard(source, heard[at]);
                }
                2 | 3 if !open.is_empty() => {
                    let (id, end) = open.remove(random(open.len() as u64) as usize);
                    let blank = random(4) == 0;
                    let text = if blank { "" } else { "words" };
                    transcript.apply(update(id, 1, end, text, true));
                    if !blank {
                        expected.push(id);
                    }
                }
                _ => committed[at] = heard[at].saturating_sub(random(12)).max(committed[at]),
            }
            if step == 59 {
                for (id, end) in open.drain(..) {
                    transcript.apply(update(id, 1, end, "words", true));
                    expected.push(id);
                }
                committed = [u64::MAX; 2];
                for source in sources {
                    transcript.heard(source, 10_000);
                }
            }
            let offsets = sources.map(|source| (source, committed[source as usize]));
            for part in transcript.take_unsaved(&offsets) {
                let from = std::mem::replace(&mut taken[part.source as usize], part.through);
                assert!(from < part.through, "seed {seed}");
                assert!(part.through <= committed[part.source as usize]);
                let segments = part.segments.iter().map(|s| (s.start_frame, s.end_frame));
                let gaps = part
                    .gaps
                    .iter()
                    .map(|gap| (gap.start_frame, gap.end.unwrap().0));
                for (start, end) in segments.chain(gaps) {
                    let fits = from <= start && start < end && end <= part.through;
                    assert!(
                        fits,
                        "seed {seed}: {start}..{end} in {from}..{}",
                        part.through
                    );
                }
                stored.extend(part.segments.iter().map(|segment| segment.id));
            }
        }
        expected.sort();
        stored.sort();
        assert_eq!(stored, expected, "seed {seed}");
    }
}

#[test]
fn frames_follow_the_marks_and_not_the_nominal_rate() {
    const SECOND: i64 = 1_000_000_000;
    let mut clock = SourceClock::new(1000);
    assert_eq!(clock.start_ns(500), SECOND / 2, "nominal without a mark");
    // The device delivers 1,001 frames each second, in batches of 20 ms, for an hour.
    for batch in 1..=180_000_u64 {
        clock.mark(batch * 1001 / 50, batch as i64 * SECOND / 50);
    }
    assert!(clock.marks.len() < 7_300, "{}", clock.marks.len());
    for second in [1, 60, 1800, 3599] {
        let ns = clock.start_ns(second * 1001);
        let error = (ns - second as i64 * SECOND).abs();
        assert!(error < 5_000_000, "{error} ns off after {second} s");
    }
    assert!((clock.end_ns(3_603_610) - 3600 * SECOND - 10_000_000).abs() < 1_000_000);

    // Two seconds pass without a frame, and then 100 frames are counted as lost.
    let mut clock = SourceClock::new(1000);
    clock.mark(1000, SECOND);
    clock.gap((1000, SECOND), (1000, 3 * SECOND));
    clock.mark(1500, 3 * SECOND + SECOND / 2);
    clock.gap((1500, 3 * SECOND + SECOND / 2), (1600, 4 * SECOND));
    assert_eq!(clock.end_ns(1000), SECOND, "words before the pause");
    assert_eq!(clock.start_ns(1000), 3 * SECOND, "words after it");
    assert_eq!(clock.start_ns(900), SECOND * 9 / 10);
    assert_eq!(clock.end_ns(1100), 3 * SECOND + SECOND / 10);
    assert_eq!(clock.start_ns(1600), 4 * SECOND);
    assert_eq!(clock.end_ns(1700), 4 * SECOND + SECOND / 10);
}

#[test]
fn debug_output_never_contains_the_words() {
    let mut transcript = Transcript::default();
    let id = transcript.open(Source::Microphone, 0, 0);
    let partial = update(id, 1, 5, SECRET, false);
    let mut output = format!("{partial:?} {:#?}", UserText::from(SECRET.to_owned()));
    transcript.apply(partial);
    output += &format!("{transcript:?} {:?}", transcript.view());
    transcript.apply(update(id, 2, 5, SECRET, true));
    transcript.heard(Source::Microphone, 5);
    output += &format!("{transcript:#?} {:?}", transcript.view());
    output += &format!("{:?}", transcript.take_unsaved(&[(Source::Microphone, 5)]));
    for word in SECRET.split(' ').filter(|word| word.len() > 3) {
        assert!(!output.contains(word), "{word}");
    }
    assert!(output.contains("<user text>"));
}

#[test]
fn a_language_is_a_tag_and_never_words() {
    for tag in ["en", "vi", "en-IN", "zh-Hant-TW", "yue"] {
        assert_eq!(Language::new(tag).unwrap().as_str(), tag);
    }
    for other in ["", "e", "english", "EN", "en ", "en-", "vi_VN", "on Friday"] {
        assert_eq!(Language::new(other), None, "{other}");
    }
}

#[test]
fn a_text_read_at_a_pause_says_so_until_the_next_one() {
    let mut transcript = Transcript::default();
    let id = transcript.open(Source::SystemAudio, 0, 0);
    let mut show = |update, at_pause| {
        assert_eq!(
            transcript.apply(Update { at_pause, ..update }),
            Applied::Changed
        );
        transcript.view()
    };
    let before = show(update(id, 1, 10, "ship it", false), false);
    assert!(!before.segments[0].at_pause);
    // The same words come again only to say it, and the clients have to see that.
    let paused = show(update(id, 2, 12, "ship it", false), true);
    assert!(paused.segments[0].at_pause && paused.revision > before.revision);
    let on = show(update(id, 3, 20, "ship it on Friday", false), false);
    assert!(!on.segments[0].at_pause);
}

#[test]
fn a_final_says_whether_its_speaker_was_quiet() {
    for quiet in [true, false] {
        let mut transcript = Transcript::default();
        let id = transcript.open(Source::SystemAudio, 0, 0);
        // What was said of the text before does not count.
        for (revision, is_final, at_pause) in [(1, false, !quiet), (2, true, quiet)] {
            let update = update(id, revision, 10, "ship it", is_final);
            transcript.apply(Update { at_pause, ..update });
        }
        assert_eq!(transcript.view().segments[0].at_pause, quiet);
    }
}
