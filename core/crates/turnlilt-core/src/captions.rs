//! Which line of the call the captions show, with its translation, and for how long.
//!
//! [`Captions`] has no clock and does no I/O. The client gives it the transcript, what the
//! translator says and the time, and shows what [`Captions::view`] answers. English and Vietnamese
//! in one view always belong to the same line.

use std::mem;
use std::time::{Duration, Instant};

use crate::UserText;
use crate::caption::{CONTEXT_LINES, LineId, TranslationEvent, TranslationRequest};
use crate::session::{Generation, Source};
use crate::transcript::{Segment, SegmentId, TranscriptView};

/// How long a translated line stays while the next one has no translation yet.
pub const HOLD: Duration = Duration::from_millis(2500);
/// Captions leave this long after their last change.
pub const CLEAR: Duration = Duration::from_secs(5);
/// How long the client says that there is no translation. Once for each meeting.
pub const NOTICE: Duration = Duration::from_secs(10);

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

#[derive(Debug)]
struct Line {
    segment: SegmentId,
    text: UserText,
    is_final: bool,
    began: Instant,
    /// The line before was still on the screen when this one began, so it may stay for a while.
    follows: bool,
    translation: Translation,
}

/// What the view showed last, to notice a change.
type Seen = (SegmentId, UserText, Option<UserText>);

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
    /// The newest two lines of the call, oldest first. An older one never shows again.
    lines: Vec<Line>,
    /// The newest line that was given to the translator.
    asked: Option<SegmentId>,
    wants_vietnamese: bool,
    /// The translator said that it cannot work.
    unavailable: bool,
    notice: Notice,
    seen: Option<Seen>,
    changed: Option<Instant>,
    /// Only the setting changed since the last view. That brings no caption back.
    setting_changed: bool,
}

impl Captions {
    /// Whether the user wants the translation.
    pub fn set_vietnamese(&mut self, wanted: bool) {
        self.setting_changed |= self.wants_vietnamese != wanted;
        self.wants_vietnamese = wanted;
    }

    /// Takes the newest transcript, and answers with the line to translate now, if there is one.
    /// Each line is asked for once.
    pub fn follow(
        &mut self,
        generation: Generation,
        transcript: Option<&TranscriptView>,
        now: Instant,
    ) -> Option<TranslationRequest> {
        if self.generation != Some(generation) {
            let (wants_vietnamese, unavailable) = (self.wants_vietnamese, self.unavailable);
            *self = Self {
                generation: Some(generation),
                wants_vietnamese,
                unavailable,
                notice: if unavailable {
                    Notice::Due
                } else {
                    Notice::NotNeeded
                },
                ..Self::default()
            };
        }
        let segments = transcript.map_or(&[][..], |transcript| &transcript.segments);
        self.take(segments, now);
        if !self.wants_vietnamese {
            return None;
        }
        let line = self.lines.iter_mut().rev().find(|line| line.is_final)?;
        if line.translation != Translation::Open || self.asked >= Some(line.segment) {
            return None;
        }
        self.asked = Some(line.segment);
        line.translation = Translation::Asked;
        Some(TranslationRequest {
            line: LineId {
                generation,
                source: Source::SystemAudio,
                segment: line.segment,
            },
            text: line.text.clone(),
            context: context(segments, line.segment),
        })
    }

    fn take(&mut self, segments: &[Segment], now: Instant) {
        let mut of_call = segments
            .iter()
            .rev()
            .filter(|segment| segment.source == Source::SystemAudio);
        let (newest, before) = (of_call.next(), of_call.next());
        let on_screen = self.is_on_screen(now);
        let mut old = mem::take(&mut self.lines);
        for segment in before.into_iter().chain(newest) {
            let known = old.iter().position(|line| line.segment == segment.id);
            let mut line = match known {
                Some(index) => old.swap_remove(index),
                None => Line {
                    segment: segment.id,
                    text: UserText::default(),
                    is_final: false,
                    began: now,
                    follows: on_screen,
                    translation: Translation::Open,
                },
            };
            if line.text != segment.text {
                line.text = segment.text.clone();
                if line.translation != Translation::Open {
                    line.translation = Translation::Missing; // it would be of other words
                }
            }
            line.is_final = segment.is_final;
            self.lines.push(line);
        }
    }

    /// Takes what the translator says. An answer for a line that is gone changes nothing.
    pub fn hear(&mut self, event: TranslationEvent, now: Instant) {
        let (id, translation) = match event {
            TranslationEvent::Ready => {
                self.unavailable = false;
                if matches!(self.notice, Notice::Due) {
                    self.notice = Notice::NotNeeded;
                }
                return;
            }
            TranslationEvent::Unavailable(_) => return self.set_unavailable(),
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
        let mut lines = self.lines.iter_mut();
        if let Some(line) = lines.find(|line| line.segment == id.segment)
            && line.translation == Translation::Asked
        {
            line.translation = translation;
        }
    }

    /// There is no translator, or it stopped working.
    pub fn set_unavailable(&mut self) {
        self.unavailable = true;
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
            begun: self.changed.is_some(),
        };
        (view, change.into_iter().chain(notice_ends).min())
    }

    fn caption(&mut self, now: Instant) -> (Option<Caption>, Option<Instant>) {
        let on_screen = self.is_on_screen(now);
        let only_setting = mem::take(&mut self.setting_changed);
        let Some((line, held_until)) = self.pick(now) else {
            self.seen = None;
            return (None, None);
        };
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
        let caption = Caption {
            english: line.text.clone(),
            vietnamese,
        };
        let seen = Some((line.segment, line.text.clone(), translated));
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
    fn pick(&self, now: Instant) -> Option<(&Line, Option<Instant>)> {
        let newest = self.lines.last()?;
        if let [before, _] = &self.lines[..]
            && self.wants_vietnamese
            && newest.follows
            && !matches!(newest.translation, Translation::Done { .. })
            && let Translation::Done { at, .. } = before.translation
            // Later than that, going back to the older line would confuse.
            && at < newest.began + HOLD
        {
            let until = newest.began.max(at) + HOLD;
            if now < until {
                return Some((before, Some(until)));
            }
        }
        Some((newest, None))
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

/// The finished lines before this one, from both sides.
fn context(segments: &[Segment], line: SegmentId) -> Vec<(Source, UserText)> {
    let before = segments.iter().take_while(|segment| segment.id != line);
    let finished: Vec<_> = before.filter(|segment| segment.is_final).collect();
    let newest = finished.len().saturating_sub(CONTEXT_LINES);
    let texts = finished[newest..].iter();
    texts
        .map(|segment| (segment.source, segment.text.clone()))
        .collect()
}

#[cfg(test)]
mod tests;
