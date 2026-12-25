use std::path::Path;
use std::time::Duration;

use rune::{Key, KeyEvent, Runtime};
use turnlilt_core::notes::{NoteSummary, SessionState, SessionSummary};
use turnlilt_core::session::{
    Generation, InputState, InputStatus, Meeting, MeetingState, NoteId, Outcome, OutcomeKind,
    Phase, Problem, SavedSetup, SessionId, Source as Input,
};
use turnlilt_core::transcript::{GapReason, Segment};
use turnlilt_core::{Core, KeptAudio};

use super::*;
use crate::note_samples::{MIC, OTHERS, START, gap, said, saying, talk, view as transcript};
use crate::testing::{
    LIGHT, LOOKS, Look, assert_nothing_is_cut, element, focused, picture, settle, ui, window, words,
};

const LONG: &str =
    "Họp lập kế hoạch quý với toàn bộ nhóm sản phẩm và Nguyễn Thị Phương Thảo, Trần Đặng Ngọc Ẩn";

fn at(minutes: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(START.unsigned_abs() + minutes * 60_000)
}

pub(crate) fn summary(state: SessionState) -> NoteSummary {
    NoteSummary {
        id: NoteId([1; 16]),
        title: "Weekly Sync".into(),
        created_at: START,
        sessions: vec![SessionSummary {
            id: SessionId([2; 16]),
            state,
            started_at: START,
            ended_at: Some(START + 42 * 60_000),
            saved_ns: 1862 * 1_000_000_000,
        }],
    }
}

/// The app with this meeting state, 12 minutes after the start.
fn during(phase: Phase, problem: Option<Problem>) -> Ui {
    let open = |source| InputStatus {
        source,
        state: InputState::Open,
    };
    let mut state = core_state();
    state.meeting = MeetingState {
        revision: 1,
        generation: Generation(1),
        phase,
        meeting: None,
        inputs: vec![open(Input::Microphone), open(Input::SystemAudio)],
        indicator: false,
        can_start: false,
        problem,
        outcome: None,
        switch: None,
    };
    if phase != Phase::Idle {
        state.meeting.meeting = Some(Meeting {
            title: "Weekly Sync".into(),
            saved: None,
            started_at: Some(at(0)),
        });
    }
    let mut ui = ui(Path::new("none"));
    ui.note.offset = Some(0);
    ui.note.state = Some(Arc::new(state));
    ui
}

fn newest(ui: &mut Ui) -> &mut State {
    Arc::make_mut(ui.note.state.as_mut().unwrap())
}

fn live(phase: Phase, problem: Option<Problem>, words: Vec<Segment>) -> Ui {
    let mut ui = during(phase, problem);
    let view = transcript(1, words, Vec::new());
    ui.note.hear(Generation(1), &view);
    ui
}

fn stored(state: SessionState, words: Vec<Segment>, reason: Option<GapReason>) -> Ui {
    let mut ui = during(Phase::Idle, None);
    let gaps = reason.map(|reason| gap(MIC, 1862, Some(2520), reason));
    ui.note.open(Note {
        summary: summary(state),
        transcripts: vec![transcript(u64::MAX, words, gaps.into_iter().collect())],
    });
    ui
}

fn shown(ui: Ui, look: Look) -> Runtime<Ui> {
    let mut shown = window(ui, view, SIZE, look);
    shown.set_wall_time(at(12));
    settle(&mut shown);
    shown
}

fn talking() -> Vec<Segment> {
    let mut words = talk();
    words.push(saying(5, MIC, 52, "I can check with her this"));
    words
}

/// Every state of the window by name, and the sentences that must be on it.
#[rustfmt::skip]
/// A name, the state and the words it shows.
type Case = (&'static str, fn() -> Ui, &'static [&'static str]);

const STATES: [Case; 18] = [
    (
        "none",
        || ui(Path::new("none")),
        &["Your meeting notes appear here."],
    ),
    (
        "starting",
        || during(Phase::Preparing, None),
        &["Weekly Sync", "Starting…", "Stop Meeting"],
    ),
    (
        "unreadable",
        || {
            let mut ui = ui(Path::new("none"));
            ui.note.unreadable = true;
            ui
        },
        &["The newest note couldn’t be opened."],
    ),
    (
        "live-empty",
        || during(Phase::Recording, None),
        &[
            "Recording · 12 min",
            "The transcript appears here as people speak.",
            "Stop Meeting",
        ],
    ),
    (
        "live",
        || live(Phase::Recording, None, talking()),
        &[
            "Recording · 12 min",
            "You",
            "Others",
            "I can check with her this",
        ],
    ),
    (
        "live-microphone-lost",
        || {
            let mut ui = during(
                Phase::Recording,
                Some(Problem::InputMissing {
                    source: Input::Microphone,
                }),
            );
            let gaps = vec![gap(MIC, 40, None, GapReason::InputLost)];
            ui.note.hear(Generation(1), &transcript(1, talk(), gaps));
            ui
        },
        &[
            "Microphone disconnected.",
            "Others are still being recorded. Your voice isn’t.",
            "Microphone disconnected at 10:00",
        ],
    ),
    (
        "live-system-audio-lost",
        || {
            live(
                Phase::Recording,
                Some(Problem::InputMissing {
                    source: Input::SystemAudio,
                }),
                talk(),
            )
        },
        &[
            "System audio stopped.",
            "Your microphone is still being recorded. Others aren’t.",
        ],
    ),
    (
        "live-may-be-open",
        || {
            live(
                Phase::Stopping,
                Some(Problem::InputMayBeOpen {
                    source: Input::Microphone,
                }),
                talk(),
            )
        },
        &["The microphone may still be on. Quit Turnlilt to turn it off."],
    ),
    (
        "saving",
        || live(Phase::Stopping, None, talk()),
        &["Saving…"],
    ),
    (
        "saved",
        || {
            let mut ui = stored(SessionState::Saved, talk(), None);
            newest(&mut ui).meeting.outcome = Some(outcome(NoteId([1; 16])));
            ui
        },
        &["Saved · 42 min"],
    ),
    (
        "reopened",
        || stored(SessionState::Saved, talk(), None),
        &["Mon, 14 Dec · 10:00–10:42"],
    ),
    (
        "reopened-gap",
        || stored(SessionState::Saved, talk(), Some(GapReason::AudioLost)),
        &["Some of your audio was lost at 10:31 · 10 min not recorded"],
    ),
    (
        "recoverable",
        || {
            stored(
                SessionState::Recoverable,
                talking(),
                Some(GapReason::Incomplete),
            )
        },
        &[
            "Saved up to 31:02.",
            "The rest of the meeting isn’t in this note.",
            "Transcript incomplete from 10:31",
            "Not confirmed",
        ],
    ),
    (
        "unfinished",
        unfinished,
        &[
            "Stopped at 31:02. Everything before that is saved.",
            "The end of this meeting may not be saved.",
            "Turnlilt checks this note the next time it opens.",
            "Not confirmed",
        ],
    ),
    (
        "failed",
        || stored(SessionState::Failed, Vec::new(), None),
        &["This meeting couldn’t be saved."],
    ),
    (
        "no-speech",
        || stored(SessionState::Saved, Vec::new(), None),
        &["This note has no transcript."],
    ),
    (
        "long-title",
        || {
            let mut ui = stored(SessionState::Recoverable, talk(), None);
            ui.note.stored.as_mut().unwrap().title = LONG.into();
            ui
        },
        &[LONG],
    ),
    (
        "kept-audio",
        || {
            let mut ui = stored(SessionState::Saved, talk(), None);
            newest(&mut ui).kept_audio = vec![KeptAudio {
                last_written: Some(at(0)),
                bytes: 48_000_000,
            }];
            ui
        },
        &[
            "Audio was kept without its note.",
            "Recorded until Mon, 14 Dec, 10:00 · 48 MB. It’s still on this Mac.",
        ],
    ),
];

fn outcome(note: NoteId) -> Outcome {
    Outcome {
        generation: Generation(1),
        saved: SavedSetup {
            session: SessionId([2; 16]),
            note,
        },
        title: "Weekly Sync".into(),
        kind: OutcomeKind::Saved,
        length: Duration::from_secs(2520),
    }
}

#[test]
fn every_state_says_what_is_true_and_cuts_nothing() {
    for (name, make, sentences) in STATES {
        for look in LOOKS {
            let window = shown(make(), look);
            let words = words(&window);
            for sentence in sentences {
                let found = words.iter().any(|it| it == sentence);
                assert!(found, "{name}: no “{sentence}” in {words:?}");
            }
            assert_nothing_is_cut(&window, SIZE.0);
            let stops = window.find_by_role("button", "Stop Meeting").is_ok();
            let phase = window.state.note.meeting().map(|it| it.phase);
            let runs = matches!(phase, Some(Phase::Preparing | Phase::Recording));
            assert_eq!(stops, runs, "{name}");
        }
        picture(&format!("note-{name}"), view, SIZE, make);
    }
    let mut narrow = window(STATES[16].1(), view, MIN_SIZE, LIGHT);
    settle(&mut narrow);
    assert_nothing_is_cut(&narrow, MIN_SIZE.0);
    picture("note-narrow", view, MIN_SIZE, STATES[16].1);
}

#[test]
fn the_outcome_of_another_meeting_is_not_shown() {
    let mut ui = stored(SessionState::Saved, talk(), None);
    let other = outcome(NoteId([9; 16]));
    newest(&mut ui).meeting.outcome = Some(other);
    let words = words(&shown(ui, LIGHT));
    assert!(!words.iter().any(|it| it == "Saved · 42 min"));
}

#[test]
fn the_minutes_go_on_without_an_event() {
    let mut window = shown(during(Phase::Recording, None), LIGHT);
    assert!(window.wake_deadline().is_some());
    window.set_wall_time(at(13));
    settle(&mut window);
    assert!(words(&window).iter().any(|it| it == "Recording · 13 min"));
}

#[test]
fn old_views_and_earlier_meetings_change_nothing() {
    let mut pane = during(Phase::Recording, None).note;
    let mut hear = |generation, revision, words| {
        let view = transcript(revision, vec![said(1, MIC, 1, words)], Vec::new());
        if generation > pane.meeting().unwrap().generation.0 {
            let mut next = State::clone(pane.state.as_ref().unwrap());
            next.meeting.generation = Generation(generation);
            next.meeting.revision += 1;
            pane.follow(&Arc::new(next));
        }
        pane.hear(Generation(generation), &view);
        match &pane.rows().last().unwrap().content {
            Content::Speech { text, .. } => text.as_str().to_owned(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(hear(1, 5, "five"), "five");
    assert_eq!(hear(1, 4, "four"), "five");
    assert_eq!(hear(1, 5, "again"), "five");
    assert_eq!(hear(2, 1, "next meeting"), "next meeting");
    assert_eq!(hear(1, 9, "late"), "next meeting");
}

fn core_state() -> State {
    let profile = tempfile::tempdir().unwrap();
    State::clone(&Core::open(profile.path()).unwrap().state())
}

fn saved_note() -> Note {
    Note {
        summary: summary(SessionState::Saved),
        transcripts: vec![transcript(u64::MAX, talk(), Vec::new())],
    }
}

/// A meeting that stopped after 31 minutes while someone was speaking.
fn stopped(kind: OutcomeKind) -> Ui {
    let mut ui = live(Phase::Recording, None, talking());
    let mut state = State::clone(ui.note.state.as_ref().unwrap());
    state.meeting.revision += 1;
    state.meeting.phase = Phase::Idle;
    state.meeting.meeting = None;
    state.meeting.outcome = Some(Outcome {
        kind,
        length: Duration::from_secs(1862),
        ..outcome(NoteId([1; 16]))
    });
    ui.note.follow(&Arc::new(state));
    ui
}

/// The note as the store has it when it could not finish the session.
fn unfinished_note() -> Note {
    Note {
        summary: summary(SessionState::Stopping),
        transcripts: vec![transcript(u64::MAX, talk()[..1].to_vec(), Vec::new())],
    }
}

fn unfinished() -> Ui {
    let mut ui = stopped(OutcomeKind::Incomplete);
    ui.note.opened(Ok(Some(unfinished_note())));
    ui
}

#[test]
fn the_live_words_stay_when_the_note_is_unfinished_or_cannot_be_read() {
    let profile = tempfile::tempdir().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let unreadable = || core.note(&NoteId([9; 16])).map(Some);
    type Answer = Result<Option<Note>, CoreError>;
    let cases: [(OutcomeKind, Answer, bool); 3] = [
        (OutcomeKind::Incomplete, Ok(Some(unfinished_note())), true),
        (OutcomeKind::Incomplete, unreadable(), true),
        // It is saved, only not readable now.
        (OutcomeKind::Saved, unreadable(), false),
    ];
    let clock = Clock {
        offset: Some(0),
        twelve_hours: false,
    };
    for (kind, answer, warns) in cases {
        let mut pane = stopped(kind).note;
        let heard = pane.rows().to_vec();
        pane.opened(answer);
        assert_eq!(pane.rows(), heard);
        // The user dismisses the outcome in the panel.
        let mut state = State::clone(pane.state.as_ref().unwrap());
        state.meeting.revision += 1;
        state.meeting.outcome = None;
        pane.follow(&Arc::new(state));
        let header = pane.header(&clock, at(42)).unwrap();
        assert_eq!(header.message.is_some(), warns);
        assert_eq!(header.title, "Weekly Sync");
    }
}

#[test]
fn the_window_follows_a_meeting_and_reads_its_note_once_it_ended() {
    let mut pane = NotePane::default();
    let mut state = core_state();
    assert_eq!(pane.follow(&Arc::new(state.clone())), None);
    pane.opened(Ok(Some(saved_note())));
    assert!(!pane.rows().is_empty(), "the newest note is reopened");

    state.meeting = during(Phase::Recording, None)
        .note
        .meeting()
        .unwrap()
        .clone();
    state.meeting.revision = 2;
    assert_eq!(pane.follow(&Arc::new(state.clone())), None);
    assert!(pane.rows().is_empty(), "the old words are gone");
    pane.opened(Ok(Some(saved_note())));
    assert!(
        pane.rows().is_empty(),
        "a late answer does not cover a meeting"
    );
    pane.hear(Generation(1), &transcript(1, talk(), Vec::new()));
    let heard = pane.rows().len();

    let mut ended = state.clone();
    ended.meeting.revision = 4;
    ended.meeting.phase = Phase::Idle;
    ended.meeting.meeting = None;
    let note = NoteId([1; 16]);
    ended.meeting.outcome = Some(outcome(note));
    assert_eq!(pane.follow(&Arc::new(ended.clone())), Some(note));
    assert_eq!(
        pane.follow(&Arc::new(ended.clone())),
        None,
        "it is read once"
    );
    assert_eq!(pane.rows().len(), heard, "the words stay until it is read");
    assert_eq!(
        pane.follow(&Arc::new(state.clone())),
        None,
        "an older state changes nothing"
    );
    assert!(!pane.records());
    let late = transcript(9, vec![said(1, MIC, 1, "late")], Vec::new());
    pane.hear(Generation(1), &late);
    assert_eq!(
        pane.rows().len(),
        heard,
        "words after the end change nothing"
    );
    let clock = Clock {
        offset: Some(0),
        twelve_hours: false,
    };
    let header = pane.header(&clock, at(42)).unwrap();
    assert_eq!(
        (header.title.as_str(), header.line.as_str()),
        ("Weekly Sync", "Saved · 42 min")
    );
    pane.opened(Ok(Some(saved_note())));
    let header = pane.header(&clock, at(42)).unwrap();
    assert_eq!(header.line, "Saved · 42 min");
}

#[test]
fn a_meeting_that_was_not_saved_has_no_note_to_read() {
    let mut pane = NotePane::default();
    let mut state = core_state();
    let mut lost = outcome(NoteId([1; 16]));
    lost.kind = OutcomeKind::NotSaved;
    state.meeting.outcome = Some(lost);
    assert_eq!(pane.follow(&Arc::new(state.clone())), None);
}

// Reading position

/// Sixty finals, two seconds of silence between them.
fn long_talk() -> Vec<Segment> {
    (0..60)
        .map(|id| {
            let source = if id / 3 % 2 == 0 { MIC } else { OTHERS };
            let words = "One more sentence about the plan. ".repeat(1 + id as usize % 4);
            said(id + 1, source, id as i64 * 10 + 5, words.trim())
        })
        .collect()
}

fn speech_y(window: &Runtime<Ui>, id: u64) -> f32 {
    let key = format!("speech-0-{id}");
    element(window, &key)
        .unwrap_or_else(|| panic!("{key} is gone"))
        .rect[1]
}

/// Applies a change and checks at every frame of its animation that the row did not move.
fn stays(window: &mut Runtime<Ui>, id: u64, what: &str, change: impl FnOnce(&mut Ui)) {
    let before = speech_y(window, id);
    window.update(|ui, _| change(ui));
    for _ in 0..90 {
        window.frame(1.0 / 60.0);
        let moved = speech_y(window, id) - before;
        assert!(moved.abs() < 0.6, "{what} moved the text by {moved}");
    }
}

/// Scrolls up by this much, as a trackpad does, until nothing moves.
fn scroll(window: &mut Runtime<Ui>, by: f32) {
    window.wheel(300.0, 400.0, by);
    for _ in 0..90 {
        window.frame(1.0 / 60.0);
    }
}

/// The first settled row that starts inside the transcript.
fn reading(window: &Runtime<Ui>) -> u64 {
    let top = element(window, "transcript").unwrap().rect[1];
    let settled =
        |id: &u64| element(window, &format!("speech-0-{id}")).is_some_and(|it| it.rect[1] >= top);
    (1..=60).find(settled).unwrap()
}

#[test]
fn the_text_that_is_read_never_moves() {
    let mut window = shown(live(Phase::Recording, None, long_talk()), LIGHT);
    scroll(&mut window, 2400.0);
    let row = reading(&window);
    assert!((5..50).contains(&row), "in the middle: {row}");
    let long = "A late sentence that takes more than one line in the window, because someone \
                explained every part of it at length and nobody interrupted.";
    let start = row as i64 * 10 - 5;
    let hear = |revision, change: fn(&mut Vec<Segment>, i64, &str), gaps| {
        let mut words = long_talk();
        change(&mut words, start, long);
        let view = transcript(revision, words, gaps);
        move |ui: &mut Ui| ui.note.hear(Generation(1), &view)
    };
    type Step = (&'static str, fn(&mut Vec<Segment>, i64, &str));
    let steps: [Step; 7] = [
        ("a partial at the end", |words, _, _| {
            words.push(saying(90, MIC, 700, "And"))
        }),
        ("a longer partial", |words, _, long| {
            words.push(saying(90, MIC, 700, long))
        }),
        ("its final", |words, _, _| {
            words.push(said(90, MIC, 700, "And so on."))
        }),
        ("a partial above", |words, start, _| {
            words.push(saying(91, OTHERS, start - 33, "Late"))
        }),
        ("a longer partial above", |words, start, long| {
            words.push(saying(91, OTHERS, start - 33, long))
        }),
        ("no words above", |_, _, _| {}),
        ("a final above", |words, start, long| {
            words.push(said(91, OTHERS, start - 33, long))
        }),
    ];
    let mut revision = 1;
    for (what, change) in steps {
        revision += 1;
        stays(&mut window, row, what, hear(revision, change, Vec::new()));
    }
    let lost = vec![gap(MIC, 20, Some(22), GapReason::QueueFull)];
    stays(
        &mut window,
        row,
        "a gap above",
        hear(revision + 1, |_, _, _| {}, lost),
    );
}

#[test]
fn a_partial_at_the_top_edge_does_not_hold_the_position() {
    let mut words = long_talk();
    words[29].is_final = false;
    let mut window = shown(live(Phase::Recording, None, words.clone()), LIGHT);
    // Scrolls until the top edge cuts through the words that still change.
    for _ in 0..40 {
        let top = element(&window, "transcript").unwrap().rect[1];
        let by = element(&window, "speech-0-30").map_or(400.0, |it| {
            let [_, y, _, height] = it.rect;
            top - height / 2.0 - y
        });
        if by.abs() < 1.0 {
            break;
        }
        scroll(&mut window, by);
    }
    let row = reading(&window);
    assert_eq!(row, 31);
    words[29].text = "A much longer result that replaces the earlier words. "
        .repeat(5)
        .into();
    let view = transcript(2, words, Vec::new());
    stays(&mut window, row, "a partial at the edge", |ui| {
        ui.note.hear(Generation(1), &view);
    });
}

#[test]
fn increase_contrast_makes_the_times_darker() {
    let [plain, strong] = [LOOKS[0], LOOKS[2]].map(|look| {
        let window = shown(stored(SessionState::Saved, talk(), None), look);
        let mut elements = window.elements().into_iter();
        let time = elements.find(|it| it.text.as_deref() == Some("0:04"));
        time.unwrap().text_color.unwrap()
    });
    assert!(strong.r < plain.r, "{strong:?} after {plain:?}");
}

#[test]
fn a_reopened_note_begins_at_its_beginning() {
    let window = shown(stored(SessionState::Saved, long_talk(), None), LIGHT);
    let top = element(&window, "transcript").unwrap().rect[1];
    let first = speech_y(&window, 1);
    assert!(first > top && first < top + 80.0, "{first} under {top}");
}

#[test]
fn at_the_end_the_newest_words_stay_in_view() {
    let mut window = shown(live(Phase::Recording, None, long_talk()), LIGHT);
    let mut words = long_talk();
    words.push(said(90, MIC, 700, "The newest sentence."));
    let view = transcript(2, words, Vec::new());
    window.update(|ui, _| ui.note.hear(Generation(1), &view));
    settle(&mut window);
    let [_, y, _, height] = element(&window, "speech-0-90").unwrap().rect;
    assert!(y > 0.0 && y + height <= SIZE.1 + 0.6);
}

#[test]
fn reading_has_the_first_focus_in_every_state_and_stop_comes_after_it() {
    for (name, make, _) in STATES {
        assert_eq!(focused(&shown(make(), LIGHT)), None, "{name}");
        let mut ui = make();
        ui.keyboard_navigation = || true;
        let mut window = shown(ui, LIGHT);
        assert_eq!(focused(&window).as_deref(), Some("transcript"), "{name}");
        if window.find_by_role("button", "Stop Meeting").is_ok() {
            window.key(KeyEvent::from(Key::Tab));
            window.frame(0.0);
            assert_eq!(focused(&window).as_deref(), Some("stop"), "{name}");
        }
    }
    picture("note-focused", view, SIZE, || {
        let mut ui = live(Phase::Recording, None, talk());
        ui.keyboard_navigation = || true;
        ui
    });
}
