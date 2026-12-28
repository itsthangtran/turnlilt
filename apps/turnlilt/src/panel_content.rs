//! What the live panel shows.

use std::borrow::Cow;
use std::fmt;

use turnlilt_core::captions::{Caption, CaptionView};
use turnlilt_core::{CaptionStyle, Opacity, TextSize};

use crate::controls::Icon;
use crate::meeting_text::{Controls, Panel};

/// Until the first line of a meeting.
pub const LISTENING: &str = "Captions appear here when someone in the call speaks.";
pub const NO_VIETNAMESE: &str = "Vietnamese isn’t available. Captions go on in English.";
pub const PREPARES: &str = "Getting Vietnamese ready…";

/// A caption, with what the user must know about the recording.
#[derive(Clone, PartialEq, Eq)]
pub struct Content {
    /// A hint, or a message, which is never cut off. Can be empty.
    pub context: String,
    /// Marks `context` as a message.
    pub icon: Option<Icon>,
    pub caption: Option<Caption>,
    pub style: CaptionStyle,
    pub controls: Controls,
    /// Whether the microphone records. A static sign, not a level.
    pub microphone: bool,
}

/// Without the texts, because they can name a meeting or say what was said in it.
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
            microphone = false; // the message takes its place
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
            caption: captions.caption.filter(|_| meeting.keeps_captions),
            style,
            controls: meeting.controls,
            microphone,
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

/// The text, or "…" and the longest end of it that fits, from the start of a word if possible. The
/// newest words are the ones to read.
pub fn keep_end(text: &str, fits: impl Fn(&str) -> bool) -> Cow<'_, str> {
    if fits(text) {
        return Cow::Borrowed(text);
    }
    let shortened = |start: usize| format!("…{}", &text[start..]);
    let longest = |starts: &[usize]| {
        let first = starts.partition_point(|start| !fits(&shortened(*start)));
        starts.get(first).copied()
    };
    let words = text.match_indices(char::is_whitespace);
    let words: Vec<_> = words.map(|(space, found)| space + found.len()).collect();
    let words: Vec<_> = words.into_iter().filter(|it| *it < text.len()).collect();
    let start = longest(&words).or_else(|| {
        // One word that is too long for the panel.
        let letters: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
        longest(&letters)
    });
    Cow::Owned(shortened(start.unwrap_or(text.len())))
}

#[cfg(test)]
mod tests {
    use turnlilt_core::captions::Vietnamese;

    use super::*;

    fn shown() -> CaptionView {
        CaptionView {
            caption: Some(Caption {
                english: "One.".into(),
                vietnamese: Vietnamese::Text("Một.".into()),
            }),
            says_unavailable: false,
            prepares: false,
            begun: true,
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
    fn a_long_text_keeps_its_end_from_the_start_of_a_word() {
        let at_most = |limit: usize| move |text: &str| text.chars().count() <= limit;
        assert_eq!(keep_end("one two", at_most(7)), "one two");
        assert_eq!(keep_end("one two three", at_most(12)), "…two three");
        assert_eq!(keep_end("one two three", at_most(8)), "…three");
        assert_eq!(keep_end("ngân sách được duyệt", at_most(11)), "…được duyệt");
        assert_eq!(keep_end("orders-v2-rollback", at_most(9)), "…rollback");
        assert_eq!(keep_end("one two three ", at_most(8)), "…three ");
        assert_eq!(keep_end("anything", |_| false), "…");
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
        assert!(told.caption.is_some() && !told.microphone);
        let quiet = content(shown(), recording());
        assert_eq!(told.news(&quiet, true), Some(NO_VIETNAMESE));
        assert_eq!(told.news(&quiet, false), None, "nobody sees it");
        assert_eq!(quiet.news(&told, true), None);
        let next = CaptionView {
            caption: None,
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
        assert_eq!(content(unavailable(), saving).caption, None);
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
