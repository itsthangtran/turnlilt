//! One meeting with its transcript: live while it records, and again when it is reopened.
//!
//! Words are replaced in place, and rows are found by their keys, so whatever the user is reading
//! stays where it is while text above and below it changes.
//!
//! # What it needs from the live words
//!
//! They come with every [`State`] as `State::transcript`.
//!
//! - **View:** all of it every time, as `Transcript::view` returns it, and no differences: every
//!   final, every open segment that has words, and every gap, also one that is still open.
//! - **Revision:** grows with every change within one generation. A view that is not newer is
//!   dropped. A new generation may begin again.
//! - **Time:** `start_ns` counts from `Meeting::started_at`. The store saves the same moment, in
//!   whole milliseconds, as the start of the session. Without `started_at` the words are dropped.
//! - **Segment IDs:** stay the same from the first partial to the stored transcript, and are unique
//!   within one session. Rows are found by the number of the session in the note and this ID, so the
//!   text that is read stays in place when the meeting ends.
//! - **Wake:** `Core::on_change` when words changed, a few times a second at most. Every view builds
//!   the rows of the whole meeting again. Only the newest one counts, so any may be left out.
//! - **End:** the last words come while the phase is still `Stopping`. Nothing is taken after `Idle`.
//!   The app then reads `Core::note(outcome.saved.note)` once, so the last words have to be stored
//!   before the session is finished, and the outcome published after that. When finishing or
//!   reading fails, the live words stay on the screen, and a message says that the end may be lost.

use std::sync::Arc;
use std::time::SystemTime;

use rune::{Cx, El, GrowthSpec, HourCycle, LiveRegion, ScrollSpec, Tx, col, row, text};
use turnlilt_core::notes::{Note, NoteSummary};
use turnlilt_core::session::{Generation, MeetingState, NoteId, Outcome, OutcomeKind, Phase};
use turnlilt_core::transcript::TranscriptView;

use crate::app::Ui;
use crate::controls::{
    Colors, HELP, Icon, LABEL, NOTE_TITLE, SPEAKER, SPEECH, TIME, button, focus_first, icon,
    message,
};
use crate::meeting_text::{self, until_silence};
use crate::note::{
    self, Clock, Content, Header, Part, Row, SpeechState, epoch_ms, gap_text, speaker,
    unmarked_text,
};
use turnlilt_core::{CoreError, State, UserText};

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
    state: Option<Arc<State>>,
    stored: Option<NoteSummary>,
    /// The newest note is there but cannot be read.
    unreadable: bool,
    live: Option<Live>,
    /// How the meeting ended whose live words are shown. Dismissing the outcome keeps them.
    ended: Option<Outcome>,
    /// The store has not finished the note of that meeting.
    unfinished: bool,
    /// The title of the meeting that was on when the core broke.
    broken: Option<String>,
    rows: Vec<Row>,
    /// Seconds east of UTC, for tests. `None` follows macOS.
    offset: Option<i32>,
}

struct Live {
    generation: Generation,
    revision: u64,
}

impl NotePane {
    /// Takes a state of the core. Returns the note to read once a meeting has ended.
    pub fn follow(&mut self, state: &Arc<State>) -> Option<NoteId> {
        let new = &state.meeting;
        let old = self.meeting();
        if old.is_some_and(|old| old.revision > new.revision) {
            return None;
        }
        let ended = |state: &MeetingState| state.outcome.as_ref().map(|it| it.generation);
        let has_ended = ended(new).is_some() && old.and_then(ended) != ended(new);
        if state.broken
            && let Some(meeting) = old.and_then(|old| old.meeting.as_ref())
        {
            self.broken = Some(meeting.title.as_str().to_owned());
            self.stored = None;
            note::settle(&mut self.rows);
        }
        let shown = self.live.as_ref().map(|live| live.generation);
        // A meeting that never records leaves the note that was there.
        self.state = Some(Arc::clone(state));
        if self.records() && shown != Some(new.generation) {
            self.clear();
        }
        if let Some(words) = &state.transcript {
            self.hear(words);
        }
        let outcome = new.outcome.as_ref().filter(|_| has_ended)?;
        self.ended = Some(outcome.clone());
        note::settle(&mut self.rows);
        (outcome.kind != OutcomeKind::NotSaved).then_some(outcome.saved.note)
    }

    fn clear(&mut self) {
        self.stored = None;
        self.unreadable = false;
        self.live = None;
        self.ended = None;
        self.unfinished = false;
        self.broken = None;
        self.rows.clear();
    }

    fn meeting(&self) -> Option<&MeetingState> {
        self.state.as_ref().map(|state| &state.meeting)
    }

    /// A meeting that is stopped before it records never gets a start.
    fn started(&self) -> Option<SystemTime> {
        self.meeting()?.meeting.as_ref()?.started_at
    }

    fn records(&self) -> bool {
        self.started().is_some()
    }

    /// The words of an earlier meeting do not stand under the title of the one that starts.
    fn starts(&self) -> bool {
        self.meeting().is_some_and(|it| it.phase != Phase::Idle) && self.started().is_none()
    }

    /// The answer to a request for a note. A meeting that started in between keeps the window.
    pub fn opened(&mut self, note: Result<Option<Note>, CoreError>) {
        if self.records() {
            return;
        }
        let finished = matches!(&note, Ok(Some(note)) if note::is_finished(&note.summary));
        if let Some(outcome) = self.ended.as_ref().filter(|_| !finished)
            && self.live.is_some()
        {
            self.unfinished = outcome.kind == OutcomeKind::Incomplete;
            return;
        }
        match note {
            Ok(Some(note)) => self.open(note),
            Ok(None) => {}
            Err(_) => self.unreadable = true,
        }
    }

    /// Shows a saved note, also right after its meeting ended.
    fn open(&mut self, stored: Note) {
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
        self.clear();
        self.rows = note::rows(&parts);
        self.stored = Some(stored.summary);
    }

    /// Shows the newest words of the meeting that is on. A view that is older than the one shown
    /// changes nothing.
    fn hear(&mut self, transcript: &TranscriptView) {
        let meeting = self.meeting();
        let started =
            meeting.and_then(|it| Some((it.generation, it.meeting.as_ref()?.started_at?)));
        let Some((generation, started_at)) = started else {
            return;
        };
        let shown = self.live.as_ref().map(|live| live.revision);
        if shown.is_some_and(|shown| transcript.revision <= shown) {
            return;
        }
        self.live = Some(Live {
            generation,
            revision: transcript.revision,
        });
        self.stored = None;
        self.rows = note::rows(&[Part {
            started_at: epoch_ms(started_at),
            ended: false,
            transcript,
        }]);
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Whether the window has anything to show.
    pub fn has_note(&self) -> bool {
        self.records() || self.live.is_some() || self.stored.is_some() || self.unreadable
    }

    /// `keeps_audio` tells whether the running meeting keeps its audio.
    fn header(&self, keeps_audio: bool, clock: &Clock, now: SystemTime) -> Option<Header> {
        let meeting = self.meeting();
        if let Some(state) = &self.state {
            let speech = meeting_text::speech(state, keeps_audio);
            let live = note::live_header(&state.meeting, speech, clock, now);
            if live.is_some() {
                return live;
            }
        }
        if let Some(title) = &self.broken {
            let (problem, advice) = meeting_text::BROKEN;
            return Some(Header {
                title: title.clone(),
                message: Some(note::Message {
                    sign: Icon::Error,
                    title: problem.to_owned(),
                    detail: Some(advice.to_owned()),
                }),
                ..Header::default()
            });
        }
        let outcome = meeting.and_then(|state| state.outcome.as_ref());
        let Some(stored) = &self.stored else {
            let ended = self.ended.as_ref()?;
            return Some(Header {
                message: self.unfinished.then(note::unfinished),
                ..note::ended_header(ended)
            });
        };
        let outcome = outcome.filter(|it| it.saved.note == stored.id);
        Some(note::stored_header(stored, outcome, clock, now))
    }
}

pub fn view(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let colors = Colors::of(cx);
    let clock = Clock {
        offset: ui.note.offset,
        twelve_hours: cx.system_hour_cycle() == HourCycle::H12,
    };
    let now = cx.wall_time();
    let now_ms = epoch_ms(now);
    let pane = &ui.note;
    if let Some(started) = pane
        .meeting()
        .and_then(|it| it.meeting.as_ref()?.started_at)
    {
        // The line says whole minutes, so it changes once a minute.
        let passed = now_ms - epoch_ms(started);
        cx.wake_at_unix(now_ms + 60_000 - passed.rem_euclid(60_000));
    }
    let silence = pane.meeting().and_then(|it| until_silence(it, now));
    if let Some(left) = silence {
        cx.wake_at_unix(now_ms + left.as_millis() as i64 + 1);
    }
    let kept = pane
        .state
        .as_ref()
        .and_then(|state| note::kept_audio(&state.kept_audio, &clock, now));
    let header = pane.header(ui.keeps_audio(), &clock, now);
    let empty = match &header {
        Some(header) => header.empty.clone(),
        None if pane.unreadable => "The newest note couldn’t be opened.".to_owned(),
        None => "Your meeting notes appear here.".to_owned(),
    };
    let has_rows = header.is_some() && !pane.starts() && !pane.rows.is_empty();
    let page = focus_first(col(), "transcript")
        .key("note")
        .w_full()
        .h_full()
        .fill(colors.window)
        .children(header.map(|header| top(&header, &colors)))
        .children(kept.map(|it| {
            centered(message(it.sign, &it.title, it.detail.as_deref(), &colors).key("kept-audio"))
                .pt(12.0)
        }));
    // The part for reading takes the first focus, also while it is empty. Then no key can stop the
    // meeting before the user has moved to that button.
    let reading = col()
        .key("transcript")
        .role("region")
        .label_static("Transcript")
        .grow(1.0)
        .w_full()
        .focusable(true)
        .focus_ring(2.0, -3.0, colors.base.accent);
    if !has_rows {
        return page.child(
            reading.center().padding(24.0).child(
                text(empty)
                    .font(LABEL)
                    .color(colors.base.text_secondary)
                    .align(rune::Align::Center)
                    .wrap(),
            ),
        );
    }
    page.child(
        reading
            .items_center()
            .scroll(ScrollSpec {
                stick_bottom: pane.stored.is_none(),
            })
            .scroll_anchor()
            // An animation above the reader would move the text.
            .instant_changes()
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
                .live_region(if header.counts {
                    LiveRegion::Off
                } else {
                    LiveRegion::Polite
                })
                .font(LABEL)
                .color(colors.base.text_secondary)
                .wrap()
                .shrink(),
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
        Content::Speech {
            settled,
            text,
            state,
        } => speech(settled.as_ref(), text, *state, colors),
        Content::Gap(gap) => missing(gap_text(gap, clock), colors),
        Content::Unmarked(gaps) if gaps.warns => missing(unmarked_text(gaps), colors),
        Content::Unmarked(gaps) => row().w_full().pt(10.0).pl(TIMES + 12.0).child(
            text(unmarked_text(gaps))
                .font(HELP)
                .color(colors.base.text_secondary)
                .wrap(),
        ),
    }
}

fn margin_text(words: String, colors: &Colors) -> El {
    row()
        .w(TIMES)
        .justify_end()
        .child(text(words).font(TIME).color(colors.base.text_tertiary))
}

fn speech(before: Option<&UserText>, words: &UserText, state: SpeechState, colors: &Colors) -> El {
    let settled = colors.base.text_primary;
    let color = match state {
        SpeechState::Settled => settled,
        SpeechState::Open | SpeechState::Unconfirmed => colors.base.text_secondary,
    };
    let words_in = |words: &UserText, color| {
        text(words.as_str())
            .font(SPEECH)
            .color(color)
            .wrap()
            .selectable(true)
    };
    let bubble = col()
        .px(12.0)
        .py(8.0)
        .gap(2.0)
        .radius(12.0)
        .fill(colors.subtle)
        .shrink()
        .children(before.map(|before| words_in(before, settled)))
        .child(words_in(words, color))
        .children((state == SpeechState::Unconfirmed).then(|| {
            text("Not confirmed")
                .font(HELP)
                .color(colors.base.text_secondary)
        }));
    let line = row().w_full().pl(TIMES + 12.0).pb(6.0).child(bubble);
    // Words that still change may grow or vanish, so the reading position never holds on to them.
    if state == SpeechState::Open && before.is_none() {
        line.no_scroll_anchor()
    } else {
        line
    }
}

fn missing(words: String, colors: &Colors) -> El {
    row()
        .w_full()
        .py(10.0)
        .pl(TIMES + 12.0)
        .gap(8.0)
        .child(icon(Icon::Warning, colors).mt(1.0))
        .child(
            text(words)
                .font(LABEL)
                .color(colors.base.text_secondary)
                .wrap()
                .grow(1.0),
        )
}

#[cfg(test)]
#[path = "note_window_tests.rs"]
pub(crate) mod tests;
