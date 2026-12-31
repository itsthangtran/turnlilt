use turnlilt_core::session::{
    Generation, InputStatus, Meeting, NoteId, OperationId, PendingSwitch, SavedSetup, SessionId,
    SwitchKind, SwitchPhase,
};

use super::*;
use std::sync::Arc;
use turnlilt_core::captions::{Caption, CaptionId, CaptionView, Vietnamese};
use turnlilt_core::transcript::SegmentId;

use crate::panel_content::Content;

const LONG: &str = "Quarterly planning with the whole product group";
const CUT: &str = "Quarterly planning with the w…";
const MIC: Source = Source::Microphone;
const SYSTEM: Source = Source::SystemAudio;

const UTC: Clock = Clock {
    offset: Some(0),
    twelve_hours: false,
};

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
        silent_since: None,
        problem: None,
        outcome: None,
        switch: None,
    }
}

fn recording_for(seconds: u64) -> MeetingState {
    let open = |source| InputStatus {
        source,
        state: InputState::Open,
        cause: None,
        access: None,
        overloads: 0,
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
        audio: Audio::NotKept,
        missing: Vec::new(),
        inputs: Vec::new(),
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

/// Lost for a reason that macOS told.
fn lost(source: Source, cause: InputCause) -> MeetingState {
    let mut state = never_opened(source);
    let mut inputs = state.inputs.iter_mut();
    let input = inputs.find(|it| it.source == source).unwrap();
    input.cause = Some(cause);
    if let InputCause::Ended(_) = cause {
        input.state = InputState::Lost;
    }
    state
}

/// Before the start, while this input gives nothing.
fn preparing(source: Source) -> MeetingState {
    let mut state = recording_for(0);
    state.phase = Phase::Preparing;
    state.indicator = false;
    let mut inputs = state.inputs.iter_mut();
    let input = inputs.find(|it| it.source == source).unwrap();
    input.access = Some(Access::Needed);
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

fn part(source: Source, seconds: u64) -> MissingAudio {
    MissingAudio {
        source,
        length: Duration::from_secs(seconds),
        most_at_once: Duration::from_secs(seconds),
        whole: false,
    }
}

/// Many losses that are too short for a word.
fn pieces(source: Source, millis: u64) -> MissingAudio {
    MissingAudio {
        length: Duration::from_millis(millis),
        most_at_once: Duration::from_millis(20),
        ..part(source, 0)
    }
}

fn whole(source: Source) -> MissingAudio {
    MissingAudio {
        whole: true,
        ..part(source, 0)
    }
}

/// Ended after 42 minutes without all of the audio.
fn lacking(kind: OutcomeKind, missing: Vec<MissingAudio>) -> MeetingState {
    let mut state = ended(kind, 2520);
    state.outcome.as_mut().unwrap().missing = missing;
    state
}

#[test]
fn less_than_a_second_is_not_worth_a_message() {
    let mut short = part(MIC, 0);
    short.length = Duration::from_millis(999);
    let state = lacking(OutcomeKind::Saved, vec![short]);
    let outcome = state.outcome.as_ref().unwrap();
    assert!(is_complete(outcome));
    assert_eq!(ending(outcome), "Saved · 42 min");
    assert_eq!(outcome_icon(outcome), Icon::Done);
}

#[test]
fn a_lost_input_names_its_cause_only_when_macos_told_it() {
    use InputCause::{Ended, NotOpened};
    let access_lost = Ended(EndCause::AccessLost { since: 7 });
    for (source, cause, words) in [
        (
            MIC,
            NotOpened(InputProblem::Denied),
            "Microphone access is off.",
        ),
        (
            SYSTEM,
            NotOpened(InputProblem::Denied),
            "System audio access is off.",
        ),
        (
            MIC,
            NotOpened(InputProblem::NotConnected),
            "No microphone is connected.",
        ),
        (
            MIC,
            NotOpened(InputProblem::Failed),
            "The microphone didn’t open.",
        ),
        (MIC, access_lost, "Microphone access was turned off."),
        (MIC, Ended(EndCause::DeviceGone), "Microphone disconnected."),
        (MIC, Ended(EndCause::NoCallbacks), "The microphone stopped."),
        (SYSTEM, Ended(EndCause::DeviceGone), "System audio stopped."),
    ] {
        assert_eq!(missing(source, &lost(source, cause)), words, "{cause:?}");
    }
    let state = during(Problem::InputMissing { source: MIC });
    assert_eq!(missing(MIC, &state), "The microphone stopped.");
}

#[test]
fn a_start_that_waits_for_access_leads_to_the_right_page() {
    let mic = "Turnlilt can’t hear the microphone yet. Allow access if macOS asks, or turn it on \
               in System Settings.";
    let system = "Turnlilt can’t hear this Mac yet. Allow access if macOS asks, or turn it on in \
                  System Settings.";
    for (source, words, fix) in [
        (MIC, mic, Fix::MicrophoneAccess),
        (SYSTEM, system, Fix::SystemAudioAccess),
    ] {
        let state = preparing(source);
        let menu = menu(&state, true, now());
        assert_eq!((menu.problem.as_deref(), menu.detail), (None, Some(words)));
        assert_eq!(menu.fix, Some(fix));
        assert!(menu.offers_stop && !menu.offers_dismiss);
        let shown = panel(&state);
        assert_eq!(shown.message, Some((Icon::Busy, words.to_owned())));
        assert_eq!(shown.controls, Controls::Meeting);
        assert_eq!(glyph(&state), Glyph::default(), "nothing is open");
    }
    let mut works = preparing(SYSTEM);
    works.inputs[1].access = Some(Access::Works);
    assert_eq!(waiting(&works), None);
    let mut records = preparing(SYSTEM);
    records.phase = Phase::Recording;
    assert_eq!(waiting(&records), None);
}

#[test]
fn the_time_of_a_quiet_recording_is_told_again_every_minute() {
    let state = recording_for(119);
    assert_eq!(recording(&state, now()), "Recording · 1 min");
    let mut at = now() + until_next_minute(&state, now()).unwrap();
    assert_eq!(
        recording(&state, at - Duration::from_millis(1)),
        "Recording · 1 min"
    );
    for minutes in 2..5 {
        assert_eq!(recording(&state, at), format!("Recording · {minutes} min"));
        at += until_next_minute(&state, at).unwrap();
    }
    let over = MeetingState {
        phase: Phase::Idle,
        ..state
    };
    assert_eq!(until_next_minute(&over, now()), None);
}

#[test]
fn silence_is_told_after_a_minute_and_is_no_problem() {
    let clock = Clock {
        offset: Some(0),
        twelve_hours: false,
    };
    let quiet_for = |ms| MeetingState {
        silent_since: Some(now() - Duration::from_millis(ms)),
        ..recording_for(600)
    };
    let told = |state: &MeetingState| silence(state, &clock, now());
    let left = |state: &MeetingState| until_silence(state, now());
    let short = quiet_for(59_999);
    assert_eq!(told(&short), None);
    assert_eq!(left(&short), Some(Duration::from_millis(1)));
    let long = quiet_for(60_000);
    let words = "No sound from this Mac since 2:45";
    assert_eq!(told(&long).as_deref(), Some(words));
    assert_eq!(left(&long), None);
    let twelve = Clock {
        twelve_hours: true,
        ..clock
    };
    let afternoon = silence(&long, &twelve, now()).unwrap();
    assert!(afternoon.ends_with("2:45 AM"));
    assert_eq!(told(&recording_for(600)), None);
    let calm = recording_for(600);
    assert_eq!(glyph(&long), glyph(&calm));
    assert_eq!(menu(&long, true, now()), menu(&calm, true, now()));

    let content = |state: &MeetingState| {
        let mut shown = panel(state);
        shown.hint = told(state);
        Content::new(CaptionView::default(), Default::default(), shown)
    };
    let quiet = content(&long);
    assert_eq!((quiet.icon, quiet.context.as_str()), (None, words));
    assert_eq!(quiet.spoken(), "", "nothing interrupts a call");
    let mut lost_too = lost(MIC, InputCause::Ended(EndCause::DeviceGone));
    lost_too.silent_since = long.silent_since;
    let warning = content(&lost_too);
    assert_eq!(warning.icon, Some(Icon::Warning));
    assert!(warning.context.starts_with("Microphone disconnected."));
}

#[test]
fn a_broken_core_keeps_the_sign_of_an_open_input() {
    let mut state = core_state(recording_for(60));
    state.broken = true;
    let symbol = |state: &State| shown(state, true, true, &UTC, now()).glyph.symbol;
    assert_eq!(symbol(&state), Some("exclamationmark.circle"));
    state.meeting.indicator = false;
    assert_eq!(symbol(&state), Some("exclamationmark.triangle"));
}

#[test]
fn a_broken_core_offers_only_quit() {
    let Shown { menu, glyph, panel } = broken(false);
    assert_eq!(
        menu,
        Menu {
            problem: Some("Turnlilt can’t record any more.".into()),
            detail: Some("Quit and open it again. It then recovers what was saved."),
            ..Menu::default()
        }
    );
    assert_eq!(glyph.symbol, Some("exclamationmark.triangle"));
    assert!(!panel.keeps_captions && !panel.microphone);
    assert_eq!(panel.controls, Controls::Saving);
    let (sign, words) = panel.message.unwrap();
    assert_eq!(sign, Icon::Error);
    assert!(words.starts_with("Turnlilt can’t record any more. Quit"));
}

#[test]
fn a_saved_meeting_with_missing_audio_waits_for_the_user() {
    let state = lacking(OutcomeKind::Saved, vec![part(SYSTEM, 60)]);
    assert!(!is_complete(state.outcome.as_ref().unwrap()));
    assert!(menu(&state, false, now()).offers_dismiss);
}

#[test]
fn before_a_start_the_menu_says_what_would_be_kept() {
    let mut state = core_state(nothing());
    let mut menu = |speech, can_start, keep_audio| {
        state.speech = speech;
        state.meeting.can_start = can_start;
        state.preferences.keep_audio = keep_audio;
        let menu = shown(&state, false, true, &UTC, now()).menu;
        (menu.speech.map(|it| (it.words, it.is_warning)), menu.keeps)
    };
    let cannot = "Turnlilt can’t transcribe on this Mac right now.";
    let nothing = " Nothing of a meeting would be kept, because Keep Audio is off.";
    let kept = Some("The audio will be kept for 7 days.".to_owned());
    use SpeechState::{Loading, NotWorking, Ready};
    let loads = Some(("Getting the transcript ready…".to_owned(), false));
    assert_eq!(menu(Ready, true, KeepAudio::Off), (None, None));
    assert_eq!(menu(Loading, true, KeepAudio::Off), (loads, None));
    assert_eq!(menu(NotWorking, false, KeepAudio::Off).0, None);
    assert_eq!(
        menu(NotWorking, true, KeepAudio::Days7),
        (Some((cannot.to_owned(), true)), kept)
    );
    assert_eq!(
        menu(NotWorking, true, KeepAudio::Off),
        (Some((format!("{cannot}{nothing}"), true)), None)
    );
}

#[test]
fn a_meeting_without_a_transcript_says_so_everywhere_and_goes_on() {
    let running = |meeting, speech| {
        let mut state = core_state(meeting);
        state.speech = speech;
        state
    };
    let show = |state: &State, keeps| shown(state, keeps, true, &UTC, now());
    let words = "There is no transcript right now. Recording continues.";

    let fails = running(recording_for(600), SpeechState::NotWorking);
    let kept = show(&fails, true);
    assert_eq!(
        kept.panel.message,
        Some((Icon::Warning, words.to_owned())),
        "the setting may have changed since the start, so it does not count"
    );
    assert!(kept.panel.keeps_captions);
    assert_eq!(kept.menu.speech.unwrap().words, words);
    assert_eq!(kept.glyph.symbol, Some("exclamationmark.circle"));
    assert_eq!(kept.glyph.label, "Turnlilt, recording without a transcript");
    let lost = show(&fails, false).panel.message.unwrap().1;
    let end = " What is said now won’t be kept, because Keep Audio is off.";
    assert_eq!(lost, format!("{words}{end}"));

    let gone = lost_input(MIC);
    let both = show(&running(gone, SpeechState::NotWorking), true);
    let message = both.panel.message.unwrap().1;
    assert!(message.starts_with("Microphone disconnected."));
    assert!(message.ends_with(words));

    let loads = show(&running(recording_for(5), SpeechState::Loading), true);
    assert_eq!(loads.panel.message, None);
    assert_eq!(
        loads.panel.hint.as_deref(),
        Some("Getting the transcript ready…")
    );
    assert_eq!(loads.glyph.symbol, Some("record.circle"));
    let saving = show(&running(stopping(), SpeechState::NotWorking), true);
    assert_eq!(saving.menu.speech, None);
}

#[test]
fn audio_that_should_be_there_is_missed() {
    let mut saved = outcome(OutcomeKind::Saved, 2520);
    for (audio, more) in [
        (Audio::Kept, ""),
        (Audio::NotKept, ""),
        (Audio::Deleted, ""),
        (
            Audio::Partly { missing: MIC },
            ". Only the audio of others was kept.",
        ),
        (
            Audio::Partly { missing: SYSTEM },
            ". Only the audio of your voice was kept.",
        ),
        (Audio::Unavailable, ". The audio can’t be found."),
    ] {
        saved.audio = audio;
        assert_eq!(is_complete(&saved), more.is_empty());
        let words = ending(&saved);
        assert_eq!(words, format!("Saved · 42 min{more}"));
    }
    saved.audio = Audio::Partly { missing: MIC };
    saved.missing = vec![whole(MIC)];
    let words = ending(&saved);
    assert_eq!(words, "Saved · 42 min. Your voice wasn’t recorded.");
}

fn lost_input(source: Source) -> MeetingState {
    lost(source, InputCause::Ended(EndCause::DeviceGone))
}

fn core_state(meeting: MeetingState) -> State {
    let profile = tempfile::tempdir().unwrap();
    let core = turnlilt_core::Core::open(profile.path()).unwrap();
    let mut state = State::clone(&core.state());
    state.meeting = meeting;
    state
}

/// Every message that replaces the heading of the panel.
fn messages() -> Vec<(MeetingState, Icon, String)> {
    use OutcomeKind::{Incomplete, NotSaved, NothingTranscribed, Saved, WordsMissing};
    let mut audio_kept = ended(WordsMissing, 1862);
    audio_kept.outcome.as_mut().unwrap().audio = Audio::Kept;
    let may_be = |source| during(Problem::InputMayBeOpen { source });
    let gone = |source| lost(source, InputCause::Ended(EndCause::DeviceGone));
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
            audio_kept,
            warning,
            "Saved · 31 min. Some words are missing. The audio was kept.",
        ),
        (
            ended(WordsMissing, 1862),
            warning,
            "Saved · 31 min. Some words are missing. The audio wasn’t kept.",
        ),
        (
            ended(NothingTranscribed, 1862),
            warning,
            "Nothing from this meeting was kept. There is no transcript, and Keep Audio was off.",
        ),
        (
            lacking(Saved, vec![part(MIC, 750)]),
            warning,
            "Saved · 42 min. Your voice is missing for 12 min 30 s.",
        ),
        (
            lacking(Incomplete, vec![part(MIC, 1), whole(SYSTEM)]),
            warning,
            "Stopped at 42:00. Everything before that is saved. Your voice is missing for \
             1 s. Others weren’t recorded.",
        ),
        (
            lacking(Saved, vec![pieces(MIC, 1900), pieces(SYSTEM, 1000)]),
            warning,
            "Saved · 42 min. Your voice has short gaps, 2 s in all. The audio of others has \
             short gaps, 1 s in all.",
        ),
        (
            lacking(
                Saved,
                vec![MissingAudio {
                    most_at_once: Duration::from_millis(100),
                    ..pieces(MIC, 1900)
                }],
            ),
            warning,
            "Saved · 42 min. Your voice is missing for 2 s.",
        ),
        (
            lacking(Saved, vec![pieces(MIC, 999)]),
            Icon::Done,
            "Saved · 42 min",
        ),
        (
            lacking(WordsMissing, vec![whole(MIC), part(SYSTEM, 60)]),
            warning,
            "Saved · 42 min. Some words are missing. The audio wasn’t kept. Your voice wasn’t \
             recorded. Others are missing for 1 min.",
        ),
        (
            lacking(NotSaved, vec![whole(MIC)]),
            Icon::Error,
            "This meeting couldn’t be saved.",
        ),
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
            gone(MIC),
            warning,
            "Microphone disconnected. Others are still being recorded.",
        ),
        (
            never_opened(MIC),
            warning,
            "The microphone didn’t open. Others are still being recorded.",
        ),
        (
            gone(SYSTEM),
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

const BLOCKERS: [(Blocker, &str, Option<Fix>); 12] = [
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
            panel.keeps_captions,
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
    assert_eq!((running.message, running.keeps_captions), (None, true));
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
            "Turnlilt, recording, the microphone stopped",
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
            next_failed("Design Review", denied, OutcomeKind::Saved, 60),
            triangle,
            "Turnlilt, the next meeting did not start",
        ),
        (
            lacking(OutcomeKind::Saved, vec![part(MIC, 60)]),
            triangle,
            "Turnlilt, part of a meeting wasn’t recorded",
        ),
        (
            ended(OutcomeKind::NothingTranscribed, 60),
            triangle,
            "Turnlilt, nothing from a meeting was kept",
        ),
        (
            ended(OutcomeKind::WordsMissing, 60),
            triangle,
            "Turnlilt, some words of a meeting are missing",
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
    assert_eq!(missing.problem.as_deref(), Some("The microphone stopped."));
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
            OutcomeKind::WordsMissing,
            "Saved · 31 min. Some words are missing. The audio wasn’t kept.",
            true,
            false,
        ),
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
    let next = next_failed(
        "Design Review",
        Blocker::SetupNotSaved,
        OutcomeKind::WordsMissing,
        2520,
    );
    let words = "Weekly Sync is saved. Some words are missing. The audio wasn’t kept. \
                 Design Review did not start.";
    assert_eq!(menu(&next, false, now()).problem.as_deref(), Some(words));
    let mut next = next_failed(
        "Design Review",
        Blocker::SetupNotSaved,
        OutcomeKind::Saved,
        2520,
    );
    next.outcome.as_mut().unwrap().missing = vec![whole(SYSTEM)];
    let words = "Weekly Sync is saved. Others weren’t recorded. Design Review did not start.";
    assert_eq!(menu(&next, false, now()).problem.as_deref(), Some(words));
    next.outcome.as_mut().unwrap().kind = OutcomeKind::NothingTranscribed;
    let words = "Nothing from Weekly Sync was kept. There is no transcript, and Keep Audio was \
                 off. Design Review did not start.";
    assert_eq!(menu(&next, false, now()).problem.as_deref(), Some(words));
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
    assert_eq!(earlier(state), <[_; EARLIER]>::default());
    state.recovered = vec![one];
    state.kept_audio = vec![kept(1)];
    state.undeleted_audio = 1;
    state.media_problems = 1;
    assert!(earlier(state).iter().all(Option::is_some));
    state.meeting = recording_for(60);
    assert_eq!(earlier(state), <[_; EARLIER]>::default());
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
    let view = CaptionView {
        sentences: vec![Arc::new(Caption {
            id: CaptionId {
                segment: SegmentId(1),
                sentence: 0,
            },
            joined: Vec::new(),
            english: "Weekly Sync".into(),
            vietnamese: Vietnamese::Text("Design Review".into()),
        })],
        live: 0..1,
        speaking: "Weekly Sync".into(),
        ..CaptionView::default()
    };
    let shown = panel(&recording_for(60));
    let caption = Content::new(view.clone(), Default::default(), shown);
    assert!(!caption.captions.live.is_empty());
    let content = Content::new(view.clone(), Default::default(), panel(&state));
    assert!(menu.problem.as_ref().unwrap().contains("Design Review"));
    let printed = format!(
        "{menu:?} {question:?} {view:?} {caption:?} {content:?} {:?}",
        panel(&state)
    );
    assert!(
        !printed.contains("Review") && !printed.contains("Sync"),
        "{printed}"
    );
}

#[test]
fn a_loss_is_never_understated() {
    for (millis, told) in [
        (14, "under 1 s"),
        (999, "under 1 s"),
        (1_000, "1 s"),
        (1_001, "2 s"),
        (1_900, "2 s"),
        (59_001, "1 min"),
        (60_000, "1 min"),
        (60_001, "1 min 1 s"),
        (750_000, "12 min 30 s"),
        (3_599_001, "1 h"),
        (3_600_001, "1 h 1 min"),
    ] {
        assert_eq!(
            lost_length(Duration::from_millis(millis)),
            told,
            "{millis} ms"
        );
    }
}

/// The meeting goes on while the inputs that the user chose are away.
fn away(chosen: &[Source]) -> MeetingState {
    let mut state = during(Problem::InputMissing { source: chosen[0] });
    state.inputs.retain(|it| chosen.contains(&it.source));
    for input in &mut state.inputs {
        input.state = InputState::Lost;
        input.cause = Some(InputCause::Ended(EndCause::DeviceGone));
    }
    state.indicator = false;
    state
}

#[test]
fn nothing_claims_to_record_while_every_input_is_away() {
    for (chosen, words, label) in [
        (
            &[MIC][..],
            "Microphone disconnected.",
            "Turnlilt, not recording, microphone disconnected",
        ),
        (
            &[MIC, SYSTEM],
            "Microphone disconnected. System audio stopped.",
            "Turnlilt, not recording, microphone disconnected",
        ),
        (
            &[SYSTEM],
            "System audio stopped.",
            "Turnlilt, not recording, system audio stopped",
        ),
    ] {
        let state = away(chosen);
        let shown_as = panel(&state);
        let expected = format!("{words} Nothing is being recorded right now.");
        assert_eq!(shown_as.message, Some((Icon::Warning, expected)));
        assert!(!shown_as.microphone && shown_as.controls == Controls::Meeting);
        let says = menu(&state, true, now());
        assert_eq!(says.header.as_deref(), Some("Not recording right now"));
        assert!(says.offers_stop);
        let sign = glyph(&state);
        assert_eq!(sign.symbol, Some("exclamationmark.triangle"));
        assert_eq!(sign.label, label);
        // Until the device has let go of the input.
        let in_use = glyph(&MeetingState {
            indicator: true,
            ..state.clone()
        });
        assert_eq!(in_use.symbol, Some("exclamationmark.circle"));
        assert_eq!(in_use.label, label);

        let mut core = core_state(state.clone());
        core.speech = SpeechState::NotWorking;
        let speech = speech(&core, true).unwrap().words;
        assert_eq!(speech, "There is no transcript right now.");

        let mut refused = state.clone();
        refused.problem = switch_blocked_by(Blocker::PlaceMissing).problem;
        let label = glyph(&refused).label;
        assert_eq!(label, "Turnlilt, not recording, couldn’t switch");
        let message = panel(&refused).message.unwrap().1;
        assert!(message.starts_with("Couldn’t switch. Weekly Sync is not over."));
        assert!(message.ends_with("Nothing is being recorded right now."));

        // One input comes back, and it is the only one that anything claims to record.
        let mut back = state;
        back.inputs[0].state = InputState::Open;
        back.indicator = true;
        back.problem = (chosen.len() > 1).then_some(Problem::InputMissing { source: SYSTEM });
        let header = menu(&back, true, now()).header;
        assert_eq!(header.as_deref(), Some("Recording · 1 min"));
        assert!(glyph(&back).label.starts_with("Turnlilt, recording"));
        let message = panel(&back).message.map(|it| it.1);
        let rest = "System audio stopped. Your microphone is still being recorded.";
        assert_eq!(message.as_deref(), (chosen.len() > 1).then_some(rest));
    }
    let unsure = MeetingState {
        problem: Some(Problem::InputMayBeOpen { source: MIC }),
        ..away(&[MIC])
    };
    let mut unsure = MeetingState {
        indicator: true,
        ..unsure
    };
    unsure.inputs[0].state = InputState::MayBeOpen;
    assert!(!records_nothing(&unsure), "nobody knows");
    assert!(!records_nothing(&stopping()));
}
