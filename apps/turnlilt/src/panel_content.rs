//! What the live panel shows.

use std::fmt;

use turnlilt_core::answers::{AnswerView, SpeakingStyle};
use turnlilt_core::captions::CaptionView;
use turnlilt_core::{CaptionStyle, Opacity, TextSize};

use crate::controls::Icon;
use crate::meeting_text::{Controls, Panel};
use crate::messages;

/// Until the first line of a meeting.
pub const LISTENING: &str = "Captions appear here when someone in the call speaks.";
pub const NO_VIETNAMESE: &str = "Vietnamese isn’t available. Captions go on in English.";
pub const PREPARES: &str = "Getting Vietnamese ready…";
/// Under a sentence that shows in English meanwhile.
pub const WAITS: &str = "Waiting for Vietnamese…";

/// A button in the card of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerAction {
    Send,
    NotNow,
    Stop,
    Close,
    Style(SpeakingStyle),
    Copy,
    /// The source with this number.
    Source(usize),
}

/// The answers, as the panel shows them.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AnswerCard {
    /// Whether the user can ask about a sentence.
    pub is_possible: bool,
    pub view: AnswerView,
    /// How long the search has run.
    pub seconds: u64,
    /// The source that the user chose last is not in the project.
    pub source_missing: bool,
}

impl AnswerCard {
    /// What VoiceOver announces when this takes the place of `old`: an answer that is there now, or
    /// why there is none.
    pub fn news(&self, old: &Self) -> Option<String> {
        match (&self.view, &old.view) {
            (AnswerView::Ready { wording: new, .. }, AnswerView::Ready { wording: old, .. })
                if new == old =>
            {
                None
            }
            (
                AnswerView::Ready {
                    wording,
                    facts,
                    project,
                    ..
                },
                _,
            ) => {
                let state = messages::certainty(facts.certainty, project.as_str());
                Some(format!("{} {state}", wording.english.as_str()))
            }
            (
                AnswerView::Failed {
                    problem, delivery, ..
                },
                old,
            ) if self.view != *old => {
                let (why, sent) = (
                    messages::answer_problem(*problem),
                    messages::delivery(*delivery),
                );
                Some(format!("{why} {sent}"))
            }
            _ => None,
        }
    }
}

/// The captions, with what the user must know about the recording.
#[derive(Clone, PartialEq, Eq)]
pub struct Content {
    /// A hint, or a message, which is never cut off. Can be empty.
    pub context: String,
    /// Marks `context` as a message.
    pub icon: Option<Icon>,
    /// Empty when nothing records.
    pub captions: CaptionView,
    pub style: CaptionStyle,
    pub controls: Controls,
    /// Whether the microphone records. A static sign, not a level.
    pub microphone: bool,
    pub answer: AnswerCard,
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Content")
            .field("icon", &self.icon)
            .field("style", &self.style)
            .field("controls", &self.controls)
            .field("microphone", &self.microphone)
            .finish_non_exhaustive()
    }
}

impl Default for Content {
    fn default() -> Self {
        Self::new(
            CaptionView::default(),
            CaptionStyle::default(),
            Panel::default(),
        )
    }
}

impl Content {
    pub fn new(captions: CaptionView, style: CaptionStyle, meeting: Panel) -> Self {
        let mut message = meeting.message;
        let mut microphone = meeting.microphone;
        if message.is_none() && captions.says_unavailable && meeting.keeps_captions {
            message = Some((Icon::Warning, NO_VIETNAMESE.to_owned()));
            microphone = false;
        }
        let quiet = match (captions.prepares, captions.begun) {
            (true, _) => PREPARES,
            (false, true) => "",
            (false, false) => LISTENING,
        };
        let (icon, context) = match message {
            Some((icon, message)) => (Some(icon), message),
            None => (None, meeting.hint.unwrap_or_else(|| quiet.to_owned())),
        };
        Self {
            context,
            icon,
            captions: if meeting.keeps_captions {
                captions
            } else {
                CaptionView::default()
            },
            style,
            controls: meeting.controls,
            microphone,
            answer: AnswerCard::default(),
        }
    }

    /// What VoiceOver announces when this takes the place of `old`: a new message that is on the
    /// screen. Captions change all the time and would talk over the call. VoiceOver reads them when
    /// the user goes to them.
    pub fn news(&self, old: &Self, on_screen: bool) -> Option<&str> {
        let message = self.spoken();
        (on_screen && !message.is_empty() && message != old.spoken()).then_some(message)
    }

    /// The message, if there is one.
    pub fn spoken(&self) -> &str {
        if self.icon.is_some() {
            &self.context
        } else {
            ""
        }
    }
}

/// A change of one part of the style, from a button in the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleChange {
    Smaller,
    Larger,
    /// 100, 90, 80 and 100 percent again.
    NextOpacity,
    Vietnamese,
}

pub const SIZES: [TextSize; 4] = [TextSize::S, TextSize::M, TextSize::L, TextSize::XL];
pub const OPACITIES: [Opacity; 3] = [Opacity::Full, Opacity::Percent90, Opacity::Percent80];

pub fn smaller(size: TextSize) -> Option<TextSize> {
    SIZES.into_iter().rev().find(|other| *other < size)
}

pub fn larger(size: TextSize) -> Option<TextSize> {
    SIZES.into_iter().find(|other| *other > size)
}

/// "90%".
pub const fn percent(opacity: Opacity) -> &'static str {
    match opacity {
        Opacity::Full => "100%",
        Opacity::Percent90 => "90%",
        Opacity::Percent80 => "80%",
    }
}

pub fn changed(style: CaptionStyle, change: StyleChange) -> CaptionStyle {
    match change {
        StyleChange::Smaller => CaptionStyle {
            size: smaller(style.size).unwrap_or(style.size),
            ..style
        },
        StyleChange::Larger => CaptionStyle {
            size: larger(style.size).unwrap_or(style.size),
            ..style
        },
        StyleChange::NextOpacity => {
            let at = OPACITIES.iter().position(|it| *it == style.opacity);
            CaptionStyle {
                opacity: OPACITIES[at.map_or(0, |at| (at + 1) % OPACITIES.len())],
                ..style
            }
        }
        StyleChange::Vietnamese => CaptionStyle {
            vietnamese: !style.vietnamese,
            ..style
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use turnlilt_core::answers::{AnswerProblem, Certainty, Delivery, Facts, Wording};
    use turnlilt_core::captions::{Caption, CaptionId, Vietnamese};
    use turnlilt_core::transcript::SegmentId;

    use super::*;

    fn shown() -> CaptionView {
        CaptionView {
            sentences: vec![Arc::new(Caption {
                id: CaptionId {
                    segment: SegmentId(1),
                    sentence: 0,
                },
                joined: Vec::new(),
                english: "One.".into(),
                vietnamese: Vietnamese::Text("Một.".into()),
            })],
            live: 0..1,
            begun: true,
            ..CaptionView::default()
        }
    }

    fn recording() -> Panel {
        Panel {
            keeps_captions: true,
            microphone: true,
            ..Panel::default()
        }
    }

    #[test]
    fn the_hint_waits_for_the_first_line_only() {
        let content = |view| Content::new(view, CaptionStyle::default(), recording());
        let nothing = CaptionView::default();
        assert_eq!(content(nothing.clone()).context, LISTENING);
        let prepares = CaptionView {
            prepares: true,
            ..shown()
        };
        assert_eq!(content(prepares).context, PREPARES);
        assert_eq!(content(shown()).context, "");
        let cleared = CaptionView {
            begun: true,
            ..nothing
        };
        assert_eq!(
            content(cleared).context,
            "",
            "a pause in the call says nothing"
        );
    }

    #[test]
    fn captions_are_never_announced_but_messages_are() {
        let content = |view, panel| Content::new(view, CaptionStyle::default(), panel);
        assert_eq!(content(shown(), recording()).spoken(), "");
        let unavailable = || CaptionView {
            says_unavailable: true,
            ..shown()
        };
        let told = content(unavailable(), recording());
        assert_eq!(told.spoken(), NO_VIETNAMESE);
        assert!(told.captions.live == (0..1) && !told.microphone);
        let quiet = content(shown(), recording());
        assert_eq!(told.news(&quiet, true), Some(NO_VIETNAMESE));
        assert_eq!(told.news(&quiet, false), None, "nobody sees it");
        assert_eq!(quiet.news(&told, true), None);
        let next = CaptionView {
            live: 0..0,
            ..unavailable()
        };
        let next = content(next, recording());
        assert_eq!(next.news(&told, true), None, "only the caption changed");
        let lost = Panel {
            message: Some((Icon::Warning, "Microphone disconnected.".to_owned())),
            ..recording()
        };
        assert_eq!(
            content(unavailable(), lost).spoken(),
            "Microphone disconnected.",
            "the recording comes first"
        );
        let saving = Panel {
            message: Some((Icon::Busy, "Saving…".to_owned())),
            keeps_captions: false,
            ..recording()
        };
        assert_eq!(
            content(unavailable(), saving).captions,
            CaptionView::default()
        );
    }

    #[test]
    fn an_answer_is_announced_once() {
        let ready = |english: &str, next| AnswerCard {
            view: AnswerView::Ready {
                sentence: "How many?".into(),
                project: "Parcel tracker".into(),
                facts: Arc::new(Facts {
                    meant: "How many?".into(),
                    certainty: Certainty::NotFound,
                    points: Vec::new(),
                    proofs: Vec::new(),
                }),
                wording: Wording {
                    style: SpeakingStyle::Natural,
                    english: english.into(),
                    vietnamese: "Ba.".into(),
                },
                next,
                style_failed: false,
            },
            ..AnswerCard::default()
        };
        let (none, three) = (AnswerCard::default(), ready("Three.", None));
        let said = Some("Three. Not found in Parcel tracker".to_owned());
        assert_eq!(three.news(&none), said);
        let changes = ready("Three.", Some(SpeakingStyle::Casual));
        assert_eq!(changes.news(&three), None, "the same words");
        assert!(ready("Just three.", None).news(&changes).is_some());
        assert_eq!(none.news(&three), None);
        let failed = AnswerCard {
            view: AnswerView::Failed {
                sentence: "How many?".into(),
                problem: AnswerProblem::SignedOut,
                delivery: Delivery::NotSent,
            },
            ..AnswerCard::default()
        };
        let why =
            "Claude Code is signed out. Sign in there, then try again. This request wasn’t sent.";
        assert_eq!(failed.news(&none).as_deref(), Some(why));
        assert_eq!(failed.news(&failed), None);
    }

    #[test]
    fn each_button_changes_one_part_of_the_style() {
        let start = CaptionStyle::default();
        let mut style = start;
        for expected in [TextSize::L, TextSize::XL, TextSize::XL] {
            style = changed(style, StyleChange::Larger);
            assert_eq!(style.size, expected);
        }
        for expected in [TextSize::L, TextSize::M, TextSize::S, TextSize::S] {
            style = changed(style, StyleChange::Smaller);
            assert_eq!(style.size, expected);
        }
        style = start;
        for expected in ["90%", "80%", "100%"] {
            style = changed(style, StyleChange::NextOpacity);
            assert_eq!(percent(style.opacity), expected);
        }
        assert_eq!(style, start);
        assert!(!changed(start, StyleChange::Vietnamese).vietnamese);
    }
}
