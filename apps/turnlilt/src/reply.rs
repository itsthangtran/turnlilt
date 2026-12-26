//! What the live panel shows.

use std::fmt;

use crate::controls::Icon;
use crate::meeting_text::{Controls, Panel};

/// One to three sentences, each split at natural pauses.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub context: String,
    pub sentences: Vec<Vec<String>>,
}

/// Without the texts, because they can name a meeting or say what was said in it.
impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply").finish_non_exhaustive()
    }
}

impl Reply {
    pub fn new(context: &str, sentences: &[&[&str]]) -> Self {
        let owned = |phrases: &&[&str]| phrases.iter().map(|&phrase| phrase.to_owned()).collect();
        Self {
            context: context.to_owned(),
            sentences: sentences.iter().map(owned).collect(),
        }
    }

    pub fn listening() -> Self {
        Self::new(
            "Suggestions appear here when there’s something useful to say.",
            &[],
        )
    }
}

/// A reply, with what the user must know about the recording.
#[derive(Clone, PartialEq, Eq)]
pub struct Content {
    /// The heading of the reply, or a message, which is never cut off.
    pub context: String,
    /// Marks `context` as a message.
    pub icon: Option<Icon>,
    pub sentences: Vec<Vec<String>>,
    pub controls: Controls,
    /// Whether the microphone records. A static sign, not a level.
    pub microphone: bool,
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Content")
            .field("icon", &self.icon)
            .field("controls", &self.controls)
            .field("microphone", &self.microphone)
            .finish_non_exhaustive()
    }
}

impl Content {
    pub fn new(reply: &Reply, meeting: Panel) -> Self {
        let (icon, context) = match meeting.message {
            Some((icon, message)) => (Some(icon), message),
            None => (None, meeting.hint.unwrap_or_else(|| reply.context.clone())),
        };
        Self {
            context,
            icon,
            sentences: if meeting.keeps_reply {
                reply.sentences.clone()
            } else {
                Vec::new()
            },
            controls: meeting.controls,
            microphone: meeting.microphone,
        }
    }

    /// What VoiceOver announces when this appears: a message and a reply, but not a mere heading.
    /// Without pauses at the line breaks.
    pub fn spoken(&self) -> String {
        let message = self.icon.map(|_| self.context.clone());
        let sentences = self.sentences.iter().map(|phrases| phrases.join(" "));
        message
            .into_iter()
            .chain(sentences)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl From<Reply> for Content {
    /// Without a real recording.
    fn from(reply: Reply) -> Self {
        Self {
            context: reply.context,
            icon: None,
            sentences: reply.sentences,
            controls: Controls::Meeting,
            microphone: false,
        }
    }
}
