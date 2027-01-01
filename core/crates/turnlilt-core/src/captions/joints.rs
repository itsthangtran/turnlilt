use std::{mem, ops::Range, sync::Arc};

use super::CaptionId;
use super::{Caption, Captions, Line, Translation, Vietnamese, joining};
use crate::UserText;
use crate::session::Source;
use crate::transcript::Segment;

const LONGEST_JOINED_PAUSE_NS: i64 = 3_000_000_000;
const MOST_JOINED_WORDS: usize = 60;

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
        match self
            .lines
            .get(index)
            .and_then(|line| line.joint_to_line_before)
        {
            Some((id, joint)) if before == Some(id) => joint,
            _ => Joint::Separate,
        }
    }

    pub(super) fn sentence_until(&self, index: usize) -> Range<usize> {
        let mut start = index;
        while self.joint(start).is_one_sentence() {
            start -= 1;
        }
        start..index + 1
    }

    fn replacement_begins_at(&self, lines: Range<usize>) -> Option<usize> {
        let mut later = lines.skip(1);
        later.find(|index| self.joint(*index) == Joint::Replaces)
    }

    pub(super) fn is_replacement(&self, line: usize) -> bool {
        self.replacement_begins_at(self.sentence_until(line))
            .is_some()
    }

    pub(super) fn is_covered_by_a_later_line(&self, index: usize) -> bool {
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

    pub(super) fn split_sentence(&mut self, line: usize) {
        let first = self
            .replacement_begins_at(self.sentence_until(line))
            .unwrap_or(line);
        if self.joint(first).is_one_sentence()
            && let Some((_, joint)) = &mut self.lines[first].joint_to_line_before
        {
            *joint = Joint::Paragraph;
        }
    }

    pub(super) fn join_lines(&mut self, from: usize, segments: &[Segment]) {
        let mut is_stale = false;
        for index in from.max(1)..self.lines.len() {
            let before = self.lines[index - 1].caption.id;
            let joint = self.lines[index].joint_to_line_before;
            let is_known = joint.is_some_and(|(id, _)| id == before);
            let is_part = joint.is_some_and(|(_, joint)| joint.is_one_sentence());
            is_stale = is_part && (is_stale || !is_known);
            if is_stale {
                let line = &mut self.lines[index];
                line.reopen();
                let id = line.caption.id;
                if let Some(asked) = self
                    .asked
                    .as_mut()
                    .filter(|it| it.confirmed_line == Some(id))
                {
                    asked.confirmed_line = None;
                }
            }
            let are_finished = self.lines[index - 1..=index].iter().all(Line::is_finished);
            if !is_known && are_finished {
                let joint = self.judge(index, segments);
                self.lines[index].joint_to_line_before = Some((before, joint));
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
        if pause > LONGEST_JOINED_PAUSE_NS
            || between.any(|it| is_answer(it) && has_words(it))
            || self.words_shown_until(index) > MOST_JOINED_WORDS
        {
            return Joint::Separate;
        }
        if !joining::goes_on(line.caption.english.as_str(), next.caption.english.as_str()) {
            return Joint::Separate;
        }
        let was_asked =
            |line: &Line| matches!(line.translation, Translation::Asked | Translation::Done);
        if was_asked(next) {
            return Joint::Paragraph;
        }
        if !was_asked(line) && !line.has_draft() {
            return Joint::Sentence;
        }
        let before = self.sentence_until(index - 1);
        let has_changed_once = self.lines[before.clone()]
            .iter()
            .any(|it| it.has_changed_once);
        if has_changed_once || self.replacement_begins_at(before).is_some() {
            Joint::Paragraph
        } else {
            Joint::Replaces
        }
    }

    fn words_shown_until(&self, index: usize) -> usize {
        let count = |index: usize| {
            let english = self.lines[index].caption.english.as_str();
            english.split_whitespace().count()
        };
        let mut words = count(index);
        for index in (0..index).rev() {
            words += count(index);
            if words > MOST_JOINED_WORDS || self.joint(index) == Joint::Separate {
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

    pub(super) fn refresh(&mut self) {
        let from = mem::replace(&mut self.stale_from, usize::MAX);
        let finished = self.count_before_first_open();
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
            match self.replacement_begins_at(start..end).filter(|_| !is_whole) {
                Some(rest) => {
                    self.show(start..rest);
                    self.show(rest..end);
                }
                None => self.show(start..end),
            }
            start = end;
        }
    }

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
