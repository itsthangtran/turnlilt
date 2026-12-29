//! Which lines a pause cut out of one sentence, and what the views show for them.
//!
//! The lines themselves stay as they were spoken, each with its own number and words. So a later
//! text of the speech engine still finds them, and no word is lost or there twice.

use std::{mem, ops::Range, sync::Arc};

use super::CaptionId;
use super::{
    Caption, Captions, Line, Translation, Vietnamese,
    joining::{self, Sign},
};
use crate::UserText;
use crate::session::Source;
use crate::transcript::Segment;

/// After a longer pause a line stands on its own.
const PAUSE_NS: i64 = 3_000_000_000;
/// So many words at most become one sentence or paragraph, for a speaker who goes on and on.
const MOST_WORDS: usize = 60;

/// How a finished line goes with the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joint {
    Separate,
    /// Each has its own translation, and both show as one paragraph.
    Paragraph,
    /// One sentence. No translation was asked for yet, so there is only one request for both.
    Sentence,
    /// One sentence, but the first part has a translation already. That one stays until the one for
    /// both is whole.
    Replaces,
}

impl Joint {
    /// Whether one translation is for both.
    pub const fn is_one_sentence(self) -> bool {
        matches!(self, Self::Sentence | Self::Replaces)
    }
}

/// What the views show for one or more lines.
#[derive(Debug)]
pub struct Entry {
    pub lines: Range<usize>,
    pub caption: Arc<Caption>,
}

impl Captions {
    pub(super) fn joint(&self, index: usize) -> Joint {
        let before = index.checked_sub(1).map(|it| self.lines[it].caption.id);
        match self.lines.get(index).and_then(|line| line.joint) {
            Some((id, joint)) if before == Some(id) => joint,
            _ => Joint::Separate,
        }
    }

    /// The lines that have one translation with this one, up to this one.
    pub(super) fn sentence_until(&self, index: usize) -> Range<usize> {
        let mut start = index;
        while self.joint(start).is_one_sentence() {
            start -= 1;
        }
        start..index + 1
    }

    /// Where a translation for all of the sentence takes the place of one for its first part.
    fn replaces(&self, lines: Range<usize>) -> Option<usize> {
        let mut later = lines.skip(1);
        later.find(|index| self.joint(*index) == Joint::Replaces)
    }

    /// Whether the translation for `line` is one that shows only when it is whole.
    pub(super) fn is_replacement(&self, line: usize) -> bool {
        self.replaces(self.sentence_until(line)).is_some()
    }

    /// Whether the translation of a later line is also for this one.
    pub(super) fn is_covered(&self, index: usize) -> bool {
        let mut last = index;
        while self.joint(last + 1).is_one_sentence() {
            last += 1;
        }
        match self.joint(index + 1) {
            Joint::Sentence => true,
            Joint::Replaces => self.lines[last].translation == Translation::Done,
            Joint::Separate | Joint::Paragraph => false,
        }
    }

    /// No translation came for the whole sentence, so its parts go on with their own.
    pub(super) fn split_sentence(&mut self, line: usize) {
        let first = self.replaces(self.sentence_until(line)).unwrap_or(line);
        if self.joint(first).is_one_sentence()
            && let Some((_, joint)) = &mut self.lines[first].joint
        {
            *joint = Joint::Paragraph;
        }
    }

    /// Finds out how each finished line from this one on goes with the line before it.
    pub(super) fn join_lines(&mut self, from: usize, segments: &[Segment]) {
        let mut is_stale = false;
        for index in from.max(1)..self.finished() {
            let before = self.lines[index - 1].caption.id;
            let joint = self.lines[index].joint;
            let is_known = joint.is_some_and(|(id, _)| id == before);
            let is_part = joint.is_some_and(|(_, joint)| joint.is_one_sentence());
            // The first part has other words now, so a translation for both is wrong.
            is_stale = is_part && (is_stale || !is_known);
            if is_stale {
                let line = &mut self.lines[index];
                line.reopen();
                let id = line.caption.id;
                if let Some(asked) = self.asked.as_mut().filter(|it| it.line == Some(id)) {
                    asked.line = None; // its answer is for the old words
                }
            }
            // While the end of the line before is still open, nobody knows yet.
            if !is_known && self.lines[index - 1].is_finished() {
                let joint = self.judge(index, segments);
                self.lines[index].joint = Some((before, joint));
            }
        }
    }

    pub(super) fn judge(&self, index: usize, segments: &[Segment]) -> Joint {
        let (line, next) = (&self.lines[index - 1], &self.lines[index]);
        let place = |id: CaptionId| segments.iter().rposition(|it| it.id == id.segment);
        let (Some(first), Some(second)) = (place(line.caption.id), place(next.caption.id)) else {
            return Joint::Separate;
        };
        if first >= second {
            return Joint::Separate;
        }
        let pause = segments[second]
            .start_ns
            .saturating_sub(segments[first].end_ns);
        let has_words = |it: &Segment| !it.text.as_str().trim().is_empty();
        let is_answer = |it: &Segment| it.source == Source::Microphone && it.is_final;
        let mut between = segments[first + 1..second].iter();
        if pause > PAUSE_NS
            || between.any(|it| is_answer(it) && has_words(it))
            || self.words_until(index) > MOST_WORDS
        {
            return Joint::Separate;
        }
        match joining::sign(line.caption.english.as_str(), next.caption.english.as_str()) {
            Sign::None => Joint::Separate,
            // The engine heard the next words when it ended this sentence, so it is one.
            Sign::Weak if !segments[first].at_pause => Joint::Separate,
            Sign::Weak => Joint::Paragraph,
            Sign::Strong => {
                let was_asked = |line: &Line| {
                    matches!(line.translation, Translation::Asked | Translation::Done)
                };
                if was_asked(next) {
                    return Joint::Paragraph; // that translation is for the second part alone
                }
                if !was_asked(line) && !line.has_draft() {
                    return Joint::Sentence;
                }
                // What stands on the screen changes once at most.
                let before = self.sentence_until(index - 1);
                let has_changed = self.lines[before.clone()].iter().any(|it| it.has_changed);
                if has_changed || self.replaces(before).is_some() {
                    Joint::Paragraph
                } else {
                    Joint::Replaces
                }
            }
        }
    }

    /// The words of this line and of all before it that show together with it.
    fn words_until(&self, index: usize) -> usize {
        let count = |index: usize| {
            let english = self.lines[index].caption.english.as_str();
            english.split_whitespace().count()
        };
        let mut words = count(index);
        for index in (0..index).rev() {
            words += count(index);
            if words > MOST_WORDS || self.joint(index) == Joint::Separate {
                break;
            }
        }
        words
    }

    pub(super) fn english(&self, lines: Range<usize>) -> UserText {
        let mut parts = self.lines[lines].iter().map(|it| &it.caption.english);
        let first = parts.next().cloned().unwrap_or_default();
        parts.fold(first, |line, next| {
            joining::english(line.as_str(), next.as_str()).into()
        })
    }

    /// Brings what the views show up to date, from the first line that changed.
    pub(super) fn refresh(&mut self) {
        let from = mem::replace(&mut self.stale_from, usize::MAX);
        let finished = self.finished();
        while let Some(last) = self.entries.last() {
            let end = last.lines.end;
            let is_joined = end < finished && self.joint(end) != Joint::Separate;
            if end <= from && end <= finished && !is_joined {
                break;
            }
            self.entries.pop();
        }
        let mut start = self.entries.last().map_or(0, |last| last.lines.end);
        while start < finished {
            let mut end = start + 1;
            while end < finished && self.joint(end).is_one_sentence() {
                end += 1;
            }
            let is_whole = self.lines[end - 1].translation == Translation::Done;
            match self.replaces(start..end).filter(|_| !is_whole) {
                Some(rest) => {
                    self.show(start..rest);
                    self.show(rest..end);
                }
                None => self.show(start..end),
            }
            start = end;
        }
    }

    /// Adds these lines, which have one translation, to the last paragraph or as a new one.
    fn show(&mut self, lines: Range<usize>) {
        let own = &self.lines[lines.end - 1].caption;
        let vietnamese = own.vietnamese.clone();
        if self.joint(lines.start) != Joint::Separate
            && let Some(last) = self.entries.last()
            && let Some(vietnamese) = self.paragraph(&last.caption.vietnamese, &vietnamese)
        {
            let lines = last.lines.start..lines.end;
            let caption = self.joined(lines.clone(), vietnamese);
            self.entries.pop();
            self.entries.push(Entry { lines, caption });
            return;
        }
        let caption = if lines.len() == 1 {
            Arc::clone(own)
        } else {
            self.joined(lines.clone(), vietnamese)
        };
        self.entries.push(Entry { lines, caption });
    }

    fn joined(&self, lines: Range<usize>, vietnamese: Vietnamese) -> Arc<Caption> {
        let ids = self.lines[lines.clone()].iter().map(|it| it.caption.id);
        Arc::new(Caption {
            id: self.lines[lines.start].caption.id,
            joined: ids.skip(1).collect(),
            english: self.english(lines),
            vietnamese,
        })
    }

    /// The Vietnamese of two parts that show together, or nothing while the second one has none and
    /// still can get it.
    fn paragraph(&self, first: &Vietnamese, second: &Vietnamese) -> Option<Vietnamese> {
        let both = |first: &UserText, second: &UserText| {
            joining::vietnamese(first.as_str(), second.as_str()).into()
        };
        let is_english = |it: &Vietnamese| match it {
            Vietnamese::None => true,
            Vietnamese::Awaited => !self.translates(),
            Vietnamese::Partial(_) | Vietnamese::Text(_) => false,
        };
        match (first, second) {
            _ if !self.wants_vietnamese => Some(Vietnamese::None),
            (Vietnamese::Text(first), Vietnamese::Partial(second)) => {
                Some(Vietnamese::Partial(both(first, second)))
            }
            (Vietnamese::Text(first), Vietnamese::Text(second)) => {
                Some(Vietnamese::Text(both(first, second)))
            }
            _ if is_english(first) && is_english(second) => Some(Vietnamese::None),
            _ => None,
        }
    }
}
