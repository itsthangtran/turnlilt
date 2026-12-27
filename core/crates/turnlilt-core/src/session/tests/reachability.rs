//! Situations that the generated orders must reach. The names are the claims at the end of
//! `formal/SessionLifecycle.tla`, which say that each never happens.

use std::collections::BTreeMap;

use super::history::{InputSeen, Origin, SessionSeen};
use super::host::Device;
use super::properties::Change;
use crate::session::*;

pub const SITUATIONS: &[&str] = &[
    "NeverStartBlockedBySetup",
    "NeverOpenFailsInTime",
    "NeverOpenFailsLate",
    "NeverLateOpenAfterCancel",
    "NeverStartWaitsForLateOpen",
    "NeverRecordingAfterMeetingSwitch",
    "NeverRecordingAfterFolderSwitch",
    "NeverRecordingAfterResume",
    "NeverRecordingAfterLostInput",
    "NeverRecordingWithFailedInput",
    "NeverRecordingWithUnansweredInput",
    "NeverLateAnswerWhileRecording",
    "NeverPartialDestinationClosed",
    "NeverSavedWithGap",
    "NeverSavedWithInputPossiblyOpen",
    "NeverLateAnswerFreesStart",
    "NeverWaitingStartBlocked",
    "NeverStopWhileWaitingForLateOpen",
    "NeverFaultDuringCheck",
    "NeverRecoverable",
    "NeverCommitSkipsAnInput",
    "NeverOnlyLateCommitIsKept",
    "NeverLateCommitFails",
    "NeverFailedAfterCapture",
    "NeverSavedWithFrames",
    "NeverStopWhileSwitchSaves",
    "NeverStopWhileRechecking",
    "NeverStopWhileDestinationPrepares",
    "NeverPreflightBlocked",
    "NeverPreflightBlockedByOpenInput",
    "NeverRecheckBlocked",
    "NeverSwitchDroppedAfterBadSave",
    "NeverSwitchDroppedForOpenInput",
    "NeverWordsMissing",
    "NeverIncompleteAndWordsMissing",
    "NeverOnlySpeechIsAwaited",
    "NeverRecordingAfterSwitchWithoutWords",
    // Situations of the code that the model leaves out.
    "NeverNothingTranscribed",
    "NeverWordsAfterDrainDeadline",
    "NeverSetupSavedAfterStop",
    "NeverSleepWhileRecording",
    "NeverSleepWhileSwitching",
    "NeverQuitWhileRecording",
    "NeverQuitBeforeSaveFinishes",
    "NeverRepeatedReply",
    "NeverAccessNeeded",
    "NeverSoundAfterSilence",
    "NeverBackAfterAway",
];

fn audio_saved(result: SaveResult) -> bool {
    !matches!(result, SaveResult::Partial | SaveResult::Nothing)
}

pub fn count(c: &Change, reached: &mut BTreeMap<&'static str, u64>) {
    let mut seen = |name: &'static str, happened: bool| {
        if happened {
            debug_assert!(SITUATIONS.contains(&name));
            *reached.entry(name).or_default() += 1;
        }
    };
    let (before, after) = (&c.before.state, &c.after.state);
    let Some(session) = c.after.newest() else {
        return;
    };
    let older = &c.after.sessions[..c.after.sessions.len() - 1];
    let previous_saved = older
        .last()
        .is_some_and(|s| s.finalized.is_some_and(audio_saved));
    let begins = before.phase == Phase::Preparing && after.phase == Phase::Recording;
    let recording = after.phase == Phase::Recording;
    let ends = before.phase != Phase::Idle && after.phase == Phase::Idle;
    let stop = *c.event == Event::Stop;
    let failed = |i: &InputSeen| i.opened == Some(false);
    let unanswered = |i: &InputSeen| i.open_deadline && i.opened.is_none();
    let unconfirmed = |i: &InputSeen| i.close_deadline && !i.closed;
    let really_open = |session: &SessionSeen, late: bool| {
        session.inputs.iter().any(|(source, input)| {
            input.opened.is_none()
                && input.open_deadline == late
                && c.host.devices.get(&(session.generation, *source)) == Some(&Device::Open)
        })
    };
    let waits_for_older = after.phase == Phase::Preparing
        && session.saved().is_some()
        && session.all(|i| i.asked.is_none())
        && older.iter().any(|s| !s.all(InputSeen::resolved));
    let stopped_waiting = stop
        && before.phase == Phase::Preparing
        && session.saved().is_some()
        && session.all(|i| i.asked.is_none())
        && older.iter().any(|s| !s.all(InputSeen::resolved));

    seen("NeverStartBlockedBySetup", ends && session.blocked());
    if let Event::OpenAnswered {
        operation,
        result: Err(_),
    } = c.event
    {
        let answered = |s: &SessionSeen, late: bool| {
            s.inputs.iter().any(|(_, i)| {
                i.asked == Some(*operation) && i.opened.is_none() && i.open_deadline == late
            })
        };
        let any = |late| c.before.sessions.iter().any(|s| answered(s, late));
        seen("NeverOpenFailsInTime", any(false));
        seen("NeverOpenFailsLate", any(true));
    }
    seen(
        "NeverLateOpenAfterCancel",
        after.phase == Phase::Idle
            && session.stopped
            && !session.recorded
            && really_open(session, false),
    );
    seen("NeverStartWaitsForLateOpen", waits_for_older);
    let origin = session.origin;
    let switched_to = |kind| begins && origin == Origin::Switch(kind) && previous_saved;
    seen(
        "NeverRecordingAfterMeetingSwitch",
        switched_to(SwitchKind::Meeting),
    );
    seen(
        "NeverRecordingAfterFolderSwitch",
        switched_to(SwitchKind::Folder),
    );
    seen(
        "NeverRecordingAfterResume",
        begins && matches!(origin, Origin::Resume(_)),
    );
    seen(
        "NeverRecordingAfterLostInput",
        recording && before.phase == Phase::Recording && session.any(|i| i.ended),
    );
    seen(
        "NeverRecordingWithFailedInput",
        recording && session.any(failed),
    );
    seen(
        "NeverRecordingWithUnansweredInput",
        recording && session.any(unanswered),
    );
    seen(
        "NeverLateAnswerWhileRecording",
        recording && really_open(session, true),
    );
    seen(
        "NeverPartialDestinationClosed",
        after.phase == Phase::Idle
            && origin == Origin::Switch(SwitchKind::Meeting)
            && !session.recorded
            && session.any(|i| i.closed)
            && session.any(failed),
    );
    let saved = ends && session.finalized == Some(SaveResult::Complete);
    seen("NeverSavedWithGap", saved && session.any(failed));
    seen(
        "NeverSavedWithInputPossiblyOpen",
        saved && session.any(unconfirmed),
    );
    seen(
        "NeverLateAnswerFreesStart",
        c.before.input_in_doubt() && !c.after.input_in_doubt() && after.phase == Phase::Idle,
    );
    seen(
        "NeverWaitingStartBlocked",
        ends && !session.stopped
            && !session.blocked()
            && session.saved().is_some()
            && session.all(|i| i.asked.is_none())
            && c.after.input_in_doubt(),
    );
    seen("NeverStopWhileWaitingForLateOpen", stopped_waiting);

    let was = before.switch.as_ref().map(|switch| switch.phase);
    let dropped = was.is_some() && after.switch.is_none();
    let same_session = before.generation == after.generation;
    let fault = matches!(
        c.event,
        Event::InputEnded { .. } | Event::WriteFailed { .. }
    );
    let checked = matches!(c.event, Event::DestinationChecked { .. });
    let passed = matches!(c.event, Event::DestinationChecked { result: Ok(()), .. });
    seen(
        "NeverFaultDuringCheck",
        was == Some(SwitchPhase::Checking) && dropped && fault,
    );
    let result = session.finalized.filter(|_| ends);
    seen("NeverRecoverable", result == Some(SaveResult::Partial));
    seen(
        "NeverFailedAfterCapture",
        result == Some(SaveResult::Nothing),
    );
    seen(
        "NeverSavedWithFrames",
        saved && session.all(|i| i.committed > 0),
    );
    seen(
        "NeverStopWhileSwitchSaves",
        stop && was == Some(SwitchPhase::Finishing),
    );
    seen(
        "NeverStopWhileRechecking",
        stop && was == Some(SwitchPhase::Rechecking),
    );
    seen(
        "NeverStopWhileDestinationPrepares",
        stop && before.phase == Phase::Preparing && origin == Origin::Switch(SwitchKind::Meeting),
    );
    let refused = was == Some(SwitchPhase::Checking) && dropped && checked;
    seen("NeverPreflightBlocked", refused && !passed);
    seen(
        "NeverPreflightBlockedByOpenInput",
        refused && passed && c.before.input_in_doubt(),
    );
    seen(
        "NeverRecheckBlocked",
        was == Some(SwitchPhase::Rechecking) && dropped && same_session && checked,
    );
    let finished = was == Some(SwitchPhase::Finishing) && dropped && ends;
    let kept = session.finalized.is_some_and(audio_saved);
    seen("NeverSwitchDroppedAfterBadSave", finished && !kept);
    seen("NeverSwitchDroppedForOpenInput", finished && kept);

    let words_missing = Some(SaveResult::WordsMissing);
    seen("NeverWordsMissing", result == words_missing);
    seen(
        "NeverNothingTranscribed",
        result == Some(SaveResult::NothingTranscribed),
    );
    let previous = older.last().and_then(|s| s.finalized);
    seen(
        "NeverRecordingAfterSwitchWithoutWords",
        begins
            && session.origin == Origin::Switch(SwitchKind::Meeting)
            && previous == words_missing,
    );
    seen(
        "NeverIncompleteAndWordsMissing",
        result == Some(SaveResult::Partial) && !session.speech_ended,
    );
    let needed = |i: &InputSeen| i.access == Some(Access::Needed);
    seen("NeverAccessNeeded", recording && session.any(needed));
    seen(
        "NeverSoundAfterSilence",
        recording && before.silent_since.is_some() && after.silent_since.is_none(),
    );
    let back = |i: &InputSeen| i.usable() && !i.away;
    seen(
        "NeverBackAfterAway",
        recording
            && matches!(c.event, Event::InputAway { cause: None, .. })
            && before.problem.is_some()
            && after.problem.is_none()
            && session.any(back),
    );
    let settled = !session.any(InputSeen::in_use);
    seen(
        "NeverOnlySpeechIsAwaited",
        after.phase == Phase::Stopping
            && session.finalize.is_none()
            && session.drained()
            && settled
            && !session.words_decided(),
    );
    seen(
        "NeverWordsAfterDrainDeadline",
        saved && session.drain_over && session.speech_ended,
    );

    let late_setup = matches!(c.event, Event::Prepared { result: Ok(_), .. });
    let discards = c
        .effects
        .iter()
        .any(|e| matches!(e, Effect::Discard { .. }));
    seen("NeverSetupSavedAfterStop", late_setup && discards);
    let was_recording = before.phase == Phase::Recording;
    seen(
        "NeverSleepWhileRecording",
        *c.event == Event::Sleep && was_recording,
    );
    seen(
        "NeverSleepWhileSwitching",
        *c.event == Event::Sleep
            && matches!(was, Some(SwitchPhase::Finishing | SwitchPhase::Rechecking)),
    );
    seen(
        "NeverQuitWhileRecording",
        *c.event == Event::Quit && was_recording,
    );
    seen(
        "NeverQuitBeforeSaveFinishes",
        c.effects.contains(&Effect::ReadyToQuit) && after.phase == Phase::Stopping,
    );
    let repeated = |s: &SessionSeen| {
        s.inputs.iter().any(|(_, i)| match c.event {
            Event::OpenAnswered { operation, .. } => {
                i.asked == Some(*operation) && i.opened.is_some()
            }
            _ => false,
        })
    };
    seen("NeverRepeatedReply", c.before.sessions.iter().any(repeated));
}
