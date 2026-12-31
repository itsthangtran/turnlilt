//! What the note window shows: the words of a meeting in order, and the sentence about its state.
//! Pure, so the same input always gives the same rows.

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{HourCycle, LocalTime};
use turnlilt_core::notes::{NoteSummary, Place, Sentence, SessionState};
use turnlilt_core::session::{MeetingState, Outcome, Phase, Problem};
use turnlilt_core::speech::{NEAR_LOSS, SHORT_LOSS};
use turnlilt_core::transcript::{Gap, GapReason, Segment, Source, TranscriptView};
use turnlilt_core::{KeptAudio, UserText};

use crate::controls::Icon;
use crate::meeting_text::{
    NOTHING_KEPT, Speech, WORDS_MISSING, also_lost, audio, audio_lost, clock, ending,
    kept_without_meeting, lost_length, may_be_open, missing, not_recorded, outcome_icon, recording,
    records_nothing, silence, size, waiting,
};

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
    /// As macOS shows it.
    pub fn system() -> Self {
        Self {
            offset: None,
            twelve_hours: rune::system_hour_cycle() == HourCycle::H12,
        }
    }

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

    /// Days since 1970 where the user is.
    fn day(&self, ms: i64) -> i64 {
        (ms + i64::from(self.local(ms).offset) * 1000).div_euclid(86_400_000)
    }

    fn weekday(&self, ms: i64) -> &'static str {
        DAYS[self.day(ms).rem_euclid(7) as usize]
    }

    /// "Mon, 14 Dec", with the year when it is not the current one.
    fn date(&self, ms: i64, now: i64) -> String {
        format!("{}, {}", self.weekday(ms), self.short_date(ms, now))
    }

    /// "14 Dec", with the year when it is not the current one.
    pub fn short_date(&self, ms: i64, now: i64) -> String {
        let at = self.local(ms);
        let date = format!("{} {}", at.day, MONTHS[at.month as usize - 1]);
        if at.year == self.local(now).year {
            date
        } else {
            format!("{date} {}", at.year)
        }
    }

    /// "Mon, 14 Dec 2026", for what is read outside of Turnlilt.
    pub fn whole_date(&self, ms: i64) -> String {
        let at = self.local(ms);
        let month = MONTHS[at.month as usize - 1];
        format!("{}, {} {month} {}", self.weekday(ms), at.day, at.year)
    }

    /// "Today", "Fri" for the six days before it, then "7 Dec".
    pub fn near_date(&self, ms: i64, now: i64) -> String {
        match self.day(now) - self.day(ms) {
            0 => "Today".to_owned(),
            1..=6 => self.weekday(ms).to_owned(),
            _ => self.short_date(ms, now),
        }
    }

    /// How long until the next day begins, for what says "Today".
    pub fn until_midnight(&self, now: i64) -> i64 {
        86_400_000 - (now + i64::from(self.local(now).offset) * 1000).rem_euclid(86_400_000)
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
    /// The words of a stored transcript as sentences. Empty while it records.
    pub sentences: &'a [Sentence],
}

/// Where a sentence of the note begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    /// The recording that it is from, counted from 0.
    pub part: usize,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Stays the same while the words of a row change.
    pub key: String,
    pub content: Content,
    /// The stored sentences that begin in it.
    pub begins: Vec<Spot>,
}

impl Row {
    fn new(key: String, content: Content) -> Self {
        Self {
            key,
            content,
            begins: Vec::new(),
        }
    }
}

/// The row that has the words at `spot`.
pub fn row_at<'a>(rows: &'a [Row], spot: &Spot) -> Option<&'a Row> {
    // Vietnamese that came in between can have joined the sentence to the one before it.
    let near = |it: &&Spot| {
        it.part == spot.part
            && it.place.segment == spot.place.segment
            && it.place.range.start <= spot.place.range.start
    };
    let begins = |row: &'a Row| {
        let last = row
            .begins
            .iter()
            .filter(near)
            .map(|it| it.place.range.start);
        last.max().map(|start| (start, row))
    };
    let nearest = rows
        .iter()
        .filter_map(begins)
        .max_by_key(|(start, _)| *start);
    nearest.map(|(_, row)| row)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// Who speaks from here on, and when, from the start of the recording.
    Speaker {
        source: Source,
        at: Duration,
    },
    Speech {
        /// What the speaker said just before, if the words after it are not settled yet.
        settled: Option<UserText>,
        text: UserText,
        /// Of all of `text`.
        vietnamese: Option<UserText>,
        state: SpeechState,
    },
    Gap(Missing),
    /// All losses together that are too short for a line. Once, below everything.
    Unmarked(Unmarked),
}

/// The losses without a line of their own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unmarked {
    /// For each source, in the order of [`Source::ALL`]. Never added up, like everywhere else.
    pub audio: [Duration; 2],
    /// The same for audio that was recorded and has no text.
    pub words: [Duration; 2],
    /// They took so much of one source that words are probably missing.
    pub warns: bool,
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
    let mut unmarked = Unmarked::default();
    for (index, part) in parts.iter().enumerate() {
        let more = part_rows(index, part, &mut rows);
        // A running meeting has no end yet to state a total at, but a warning cannot wait.
        if part.ended || more.warns {
            for source in 0..2 {
                unmarked.audio[source] += more.audio[source];
                unmarked.words[source] += more.words[source];
            }
            unmarked.warns |= more.warns;
        }
    }
    if unmarked.warns || (unmarked != Unmarked::default() && !rows.is_empty()) {
        rows.push(Row::new("unmarked".to_owned(), Content::Unmarked(unmarked)));
    }
    rows
}

// Which gaps get a line

/// A loss of less than this costs no word. A syllable takes about twice as long, and the voice
/// detector needs 96 ms of speech to call anything speech. Speech goes on across it.
const WORD_NS: i64 = SHORT_LOSS.as_nanos() as i64;
const NEAR_NS: i64 = NEAR_LOSS.as_nanos() as i64;
/// So much without a line in one source is a warning after all, however evenly it is spread. The
/// same limit as for missing words and missing audio.
const TOO_MUCH: Duration = Duration::from_secs(1);

/// A gap with a line of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark<'a> {
    /// The first one of a burst.
    gap: &'a Gap,
    /// How much is missing, without what was heard in between. `None` while it goes on.
    lost_ns: Option<i64>,
    /// Start of the last loss of a burst.
    burst: Option<i64>,
}

/// Decides for a running and for a saved meeting which gaps the reader sees. Returns them in order,
/// and what is missing in all the others. A later gap never takes a line away.
fn marks(gaps: &[Gap]) -> (Vec<Mark<'_>>, Unmarked) {
    let mut marks: Vec<Mark> = Vec::new();
    let mut short: Vec<(&Gap, i64)> = Vec::new();
    for gap in gaps {
        let lost_ns = gap.end.map(|(_, end)| (end - gap.start_ns).max(0));
        let Some(lost) = lost_ns.filter(|lost| *lost < WORD_NS && is_loss(gap.reason)) else {
            marks.push(Mark {
                gap,
                lost_ns,
                burst: None,
            });
            continue;
        };
        let alike = |it: &Gap| (it.source, it.reason) == (gap.source, gap.reason);
        let near = |start| gap.start_ns - start < NEAR_NS;
        let burst = marks
            .iter_mut()
            .rev()
            .find(|it| alike(it.gap) && it.burst.is_some_and(near));
        if let Some(burst) = burst {
            burst.lost_ns = burst.lost_ns.map(|it| it + lost);
            burst.burst = Some(gap.start_ns);
            continue;
        }
        short.push((gap, lost));
        let first_near = short.partition_point(|(it, _)| !near(it.start_ns));
        let together = short[first_near..].iter().filter(|(it, _)| alike(it));
        let lost: i64 = together.map(|(_, lost)| lost).sum();
        if lost >= WORD_NS {
            let recent = short.split_off(first_near);
            let (burst, others): (Vec<_>, Vec<_>) =
                recent.into_iter().partition(|(it, _)| alike(it));
            short.extend(others);
            marks.push(Mark {
                gap: burst[0].0,
                lost_ns: Some(lost),
                burst: Some(gap.start_ns),
            });
        }
    }
    marks.sort_by_key(|it| it.gap.start_ns);
    (marks, unmarked(&short))
}

fn unmarked(short: &[(&Gap, i64)]) -> Unmarked {
    let mut unmarked = Unmarked::default();
    let mut until = [[0; 2]; 2];
    for (gap, length) in short {
        let source = gap.source as usize;
        let (lost, until) = match gap.reason {
            GapReason::AudioLost => (&mut unmarked.audio[source], &mut until[0][source]),
            _ => (&mut unmarked.words[source], &mut until[1][source]),
        };
        // Losses can overlap. The sentence about the whole meeting counts such time once, too.
        let end = gap.start_ns + length;
        *lost += from_start(end - gap.start_ns.max(*until));
        *until = end.max(*until);
    }
    let both = unmarked.audio.iter().zip(&unmarked.words);
    unmarked.warns = both
        .map(|(audio, words)| *audio + *words)
        .any(|it| it >= TOO_MUCH);
    unmarked
}

/// Something is missing in between. The others say what became of an input or of the end, and that
/// matters however short it is.
const fn is_loss(reason: GapReason) -> bool {
    match reason {
        GapReason::AudioLost
        | GapReason::QueueFull
        | GapReason::EngineFailed
        | GapReason::NoEngine => true,
        GapReason::InputLost | GapReason::NotOpened | GapReason::Incomplete => false,
    }
}

/// Whether any words could become text. If not, the window says it once instead of in rows.
fn hears(transcript: &TranscriptView) -> bool {
    let mut gaps = transcript.gaps.iter();
    !transcript.segments.is_empty()
        || transcript.gaps.is_empty()
        || gaps.any(|gap| gap.reason != GapReason::NoEngine)
}

/// Returns what is missing without a line.
fn part_rows(index: usize, part: &Part, rows: &mut Vec<Row>) -> Unmarked {
    if !hears(part.transcript) {
        return Unmarked::default();
    }
    let mut segments = part.transcript.segments.iter().peekable();
    let (marks, unmarked) = marks(&part.transcript.gaps);
    let mut speeches = Speeches::default();
    let is_end = |mark: &&Mark| mark.gap.reason == GapReason::Incomplete;
    for mark in marks.iter().filter(|mark| !is_end(mark)) {
        while let Some(segment) = segments.next_if(|it| it.start_ns < mark.gap.start_ns) {
            speeches.add(index, part, segment, rows);
        }
        rows.push(gap_row(index, part, mark));
        speeches.speaker = None;
        // Lost audio has no frames, so what comes after it seems to follow at once.
        speeches.passages[mark.gap.source as usize] = None;
    }
    for segment in segments {
        speeches.add(index, part, segment, rows);
    }
    if let Some(first) = marks.iter().find(is_end) {
        rows.push(gap_row(index, part, first));
    }
    unmarked
}

/// What one speaker says without a pause, in one row. The speech engine ends a segment after each
/// sentence, and the next one then begins on the same frame. A sentence with Vietnamese has a row of
/// its own, so that its translation is right under it.
#[derive(Clone, Copy)]
struct Passage {
    row: usize,
    start_ns: i64,
    end_frame: u64,
}

/// A longer passage is hard to read, so the next sentence gets a new row.
const LONGEST_PASSAGE_NS: i64 = 15_000_000_000;

#[derive(Default)]
struct Speeches {
    /// Who spoke last.
    speaker: Option<Source>,
    /// The last passage of each source, in the order of [`Source::ALL`].
    passages: [Option<Passage>; 2],
}

/// Words that are shown together: a sentence with its Vietnamese, or everything up to the next one.
struct Piece {
    text: UserText,
    vietnamese: Option<UserText>,
    begins: Vec<Place>,
}

/// What begins in this segment. Words that finish a sentence of an earlier one are with that one.
fn pieces(part: &Part, segment: &Segment) -> Vec<Piece> {
    let whole = |begins| Piece {
        text: segment.text.clone(),
        vietnamese: None,
        begins,
    };
    // They are in the order of the segments, but not every segment has one.
    let is_here = |it: &&Sentence| it.places[0].segment == segment.id;
    let first = part
        .sentences
        .partition_point(|it| (it.start_ns, it.places[0].segment) < (segment.start_ns, segment.id));
    let here = part.sentences[first..].iter().take_while(is_here);
    let begins = |it: &Sentence| it.places[0].clone();
    if part.sentences.is_empty() {
        return vec![whole(Vec::new())];
    }
    let continues = part.sentences[..first]
        .iter()
        .rev()
        .take(20) // a sentence in more parts would take minutes
        .any(|it| it.places[1..].iter().any(|it| it.segment == segment.id));
    if !continues && here.clone().all(|it| it.vietnamese.is_none()) {
        return vec![whole(here.map(begins).collect())];
    }
    let mut pieces: Vec<Piece> = Vec::new();
    for sentence in here {
        match pieces.last_mut() {
            Some(last) if last.vietnamese.is_none() && sentence.vietnamese.is_none() => {
                let text = format!("{} {}", last.text.as_str(), sentence.english.as_str());
                last.text = text.into();
                last.begins.push(begins(sentence));
            }
            _ => pieces.push(Piece {
                text: sentence.english.clone(),
                vietnamese: sentence.vietnamese.clone(),
                begins: vec![begins(sentence)],
            }),
        }
    }
    pieces
}

impl Speeches {
    fn add(&mut self, index: usize, part: &Part, segment: &Segment, rows: &mut Vec<Row>) {
        for (number, piece) in pieces(part, segment).into_iter().enumerate() {
            self.add_piece(index, part, segment, number, piece, rows);
        }
    }

    fn add_piece(
        &mut self,
        index: usize,
        part: &Part,
        segment: &Segment,
        number: usize,
        piece: Piece,
        rows: &mut Vec<Row>,
    ) {
        let state = match (segment.is_final, part.ended) {
            (true, _) => SpeechState::Settled,
            (false, false) => SpeechState::Open,
            (false, true) => SpeechState::Unconfirmed,
        };
        let Piece {
            text: words,
            vietnamese,
            begins,
        } = piece;
        let begins = begins.into_iter().map(|place| Spot { part: index, place });
        // Also when the other side said something in between, so that no sentence is torn apart.
        let passage = &mut self.passages[segment.source as usize];
        if let Some(passage) = passage
            && vietnamese.is_none()
            && passage.end_frame == segment.start_frame
            && segment.start_ns - passage.start_ns < LONGEST_PASSAGE_NS
            && let Content::Speech {
                settled,
                text,
                vietnamese: None,
                state: before @ SpeechState::Settled,
            } = &mut rows[passage.row].content
        {
            passage.end_frame = segment.end_frame;
            if state == SpeechState::Settled {
                *text = format!("{} {}", text.as_str(), words.as_str()).into();
            } else {
                *settled = Some(std::mem::replace(text, words));
                *before = state;
            }
            rows[passage.row].begins.extend(begins);
            return;
        }
        let id = segment.id.0;
        if self.speaker.replace(segment.source) != Some(segment.source) {
            rows.push(Row::new(
                format!("speaker-{index}-{id}"),
                Content::Speaker {
                    source: segment.source,
                    at: from_start(segment.start_ns),
                },
            ));
        }
        *passage = vietnamese.is_none().then_some(Passage {
            row: rows.len(),
            start_ns: segment.start_ns,
            end_frame: segment.end_frame,
        });
        // The first row of a segment has the same key as while the meeting was live.
        let key = match number {
            0 => format!("speech-{index}-{id}"),
            _ => format!("speech-{index}-{id}-{number}"),
        };
        rows.push(Row {
            key,
            content: Content::Speech {
                settled: None,
                text: words,
                vietnamese,
                state,
            },
            begins: begins.collect(),
        });
    }
}

fn gap_row(index: usize, part: &Part, mark: &Mark) -> Row {
    let gap = mark.gap;
    Row::new(
        format!(
            "gap-{index}-{:?}-{:?}-{}",
            gap.source, gap.reason, gap.start_ns
        ),
        Content::Gap(Missing {
            source: gap.source,
            reason: gap.reason,
            at: part.started_at + gap.start_ns / 1_000_000,
            length: mark.lost_ns.map(from_start),
        }),
    )
}

pub const fn speaker(source: Source) -> &'static str {
    match source {
        Source::Microphone => "You",
        Source::SystemAudio => "Others",
    }
}

/// A stop of up to this long is called brief.
const BRIEF: Duration = Duration::from_secs(5);

/// Says what is missing and never guesses: missing words are not called missing audio.
pub fn gap_text(gap: &Missing, clock: &Clock) -> String {
    let at = clock.time(gap.at);
    let is_microphone = gap.source == Source::Microphone;
    let (what, lost) = match gap.reason {
        GapReason::Incomplete => return format!("Transcript incomplete from {at}"),
        GapReason::InputLost => {
            let input = if is_microphone {
                "The microphone"
            } else {
                "System audio"
            };
            // Only an input that records again has an end.
            let back = gap
                .length
                .map(|it| clock.time(gap.at + it.as_millis() as i64));
            let what = match back {
                None => format!("{input} stopped at {at}"),
                Some(back) if back == at && gap.length <= Some(BRIEF) => {
                    format!("{input} stopped briefly at {at}")
                }
                Some(back) if back == at => format!("{input} stopped and returned at {at}"),
                Some(back) => format!("{input} stopped at {at} and returned at {back}"),
            };
            (what, true)
        }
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
        Some(length) if lost => format!("{what} · {} not recorded", lost_length(length)),
        Some(length) => format!("{what} · {}", lost_length(length)),
        None => what,
    }
}

/// "Short gaps aren’t marked above · 2 s of your voice · under 1 s of others".
pub fn unmarked_text(gaps: &Unmarked) -> String {
    let [mine, theirs] = gaps.audio;
    let [my_words, their_words] = gaps.words;
    let mut text = "Short gaps aren’t marked above".to_owned();
    for (lost, of) in [
        (mine, "of your voice"),
        (theirs, "of others"),
        (my_words, "of your voice without text"),
        (their_words, "of others without text"),
    ] {
        if !lost.is_zero() {
            text += &format!(" · {} {of}", lost_length(lost));
        }
    }
    text
}

// Header

#[derive(Clone, PartialEq, Eq)]
pub struct Message {
    pub sign: Icon,
    pub title: String,
    pub detail: Option<String>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Header {
    pub title: String,
    pub sign: Option<Icon>,
    /// "Recording · 12 min", "Not recording right now", "Saving…", "Saved · 42 min" or the date.
    pub line: String,
    /// The line counts minutes. VoiceOver reads it only when asked, or it would speak during the call.
    pub counts: bool,
    pub message: Option<Message>,
    /// Offers Stop Meeting.
    pub stops: bool,
    /// What stands in place of a transcript without words.
    pub empty: String,
}

// Both can name a meeting, so neither prints its words.
impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Message")
            .field("sign", &self.sign)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Header {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Header")
            .field("sign", &self.sign)
            .field("message", &self.message)
            .field("stops", &self.stops)
            .finish_non_exhaustive()
    }
}

/// The meeting that is running. `None` when none is.
pub fn live_header(
    state: &MeetingState,
    speech: Option<Speech>,
    clock: &Clock,
    now: SystemTime,
) -> Option<Header> {
    let meeting = state.meeting.as_ref()?;
    let mut empty = String::new();
    let (sign, line) = match state.phase {
        Phase::Idle => return None,
        Phase::Preparing => (Some(Icon::Busy), "Starting…".to_owned()),
        Phase::Recording => {
            empty = match &speech {
                _ if records_nothing(state) => String::new(),
                None => "The transcript appears here as people speak.".to_owned(),
                Some(speech) if speech.is_warning => String::new(),
                Some(speech) => speech.words.clone(),
            };
            let line = recording(state, now);
            let line = match silence(state, clock, now) {
                Some(silence) => format!("{line} · {silence}"),
                None => line,
            };
            (None, line)
        }
        Phase::Stopping => (Some(Icon::Busy), "Saving…".to_owned()),
    };
    let message = match &state.problem {
        Some(Problem::InputMayBeOpen { source }) => Some(Message {
            sign: Icon::Warning,
            title: may_be_open(*source).to_owned(),
            detail: None,
        }),
        Some(Problem::InputMissing { source }) if state.phase == Phase::Recording => {
            // The line above already says that nothing is being recorded.
            let rest = match source {
                _ if records_nothing(state) => also_lost(state),
                Source::Microphone => Some("Others are still being recorded. Your voice isn’t."),
                Source::SystemAudio => {
                    Some("Your microphone is still being recorded. Others aren’t.")
                }
            };
            Some(Message {
                sign: Icon::Warning,
                title: missing(*source, state).to_owned(),
                detail: rest.map(str::to_owned),
            })
        }
        _ => waiting(state).map(|(_, why)| Message {
            sign: Icon::Busy,
            title: why.to_owned(),
            detail: None,
        }),
    };
    let speech = speech.filter(|it| it.is_warning && state.phase == Phase::Recording);
    let message = match (message, speech) {
        (Some(mut message), Some(speech)) => {
            let detail = message.detail.map_or_else(String::new, |it| it + " ");
            message.detail = Some(detail + &speech.words);
            Some(message)
        }
        (None, Some(speech)) => Some(Message {
            sign: Icon::Warning,
            title: speech.words,
            detail: None,
        }),
        (message, None) => message,
    };
    Some(Header {
        title: meeting.title.as_str().to_owned(),
        sign,
        line,
        message,
        counts: state.phase == Phase::Recording,
        stops: matches!(state.phase, Phase::Preparing | Phase::Recording),
        empty,
    })
}

/// A meeting that just ended, until its saved note is read.
pub fn ended_header(outcome: &Outcome) -> Header {
    Header {
        title: outcome.title.as_str().to_owned(),
        sign: Some(outcome_icon(outcome)),
        line: ending(outcome),
        ..Header::default()
    }
}

/// Whether the store is done with every session of the note. The next launch finishes the others.
pub fn is_finished(note: &NoteSummary) -> bool {
    note.sessions.iter().all(|session| match session.state {
        SessionState::Saved
        | SessionState::WordsMissing
        | SessionState::NothingTranscribed
        | SessionState::Recoverable
        | SessionState::Failed => true,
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

/// When the meeting began, in milliseconds since 1970.
pub fn started(note: &NoteSummary) -> i64 {
    let first = note.sessions.first();
    first.map_or(note.created_at, |it| it.started_at)
}

/// "10:00–10:42".
pub fn times(note: &NoteSummary, clock: &Clock) -> String {
    let from = clock.time(started(note));
    match note.sessions.last().and_then(|it| it.ended_at) {
        Some(ended) => format!("{from}–{}", clock.time(ended)),
        None => from,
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
    let date = clock_.date(started(note), epoch_ms(now));
    let date = format!("{date} · {}", times(note, clock_));
    // Words that are missing always say what became of the audio.
    let more = last.map(|it| {
        let lost = audio_lost(it.audio, &it.missing);
        let lost = lost.filter(|_| it.state != SessionState::WordsMissing);
        let more = not_recorded(&it.missing).into_iter();
        more.chain(lost.map(str::to_owned)).collect::<Vec<_>>()
    });
    let more = more.filter(|it| !it.is_empty()).map(|it| it.join(" "));
    let message = last.and_then(|session| match session.state {
        SessionState::Recoverable => Some(Message {
            sign: Icon::Warning,
            title: format!("Saved up to {}.", clock(from_start(session.saved_ns))),
            detail: Some("The rest of the meeting isn’t in this note.".to_owned()),
        }),
        SessionState::WordsMissing => Some(Message {
            sign: Icon::Warning,
            title: WORDS_MISSING.to_owned(),
            detail: Some(audio(session.audio).to_owned()),
        }),
        SessionState::NothingTranscribed => Some(Message {
            sign: Icon::Warning,
            title: "Nothing from this meeting was kept.".to_owned(),
            detail: Some(NOTHING_KEPT.to_owned()),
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
    let nothing = last.is_some_and(|it| {
        matches!(
            it.state,
            SessionState::Failed | SessionState::NothingTranscribed
        )
    });
    let message = match (message, more.filter(|_| !nothing)) {
        (Some(mut message), Some(missing)) => {
            let detail = message.detail.map_or_else(String::new, |it| it + " ");
            message.detail = Some(detail + &missing);
            Some(message)
        }
        (None, Some(title)) => Some(Message {
            sign: Icon::Warning,
            title,
            detail: None,
        }),
        (message, None) => message,
    };
    let saved = outcome.filter(|_| message.is_none());
    Header {
        title: note.title.as_str().to_owned(),
        sign: saved.map(outcome_icon),
        line: saved.map_or(date, ending),
        message,
        counts: false,
        stops: false,
        empty: if nothing {
            String::new()
        } else {
            "This note has no transcript.".to_owned()
        },
    }
}

/// Recordings that no note knows about. Only tells: nothing here deletes them.
pub fn kept_audio(kept: &[KeptAudio], clock: &Clock, now: SystemTime) -> Option<Message> {
    let title = kept_without_meeting(kept.len())? + ".";
    let newest = kept.iter().filter_map(|it| it.last_written).max();
    let written = newest.map(|at| {
        let at = epoch_ms(at);
        format!("{}, {}", clock.date(at, epoch_ms(now)), clock.time(at))
    });
    let size = size(kept.iter().map(|it| it.bytes).sum());
    let detail = match (kept.len(), written) {
        (1, Some(written)) => format!("Recorded until {written} · {size}."),
        (1, None) => format!("Its date is unknown · {size}."),
        (_, Some(written)) => format!("The newest was recorded until {written} · {size} in all."),
        (_, None) => format!("Their dates are unknown · {size} in all."),
    };
    Some(Message {
        sign: Icon::Warning,
        title,
        detail: Some(detail),
    })
}

#[cfg(test)]
#[path = "note_tests.rs"]
mod tests;
