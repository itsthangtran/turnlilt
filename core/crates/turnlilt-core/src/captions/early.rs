//! A translation that is asked for in the first moment of a pause, before it is sure that the
//! sentence has ended there.
//!
//! The answer stays in here, so nothing outside can show, read out or log it. It becomes the
//! translation of a line once a finished line has the same words. If only its first word was made up, it
//! shows until there is one for the right words. With other words it is dropped.

use super::{
    CaptionId, Captions, Line, Source, Translation, context_before, joining, last_lines, words,
};
use std::time::Instant;

use crate::UserText;
use crate::caption::TranslationRequest;
use crate::transcript::{Segment, SegmentId};

/// A shorter sentence joins the next one, so it is not whole yet.
const FEWEST_WORDS: usize = 4;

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
    /// The translator tried it and gave nothing.
    Failed,
}

/// How the words that were asked for early go with those of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    Same,
    /// Only a made-up first word is gone, or a small number is written in another form. The answer is
    /// good enough until there is one for the right words.
    Draft,
    Other,
}

/// The engine often begins a text with one of them that nobody said, and drops it later.
const MADE_UP: [&str; 3] = ["but", "and", "so"];

/// The place of each is its value.
const NUMBERS: [&str; 21] = [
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

/// Writes small numbers in digits. The engine does so in one text and not in the next. That is not
/// always the same, as in "no one", so it counts only for a draft.
fn in_digits(mut words: Vec<String>) -> Vec<String> {
    for word in &mut words {
        if let Some(value) = NUMBERS.iter().position(|it| it == word) {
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
        Some((first, rest)) if MADE_UP.contains(&first.as_str()) && rest == line => Fit::Draft,
        _ => Fit::Other,
    }
}

impl Captions {
    /// Whether the last request is for words that nobody has confirmed.
    const fn is_early_running(&self) -> bool {
        matches!(
            self.early,
            Some(Early {
                answer: Answer::Running(_),
                ..
            })
        )
    }

    /// Looks for a sentence that seems to end at a pause of the speaker.
    pub(super) fn look_ahead(&mut self, segments: &[Segment]) {
        let candidate = self.candidate(segments);
        if self.is_early_running() {
            // This pause gets none, so that a finished line never waits for two of them.
            let skipped = candidate.map(|it| it.text);
            self.tried = skipped.or(self.tried.take());
            self.candidate = None;
        } else {
            self.candidate = candidate;
        }
    }

    fn candidate(&self, segments: &[Segment]) -> Option<Candidate> {
        let of_call = |it: &Segment| it.source == Source::SystemAudio;
        let place = segments.iter().rposition(of_call)?;
        let segment = &segments[place];
        let index = self.finished();
        let line = self.lines.get(index)?;
        let is_open = line.caption.id.segment == segment.id && !segment.is_final;
        let english = line.caption.english.as_str();
        if !segment.at_pause
            || !is_open
            || !joining::has_end(english)
            || words(english).len() < FEWEST_WORDS
        {
            return None;
        }
        let mut start = index;
        // With the first part of the sentence, if a pause cut it before.
        if index > 0 && self.judge(index, segments).is_one_sentence() {
            start = self.sentence_until(index - 1).start;
        }
        let text = self.english(start..index + 1);
        if (self.tried.as_ref()).is_some_and(|tried| fit(tried, &text) == Fit::Same) {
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

    /// Asks for the candidate. Only for when no finished line waits.
    pub(super) fn ask_early(&mut self) -> Option<TranslationRequest> {
        if !self.translates() || self.prepares {
            return None;
        }
        let Candidate {
            line,
            text,
            context,
        } = self.candidate.take()?;
        self.tried = Some(text.clone());
        self.early = Some(Early {
            segment: line.segment,
            text: text.clone(),
            answer: Answer::Running(None),
        });
        self.request(line, None, text, context)
    }

    /// Keeps the answer to an early request. `None` as the text means that there is none.
    pub(super) fn keep_early(&mut self, text: Option<UserText>, is_over: bool) {
        // Without a running one, this is the end of a request whose words are gone.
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
            None if is_over && self.unavailable => self.early = None, // perhaps not tried at all
            None if is_over => *answer = Answer::Failed,
            None => {}
        }
    }

    /// Gives a newly finished line the early answer for its words, or drops that answer.
    pub(super) fn confirm(&mut self, from: usize, now: Instant) {
        for index in from..self.finished() {
            let Some(early) = &self.early else { return };
            let line = &self.lines[index];
            let is_new = line.is_finished()
                && line.translation == Translation::Open
                && line.tries == 0
                && !line.has_draft()
                && line.caption.id.segment >= early.segment
                && !self.is_covered(index);
            if !is_new {
                continue;
            }
            let id = line.caption.id;
            let fit = fit(&early.text, &self.english(self.sentence_until(index)));
            let is_draft = fit == Fit::Draft;
            // The sentence before it shows a translation already, which changes once at most.
            let is_used = fit == Fit::Same || is_draft && !self.is_replacement(index);
            let Some(early) = self.early.take().filter(|_| is_used) else {
                return; // a running one ends unseen
            };
            self.lines[index].translation = Translation::Asked;
            match early.answer {
                Answer::Running(text) => {
                    if let Some(asked) = &mut self.asked {
                        (asked.line, asked.is_draft) = (Some(id), is_draft);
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
