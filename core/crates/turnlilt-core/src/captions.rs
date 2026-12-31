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
/// More of what is being said never fits in the live view.
const SPOKEN_LINES: usize = 3;
/// A line gets one more try after a failure, and up to this many counted tries if the translator went
/// out of order with it. Failures during an outage are not counted. After one of those the line comes
/// back only once the translator works again, so it cannot stop the translator forever.
const MOST_TRIES: u8 = 3;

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
    /// One for each part that a pause cut.
    pub(crate) parts: Vec<Part>,
    pub(crate) vietnamese: UserText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) segment: SegmentId,
    /// So many words of the segment came before it.
    pub(crate) before: usize,
    pub(crate) english: UserText,
}

/// What there is to show now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CaptionView {
    /// Every finished sentence of the meeting, oldest first. Its parts are one if a pause cut it.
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
    /// Nobody asked yet, so the line could still grow without an answer that is too short for it.
    Open,
    Asked,
    Done,
    /// None came because the translator is out of order.
    Postponed,
    /// None came, or nobody wants one any more.
    Missing,
}

#[derive(Debug)]
struct Line {
    /// Shared with the views, so that a long meeting is not copied for each of them.
    caption: Arc<Caption>,
    finished: Option<Instant>,
    /// The finished lines before it, from both sides.
    context: Vec<(Source, UserText)>,
    translation: Translation,
    /// How often it failed, without the failures during an outage.
    tries: u8,
    /// How it goes with the line that was before it when this was found out.
    joint: Option<(CaptionId, Joint)>,
    /// The translation that its place had is gone, so it does not change again if that can be avoided.
    has_changed: bool,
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

    /// Whether it was tried and gets another try.
    const fn is_worth_a_retry(&self) -> bool {
        match self.translation {
            Translation::Postponed => 0 < self.tries && self.tries < MOST_TRIES,
            Translation::Missing => self.tries == 1,
            Translation::Open | Translation::Asked | Translation::Done => false,
        }
    }

    /// Whether it has a whole translation for nearly the same words, which stays until the right one is
    /// whole.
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

/// The request that the translator works on.
#[derive(Debug, Clone, Copy)]
struct Asked {
    /// The number that it was asked with.
    id: CaptionId,
    /// The line that gets the answer. None has its words yet, or none has them any more.
    line: Option<CaptionId>,
    /// The words of the line are a little different, so it is asked for again after the answer.
    is_draft: bool,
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
    /// The lines of the call, oldest first. Only the last one can be unfinished.
    lines: Vec<Line>,
    /// The segments of the call that can still change, oldest first.
    readings: Vec<Reading>,
    /// The highest number of a segment that was read.
    read: Option<u64>,
    /// The line that the translator works on. It gets one at a time.
    asked: Option<Asked>,
    /// What a pause makes ready to ask for, once no finished line waits.
    candidate: Option<Candidate>,
    /// The answer for words that no finished line has yet. No view has anything of it.
    early: Option<Early>,
    /// The words of the last early request. They are not asked for early again.
    tried: Option<UserText>,
    /// The translator was not known to work when it got that line.
    asked_in_outage: bool,
    wants_vietnamese: bool,
    /// The translator said that it cannot work.
    unavailable: bool,
    /// It was asked to load and has not answered.
    prepares: bool,
    notice: Notice,
    /// When a line or its translation changed last.
    changed: Option<Instant>,
    /// The live view has come this far, counted in lines. It never goes back to an older one.
    reached: usize,
    /// So many lines left the live view at a pause.
    cleared: usize,
    /// What the views show for the finished lines.
    entries: Vec<Entry>,
    /// The first line that changed since they were made.
    stale_from: usize,
    /// Not taken for the note yet.
    whole: Vec<WholeTranslation>,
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
            // The user did not want what was said before the sentence on the screen. To translate all of a
            // long meeting at once would also heat the Mac for minutes.
            let start = self.reached.saturating_sub(1).max(self.cleared);
            let start = start.min(self.lines.len());
            for line in &mut self.lines[..start] {
                if line.has_draft() {
                    line.translation = Translation::Done;
                } else if line.translation != Translation::Done {
                    line.tries = MOST_TRIES;
                    line.set(Translation::Missing, Vietnamese::None);
                }
            }
        } else {
            // The client releases the translator, so no answer comes.
            self.asked = None;
            (self.candidate, self.early, self.tried) = (None, None, None);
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
                    Notice::Due
                } else {
                    Notice::NotNeeded
                },
                whole: mem::take(&mut self.whole),
                ..Self::default()
            };
        }
        let Some(TranscriptView { segments, .. }) = transcript else {
            // Nothing records, so nothing is left to show or to translate.
            self.lines = Vec::new();
            self.entries = Vec::new();
            self.readings.clear();
            self.asked = None;
            (self.candidate, self.early, self.tried) = (None, None, None);
            (self.reached, self.cleared) = (0, 0);
            return;
        };
        let of_call = (segments.iter().enumerate().rev())
            .filter(|(_, segment)| segment.source == Source::SystemAudio);
        // The newest two can still change. If the client was held up, more of them are new, and one that
        // was open when it was read can have ended before those.
        let read = self.read;
        let open = self.readings.iter().find(|it| !it.is_final);
        let open = open.map(|it| it.segment.0);
        let current = of_call.enumerate();
        let current = current.take_while(|(back, (_, it))| {
            *back < 2 || Some(it.id.0) > read || open.is_some_and(|open| it.id.0 >= open)
        });
        let current: Vec<_> = current.map(|(_, segment)| segment).collect();
        // The engine can take an unfinished segment back.
        let is_left = |id| current.iter().any(|it| it.1.id == id);
        self.readings.retain(|it| is_left(it.segment));
        self.lines
            .pop_if(|line| !line.is_finished() && !is_left(line.caption.id.segment));
        for (index, segment) in current.into_iter().rev() {
            self.read(segment, &segments[..index], now);
            self.read = self.read.max(Some(segment.id.0));
        }
        let from = self.stale_from;
        self.join_lines(from, segments);
        self.confirm(from, now);
        self.look_ahead(segments);
        let mut old = self.lines.len().saturating_sub(HISTORY);
        if old > 0 {
            // A sentence goes as a whole, because its translation is for all of it.
            while self.sentence_until(old).start < old {
                old += 1;
            }
            self.entries.clear();
        }
        self.lines.drain(..old);
        self.reached = self.reached.saturating_sub(old);
        self.cleared = self.cleared.saturating_sub(old);
    }

    /// Takes the text of a segment of the call. `earlier` is what both sides said before it.
    fn read(&mut self, segment: &Segment, earlier: &[Segment], now: Instant) {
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
            // Its lines are together, near the end: a segment opens after the one before it has closed.
            let of_segment = |line: &Line| line.caption.id.segment == segment.id;
            let last = self.lines.iter().rposition(of_segment);
            let end = last.map_or(self.lines.len(), |index| index + 1);
            let count = self.lines[..end].iter().rev();
            let start = end - count.take_while(|line| of_segment(line)).count();
            let later = self.lines.split_off(end);
            let mut old = self.lines.split_off(start);
            let state = |line: &Line| (Arc::clone(&line.caption), line.is_finished());
            let before: Vec<_> = old.iter().map(state).collect();
            let mut new = Fresh {
                reading: &mut reading,
                before: context_before(earlier),
                now,
            };
            if segment.is_final {
                new.settle(segment.text.as_str(), &mut old);
            } else {
                new.go_on(segment.text.as_str(), &mut old);
            }
            if !old.iter().map(state).eq(before) {
                self.stale_from = self.stale_from.min(start);
                self.changed = Some(now);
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
            line.is_finished() && line.translation == Translation::Open && !self.is_covered(*index)
        };
        let has_draft = |index: usize| self.lines[index].has_draft();
        let newest_first = (0..self.lines.len()).rev().filter(waits);
        let next = newest_first.min_by_key(|it| (has_draft(*it), self.lines[*it].tries));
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
        line: Option<CaptionId>,
        text: UserText,
        context: Vec<(Source, UserText)>,
    ) -> Option<TranslationRequest> {
        let generation = self.generation?;
        self.asked = Some(Asked {
            id,
            line,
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
        let Some(line) = asked.line else {
            return self.keep_early(text, is_over);
        };
        let index = self.lines.iter().rposition(|it| it.caption.id == line);
        // Without one, it has other words now, and another number.
        if let Some(index) = index {
            self.take(index, text, is_over, asked.is_draft, now);
        }
    }

    /// Takes what there is of the translation of a line. No text at the end means that none came.
    /// `is_draft` says that it is for nearly the same words.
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
                self.lines[sentence.start].has_changed |= is_replacement;
                self.keep(index);
                self.retry_one();
            }
            // The old one is not written over word by word.
            Some(_) if is_replacement => return,
            Some(text) => line.set(Translation::Asked, Vietnamese::Partial(text)),
            None if is_over => {
                // In an outage the translator can refuse a line without a try.
                let was_tried = !(self.asked_in_outage && self.unavailable);
                line.tries += u8::from(was_tried);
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
        // Older ones change only the history.
        if index + 2 >= self.reached {
            self.changed = Some(now);
        }
    }

    /// Takes the translation for the right words. Without one, the draft stays for good.
    fn replace_draft(&mut self, index: usize, text: Option<UserText>, now: Instant) {
        let is_joined = self.joint(index + 1).is_one_sentence();
        let line = &mut self.lines[index];
        if is_joined {
            // The next part goes on from it, so it changes once, with the translation for both.
            line.translation = Translation::Open;
            return;
        }
        line.translation = Translation::Done;
        let has_text = text.is_some();
        if let Some(text) = text
            && line.caption.translation() != Some(&text)
        {
            line.set(Translation::Done, Vietnamese::Text(text));
            line.has_changed = true;
            self.keep(index);
            self.stale_from = self.stale_from.min(index);
            if index + 2 >= self.reached {
                self.changed = Some(now);
            }
        }
        if has_text {
            self.retry_one();
        }
    }

    /// Remembers the translation of this line, which is also for the parts before it.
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
        self.whole.push(WholeTranslation {
            generation,
            parts,
            vietnamese,
        });
    }

    /// The translations that became whole since the last call. Give them to
    /// [`crate::Core::keep_translations`] after each [`Self::follow`] and [`Self::hear`].
    pub fn take_whole(&mut self) -> Vec<WholeTranslation> {
        mem::take(&mut self.whole)
    }

    /// Whether a sentence still waits for its Vietnamese and can get it. After Stop the client can keep
    /// the translator until this is false, or until another meeting starts.
    pub fn waits(&self) -> bool {
        self.translates()
            && (0..self.lines.len()).any(|it| self.lines[it].is_waiting() && !self.is_covered(it))
    }

    /// The translator works, so one line that failed gets another try. Never two of them in a row,
    /// because two failures in a row look like an outage.
    fn retry_one(&mut self) {
        let is_retry = |line: &Line| line.translation == Translation::Open && line.tries > 0;
        let mut newest_first = (0..self.lines.len())
            .rev()
            .filter(|it| !self.is_covered(*it));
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
        if matches!(self.notice, Notice::Due) {
            self.notice = Notice::NotNeeded;
        }
        if mem::take(&mut self.unavailable) {
            // The others wait for a sign that a line can be translated again.
            for line in &mut self.lines {
                if line.translation == Translation::Postponed && line.tries == 0 {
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
            self.notice = Notice::Due;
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
            begun: self.changed.is_some(),
        };
        (view, change.into_iter().chain(notice_ends).min())
    }

    /// The number of finished lines.
    fn finished(&self) -> usize {
        let is_open = self.lines.last().is_some_and(|line| !line.is_finished());
        self.lines.len() - usize::from(is_open)
    }

    const fn translates(&self) -> bool {
        self.wants_vietnamese && !self.unavailable
    }

    /// The lines of the live view, what was said after them, and when that changes by itself.
    fn live(&mut self, now: Instant) -> (Range<usize>, UserText, Option<Instant>) {
        self.refresh();
        let (finished, translates) = (self.finished(), self.translates());
        self.cleared = self.cleared.min(finished);
        // What the reader waits for does not leave before it came.
        let waits = translates && {
            let mut left = self.cleared..self.lines.len();
            left.any(|it| self.lines[it].is_waiting() && !self.is_covered(it))
        };
        let clears = self.changed.map(|changed| changed + CLEAR);
        if !waits && clears.is_none_or(|clears| now >= clears) {
            self.cleared = finished;
            return (0..0, UserText::default(), None);
        }
        // A line can be read once its Vietnamese begins, or in English if that takes too long.
        let patience = |line: &Line| {
            let finished = line.finished.filter(|_| translates && !self.prepares)?;
            (line.caption.vietnamese == Vietnamese::Awaited).then_some(finished + PATIENCE)
        };
        let is_readable = |line: &Line| patience(line).is_none_or(|end| now >= end);
        let newest = self.lines[..finished].iter().rposition(is_readable);
        let newest = newest.map_or(0, |index| index + 1);
        self.reached = self.reached.min(finished).max(newest);
        // An entry shows whole, also if its first line alone has come so far.
        let last = (self.entries.iter()).rposition(|it| it.lines.start < self.reached);
        let last = last.filter(|_| self.reached > self.cleared);
        let live = last.map_or(0..0, |last| {
            let is_left = |it: &usize| self.entries[*it].lines.end > self.cleared;
            last.checked_sub(1).filter(is_left).unwrap_or(last)..last + 1
        });
        let shown = last.map_or(0, |last| self.entries[last].lines.end);
        let spoken = &self.lines[shown.max(self.reached).max(self.cleared)..];
        let next = spoken.iter().find_map(patience);
        let clears = clears.filter(|_| !waits);
        let spoken = &spoken[spoken.len().saturating_sub(SPOKEN_LINES)..];
        let spoken = spoken.iter().map(|line| line.caption.english.as_str());
        let spoken = spoken.collect::<Vec<_>>().join("\n");
        (live, spoken.into(), clears.into_iter().chain(next).min())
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
            line.set_english(rest);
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
                let known = words(line.caption.english.as_str());
                // The segment can end inside of a sentence that was already whole.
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
                line.has_changed = gone.is_some_and(|it| it.caption.translation().is_some());
                self.finish(line, piece, lines);
            }
        }
    }

    fn begin(&mut self) -> Line {
        let sentence = self.reading.next;
        self.reading.next += 1;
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
            tries: 0,
            joint: None,
            has_changed: false,
        }
    }

    fn finish(&self, mut line: Line, text: &str, lines: &mut Vec<Line>) {
        line.context = last_lines(&self.before, lines);
        line.finished = Some(self.now);
        line.set_english(text);
        lines.push(line);
    }
}

/// The last ones of `before` and the lines of the call after it.
fn last_lines(before: &[(Source, UserText)], lines: &[Line]) -> Vec<(Source, UserText)> {
    let of_call = |line: &Line| (Source::SystemAudio, line.caption.english.clone());
    let skipped = (before.len() + lines.len()).saturating_sub(CONTEXT_LINES);
    let all = before.iter().cloned().chain(lines.iter().map(of_call));
    all.skip(skipped).collect()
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
