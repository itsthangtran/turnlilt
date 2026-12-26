//! Named cases, in the steps that `orders.rs` generates. The generated orders check the
//! properties. These check what the store, the panel and the user are told.

mod history;
mod host;
mod messages;
mod orders;
mod properties;
mod reachability;
mod world;

use crate::audio::EndCause;
use std::time::Duration;

use super::Inputs::Both;
use super::Source::{Microphone, SystemAudio};
use super::*;
use crate::visibility::{Presentation, Visibility};
use crate::{PanelEvent, PanelState};
use host::{Timer, Words};
use world::Step::{self, *};
use world::{PRIVATE, World};

const RECORD: [Step; 8] = [
    Start(Both),
    InputsChecked(true),
    StoreRuns(true),
    StoreReplies,
    Opens(Microphone, true),
    DeviceReplies(Microphone),
    Opens(SystemAudio, true),
    DeviceReplies(SystemAudio),
];
/// Everything after a Stop that ends well. The store has already run `RecordingStarted`.
const SAVE: [Step; 6] = [
    Closes(Microphone),
    DeviceReplies(Microphone),
    Closes(SystemAudio),
    DeviceReplies(SystemAudio),
    StoreRuns(true),
    StoreReplies,
];

/// Runs steps that must all be possible and keep every property.
fn play(world: &mut World, steps: &[Step]) {
    for step in steps {
        assert!(world.step(*step), "{step:?} was not possible");
        assert_eq!(world.violation, None, "after {step:?}");
    }
}

/// Speech has caught up, unless a test says otherwise. So this also shows that it adds no wait.
fn recording() -> World {
    let mut world = World::new(None);
    world.caught_up = true;
    play(&mut world, &RECORD);
    play(&mut world, &[StoreRuns(true)]);
    assert_eq!(world.state().phase, Phase::Recording);
    world
}

fn stop(world: &mut World, event: Event) -> Vec<Effect> {
    let effects = world.send(event);
    assert_eq!(world.violation, None);
    effects
}

/// The end reason that the store is given once the inputs have closed.
fn end_reason(world: &mut World) -> (EndReason, bool) {
    play(world, &SAVE[..3]);
    let Some(Effect::Finalize {
        reason, complete, ..
    }) = close_last(world)
    else {
        panic!("the last close did not finalize");
    };
    (reason, complete)
}

fn close_last(world: &mut World) -> Option<Effect> {
    let replies = world.host.device_replies.get_mut(&SystemAudio);
    let event = replies.and_then(|replies| replies.pop_front())?;
    let effects = stop(world, event);
    let finalize = |effect: &Effect| matches!(effect, Effect::Finalize { .. });
    effects.into_iter().find(finalize)
}

fn inputs(world: &World) -> Vec<InputState> {
    let inputs = world.state().inputs.iter();
    inputs.map(|input| input.state).collect()
}

fn problem(world: &World) -> Option<Problem> {
    world.state().problem.clone()
}

#[test]
fn one_stop_shuts_the_gates_and_asks_every_input_to_close() {
    let mut world = recording();
    play(
        &mut world,
        &[Frame(Microphone), Frame(Microphone), Frame(SystemAudio)],
    );
    let effects = stop(&mut world, Event::Stop);
    assert!(!world.step(Frame(Microphone)), "a frame after Stop is kept");
    let cutoffs = effects.iter().find_map(|effect| match effect {
        Effect::Drain { cutoffs, .. } => Some(cutoffs.iter().map(|c| c.frames).collect::<Vec<_>>()),
        _ => None,
    });
    assert_eq!(cutoffs, Some(vec![2, 1]));
    let closes = |effect: &&Effect| matches!(effect, Effect::CloseInput { .. });
    assert_eq!(effects.iter().filter(closes).count(), 2);
    assert_eq!(world.state().phase, Phase::Stopping);
    assert!(world.state().indicator, "the inputs are still closing");
    let again = stop(&mut world, Event::Stop);
    assert_eq!(again, [], "a second Stop");
}

#[test]
fn a_saved_meeting_reports_its_length_until_it_is_acknowledged() {
    let mut world = recording();
    play(&mut world, &[Frame(Microphone), Frame(SystemAudio)]);
    play(&mut world, &[CommitBegins(Both), CommitEnds(true)]);
    play(&mut world, &[StoreReplies, StoreReplies, Stop]);
    play(&mut world, &SAVE);
    let outcome = world.state().outcome.clone().expect("an outcome");
    assert_eq!(outcome.kind, OutcomeKind::Saved);
    assert_eq!(outcome.length, Duration::from_secs(1));
    assert_eq!(outcome.title.as_str(), "Private start");
    assert!(world.state().can_start && !world.state().indicator);
    play(&mut world, &[AcknowledgeOlder]);
    assert!(world.state().outcome.is_some(), "an older panel closed");
    play(&mut world, &[Acknowledge]);
    assert_eq!(world.state().outcome, None);
}

#[test]
fn an_old_commit_report_does_not_undo_a_newer_one() {
    let mut world = recording();
    let commit = [CommitBegins(Both), CommitEnds(true), StoreReplies];
    for _ in 0..2 {
        play(&mut world, &[Frame(Microphone)]);
        play(&mut world, &commit);
    }
    play(&mut world, &[Repeat(1), Stop]);
    play(&mut world, &SAVE);
    let outcome = world.state().outcome.as_ref().map(|outcome| outcome.kind);
    assert_eq!(outcome, Some(OutcomeKind::Saved));
}

#[test]
fn the_store_learns_why_a_recording_ended() {
    let mut world = recording();
    stop(&mut world, Event::Stop);
    assert_eq!(end_reason(&mut world), (EndReason::Stopped, true));

    let mut world = recording();
    stop(&mut world, Event::Sleep);
    assert_eq!(end_reason(&mut world), (EndReason::Slept, false));

    let mut world = recording();
    stop(&mut world, Event::Quit);
    assert_eq!(end_reason(&mut world), (EndReason::Quit, true));

    let mut world = recording();
    let generation = world.state().generation;
    stop(&mut world, Event::WriteFailed { generation });
    assert_eq!(end_reason(&mut world), (EndReason::WriteFailed, false));

    let mut world = recording();
    play(&mut world, &[Step::Switch(SwitchKind::Meeting, Both)]);
    play(&mut world, &[DestinationChecked(true)]);
    assert_eq!(end_reason(&mut world), (EndReason::Switched, true));

    let mut world = recording();
    for source in Source::ALL {
        play(&mut world, &[Ends(source), DeviceReplies(source)]);
    }
    assert_eq!(end_reason(&mut world), (EndReason::InputsLost, false));
}

#[test]
fn a_lost_input_is_a_gap_and_the_meeting_goes_on() {
    let mut world = recording();
    play(&mut world, &[Frame(Microphone)]);
    let generation = world.state().generation;
    let source = Microphone;
    let cause = EndCause::DeviceGone;
    let ended = Event::InputEnded {
        generation,
        source,
        cause,
    };
    let effects = stop(&mut world, ended);
    let lost = effects.iter().find_map(|effect| match effect {
        Effect::InputLost { cutoff, .. } => Some(*cutoff),
        _ => None,
    });
    assert_eq!(lost, Some(Cutoff { source, frames: 1 }));
    assert_eq!(world.state().phase, Phase::Recording);
    assert_eq!(inputs(&world), [InputState::Lost, InputState::Open]);
    assert_eq!(problem(&world), Some(Problem::InputMissing { source }));
    play(&mut world, &[Step::Deadline(Timer::Close(Microphone))]);
    assert_eq!(inputs(&world), [InputState::MayBeOpen, InputState::Open]);
    assert_eq!(problem(&world), Some(Problem::InputMayBeOpen { source }));
}

#[test]
fn an_input_that_never_opens_is_missing_from_the_start() {
    let mut world = World::new(None);
    play(&mut world, &RECORD[..6]);
    assert_eq!(inputs(&world), [InputState::Open, InputState::Waiting]);
    play(&mut world, &[Opens(SystemAudio, false)]);
    let replies = world.host.device_replies.get_mut(&SystemAudio);
    let refused = replies.and_then(|replies| replies.pop_front()).unwrap();
    let effects = stop(&mut world, refused);
    let missing = effects.iter().find_map(|effect| match effect {
        Effect::RecordingStarted { missing, .. } => Some(missing.clone()),
        _ => None,
    });
    assert_eq!(missing, Some(vec![SystemAudio]));
    assert_eq!(inputs(&world), [InputState::Open, InputState::Missing]);
}

#[test]
fn a_denied_start_stores_nothing_and_can_be_repeated() {
    let mut world = World::new(None);
    play(&mut world, &[Start(Both), InputsChecked(false)]);
    let source = Microphone;
    let blocker = Blocker::PermissionDenied { source };
    assert_eq!(problem(&world), Some(Problem::NotStarted { blocker }));
    assert!(world.host.rows.is_empty() && !world.host.has_job());
    assert!(world.state().can_start);
    play(&mut world, &[Start(Both)]);
    assert_eq!(problem(&world), None);
}

#[test]
fn one_deadline_bounds_the_check_and_the_first_save() {
    for (answered, blocker) in [
        (false, Blocker::CheckTimedOut),
        (true, Blocker::SetupNotSaved),
    ] {
        let mut world = World::new(None);
        play(&mut world, &[Start(Both)]);
        if answered {
            play(&mut world, &[InputsChecked(true)]);
        }
        play(&mut world, &[Step::Deadline(Timer::Setup)]);
        assert_eq!(problem(&world), Some(Problem::NotStarted { blocker }));
        assert_eq!(world.state().phase, Phase::Idle);
        if answered {
            // The write lands after all.
            play(
                &mut world,
                &[StoreRuns(true), StoreReplies, StoreRuns(true)],
            );
            assert!(world.host.rows.is_empty(), "the attempt is still stored");
        }
    }
}

#[test]
fn a_blocked_switch_names_its_destination_and_keeps_recording() {
    let mut world = recording();
    play(&mut world, &[Step::Switch(SwitchKind::Meeting, Both)]);
    let title = world.state().switch.clone().expect("a switch").title;
    play(&mut world, &[DestinationChecked(false)]);
    let blocker = Blocker::PlaceMissing;
    assert_eq!(world.state().phase, Phase::Recording);
    assert_eq!(
        problem(&world),
        Some(Problem::SwitchBlocked { title, blocker })
    );
}

#[test]
fn a_blocked_switch_is_named_before_a_lost_input_until_it_is_acknowledged() {
    let mut world = recording();
    play(&mut world, &[Ends(Microphone), DeviceReplies(Microphone)]);
    play(&mut world, &[Closes(Microphone), DeviceReplies(Microphone)]);
    let source = Microphone;
    assert_eq!(problem(&world), Some(Problem::InputMissing { source }));
    play(&mut world, &[Step::Switch(SwitchKind::Meeting, Both)]);
    let title = world.state().switch.clone().expect("a switch").title;
    play(&mut world, &[DestinationChecked(false)]);
    let blocker = Blocker::PlaceMissing;
    let blocked = Problem::SwitchBlocked { title, blocker };
    assert_eq!(problem(&world), Some(blocked));
    play(&mut world, &[Acknowledge]);
    assert_eq!(problem(&world), Some(Problem::InputMissing { source }));
}

#[test]
fn a_message_behind_an_open_input_survives_the_acknowledgement_of_another() {
    let microphone_closes = [Closes(Microphone), DeviceReplies(Microphone)];
    let switch = Step::Switch(SwitchKind::Meeting, Both);
    let may_be_open = Problem::InputMayBeOpen { source: Microphone };

    // The next meeting did not start.
    let mut world = recording();
    play(&mut world, &[switch]);
    let title = world.state().switch.clone().expect("a switch").title;
    play(&mut world, &[DestinationChecked(true)]);
    play(&mut world, &[Step::Deadline(Timer::Close(Microphone))]);
    play(&mut world, &SAVE[2..]);
    assert_eq!(problem(&world), Some(may_be_open.clone()));
    play(&mut world, &[Acknowledge]);
    assert_eq!(world.state().outcome, None);
    play(&mut world, &microphone_closes);
    let source = Microphone;
    let blocker = Blocker::InputMayBeOpen { source };
    let not_started = Problem::NextNotStarted { title, blocker };
    assert_eq!(problem(&world), Some(not_started));
    play(&mut world, &[Acknowledge]);
    assert_eq!(problem(&world), None);

    // A switch was refused while the meeting recorded. A fault or sleep may end the meeting before
    // the user knows.
    let endings: [&[Step]; 3] = [
        &[],
        &[Ends(SystemAudio), DeviceReplies(SystemAudio)],
        &[Sleep],
    ];
    for ending in endings {
        let mut world = recording();
        play(&mut world, &[Ends(Microphone), DeviceReplies(Microphone)]);
        play(&mut world, &[Step::Deadline(Timer::Close(Microphone))]);
        play(&mut world, &[switch]);
        let title = world.state().switch.clone().expect("a switch").title;
        play(&mut world, &[DestinationChecked(false)]);
        assert_eq!(problem(&world), Some(may_be_open.clone()));
        play(&mut world, &[Acknowledge]);
        play(&mut world, ending);
        play(&mut world, &microphone_closes);
        let blocker = Blocker::PlaceMissing;
        let refused = if ending.is_empty() {
            Problem::SwitchBlocked { title, blocker }
        } else {
            Problem::NextNotStarted { title, blocker }
        };
        assert_eq!(problem(&world), Some(refused));
    }
}

#[test]
fn a_panel_that_closes_by_itself_leaves_a_message_that_came_later() {
    let mut world = recording();
    play(&mut world, &[Step::Switch(SwitchKind::Meeting, Both)]);
    play(&mut world, &[DestinationChecked(true)]);
    play(&mut world, &SAVE);
    let revision = world.state().revision; // The panel shows Saved.
    play(&mut world, &[DestinationChecked(false)]);
    stop(&mut world, Event::Acknowledge { revision });
    assert_eq!(world.state().outcome, None);
    let message = problem(&world);
    assert!(matches!(message, Some(Problem::NextNotStarted { .. })));
}

#[test]
fn no_title_appears_in_debug_output() {
    let switch = Step::Switch(SwitchKind::Meeting, Both);
    let mut world = World::new(None);
    world.caught_up = true;
    world.log = Some(String::new());
    play(&mut world, &RECORD);
    play(
        &mut world,
        &[StoreRuns(true), switch, DestinationChecked(false)],
    );
    play(&mut world, &[switch, DestinationChecked(true)]);
    play(&mut world, &SAVE);
    play(&mut world, &[DestinationChecked(false), Resume(Both), Stop]);
    let log = world.log.expect("a log");
    for reached in [
        "Start {",
        "Resume {",
        "Switch {",
        "Prepare {",
        "CheckDestination {",
        "Meeting {",
        "PendingSwitch {",
        "SwitchBlocked {",
        "NextNotStarted {",
        "Outcome {",
    ] {
        assert!(log.contains(reached), "{reached} is not in the log");
    }
    assert!(log.contains("title: <user text>"));
    assert!(!log.contains(PRIVATE), "a title is in the log");
}

#[test]
fn a_destination_that_fails_the_second_check_leaves_the_saved_outcome() {
    let mut world = recording();
    play(&mut world, &[Step::Switch(SwitchKind::Meeting, Both)]);
    let title = world.state().switch.clone().expect("a switch").title;
    play(&mut world, &[DestinationChecked(true)]);
    play(&mut world, &SAVE);
    play(&mut world, &[Step::Deadline(Timer::Switch)]);
    let blocker = Blocker::CheckTimedOut;
    assert_eq!(
        problem(&world),
        Some(Problem::NextNotStarted { title, blocker })
    );
    let outcome = world.state().outcome.as_ref().map(|outcome| outcome.kind);
    assert_eq!(outcome, Some(OutcomeKind::Saved));
}

#[test]
fn nothing_starts_after_the_mac_slept() {
    let ready = [
        Step::Switch(SwitchKind::Meeting, Both),
        DestinationChecked(true),
    ];
    let mut world = recording();
    play(&mut world, &ready);
    play(&mut world, &[Sleep]);
    play(&mut world, &SAVE);
    assert_eq!(world.state().generation, Generation(1));
    assert_eq!(world.state().switch, None);

    // During the first check it is cancelled as by Stop, without a message.
    let mut world = recording();
    play(&mut world, &ready[..1]);
    play(&mut world, &[Sleep]);
    assert_eq!(world.state().switch, None);
    assert_eq!(problem(&world), None);

    let mut world = World::new(None);
    play(&mut world, &RECORD[..6]);
    play(
        &mut world,
        &[Sleep, Opens(SystemAudio, true), DeviceReplies(SystemAudio)],
    );
    play(&mut world, &SAVE[..4]);
    assert_eq!(world.state().phase, Phase::Idle);
    assert!(!world.state().indicator);
}

#[test]
fn quit_does_not_wait_for_a_stuck_disk() {
    let mut world = recording();
    play(&mut world, &[Quit]);
    play(&mut world, &SAVE[..4]);
    assert_eq!(world.history.ready_to_quit, 0, "the save has time left");
    play(&mut world, &[Step::Deadline(Timer::Drain)]);
    assert_eq!(world.history.ready_to_quit, 1);
    assert_eq!(world.state().outcome, None, "nothing is claimed about it");
}

#[test]
fn a_meeting_stays_incomplete_after_the_drain_deadline_although_a_late_commit_saves_all() {
    let mut world = recording();
    play(&mut world, &[Frame(Microphone), Frame(SystemAudio)]);
    play(&mut world, &[Step::Switch(SwitchKind::Meeting, Both)]);
    let title = world.state().switch.clone().expect("a switch").title;
    play(&mut world, &[DestinationChecked(true), CommitBegins(Both)]);
    play(&mut world, &SAVE[..4]);
    play(&mut world, &[Step::Deadline(Timer::Drain)]);
    play(&mut world, &[CommitEnds(true), StoreReplies, StoreReplies]);
    play(&mut world, &[StoreRuns(true), StoreReplies]);
    let outcome = world.state().outcome.clone().expect("an outcome");
    assert_eq!(outcome.kind, OutcomeKind::Incomplete);
    assert_eq!(outcome.length, Duration::from_secs(1), "all of it is saved");
    assert_eq!(
        (world.state().phase, &world.state().switch),
        (Phase::Idle, &None)
    );
    let blocker = Blocker::PreviousNotSaved;
    let not_started = Problem::NextNotStarted { title, blocker };
    assert_eq!(problem(&world), Some(not_started));
}

#[test]
fn a_meeting_stays_incomplete_after_its_last_input_was_lost_although_all_is_saved() {
    let mut world = recording();
    play(&mut world, &[Frame(Microphone), Frame(SystemAudio)]);
    play(&mut world, &[Ends(Microphone), DeviceReplies(Microphone)]);
    play(&mut world, &[Ends(SystemAudio), DeviceReplies(SystemAudio)]);
    assert_eq!(world.state().phase, Phase::Stopping);
    play(&mut world, &[CommitBegins(Both), CommitEnds(true)]);
    play(&mut world, &[StoreReplies, StoreReplies]);
    play(&mut world, &SAVE);
    let outcome = world.state().outcome.clone().expect("an outcome");
    assert_eq!(outcome.kind, OutcomeKind::Incomplete);
    assert_eq!(outcome.length, Duration::from_secs(1), "all of it is saved");
}

/// Records one frame of each input, commits them after the cutoff and closes both inputs.
fn ends_before_speech(end: &[Step]) -> World {
    let mut world = recording();
    world.caught_up = false;
    play(&mut world, &[Frame(Microphone), Frame(SystemAudio)]);
    play(&mut world, end);
    play(&mut world, &[CommitBegins(Both), CommitEnds(true)]);
    play(&mut world, &[StoreReplies, StoreReplies]);
    play(&mut world, &SAVE[..4]);
    assert_eq!(
        world.state().phase,
        Phase::Stopping,
        "the words are missing"
    );
    world
}

#[test]
fn stop_and_quit_wait_for_the_last_words_after_the_drain_deadline() {
    let mut world = ends_before_speech(&[Quit]);
    play(&mut world, &[Step::Deadline(Timer::Drain), Quit]);
    assert_eq!(
        world.history.ready_to_quit, 0,
        "a second Quit skips nothing"
    );
    assert_eq!(world.state().phase, Phase::Stopping);
    play(
        &mut world,
        &[SpeechEnds(Words::All), StoreRuns(true), StoreReplies],
    );
    assert_eq!(world.history.ready_to_quit, 1);
    let kind = world.state().outcome.as_ref().map(|outcome| outcome.kind);
    assert_eq!(kind, Some(OutcomeKind::Saved));
}

#[test]
fn late_words_never_complete_a_transcript() {
    for late in [
        &[Step::Deadline(Timer::Speech), SpeechEnds(Words::All)][..],
        &[SpeechEnds(Words::Part)],
    ] {
        let mut world = ends_before_speech(&[Stop]);
        play(&mut world, late);
        play(&mut world, &[StoreRuns(true), StoreReplies]);
        let outcome = world.state().outcome.clone().expect("an outcome");
        assert_eq!(outcome.kind, OutcomeKind::WordsMissing);
        assert_eq!(outcome.length, Duration::from_secs(1), "all audio is saved");
    }
}

#[test]
fn a_switch_goes_ahead_when_only_words_are_missing() {
    for (end, expected) in [
        (Step::Deadline(Timer::Speech), OutcomeKind::WordsMissing),
        (SpeechEnds(Words::None), OutcomeKind::NothingTranscribed),
    ] {
        let switch = Step::Switch(SwitchKind::Meeting, Both);
        let mut world = ends_before_speech(&[switch, DestinationChecked(true)]);
        play(&mut world, &[end, StoreRuns(true), StoreReplies]);
        let kind = world.state().outcome.as_ref().map(|outcome| outcome.kind);
        assert_eq!(kind, Some(expected));
        play(&mut world, &[DestinationChecked(true)]);
        play(&mut world, &RECORD[1..]);
        assert_eq!(world.state().phase, Phase::Recording);
        assert_eq!(world.state().generation, Generation(2));
    }
}

/// Applies what the coordinator sends to the panel rules.
fn show(panel: &mut Visibility, effects: Vec<Effect>) -> PanelState {
    for effect in effects {
        if let Effect::Panel(event) = effect {
            panel.apply(event);
        }
    }
    panel.state()
}

#[test]
fn a_hidden_panel_stays_hidden_through_the_outcome_and_a_switch() {
    let mut world = World::new(None);
    world.caught_up = true;
    let mut panel = Visibility::default();
    let setup = MeetingSetup {
        title: "A".into(),
        inputs: Both,
    };
    let shown = show(&mut panel, world.send(Event::Start { setup }));
    assert_eq!(shown.presentation, Presentation::Visible);
    panel.apply(PanelEvent::Hide);
    play(&mut world, &RECORD[1..]);
    play(&mut world, &[StoreRuns(true)]);
    play(&mut world, &[Step::Switch(SwitchKind::Meeting, Both)]);
    play(&mut world, &[DestinationChecked(true)]);
    play(&mut world, &SAVE);
    let operation = *world.host.destination_checks.front().expect("a recheck");
    let result = Ok(());
    let checked = Event::DestinationChecked { operation, result };
    let shown = show(&mut panel, stop(&mut world, checked));
    assert_eq!(world.state().generation, Generation(2));
    assert_eq!(shown.presentation, Presentation::HiddenByUser);
}

/// Found by the generated orders: the outcome was acknowledged during the second check, and Stop
/// then left a panel without anything to show.
#[test]
fn stopping_a_switch_after_its_outcome_was_acknowledged_closes_the_panel() {
    let mut world = recording();
    play(&mut world, &[Step::Switch(SwitchKind::Folder, Both)]);
    play(&mut world, &[DestinationChecked(true)]);
    play(&mut world, &SAVE);
    play(&mut world, &[Acknowledge]);
    assert!(world.history.panel.is_some(), "the switch is still pending");
    play(&mut world, &[Stop]);
    assert_eq!(world.history.panel, None);
}
