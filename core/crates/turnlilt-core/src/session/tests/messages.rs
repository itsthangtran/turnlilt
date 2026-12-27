//! What the user must be told after each event, worked out from the history alone.

use super::history::{History, InputSeen, SessionSeen};
use crate::session::*;

/// The messages that fit this event. More than one only when several inputs are to blame. Empty
/// when nothing is left to say.
pub fn after(before: &History, after: &History, event: &Event) -> Vec<Problem> {
    let new_session = after.sessions.len() > before.sessions.len();
    let requested = before.state.switch.is_none() && after.state.switch.is_some();
    // Only what the user saw. An input that may be open hides every message.
    let acknowledged = matches!(event, Event::Acknowledge { revision }
        if before.problem_since <= *revision)
        && !before.input_in_doubt();
    if new_session || requested || acknowledged {
        return Vec::new();
    }
    if (before.state.phase, after.state.phase) == (Phase::Preparing, Phase::Idle)
        && let (Some(was), Some(session)) = (before.newest(), after.newest())
        && !session.stopped
    {
        let title = session.setup.title.clone();
        let message = |blocker| {
            if session.switched() {
                let title = title.clone();
                Problem::NextNotStarted { title, blocker }
            } else {
                Problem::NotStarted { blocker }
            }
        };
        let blockers = attempt_blockers(was, session, after, event);
        return blockers.into_iter().map(message).collect();
    }
    let stops = matches!(event, Event::Stop | Event::Sleep | Event::Quit);
    let kept = matches!(event, Event::KeepRecording { .. });
    if let (Some(switch), None) = (&before.state.switch, &after.state.switch)
        && !stops
        && !kept
    {
        let title = &switch.title;
        let blocked = |blocker| {
            let title = title.clone();
            Problem::SwitchBlocked { title, blocker }
        };
        let not_started = |blocker| {
            let title = title.clone();
            Problem::NextNotStarted { title, blocker }
        };
        let answered = match event {
            Event::DestinationChecked { operation, result }
                if Some(*operation) == before.destination_check =>
            {
                Some(result.err().map_or_else(|| in_doubt(before), |b| vec![b]))
            }
            Event::Deadline { operation } if Some(*operation) == before.destination_check => {
                Some(vec![Blocker::CheckTimedOut])
            }
            _ => None,
        };
        return match (switch.phase, answered) {
            (SwitchPhase::Checking, Some(blockers)) => blockers.into_iter().map(blocked).collect(),
            (SwitchPhase::Rechecking, Some(blockers)) => {
                blockers.into_iter().map(not_started).collect()
            }
            (SwitchPhase::Finishing, _) if after.input_in_doubt() => {
                in_doubt(after).into_iter().map(not_started).collect()
            }
            _ => vec![not_started(Blocker::PreviousNotSaved)],
        };
    }
    // The meeting that a refused switch said still records ended without the user.
    let ended = (before.state.phase, after.state.phase) == (Phase::Recording, Phase::Stopping)
        && !matches!(event, Event::Stop | Event::Quit);
    let still_true = |message: &Problem| match message {
        Problem::SwitchBlocked { title, blocker } if ended => Problem::NextNotStarted {
            title: title.clone(),
            blocker: *blocker,
        },
        message => message.clone(),
    };
    before.messages.iter().map(still_true).collect()
}

/// Why this attempt ended without recording.
fn attempt_blockers(
    was: &SessionSeen,
    session: &SessionSeen,
    after: &History,
    event: &Event,
) -> Vec<Blocker> {
    match event {
        Event::InputsChecked {
            operation,
            result: Err(blocker),
        } if was.check == Some(*operation) && was.checked.is_none() => return vec![*blocker],
        Event::Prepared {
            operation,
            result: Err(blocker),
        } if was.prepare == Some(*operation) => return vec![*blocker],
        _ => {}
    }
    if session.setup_deadline && !was.setup_deadline {
        return vec![if session.checked.is_some() {
            Blocker::SetupNotSaved
        } else {
            Blocker::CheckTimedOut
        }];
    }
    if session.all(|input| input.asked.is_none()) {
        return in_doubt(after);
    }
    let gone =
        |input: &InputSeen| input.opened == Some(false) || input.open_deadline || input.ended;
    let gone = session.inputs.iter().filter(|(_, input)| gone(input));
    gone.map(|(source, _)| Blocker::DidNotOpen { source: *source })
        .collect()
}

fn in_doubt(history: &History) -> Vec<Blocker> {
    let sources = doubtful(history);
    sources
        .map(|source| Blocker::InputMayBeOpen { source })
        .collect()
}

fn doubtful(history: &History) -> impl Iterator<Item = Source> {
    let inputs = history.sessions.iter().flat_map(|session| &session.inputs);
    inputs
        .filter(|(_, input)| input.in_doubt())
        .map(|(source, _)| *source)
}

/// Whether the state shows the message that matters most: an input that may be open, then a
/// refused switch, then a missing input.
pub fn shown(history: &History) -> bool {
    let shown = history.state.problem.as_ref();
    if history.input_in_doubt() {
        let mut open = doubtful(history).map(|source| Problem::InputMayBeOpen { source });
        return open.any(|problem| shown == Some(&problem));
    }
    let recording = history.state.phase == Phase::Recording;
    let refused = |message: &Problem| matches!(message, Problem::SwitchBlocked { .. });
    // A refused switch says that the meeting still records.
    if history.messages.iter().any(|m| recording || !refused(m)) {
        return shown.is_some_and(|shown| history.messages.contains(shown));
    }
    let missing = history.newest().filter(|_| recording).and_then(|session| {
        let mut inputs = session.inputs.iter();
        inputs.find(|(_, input)| !input.usable() || input.away)
    });
    match missing {
        Some((source, _)) => shown == Some(&Problem::InputMissing { source: *source }),
        None => shown.is_none(),
    }
}
