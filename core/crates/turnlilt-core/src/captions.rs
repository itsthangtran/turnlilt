//! What the call said in this meeting, sentence by sentence, with its Vietnamese, and which of it the
//! live view shows.
//!
//! A segment can stay open until a pause, which can take many seconds, so a sentence counts as finished
//! before that, once more words follow it. A full stop alone means nothing, because the engine ends
//! every text with one. The final text of the segment settles the rest and can correct what came before.
//!
//! [`Captions`] has no clock and does no I/O. The client gives it the transcript, what the
//! translator says and the time, and shows what [`Captions::view`] answers. English and Vietnamese
//! of one [`Caption`] always belong together. All of it is in memory only and goes with the meeting,
//! except what [`Captions::take_whole`] gives to [`crate::Core::keep_translations`].

mod early;
pub(crate) mod joining;
mod joints;
mod sentences;

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{fmt, mem};

use crate::UserText;
use crate::caption::{CONTEXT_LINES, LineId, TranslationEvent, TranslationRequest};
use crate::session::{Generation, Source};
use crate::transcript::{Segment, SegmentId, TranscriptView};
use early::{Candidate, Early};
use joints::{Entry, Joint};
pub use sentences::split;
use sentences::{after, is_same, words};
pub(crate) use sentences::{bare, find};

/// The newest sentence waits this long for its Vietnamese before it takes its place in English.
pub const PATIENCE: Duration = Duration::from_secs(3);
/// The live view empties this long after its last change. A long sentence takes that long to read.
pub const CLEAR: Duration = Duration::from_secs(15);
/// How long the client says that there is no translation. Once for each meeting.
pub const NOTICE: Duration = Duration::from_secs(10);
/// Beyond this many the oldest sentences go. A call without any pause needs hours for them, and they
/// take a few megabytes.
pub const HISTORY: usize = 5000;
const MOST_SPOKEN_LINES: usize = 3;
const MOST_COUNTED_TRIES: u8 = 3;

/// Which sentence: its segment and its number there. A sentence whose words change gets a new number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CaptionId {
    pub segment: SegmentId,
    pub sentence: u32,
}

/// One sentence of the call, also if a pause cut it, or two that show as one paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caption {
    pub id: CaptionId,
    /// The numbers of the parts after the first one. They had places of their own before.
    pub joined: Vec<CaptionId>,
    pub english: UserText,
    pub vietnamese: Vietnamese,
}

impl Caption {
    /// The Vietnamese that there is.
    pub const fn translation(&self) -> Option<&UserText> {
        match &self.vietnamese {
            Vietnamese::Partial(text) | Vietnamese::Text(text) => Some(text),
            Vietnamese::None | Vietnamese::Awaited => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vietnamese {
    /// This sentence gets none.
    None,
    /// It may still come, if [`CaptionView::translates`].
    Awaited,
    /// Its beginning, while it is written. It only grows.
    Partial(UserText),
    Text(UserText),
}

/// A sentence whose Vietnamese is whole on the screen, for the note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WholeTranslation {
    pub(crate) generation: Generation,
    pub(crate) parts: Vec<Part>,
    pub(crate) vietnamese: UserText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) segment: SegmentId,
    pub(crate) before: usize,
    pub(crate) english: UserText,
}

/// What there is to show now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CaptionView {
    /// Every finished sentence of the meeting, oldest first. Its parts are one if a pause cut it.
    /// Those after a sentence that is still open come with it, so that the order never changes.
    pub sentences: Vec<Arc<Caption>>,
    /// Those of the live view: the one to read now, and the one before it. Empty after a pause.
    pub live: Range<usize>,
    /// What was said after them, each sentence on its own line.
    pub speaking: UserText,
    /// Whether a sentence that waits for its Vietnamese can get it.
    pub translates: bool,
    /// Say that captions go on in English only.
    pub says_unavailable: bool,
    /// The translator is not loaded yet, which can take a minute.
    pub prepares: bool,
    /// Someone in the call has spoken in this meeting.
    pub begun: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Translation {
    Open,
    Asked,
    Done,
    Postponed,
    Missing,
}

#[derive(Debug)]
struct Line {
    caption: Arc<Caption>,
    finished: Option<Instant>,
    context: Vec<(Source, UserText)>,
    translation: Translation,
    counted_tries: u8,
    joint_to_line_before: Option<(CaptionId, Joint)>,
    has_changed_once: bool,
}

impl Line {
    const fn is_finished(&self) -> bool {
        self.finished.is_some()
    }

    const fn is_waiting(&self) -> bool {
        self.is_finished() && matches!(self.translation, Translation::Open | Translation::Asked)
    }

    fn set_english(&mut self, text: &str) {
        Arc::make_mut(&mut self.caption).english = text.into();
    }

    fn set(&mut self, translation: Translation, vietnamese: Vietnamese) {
        self.translation = translation;
        if self.caption.vietnamese != vietnamese {
            Arc::make_mut(&mut self.caption).vietnamese = vietnamese;
        }
    }

    const fn is_worth_a_retry(&self) -> bool {
        match self.translation {
            Translation::Postponed => {
                0 < self.counted_tries && self.counted_tries < MOST_COUNTED_TRIES
            }
            Translation::Missing => self.counted_tries == 1,
            Translation::Open | Translation::Asked | Translation::Done => false,
        }
    }

    fn has_draft(&self) -> bool {
        matches!(self.translation, Translation::Open | Translation::Asked)
            && matches!(self.caption.vietnamese, Vietnamese::Text(_))
    }

    fn reopen(&mut self) {
        if self.has_draft() {
            self.translation = Translation::Open;
        } else {
            self.set(Translation::Open, Vietnamese::Awaited);
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Asked {
    id: CaptionId,
    confirmed_line: Option<CaptionId>,
    is_draft: bool,
}

struct Reading {
    segment: SegmentId,
    revision: u32,
    is_final: bool,
    finished_words: Vec<String>,
    next_sentence: u32,
}

impl fmt::Debug for Reading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reading")
            .field("segment", &self.segment)
            .field("revision", &self.revision)
            .field("is_final", &self.is_final)
            .field("next", &self.next_sentence)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
enum Notice {
    #[default]
    NotNeeded,
    Unseen,
    Since(Instant),
    Over,
}

#[derive(Debug, Default)]
pub struct Captions {
    generation: Option<Generation>,
    lines: Vec<Line>,
    readings: Vec<Reading>,
    highest_segment_read: Option<u64>,
    asked: Option<Asked>,
    candidate: Option<Candidate>,
    early: Option<Early>,
    tried_early: Option<UserText>,
    asked_in_outage: bool,
    wants_vietnamese: bool,
    unavailable: bool,
    prepares: bool,
    notice: Notice,
    last_change: Option<Instant>,
    lines_reached: usize,
    lines_cleared: usize,
    entries: Vec<Entry>,
    stale_from: usize,
    whole_not_taken: Vec<WholeTranslation>,
}

impl Captions {
    /// Whether the user wants the translation.
    pub fn set_vietnamese(&mut self, wanted: bool) {
        if self.wants_vietnamese == wanted {
            return;
        }
        self.wants_vietnamese = wanted;
        self.stale_from = 0;
        if wanted {
            let on_screen = self.lines_reached.saturating_sub(1).max(self.lines_cleared);
            let on_screen = on_screen.min(self.lines.len());
            for line in &mut self.lines[..on_screen] {
                if line.has_draft() {
                    line.translation = Translation::Done;
                } else if line.translation != Translation::Done {
                    line.counted_tries = MOST_COUNTED_TRIES;
                    line.set(Translation::Missing, Vietnamese::None);
                }
            }
        } else {
            self.asked = None;
            (self.candidate, self.early, self.tried_early) = (None, None, None);
            let asked = |line: &&mut Line| line.translation == Translation::Asked;
            self.lines
                .iter_mut()
                .filter(asked)
                .for_each(|line| line.reopen());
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
                    Notice::Unseen
                } else {
                    Notice::NotNeeded
                },
                whole_not_taken: mem::take(&mut self.whole_not_taken),
                ..Self::default()
            };
        }
        let Some(TranscriptView { segments, .. }) = transcript else {
            self.lines = Vec::new();
            self.entries = Vec::new();
            self.readings.clear();
            self.asked = None;
            (self.candidate, self.early, self.tried_early) = (None, None, None);
            (self.lines_reached, self.lines_cleared) = (0, 0);
            return;
        };
        let of_call = (segments.iter().enumerate().rev())
            .filter(|(_, segment)| segment.source == Source::SystemAudio);
        let read = self.highest_segment_read;
        let open = self.readings.iter().find(|it| !it.is_final);
        let open = open.map(|it| it.segment.0);
        let current = of_call.enumerate();
        let current = current.take_while(|(back, (_, it))| {
            let can_still_change = *back < 2;
            let is_unread = Some(it.id.0) > read;
            can_still_change || is_unread || open.is_some_and(|open| it.id.0 >= open)
        });
        let current: Vec<_> = current.map(|(_, segment)| segment).collect();
        let is_left = |id| current.iter().any(|it| it.1.id == id);
        self.readings.retain(|it| is_left(it.segment));
        let is_gone = |line: &Line| !line.is_finished() && !is_left(line.caption.id.segment);
        if let Some(first) = self.lines.iter().position(is_gone) {
            self.lines.retain(|line| !is_gone(line));
            self.stale_from = self.stale_from.min(first);
        }
        for (index, segment) in current.into_iter().rev() {
            self.read(segment, &segments[..index], now);
            self.highest_segment_read = self.highest_segment_read.max(Some(segment.id.0));
        }
        let from = self.stale_from;
        self.join_lines(from, segments);
        self.confirm(from, now);
        self.look_ahead(segments);
        let mut old = self.lines.len().saturating_sub(HISTORY);
        if old > 0 {
            while self.sentence_until(old).start < old {
                old += 1;
            }
            self.entries.clear();
        }
        self.lines.drain(..old);
        self.lines_reached = self.lines_reached.saturating_sub(old);
        self.lines_cleared = self.lines_cleared.saturating_sub(old);
    }

    fn read(&mut self, segment: &Segment, earlier: &[Segment], now: Instant) {
        let known = (self.readings.iter()).position(|it| it.segment == segment.id);
        let mut reading = match known {
            Some(index) => self.readings.remove(index),
            None => Reading {
                segment: segment.id,
                revision: 0,
                is_final: false,
                finished_words: Vec::new(),
                next_sentence: 0,
            },
        };
        if reading.revision != segment.revision || reading.is_final != segment.is_final {
            reading.revision = segment.revision;
            reading.is_final = segment.is_final;
            let of_segment = |line: &Line| line.caption.id.segment == segment.id;
            let last = self.lines.iter().rposition(of_segment);
            let end = last.map_or(self.lines.len(), |index| index + 1);
            let count = self.lines[..end].iter().rev();
            let start = end - count.take_while(|line| of_segment(line)).count();
            let later = self.lines.split_off(end);
            let mut old = self.lines.split_off(start);
            let state = |line: &Line| (Arc::clone(&line.caption), line.is_finished());
            let before: Vec<_> = old.iter().map(state).collect();
            debug_assert!(
                !self.lines[..start].iter().any(of_segment),
                "the lines of a segment stand together"
            );
            let mut new = SegmentUpdate {
                reading: &mut reading,
                before: context_before(earlier),
                now,
            };
            if segment.is_final {
                new.take_final_text(segment.text.as_str(), &mut old);
            } else {
                new.take_unfinished_text(segment.text.as_str(), &mut old);
            }
            if !old.iter().map(state).eq(before) {
                self.stale_from = self.stale_from.min(start);
                self.last_change = Some(now);
            }
            self.lines.extend(old);
            self.lines.extend(later);
        }
        self.readings.push(reading);
    }

    /// The line to translate now, if there is one: the newest first, then older ones, then those that
    /// failed before, and at last those that have a draft. The next one comes after the answer to it.
    pub fn next_request(&mut self) -> Option<TranslationRequest> {
        if !self.wants_vietnamese || self.asked.is_some() {
            return None;
        }
        let waits = |index: &usize| {
            let line = &self.lines[*index];
            line.is_finished()
                && line.translation == Translation::Open
                && !self.is_covered_by_a_later_line(*index)
        };
        let has_draft = |index: usize| self.lines[index].has_draft();
        let newest_first = (0..self.lines.len()).rev().filter(waits);
        let next = newest_first.min_by_key(|it| (has_draft(*it), self.lines[*it].counted_tries));
        if next.is_none_or(has_draft)
            && let Some(early) = self.ask_early()
        {
            return Some(early);
        }
        let index = next?;
        let sentence = self.sentence_until(index);
        let context = self.lines[sentence.start].context.clone();
        let text = self.english(sentence);
        let line = &mut self.lines[index];
        line.translation = Translation::Asked;
        let id = line.caption.id;
        self.request(id, Some(id), text, context)
    }

    fn request(
        &mut self,
        id: CaptionId,
        confirmed_line: Option<CaptionId>,
        text: UserText,
        context: Vec<(Source, UserText)>,
    ) -> Option<TranslationRequest> {
        let generation = self.generation?;
        self.asked = Some(Asked {
            id,
            confirmed_line,
            is_draft: false,
        });
        self.asked_in_outage = self.unavailable || self.prepares;
        Some(TranslationRequest {
            line: LineId {
                generation,
                source: Source::SystemAudio,
                segment: id.segment,
                sentence: id.sentence,
            },
            text,
            context,
        })
    }

    /// Takes what the translator says. An answer for a line that is gone changes nothing. Ask for
    /// [`Self::next_request`] afterwards.
    pub fn hear(&mut self, event: TranslationEvent, now: Instant) {
        let (id, text, is_over) = match event {
            TranslationEvent::Ready => return self.set_ready(),
            TranslationEvent::Unavailable(_) => return self.set_unavailable(),
            TranslationEvent::Partial { line, text } => (line, Some(text), false),
            TranslationEvent::Translated { line, text } => (line, Some(text), true),
            TranslationEvent::Skipped { line } | TranslationEvent::Failed { line } => {
                (line, None, true)
            }
        };
        let (generation, source) = (id.generation, id.source);
        let id = CaptionId {
            segment: id.segment,
            sentence: id.sentence,
        };
        let is_known = self.generation == Some(generation) && source == Source::SystemAudio;
        let Some(asked) = self.asked.filter(|asked| is_known && asked.id == id) else {
            return;
        };
        if is_over {
            self.asked = None;
        }
        let text = text.filter(|text| !text.as_str().trim().is_empty());
        let Some(line) = asked.confirmed_line else {
            return self.keep_early(text, is_over);
        };
        let index = self.lines.iter().rposition(|it| it.caption.id == line);
        if let Some(index) = index {
            self.take(index, text, is_over, asked.is_draft, now);
        }
    }

    fn take(
        &mut self,
        index: usize,
        text: Option<UserText>,
        is_over: bool,
        is_draft: bool,
        now: Instant,
    ) {
        if self.lines[index].has_draft() {
            if is_over {
                self.replace_draft(index, text, now);
            }
            return;
        }
        let sentence = self.sentence_until(index);
        let is_replacement = self.is_replacement(index);
        self.stale_from = self.stale_from.min(sentence.start);
        let line = &mut self.lines[index];
        match text {
            Some(text) if is_over => {
                let translation = if is_draft {
                    Translation::Open
                } else {
                    Translation::Done
                };
                line.set(translation, Vietnamese::Text(text));
                self.lines[sentence.start].has_changed_once |= is_replacement;
                self.keep(index);
                self.retry_one();
            }
            Some(_) if is_replacement => return,
            Some(text) => line.set(Translation::Asked, Vietnamese::Partial(text)),
            None if is_over => {
                let was_tried = !(self.asked_in_outage && self.unavailable);
                line.counted_tries += u8::from(was_tried);
                let translation = if self.unavailable {
                    Translation::Postponed
                } else {
                    Translation::Missing
                };
                line.set(translation, Vietnamese::None);
                self.split_sentence(index);
            }
            None => return,
        }
        if self.is_in_live_view(index) {
            self.last_change = Some(now);
        }
    }

    const fn is_in_live_view(&self, index: usize) -> bool {
        index + 2 >= self.lines_reached
    }

    fn replace_draft(&mut self, index: usize, text: Option<UserText>, now: Instant) {
        let is_joined = self.joint(index + 1).is_one_sentence();
        let line = &mut self.lines[index];
        if is_joined {
            line.translation = Translation::Open;
            return;
        }
        line.translation = Translation::Done;
        let has_text = text.is_some();
        if let Some(text) = text
            && line.caption.translation() != Some(&text)
        {
            line.set(Translation::Done, Vietnamese::Text(text));
            line.has_changed_once = true;
            self.keep(index);
            self.stale_from = self.stale_from.min(index);
            if self.is_in_live_view(index) {
                self.last_change = Some(now);
            }
        }
        if has_text {
            self.retry_one();
        }
    }

    fn keep(&mut self, index: usize) {
        let vietnamese = self.lines[index].caption.translation().cloned();
        let (Some(generation), Some(vietnamese)) = (self.generation, vietnamese) else {
            return;
        };
        let part = |index: usize| {
            let Caption { id, english, .. } = &*self.lines[index].caption;
            let earlier = self.lines[..index].iter().rev().map(|it| &it.caption);
            let earlier = earlier.take_while(|it| it.id.segment == id.segment);
            Part {
                segment: id.segment,
                before: earlier.map(|it| words(it.english.as_str()).len()).sum(),
                english: english.clone(),
            }
        };
        let parts = self.sentence_until(index).map(part).collect();
        self.whole_not_taken.push(WholeTranslation {
            generation,
            parts,
            vietnamese,
        });
    }

    /// The translations that became whole since the last call. Give them to
    /// [`crate::Core::keep_translations`] after each [`Self::follow`] and [`Self::hear`].
    pub fn take_whole(&mut self) -> Vec<WholeTranslation> {
        mem::take(&mut self.whole_not_taken)
    }

    /// Whether a sentence still waits for its Vietnamese and can get it. After Stop the client can keep
    /// the translator until this is false, or until another meeting starts.
    pub fn waits(&self) -> bool {
        self.translates()
            && (0..self.lines.len())
                .any(|it| self.lines[it].is_waiting() && !self.is_covered_by_a_later_line(it))
    }

    fn retry_one(&mut self) {
        let is_retry =
            |line: &Line| line.translation == Translation::Open && line.counted_tries > 0;
        let mut newest_first = (0..self.lines.len())
            .rev()
            .filter(|it| !self.is_covered_by_a_later_line(*it));
        if newest_first.clone().any(|it| is_retry(&self.lines[it])) {
            return;
        }
        if let Some(index) = newest_first.find(|it| self.lines[*it].is_worth_a_retry()) {
            self.lines[index].reopen();
            self.stale_from = self.stale_from.min(index);
        }
    }

    fn set_ready(&mut self) {
        self.stale_from = 0;
        self.prepares = false;
        if matches!(self.notice, Notice::Unseen) {
            self.notice = Notice::NotNeeded;
        }
        if mem::take(&mut self.unavailable) {
            for line in &mut self.lines {
                if line.translation == Translation::Postponed && line.counted_tries == 0 {
                    line.reopen();
                }
            }
        }
    }

    /// The translator was asked to load. It answers whether it can work, so what it said before no
    /// longer counts.
    pub fn set_preparing(&mut self) {
        self.set_ready();
        self.prepares = true;
    }

    /// There is no translator, or it stopped working.
    pub fn set_unavailable(&mut self) {
        self.stale_from = 0;
        self.unavailable = true;
        self.prepares = false;
        if matches!(self.notice, Notice::NotNeeded) {
            self.notice = Notice::Unseen;
        }
    }

    /// What to show, and when to ask again if nothing else happens. `visible` tells whether the
    /// user can see it: a notice that nobody saw is not over.
    pub fn view(&mut self, visible: bool, now: Instant) -> (CaptionView, Option<Instant>) {
        let (live, speaking, change) = self.live(now);
        let (says_unavailable, notice_ends) = self.notice(visible, now);
        let view = CaptionView {
            sentences: (self.entries.iter())
                .map(|it| Arc::clone(&it.caption))
                .collect(),
            live,
            speaking,
            translates: self.translates(),
            says_unavailable,
            prepares: self.prepares && self.wants_vietnamese,
            begun: self.last_change.is_some(),
        };
        (view, change.into_iter().chain(notice_ends).min())
    }

    fn count_before_first_open(&self) -> usize {
        let first_open = self.lines.iter().position(|line| !line.is_finished());
        first_open.unwrap_or(self.lines.len())
    }

    const fn translates(&self) -> bool {
        self.wants_vietnamese && !self.unavailable
    }

    fn live(&mut self, now: Instant) -> (Range<usize>, UserText, Option<Instant>) {
        self.refresh();
        let (finished, translates) = (self.count_before_first_open(), self.translates());
        self.lines_cleared = self.lines_cleared.min(finished);
        let waits = translates && {
            let mut left = self.lines_cleared..self.lines.len();
            left.any(|it| self.lines[it].is_waiting() && !self.is_covered_by_a_later_line(it))
        };
        let clears = self.last_change.map(|changed| changed + CLEAR);
        if !waits && clears.is_none_or(|clears| now >= clears) {
            self.lines_cleared = finished;
            return (0..0, UserText::default(), None);
        }
        let patience = |line: &Line| {
            let finished = line.finished.filter(|_| translates && !self.prepares)?;
            (line.caption.vietnamese == Vietnamese::Awaited).then_some(finished + PATIENCE)
        };
        let is_readable = |line: &Line| patience(line).is_none_or(|end| now >= end);
        let newest = self.lines[..finished].iter().rposition(is_readable);
        let newest = newest.map_or(0, |index| index + 1);
        self.lines_reached = self.lines_reached.min(finished).max(newest);
        let last = (self.entries.iter()).rposition(|it| it.lines.start < self.lines_reached);
        let last = last.filter(|_| self.lines_reached > self.lines_cleared);
        let live = last.map_or(0..0, |last| {
            let is_left = |it: &usize| self.entries[*it].lines.end > self.lines_cleared;
            last.checked_sub(1).filter(is_left).unwrap_or(last)..last + 1
        });
        let shown = last.map_or(0, |last| self.entries[last].lines.end);
        let from = shown.max(self.lines_reached).max(self.lines_cleared);
        let next = self.lines[from..finished].iter().find_map(patience);
        let clears = clears.filter(|_| !waits);
        let spoken = &self.lines[from..];
        let spoken = &spoken[spoken.len().saturating_sub(MOST_SPOKEN_LINES)..];
        let spoken = spoken.iter().map(|line| line.caption.english.as_str());
        let spoken = spoken.collect::<Vec<_>>().join("\n");
        (live, spoken.into(), clears.into_iter().chain(next).min())
    }

    fn notice(&mut self, visible: bool, now: Instant) -> (bool, Option<Instant>) {
        if !self.wants_vietnamese {
            return (false, None);
        }
        if visible && matches!(self.notice, Notice::Unseen) {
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
            Notice::NotNeeded | Notice::Unseen | Notice::Over => (false, None),
        }
    }
}

struct SegmentUpdate<'a> {
    reading: &'a mut Reading,
    before: Vec<(Source, UserText)>,
    now: Instant,
}

impl SegmentUpdate<'_> {
    fn take_unfinished_text(&mut self, text: &str, lines: &mut Vec<Line>) {
        let mut open = lines.pop_if(|line| !line.is_finished());
        let mut pieces = sentences::lines(after(text, &self.reading.finished_words));
        let unfinished = pieces.pop();
        for piece in pieces {
            self.reading.finished_words.extend(words(piece));
            let line = open.take().unwrap_or_else(|| self.begin());
            self.finish(line, piece, lines);
        }
        if let Some(unfinished) = unfinished {
            let mut line = open.unwrap_or_else(|| self.begin());
            line.set_english(unfinished);
            lines.push(line);
        }
    }

    fn take_final_text(&mut self, text: &str, lines: &mut Vec<Line>) {
        let mut open = lines.pop_if(|line| !line.is_finished());
        let mut old = mem::take(lines).into_iter();
        let mut pieces = sentences::lines(text).into_iter().peekable();
        while let Some(piece) = pieces.next() {
            let spoken = words(piece);
            let is_last = pieces.peek().is_none();
            let known = old.as_slice().iter().enumerate().find_map(|(index, line)| {
                let known = words(line.caption.english.as_str());
                let is_same = is_same(&known, &spoken, is_last);
                is_same.then_some((index, known.len() == spoken.len()))
            });
            if let Some((index, has_all)) = known
                && let Some(mut line) = old.nth(index)
            {
                if has_all {
                    line.set_english(piece);
                }
                lines.push(line);
            } else {
                let mut line = open.take().unwrap_or_else(|| self.begin());
                let gone = old.as_slice().first();
                line.has_changed_once = gone.is_some_and(|it| it.caption.translation().is_some());
                self.finish(line, piece, lines);
            }
        }
    }

    fn begin(&mut self) -> Line {
        let sentence = self.reading.next_sentence;
        self.reading.next_sentence += 1;
        Line {
            caption: Arc::new(Caption {
                id: CaptionId {
                    segment: self.reading.segment,
                    sentence,
                },
                joined: Vec::new(),
                english: UserText::default(),
                vietnamese: Vietnamese::Awaited,
            }),
            finished: None,
            context: Vec::new(),
            translation: Translation::Open,
            counted_tries: 0,
            joint_to_line_before: None,
            has_changed_once: false,
        }
    }

    fn finish(&self, mut line: Line, text: &str, lines: &mut Vec<Line>) {
        line.context = last_lines(&self.before, lines);
        line.finished = Some(self.now);
        line.set_english(text);
        lines.push(line);
    }
}

fn last_lines(before: &[(Source, UserText)], lines: &[Line]) -> Vec<(Source, UserText)> {
    let of_call = |line: &Line| (Source::SystemAudio, line.caption.english.clone());
    let skipped = (before.len() + lines.len()).saturating_sub(CONTEXT_LINES);
    let all = before.iter().cloned().chain(lines.iter().map(of_call));
    all.skip(skipped).collect()
}

fn context_before(segments: &[Segment]) -> Vec<(Source, UserText)> {
    let finished = segments.iter().rev().filter(|segment| segment.is_final);
    let lines = finished.flat_map(|segment| {
        let pieces = sentences::lines(segment.text.as_str()).into_iter().rev();
        pieces.map(|piece| (segment.source, piece.into()))
    });
    let mut lines: Vec<_> = lines.take(CONTEXT_LINES).collect();
    lines.reverse();
    lines
}

#[cfg(test)]
mod tests;
