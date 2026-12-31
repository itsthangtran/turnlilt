use turnlilt_core::session::{
    Generation, KeptAudio as Audio, MissingAudio, NoteId, OutcomeKind, SavedSetup, SessionId,
};
use turnlilt_core::transcript::SegmentId;

use super::*;
use crate::note_samples::{MIC, OTHERS, START, gap, said, saying, talk, view};

const UTC: Clock = Clock {
    offset: Some(0),
    twelve_hours: false,
};

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(START.unsigned_abs() + 42 * 60_000)
}

fn of(transcript: &TranscriptView, ended: bool) -> Vec<Row> {
    rows(&[Part {
        started_at: START,
        ended,
        transcript,
        sentences: &[],
    }])
}

/// The rows in words, one per line.
fn read(rows: &[Row]) -> Vec<String> {
    let line = |row: &Row| match &row.content {
        Content::Speaker { source, at } => format!("{} {}", clock(*at), speaker(*source)),
        Content::Speech {
            settled,
            text,
            vietnamese,
            state,
        } => {
            let before = settled.as_ref().map(|it| format!("[{}] ", it.as_str()));
            let before = before.unwrap_or_default();
            let after = vietnamese.as_ref().map(|it| format!(" = {}", it.as_str()));
            let after = after.unwrap_or_default();
            format!("{state:?}: {before}{}{after}", text.as_str())
        }
        Content::Gap(gap) => gap_text(gap, &UTC),
        Content::Unmarked(gaps) => unmarked_text(gaps),
    };
    rows.iter().map(line).collect()
}

#[test]
fn the_two_sources_are_told_apart_and_follow_the_time() {
    let transcript = view(
        1,
        vec![
            said(3, MIC, 65, "Third."),
            said(1, OTHERS, 4, "First."),
            said(2, OTHERS, 8, "Second."),
            saying(4, MIC, 70, "And"),
        ],
        Vec::new(),
    );
    let expected = [
        "0:04 Others",
        "Settled: First.",
        "Settled: Second.",
        "1:05 You",
        "Settled: Third.",
        "Open: And",
    ];
    assert_eq!(read(&of(&transcript, false)), expected);
    let ended = read(&of(&transcript, true));
    assert_eq!(ended.last().unwrap(), "Unconfirmed: And");
}

/// The segments are cut after each sentence, but the speaker did not stop.
#[test]
fn sentences_without_a_pause_are_one_passage() {
    let after = |id, source, at, words| {
        let mut segment = said(id, source, at, words);
        segment.end_frame = segment.start_frame + 5 * 48_000;
        segment
    };
    let mut segments = vec![
        after(1, OTHERS, 0, "One."),
        after(2, MIC, 3, "Yes."),
        after(3, OTHERS, 5, "Two."),
        saying(4, OTHERS, 10, "And"),
    ];
    let expected = [
        "0:00 Others",
        "Open: [One. Two.] And",
        "0:03 You",
        "Settled: Yes.",
    ];
    let open = of(&view(1, segments.clone(), Vec::new()), false);
    assert_eq!(read(&open), expected);
    segments[3] = after(4, OTHERS, 10, "And three.");
    let settled = of(&view(2, segments.clone(), Vec::new()), false);
    assert_eq!(read(&settled)[1], "Settled: One. Two. And three.");
    assert_eq!(open[1].key, settled[1].key);
    // After 15 seconds a new row begins, and after a pause too.
    segments.push(after(5, OTHERS, 15, "Four."));
    segments.push(after(6, OTHERS, 21, "Five."));
    let rows = read(&of(&view(3, segments, Vec::new()), true));
    assert_eq!(
        rows[4..],
        ["0:15 Others", "Settled: Four.", "Settled: Five."]
    );
}

/// Lost audio has no frames, so the segments around it touch.
#[test]
fn words_after_a_loss_stand_below_it() {
    for reason in [GapReason::AudioLost, GapReason::InputLost] {
        let before = said(1, MIC, 0, "Before the loss");
        let after = Segment {
            start_frame: before.end_frame,
            ..said(2, MIC, 5, "after the loss.")
        };
        let gaps = vec![gap(MIC, 3, Some(5), reason)];
        let shown = of(&view(1, vec![before, after], gaps), true);
        let shown = read(&shown);
        assert_eq!(shown.len(), 5, "{shown:?}");
        assert_eq!(shown[1], "Settled: Before the loss");
        assert_eq!(shown[3..], ["0:05 You", "Settled: after the loss."]);
    }
}

#[test]
fn a_revision_replaces_the_words_under_the_same_key() {
    let first = view(1, vec![saying(1, MIC, 4, "I think so")], Vec::new());
    let last = view(2, vec![said(1, MIC, 4, "I don’t think so.")], Vec::new());
    let (first, last) = (of(&first, false), of(&last, false));
    let keys = |rows: &[Row]| rows.iter().map(|it| it.key.clone()).collect::<Vec<_>>();
    assert_eq!(keys(&first), keys(&last));
    assert_eq!(read(&last), ["0:04 You", "Settled: I don’t think so."]);
}

#[test]
fn gaps_stand_where_words_are_missing_and_the_speaker_is_named_again() {
    let transcript = view(
        1,
        vec![
            said(1, OTHERS, 4, "Before."),
            said(2, OTHERS, 500, "After."),
        ],
        vec![
            gap(MIC, 0, Some(600), GapReason::NotOpened),
            gap(OTHERS, 420, Some(480), GapReason::AudioLost),
            gap(OTHERS, 590, Some(600), GapReason::Incomplete),
            gap(MIC, 580, Some(600), GapReason::Incomplete),
        ],
    );
    let expected = [
        "The microphone didn’t open · 10 min not recorded",
        "0:04 Others",
        "Settled: Before.",
        "Some audio of others was lost at 10:07 · 1 min not recorded",
        "8:20 Others",
        "Settled: After.",
        "Transcript incomplete from 10:09",
    ];
    assert_eq!(read(&of(&transcript, true)), expected);
}

/// A loss of audio, in milliseconds.
fn lost(source: Source, at: i64, length: i64) -> Gap {
    Gap {
        start_ns: at * 1_000_000,
        end: Some((0, (at + length) * 1_000_000)),
        ..gap(source, 0, None, GapReason::AudioLost)
    }
}

/// Everything that got no line, in milliseconds.
fn rest_of(unmarked: &Unmarked) -> i64 {
    let all = unmarked.audio.iter().chain(&unmarked.words);
    all.sum::<Duration>().as_millis() as i64
}

#[test]
fn only_a_loss_that_can_cost_a_word_gets_a_line() {
    let burst = |source, count: i64| (0..count).map(move |it| lost(source, 5000 + it * 120, 14));
    type Lines = &'static [(Source, i64, i64)];
    let failed = Gap {
        reason: GapReason::EngineFailed,
        ..lost(MIC, 5100, 60)
    };
    let table: [(&str, Vec<Gap>, Lines, i64); 15] = [
        ("nothing", vec![], &[], 0),
        ("one buffer", vec![lost(MIC, 5000, 14)], &[], 14),
        ("just below", vec![lost(MIC, 5000, 99)], &[], 99),
        (
            "at the limit",
            vec![lost(MIC, 5000, 100)],
            &[(MIC, 5000, 100)],
            0,
        ),
        (
            "at the start",
            vec![lost(MIC, 0, 14), lost(OTHERS, 0, 300)],
            &[(OTHERS, 0, 300)],
            14,
        ),
        (
            "at the end",
            vec![lost(MIC, 9700, 300), lost(OTHERS, 9986, 14)],
            &[(MIC, 9700, 300)],
            14,
        ),
        ("almost a burst", burst(MIC, 7).collect(), &[], 98),
        ("a burst", burst(MIC, 8).collect(), &[(MIC, 5000, 112)], 0),
        (
            "a burst goes on",
            burst(MIC, 20).collect(),
            &[(MIC, 5000, 280)],
            0,
        ),
        (
            "near",
            vec![lost(MIC, 5000, 50), lost(MIC, 5999, 50)],
            &[(MIC, 5000, 100)],
            0,
        ),
        (
            "not near",
            vec![lost(MIC, 5000, 50), lost(MIC, 6000, 50)],
            &[],
            100,
        ),
        (
            "two sources never add up to a burst",
            vec![lost(MIC, 5000, 60), lost(OTHERS, 5001, 60)],
            &[],
            120,
        ),
        (
            "lost audio and lost words never add up to a burst",
            vec![lost(MIC, 5000, 60), failed],
            &[],
            120,
        ),
        (
            "a burst takes nothing from the other source",
            vec![
                lost(OTHERS, 4990, 14),
                lost(MIC, 5000, 60),
                lost(OTHERS, 5010, 14),
                lost(MIC, 5100, 60),
                lost(OTHERS, 5110, 14),
            ],
            &[(MIC, 5000, 120)],
            42,
        ),
        (
            "a short loss beside a long one",
            vec![lost(MIC, 5000, 400), lost(MIC, 5500, 14)],
            &[(MIC, 5000, 400)],
            14,
        ),
    ];
    for (name, gaps, lines, rest) in table {
        let (marks, unmarked) = marks(&gaps);
        let shown: Vec<_> = marks
            .iter()
            .map(|it| {
                (
                    it.gap.source,
                    it.gap.start_ns / 1_000_000,
                    it.lost_ns.unwrap() / 1_000_000,
                )
            })
            .collect();
        assert_eq!(
            (shown.as_slice(), rest_of(&unmarked)),
            (lines, rest),
            "{name}"
        );
        let mut before = 0;
        for end in 0..=gaps.len() {
            let shown = super::marks(&gaps[..end]).0.len();
            assert!(
                shown >= before,
                "{name}: a line goes away while the meeting runs"
            );
            before = shown;
        }
    }
}

#[test]
fn a_steady_loss_that_never_gets_a_line_becomes_a_warning() {
    let steady = |source, count: i64| (0..count).map(move |it| lost(source, 5000 + it * 1000, 90));
    let both = || {
        let mut gaps: Vec<_> = steady(MIC, 11).chain(steady(OTHERS, 11)).collect();
        gaps.sort_by_key(|it| it.start_ns);
        gaps
    };
    for (name, gaps, total, warns) in [
        ("just below a second", steady(MIC, 11).collect(), 990, false),
        ("over a second", steady(MIC, 12).collect(), 1080, true),
        ("an hour", steady(OTHERS, 3600).collect(), 324_000, true),
        ("two sources never add up", both(), 2 * 990, false),
    ] {
        let (lines, unmarked) = marks(&gaps);
        assert!(lines.is_empty(), "{name}");
        assert_eq!(
            (rest_of(&unmarked), unmarked.warns),
            (total, warns),
            "{name}"
        );
        // The warning does not wait for the end of the meeting, or for words.
        let said = !of(&view(1, Vec::new(), gaps), false).is_empty();
        assert_eq!(said, warns, "{name}");
    }
}

#[test]
fn an_input_that_returns_says_when_and_one_that_does_not_never_claims_it() {
    let words = |end| {
        let transcript = view(1, talk(), vec![gap(MIC, 420, end, GapReason::InputLost)]);
        read(&of(&transcript, true)).pop().unwrap()
    };
    assert_eq!(words(None), "The microphone stopped at 10:07");
    let returned = "The microphone stopped at 10:07 and returned at 10:10 · 3 min not recorded";
    assert_eq!(words(Some(600)), returned);
}

/// The panel and the header of the note count in the store, this line counts by itself.
#[test]
fn a_short_loss_has_the_same_length_everywhere() {
    let mut gaps: Vec<_> = (0..95).map(|it| lost(MIC, 5000 + it * 1000, 20)).collect();
    gaps.insert(1, lost(MIC, 5010, 20));
    gaps.insert(2, lost(OTHERS, 5010, 20));
    let no_text = Gap {
        reason: GapReason::QueueFull,
        ..lost(OTHERS, 5015, 20)
    };
    gaps.insert(3, no_text);
    let (_, unmarked) = marks(&gaps);
    let line = "Short gaps aren’t marked above · 2 s of your voice · under 1 s of others · \
                under 1 s of others without text";
    assert_eq!(unmarked_text(&unmarked), line);
    let whole_meeting = MissingAudio {
        source: MIC,
        length: Duration::from_millis(1910),
        most_at_once: Duration::from_millis(20),
        whole: false,
    };
    assert_eq!(unmarked.audio[0], whole_meeting.length);
    let told = not_recorded(&[whole_meeting]).unwrap();
    assert_eq!(told, "Your voice has short gaps, 2 s in all.");
}

#[test]
fn a_second_without_text_warns_like_a_second_without_audio() {
    let steady = |count: i64| {
        (0..count).map(|it| Gap {
            reason: GapReason::EngineFailed,
            ..lost(MIC, 5000 + it * 1000, 90)
        })
    };
    for (count, warns) in [(11, false), (12, true)] {
        let gaps: Vec<_> = steady(count).collect();
        assert_eq!(marks(&gaps).1.warns, warns, "{count} gaps");
    }
}

#[test]
fn what_became_of_an_input_or_the_end_has_a_line_however_short() {
    for reason in [
        GapReason::InputLost,
        GapReason::NotOpened,
        GapReason::Incomplete,
    ] {
        let short = Gap {
            reason,
            ..lost(MIC, 5000, 14)
        };
        assert_eq!(marks(&[short]).0.len(), 1, "{reason:?}");
    }
    let goes_on = gap(MIC, 5, None, GapReason::AudioLost);
    assert_eq!(
        marks(&[goes_on]).0.len(),
        1,
        "nobody knows how long it gets"
    );
}

#[test]
fn short_losses_leave_the_talk_whole_and_are_told_once_at_its_end() {
    let words = vec![
        said(1, OTHERS, 4, "Thanks."),
        said(2, OTHERS, 8, "That sounds good."),
    ];
    let gaps = vec![lost(MIC, 6000, 14), lost(OTHERS, 7500, 14)];
    let transcript = view(1, words, gaps);
    let live = [
        "0:04 Others",
        "Settled: Thanks.",
        "Settled: That sounds good.",
    ];
    assert_eq!(read(&of(&transcript, false)), live);
    let part = |started_at| Part {
        started_at,
        ended: true,
        transcript: &transcript,
        sentences: &[],
    };
    let saved = read(&rows(&[part(START), part(START + 3_600_000)]));
    let total = "Short gaps aren’t marked above · under 1 s of your voice · under 1 s of others";
    assert_eq!(saved, [&live[..], &live[..], &[total]].concat());
    let quiet = view(1, Vec::new(), vec![lost(MIC, 6000, 14)]);
    assert!(of(&quiet, true).is_empty(), "the note has no transcript");
}

#[test]
fn every_gap_has_its_words_and_missing_words_are_not_called_missing_audio() {
    use GapReason::*;
    for (reason, mic, others) in [
        (
            AudioLost,
            "Some of your audio was lost at 10:07",
            "Some audio of others was lost at 10:07",
        ),
        (
            InputLost,
            "The microphone stopped at 10:07",
            "System audio stopped at 10:07",
        ),
        (
            NotOpened,
            "The microphone didn’t open",
            "System audio didn’t open",
        ),
        (
            QueueFull,
            "No text for you from 10:07",
            "No text for others from 10:07",
        ),
        (
            EngineFailed,
            "No text for you from 10:07",
            "No text for others from 10:07",
        ),
        (
            NoEngine,
            "No text for you from 10:07",
            "No text for others from 10:07",
        ),
        (
            Incomplete,
            "Transcript incomplete from 10:07",
            "Transcript incomplete from 10:07",
        ),
    ] {
        for (source, words) in [(MIC, mic), (OTHERS, others)] {
            let text = |seconds: Option<u64>| {
                let length = seconds.map(Duration::from_secs);
                let missing = Missing {
                    source,
                    reason,
                    at: START + 7 * 60_000,
                    length,
                };
                gap_text(&missing, &UTC)
            };
            assert_eq!(text(None), words);
            let ended = match reason {
                Incomplete => words.to_owned(),
                InputLost => {
                    let brief = words.replace("stopped", "stopped briefly");
                    assert_eq!(text(Some(5)), format!("{brief} · 5 s not recorded"));
                    let returned = words.replace("stopped", "stopped and returned");
                    format!("{returned} · 12 s not recorded")
                }
                QueueFull | EngineFailed | NoEngine => format!("{words} · 12 s"),
                _ => format!("{words} · 12 s not recorded"),
            };
            assert_eq!(text(Some(12)), ended);
        }
    }
}

#[test]
fn each_recording_of_a_note_has_its_own_times() {
    let transcript = view(1, talk(), vec![gap(MIC, 60, None, GapReason::InputLost)]);
    let part = |started_at| Part {
        started_at,
        ended: true,
        transcript: &transcript,
        sentences: &[],
    };
    let rows = rows(&[part(START), part(START + 3_600_000)]);
    let words = read(&rows);
    assert!(words.contains(&"The microphone stopped at 10:01".to_owned()));
    assert!(words.contains(&"The microphone stopped at 11:01".to_owned()));
    let mut keys: Vec<_> = rows.iter().map(|it| &it.key).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), rows.len(), "every key is unique");
}

#[test]
fn the_time_of_day_follows_the_user() {
    let twelve = Clock {
        twelve_hours: true,
        ..UTC
    };
    let hanoi = Clock {
        offset: Some(7 * 3600),
        ..UTC
    };
    let midnight = START - 10 * 3_600_000;
    assert_eq!(UTC.time(START), "10:00");
    assert_eq!(twelve.time(START), "10:00 AM");
    assert_eq!(twelve.time(midnight), "12:00 AM");
    assert_eq!(twelve.time(midnight + 12 * 3_600_000), "12:00 PM");
    assert_eq!(hanoi.time(START), "17:00");
    assert_eq!(UTC.date(START, START), "Mon, 14 Dec");
    let late = START + 8 * 3_600_000;
    assert_eq!(
        hanoi.date(late, late),
        "Tue, 15 Dec",
        "the day is local too"
    );
    let next_year = START + 31 * 86_400_000;
    assert_eq!(UTC.date(START, next_year), "Mon, 14 Dec 2026");
}

#[test]
fn kept_audio_without_a_note_has_a_date_and_a_size() {
    let kept = |minutes: Option<u64>, bytes| KeptAudio {
        last_written: minutes.map(|it| now() - Duration::from_secs(it * 60)),
        bytes,
    };
    assert_eq!(kept_audio(&[], &UTC, now()), None);
    for (list, title, detail) in [
        (
            vec![kept(Some(0), 48_900_000)],
            "Audio of an earlier recording is still on this Mac without its meeting.",
            "Recorded until Mon, 14 Dec, 10:42 · 48 MB.",
        ),
        (
            vec![kept(None, 10)],
            "Audio of an earlier recording is still on this Mac without its meeting.",
            "Its date is unknown · under 1 MB.",
        ),
        (
            vec![
                kept(Some(90), 700_000_000),
                kept(Some(2), 560_000_000),
                kept(None, 0),
            ],
            "Audio of 3 earlier recordings is still on this Mac without their meetings.",
            "The newest was recorded until Mon, 14 Dec, 10:40 · 1.2 GB in all.",
        ),
    ] {
        let message = kept_audio(&list, &UTC, now()).unwrap();
        assert_eq!(message.title, title);
        assert_eq!(message.detail.as_deref(), Some(detail));
    }
}

#[test]
fn an_outcome_names_the_state_only_when_nothing_is_missing() {
    let outcome = Outcome {
        generation: Generation(1),
        saved: SavedSetup {
            session: SessionId([2; 16]),
            note: NoteId([1; 16]),
        },
        title: "Weekly Sync".into(),
        kind: OutcomeKind::Saved,
        length: Duration::from_secs(2520),
        audio: Audio::NotKept,
        missing: Vec::new(),
        inputs: Vec::new(),
    };
    let header = |state, outcome| {
        let note = crate::note_window::tests::summary(state);
        stored_header(&note, outcome, &UTC, now())
    };
    let date = "Mon, 14 Dec · 10:00–10:42";
    let saved = header(SessionState::Saved, Some(&outcome));
    assert_eq!(
        (saved.line.as_str(), saved.sign),
        ("Saved · 42 min", Some(Icon::Done))
    );
    let reopened = header(SessionState::Saved, None);
    assert_eq!((reopened.line.as_str(), reopened.sign), (date, None));
    let lost = header(SessionState::Recoverable, Some(&outcome));
    assert_eq!(lost.line, date);
    let message = lost.message.unwrap();
    assert_eq!(message.title, "Saved up to 31:02.");
    assert_eq!(message.sign, Icon::Warning);
    for (audio, detail) in [
        (Audio::Kept, "The audio was kept."),
        (
            Audio::Partly {
                missing: Source::Microphone,
            },
            "Only the audio of others was kept.",
        ),
        (Audio::NotKept, "The audio wasn’t kept."),
        (Audio::Unavailable, "The audio can’t be found."),
        (Audio::Deleted, "The audio was deleted."),
    ] {
        let mut note = crate::note_window::tests::summary(SessionState::WordsMissing);
        note.sessions[0].audio = audio;
        let header = stored_header(&note, Some(&outcome), &UTC, now());
        assert_eq!((header.line.as_str(), header.sign), (date, None));
        let message = header.message.unwrap();
        assert_eq!(message.title, "Some words are missing.");
        assert_eq!(message.detail.as_deref(), Some(detail));
        assert_eq!(message.sign, Icon::Warning);
    }
    let nothing = header(SessionState::NothingTranscribed, Some(&outcome));
    let message = nothing.message.unwrap();
    assert_eq!(message.title, "Nothing from this meeting was kept.");
    assert_eq!(message.detail.as_deref(), Some(NOTHING_KEPT));
    assert_eq!(message.sign, Icon::Warning);
    assert_eq!(nothing.empty, "");

    let voice = "Your voice is missing for 12 min 30 s.";
    let rest = "The rest of the meeting isn’t in this note.";
    for (state, title, detail) in [
        (SessionState::Saved, voice, None),
        (
            SessionState::Recoverable,
            "Saved up to 31:02.",
            Some(format!("{rest} {voice}")),
        ),
        (
            SessionState::Failed,
            "This meeting couldn’t be saved.",
            None,
        ),
    ] {
        let mut note = crate::note_window::tests::summary(state);
        note.sessions[0].missing = vec![MissingAudio {
            source: MIC,
            length: Duration::from_secs(750),
            most_at_once: Duration::from_secs(750),
            whole: false,
        }];
        let header = stored_header(&note, Some(&outcome), &UTC, now());
        assert_eq!(header.line, date);
        let message = header.message.unwrap();
        assert_eq!((message.title.as_str(), message.detail), (title, detail));
    }
    let failed = header(SessionState::Failed, None);
    assert_eq!(
        failed.message.unwrap().title,
        "This meeting couldn’t be saved."
    );
    assert_eq!(failed.empty, "", "nothing says that nobody spoke");
    for state in [
        SessionState::Preparing,
        SessionState::Recording,
        SessionState::Stopping,
    ] {
        assert_eq!(header(state, Some(&outcome)).message, Some(unfinished()));
    }
}

// Vietnamese

fn place(segment: u64, range: std::ops::Range<usize>) -> Place {
    Place {
        segment: SegmentId(segment),
        range,
    }
}

fn sentence(at: i64, places: Vec<Place>, english: &str, vietnamese: Option<&str>) -> Sentence {
    Sentence {
        source: OTHERS,
        start_ns: at * 1_000_000_000,
        places,
        english: english.into(),
        vietnamese: vietnamese.map(Into::into),
    }
}

/// Four sentences of the call. The third one goes on in the next segment.
fn translated() -> (TranscriptView, Vec<Sentence>) {
    let words = "Good morning. Shall we start? We ship it";
    let mut next = said(2, OTHERS, 7, "on Monday. Then we rest.");
    next.start_frame = 7 * 48_000; // it follows at once
    let transcript = view(1, vec![said(1, OTHERS, 4, words), next], Vec::new());
    let sentences = vec![
        sentence(4, vec![place(1, 0..13)], "Good morning.", None),
        sentence(
            4,
            vec![place(1, 14..29)],
            "Shall we start?",
            Some("Bắt đầu nhé?"),
        ),
        sentence(
            4,
            vec![place(1, 30..40), place(2, 0..10)],
            "We ship it on Monday.",
            Some("Thứ Hai mình phát hành."),
        ),
        sentence(7, vec![place(2, 11..24)], "Then we rest.", None),
    ];
    (transcript, sentences)
}

fn translated_rows() -> Vec<Row> {
    let (transcript, sentences) = translated();
    rows(&[Part {
        started_at: START,
        ended: true,
        transcript: &transcript,
        sentences: &sentences,
    }])
}

#[test]
fn each_sentence_has_its_vietnamese_and_no_word_shows_twice() {
    let expected = [
        "0:04 Others",
        "Settled: Good morning.",
        "Settled: Shall we start? = Bắt đầu nhé?",
        "Settled: We ship it on Monday. = Thứ Hai mình phát hành.",
        "Settled: Then we rest.",
    ];
    assert_eq!(read(&translated_rows()), expected);
}

#[test]
fn a_note_without_vietnamese_reads_as_it_did_before() {
    let (transcript, mut sentences) = translated();
    for sentence in &mut sentences {
        sentence.vietnamese = None;
    }
    let part = |sentences| Part {
        started_at: START,
        ended: true,
        transcript: &transcript,
        sentences,
    };
    let words = |rows: Vec<Row>| read(&rows);
    // Joined by the core, the sentence is still cut only where the store cut it.
    sentences[2] = sentence(4, vec![place(1, 30..40)], "We ship it", None);
    sentences.insert(3, sentence(7, vec![place(2, 0..10)], "on Monday.", None));
    assert_eq!(words(rows(&[part(&sentences)])), words(rows(&[part(&[])])));
}

#[test]
fn a_sentence_is_found_in_the_row_that_shows_it() {
    let rows = translated_rows();
    let found = |segment, range| {
        let spot = Spot {
            part: 0,
            place: place(segment, range),
        };
        row_at(&rows, &spot).map(|row| read(std::slice::from_ref(row)).remove(0))
    };
    assert_eq!(found(1, 0..13).unwrap(), "Settled: Good morning.");
    assert_eq!(
        found(1, 30..40).unwrap(),
        "Settled: We ship it on Monday. = Thứ Hai mình phát hành."
    );
    assert_eq!(found(2, 11..24).unwrap(), "Settled: Then we rest.");
    assert_eq!(found(9, 0..1), None);
}

#[test]
fn the_list_calls_near_days_by_their_name() {
    const DAY: i64 = 86_400_000;
    for (ago, expected) in [(0, "Today"), (1, "Sun"), (6, "Tue"), (7, "7 Dec")] {
        assert_eq!(UTC.near_date(START - ago * DAY, START), expected);
    }
    assert_eq!(UTC.near_date(START, START + 100 * DAY), "14 Dec 2026");
    // Just after midnight, a meeting of an hour ago was yesterday.
    let midnight = START + 14 * 3_600_000;
    assert_eq!(UTC.near_date(midnight - 1, midnight), "Mon");
    assert_eq!(UTC.until_midnight(START), 14 * 3_600_000);
}
