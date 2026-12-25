//! One meeting with its transcript: live while it records, and again when it is reopened.
//!
//! Words are replaced in place, and rows are found by their keys, so whatever the user is reading
//! stays where it is while text above and below it changes.

use std::sync::Arc;
use std::time::SystemTime;

use rune::{Cx, El, GrowthSpec, HourCycle, ScrollSpec, Tx, col, el, row, text};
use turnlilt_core::State;
use turnlilt_core::notes::Note;
use turnlilt_core::session::Generation;
use turnlilt_core::transcript::TranscriptView;

use crate::app::Ui;
use crate::controls::{
    Colors, HELP, Icon, LABEL, NOTE_TITLE, SPEAKER, SPEECH, TIME, button, icon, message,
};
use crate::meeting_text;
use crate::note::{
    self, Clock, Content, Header, Missing, Part, Row, SpeechState, epoch_ms, gap_text, speaker,
};

pub const SIZE: (f32, f32) = (760.0, 640.0);
pub const MIN_SIZE: (f32, f32) = (480.0, 400.0);
/// Times stand here, left of the words.
const TIMES: f32 = 52.0;
const COLUMN: f32 = 680.0;
const LINE: f32 = 56.0;

/// The one note that the window shows.
#[derive(Default)]
pub struct NotePane {
    /// The newest state of the core.
    pub state: Option<Arc<State>>,
    pub stored: Option<Note>,
    live: Option<Live>,
    rows: Vec<Row>,
    /// Seconds east of UTC, for tests. `None` follows macOS.
    offset: Option<i32>,
}

struct Live {
    generation: Generation,
    revision: u64,
}

impl NotePane {
    /// Shows a saved note, also right after its meeting ended.
    pub fn open(&mut self, stored: Note) {
        let parts: Vec<_> = stored
            .summary
            .sessions
            .iter()
            .zip(&stored.transcripts)
            .map(|(session, transcript)| Part {
                started_at: session.started_at,
                ended: true,
                transcript,
            })
            .collect();
        self.rows = note::rows(&parts);
        self.live = None;
        self.stored = Some(stored);
    }

    /// Shows the newest words of the running meeting. A view that is older than the one shown, or
    /// that belongs to an earlier meeting, changes nothing.
    pub fn hear(&mut self, generation: Generation, started_at: i64, transcript: &TranscriptView) {
        if let Some(live) = &self.live {
            let shown = (live.generation, live.revision);
            if (generation, transcript.revision) <= shown {
                return;
            }
        }
        self.live = Some(Live {
            generation,
            revision: transcript.revision,
        });
        self.stored = None;
        self.rows = note::rows(&[Part {
            started_at,
            ended: false,
            transcript,
        }]);
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn header(&self, clock: &Clock, now: SystemTime) -> Option<Header> {
        let meeting = self.state.as_ref().map(|state| &state.meeting);
        if let Some(live) = meeting.and_then(|state| note::live_header(state, now)) {
            return Some(live);
        }
        let stored = &self.stored.as_ref()?.summary;
        let outcome = meeting.and_then(|state| state.outcome.as_ref());
        let outcome = outcome.filter(|it| it.saved.is_some_and(|saved| saved.note == stored.id));
        Some(note::stored_header(stored, outcome, clock, now))
    }
}

pub fn view(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let colors = Colors::of(cx);
    let clock = Clock {
        offset: ui.note.offset,
        twelve_hours: cx.system_hour_cycle() == HourCycle::H12,
    };
    let now_ms = cx.unix_ms();
    let now = SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(now_ms.max(0) as u64);
    let pane = &ui.note;
    let meeting = pane.state.as_ref().map(|state| &state.meeting);
    if let Some(started) = meeting.and_then(|it| it.meeting.as_ref()?.started_at) {
        // The line says whole minutes, so it changes once a minute.
        let passed = now_ms - epoch_ms(started);
        cx.wake_at_unix(now_ms + 60_000 - passed.rem_euclid(60_000));
    }
    let kept = pane.state.as_ref();
    let kept = kept.and_then(|state| note::kept_audio(&state.kept_audio, &clock, now));
    let header = pane.header(&clock, now);
    let empty = header.as_ref().map_or("Your meeting notes appear here.", |it| it.empty);
    let has_rows = header.is_some() && !pane.rows.is_empty();
    let page = col()
        .key("note")
        .w_full()
        .h_full()
        .fill(colors.window)
        .children(header.map(|header| top(&header, &colors)))
        .children(kept.map(|it| {
            centered(message(it.sign, &it.title, it.detail.as_deref(), &colors).key("kept-audio"))
                .pt(12.0)
        }));
    if !has_rows {
        return page.child(
            el().grow(1.0).w_full().center().padding(24.0).child(
                text(empty)
                    .font(LABEL)
                    .color(colors.base.text_secondary)
                    .align(rune::Align::Center)
                    .wrap(),
            ),
        );
    }
    page.child(
        col()
            .key("transcript")
            .role("region")
            .label_static("Transcript")
            .grow(1.0)
            .w_full()
            .items_center()
            .scroll(ScrollSpec::stick_bottom())
            .scroll_anchor()
            .child(
                col()
                    .key("rows")
                    .w_full()
                    .max_w(COLUMN + 48.0)
                    .px(24.0)
                    .pt(12.0)
                    .pb(24.0)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        pane.rows.len(),
                        LINE,
                        |ui: &Ui, index| ui.note.rows[index].key.as_str().into(),
                        move |ui: &Ui, index| line(&ui.note.rows[index], &clock, &colors),
                    )
                    .virtual_keep_mounted_up_to(200),
            ),
    )
}

fn centered(content: El) -> El {
    row()
        .w_full()
        .px(24.0)
        .justify_center()
        .child(content.max_w(COLUMN).grow(1.0))
}

fn top(header: &Header, colors: &Colors) -> El {
    let line = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .children(header.sign.map(|sign| icon(sign, colors)))
        .child(
            text(&header.line)
                .key("status")
                .role("status")
                .font(LABEL)
                .color(colors.base.text_secondary)
                .wrap()
                .shrink(1.0),
        );
    let words = col()
        .grow(1.0)
        .gap(4.0)
        .child(
            text(&header.title)
                .key("title")
                .role("heading")
                .font(NOTE_TITLE)
                .color(colors.base.text_primary)
                .wrap(),
        )
        .child(line);
    let stop = header.stops.then(|| {
        button("stop", "Stop Meeting", colors)
            .mt(8.0)
            .on_press(|ui: &mut Ui, _: &mut Tx| {
                if let Some(core) = &ui.core {
                    core.stop_meeting();
                }
            })
    });
    centered(
        col()
            .gap(12.0)
            .child(row().w_full().gap(16.0).child(words).children(stop))
            .children(
                header
                    .message
                    .as_ref()
                    .map(|it| message(it.sign, &it.title, it.detail.as_deref(), colors)),
            ),
    )
    .pt(20.0)
    .pb(4.0)
}

fn line(row_: &Row, clock: &Clock, colors: &Colors) -> El {
    match &row_.content {
        Content::Speaker { source, at } => row()
            .w_full()
            .pt(14.0)
            .pb(4.0)
            .gap(12.0)
            .items_center()
            .child(margin_text(meeting_text::clock(*at), colors))
            .child(
                text(speaker(*source))
                    .font(SPEAKER)
                    .color(colors.base.text_primary),
            ),
        Content::Speech { text: words, state } => speech(words.as_str(), *state, colors),
        Content::Gap(gap) => missing(gap, clock, colors),
    }
}

fn margin_text(words: String, colors: &Colors) -> El {
    row().w(TIMES).justify_end().child(
        text(words)
            .font(TIME)
            .color(colors.base.text_tertiary),
    )
}

fn speech(words: &str, state: SpeechState, colors: &Colors) -> El {
    let settled = state == SpeechState::Settled;
    let bubble = col()
        .px(12.0)
        .py(8.0)
        .gap(2.0)
        .radius(12.0)
        .fill(colors.subtle)
        .shrink(1.0)
        .child(
            text(words)
                .font(SPEECH)
                .color(if settled {
                    colors.base.text_primary
                } else {
                    colors.base.text_secondary
                })
                .wrap()
                .selectable(true),
        )
        .children((state == SpeechState::Unconfirmed).then(|| {
            text("Not confirmed")
                .font(HELP)
                .color(colors.base.text_secondary)
        }));
    let line = row().w_full().pl(TIMES + 12.0).pb(6.0).child(bubble);
    // Words that still change may grow or vanish, so the reading position never holds on to them.
    if state == SpeechState::Open {
        line.no_scroll_anchor()
    } else {
        line
    }
}

fn missing(gap: &Missing, clock: &Clock, colors: &Colors) -> El {
    row()
        .w_full()
        .py(10.0)
        .pl(TIMES + 12.0)
        .gap(8.0)
        .child(icon(Icon::Warning, colors).mt(1.0))
        .child(
            text(gap_text(gap, clock))
                .font(LABEL)
                .color(colors.base.text_secondary)
                .wrap()
                .grow(1.0),
        )
}

#[cfg(test)]
#[path = "note_window_tests.rs"]
pub(crate) mod tests;
