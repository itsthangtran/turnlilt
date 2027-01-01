use super::{
    CaptionId, Captions, Line, Source, Translation, context_before, joining, last_lines,
    sentences::FEWEST_WORDS, words,
};
use std::time::Instant;

use crate::UserText;
use crate::caption::TranslationRequest;
use crate::transcript::{Segment, SegmentId};

/// The open line at a pause, with what it goes on from.
#[derive(Debug)]
pub struct Candidate {
    line: CaptionId,
    text: UserText,
    context: Vec<(Source, UserText)>,
}

#[derive(Debug)]
pub struct Early {
    segment: SegmentId,
    text: UserText,
    answer: Answer,
}

#[derive(Debug)]
enum Answer {
    Running(Option<UserText>),
    Whole(UserText),
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    Same,
    Draft,
    Other,
}

const MADE_UP_FIRST_WORDS: [&str; 3] = ["but", "and", "so"];

const NUMBERS_FROM_ZERO: [&str; 21] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

fn in_digits(mut words: Vec<String>) -> Vec<String> {
    for word in &mut words {
        if let Some(value) = NUMBERS_FROM_ZERO.iter().position(|it| it == word) {
            *word = value.to_string();
        }
    }
    words
}

fn fit(asked: &UserText, line: &UserText) -> Fit {
    let (asked, line) = (words(asked.as_str()), words(line.as_str()));
    if asked == line {
        return Fit::Same;
    }
    let (asked, line) = (in_digits(asked), in_digits(line));
    match asked.split_first() {
        _ if asked == line => Fit::Draft,
        Some((first, rest)) if MADE_UP_FIRST_WORDS.contains(&first.as_str()) && rest == line => {
            Fit::Draft
        }
        _ => Fit::Other,
    }
}

impl Captions {
    const fn is_early_running(&self) -> bool {
        matches!(
            self.early,
            Some(Early {
                answer: Answer::Running(_),
                ..
            })
        )
    }

    pub(super) fn look_ahead(&mut self, segments: &[Segment]) {
        let candidate = self.candidate(segments);
        if self.is_early_running() {
            let skipped = candidate.map(|it| it.text);
            self.tried_early = skipped.or(self.tried_early.take());
            self.candidate = None;
        } else {
            self.candidate = candidate;
        }
    }

    fn candidate(&self, segments: &[Segment]) -> Option<Candidate> {
        let of_call = |it: &Segment| it.source == Source::SystemAudio;
        let place = segments.iter().rposition(of_call)?;
        let segment = &segments[place];
        let index = self.lines.len().checked_sub(1)?;
        let line = &self.lines[index];
        let is_open = line.caption.id.segment == segment.id && !line.is_finished();
        let english = line.caption.english.as_str();
        if !segment.at_pause
            || !is_open
            || !joining::has_end(english)
            || words(english).len() < FEWEST_WORDS
        {
            return None;
        }
        let mut start = index;
        if index > 0 && self.judge(index, segments).is_one_sentence() {
            start = self.sentence_until(index - 1).start;
        }
        let text = self.english(start..index + 1);
        if (self.tried_early.as_ref()).is_some_and(|tried| fit(tried, &text) == Fit::Same) {
            return None;
        }
        let context = if start < index {
            self.lines[start].context.clone()
        } else {
            let of_segment = |it: &&Line| it.caption.id.segment == segment.id;
            let count = self.lines[..index].iter().rev().take_while(of_segment);
            let before = &self.lines[index - count.count()..index];
            last_lines(&context_before(&segments[..place]), before)
        };
        let line = line.caption.id;
        Some(Candidate {
            line,
            text,
            context,
        })
    }

    pub(super) fn ask_early(&mut self) -> Option<TranslationRequest> {
        if !self.translates() || self.prepares {
            return None;
        }
        let Candidate {
            line,
            text,
            context,
        } = self.candidate.take()?;
        self.tried_early = Some(text.clone());
        self.early = Some(Early {
            segment: line.segment,
            text: text.clone(),
            answer: Answer::Running(None),
        });
        self.request(line, None, text, context)
    }

    pub(super) fn keep_early(&mut self, text: Option<UserText>, is_over: bool) {
        let may_be_untried = self.unavailable;
        let Some(Early { answer, .. }) = self
            .early
            .as_mut()
            .filter(|it| matches!(it.answer, Answer::Running(_)))
        else {
            return;
        };
        match text {
            Some(text) if is_over => *answer = Answer::Whole(text),
            Some(text) => *answer = Answer::Running(Some(text)),
            None if is_over && may_be_untried => self.early = None,
            None if is_over => *answer = Answer::Failed,
            None => {}
        }
    }

    pub(super) fn confirm(&mut self, from: usize, now: Instant) {
        for index in from..self.lines.len() {
            let Some(early) = &self.early else { return };
            let line = &self.lines[index];
            let is_new = line.is_finished()
                && line.translation == Translation::Open
                && line.counted_tries == 0
                && !line.has_draft()
                && line.caption.id.segment >= early.segment
                && !self.is_covered_by_a_later_line(index);
            if !is_new {
                continue;
            }
            let id = line.caption.id;
            let fit = fit(&early.text, &self.english(self.sentence_until(index)));
            let is_draft = fit == Fit::Draft;
            let is_used = fit == Fit::Same || is_draft && !self.is_replacement(index);
            let Some(early) = self.early.take().filter(|_| is_used) else {
                return;
            };
            self.lines[index].translation = Translation::Asked;
            match early.answer {
                Answer::Running(text) => {
                    if let Some(asked) = &mut self.asked {
                        (asked.confirmed_line, asked.is_draft) = (Some(id), is_draft);
                    }
                    self.take(index, text, false, is_draft, now);
                }
                Answer::Whole(text) => self.take(index, Some(text), true, is_draft, now),
                Answer::Failed => self.take(index, None, true, is_draft, now),
            }
            return;
        }
    }
}
