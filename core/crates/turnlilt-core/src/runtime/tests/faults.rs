use super::*;
use crate::audio::InputProblem::Denied;
use crate::runtime::recorder::Owner;
use crate::session::{Access, InputCause, NoteId};
use crate::{PanelState, media};

const MIC: Source = Source::Microphone;
const SYSTEM: Source = Source::SystemAudio;

fn sql(profile: &TempDir, query: &str) -> Vec<String> {
    stored(profile, query)
}

fn dropped_at_the_end(rig: &Rig) {
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], SECOND);
    let stuck = lock(&rig.core.store);
    rig.play(&[MIC], 20 * SECOND);
    drop(stuck);
    rig.commit(&[MIC]);
    let device = rig.device(MIC);
    let device = lock(&device);
    assert!(device.next > device.accepted.len() as u64);
}

#[test]
fn audio_dropped_at_the_very_end_is_a_gap() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    dropped_at_the_end(&rig);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let missing = &rig.core.state().meeting.outcome.clone().unwrap().missing;
    assert!(
        matches!(missing[..], [m] if m.source == MIC && !m.whole),
        "{missing:?}"
    );
    drop(rig);
    assert_eq!(sql(&profile, "SELECT reason FROM gaps"), ["overflow"]);
}

#[test]
fn a_last_gap_that_cannot_be_stored_is_not_hidden() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    dropped_at_the_end(&rig);
    lock(&rig.core.store).refuse("INSERT ON gaps");
    assert_eq!(rig.stop().0, OutcomeKind::Incomplete);
}

#[test]
fn a_second_meeting_begins_its_own_time_and_its_own_save() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    for _ in 0..2 {
        rig.record(Inputs::Microphone);
        rig.play(&[MIC], 2 * SECOND);
        let (kind, length) = rig.stop();
        assert_eq!(kind, OutcomeKind::Saved);
        assert_close(length, 2 * SECOND);
        rig.advance(100 * SECOND);
    }
    rig.record(Inputs::Microphone);
    lock(&rig.core.store).fail_writes(true);
    rig.play(&[MIC], SECOND);
    assert_eq!(rig.finished(), (OutcomeKind::NotSaved, Duration::ZERO));
}

#[test]
fn a_recording_that_the_store_cannot_begin_ends_at_once() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    lock(&rig.core.store).refuse("UPDATE ON sessions WHEN new.state = 'recording'");
    rig.core
        .start_meeting(setup("Weekly Sync", Inputs::Microphone));
    assert_eq!(rig.finished().0, OutcomeKind::NotSaved);
}

#[test]
fn a_lost_input_whose_gap_cannot_be_stored_ends_the_recording() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    rig.commit(&BOTH);
    lock(&rig.core.store).refuse("INSERT ON gaps");
    (lock(&rig.device(MIC)).report)(InputEvent::Ended(EndCause::DeviceGone));
    assert_eq!(rig.finished().0, OutcomeKind::Incomplete);
}

#[test]
fn an_input_lost_before_a_stop_is_stored_before_it() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    let stuck = lock(&rig.core.store);
    rig.play(&BOTH, 6 * SECOND);
    (lock(&rig.device(MIC)).report)(InputEvent::Ended(EndCause::DeviceGone));
    rig.until("lost", |s| s.meeting.inputs[0].state == InputState::Lost);
    rig.play(&[SYSTEM], SECOND);
    rig.core.stop_meeting();
    rig.session_settled();
    drop(stuck);
    assert_eq!(rig.finished().0, OutcomeKind::Saved);
    drop(rig);
    let gaps = "SELECT source || reason || start_frame FROM gaps";
    assert_eq!(sql(&profile, gaps), ["micdevice288000"]);
}

#[test]
fn sleep_ends_the_recording_and_says_why() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    rig.core.sleeping();
    rig.finished();
    drop(rig);
    assert_eq!(sql(&profile, "SELECT end_reason FROM sessions"), ["slept"]);
}

#[test]
fn a_note_that_is_gone_is_named_as_the_reason() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let again = setup("Weekly Sync", Inputs::Microphone);
    rig.core.resume_meeting(NoteId([7; 16]), again);
    let state = rig.until("blocked", |s| s.meeting.problem.is_some());
    let blocker = Blocker::PlaceMissing;
    assert_eq!(state.meeting.problem, Some(Problem::NotStarted { blocker }));
}

fn kept_file(profile: &TempDir) -> std::path::PathBuf {
    let rig = Rig::open(profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], SECOND);
    rig.stop();
    let mut files = fs::read_dir(profile.path().join(MEDIA_DIR)).unwrap();
    files.next().unwrap().unwrap().path()
}

#[test]
fn due_audio_is_deleted_at_launch() {
    let profile = TempDir::new().unwrap();
    let file = kept_file(&profile);
    let rig = Rig::open_later(profile.path(), None, 8 * 24 * HOUR);
    rig.wait("deleted", || !file.exists());
}

#[test]
fn due_audio_is_deleted_when_the_mac_wakes() {
    let profile = TempDir::new().unwrap();
    let file = kept_file(&profile);
    let rig = Rig::open_later(profile.path(), None, 7 * 24 * HOUR - HOUR / 2);
    rig.settled();
    assert!(file.exists());
    rig.advance(HOUR * 3 / 4);
    rig.wait("deleted", || !file.exists());
}

#[test]
fn a_limit_ends_exactly_when_it_should() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let opens = None;
    rig.script(MIC, Script { opens, ..WORKS });
    rig.core.start_meeting(setup("Weekly Sync", Inputs::Both));
    rig.until("open", |s| {
        let mut inputs = s.meeting.inputs.iter();
        inputs.any(|input| input.state == InputState::Open)
    });
    rig.settled();
    rig.advance(OPEN_DEADLINE - MS);
    rig.settled();
    assert_eq!(rig.core.state().meeting.phase, Phase::Preparing);
    rig.advance(MS);
    rig.until("recording", |s| s.meeting.phase == Phase::Recording);
}

#[test]
fn an_answer_that_came_in_time_counts_although_the_core_was_late() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    let stuck = lock(&rig.core.store);
    rig.play(&[MIC], SECOND / 2);
    rig.core.stop_meeting();
    rig.until("closed", |s| !s.meeting.indicator);
    let held = rig.hold_session_after_a_pass();
    drop(stuck);
    rig.wait("committed", || {
        lock(&rig.core.store).committed(MIC.into()) == RATE / 2
    });
    rig.advance(DRAIN_DEADLINE);
    drop(held);
    assert_eq!(rig.finished().0, OutcomeKind::Saved);
}

#[test]
fn an_answer_that_came_between_the_timeout_and_the_clock_counts() {
    const LOOK_AFTER_THE_TIMEOUT: u32 = 2;
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    let stuck = lock(&rig.core.store);
    rig.play(&[MIC], SECOND / 2);
    rig.core.stop_meeting();
    rig.until("closed", |s| !s.meeting.indicator);
    rig.session_settled();
    let after_a_pass = rig.hold_session_after_a_pass();
    let held = rig.hold_session_at_look(LOOK_AFTER_THE_TIMEOUT, |_, _| {});
    drop(after_a_pass);
    held.recv_timeout(PATIENCE).expect("never held");
    let queue_another_message_first = || rig.core.woke();
    queue_another_message_first();
    drop(stuck);
    rig.wait("committed", || {
        lock(&rig.core.store).committed(MIC.into()) == RATE / 2
    });
    rig.sim.advance(DRAIN_DEADLINE);
    drop(held);
    assert_eq!(rig.finished().0, OutcomeKind::Saved);
}

#[test]
fn a_queue_that_never_gets_empty_does_not_hold_a_deadline_back() {
    const LOOK_IN_THE_ENDLESS_TURN: u32 = 3;
    const LOOKS: u32 = 100;
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], SECOND);
    rig.commit(&[MIC]);
    let stuck = lock(&rig.core.store);
    rig.play(&[MIC], SECOND / 2);
    rig.core.stop_meeting();
    rig.until("closed", |s| !s.meeting.indicator);
    rig.session_settled();
    let after_a_pass = rig.hold_session_after_a_pass();
    let work = rig.core.shared().work.clone();
    let queue_one_that_looks_at_the_clock = move || {
        let silent = InputEvent::Silent { since: None };
        let _ = work.send(Work::Input(Owner::Session(Generation(1), MIC), silent));
    };
    queue_one_that_looks_at_the_clock();
    let held = rig.hold_session_at_look(LOOKS, move |sim, look| {
        queue_one_that_looks_at_the_clock();
        if look == LOOK_IN_THE_ENDLESS_TURN {
            sim.advance(DRAIN_DEADLINE);
        }
    });
    drop(after_a_pass);
    held.recv_timeout(PATIENCE).expect("never held");
    let commits_ended = rig.core.shared().commits_ended.load(Ordering::SeqCst);
    assert_eq!(commits_ended, 1, "the deadline still waits");
    drop(held);
    drop(stuck);
    assert_eq!(rig.finished().0, OutcomeKind::Incomplete);
}

#[test]
fn a_late_answer_does_not_count_for_a_newer_switch() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.record(Inputs::Microphone);
    let destination = Destination {
        kind: SwitchKind::Meeting,
        setup: setup("Design Review", Inputs::Microphone),
    };
    let check = None;
    rig.script(MIC, Script { check, ..WORKS });
    let asked = |checks| {
        rig.core.switch_meeting(Generation(1), destination.clone());
        rig.wait("asked", || lock(&rig.sim.room).unanswered.len() == checks);
    };
    asked(1);
    let state = rig.after(SECOND, "too late", |s| s.meeting.problem.is_some());
    rig.core.acknowledge(state.meeting.revision);
    asked(2);
    let mut reports = std::mem::take(&mut lock(&rig.sim.room).unanswered);
    reports[0](InputEvent::Checked(Ok(InputAccess::Works)));
    reports[1](InputEvent::NeedsAccess);
    reports[1](InputEvent::Checked(Err(Denied)));
    let state = rig.until("answered", |s| s.meeting.switch.is_none());
    let Some(Problem::SwitchBlocked { blocker, .. }) = &state.meeting.problem else {
        panic!("{state:?}");
    };
    assert_eq!(*blocker, Blocker::PermissionDenied { source: MIC });
    assert_eq!(state.meeting.generation, Generation(1));
}

#[test]
fn a_permission_that_is_gone_at_the_start_is_named() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    let opens = Some(Err(Denied));
    rig.script(MIC, Script { opens, ..WORKS });
    let state = rig.record(Inputs::Both);
    let cause = Some(InputCause::NotOpened(Denied));
    let input = state.meeting.inputs[0];
    assert_eq!((input.state, input.cause), (InputState::Missing, cause));
    rig.play(&[SYSTEM], SECOND);
    (lock(&rig.device(SYSTEM)).report)(InputEvent::Ended(EndCause::NoCallbacks));
    rig.finished();
    let inputs = rig.core.state().meeting.outcome.clone().unwrap().inputs;
    let ended = Some(InputCause::Ended(EndCause::NoCallbacks));
    assert_eq!([inputs[0].cause, inputs[1].cause], [cause, ended]);
    assert_eq!(inputs[1].overloads, OVERLOADS);

    rig.core
        .start_meeting(setup("Weekly Sync", Inputs::Microphone));
    let state = rig.until("blocked", |s| s.meeting.problem.is_some());
    let blocker = Blocker::PermissionDenied { source: MIC };
    assert_eq!(state.meeting.problem, Some(Problem::NotStarted { blocker }));
}

#[test]
fn a_check_that_waits_for_access_says_so_and_goes_on() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let check = None;
    rig.script(SYSTEM, Script { check, ..WORKS });
    rig.core.start_meeting(setup("Weekly Sync", Inputs::Both));
    rig.wait("asked", || !lock(&rig.sim.room).unanswered.is_empty());
    let mut report = lock(&rig.sim.room).unanswered.remove(0);
    report(InputEvent::NeedsAccess);
    let access = |s: &State| {
        let inputs = s.meeting.inputs.iter();
        inputs.map(|input| input.access).collect::<Vec<_>>()
    };
    let works = Some(Access::Works);
    let state = rig.until("told", |s| access(s) == [works, Some(Access::Needed)]);
    assert_eq!(state.meeting.phase, Phase::Preparing);
    assert_eq!(state.meeting.problem, None);
    report(InputEvent::Checked(Ok(InputAccess::Unknown)));
    let state = rig.until("recording", |s| s.meeting.phase == Phase::Recording);
    assert_eq!(access(&state), [works, Some(Access::Unknown)]);
}

#[test]
fn the_second_input_is_not_checked_while_the_first_has_no_answer() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let check = None;
    rig.script(MIC, Script { check, ..WORKS });
    rig.core.start_meeting(setup("Weekly Sync", Inputs::Both));
    rig.wait("asked", || !lock(&rig.sim.room).unanswered.is_empty());
    rig.session_settled();
    assert_eq!(rig.sim.checks.load(Ordering::SeqCst), 1);
    let mut report = lock(&rig.sim.room).unanswered.remove(0);
    report(InputEvent::Checked(Ok(InputAccess::Works)));
    rig.until("recording", |s| s.meeting.phase == Phase::Recording);
    assert_eq!(rig.sim.checks.load(Ordering::SeqCst), 2);
}

#[test]
fn silence_is_told_with_its_time_and_is_never_a_failure() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.record(Inputs::Both);
    let began = SimPlatform(Arc::clone(&rig.sim)).wall();
    let since = Some(rig.sim.now());
    let device = rig.device(SYSTEM);
    let silent = |since| (lock(&device).report)(InputEvent::Silent { since });
    rig.play(&BOTH, 5 * SECOND);
    silent(since);
    let state = rig.until("silent", |s| s.meeting.silent_since.is_some());
    assert_eq!(state.meeting.silent_since, Some(began));
    assert_eq!(state.meeting.problem, None);
    silent(None);
    rig.until("sound", |s| s.meeting.silent_since.is_none());
    silent(since);
    rig.until("silent", |s| s.meeting.silent_since.is_some());
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let state = rig.core.state();
    assert_eq!(state.meeting.silent_since, None);
    assert_eq!(state.meeting.outcome.as_ref().unwrap().missing, []);
}

#[test]
fn a_microphone_that_lost_its_access_is_missing_from_that_moment() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, 2 * SECOND);
    let since = rig.sim.now();
    rig.play(&BOTH, SECOND);
    let cause = EndCause::AccessLost { since };
    (lock(&rig.device(MIC)).report)(InputEvent::Ended(cause));
    rig.until("lost", |s| s.meeting.inputs[0].state == InputState::Lost);
    rig.play(&[SYSTEM], SECOND);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let missing = rig.core.state().meeting.outcome.clone().unwrap().missing;
    assert_eq!((missing.len(), missing[0].source), (1, MIC));
    assert_close(missing[0].length, 2 * SECOND);
    drop(rig);
    let gaps = "SELECT source || reason || start_frame || '/' || (start_ns / 1000000) FROM gaps";
    assert_eq!(sql(&profile, gaps), ["micdevice96000/2000"]);
}

#[test]
fn a_broken_thread_ends_the_recording_openly_and_lets_the_app_exit() {
    for thread in ["turnlilt-session", "turnlilt-store"] {
        for quits_first in [false, true] {
            let profile = TempDir::new().unwrap();
            let rig = Rig::open(&profile);
            rig.keep_audio();
            rig.record(Inputs::Both);
            rig.play(&BOTH, SECOND);
            rig.commit(&BOTH);
            let stuck = quits_first.then(|| lock(&rig.core.store));
            *lock(&rig.sim.breaks) = Some(thread);
            if quits_first {
                rig.core.quit();
            }
            rig.advance(2 * HOUR);
            drop(stuck);
            let destination = Destination {
                kind: SwitchKind::Meeting,
                setup: setup("Design Review", Inputs::Both),
            };
            if thread == "turnlilt-session" {
                rig.core.switch_meeting(Generation(1), destination);
            }
            let state = rig.until(thread, |s| s.broken);
            assert_eq!(state.meeting.phase, Phase::Idle);
            assert!(!state.meeting.can_start);
            assert_eq!(state.panel.presentation, Presentation::Visible);
            rig.released();
            rig.until("closed", |s| !s.meeting.indicator);
            for source in BOTH {
                let push = lock(&rig.device(source)).batch(BATCH, rig.sim.now());
                assert_eq!(push, Push::Refused);
            }
            if !quits_first {
                assert!(!state.may_exit);
                rig.core.quit();
            }
            rig.until("may exit", |s| s.may_exit);
            drop(rig);
            if !quits_first {
                let state = Rig::open(&profile).core.state();
                let [Recovered { length, .. }] = state.recovered[..] else {
                    panic!("{state:?}");
                };
                assert_close(length, SECOND);
            }
        }
    }
}

#[test]
fn a_core_that_breaks_while_nothing_records_starts_nothing_more() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    assert!(rig.core.state().meeting.can_start);
    *lock(&rig.sim.breaks) = Some("turnlilt-store");
    rig.advance(2 * HOUR);
    let state = rig.until("broken", |s| s.broken);
    assert!(!state.meeting.can_start && !state.meeting.indicator);
}

#[test]
fn the_level_goes_at_stop_also_while_the_disk_is_slow() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    let stuck = lock(&rig.core.store);
    rig.play(&[MIC], 6 * SECOND);
    rig.wait("a level", || rig.core.microphone_level().is_some());
    rig.core.stop_meeting();
    rig.wait("no level", || rig.core.microphone_level().is_none());
    assert_eq!(rig.core.state().meeting.phase, Phase::Stopping);
    drop(stuck);
    assert_eq!(rig.finished().0, OutcomeKind::Saved);
}

#[test]
fn a_broken_core_keeps_the_indicator_until_the_input_is_closed() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let closes = false;
    rig.script(MIC, Script { closes, ..WORKS });
    rig.record(Inputs::Both);
    *lock(&rig.sim.breaks) = Some("turnlilt-store");
    rig.advance(2 * HOUR);
    let state = rig.until("broken", |s| s.broken);
    assert!(state.meeting.indicator, "nobody knows that it is closed");
    rig.released();
    rig.session_settled();
    assert!(rig.core.state().meeting.indicator);
    (lock(&rig.device(MIC)).report)(InputEvent::Closed { overloads: 0 });
    rig.until("closed", |s| !s.meeting.indicator);
    rig.core.quit();
    rig.until("may exit", |s| s.may_exit);
}

#[test]
fn a_switch_tests_no_access_while_the_meeting_records() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.record(Inputs::Both);
    let checks = rig.sim.checks.load(Ordering::SeqCst);
    let destination = Destination {
        kind: SwitchKind::Meeting,
        setup: setup("Design Review", Inputs::Both),
    };
    rig.core.switch_meeting(Generation(1), destination);
    rig.until("switched", |s| {
        s.meeting.generation == Generation(2) && s.meeting.phase == Phase::Recording
    });
    assert!(!rig.sim.tested.load(Ordering::SeqCst));
    assert_eq!(rig.sim.checks.load(Ordering::SeqCst), checks + 2);
}

#[test]
fn a_media_folder_that_cannot_be_read_is_told() {
    let profile = TempDir::new().unwrap();
    drop(Rig::open(&profile));
    fs::write(profile.path().join(media::MEDIA_DIR), "").unwrap();
    assert_eq!(Rig::open(&profile).core.state().media_problems, 1);
}

#[test]
fn an_older_panel_never_replaces_a_newer_one() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let mut state = (*rig.core.state()).clone();
    let panel = |revision, presentation| PanelState {
        presentation,
        warning: None,
        revision,
    };
    let newer = panel(9, Presentation::Visible);
    state.show_panel(newer);
    state.show_panel(panel(8, Presentation::HiddenByUser));
    assert_eq!(state.panel, newer);
}

fn away(rig: &Rig, time: Duration) {
    let cause = Some(EndCause::DeviceGone);
    (lock(&rig.device(MIC)).report)(InputEvent::Away { cause });
    rig.advance(time);
    lock(&rig.device(MIC)).next += RATE * u64::try_from(time.as_millis()).unwrap() / 1000;
}

fn back(rig: &Rig) {
    (lock(&rig.device(MIC)).report)(InputEvent::Away { cause: None });
}

const GAPS: &str = "SELECT source || ' ' || reason || ' ' || start_frame || '-'
    || coalesce(end_frame, '') || ' ' || (start_ns / 1000000) || '-'
    || coalesce(end_ns / 1000000, '') FROM gaps ORDER BY start_ns, source";

#[test]
fn a_microphone_that_is_away_is_told_and_goes_on_after_a_gap_of_its_true_size() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, 2 * SECOND);
    for round in 1..=2 {
        away(&rig, 90 * SECOND);
        let state = rig.until("told", |s| s.meeting.problem.is_some());
        let missing = Problem::InputMissing { source: MIC };
        assert_eq!(state.meeting.problem, Some(missing), "{round}");
        let microphone = &state.meeting.inputs[0];
        assert_eq!(microphone.state, InputState::Lost);
        let cause = InputCause::Ended(EndCause::DeviceGone);
        assert_eq!(microphone.cause, Some(cause));
        assert_eq!(state.meeting.phase, Phase::Recording);
        assert_eq!(rig.core.microphone_level(), None);

        rig.play(&BOTH, SECOND);
        back(&rig);
        let state = rig.until("back", |s| s.meeting.problem.is_none());
        let microphone = &state.meeting.inputs[0];
        assert_eq!(
            (microphone.state, microphone.cause),
            (InputState::Open, None)
        );
    }
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let missing = rig.core.state().meeting.outcome.clone().unwrap().missing;
    assert_eq!((missing.len(), missing[0].source), (1, MIC));
    assert!(!missing[0].whole);
    assert_close(missing[0].length, 180 * SECOND);
    drop(rig);
    let gaps = sql(&profile, GAPS);
    assert_eq!(
        gaps,
        [
            "mic device 96000-96000 2000-92000",
            "mic device 144000-144000 93000-183000"
        ]
    );
    assert_eq!(kept(&profile, "mic").len() as u64, 4 * RATE);
}

#[test]
fn a_microphone_that_is_back_within_a_second_leaves_only_a_gap() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.record(Inputs::Both);
    rig.play(&BOTH, 2 * SECOND);
    let before = rig.core.state().meeting.revision;
    away(&rig, 800 * MS);
    rig.play(&BOTH, SECOND);
    back(&rig);
    rig.commit(&[MIC]);
    assert_eq!(rig.core.state().meeting.revision, before);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    drop(rig);
    assert_eq!(sql(&profile, GAPS), ["mic overflow 96000-96000 2000-2800"]);
}

#[test]
fn stop_while_the_microphone_is_away_keeps_what_is_missing() {
    for inputs in [Inputs::Both, Inputs::Microphone] {
        let profile = TempDir::new().unwrap();
        let rig = Rig::open(&profile);
        rig.keep_audio();
        rig.record(inputs);
        let sources = if inputs == Inputs::Both {
            &BOTH[..]
        } else {
            &[MIC]
        };
        rig.play(sources, 2 * SECOND);
        let at = rig.sim.now();
        rig.commit(&[MIC]);
        away(&rig, 5 * SECOND);
        rig.until("told", |s| s.meeting.problem.is_some());
        let expected = Duration::from_nanos(rig.sim.now() - at);
        assert_eq!(rig.stop().0, OutcomeKind::Saved);
        let missing = rig.core.state().meeting.outcome.clone().unwrap().missing;
        assert_eq!((missing.len(), missing[0].source), (1, MIC));
        assert!(missing[0].length >= expected, "{missing:?}");
        assert!(missing[0].length < expected + 2 * SECOND, "{missing:?}");
        drop(rig);
        assert_eq!(sql(&profile, GAPS), ["mic device 96000- 2000-"]);
    }
}

#[test]
fn a_microphone_that_never_comes_back_is_lost_from_its_last_sound() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, 2 * SECOND);
    away(&rig, 600 * SECOND);
    rig.until("told", |s| s.meeting.problem.is_some());
    let cause = EndCause::DeviceGone;
    (lock(&rig.device(MIC)).report)(InputEvent::Ended(cause));
    rig.wait("closed", || lock(&rig.device(MIC)).closed);
    rig.play(&[SYSTEM], SECOND);
    let state = rig.core.state();
    assert_eq!(state.meeting.phase, Phase::Recording);
    assert_eq!(state.meeting.inputs[0].state, InputState::Lost);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let missing = rig.core.state().meeting.outcome.clone().unwrap().missing;
    assert_close(missing[0].length, 601 * SECOND);
    drop(rig);
    assert_eq!(sql(&profile, GAPS), ["mic device 96000- 2000-"]);
}

#[test]
fn a_microphone_that_is_away_before_the_recording_begins_is_missing_from_the_start() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.script(
        SYSTEM,
        Script {
            opens: None,
            ..WORKS
        },
    );
    rig.core.start_meeting(setup("Weekly Sync", Inputs::Both));
    rig.wait("the microphone is open", || rig.opened() >= 1);
    let cause = Some(EndCause::RateChanged);
    (lock(&rig.device(MIC)).report)(InputEvent::Away { cause });
    rig.after(SECOND, "recording", |s| s.meeting.phase == Phase::Recording);
    rig.after(SECOND, "told", |s| {
        s.meeting.inputs[0].state == InputState::Lost
    });
    rig.play(&[MIC], SECOND);
    back(&rig);
    rig.until("back", |s| s.meeting.inputs[0].state == InputState::Open);
    rig.stop();
    drop(rig);
    let found = sql(&profile, GAPS);
    let gap = found
        .iter()
        .find(|gap| gap.starts_with("mic device"))
        .unwrap();
    let end = gap.strip_prefix("mic device 0-0 0-").expect(gap);
    assert!(end.parse::<u64>().unwrap() >= 1_000, "{found:?}");
}
