use std::path::Path;
use std::time::Duration;

use rune::ElementInfo;
use rune::rune_a11y::{Live as Urgency, Role};
use rune::{Key, KeyEvent, Runtime};
use turnlilt_core::notes::{NoteSummary, Sentence, SessionState, SessionSummary};
use turnlilt_core::session::{
    Access, Generation, InputState, InputStatus, Meeting, MeetingState, MissingAudio, NoteId,
    Outcome, OutcomeKind, Phase, Problem, SavedSetup, SessionId, Source as Input,
};
use turnlilt_core::speech::SpeechState as Engine;
use turnlilt_core::transcript::{GapReason, Segment, SegmentId};
use turnlilt_core::{Core, KeptAudio};

use super::*;
use crate::note_samples::{MIC, OTHERS, START, gap, said, saying, talk, view as transcript};
use crate::testing::{
    LIGHT, LOOKS, Look, VoiceOver, assert_message_is_said_once, assert_nothing_is_cut, element,
    focused, picture, recording_core, settle, ui, until, window, words,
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
        project: None,
        sessions: vec![SessionSummary {
            id: SessionId([2; 16]),
            state,
            started_at: START,
            ended_at: Some(START + 42 * 60_000),
            saved_ns: 1862 * 1_000_000_000,
            audio: turnlilt_core::notes::KeptAudio::NotKept,
            missing: Vec::new(),
        }],
    }
}

fn during(phase: Phase, problem: Option<Problem>) -> Ui {
    let open = |source| InputStatus {
        source,
        state: InputState::Open,
        cause: None,
        access: None,
        overloads: 0,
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
        silent_since: None,
        problem,
        outcome: None,
        switch: None,
    };
    if phase != Phase::Idle {
        state.transcript = Some(Arc::default());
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
    ui.note.hear(&view);
    ui
}

fn stored(state: SessionState, words: Vec<Segment>, reason: Option<GapReason>) -> Ui {
    let mut ui = during(Phase::Idle, None);
    let gaps = reason.map(|reason| gap(MIC, 1862, Some(2520), reason));
    ui.note.open(Note {
        summary: summary(state),
        transcripts: vec![transcript(u64::MAX, words, gaps.into_iter().collect())],
        sentences: vec![Vec::new()],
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

#[rustfmt::skip]
type Case = (&'static str, fn() -> Ui, &'static [&'static str]);

const STATES: [Case; 29] = [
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
        "waiting-for-access",
        || {
            let mut ui = during(Phase::Preparing, None);
            newest(&mut ui).meeting.inputs[1].access = Some(Access::Needed);
            ui
        },
        &[
            "Starting…",
            "Turnlilt can’t hear this Mac yet. Allow access if macOS asks, or turn it on in System Settings.",
        ],
    ),
    (
        "stored-short-gaps",
        || {
            let mut ui = during(Phase::Idle, None);
            let mut lost = gap(MIC, 6, None, GapReason::AudioLost);
            lost.end = Some((0, lost.start_ns + 14_000_000));
            ui.note.open(Note {
                summary: summary(SessionState::Saved),
                transcripts: vec![transcript(u64::MAX, talk(), vec![lost])],
                sentences: vec![Vec::new()],
            });
            ui
        },
        &["Short gaps aren’t marked above · under 1 s of your voice"],
    ),
    (
        "live-silent",
        || {
            let mut ui = live(Phase::Recording, None, talking());
            newest(&mut ui).meeting.silent_since = Some(at(5));
            ui
        },
        &["Recording · 12 min · No sound from this Mac since 10:05"],
    ),
    (
        "broken",
        || {
            let mut ui = live(Phase::Recording, None, talking());
            let mut state = State::clone(newest(&mut ui));
            state.broken = true;
            state.transcript = None;
            state.meeting.revision += 1;
            state.meeting.phase = Phase::Idle;
            state.meeting.meeting = None;
            state.meeting.inputs.clear();
            assert_eq!(ui.note.follow(&Arc::new(state)), None);
            ui
        },
        &[
            "Weekly Sync",
            "Turnlilt can’t record any more.",
            "Quit and open it again. It then recovers what was saved.",
            "I can check with her this",
            "Not confirmed",
        ],
    ),
    (
        "unreadable",
        || {
            let mut ui = ui(Path::new("none"));
            ui.note.newest.unreadable = true;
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
        "live-without-speech",
        || {
            let mut ui = live(Phase::Recording, None, talking());
            newest(&mut ui).speech = Engine::NotWorking;
            ui
        },
        &[
            "There is no transcript right now. Recording continues. What is said now won’t be kept, because Keep Audio is off.",
            "I can check with her this",
        ],
    ),
    (
        "live-loading",
        || {
            let mut ui = during(Phase::Recording, None);
            newest(&mut ui).speech = Engine::Loading;
            ui
        },
        &["Recording · 12 min", "Getting the transcript ready…"],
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
            ui.note.hear(&transcript(1, talk(), gaps));
            ui
        },
        &[
            "The microphone stopped.",
            "Others are still being recorded. Your voice isn’t.",
            "The microphone stopped at 10:00",
        ],
    ),
    (
        "live-nothing-recorded",
        || {
            let missing = Problem::InputMissing {
                source: Input::Microphone,
            };
            let mut ui = during(Phase::Recording, Some(missing));
            for input in &mut newest(&mut ui).meeting.inputs {
                input.state = InputState::Lost;
            }
            let gaps = vec![gap(MIC, 40, None, GapReason::InputLost)];
            ui.note.hear(&transcript(1, talk(), gaps));
            ui
        },
        &[
            "Not recording right now",
            "The microphone stopped.",
            "System audio stopped.",
            "The microphone stopped at 10:00",
            "Stop Meeting",
        ],
    ),
    (
        "live-microphone-away",
        || {
            let missing = Problem::InputMissing {
                source: Input::Microphone,
            };
            let mut ui = during(Phase::Recording, Some(missing));
            let inputs = &mut newest(&mut ui).meeting.inputs;
            inputs.truncate(1);
            inputs[0].state = InputState::Lost;
            ui
        },
        &["Not recording right now", "The microphone stopped."],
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
        &["Some of your audio was lost at 10:31 · 10 min 58 s not recorded"],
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
        "words-missing",
        || {
            let gap = Some(GapReason::Incomplete);
            stored(SessionState::WordsMissing, talk(), gap)
        },
        &[
            "Some words are missing.",
            "The audio wasn’t kept.",
            "Transcript incomplete from 10:31",
        ],
    ),
    (
        "nothing-transcribed",
        || stored(SessionState::NothingTranscribed, Vec::new(), None),
        &[
            "Nothing from this meeting was kept.",
            "There is no transcript, and Keep Audio was off.",
        ],
    ),
    (
        "voice-missing",
        || {
            let mut ui = stored(SessionState::Saved, talk(), Some(GapReason::InputLost));
            let session = &mut ui.note.newest.stored.as_mut().unwrap().sessions[0];
            session.missing = vec![MissingAudio {
                source: Input::Microphone,
                length: Duration::from_secs(658),
                most_at_once: Duration::from_secs(658),
                whole: false,
            }];
            ui
        },
        &["Your voice is missing for 10 min 58 s."],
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
            ui.note.newest.stored.as_mut().unwrap().title = LONG.into();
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
            "Audio of an earlier recording is still on this Mac without its meeting.",
            "Recorded until Mon, 14 Dec, 10:00 · 48 MB.",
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
        audio: turnlilt_core::session::KeptAudio::NotKept,
        missing: Vec::new(),
        inputs: Vec::new(),
    }
}

#[test]
fn a_stored_note_can_be_opened_without_a_meeting() {
    assert!(!during(Phase::Idle, None).note.has_note());
    let ui = stored(SessionState::Saved, talk(), None);
    assert!(ui.note.has_note());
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
            if name == "live-nothing-recorded" || name == "live-microphone-away" {
                let claims = words
                    .iter()
                    .any(|it| it.contains("Recording") || it.contains("still being"));
                assert!(!claims, "{name}: {words:?}");
            }
            let stops = window.find_by_role("button", "Stop Meeting").is_ok();
            let phase = window.state.note.meeting().map(|it| it.phase);
            let runs = matches!(phase, Some(Phase::Preparing | Phase::Recording));
            assert_eq!(stops, runs, "{name}");
        }
        picture(&format!("note-{name}"), view, SIZE, make);
    }
    let long = STATES.iter().find(|it| it.0 == "long-title").unwrap().1;
    let mut narrow = window(long(), view, MIN_SIZE, LIGHT);
    settle(&mut narrow);
    assert_nothing_is_cut(&narrow, MIN_SIZE.0);
    picture("note-narrow", view, MIN_SIZE, long);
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
fn silence_shows_when_its_minute_is_over_and_not_with_the_next_one() {
    let wakes = |silent_since| {
        let mut ui = during(Phase::Recording, None);
        newest(&mut ui).meeting.silent_since = silent_since;
        shown(ui, LIGHT).wake_deadline().unwrap()
    };
    let half_over = at(12) - Duration::from_secs(30);
    assert!(wakes(Some(half_over)) < wakes(None));
}

#[test]
fn a_state_brings_its_words_and_an_old_one_changes_nothing() {
    let mut pane = during(Phase::Recording, None).note;
    let mut hear = |generation, revision, words| {
        let view = transcript(revision, vec![said(1, MIC, 1, words)], Vec::new());
        let mut next = State::clone(pane.state.as_ref().unwrap());
        next.meeting.generation = Generation(generation);
        next.meeting.revision = generation;
        next.transcript = Some(Arc::new(view));
        pane.follow(&Arc::new(next));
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
    let mut state = State::clone(&Core::open(profile.path()).unwrap().state());
    state.speech = Engine::Ready;
    state
}

fn saved_note() -> Note {
    Note {
        summary: summary(SessionState::Saved),
        transcripts: vec![transcript(u64::MAX, talk(), Vec::new())],
        sentences: vec![Vec::new()],
    }
}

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

fn unfinished_note() -> Note {
    Note {
        summary: summary(SessionState::Stopping),
        transcripts: vec![transcript(u64::MAX, talk()[..1].to_vec(), Vec::new())],
        sentences: vec![Vec::new()],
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
    let cases: [(OutcomeKind, Answer, bool); 4] = [
        (OutcomeKind::Incomplete, Ok(Some(unfinished_note())), true),
        (OutcomeKind::Incomplete, unreadable(), true),
        (OutcomeKind::Saved, unreadable(), false),
        (OutcomeKind::WordsMissing, unreadable(), false),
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
        let mut dismissed = State::clone(pane.state.as_ref().unwrap());
        dismissed.meeting.revision += 1;
        dismissed.meeting.outcome = None;
        pane.follow(&Arc::new(dismissed));
        let header = pane.header(false, &clock, at(42)).unwrap();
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
    pane.hear(&transcript(1, talk(), Vec::new()));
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
    pane.hear(&late);
    assert_eq!(
        pane.rows().len(),
        heard,
        "words after the end change nothing"
    );
    let clock = Clock {
        offset: Some(0),
        twelve_hours: false,
    };
    let header = pane.header(false, &clock, at(42)).unwrap();
    assert_eq!(
        (header.title.as_str(), header.line.as_str()),
        ("Weekly Sync", "Saved · 42 min")
    );
    pane.opened(Ok(Some(saved_note())));
    let header = pane.header(false, &clock, at(42)).unwrap();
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

fn stays(window: &mut Runtime<Ui>, id: u64, what: &str, change: impl FnOnce(&mut Ui)) {
    let before = speech_y(window, id);
    window.update(|ui, _| change(ui));
    for _ in 0..90 {
        window.frame(1.0 / 60.0);
        let moved = speech_y(window, id) - before;
        assert!(moved.abs() < 0.6, "{what} moved the text by {moved}");
    }
}

fn scroll(window: &mut Runtime<Ui>, by: f32) {
    window.wheel(300.0, 400.0, by);
    for _ in 0..90 {
        window.frame(1.0 / 60.0);
    }
}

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
        move |ui: &mut Ui| ui.note.hear(&view)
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
    for _until_the_top_edge_cuts_the_partial in 0..40 {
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
        ui.note.hear(&view);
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
    window.update(|ui, _| ui.note.hear(&view));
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
            for next in ["show-sidebar", "stop"] {
                window.key(KeyEvent::from(Key::Tab));
                window.frame(0.0);
                assert_eq!(focused(&window).as_deref(), Some(next), "{name}");
            }
        }
    }
    picture("note-focused", view, SIZE, || {
        let mut ui = live(Phase::Recording, None, talk());
        ui.keyboard_navigation = || true;
        ui
    });
}

#[test]
fn a_start_that_never_records_leaves_the_newest_note() {
    let mut ui = stored(SessionState::Saved, talk(), None);
    let sentence = "Good morning. Shall we start with the budget?".to_owned();
    let mut state = State::clone(ui.note.state.as_ref().unwrap());
    state.meeting = during(Phase::Preparing, None)
        .note
        .meeting()
        .unwrap()
        .clone();
    state.meeting.revision = 2;
    state.meeting.generation = Generation(2);
    state.meeting.meeting.as_mut().unwrap().started_at = None;
    ui.note.follow(&Arc::new(state.clone()));
    let mut window = window(ui, view, SIZE, LIGHT);
    assert!(!words(&window).contains(&sentence), "not of this meeting");
    state.meeting.revision = 3;
    state.meeting.phase = Phase::Stopping;
    window.update(|ui, _| {
        ui.note.follow(&Arc::new(state.clone()));
    });
    settle(&mut window);
    assert!(!words(&window).contains(&sentence), "not of this meeting");
    state.meeting.revision = 4;
    state.meeting.phase = Phase::Idle;
    state.meeting.meeting = None;
    window.update(|ui, _| {
        assert_eq!(ui.note.follow(&Arc::new(state)), None);
        assert!(ui.note.has_note());
    });
    settle(&mut window);
    assert!(words(&window).contains(&sentence));
}

#[test]
fn voiceover_does_not_count_the_minutes_but_hears_the_end() {
    let live = |ui: Ui| {
        let window = window(ui, view, SIZE, LIGHT);
        let tree = window.accessibility_json().to_string();
        tree.matches("live-polite").count()
    };
    let announcements_of_rune = 1;
    let recording = live(during(Phase::Recording, None));
    assert_eq!(recording, announcements_of_rune);
    let stopping = live(during(Phase::Stopping, None));
    assert_eq!(stopping, announcements_of_rune + 1);
}

#[test]
fn voiceover_says_each_message_of_the_note_once() {
    let (broken, advice) = meeting_text::BROKEN;
    let unfinished = note::unfinished();
    let kept = KeptAudio {
        last_written: None,
        bytes: 48_000_000,
    };
    type Case<'a> = (fn() -> Ui, &'a [&'a str], &'a dyn Fn(&mut Ui, bool));
    let cases: [Case<'_>; 4] = [
        (
            || stored(SessionState::Saved, talk(), None),
            &[NOT_EXPORTED],
            &|ui, shows| ui.show_problem(WindowId::Note, shows.then_some(NOT_EXPORTED)),
        ),
        (
            || stored(SessionState::Saved, talk(), None),
            &[
                "Audio of an earlier recording is still on this Mac without its meeting.",
                "Its date is unknown · 48 MB.",
            ],
            &|ui, shows| {
                newest(ui).kept_audio = shows.then_some(kept).into_iter().collect();
            },
        ),
        (
            || during(Phase::Idle, None),
            &[broken, advice],
            &|ui, shows| ui.note.broken = shows.then(|| "Weekly Sync".to_owned()),
        ),
        (
            || stopped(OutcomeKind::Incomplete),
            &[&unfinished.title, unfinished.detail.as_deref().unwrap()],
            &|ui, shows| ui.note.unfinished = shows,
        ),
    ];
    for (make, texts, show) in cases {
        assert_message_is_said_once(&mut shown(make(), LIGHT), texts, show);
    }
}

#[test]
fn the_note_says_how_a_meeting_ends_unless_the_panel_did() {
    let says = |window: &mut Runtime<Ui>, voiceover: &mut VoiceOver, state: State| {
        window.state.note.follow(&Arc::new(state));
        window.update(|_, _| {});
        settle(window);
        voiceover.news(window)
    };
    let (saving, saved) = ("Saving…", "Saved · 42 min");
    for (panel_speaks, has_words) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut window = shown(live(Phase::Recording, None, talk()), LIGHT);
        let mut voiceover = VoiceOver::listen(&window);
        let mut state = State::clone(window.state.note.state.as_ref().unwrap());
        if !has_words {
            window.state.note.live = None;
            state.transcript = None;
        }
        for meeting in 1..=2 {
            for line in [saving, saved] {
                state.meeting.revision += 1;
                if line == saving {
                    state.meeting.phase = Phase::Stopping;
                } else {
                    state.meeting.phase = Phase::Idle;
                    state.meeting.meeting = None;
                    state.meeting.outcome = Some(outcome(NoteId([1; 16])));
                }
                if panel_speaks && meeting == 1 {
                    window
                        .state
                        .note
                        .panel_said(format!("{line} Others were lost."));
                }
                let said = says(&mut window, &mut voiceover, state.clone());
                let expected = (Role::Status, Urgency::Polite, line.to_owned());
                let by_note = !panel_speaks || meeting == 2;
                assert_eq!(said, Vec::from_iter(by_note.then_some(expected)));
                let same = says(&mut window, &mut voiceover, state.clone());
                assert_eq!(same, [], "the next update says nothing");
            }
            window.state.note.opened(Ok(Some(saved_note())));
            assert!(window.state.note.saved().is_some());
            window.state.note.panel_said("Something else.".to_owned());
            settle(&mut window);
            assert_eq!(voiceover.news(&window), [], "an old line stays said");
            state = State::clone(during(Phase::Recording, None).note.state.as_ref().unwrap());
            (state.meeting.revision, state.meeting.generation) = (100, Generation(2));
            says(&mut window, &mut voiceover, state.clone());
        }
    }
}

#[test]
fn a_header_prints_no_title() {
    let header = Header {
        title: "Weekly Sync".into(),
        message: Some(note::Message {
            sign: Icon::Error,
            title: "Weekly Sync broke".into(),
            detail: None,
        }),
        ..Header::default()
    };
    assert!(!format!("{header:?}").contains("Weekly"));
}

#[test]
fn stop_in_the_note_window_stops_the_meeting() {
    let profile = tempfile::tempdir().unwrap();
    let core = recording_core(profile.path());
    let shared = core.share();
    let mut ui = live(Phase::Recording, None, talk());
    ui.core = Some(core);
    let mut window = shown(ui, LIGHT);
    window.click("stop");
    until(&shared, |state| state.meeting.outcome.is_some());
}

fn has_sign(window: &Runtime<Ui>, start: &str) -> bool {
    let elements = window.elements();
    let is_text = |it: &&ElementInfo| it.text.as_ref().is_some_and(|it| it.starts_with(start));
    let [x, y, _, height] = elements.iter().find(is_text).expect("the words").rect;
    elements.iter().any(|it| {
        let [left, top, w, h] = it.rect;
        (w, h) == (15.0, 15.0)
            && (0.0..12.0).contains(&(x - left - w))
            && top >= y - 2.0
            && top < y + height
    })
}

#[test]
fn short_gaps_get_a_sign_only_when_they_took_a_second() {
    for (count, warns) in [(11, false), (12, true)] {
        let steady = (0..count).map(|second| {
            let mut lost = gap(MIC, 5 + second, None, GapReason::AudioLost);
            lost.end = Some((0, lost.start_ns + 90_000_000));
            lost
        });
        let mut ui = during(Phase::Idle, None);
        ui.note.open(Note {
            summary: summary(SessionState::Saved),
            transcripts: vec![transcript(u64::MAX, talk(), steady.collect())],
            sentences: vec![Vec::new()],
        });
        let window = shown(ui, LIGHT);
        assert_eq!(has_sign(&window, "Short gaps"), warns, "{count} gaps");
    }
}

fn hour() -> Note {
    let mut sentences = Vec::new();
    let mut segments = Vec::new();
    for number in 0..900_u32 {
        let source = if number % 3 == 0 { MIC } else { OTHERS };
        let words = format!("This is sentence number {number} of the long meeting.");
        sentences.push(Sentence {
            source,
            start_ns: i64::from(number) * 4_000_000_000,
            places: vec![Place {
                segment: SegmentId(number.into()),
                range: 0..words.len(),
            }],
            english: words.as_str().into(),
            vietnamese: (source == OTHERS).then(|| format!("Câu số {number}.").into()),
        });
        segments.push(said(number.into(), source, i64::from(number) * 4, &words));
    }
    Note {
        summary: summary(SessionState::Saved),
        transcripts: vec![transcript(u64::MAX, segments, Vec::new())],
        sentences: vec![sentences],
    }
}

fn found_in_the_hour() -> Ui {
    let mut ui = during(Phase::Idle, None);
    let note = hour();
    let goal = Goal {
        session: note.summary.sessions[0].id,
        place: note.sentences[0][700].places[0].clone(),
    };
    ui.note.choose(Some(note.summary.id), Some(goal));
    ui.note.chosen_opened(note.summary.id, Ok(note));
    ui
}

#[test]
fn a_result_opens_at_its_line_with_its_vietnamese() {
    let window = shown(found_in_the_hour(), LIGHT);
    let [_, y, _, height] = element(&window, "speech-0-700").expect("in view").rect;
    assert!(y > 100.0 && y + height < SIZE.1, "{y}");
    assert!(words(&window).iter().any(|it| it == "Câu số 700."));
    picture("note-found", view, SIZE, found_in_the_hour);
}

#[test]
fn a_jump_in_the_open_note_moves_only_the_mark() {
    let mut ui = during(Phase::Idle, None);
    let note = hour();
    let id = note.summary.id;
    let goal = |number: usize| Goal {
        session: note.summary.sessions[0].id,
        place: note.sentences[0][number].places[0].clone(),
    };
    let (first, second) = (goal(700), goal(100));
    ui.note.opened(Ok(Some(note)));
    let mut window = shown(ui, LIGHT);
    for (goal, key) in [(first, "speech-0-700"), (second, "speech-0-100")] {
        window.take_announcements();
        window.update(|ui, _| {
            ui.note.choose(Some(id), Some(goal));
            assert_eq!(ui.note.rows().len(), 1500, "nothing is read again");
        });
        settle(&mut window);
        let [_, y, _, height] = element(&window, key).expect("in view").rect;
        assert!(y > 100.0 && y + height < SIZE.1, "{key}: {y}");
        let marked = window.find_by_role("group", MARKED).expect("one mark");
        assert!(marked.path.contains(key), "{}", marked.path);
        let said = window.take_announcements();
        assert!(said.iter().any(|(it, _)| it.starts_with(MARKED)));
    }
    window.update(|ui, _| ui.note.choose(Some(id), None));
    settle(&mut window);
    assert!(window.find_by_role("group", MARKED).is_err());
    assert!(element(&window, "speech-0-0").is_some(), "at the beginning");
}

#[test]
fn an_hour_opens_in_a_moment() {
    let mut window = shown(during(Phase::Idle, None), LIGHT);
    let note = hour();
    let id = note.summary.id;
    let begun = std::time::Instant::now();
    window.update(|ui, _| {
        ui.note.choose(Some(id), None);
        ui.note.chosen_opened(id, Ok(note));
    });
    window.frame(0.0);
    let took = begun.elapsed();
    let enough_for_an_unoptimized_build = Duration::from_secs(3);
    assert!(took < enough_for_an_unoptimized_build, "{took:?}");
    println!("an hour opens in {took:?}");
}

#[test]
fn a_chosen_note_stays_while_a_meeting_starts_and_open_note_goes_back() {
    let mut ui = found_in_the_hour();
    let recording = during(Phase::Recording, None);
    let mut state = State::clone(recording.note.state.as_ref().unwrap());
    state.meeting.revision += 1;
    state.meeting.generation = Generation(2);
    ui.note.follow(&Arc::new(state));
    assert!(ui.note.saved().is_some());
    let window = shown(ui, LIGHT);
    assert!(window.find_by_role("button", "Stop Meeting").is_err());
    let mut ui = window.state;
    ui.note.choose(None, None);
    let window = shown(ui, LIGHT);
    assert!(window.find_by_role("button", "Stop Meeting").is_ok());
}

#[test]
fn every_note_shows_its_project_and_only_a_saved_one_can_be_exported_and_renamed() {
    let saved = shown(stored(SessionState::Saved, talk(), None), LIGHT);
    let mut live = live(Phase::Recording, None, talk());
    let note = summary(SessionState::Recording);
    let meeting = newest(&mut live).meeting.meeting.as_mut().unwrap();
    meeting.saved = Some(SavedSetup {
        session: note.sessions[0].id,
        note: note.id,
    });
    live.library.notes = vec![note];
    let live = shown(live, LIGHT);
    for window in [&saved, &live] {
        let project = window.find_by_role("button", "Project, No Project");
        assert!(project.is_ok());
    }
    for name in ["Export…", "More"] {
        assert!(saved.find_by_role("button", name).is_ok(), "{name}");
        assert!(live.find_by_role("button", name).is_err(), "{name}");
    }
}
