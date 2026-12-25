use turnlilt_core::session::{
    Generation, InputStatus, Meeting, NoteId, OperationId, PendingSwitch, SavedSetup, SessionId,
    SwitchKind, SwitchPhase,
};

use super::*;
use crate::reply::{Content, Reply};

const LONG: &str = "Quarterly planning with the whole product group";
const CUT: &str = "Quarterly planning with the w…";
const MIC: Source = Source::Microphone;
const SYSTEM: Source = Source::SystemAudio;

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(10_000)
}

fn nothing() -> MeetingState {
    MeetingState {
        revision: 0,
        generation: Generation(0),
        phase: Phase::Idle,
        meeting: None,
        inputs: Vec::new(),
        indicator: false,
        can_start: true,
        problem: None,
        outcome: None,
        switch: None,
    }
}

fn recording_for(seconds: u64) -> MeetingState {
    let open = |source| InputStatus {
        source,
        state: InputState::Open,
    };
    MeetingState {
        generation: Generation(1),
        phase: Phase::Recording,
        meeting: Some(Meeting {
            title: "Weekly Sync".into(),
            saved: None,
            started_at: Some(now() - Duration::from_secs(seconds)),
        }),
        inputs: vec![open(MIC), open(SYSTEM)],
        indicator: true,
        can_start: false,
        ..nothing()
    }
}

fn stopping() -> MeetingState {
    MeetingState {
        phase: Phase::Stopping,
        indicator: false,
        ..recording_for(60)
    }
}

fn outcome(kind: OutcomeKind, seconds: u64) -> Outcome {
    Outcome {
        generation: Generation(1),
        saved: SavedSetup {
            session: SessionId([2; 16]),
            note: NoteId([1; 16]),
        },
        title: "Weekly Sync".into(),
        kind,
        length: Duration::from_secs(seconds),
    }
}

fn ended(kind: OutcomeKind, seconds: u64) -> MeetingState {
    MeetingState {
        generation: Generation(1),
        outcome: Some(outcome(kind, seconds)),
        ..nothing()
    }
}

fn during(problem: Problem) -> MeetingState {
    MeetingState {
        problem: Some(problem),
        ..recording_for(60)
    }
}

fn never_opened(source: Source) -> MeetingState {
    let mut state = during(Problem::InputMissing { source });
    let mut inputs = state.inputs.iter_mut();
    inputs.find(|it| it.source == source).unwrap().state = InputState::Missing;
    state
}

fn blocked(blocker: Blocker) -> MeetingState {
    MeetingState {
        problem: Some(Problem::NotStarted { blocker }),
        ..nothing()
    }
}

fn switch_blocked_by(blocker: Blocker) -> MeetingState {
    during(Problem::SwitchBlocked {
        title: "Design Review".into(),
        blocker,
    })
}

fn next_failed(title: &str, blocker: Blocker, after: OutcomeKind, seconds: u64) -> MeetingState {
    MeetingState {
        problem: Some(Problem::NextNotStarted {
            title: title.into(),
            blocker,
        }),
        ..ended(after, seconds)
    }
}

/// Every message that replaces the heading of the panel.
fn messages() -> Vec<(MeetingState, Icon, String)> {
    use OutcomeKind::{Incomplete, NotSaved, Saved};
    let may_be = |source| during(Problem::InputMayBeOpen { source });
    let lost = |source| during(Problem::InputMissing { source });
    let mut long_title = switch_blocked_by(Blocker::PlaceMissing);
    long_title.meeting.as_mut().unwrap().title = LONG.into();
    let ended_but_open = MeetingState {
        indicator: true,
        problem: Some(Problem::InputMayBeOpen { source: MIC }),
        ..ended(Saved, 2520)
    };
    let mic_on = "The microphone may still be on. Quit Turnlilt to turn it off.";
    let warning = Icon::Warning;
    let table: Vec<(MeetingState, Icon, &str)> = vec![
        (stopping(), Icon::Busy, "Saving…"),
        (ended(Saved, 2520), Icon::Done, "Saved · 42 min"),
        (ended(Saved, 20), Icon::Done, "Saved · under 1 min"),
        (
            ended(Incomplete, 1862),
            warning,
            "Stopped at 31:02. Everything before that is saved.",
        ),
        (
            ended(Incomplete, 5462),
            warning,
            "Stopped at 1:31:02. Everything before that is saved.",
        ),
        (
            ended(NotSaved, 1862),
            Icon::Error,
            "This meeting couldn’t be saved.",
        ),
        (
            lost(MIC),
            warning,
            "Microphone disconnected. Others are still being recorded.",
        ),
        (
            never_opened(MIC),
            warning,
            "The microphone didn’t open. Others are still being recorded.",
        ),
        (
            lost(SYSTEM),
            warning,
            "System audio stopped. Your microphone is still being recorded.",
        ),
        (
            never_opened(SYSTEM),
            warning,
            "System audio didn’t open. Your microphone is still being recorded.",
        ),
        (may_be(MIC), warning, mic_on),
        (
            may_be(SYSTEM),
            warning,
            "System audio may still be recording. Quit Turnlilt to stop it.",
        ),
        (ended_but_open, warning, mic_on),
        (
            switch_blocked_by(Blocker::PermissionDenied { source: MIC }),
            warning,
            "Couldn’t switch. Weekly Sync is still recording. Microphone access is off.",
        ),
        (
            long_title,
            warning,
            "Couldn’t switch. CUT is still recording. The folder for this meeting is missing.",
        ),
        (
            next_failed("Design Review", Blocker::SetupNotSaved, Saved, 2520),
            warning,
            "Weekly Sync is saved. Design Review did not start.",
        ),
        (
            next_failed(LONG, Blocker::PreviousNotSaved, Incomplete, 1862),
            warning,
            "Weekly Sync stopped at 31:02. Everything before that is saved. CUT did not start.",
        ),
        (
            next_failed("Design Review", Blocker::PreviousNotSaved, NotSaved, 1862),
            Icon::Error,
            "Weekly Sync couldn’t be saved. Design Review did not start.",
        ),
    ];
    let words = |(state, icon, words): (_, _, &str)| (state, icon, words.replace("CUT", CUT));
    table.into_iter().map(words).collect()
}

const BLOCKERS: [(Blocker, &str, Option<Fix>); 13] = [
    (
        Blocker::PermissionDenied { source: MIC },
        "Microphone access is off.",
        Some(Fix::MicrophoneAccess),
    ),
    (
        Blocker::PermissionDenied { source: SYSTEM },
        "System audio access is off.",
        Some(Fix::SystemAudioAccess),
    ),
    (
        Blocker::NotConnected { source: MIC },
        "No microphone is connected.",
        Some(Fix::Sound),
    ),
    (
        Blocker::NotConnected { source: SYSTEM },
        "System audio isn’t available.",
        Some(Fix::Sound),
    ),
    (
        Blocker::Unsupported { source: SYSTEM },
        "Turnlilt needs macOS 14.2 or later to record a meeting.",
        Some(Fix::SoftwareUpdate),
    ),
    (
        Blocker::CheckTimedOut,
        "The permission check took too long.",
        None,
    ),
    (
        Blocker::PlaceMissing,
        "The folder for this meeting is missing.",
        None,
    ),
    (
        Blocker::SetupNotSaved,
        "The new meeting couldn’t be saved, so recording didn’t start.",
        None,
    ),
    (
        Blocker::DidNotOpen { source: MIC },
        "The microphone didn’t open, so recording didn’t start.",
        None,
    ),
    (
        Blocker::DidNotOpen { source: SYSTEM },
        "System audio didn’t open, so recording didn’t start.",
        None,
    ),
    (
        Blocker::InputMayBeOpen { source: MIC },
        "An earlier recording may still be using the microphone.",
        None,
    ),
    (
        Blocker::InputMayBeOpen { source: SYSTEM },
        "An earlier recording may still be using system audio.",
        None,
    ),
    (
        Blocker::PreviousNotSaved,
        "The meeting before it wasn’t saved completely.",
        None,
    ),
];

#[test]
fn the_panel_says_what_happened_and_offers_what_is_possible() {
    for (state, icon, words) in messages() {
        let panel = panel(&state);
        assert_eq!(panel.message, Some((icon, words.clone())));
        assert_eq!(
            panel.keeps_reply,
            state.phase == Phase::Recording,
            "{words}"
        );
        assert!(!panel.microphone, "the message takes its place: {words}");
        let controls = match state.phase {
            Phase::Preparing | Phase::Recording => Controls::Meeting,
            Phase::Stopping => Controls::Saving,
            Phase::Idle => Controls::Outcome,
        };
        assert_eq!(panel.controls, controls, "{words}");
    }
    let running = panel(&recording_for(60));
    assert_eq!((running.message, running.keeps_reply), (None, true));
}

#[test]
fn the_microphone_sign_follows_the_open_input() {
    let mut state = recording_for(60);
    assert!(panel(&state).microphone);
    for other in [InputState::Missing, InputState::Closed] {
        state.inputs[0].state = other;
        assert!(!panel(&state).microphone, "{other:?}");
    }
    state.inputs.remove(0);
    assert!(!panel(&state).microphone, "only system audio is selected");
}

#[test]
fn a_circle_in_the_menu_bar_means_an_open_input_and_nothing_else() {
    let preparing = MeetingState {
        phase: Phase::Preparing,
        ..recording_for(0)
    };
    let states = messages().into_iter().map(|(state, _, _)| state);
    let states = states.chain(BLOCKERS.map(|(blocker, _, _)| blocked(blocker)));
    for state in states.chain([nothing(), recording_for(60), preparing]) {
        for indicator in [false, true] {
            let state = MeetingState {
                indicator,
                ..state.clone()
            };
            let glyph = glyph(&state);
            let circle = glyph.symbol.is_some_and(|it| it.contains("circle"));
            assert_eq!(circle, indicator, "{}", glyph.label);
            assert!(glyph.label.starts_with("Turnlilt"));
        }
    }
}

#[test]
fn the_menu_bar_item_speaks_its_state() {
    let denied = Blocker::PermissionDenied { source: MIC };
    let old = Blocker::Unsupported { source: SYSTEM };
    let triangle = Some("exclamationmark.triangle");
    let trouble = Some("exclamationmark.circle");
    for (state, symbol, label) in [
        (nothing(), None, "Turnlilt"),
        (ended(OutcomeKind::Saved, 60), None, "Turnlilt"),
        (
            recording_for(60),
            Some("record.circle"),
            "Turnlilt, recording",
        ),
        (
            during(Problem::InputMissing { source: MIC }),
            trouble,
            "Turnlilt, recording, microphone disconnected",
        ),
        (
            during(Problem::InputMayBeOpen { source: MIC }),
            trouble,
            "Turnlilt, the microphone may still be on",
        ),
        (
            during(Problem::InputMayBeOpen { source: SYSTEM }),
            trouble,
            "Turnlilt, system audio may still be recording",
        ),
        (
            switch_blocked_by(denied),
            trouble,
            "Turnlilt, recording, couldn’t switch",
        ),
        (
            blocked(denied),
            triangle,
            "Turnlilt, microphone access is off",
        ),
        (
            blocked(old),
            triangle,
            "Turnlilt, recording needs macOS 14.2 or later",
        ),
        (
            next_failed("Design Review", denied, OutcomeKind::Saved, 60),
            triangle,
            "Turnlilt, the next meeting did not start",
        ),
        (
            ended(OutcomeKind::Incomplete, 60),
            triangle,
            "Turnlilt, a meeting stopped early",
        ),
        (
            ended(OutcomeKind::NotSaved, 60),
            triangle,
            "Turnlilt, a meeting couldn’t be saved",
        ),
    ] {
        let label = label.to_owned();
        assert_eq!(glyph(&state), Glyph { symbol, label });
    }
}

#[test]
fn every_reason_not_to_start_is_explained_and_leads_to_its_fix() {
    for (blocker, words, fix) in BLOCKERS {
        let start = menu(&blocked(blocker), true, now());
        assert_eq!(start.problem.as_deref(), Some(words));
        assert_eq!(start.fix, fix, "{words}");
        assert_eq!(start.offers_start, fix.is_none(), "{words}");
        assert!(start.offers_dismiss);
        let switch = menu(&switch_blocked_by(blocker), true, now());
        let still = "Couldn’t switch. Weekly Sync is still recording.";
        assert_eq!(switch.problem.as_deref(), Some(still));
        assert_eq!((switch.detail, switch.fix), (Some(words), fix));
        assert!(switch.offers_stop && switch.offers_switch && switch.offers_dismiss);
        assert!(!switch.offers_start);
    }
    let mut state = blocked(Blocker::CheckTimedOut);
    state.can_start = false;
    assert!(!menu(&state, true, now()).offers_start);
}

#[test]
fn the_menu_follows_the_meeting() {
    let header = |seconds| menu(&recording_for(seconds), true, now()).header.unwrap();
    assert_eq!(header(12 * 60 + 59), "Recording · 12 min");
    assert_eq!(header(3900), "Recording · 1 h 5 min");
    let mut state = recording_for(60);
    let running = menu(&state, true, now());
    assert!(running.offers_switch && running.offers_stop && !running.offers_keep_recording);
    state.switch = Some(PendingSwitch {
        id: OperationId(7),
        kind: SwitchKind::Meeting,
        title: "Design Review".into(),
        phase: SwitchPhase::Checking,
    });
    let pending = menu(&state, true, now());
    assert!(pending.offers_keep_recording && pending.offers_stop && !pending.offers_switch);
    let saving = Menu {
        header: Some("Saving…".into()),
        ..Menu::default()
    };
    assert_eq!(menu(&stopping(), true, now()), saving);
    let missing = menu(&during(Problem::InputMissing { source: MIC }), true, now());
    assert_eq!(missing.problem.as_deref(), Some("Microphone disconnected."));
    assert!(
        !missing.offers_dismiss,
        "it stays true until the meeting ends"
    );
    for (source, words) in [
        (
            MIC,
            "The microphone may still be on. Quit Turnlilt to turn it off.",
        ),
        (
            SYSTEM,
            "System audio may still be recording. Quit Turnlilt to stop it.",
        ),
    ] {
        let open = menu(&during(Problem::InputMayBeOpen { source }), true, now());
        assert_eq!(open.problem.as_deref(), Some(words));
    }
}

#[test]
fn a_hidden_panel_leaves_the_outcome_to_the_menu() {
    for (kind, words, dismiss, failed) in [
        (OutcomeKind::Saved, "Saved · 31 min", false, false),
        (
            OutcomeKind::Incomplete,
            "Stopped at 31:02. Everything before that is saved.",
            true,
            false,
        ),
        (
            OutcomeKind::NotSaved,
            "This meeting couldn’t be saved.",
            true,
            true,
        ),
    ] {
        let state = ended(kind, 1862);
        assert_eq!(menu(&state, true, now()).outcome, None);
        let expected = Menu {
            outcome: Some(words.into()),
            outcome_failed: failed,
            offers_start: true,
            offers_dismiss: dismiss,
            ..Menu::default()
        };
        assert_eq!(menu(&state, false, now()), expected);
    }
    let next = next_failed(
        "Design Review",
        Blocker::SetupNotSaved,
        OutcomeKind::Saved,
        2520,
    );
    let next = menu(&next, false, now());
    assert_eq!(next.outcome, None, "the problem already says how it ended");
    let words = "Weekly Sync is saved. Design Review did not start.";
    assert_eq!(next.problem.as_deref(), Some(words));
}

#[test]
fn a_switch_says_what_happens_to_the_running_meeting() {
    let asked = switch_question(LONG, "Design Review");
    assert_eq!(
        asked.question,
        format!("Stop {CUT} and start Design Review?")
    );
    assert_eq!(asked.detail, format!("{CUT} will be saved first."));
    assert_eq!(
        (asked.confirm, asked.cancel),
        ("Stop and Start", "Keep Recording")
    );
}

#[test]
fn long_titles_keep_their_accents_and_short_ones_are_not_touched() {
    let thirty = "a".repeat(30);
    assert_eq!(short(&thirty), thirty);
    assert_eq!(short(&format!("{thirty}a")), format!("{}…", "a".repeat(29)));
    let composed = "Nguyễn Thị Phương Thảo và nhóm sản phẩm";
    assert_eq!(short(composed), "Nguyễn Thị Phương Thảo và nhó…");
    // Each letter with two marks of its own.
    let stacked = "e\u{302}\u{301}".repeat(30);
    assert_eq!(short(&stacked), stacked);
    let cut = short(&format!("{stacked}a"));
    assert_eq!(cut, format!("{}…", "e\u{302}\u{301}".repeat(29)));
}

#[test]
fn times_never_round_up() {
    for (seconds, minutes, exact) in [
        (0, "under 1 min", "0:00"),
        (59, "under 1 min", "0:59"),
        (60, "1 min", "1:00"),
        (3599, "59 min", "59:59"),
        (3600, "1 h", "1:00:00"),
        (3900, "1 h 5 min", "1:05:00"),
    ] {
        let time = Duration::from_secs(seconds);
        assert_eq!(
            (length(time).as_str(), clock(time).as_str()),
            (minutes, exact)
        );
    }
}

#[test]
fn a_lost_input_shows_beside_every_other_message() {
    let with_lost = |mut state: MeetingState| {
        let mut inputs = state.inputs.iter_mut();
        inputs.find(|input| input.source == MIC).unwrap().state = InputState::Lost;
        state
    };
    let only_lost = missing(MIC, &recording_for(60));
    for problem in [
        None,
        Some(Problem::InputMayBeOpen { source: SYSTEM }),
        Some(Problem::SwitchBlocked {
            title: "Design Review".into(),
            blocker: Blocker::PlaceMissing,
        }),
    ] {
        let state = with_lost(MeetingState {
            problem,
            ..recording_for(60)
        });
        assert_eq!(menu(&state, true, now()).lost, Some(only_lost));
        let shown = panel(&state);
        let (_, message) = shown.message.unwrap();
        assert!(message.ends_with(only_lost), "{message}");
        assert!(!shown.microphone);
    }
    let itself = with_lost(during(Problem::InputMissing { source: MIC }));
    assert_eq!(menu(&itself, true, now()).lost, None, "said only once");
}

#[test]
fn what_an_earlier_launch_left_is_told_until_a_meeting_runs() {
    use OutcomeKind::{Incomplete, NotSaved};
    let cut = |kind, seconds| Recovered {
        kind,
        length: Duration::from_secs(seconds),
    };
    let kept = |bytes| KeptAudio {
        last_written: None,
        bytes,
    };
    let (one, two) = (cut(Incomplete, 1862), cut(NotSaved, 0));
    for (meetings, words) in [
        (vec![], None),
        (
            vec![one],
            Some("An earlier meeting stopped at 31:02. Everything before that is saved."),
        ),
        (vec![two], Some("An earlier meeting couldn’t be saved.")),
        (
            vec![one, one],
            Some("2 earlier meetings stopped early. Everything before that is saved."),
        ),
        (
            vec![two, two],
            Some("2 earlier meetings couldn’t be saved."),
        ),
        (
            vec![one, two, one],
            Some("3 earlier meetings stopped early. 1 couldn’t be saved."),
        ),
    ] {
        assert_eq!(cut_off(&meetings).as_deref(), words);
    }
    for (recordings, words) in [
        (vec![], None),
        (
            vec![kept(999_999)],
            Some(
                "Audio of an earlier recording is still on this Mac without its meeting · under 1 MB.",
            ),
        ),
        (
            vec![kept(690_000_000), kept(600_000_000)],
            Some(
                "Audio of 2 earlier recordings is still on this Mac without their meetings · 1.2 GB.",
            ),
        ),
    ] {
        assert_eq!(kept_audio(&recordings).as_deref(), words);
    }

    let mut ui = crate::testing::saved_ui();
    let state = crate::testing::state(&mut ui);
    assert_eq!(earlier(state), [None, None, None]);
    state.recovered = vec![one];
    state.kept_audio = vec![kept(1)];
    state.undeleted_audio = 1;
    assert!(earlier(state).iter().all(Option::is_some));
    state.meeting = recording_for(60);
    assert_eq!(earlier(state), [None, None, None]);
}

#[test]
fn no_debug_output_names_a_meeting() {
    let state = next_failed(
        "Design Review",
        Blocker::SetupNotSaved,
        OutcomeKind::Saved,
        2520,
    );
    let menu = menu(&state, false, now());
    let question = switch_question("Weekly Sync", "Design Review");
    let reply = Reply::new("Weekly Sync", &[&["Design Review"]]);
    let content = Content::new(&reply, panel(&state));
    assert!(menu.problem.as_ref().unwrap().contains("Design Review"));
    let printed = format!(
        "{menu:?} {question:?} {reply:?} {content:?} {:?}",
        panel(&state)
    );
    assert!(
        !printed.contains("Review") && !printed.contains("Sync"),
        "{printed}"
    );
}
