//! A whole note as text, to copy it or to save it in a file. English and its Vietnamese always stay
//! together. Pure.

use crate::meeting_text;
use crate::note::{Clock, Content, Message, Row, SpeechState, gap_text, speaker, unmarked_text};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Plain,
    Markdown,
}

impl Format {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Plain => "txt",
            Self::Markdown => "md",
        }
    }
}

/// `line` says when the meeting was. `message` says what is missing.
pub fn text(
    format: Format,
    title: &str,
    line: &str,
    message: Option<&Message>,
    rows: &[Row],
    clock: &Clock,
) -> String {
    let mark = |words: &str| match format {
        Format::Plain => words.to_owned(),
        Format::Markdown => escaped(words),
    };
    let mut blocks = vec![
        match format {
            Format::Plain => title.to_owned(),
            Format::Markdown => format!("# {}", mark(title)),
        },
        mark(line),
    ];
    if let Some(message) = message {
        let detail = message.detail.as_deref();
        let words = [Some(message.title.as_str()), detail].into_iter().flatten();
        blocks.push(mark(&words.collect::<Vec<_>>().join(" ")));
    }
    // A speaker stands right above the words in a text file, and above a paragraph in Markdown.
    let mut speaks = String::new();
    for row in rows {
        match &row.content {
            Content::Speaker { source, at } => {
                let (name, at) = (speaker(*source), meeting_text::clock(*at));
                speaks = match format {
                    Format::Plain => format!("{at} {name}\n"),
                    Format::Markdown => format!("**{name}** · {at}\n\n"),
                };
            }
            Content::Speech {
                settled,
                text,
                vietnamese,
                state,
            } => {
                let mut block = std::mem::take(&mut speaks);
                if let Some(settled) = settled {
                    block += &mark(settled.as_str());
                    block.push(' ');
                }
                block += &mark(text.as_str());
                if *state == SpeechState::Unconfirmed {
                    block += " (Not confirmed)";
                }
                if let Some(vietnamese) = vietnamese {
                    block += match format {
                        Format::Plain => "\n",
                        Format::Markdown => "\n\n> ",
                    };
                    block += &mark(vietnamese.as_str());
                }
                blocks.push(block);
            }
            Content::Gap(gap) => blocks.push(aside(format, &gap_text(gap, clock))),
            Content::Unmarked(gaps) => blocks.push(aside(format, &unmarked_text(gaps))),
        }
    }
    blocks.join("\n\n") + "\n"
}

/// What nobody said.
fn aside(format: Format, words: &str) -> String {
    match format {
        Format::Plain => format!("[{words}]"),
        Format::Markdown => format!("*{}*", escaped(words)),
    }
}

/// Shows these words as they are, whatever signs they have.
fn escaped(words: &str) -> String {
    let mut text = String::with_capacity(words.len());
    for (index, word) in words.char_indices() {
        let begins = index == 0 && matches!(word, '-' | '+' | '#' | '=' | '~');
        let number = &words[..index];
        let lists = matches!(word, '.' | ')')
            && !number.is_empty()
            && number.bytes().all(|it| it.is_ascii_digit());
        if begins || lists || "\\`*_[]<>|&".contains(word) {
            text.push('\\');
        }
        text.push(word);
    }
    text
}

/// A name for the file that macOS and other systems take.
pub fn file_name(title: &str, format: Format) -> String {
    let allowed = |it: char| match it {
        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
        it if it.is_control() => ' ',
        it => it,
    };
    let name: String = title.chars().map(allowed).take(80).collect();
    let name = name.trim().trim_start_matches('.').trim_start();
    let name = if name.is_empty() { "Meeting" } else { name };
    format!("{name}.{}", format.extension())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use turnlilt_core::transcript::GapReason;

    use super::*;
    use crate::controls::Icon;
    use crate::note::Missing;
    use crate::note_samples::{MIC, OTHERS, START};

    const CLOCK: Clock = Clock {
        offset: Some(0),
        twelve_hours: false,
    };

    fn row(content: Content) -> Row {
        Row {
            key: String::new(),
            content,
            begins: Vec::new(),
        }
    }

    fn speech(text: &str, vietnamese: Option<&str>) -> Row {
        row(Content::Speech {
            settled: None,
            text: text.into(),
            vietnamese: vietnamese.map(Into::into),
            state: SpeechState::Settled,
        })
    }

    fn talk() -> Vec<Row> {
        let speaks = |source, at| {
            let at = Duration::from_secs(at);
            row(Content::Speaker { source, at })
        };
        vec![
            speaks(OTHERS, 482),
            speech("Can we start?", Some("Mình bắt đầu được không?")),
            speech("The list_of_steps is *long*.", None),
            row(Content::Gap(Missing {
                source: MIC,
                reason: GapReason::Incomplete,
                at: START,
                length: None,
            })),
            speaks(MIC, 500),
            speech("1. Yes.", None),
        ]
    }

    #[test]
    fn a_text_file_has_who_said_what_when_and_its_vietnamese() {
        let message = Message {
            sign: Icon::Warning,
            title: "Saved up to 31:02.".to_owned(),
            detail: Some("The rest is missing.".to_owned()),
        };
        let line = "Mon, 14 Dec 2026 · 10:00–10:42";
        let text = text(
            Format::Plain,
            "Weekly Sync",
            line,
            Some(&message),
            &talk(),
            &CLOCK,
        );
        assert_eq!(
            text,
            "Weekly Sync\n\nMon, 14 Dec 2026 · 10:00–10:42\n\n\
             Saved up to 31:02. The rest is missing.\n\n\
             8:02 Others\nCan we start?\nMình bắt đầu được không?\n\n\
             The list_of_steps is *long*.\n\n\
             [Transcript incomplete from 10:00]\n\n\
             8:20 You\n1. Yes.\n"
        );
    }

    #[test]
    fn markdown_shows_the_words_as_they_were_said() {
        let text = text(
            Format::Markdown,
            "Plan #2 [draft]",
            "Mon",
            None,
            &talk(),
            &CLOCK,
        );
        assert_eq!(
            text,
            "# Plan #2 \\[draft\\]\n\nMon\n\n\
             **Others** · 8:02\n\nCan we start?\n\n> Mình bắt đầu được không?\n\n\
             The list\\_of\\_steps is \\*long\\*.\n\n\
             *Transcript incomplete from 10:00*\n\n\
             **You** · 8:20\n\n1\\. Yes.\n"
        );
    }

    #[test]
    fn every_title_gives_a_file_name() {
        let name = |title| file_name(title, Format::Markdown);
        assert_eq!(name("Họp tuần 3/4: kế hoạch"), "Họp tuần 3-4- kế hoạch.md");
        assert_eq!(name(" ..\u{7} "), "Meeting.md");
        assert!(name(&"đ".repeat(300)).len() < 255);
    }
}
