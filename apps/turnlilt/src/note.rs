//! What the note window shows: the words of a meeting in order, and the sentence about its state.
//! Pure, so the same input always gives the same rows.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::LocalTime;
use turnlilt_core::notes::{NoteSummary, SessionState};
use turnlilt_core::session::{MeetingState, Outcome, Phase, Problem};
use turnlilt_core::transcript::{Gap, GapReason, Segment, Source, TranscriptView};
use turnlilt_core::{KeptAudio, UserText};

use crate::controls::Icon;
use crate::meeting_text::{clock, ending, length, may_be_open, missing, outcome_icon, recording};

// Time of day

/// How the user reads a time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    /// Seconds east of UTC. `None` follows macOS, with its daylight saving rules.
    pub offset: Option<i32>,
    pub twelve_hours: bool,
}

const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

impl Clock {
    fn local(&self, ms: i64) -> LocalTime {
        match self.offset {
            Some(offset) => LocalTime::at_offset(ms, offset),
            None => LocalTime::at(ms),
        }
    }

    /// "10:07" or "10:07 AM".
    pub fn time(&self, ms: i64) -> String {
        let LocalTime { hour, minute, .. } = self.local(ms);
        if !self.twelve_hours {
            return format!("{hour}:{minute:02}");
        }
        let half = if hour < 12 { "AM" } else { "PM" };
        format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1)
    }

    /// "Mon, 14 Dec", with the year when it is not the current one.
    fn date(&self, ms: i64, now: i64) -> String {
        let at = self.local(ms);
        let day = (ms + i64::from(at.offset) * 1000).div_euclid(86_400_000);
        let weekday = DAYS[day.rem_euclid(7) as usize];
        let date = format!("{weekday}, {} {}", at.day, MONTHS[at.month as usize - 1]);
        if at.year == self.local(now).year {
            date
        } else {
            format!("{date} {}", at.year)
        }
    }
}

pub fn epoch_ms(at: SystemTime) -> i64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    since.as_millis().try_into().unwrap_or(i64::MAX)
}

fn from_start(ns: i64) -> Duration {
    Duration::from_nanos(ns.max(0).unsigned_abs())
}

// Rows

/// One recording of the note.
#[derive(Debug, Clone, Copy)]
pub struct Part<'a> {
    /// Milliseconds since 1970.
    pub started_at: i64,
    /// Nothing is added or confirmed any more.
    pub ended: bool,
    pub transcript: &'a TranscriptView,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Stays the same while the words of a row change.
    pub key: String,
    pub content: Content,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// Who speaks from here on, and when, from the start of the recording.
    Speaker {
        source: Source,
        at: Duration,
    },
    Speech {
        text: UserText,
        state: SpeechState,
    },
    Gap(Missing),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechState {
    Settled,
    /// The words may still change.
    Open,
    /// The meeting ended before the words were settled.
    Unconfirmed,
}

/// The meeting has ended, so no open words change any more.
pub fn settle(rows: &mut [Row]) {
    for row in rows {
        if let Content::Speech { state, .. } = &mut row.content
            && *state == SpeechState::Open
        {
            *state = SpeechState::Unconfirmed;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Missing {
    pub source: Source,
    pub reason: GapReason,
    /// Milliseconds since 1970.
    pub at: i64,
    /// `None` while it goes on.
    pub length: Option<Duration>,
}

/// Everything in the order it was said. A note about missing words stands where they are missing.
/// The missing end of a recording is one row after all words, whichever source it is from.
pub fn rows(parts: &[Part]) -> Vec<Row> {
    let mut rows = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        part_rows(index, part, &mut rows);
    }
    rows
}

fn part_rows(index: usize, part: &Part, rows: &mut Vec<Row>) {
    let mut segments = part.transcript.segments.iter().peekable();
    let gaps = part.transcript.gaps.iter();
    let mut speaker = None;
    for gap in gaps.filter(|gap| gap.reason != GapReason::Incomplete) {
        while let Some(segment) = segments.next_if(|it| it.start_ns < gap.start_ns) {
            speech(index, part, segment, &mut speaker, rows);
        }
        rows.push(gap_row(index, part, gap));
        speaker = None;
    }
    for segment in segments {
        speech(index, part, segment, &mut speaker, rows);
    }
    let ends = part.transcript.gaps.iter();
    let ends = ends.filter(|gap| gap.reason == GapReason::Incomplete);
    if let Some(first) = ends.min_by_key(|gap| gap.start_ns) {
        rows.push(gap_row(index, part, first));
    }
}

fn speech(
    index: usize,
    part: &Part,
    segment: &Segment,
    speaker: &mut Option<Source>,
    rows: &mut Vec<Row>,
) {
    let id = segment.id.0;
    if speaker.replace(segment.source) != Some(segment.source) {
        rows.push(Row {
            key: format!("speaker-{index}-{id}"),
            content: Content::Speaker {
                source: segment.source,
                at: from_start(segment.start_ns),
            },
        });
    }
    rows.push(Row {
        key: format!("speech-{index}-{id}"),
        content: Content::Speech {
            text: segment.text.clone(),
            state: match (segment.is_final, part.ended) {
                (true, _) => SpeechState::Settled,
                (false, false) => SpeechState::Open,
                (false, true) => SpeechState::Unconfirmed,
            },
        },
    });
}

fn gap_row(index: usize, part: &Part, gap: &Gap) -> Row {
    Row {
        key: format!(
            "gap-{index}-{:?}-{:?}-{}",
            gap.source, gap.reason, gap.start_ns
        ),
        content: Content::Gap(Missing {
            source: gap.source,
            reason: gap.reason,
            at: part.started_at + gap.start_ns / 1_000_000,
            length: gap.end.map(|(_, end)| from_start(end - gap.start_ns)),
        }),
    }
}

pub const fn speaker(source: Source) -> &'static str {
    match source {
        Source::Microphone => "You",
        Source::SystemAudio => "Others",
    }
}

/// Says what is missing and never guesses: missing words are not called missing audio.
pub fn gap_text(gap: &Missing, clock: &Clock) -> String {
    let at = clock.time(gap.at);
    let is_microphone = gap.source == Source::Microphone;
    let (what, lost) = match gap.reason {
        GapReason::Incomplete => return format!("Transcript incomplete from {at}"),
        GapReason::InputLost if is_microphone => (format!("Microphone disconnected at {at}"), true),
        GapReason::InputLost => (format!("System audio stopped at {at}"), true),
        GapReason::NotOpened if is_microphone => ("The microphone didn’t open".to_owned(), true),
        GapReason::NotOpened => ("System audio didn’t open".to_owned(), true),
        GapReason::AudioLost if is_microphone => {
            (format!("Some of your audio was lost at {at}"), true)
        }
        GapReason::AudioLost => (format!("Some audio of others was lost at {at}"), true),
        GapReason::QueueFull | GapReason::EngineFailed | GapReason::NoEngine if is_microphone => {
            (format!("No text for you from {at}"), false)
        }
        GapReason::QueueFull | GapReason::EngineFailed | GapReason::NoEngine => {
            (format!("No text for others from {at}"), false)
        }
    };
    match gap.length {
        Some(length) if lost => format!("{what} · {} not recorded", short_length(length)),
        Some(length) => format!("{what} · {}", short_length(length)),
        None => what,
    }
}

/// "12 s" under a minute. A gap is never shown as nothing.
fn short_length(gap: Duration) -> String {
    match gap.as_secs() {
        0 => "under 1 s".to_owned(),
        seconds @ 1..60 => format!("{seconds} s"),
        _ => length(gap),
    }
}

// Header

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub sign: Icon,
    pub title: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Header {
    pub title: String,
    pub sign: Option<Icon>,
    /// "Recording · 12 min", "Saving…", "Saved · 42 min" or the date.
    pub line: String,
    pub message: Option<Message>,
    /// Offers Stop Meeting.
    pub stops: bool,
    /// What stands in place of a transcript without words.
    pub empty: &'static str,
}

/// The meeting that is running. `None` when none is.
pub fn live_header(state: &MeetingState, now: SystemTime) -> Option<Header> {
    let meeting = state.meeting.as_ref()?;
    let (sign, line, empty) = match state.phase {
        Phase::Idle => return None,
        Phase::Preparing => (Some(Icon::Busy), "Starting…".to_owned(), ""),
        Phase::Recording => (
            None,
            recording(state, now),
            "The transcript appears here as people speak.",
        ),
        Phase::Stopping => (Some(Icon::Busy), "Saving…".to_owned(), ""),
    };
    let message = match &state.problem {
        Some(Problem::InputMayBeOpen { source }) => Some(Message {
            sign: Icon::Warning,
            title: may_be_open(*source).to_owned(),
            detail: None,
        }),
        Some(Problem::InputMissing { source }) if state.phase == Phase::Recording => {
            let rest = match source {
                Source::Microphone => "Others are still being recorded. Your voice isn’t.",
                Source::SystemAudio => "Your microphone is still being recorded. Others aren’t.",
            };
            Some(Message {
                sign: Icon::Warning,
                title: missing(*source, state).to_owned(),
                detail: Some(rest.to_owned()),
            })
        }
        _ => None,
    };
    Some(Header {
        title: meeting.title.as_str().to_owned(),
        sign,
        line,
        message,
        stops: matches!(state.phase, Phase::Preparing | Phase::Recording),
        empty,
    })
}

/// A meeting that just ended, until its saved note is read.
pub fn ended_header(outcome: &Outcome) -> Header {
    Header {
        title: outcome.title.as_str().to_owned(),
        sign: Some(outcome_icon(outcome.kind)),
        line: ending(outcome),
        ..Header::default()
    }
}

/// Whether the store is done with every session of the note. The next launch finishes the others.
pub fn is_finished(note: &NoteSummary) -> bool {
    note.sessions.iter().all(|session| match session.state {
        SessionState::Saved | SessionState::Recoverable | SessionState::Failed => true,
        SessionState::Preparing | SessionState::Recording | SessionState::Stopping => false,
    })
}

pub fn unfinished() -> Message {
    Message {
        sign: Icon::Warning,
        title: "The end of this meeting may not be saved.".to_owned(),
        detail: Some("Turnlilt checks this note the next time it opens.".to_owned()),
    }
}

/// A saved note. `outcome` is present only right after its meeting ended.
pub fn stored_header(
    note: &NoteSummary,
    outcome: Option<&Outcome>,
    clock_: &Clock,
    now: SystemTime,
) -> Header {
    let last = note.sessions.last();
    let started = note
        .sessions
        .first()
        .map_or(note.created_at, |it| it.started_at);
    let mut date = format!(
        "{} · {}",
        clock_.date(started, epoch_ms(now)),
        clock_.time(started)
    );
    if let Some(ended) = last.and_then(|it| it.ended_at) {
        date = format!("{date}–{}", clock_.time(ended));
    }
    let message = last.and_then(|session| match session.state {
        SessionState::Recoverable => Some(Message {
            sign: Icon::Warning,
            title: format!("Saved up to {}.", clock(from_start(session.saved_ns))),
            detail: Some("The rest of the meeting isn’t in this note.".to_owned()),
        }),
        SessionState::Failed => Some(Message {
            sign: Icon::Error,
            title: "This meeting couldn’t be saved.".to_owned(),
            detail: None,
        }),
        SessionState::Preparing | SessionState::Recording | SessionState::Stopping => {
            Some(unfinished())
        }
        SessionState::Saved => None,
    });
    let saved = outcome.filter(|_| message.is_none());
    let failed = last.is_some_and(|it| it.state == SessionState::Failed);
    Header {
        title: note.title.as_str().to_owned(),
        sign: saved.map(|it| outcome_icon(it.kind)),
        line: saved.map_or(date, ending),
        message,
        stops: false,
        empty: if failed {
            ""
        } else {
            "This note has no transcript."
        },
    }
}

/// Recordings that no note knows about. Only tells: nothing here deletes them.
pub fn kept_audio(kept: &[KeptAudio], clock: &Clock, now: SystemTime) -> Option<Message> {
    let newest = kept.iter().filter_map(|it| it.last_written).max();
    let written = newest.map(|at| {
        let at = epoch_ms(at);
        format!("{}, {}", clock.date(at, epoch_ms(now)), clock.time(at))
    });
    let size = size(kept.iter().map(|it| it.bytes).sum());
    let (title, facts) = match (kept.len(), written) {
        (0, _) => return None,
        (1, Some(written)) => (
            "Audio was kept without its note.".to_owned(),
            format!("Recorded until {written} · {size}."),
        ),
        (1, None) => (
            "Audio was kept without its note.".to_owned(),
            format!("Its date is unknown · {size}."),
        ),
        (count, written) => (
            format!("Audio of {count} recordings was kept without their notes."),
            match written {
                Some(written) => {
                    format!("The newest was recorded until {written} · {size} in all.")
                }
                None => format!("Their dates are unknown · {size} in all."),
            },
        ),
    };
    Some(Message {
        sign: Icon::Warning,
        title,
        detail: Some(format!("{facts} It’s still on this Mac.")),
    })
}

/// As Finder counts: 1 MB is a million bytes.
fn size(bytes: u64) -> String {
    match bytes / 1_000_000 {
        0 => "under 1 MB".to_owned(),
        megabytes @ 1..1000 => format!("{megabytes} MB"),
        megabytes => format!("{}.{} GB", megabytes / 1000, megabytes % 1000 / 100),
    }
}

#[cfg(test)]
#[path = "note_tests.rs"]
mod tests;
