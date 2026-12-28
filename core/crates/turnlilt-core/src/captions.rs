//! Which line of the call the captions show, with its translation, and for how long.
//!
//! A line is a sentence. The speech engine closes a segment only at a pause, which can take many
//! seconds, so a sentence counts as finished before that, once more words follow it. A full stop
//! alone means nothing, because the engine ends every text with one. The final text of the segment
//! settles the rest and can correct what came before.
//!
//! [`Captions`] has no clock and does no I/O. The client gives it the transcript, what the
//! translator says and the time, and shows what [`Captions::view`] answers. English and Vietnamese
//! in one view always belong to the same line.

mod sentences;

use std::time::{Duration, Instant};
use std::{fmt, mem};

use crate::UserText;
use crate::caption::{CONTEXT_LINES, LineId, TranslationEvent, TranslationRequest};
use crate::session::{Generation, Source};
use crate::transcript::{Segment, SegmentId, TranscriptView};
use sentences::{after, split, words};

/// How long a translated line stays while the next one has no translation yet.
pub const HOLD: Duration = Duration::from_millis(2500);
/// How long a translated line stays at least when the next translation is already there.
pub const READ: Duration = Duration::from_millis(1200);
/// More finished lines than this never wait for the reader. The oldest ones are left out.
pub const WAITING: usize = 2;
/// Captions leave this long after their last change.
pub const CLEAR: Duration = Duration::from_secs(5);
/// How long the client says that there is no translation. Once for each meeting.
pub const NOTICE: Duration = Duration::from_secs(10);
/// Older lines are forgotten. More than can wait, show and be spoken at one time.
const KEPT: usize = 12;

/// One line of the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caption {
    pub english: UserText,
    pub vietnamese: Vietnamese,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vietnamese {
    /// The user does not want it, or this line gets none.
    None,
    /// It may still come, so its place can stay free.
    Awaited,
    Text(UserText),
}

/// What to show now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CaptionView {
    pub caption: Option<Caption>,
    /// Say that captions go on in English only.
    pub says_unavailable: bool,
    /// The translator is not loaded yet, which can take a minute.
    pub prepares: bool,
    /// Someone in the call has spoken in this meeting.
    pub begun: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Translation {
    /// The line is not finished, or nobody asked yet.
    Open,
    Asked,
    Done {
        text: UserText,
        at: Instant,
    },
    /// None will come.
    Missing,
}

/// Which line: its segment and its number there.
type Key = (SegmentId, u32);

#[derive(Debug)]
struct Line {
    key: Key,
    text: UserText,
    /// The finished lines before it, from both sides. `None` until it is finished itself.
    context: Option<Vec<(Source, UserText)>>,
    began: Instant,
    /// The line before was still on the screen when this one began, so it may stay for a while.
    follows: bool,
    translation: Translation,
    /// When its translation came on the screen.
    read_since: Option<Instant>,
}

impl Line {
    const fn is_finished(&self) -> bool {
        self.context.is_some()
    }

    /// When its translation came.
    const fn translated(&self) -> Option<Instant> {
        match self.translation {
            Translation::Done { at, .. } => Some(at),
            _ => None,
        }
    }
}

/// How far a segment was read. Its finished lines are the first ones of its text.
struct Reading {
    segment: SegmentId,
    revision: u32,
    is_final: bool,
    /// The words of the finished lines.
    finished: Vec<String>,
    /// The number of the next line.
    next: u32,
}

/// Without the words of the call, so that no log or panic can hold them.
impl fmt::Debug for Reading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reading")
            .field("segment", &self.segment)
            .field("revision", &self.revision)
            .field("is_final", &self.is_final)
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}

/// What the view showed last, to notice a change.
type Seen = (Key, UserText, Option<UserText>);

#[derive(Debug, Default)]
enum Notice {
    #[default]
    NotNeeded,
    /// Nobody could see it yet.
    Due,
    Since(Instant),
    Over,
}

#[derive(Debug, Default)]
pub struct Captions {
    /// The meeting that the lines are from. `None` before the first one.
    generation: Option<Generation>,
    /// The newest lines of the call, oldest first. Only the last one can be unfinished.
    lines: Vec<Line>,
    /// The newest two segments of the call, oldest first.
    readings: Vec<Reading>,
    /// The line that the translator works on. It gets one at a time.
    asked: Option<Key>,
    wants_vietnamese: bool,
    /// The translator said that it cannot work.
    unavailable: bool,
    /// It was asked to load and has not answered.
    prepares: bool,
    notice: Notice,
    seen: Option<Seen>,
    changed: Option<Instant>,
    /// Only the setting changed since the last view. That brings no caption back.
    setting_changed: bool,
}

impl Captions {
    /// Whether the user wants the translation.
    pub fn set_vietnamese(&mut self, wanted: bool) {
        if self.wants_vietnamese == wanted {
            return;
        }
        self.setting_changed = true;
        self.wants_vietnamese = wanted;
        if !wanted {
            // The client releases the translator, so no answer comes.
            self.asked = None;
            for line in &mut self.lines {
                if line.translation == Translation::Asked {
                    line.translation = Translation::Open;
                }
            }
        }
    }

    /// Takes the newest transcript. Ask for [`Self::next_request`] afterwards.
    pub fn follow(
        &mut self,
        generation: Generation,
        transcript: Option<&TranscriptView>,
        now: Instant,
    ) {
        if self.generation != Some(generation) {
            let (wants_vietnamese, unavailable, prepares) =
                (self.wants_vietnamese, self.unavailable, self.prepares);
            *self = Self {
                generation: Some(generation),
                wants_vietnamese,
                unavailable,
                prepares,
                notice: if unavailable {
                    Notice::Due
                } else {
                    Notice::NotNeeded
                },
                ..Self::default()
            };
        }
        let Some(TranscriptView { segments, .. }) = transcript else {
            // Nothing records, so nothing is left to show or to translate.
            self.lines.clear();
            self.readings.clear();
            self.asked = None;
            return;
        };
        let mut of_call = (segments.iter().enumerate().rev())
            .filter(|(_, segment)| segment.source == Source::SystemAudio);
        let (newest, before) = (of_call.next(), of_call.next());
        // The engine can take an unfinished segment back.
        let is_left = |id| [newest, before].iter().flatten().any(|it| it.1.id == id);
        self.readings.retain(|it| is_left(it.segment));
        self.lines
            .retain(|line| line.is_finished() || is_left(line.key.0));
        let on_screen = self.is_on_screen(now);
        for (index, segment) in before.into_iter().chain(newest) {
            self.read(segment, &segments[..index], on_screen, now);
        }
        let old = self.lines.len().saturating_sub(KEPT);
        self.lines.drain(..old);
    }

    /// Takes the text of a segment of the call. `earlier` is what both sides said before it.
    fn read(&mut self, segment: &Segment, earlier: &[Segment], on_screen: bool, now: Instant) {
        let known = (self.readings.iter()).position(|it| it.segment == segment.id);
        let mut reading = match known {
            Some(index) => self.readings.remove(index),
            None => Reading {
                segment: segment.id,
                revision: 0,
                is_final: false,
                finished: Vec::new(),
                next: 0,
            },
        };
        if reading.revision != segment.revision || reading.is_final != segment.is_final {
            reading.revision = segment.revision;
            reading.is_final = segment.is_final;
            // Its lines are together: a segment opens after the one before it has closed.
            let of_segment = |line: &Line| line.key.0 == segment.id;
            let start = self.lines.iter().position(of_segment);
            let start = start.unwrap_or(self.lines.len());
            let count = self.lines[start..].iter().take_while(|it| of_segment(it));
            let end = start + count.count();
            let later = self.lines.split_off(end);
            let mut old = self.lines.split_off(start);
            let mut new = Fresh {
                reading: &mut reading,
                before: context_before(earlier),
                on_screen,
                now,
            };
            if segment.is_final {
                new.settle(segment.text.as_str(), &mut old);
            } else {
                new.go_on(segment.text.as_str(), &mut old);
            }
            self.lines.extend(old);
            self.lines.extend(later);
        }
        self.readings.push(reading);
    }

    /// The line to translate now, if there is one. The next one comes after the answer to it.
    pub fn next_request(&mut self) -> Option<TranslationRequest> {
        let generation = self.generation?;
        if !self.wants_vietnamese || self.asked.is_some() {
            return None;
        }
        // A line that the reader has passed does not come back.
        let passed = (self.lines.iter()).rposition(|line| line.read_since.is_some());
        let lines = &mut self.lines[passed.map_or(0, |index| index + 1)..];
        let waits = |line: &Line| line.is_finished() && line.translation == Translation::Open;
        let mut waiting = lines.iter().filter(|line| waits(line)).count();
        for line in lines.iter_mut().filter(|line| waits(line)) {
            if waiting > WAITING {
                line.translation = Translation::Missing;
                waiting -= 1;
                continue;
            }
            line.translation = Translation::Asked;
            self.asked = Some(line.key);
            return Some(TranslationRequest {
                line: LineId {
                    generation,
                    source: Source::SystemAudio,
                    segment: line.key.0,
                    sentence: line.key.1,
                },
                text: line.text.clone(),
                context: line.context.clone().unwrap_or_default(),
            });
        }
        None
    }

    /// Takes what the translator says. An answer for a line that is gone changes nothing. Ask for
    /// [`Self::next_request`] afterwards.
    pub fn hear(&mut self, event: TranslationEvent, now: Instant) {
        let (id, translation) = match event {
            TranslationEvent::Ready => {
                self.unavailable = false;
                self.prepares = false;
                if matches!(self.notice, Notice::Due) {
                    self.notice = Notice::NotNeeded;
                }
                return;
            }
            TranslationEvent::Unavailable(_) => return self.set_unavailable(),
            // Not shown yet: the line waits for its end.
            TranslationEvent::Partial { .. } => return,
            TranslationEvent::Translated { line, text } if text.as_str().trim().is_empty() => {
                (line, Translation::Missing)
            }
            TranslationEvent::Translated { line, text } => {
                (line, Translation::Done { text, at: now })
            }
            TranslationEvent::Skipped { line } | TranslationEvent::Failed { line } => {
                (line, Translation::Missing)
            }
        };
        if self.generation != Some(id.generation) || id.source != Source::SystemAudio {
            return;
        }
        let key = (id.segment, id.sentence);
        if self.asked == Some(key) {
            self.asked = None;
        }
        if let Some(line) = self.lines.iter_mut().find(|line| line.key == key)
            && line.translation == Translation::Asked
        {
            line.translation = translation;
        }
    }

    /// The translator was asked to load. It answers whether it can work, so what it said before no
    /// longer counts.
    pub fn set_preparing(&mut self) {
        self.prepares = true;
        self.unavailable = false;
        if matches!(self.notice, Notice::Due) {
            self.notice = Notice::NotNeeded;
        }
    }

    /// There is no translator, or it stopped working.
    pub fn set_unavailable(&mut self) {
        self.unavailable = true;
        self.prepares = false;
        if matches!(self.notice, Notice::NotNeeded) {
            self.notice = Notice::Due;
        }
    }

    /// What to show, and when to ask again if nothing else happens. `visible` tells whether the
    /// user can see it: a notice that nobody saw is not over.
    pub fn view(&mut self, visible: bool, now: Instant) -> (CaptionView, Option<Instant>) {
        let (caption, change) = self.caption(now);
        let (says_unavailable, notice_ends) = self.notice(visible, now);
        let view = CaptionView {
            caption,
            says_unavailable,
            prepares: self.prepares && self.wants_vietnamese,
            begun: self.changed.is_some(),
        };
        (view, change.into_iter().chain(notice_ends).min())
    }

    fn caption(&mut self, now: Instant) -> (Option<Caption>, Option<Instant>) {
        let on_screen = self.is_on_screen(now);
        let only_setting = mem::take(&mut self.setting_changed);
        let Some((index, held_until)) = self.pick(now) else {
            self.seen = None;
            return (None, None);
        };
        let line = &mut self.lines[index];
        let vietnamese = match &line.translation {
            _ if !self.wants_vietnamese => Vietnamese::None,
            Translation::Done { text, .. } => Vietnamese::Text(text.clone()),
            Translation::Missing => Vietnamese::None,
            Translation::Open | Translation::Asked if self.unavailable => Vietnamese::None,
            Translation::Open | Translation::Asked => Vietnamese::Awaited,
        };
        let translated = match &vietnamese {
            Vietnamese::Text(text) => Some(text.clone()),
            Vietnamese::None | Vietnamese::Awaited => None,
        };
        if translated.is_some() {
            line.read_since.get_or_insert(now);
        }
        let caption = Caption {
            english: line.text.clone(),
            vietnamese,
        };
        let seen = Some((line.key, line.text.clone(), translated));
        if seen != self.seen {
            let stays_away = only_setting && self.seen.is_some() && !on_screen;
            if !stays_away {
                self.changed = Some(now);
            }
            self.seen = seen;
        }
        if held_until.is_some() {
            return (Some(caption), held_until);
        }
        let clears = self.changed.map(|changed| changed + CLEAR);
        match clears.filter(|clears| now < *clears) {
            Some(clears) => (Some(caption), Some(clears)),
            None => (None, None),
        }
    }

    /// The line that shows, and until when it is held against a newer one.
    fn pick(&self, now: Instant) -> Option<(usize, Option<Instant>)> {
        let last = self.lines.len().checked_sub(1)?;
        if !self.wants_vietnamese {
            return Some((last, None));
        }
        let reads = (self.lines.iter()).rposition(|line| line.read_since.is_some());
        let held =
            |index: usize, until| (index < last && now < until).then_some((index, Some(until)));
        // The next translation waits until this one could be read.
        if let Some(index) = reads
            && let Some(since) = self.lines[index].read_since
            && let Some(held) = held(index, since + READ)
        {
            return Some(held);
        }
        let unread = reads.map_or(0, |index| index + 1);
        let held = (unread..=last).chain(reads).find_map(|index| {
            if index == last {
                return self.lines[last].translated().map(|_| (last, None));
            }
            let (at, newer) = (self.lines[index].translated()?, &self.lines[index + 1]);
            // Later than that, going back to the older line would confuse.
            let is_late = !newer.follows || at >= newer.began + HOLD;
            held(index, newer.began.max(at) + HOLD).filter(|_| !is_late)
        });
        held.or(Some((last, None)))
    }

    /// Whether the caption that showed last has not left yet.
    fn is_on_screen(&self, now: Instant) -> bool {
        self.seen.is_some() && self.changed.is_some_and(|changed| now < changed + CLEAR)
    }

    fn notice(&mut self, visible: bool, now: Instant) -> (bool, Option<Instant>) {
        if !self.wants_vietnamese {
            return (false, None);
        }
        if visible && matches!(self.notice, Notice::Due) {
            self.notice = Notice::Since(now);
        }
        match self.notice {
            Notice::Since(since) if self.unavailable && now < since + NOTICE => {
                (true, Some(since + NOTICE))
            }
            Notice::Since(_) => {
                self.notice = Notice::Over;
                (false, None)
            }
            Notice::NotNeeded | Notice::Due | Notice::Over => (false, None),
        }
    }
}

/// The lines of one segment, while a new text of it is taken.
struct Fresh<'a> {
    reading: &'a mut Reading,
    before: Vec<(Source, UserText)>,
    on_screen: bool,
    now: Instant,
}

impl Fresh<'_> {
    /// More words of an unfinished segment. Its finished lines stay as they are until the final text.
    fn go_on(&mut self, text: &str, lines: &mut Vec<Line>) {
        let mut open = lines.pop_if(|line| !line.is_finished());
        let mut pieces = split(after(text, &self.reading.finished));
        let rest = pieces.pop(); // no words follow it yet
        for piece in pieces {
            self.reading.finished.extend(words(piece));
            let line = open.take().unwrap_or_else(|| self.begin());
            self.finish(line, piece, lines);
        }
        if let Some(rest) = rest {
            let mut line = open.unwrap_or_else(|| self.begin());
            line.text = rest.into();
            lines.push(line);
        }
    }

    /// The final text. A finished line whose words stayed keeps its translation.
    fn settle(&mut self, text: &str, lines: &mut Vec<Line>) {
        let mut open = lines.pop_if(|line| !line.is_finished());
        let mut old = mem::take(lines).into_iter();
        let mut pieces = split(text).into_iter().peekable();
        while let Some(piece) = pieces.next() {
            let spoken = words(piece);
            let is_last = pieces.peek().is_none();
            // Lines before the one that is found have other words now, so they are gone.
            let known = old.as_slice().iter().enumerate().find_map(|(index, line)| {
                let known = words(line.text.as_str());
                // The segment can end inside of a sentence that was already whole.
                let is_same = known == spoken || is_last && known.starts_with(&spoken);
                is_same.then_some((index, known.len() == spoken.len()))
            });
            if let Some((index, has_all)) = known
                && let Some(mut line) = old.nth(index)
            {
                if has_all {
                    line.text = piece.into();
                }
                lines.push(line);
            } else {
                let line = open.take().unwrap_or_else(|| self.begin());
                self.finish(line, piece, lines);
            }
        }
    }

    fn begin(&mut self) -> Line {
        let number = self.reading.next;
        self.reading.next += 1;
        Line {
            key: (self.reading.segment, number),
            text: UserText::default(),
            context: None,
            began: self.now,
            follows: number > 0 || self.on_screen,
            translation: Translation::Open,
            read_since: None,
        }
    }

    fn finish(&self, mut line: Line, text: &str, lines: &mut Vec<Line>) {
        let of_call = |line: &Line| (Source::SystemAudio, line.text.clone());
        let context = self.before.iter().cloned().chain(lines.iter().map(of_call));
        let skipped = (self.before.len() + lines.len()).saturating_sub(CONTEXT_LINES);
        line.context = Some(context.skip(skipped).collect());
        line.text = text.into();
        lines.push(line);
    }
}

/// The last finished lines of these segments, from both sides.
fn context_before(segments: &[Segment]) -> Vec<(Source, UserText)> {
    let finished = segments.iter().rev().filter(|segment| segment.is_final);
    let lines = finished.flat_map(|segment| {
        let pieces = split(segment.text.as_str()).into_iter().rev();
        pieces.map(|piece| (segment.source, piece.into()))
    });
    let mut lines: Vec<_> = lines.take(CONTEXT_LINES).collect();
    lines.reverse();
    lines
}

#[cfg(test)]
mod tests;
