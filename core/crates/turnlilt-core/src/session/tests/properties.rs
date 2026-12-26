//! The properties of `formal/SessionLifecycle.tla` under their names there, and a few that only
//! the code needs. Each compares the history before and after one event with the event, its effects
//! and the fake host. None asks the coordinator.

use std::time::Duration;

use super::history::{GateSeen, History, InputSeen, Origin, SessionSeen};
use super::host::{Device, GateCall, Host, RowState, Timer};
use super::messages;
use crate::PanelEvent;
use crate::session::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub property: &'static str,
    pub detail: String,
}

pub struct Change<'a> {
    pub before: &'a History,
    pub after: &'a History,
    pub event: &'a Event,
    pub effects: &'a [Effect],
    pub host: &'a Host,
}

type Rule = (&'static str, fn(&Change) -> bool);

/// Checked after every event.
pub const SAFETY: &[Rule] = &[
    ("OneCapture", one_capture),
    ("StartWaitsForCurrent", start_waits_for_current),
    (
        "NewSessionNeedsClosedInputs",
        new_session_needs_closed_inputs,
    ),
    ("FreshIdentity", fresh_identity),
    ("NoInheritedGrant", no_inherited_grant),
    ("SetupSavedFirst", setup_saved_first),
    ("HandleUsedOnce", handle_used_once),
    ("LateOpenNeverRecords", late_open_never_records),
    ("RecordingStartsAnswered", recording_starts_answered),
    ("SwitchNeedsEveryInput", switch_needs_every_input),
    ("StartUsesRemainingInput", start_uses_remaining_input),
    ("LifecycleFollowsDiagram", lifecycle_follows_diagram),
    ("NoFrameAfterCutoff", no_frame_after_cutoff),
    ("CutoffIsFrozen", cutoff_is_frozen),
    ("StopCancelsPendingStart", stop_cancels_pending_start),
    ("RecordingCanSave", recording_can_save),
    ("GapIsNotIncomplete", gap_is_not_incomplete),
    ("SpeechRunsWhileRecording", speech_runs_while_recording),
    ("SpeechEndsWithCommits", speech_ends_with_commits),
    ("SaveWaitsForSpeech", save_waits_for_speech),
    ("LateWordsIgnored", late_words_ignored),
    ("MissingWordsStayMissing", missing_words_stay_missing),
    ("ResultsStayApart", results_stay_apart),
    ("IndicatorIsHonest", indicator_is_honest),
    ("StoreReportsTruth", store_reports_truth),
    ("IncompleteStaysIncomplete", incomplete_stays_incomplete),
    ("SavedIsComplete", saved_is_complete),
    ("OutcomeMatchesStore", outcome_matches_store),
    ("FinishedSessionIsFinal", finished_session_is_final),
    ("SwitchKeepsItsOrder", switch_keeps_its_order),
    ("CheckOnlyWhileRecording", check_only_while_recording),
    (
        "BlockedSwitchKeepsRecording",
        blocked_switch_keeps_recording,
    ),
    ("SwitchDroppedForAReason", switch_dropped_for_a_reason),
    ("DestinationWaitsForSave", destination_waits_for_save),
    ("DestinationRechecked", destination_rechecked),
    // Rules of the code that the model leaves out.
    ("RequestsHaveDeadlines", requests_have_deadlines),
    ("EveryChangeIsPublished", every_change_is_published),
    ("ProblemIsExplained", problem_is_explained),
    ("PanelFollowsMeeting", panel_follows_meeting),
    ("ConfirmedSetupIsUsed", confirmed_setup_is_used),
    ("RecordedEndIsTrue", recorded_end_is_true),
    ("EmptyAttemptLeavesNothing", empty_attempt_leaves_nothing),
    ("QuitWaitsForSave", quit_waits_for_save),
];

/// Checked by `World::settle` once everything had its chance to answer or time out.
pub const LIVENESS: &[&str] = &[
    "PreparingEnds",
    "StopTerminates",
    "SwitchEnds",
    "InputsEventuallyClose",
    "QuitEnds",
];

impl Change<'_> {
    /// The session that this event created.
    fn new_session(&self) -> Option<&SessionSeen> {
        let newer = self.after.sessions.len() > self.before.sessions.len();
        self.after.newest().filter(|_| newer)
    }

    /// The newest session with its phases before and after the event, unless it is new.
    fn phases(&self) -> Option<(&SessionSeen, Phase, Phase)> {
        let session = self.after.newest()?;
        let phases = (self.before.state.phase, self.after.state.phase);
        (self.new_session().is_none()).then_some((session, phases.0, phases.1))
    }

    fn moved(&self, from: Phase, to: Phase) -> Option<&SessionSeen> {
        self.phases()
            .filter(|(_, before, after)| (*before, *after) == (from, to))
            .map(|(session, ..)| session)
    }

    fn before_of(&self, generation: Generation) -> Option<&SessionSeen> {
        let mut sessions = self.before.sessions.iter();
        sessions.find(|session| session.generation == generation)
    }

    fn after_of(&self, generation: Generation) -> Option<&SessionSeen> {
        let mut sessions = self.after.sessions.iter();
        sessions.find(|session| session.generation == generation)
    }

    /// Stop, sleep or Quit.
    fn stops(&self) -> bool {
        matches!(self.event, Event::Stop | Event::Sleep | Event::Quit)
    }

    /// The destination passed the check that was asked for last.
    fn destination_passed(&self) -> bool {
        matches!(self.event, Event::DestinationChecked { operation, result: Ok(()) }
            if Some(*operation) == self.before.destination_check)
    }

    fn count(&self, test: impl Fn(&Effect) -> bool) -> usize {
        self.effects.iter().filter(|effect| test(effect)).count()
    }

    /// Whether each session satisfies this.
    fn each(&self, test: impl Fn(&SessionSeen) -> bool) -> bool {
        self.after.sessions.iter().all(test)
    }
}

/// `a` implies `b`.
fn implies(a: bool, b: bool) -> bool {
    !a || b
}

// Which sessions may exist and hold inputs

/// Counts what the system really has open as well as what the coordinator was told.
fn one_capture(c: &Change) -> bool {
    let holds = |session: &&SessionSeen| {
        let really_open = |((generation, _), device): (&(Generation, Source), &Device)| {
            *generation == session.generation && matches!(device, Device::Open | Device::Closing(_))
        };
        session.any(InputSeen::held) || c.host.devices.iter().any(really_open)
    };
    c.after.sessions.iter().filter(holds).count() <= 1
}

fn start_waits_for_current(c: &Change) -> bool {
    let asked = matches!(c.event, Event::Start { .. } | Event::Resume { .. });
    let admitted = implies(
        asked && c.before.state.can_start,
        c.new_session().is_some_and(|session| !session.switched()),
    );
    admitted
        && c.new_session().is_none_or(|session| {
            session.switched()
                || (c.before.state.phase == Phase::Idle && c.before.state.switch.is_none())
        })
}

fn new_session_needs_closed_inputs(c: &Change) -> bool {
    let state = &c.after.state;
    let free = state.phase == Phase::Idle
        && state.switch.is_none()
        && !c.after.input_in_doubt()
        && !c.after.quit;
    implies(c.new_session().is_some(), !c.before.input_in_doubt()) && state.can_start == free
}

fn fresh_identity(c: &Change) -> bool {
    let revived = c.new_session().is_none()
        && c.before.state.phase == Phase::Idle
        && c.after.state.phase != Phase::Idle;
    let consecutive = (1..)
        .zip(&c.after.sessions)
        .all(|(number, session)| session.generation == Generation(number));
    let right_note = c.effects.iter().all(|effect| {
        let Effect::Prepare {
            generation, note, ..
        } = effect
        else {
            return true;
        };
        let Some(index) = c
            .after
            .sessions
            .iter()
            .position(|s| s.generation == *generation)
        else {
            return false;
        };
        let expected = match c.after.sessions[index].origin {
            Origin::Start | Origin::Switch(SwitchKind::Meeting) => Some(NoteChoice::New),
            Origin::Resume(note) => Some(NoteChoice::Existing(note)),
            Origin::Switch(SwitchKind::Folder) => index
                .checked_sub(1)
                .and_then(|previous| c.after.sessions[previous].saved())
                .map(|saved| NoteChoice::Existing(saved.note)),
        };
        Some(*note) == expected
    });
    let shown = c.after.state.meeting.as_ref().and_then(|m| m.saved);
    let shown_right = shown.is_none_or(|shown| {
        c.after
            .newest()
            .is_some_and(|session| session.saved() == Some(shown))
    });
    // Every report to the store names the row of its own session.
    let right_row = c.effects.iter().all(|effect| match effect {
        Effect::RecordingStarted {
            generation,
            session,
            ..
        }
        | Effect::InputLost {
            generation,
            session,
            ..
        }
        | Effect::Drain {
            generation,
            session,
            ..
        }
        | Effect::Finalize {
            generation,
            session,
            ..
        } => {
            let saved = c.after_of(*generation).and_then(SessionSeen::saved);
            saved.is_some_and(|saved| saved.session == *session)
        }
        _ => true,
    });
    !revived && consecutive && right_note && shown_right && right_row
}

/// Nothing about a text grant exists yet. A new field here must get a rule before this compiles.
fn no_inherited_grant(c: &Change) -> bool {
    c.effects.iter().all(|effect| {
        let Effect::Prepare {
            operation: _,
            generation,
            note: _,
            switched,
            setup,
        } = effect
        else {
            return true;
        };
        let MeetingSetup {
            title: _,
            inputs: _,
        } = setup;
        // The setup is the one that the user confirmed for this session.
        c.after_of(*generation)
            .is_some_and(|s| s.setup == *setup && s.switched() == *switched)
    })
}

/// Nothing but the confirmed inputs is checked, nothing but the confirmed destination, and the
/// user reads the title that they confirmed.
fn confirmed_setup_is_used(c: &Change) -> bool {
    let used = c.effects.iter().all(|effect| match effect {
        Effect::CheckInputs {
            generation, inputs, ..
        } => c
            .after_of(*generation)
            .is_some_and(|session| session.setup.inputs == *inputs),
        Effect::CheckDestination { destination, .. } => {
            c.after.destination.as_ref() == Some(destination)
        }
        Effect::RecordingStarted {
            generation,
            missing,
            ..
        } => c.after_of(*generation).is_some_and(|session| {
            let inputs = session.inputs.iter();
            let unusable = inputs.filter(|(_, input)| !input.usable());
            unusable.map(|(source, _)| source).eq(missing)
        }),
        _ => true,
    });
    let state = &c.after.state;
    let meeting = state.meeting.as_ref().is_none_or(|meeting| {
        let session = c.after.newest();
        session.is_some_and(|session| session.setup.title == meeting.title)
    });
    let outcome = state.outcome.as_ref().is_none_or(|outcome| {
        let session = c.after_of(outcome.generation);
        session.is_some_and(|session| session.setup.title == outcome.title)
    });
    let switch = state.switch.as_ref().is_none_or(|switch| {
        c.after.destination.as_ref().is_some_and(|destination| {
            destination.setup.title == switch.title && destination.kind == switch.kind
        })
    });
    used && meeting && outcome && switch
}

// Preparing

fn setup_saved_first(c: &Change) -> bool {
    c.effects.iter().all(|effect| match effect {
        Effect::Prepare { generation, .. } => c
            .after_of(*generation)
            .is_some_and(|session| session.checked == Some(true) && !session.stopped),
        Effect::OpenInput { generation, .. } => c.after_of(*generation).is_some_and(|session| {
            session.saved().is_some() && !session.stopped && !session.setup_deadline
        }),
        _ => true,
    })
}

fn handle_used_once(c: &Change) -> bool {
    let requested_once = c.effects.iter().all(|effect| match effect {
        Effect::OpenInput {
            generation, source, ..
        } => {
            let seen = |s: &SessionSeen| {
                let mut inputs = s.inputs.iter();
                inputs.any(|(input, seen)| input == source && seen.asked.is_some())
            };
            let selected = c.after_of(*generation).is_some_and(seen);
            selected && !c.before_of(*generation).is_some_and(seen)
        }
        Effect::CloseInput {
            generation, source, ..
        } => {
            let first = |s: &SessionSeen| {
                let mut inputs = s.inputs.iter();
                inputs.any(|(input, seen)| input == source && seen.close.is_none())
            };
            let opened = |s: &SessionSeen| {
                let mut inputs = s.inputs.iter();
                inputs.any(|(input, seen)| input == source && seen.opened == Some(true))
            };
            c.before_of(*generation).is_some_and(first)
                && c.after_of(*generation).is_some_and(opened)
        }
        _ => true,
    });
    let twice = c.effects.iter().enumerate().any(|(index, effect)| {
        let same = |other: &Effect| match (effect, other) {
            (
                Effect::OpenInput {
                    generation: g,
                    source: s,
                    ..
                },
                Effect::OpenInput {
                    generation, source, ..
                },
            )
            | (
                Effect::CloseInput {
                    generation: g,
                    source: s,
                    ..
                },
                Effect::CloseInput {
                    generation, source, ..
                },
            ) => (g, s) == (generation, source),
            _ => false,
        };
        c.effects[index + 1..].iter().any(same)
    });
    let late_is_closed = c.each(|session| {
        session.all(|i| implies(i.open_deadline && i.opened == Some(true), i.close.is_some()))
    });
    requested_once && !twice && late_is_closed
}

fn late_open_never_records(c: &Change) -> bool {
    let current = c.after.state.generation;
    let phase = c.after.state.phase;
    c.each(|session| {
        // One input is closed although it neither ended nor came late: the attempt is over.
        let given_up =
            session.any(|input| input.close.is_some() && !input.ended && !input.open_deadline);
        let unclosed = |input: &InputSeen| input.opened == Some(true) && input.close.is_none();
        implies(
            session.any(unclosed),
            session.generation == current
                && (phase == Phase::Recording || (phase == Phase::Preparing && !given_up)),
        )
    })
}

fn recording_starts_answered(c: &Change) -> bool {
    c.moved(Phase::Preparing, Phase::Recording)
        .is_none_or(|session| {
            session.any(InputSeen::usable) && session.all(|i| i.asked.is_some() && !i.waiting())
        })
}

fn switch_needs_every_input(c: &Change) -> bool {
    c.moved(Phase::Preparing, Phase::Recording)
        .is_none_or(|session| implies(session.switched(), session.all(InputSeen::usable)))
}

fn start_uses_remaining_input(c: &Change) -> bool {
    let Some((session, Phase::Preparing, phase)) = c.phases() else {
        return true;
    };
    let before = c.before.newest();
    let remains =
        |i: &InputSeen| i.waiting() || (i.opened == Some(true) && !i.open_deadline && !i.ended);
    let closed_now = session.inputs.iter().any(|(source, input)| {
        let was_open = before.is_some_and(|s| {
            let mut inputs = s.inputs.iter();
            inputs.any(|(other, input)| other == source && input.close.is_none())
        });
        was_open && input.close.is_some() && !input.ended && !input.open_deadline
    });
    let gives_up = phase == Phase::Idle || closed_now;
    implies(
        gives_up && !session.switched() && !session.stopped,
        !session.any(remains),
    )
}

// Recording and stopping

fn lifecycle_follows_diagram(c: &Change) -> bool {
    if c.new_session().is_some() {
        return c.after.state.phase == Phase::Preparing;
    }
    let Some((session, before, after)) = c.phases() else {
        return c.after.state.phase == Phase::Idle;
    };
    if before == after {
        return true;
    }
    let ends_empty = after == Phase::Idle && !session.recorded;
    let never_asked = session.all(|input| input.asked.is_none());
    let gone = |input: &InputSeen| !input.waiting() && !input.usable();
    let reason = session.stopped
        || session.blocked()
        || (never_asked && c.after.input_in_doubt())
        || (!never_asked && session.all(gone))
        || (session.switched() && !never_asked && session.any(gone));
    match (before, after) {
        (Phase::Preparing, Phase::Recording) => !session.stopped,
        (Phase::Preparing, Phase::Stopping) => session.stopped,
        (Phase::Recording, Phase::Stopping) => true,
        (Phase::Preparing, Phase::Idle) => ends_empty && reason && !session.any(InputSeen::in_use),
        // A late answer after the final save began can still be closing.
        (Phase::Stopping, Phase::Idle) => session.recorded || !session.any(InputSeen::in_use),
        _ => false,
    }
}

/// A gate opens once, for an input that opened in time, when its session begins to record.
/// `World::step` checks each accepted frame under the same name.
fn no_frame_after_cutoff(c: &Change) -> bool {
    c.host.gates.calls.iter().all(|call| {
        let GateCall::Open((generation, source)) = call else {
            return true;
        };
        let started = c
            .moved(Phase::Preparing, Phase::Recording)
            .filter(|session| session.generation == *generation);
        started.is_some_and(|session| {
            let mut inputs = session.inputs.iter();
            inputs.any(|(s, input)| s == source && input.usable())
        })
    })
}

/// Whether a frame of this input may be accepted now.
pub fn may_accept(history: &History, (generation, source): (Generation, Source)) -> bool {
    history.state.phase == Phase::Recording
        && history.newest().is_some_and(|session| {
            let mut inputs = session.inputs.iter();
            session.generation == generation
                && inputs.any(|(s, input)| *s == source && input.usable())
        })
}

fn cutoff_is_frozen(c: &Change) -> bool {
    let recording = c.after.state.phase == Phase::Recording;
    let current = c.after.state.generation;
    let gates_match = c.each(|session| {
        session.inputs.iter().all(|(_, input)| {
            let records = recording && session.generation == current && input.usable();
            records == (input.gate == GateSeen::Open)
        })
    });
    let closed_once = c.host.gates.calls.iter().all(|call| {
        let GateCall::Close((generation, source)) = call else {
            return true;
        };
        c.before_of(*generation).is_some_and(|session| {
            let mut inputs = session.inputs.iter();
            inputs.any(|(s, input)| s == source && input.gate == GateSeen::Open)
        })
    });
    let accepted = |generation, cutoff: &Cutoff| {
        let gate = c.host.gates.gates.get(&(generation, cutoff.source));
        gate.map_or(0, |gate| gate.accepted) == cutoff.frames
    };
    let every_source = |generation, cutoffs: &[Cutoff]| {
        c.after_of(generation).is_some_and(|session| {
            let sources = session.inputs.iter().map(|(source, _)| source);
            sources.eq(cutoffs.iter().map(|cutoff| &cutoff.source))
        })
    };
    let reported = c.effects.iter().all(|effect| match effect {
        Effect::Drain {
            generation,
            cutoffs,
            ..
        }
        | Effect::Finalize {
            generation,
            cutoffs,
            ..
        } => every_source(*generation, cutoffs) && cutoffs.iter().all(|c| accepted(*generation, c)),
        Effect::InputLost {
            generation, cutoff, ..
        } => accepted(*generation, cutoff),
        _ => true,
    });
    gates_match && closed_once && reported
}

fn stop_cancels_pending_start(c: &Change) -> bool {
    let state = &c.after.state;
    let pending = matches!(state.phase, Phase::Preparing | Phase::Recording);
    implies(c.after.stopped, !pending && state.switch.is_none())
        && implies(c.before.quit, c.new_session().is_none() && !state.can_start)
}

fn recording_can_save(c: &Change) -> bool {
    let recording = c.after.state.phase == Phase::Recording;
    implies(recording, c.after.newest().is_some_and(|s| !s.write_failed))
}

fn gap_is_not_incomplete(c: &Change) -> bool {
    let keeps_recording = !matches!(c.event, Event::InputEnded { .. })
        || c.moved(Phase::Recording, Phase::Stopping)
            .is_none_or(|session| session.lost_last);
    let good_stays_good = c.effects.iter().all(|effect| {
        let Effect::Finalize {
            generation,
            complete,
            ..
        } = effect
        else {
            return true;
        };
        *complete
            || c.after_of(*generation)
                .is_some_and(|session| session.expired() || session.lost_last)
    });
    // No other event ends the commits either.
    let commits_go_on = c.effects.iter().all(|effect| match effect {
        Effect::EndCommits { generation } => {
            c.after_of(*generation).is_some_and(SessionSeen::expired)
        }
        _ => true,
    });
    keeps_recording && good_stays_good && commits_go_on
}

fn indicator_is_honest(c: &Change) -> bool {
    let state = &c.after.state;
    let expected: Vec<_> = c
        .after
        .newest()
        .filter(|_| state.phase != Phase::Idle)
        .into_iter()
        .flat_map(|session| &session.inputs)
        .map(|(source, input)| InputStatus {
            source: *source,
            state: input.shown(),
            cause: input.cause,
            access: input.access,
            overloads: input.overloads,
        })
        .collect();
    let active = c.after.newest().filter(|_| state.phase != Phase::Idle);
    let mut open = active.into_iter().flat_map(|session| &session.inputs);
    let silent = open.find_map(|(_, input)| input.silent_since.filter(|_| input.usable()));
    state.indicator == c.after.any_input(InputSeen::held)
        && state.inputs == expected
        && state.silent_since == silent
}

// Saving

fn store_reports_truth(c: &Change) -> bool {
    let finalize = c.effects.iter().all(|effect| {
        let Effect::Finalize {
            generation,
            complete,
            cutoffs,
            ..
        } = effect
        else {
            return true;
        };
        let first = c
            .before_of(*generation)
            .is_none_or(|session| session.finalize.is_none());
        first
            && c.after.state.phase == Phase::Stopping
            && c.after_of(*generation).is_some_and(|session| {
                let committed = |source| {
                    let mut inputs = session.inputs.iter();
                    inputs.find(|(s, _)| *s == source).map(|(_, i)| i.committed)
                };
                let drained = cutoffs
                    .iter()
                    .all(|cutoff| committed(cutoff.source) == Some(cutoff.frames));
                !session.any(InputSeen::in_use)
                    && (session.expired() || drained)
                    && *complete == !(session.expired() || session.lost_last)
            })
    });
    let commits_end = c.each(|session| {
        let expired_before = c
            .before_of(session.generation)
            .is_some_and(SessionSeen::expired);
        let told = |effect: &Effect| matches!(effect, Effect::EndCommits { generation } if *generation == session.generation);
        implies(session.expired() && !expired_before, c.count(told) == 1)
    });
    // Once at the end of the capture, unless a failed write has ended the commits already.
    let ending = c.moved(Phase::Recording, Phase::Stopping);
    let drains = c.count(|effect| matches!(effect, Effect::Drain { .. }));
    let drained_once = drains == usize::from(ending.is_some_and(|session| !session.write_failed));
    let ends_with_store = c
        .moved(Phase::Stopping, Phase::Idle)
        .is_none_or(|session| implies(session.recorded, session.finalized.is_some()));
    finalize && commits_end && drained_once && ends_with_store
}

fn saved_is_complete(c: &Change) -> bool {
    let Some(outcome) = &c.after.state.outcome else {
        return true;
    };
    let mut rows = c.host.rows.iter();
    let Some(row) = rows.find(|row| row.generation == outcome.generation) else {
        return false;
    };
    let every_frame = |source| {
        let gate = c.host.gates.gates.get(&(outcome.generation, source));
        gate.map_or(0, |gate| gate.accepted) == row.committed.get(&source).copied().unwrap_or(0)
    };
    let result = match outcome.kind {
        OutcomeKind::Saved => SaveResult::Complete,
        OutcomeKind::WordsMissing => SaveResult::WordsMissing,
        OutcomeKind::NothingTranscribed => SaveResult::NothingTranscribed,
        OutcomeKind::Incomplete | OutcomeKind::NotSaved => return true,
    };
    row.state == RowState::Finished(result) && Source::ALL.into_iter().all(every_frame)
}

/// The meeting before a switch is saved well enough to begin the next one.
fn audio_is_saved(result: SaveResult) -> bool {
    !matches!(result, SaveResult::Partial | SaveResult::Nothing)
}

fn outcome_matches_store(c: &Change) -> bool {
    let shown = c.after.state.outcome.as_ref();
    let matches = shown.is_none_or(|outcome| {
        let mut rows = c.host.rows.iter();
        let row = rows.find(|row| row.generation == outcome.generation);
        row.is_some_and(|row| {
            row.saved == outcome.saved
                && row.length == outcome.length
                && row.missing == outcome.missing
                && match outcome.kind {
                    // SavedIsComplete checks this one.
                    OutcomeKind::Saved
                    | OutcomeKind::WordsMissing
                    | OutcomeKind::NothingTranscribed => true,
                    OutcomeKind::Incomplete => row.state == RowState::Finished(SaveResult::Partial),
                    OutcomeKind::NotSaved => row.state == RowState::Finished(SaveResult::Nothing),
                }
        })
    });
    let appears = c.moved(Phase::Stopping, Phase::Idle).is_none_or(|session| {
        let shown = shown.is_some_and(|outcome| outcome.generation == session.generation);
        shown == session.recorded
    });
    // A Start clears the outcome before it. A switch shows it until its destination records.
    let started = c.new_session().is_some_and(|session| !session.switched());
    let replaced = implies(
        started || c.after.state.phase == Phase::Recording,
        shown.is_none(),
    );
    // It goes only when the user has seen it, starts another meeting or records the next one.
    let acknowledged = matches!(c.event, Event::Acknowledge { revision }
        if c.before.outcome_since <= *revision);
    let goes = started || c.after.state.phase == Phase::Recording || acknowledged;
    let stays = implies(c.before.state.outcome.is_some(), shown.is_none() == goes);
    matches && appears && replaced && stays
}

// Speech

fn ends_words(c: &Change, session: &SessionSeen) -> usize {
    c.count(|effect| {
        matches!(effect, Effect::EndWords { generation } if *generation == session.generation)
    })
}

/// The wait for the last words begins at the cutoffs.
fn speech_runs_while_recording(c: &Change) -> bool {
    c.each(|session| implies(session.capture_ended.is_none(), ends_words(c, session) == 0))
}

/// Once no commit can begin, no word can be saved and nothing waits for speech.
fn speech_ends_with_commits(c: &Change) -> bool {
    c.each(|session| {
        let ended = session.capture_ended.is_some() && session.expired();
        implies(
            ended && !session.any(InputSeen::in_use),
            session.finalize.is_some(),
        )
    })
}

fn save_waits_for_speech(c: &Change) -> bool {
    c.effects.iter().all(|effect| {
        let Effect::Finalize { generation, .. } = effect else {
            return true;
        };
        c.after_of(*generation)
            .is_some_and(|session| session.expired() || session.words_decided())
    })
}

/// The runtime is told once, when the deadline passes, to take no more words.
fn late_words_ignored(c: &Change) -> bool {
    c.each(|session| {
        let before = c.before_of(session.generation);
        let now = session.words_late && !before.is_some_and(|session| session.words_late);
        let told = ends_words(c, session);
        told <= 1 && implies(now, told == 1)
    })
}

/// No answer after the deadline makes the transcript complete.
fn missing_words_stay_missing(c: &Change) -> bool {
    c.each(|session| {
        let shown = c.after.state.outcome.as_ref();
        let shown = shown.filter(|outcome| outcome.generation == session.generation);
        implies(
            session.words_late,
            session.finalized != Some(SaveResult::Complete)
                && shown.is_none_or(|outcome| outcome.kind != OutcomeKind::Saved),
        )
    })
}

/// Missing words are never the name for missing audio.
fn results_stay_apart(c: &Change) -> bool {
    let shown = c.after.state.outcome.as_ref();
    shown.is_none_or(|outcome| {
        let words_only = matches!(
            outcome.kind,
            OutcomeKind::WordsMissing | OutcomeKind::NothingTranscribed
        );
        let before = c.before.state.outcome.as_ref();
        let appears = before.is_none_or(|before| before.generation != outcome.generation);
        let session = c.after_of(outcome.generation);
        implies(
            words_only,
            session.is_some_and(|session| {
                !session.expired() && !session.lost_last && implies(appears, session.drained())
            }),
        )
    })
}

/// The last input was lost, a write failed or the drain took too long. Nothing makes up for it.
fn incomplete_stays_incomplete(c: &Change) -> bool {
    c.each(|session| {
        let generation = session.generation;
        let told_complete = |effect: &Effect| {
            matches!(effect, Effect::Finalize { generation: of, complete: true, .. }
                if *of == generation)
        };
        let shown = c.after.state.outcome.as_ref();
        let shown = shown.filter(|outcome| outcome.generation == generation);
        let never = |result, kind| {
            session.finalized != Some(result) && shown.is_none_or(|outcome| outcome.kind != kind)
        };
        implies(
            session.lost_last || session.expired(),
            c.count(told_complete) == 0
                && never(SaveResult::Complete, OutcomeKind::Saved)
                && never(SaveResult::WordsMissing, OutcomeKind::WordsMissing)
                && never(
                    SaveResult::NothingTranscribed,
                    OutcomeKind::NothingTranscribed,
                ),
        )
    })
}

fn finished_session_is_final(c: &Change) -> bool {
    let same_outcome = match (&c.before.state.outcome, &c.after.state.outcome) {
        (Some(before), Some(after)) => before.generation != after.generation || before == after,
        _ => true,
    };
    let left_alone = c.effects.iter().all(|effect| match effect {
        Effect::RecordingStarted { generation, .. }
        | Effect::InputLost { generation, .. }
        | Effect::Drain { generation, .. }
        | Effect::EndCommits { generation }
        | Effect::Finalize { generation, .. }
        | Effect::OpenInput { generation, .. }
        | Effect::Prepare { generation, .. } => c
            .before_of(*generation)
            .is_none_or(|session| !session.ended),
        _ => true,
    });
    same_outcome && left_alone
}

// Switching

fn switch_keeps_its_order(c: &Change) -> bool {
    match (&c.before.state.switch, &c.after.state.switch) {
        (None, Some(after)) => {
            let confirmed = matches!(c.event, Event::Switch { from, .. }
                if *from == c.before.state.generation);
            after.phase == SwitchPhase::Checking && confirmed
        }
        (Some(before), Some(after)) => {
            let same =
                before.id == after.id && before.kind == after.kind && before.title == after.title;
            let order = [
                (SwitchPhase::Checking, SwitchPhase::Finishing),
                (SwitchPhase::Finishing, SwitchPhase::Rechecking),
            ];
            same && (before.phase == after.phase || order.contains(&(before.phase, after.phase)))
        }
        (_, None) => true,
    }
}

fn check_only_while_recording(c: &Change) -> bool {
    let checking = |state: &MeetingState| {
        state
            .switch
            .as_ref()
            .is_some_and(|switch| switch.phase == SwitchPhase::Checking)
    };
    implies(
        checking(&c.after.state),
        c.after.state.phase == Phase::Recording,
    )
}

fn blocked_switch_keeps_recording(c: &Change) -> bool {
    // GapIsNotIncomplete checks that it was the last input.
    let faulted = matches!(c.event,
        Event::InputEnded { generation, .. } | Event::WriteFailed { generation }
            if *generation == c.before.state.generation);
    if c.moved(Phase::Recording, Phase::Stopping).is_none() || c.stops() || faulted {
        return true;
    }
    let checking = c.before.state.switch.as_ref();
    checking.is_some_and(|switch| switch.phase == SwitchPhase::Checking)
        && c.destination_passed()
        && !c.before.input_in_doubt()
}

fn switch_dropped_for_a_reason(c: &Change) -> bool {
    let (Some(switch), None) = (&c.before.state.switch, &c.after.state.switch) else {
        return true;
    };
    if c.stops() || c.new_session().is_some() {
        return true;
    }
    match switch.phase {
        SwitchPhase::Checking => match c.event {
            Event::KeepRecording { switch: kept } => *kept == switch.id,
            Event::DestinationChecked { operation, .. } | Event::Deadline { operation } => {
                Some(*operation) == c.before.destination_check
            }
            _ => c.after.state.phase != Phase::Recording,
        },
        SwitchPhase::Finishing => {
            let incomplete = |session: &SessionSeen| {
                session
                    .finalized
                    .is_some_and(|result| !audio_is_saved(result))
            };
            c.after.newest().is_some_and(incomplete) || c.before.input_in_doubt()
        }
        SwitchPhase::Rechecking => match c.event {
            Event::DestinationChecked {
                operation,
                result: Err(_),
            }
            | Event::Deadline { operation } => Some(*operation) == c.before.destination_check,
            _ => false,
        },
    }
}

fn destination_waits_for_save(c: &Change) -> bool {
    let saved = |previous: &SessionSeen| {
        let result = previous.finalized.filter(|result| audio_is_saved(*result));
        let state = result.map(RowState::Finished);
        let mut rows = c.host.rows.iter();
        rows.any(|row| row.generation == previous.generation && Some(row.state) == state)
    };
    let previous_of = |generation: Generation| {
        let mut earlier = c.after.sessions.iter().rev();
        earlier.find(|other| other.generation < generation)
    };
    let starts_after_save = c.new_session().is_none_or(|session| {
        implies(
            session.switched(),
            previous_of(session.generation).is_some_and(saved),
        )
    });
    // An input of the previous meeting that opened late may still be closing until then.
    let opens_after_close = c.effects.iter().all(|effect| {
        let Effect::OpenInput { generation, .. } = effect else {
            return true;
        };
        implies(
            c.after_of(*generation).is_some_and(SessionSeen::switched),
            previous_of(*generation).is_some_and(|previous| previous.all(InputSeen::resolved)),
        )
    });
    starts_after_save && opens_after_close
}

fn destination_rechecked(c: &Change) -> bool {
    c.new_session().is_none_or(|session| {
        implies(
            session.switched(),
            c.destination_passed()
                && c.before
                    .state
                    .switch
                    .as_ref()
                    .is_some_and(|switch| switch.phase == SwitchPhase::Rechecking),
        )
    })
}

// Rules of the code

/// The limits are written out here, so that changing a constant in the code shows.
fn requests_have_deadlines(c: &Change) -> bool {
    const SETUP: Duration = Duration::from_secs(120);
    const OPEN: Duration = Duration::from_secs(5);
    const CLOSE: Duration = Duration::from_secs(2);
    const DRAIN: Duration = Duration::from_secs(5);
    const SPEECH: Duration = Duration::from_secs(10);
    const SPEECH_AT_SWITCH: Duration = Duration::from_secs(5);
    const SWITCH_CHECK: Duration = Duration::from_secs(2);
    let deadline = |wanted: OperationId, limit| {
        c.count(|effect| {
            matches!(effect, Effect::SetDeadline { operation, after }
                if *operation == wanted && *after == limit)
        }) == 1
    };
    let bounded = c.effects.iter().all(|effect| match effect {
        Effect::CheckInputs { operation, .. } => deadline(*operation, SETUP),
        Effect::OpenInput { operation, .. } => deadline(*operation, OPEN),
        Effect::CloseInput { operation, .. } => deadline(*operation, CLOSE),
        Effect::CheckDestination { operation, .. } => deadline(*operation, SWITCH_CHECK),
        _ => true,
    });
    let set = |wanted: Timer| {
        c.effects.iter().filter_map(move |effect| match effect {
            Effect::SetDeadline { operation, after } => {
                let timer = c.host.timers.iter().find(|(id, _)| id == operation)?;
                (timer.1 == wanted).then_some(*after)
            }
            _ => None,
        })
    };
    let ended = c.moved(Phase::Recording, Phase::Stopping);
    // After a failed write, nothing can take the words.
    let speech = ended
        .filter(|session| !session.write_failed)
        .map(|session| match session.capture_ended {
            Some((_, EndReason::Switched)) => SPEECH_AT_SWITCH,
            _ => SPEECH,
        });
    bounded && set(Timer::Drain).eq(ended.map(|_| DRAIN)) && set(Timer::Speech).eq(speech)
}

fn every_change_is_published(c: &Change) -> bool {
    let mut published = c.effects.iter().filter_map(|effect| match effect {
        Effect::Publish(state) => Some(state),
        _ => None,
    });
    match (published.next(), published.next()) {
        (None, _) => true,
        (Some(state), None) => {
            let same = MeetingState {
                revision: c.before.state.revision,
                ..MeetingState::clone(state)
            };
            state.revision == c.before.state.revision + 1 && same != c.before.state
        }
        _ => false,
    }
}

/// Exactly the message that fits: which input, which destination and why. `messages.rs` works it out.
fn problem_is_explained(c: &Change) -> bool {
    messages::shown(c.after)
}

/// The store and the user get the times at which the recording began and ended, and the store gets
/// the reason.
fn recorded_end_is_true(c: &Change) -> bool {
    let reported = c.effects.iter().all(|effect| match effect {
        Effect::RecordingStarted { at, .. } => *at == c.after.now,
        Effect::Drain {
            generation,
            ended_at,
            reason,
            ..
        }
        | Effect::Finalize {
            generation,
            ended_at,
            reason,
            ..
        } => c
            .after_of(*generation)
            .is_some_and(|session| session.capture_ended == Some((*ended_at, *reason))),
        _ => true,
    });
    let begins = usize::from(c.moved(Phase::Preparing, Phase::Recording).is_some());
    let told = c.count(|effect| matches!(effect, Effect::RecordingStarted { .. }));
    let state = &c.after.state;
    let shown = state.meeting.as_ref().is_none_or(|meeting| {
        let session = c.after.newest();
        session.is_some_and(|session| session.started_at == meeting.started_at)
    });
    reported && begins == told && shown
}

fn panel_follows_meeting(c: &Change) -> bool {
    let mut shown = c.before.panel.clone();
    for effect in c.effects {
        let Effect::Panel(event) = effect else {
            continue;
        };
        shown = match event {
            PanelEvent::MeetingStarted { meeting } if shown.is_none() => Some(meeting.clone()),
            PanelEvent::MeetingSwitched { from, to }
                if shown.as_ref() == Some(from)
                    && c.new_session().is_some_and(SessionSeen::switched) =>
            {
                Some(to.clone())
            }
            PanelEvent::MeetingEnded { meeting } if shown.as_ref() == Some(meeting) => None,
            _ => return false,
        };
    }
    let state = &c.after.state;
    let current = shown.as_deref() == Some(state.generation.to_string().as_str());
    let switched = c.new_session().is_some_and(SessionSeen::switched);
    // Only MeetingSwitched keeps a manual Hide.
    let keeps_hide =
        c.count(|e| matches!(e, Effect::Panel(PanelEvent::MeetingSwitched { .. }))) == 1;
    // Also while an input that may be open hides the message.
    let next_not_started = c
        .after
        .messages
        .iter()
        .any(|message| matches!(message, Problem::NextNotStarted { .. }));
    let needed = state.phase != Phase::Idle
        || state.outcome.is_some()
        || state.switch.is_some()
        || next_not_started;
    shown.is_some() == needed && implies(needed, current) && implies(switched, keeps_hide)
}

fn empty_attempt_leaves_nothing(c: &Change) -> bool {
    let discarded = c.effects.iter().all(|effect| match effect {
        Effect::Discard { session } => c
            .after
            .sessions
            .iter()
            .any(|seen| seen.saved().is_some_and(|s| s.session == *session) && !seen.recorded),
        _ => true,
    });
    let discards = |wanted: SessionId| {
        c.count(|effect| matches!(effect, Effect::Discard { session } if *session == wanted))
    };
    // A setup that turns out to be saved after the attempt ended is removed at once.
    let late = match c.event {
        Event::Prepared {
            operation,
            result: Ok(saved),
        } => {
            let first = |session: &&SessionSeen| {
                session.prepare == Some(*operation) && session.prepared.is_none()
            };
            let ended = c.before.sessions.iter().find(first);
            ended.is_none_or(|session| {
                let over = session.ended || session.stopped;
                discards(saved.session) == usize::from(over)
            })
        }
        _ => true,
    };
    discarded && late && !c.host.removed_recording
}

fn quit_waits_for_save(c: &Change) -> bool {
    if c.after.ready_to_quit == c.before.ready_to_quit {
        return true;
    }
    let overdue = c.after.newest().is_some_and(|session| {
        session.drain_over && (session.expired() || session.words_decided())
    });
    c.after.ready_to_quit == 1
        && c.after.quit
        && !c.after.any_input(InputSeen::in_use)
        && (c.after.state.phase == Phase::Idle || overdue)
}
