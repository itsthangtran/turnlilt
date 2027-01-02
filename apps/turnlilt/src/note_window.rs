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

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use rune::{
    Cx, El, GrowthSpec, HasPopup, LiveRegion, PopupItem, PopupMenu, ScrollSpec, Tx, col, el, row,
    text,
};
use turnlilt_core::notes::{Note, NoteSummary, Place, SessionId};
use turnlilt_core::session::{Generation, MeetingState, NoteId, Outcome, OutcomeKind, Phase};
use turnlilt_core::transcript::TranscriptView;

use crate::announce;
use crate::app::Ui;
use crate::controls::{
    CAPSULE, Colors, HELP, Icon, LABEL, NOTE_TITLE, SMALL, SPEAKER, SPEECH, Symbol, TIME,
    TRANSLATION, button, capsule, focus_first, icon, message, quiet_message, symbol,
};
use crate::library::{hex, pick_for_note, project_menu};
use crate::library_window::{clock, question};
use crate::meeting_text::{self, until_silence};
use crate::naming::{self, Named, Naming};
use crate::note::{
    self, Clock, Content, Header, Part, Row, SpeechState, Spot, epoch_ms, gap_text, speaker,
    unmarked_text,
};
use crate::note_text::{self, Format};
use crate::platform;
use crate::project_choice::NO_PROJECT;
use crate::sidebar::{self, BAND, LIGHTS};
use crate::windows::WindowId;
use turnlilt_core::{CoreError, State, UserText};

pub const SIZE: (f32, f32) = (1200.0, 820.0);
pub const MIN_SIZE: (f32, f32) = (480.0, 400.0);
const TIMES_WIDTH: f32 = 52.0;
const INDENT: f32 = TIMES_WIDTH + 8.0;
const COLUMN: f32 = 620.0;
const EDGE: f32 = 24.0;
const LINE: f32 = 56.0;
const MARK_WIDTH: f32 = 3.0;

/// The line at which a note opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Goal {
    pub session: SessionId,
    pub place: Place,
}

#[derive(Clone, Default)]
struct Page {
    stored: Option<NoteSummary>,
    unreadable: bool,
    rows: Vec<Row>,
    goal: Option<Goal>,
    target: Option<String>,
}

impl Page {
    fn open(&mut self, note: Result<Note, CoreError>) {
        match note {
            Ok(note) => {
                self.unreadable = false;
                self.rows = stored_rows(&note);
                self.stored = Some(note.summary);
                self.mark();
            }
            Err(_) => self.unreadable = self.stored.is_none(),
        }
    }

    fn mark(&mut self) {
        let spot = self.goal.as_ref().and_then(|goal| {
            let mut sessions = self.stored.as_ref()?.sessions.iter();
            let part = sessions.position(|it| it.id == goal.session)?;
            let place = goal.place.clone();
            Some(Spot { part, place })
        });
        let row = spot.and_then(|spot| note::row_at(&self.rows, &spot));
        self.target = row.map(|row| row.key.clone());
    }
}

/// The one note that the window shows: the live or the newest one, or another one that the user
/// chose.
#[derive(Default)]
pub struct NotePane {
    chosen: Option<(NoteId, Page)>,
    newest: Page,
    jumps: u64,
    state: Option<Arc<State>>,
    live: Option<Live>,
    ended: Option<Outcome>,
    unfinished: bool,
    broken: Option<String>,
    said_by_panel: Vec<String>,
    pub(crate) offset: Option<i32>,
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
        let is_next = old.is_some_and(|old| old.generation != new.generation);
        if state.broken
            && let Some(meeting) = old.and_then(|old| old.meeting.as_ref())
        {
            self.broken = Some(meeting.title.as_str().to_owned());
            self.newest.stored = None;
            note::settle(&mut self.newest.rows);
        }
        if is_next {
            self.said_by_panel.clear();
        }
        let shown = self.live.as_ref().map(|live| live.generation);
        self.state = Some(Arc::clone(state));
        if self.records() && shown != Some(new.generation) {
            self.clear();
        }
        if let Some(words) = &state.transcript {
            self.hear(words);
        }
        let outcome = new.outcome.as_ref().filter(|_| has_ended)?;
        self.ended = Some(outcome.clone());
        note::settle(&mut self.newest.rows);
        (outcome.kind != OutcomeKind::NotSaved).then_some(outcome.saved.note)
    }

    fn clear(&mut self) {
        self.newest = Page::default();
        self.live = None;
        self.ended = None;
        self.unfinished = false;
        self.broken = None;
    }

    /// VoiceOver heard this from the live panel, so the note does not say it again.
    pub fn panel_said(&mut self, message: String) {
        self.said_by_panel.push(message);
    }

    fn meeting(&self) -> Option<&MeetingState> {
        self.state.as_ref().map(|state| &state.meeting)
    }

    fn started(&self) -> Option<SystemTime> {
        self.meeting()?.meeting.as_ref()?.started_at
    }

    fn records(&self) -> bool {
        self.started().is_some()
    }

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
            Err(error) => self.newest.open(Err(error)),
        }
    }

    fn open(&mut self, stored: Note) {
        self.clear();
        self.newest.open(Ok(stored));
    }

    /// Shows this note from now on, at `goal`. What is already read shows at once, and [`Ui`] reads
    /// the rest. `None` goes back to the live or newest one.
    pub fn choose(&mut self, id: Option<NoteId>, goal: Option<Goal>) {
        self.jumps += 1;
        let Some(id) = id else {
            self.chosen = None;
            return;
        };
        if self.chosen() != Some(id) {
            let is_read = self.newest() == Some(id);
            let page = is_read.then(|| self.newest.clone());
            self.chosen = Some((id, page.unwrap_or_default()));
        }
        if let Some((_, page)) = &mut self.chosen {
            page.goal = goal;
            page.mark();
        }
    }

    pub fn chosen(&self) -> Option<NoteId> {
        self.chosen.as_ref().map(|(id, _)| *id)
    }

    pub fn chosen_opened(&mut self, id: NoteId, note: Result<Note, CoreError>) {
        if let Some((_, page)) = self.chosen.as_mut().filter(|it| it.0 == id) {
            page.open(note);
        }
    }

    fn page(&self) -> &Page {
        self.chosen.as_ref().map_or(&self.newest, |(_, page)| page)
    }

    /// The stored note on the screen. `None` while it is live.
    pub fn saved(&self) -> Option<&NoteSummary> {
        let is_hidden = self.chosen.is_none() && self.starts();
        let saved = self.page().stored.as_ref();
        saved.filter(|it| !is_hidden && !it.is_in_use())
    }

    fn live_note(&self) -> Option<NoteId> {
        let meeting = self.meeting().filter(|_| self.chosen.is_none())?;
        let live = meeting.meeting.as_ref();
        let saved = live.filter(|_| meeting.phase != Phase::Idle)?.saved;
        saved.map(|it| it.note)
    }

    /// The newest note, once it is stored.
    pub fn newest(&self) -> Option<NoteId> {
        self.newest.stored.as_ref().map(|it| it.id)
    }

    pub fn shows(&self, id: NoteId) -> bool {
        self.chosen().or(self.newest()) == Some(id)
    }

    /// Takes a deleted note away. Returns whether it was the newest one.
    pub fn forget(&mut self, id: NoteId) -> bool {
        if self.chosen() == Some(id) {
            self.chosen = None;
        }
        let was_newest = self.newest() == Some(id);
        if was_newest {
            self.clear();
        }
        was_newest
    }

    /// Takes new titles and projects from the list.
    pub fn name(&mut self, notes: &[NoteSummary]) {
        let chosen = self.chosen.as_mut().map(|(_, page)| page);
        let pages = chosen.into_iter().chain([&mut self.newest]);
        for shown in pages.filter_map(|it| it.stored.as_mut()) {
            if let Some(note) = notes.iter().find(|it| it.id == shown.id) {
                shown.title = note.title.clone();
                shown.project = note.project;
            }
        }
    }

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
        self.newest.stored = None;
        self.newest.rows = note::rows(&[Part {
            started_at: epoch_ms(started_at),
            ended: false,
            transcript,
            sentences: &[],
        }]);
    }

    pub fn rows(&self) -> &[Row] {
        &self.page().rows
    }

    fn target(&self) -> Option<&str> {
        self.page().target.as_deref()
    }

    /// Whether the window has anything to show.
    pub fn has_note(&self) -> bool {
        let newest = &self.newest;
        self.records() || self.live.is_some() || newest.stored.is_some() || newest.unreadable
    }

    fn header(&self, keeps_audio: bool, clock: &Clock, now: SystemTime) -> Option<Header> {
        if let Some((_, page)) = &self.chosen {
            let stored = page.stored.as_ref()?;
            return Some(note::stored_header(stored, None, clock, now));
        }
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
        let Some(stored) = &self.newest.stored else {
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

fn stored_rows(note: &Note) -> Vec<Row> {
    let sessions = note.summary.sessions.iter();
    let words = note.transcripts.iter().zip(&note.sentences);
    let parts = sessions.zip(words);
    let parts: Vec<_> = parts
        .map(|(session, (transcript, sentences))| Part {
            started_at: session.started_at,
            ended: true,
            transcript,
            sentences,
        })
        .collect();
    note::rows(&parts)
}

pub fn view(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let colors = Colors::of(cx);
    let clock = clock(ui, cx);
    let now = cx.wall_time();
    let now_ms = epoch_ms(now);
    let pane = &ui.note;
    if let Some(started) = pane.started() {
        let passed = now_ms - epoch_ms(started);
        let next_whole_minute = now_ms + 60_000 - passed.rem_euclid(60_000);
        cx.wake_at_unix(next_whole_minute);
    }
    let silence = pane.meeting().and_then(|it| until_silence(it, now));
    if let Some(left) = silence {
        cx.wake_at_unix(now_ms + left.as_millis() as i64 + 1);
    }
    let room = cx.window_width() - if ui.note_sidebar { sidebar::WIDTH } else { 0.0 };
    let margin = (room - 2.0 * EDGE - INDENT - COLUMN).clamp(0.0, INDENT);
    let page = page(ui, &clock, now, margin, colors);
    focus_first(row(), "transcript")
        .key("note")
        .w_full()
        .h_full()
        .fill(colors.window)
        .children(
            ui.note_sidebar
                .then(|| sidebar::view(ui, WindowId::Note, &colors)),
        )
        .child(page)
        .children(naming::next_focus(ui, WindowId::Note))
        .children(announce::next(ui, WindowId::Note))
        .children(question(ui, WindowId::Note, &colors))
}

fn page(ui: &Ui, clock: &Clock, now: SystemTime, margin: f32, colors: Colors) -> El {
    let pane = &ui.note;
    let is_chosen = pane.chosen.is_some();
    let kept = pane.state.as_ref().filter(|_| !is_chosen);
    let kept = kept.and_then(|state| note::kept_audio(&state.kept_audio, clock, now));
    let header = pane.header(ui.keeps_audio(), clock, now);
    let empty = match (&header, is_chosen, pane.page().unreadable) {
        (Some(header), ..) => header.empty.clone(),
        (None, true, true) => "This note couldn’t be opened.".to_owned(),
        (None, true, false) => String::new(),
        (None, false, true) => "The newest note couldn’t be opened.".to_owned(),
        (None, false, false) => "Your meeting notes appear here.".to_owned(),
    };
    let has_rows = header.is_some() && (is_chosen || !pane.starts()) && !pane.rows().is_empty();
    let problem = ui.library.problem();
    let said = [
        kept.map(|it| message(it.sign, &it.title, it.detail.as_deref(), &colors).key("kept-audio")),
        problem.map(|it| quiet_message(it, &colors).key("problem")),
    ];
    let page = col()
        .key("page")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(band(ui, &colors))
        .children(
            header.map(|header| aligned_with_words(top(ui, &header, &colors), margin).pb(8.0)),
        )
        .children(
            said.into_iter()
                .flatten()
                .map(|it| aligned_with_words(it, margin).pb(8.0)),
        );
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
    let key = pane.chosen().map(|id| format!("rows-{}", hex(&id.0)));
    let jump = el().key(format!("jump-{}", pane.jumps)).on_mount(jump);
    let clock = *clock;
    page.children(is_chosen.then_some(jump)).child(
        reading
            .items_center()
            .scroll(ScrollSpec {
                stick_bottom: !is_chosen && pane.newest.stored.is_none(),
            })
            .scroll_anchor()
            .instant_changes()
            .child(
                col()
                    .key(key.unwrap_or_else(|| "rows".to_owned()))
                    .w_full()
                    .max_w(INDENT + COLUMN + margin + 2.0 * EDGE)
                    .pl(EDGE)
                    .pr(EDGE + margin)
                    .pt(4.0)
                    .pb(120.0)
                    // Forced by Rune: without a group each text has a selection of its own.
                    .selection_group(true)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        pane.rows().len(),
                        LINE,
                        |ui: &Ui, index| ui.note.rows()[index].key.as_str().into(),
                        move |ui: &Ui, index| {
                            let row = &ui.note.rows()[index];
                            let is_target = ui.note.target() == Some(row.key.as_str());
                            line(row, is_target, &clock, &colors)
                        },
                    )
                    .virtual_keep_mounted_up_to(200),
            ),
    )
}

fn jump(ui: &mut Ui, tx: &mut Tx) {
    let page = ui.note.page();
    let target = page.target.as_ref();
    let Some(row) = target.and_then(|key| page.rows.iter().find(|it| it.key == *key)) else {
        return tx.scroll_to_instant("transcript", 0.0, 0.0);
    };
    tx.scroll_center_in_instant("transcript", row.key.as_str());
    if let Content::Speech { text, .. } = &row.content {
        tx.announce(format!("{MARKED}: {}", text.as_str()), LiveRegion::Polite);
    }
}

fn band(ui: &Ui, colors: &Colors) -> El {
    let saved = ui.note.saved().map(|note| {
        let id = note.id;
        let export = capsule("export", "Export…", colors)
            .has_popup(HasPopup::Menu)
            .child(
                text("Export…")
                    .font(CAPSULE)
                    .color(colors.base.text_primary),
            )
            .on_press(|_: &mut Ui, tx: &mut Tx| {
                tx.popup_menu(export_menu(), "export", |ui: &mut Ui, picked, tx| {
                    if let Some(format) = picked.and_then(format_of) {
                        ui.export(format, tx);
                    }
                });
            });
        let more = capsule("more", "More", colors)
            .help("More")
            .has_popup(HasPopup::Menu)
            .child(symbol(Symbol::More, 16.0, colors.base.text_primary))
            .on_press(move |_: &mut Ui, tx: &mut Tx| {
                tx.popup_menu(
                    more_menu(),
                    "more",
                    move |ui: &mut Ui, picked, tx| match picked {
                        Some(COPY) => ui.copy_note(Format::Plain, tx),
                        Some(COPY_MARKDOWN) => ui.copy_note(Format::Markdown, tx),
                        _ => pick_for_note(ui, WindowId::Note, id, picked, tx),
                    },
                );
            });
        row().gap(8.0).child(export).child(more)
    });
    row()
        .w_full()
        .h(BAND)
        .pl(if ui.note_sidebar { 18.0 } else { LIGHTS })
        .pr(18.0)
        .items_center()
        .justify_between()
        .window_drag()
        .child(if ui.note_sidebar {
            el()
        } else {
            sidebar::show_button(WindowId::Note, colors)
        })
        .children(saved)
}

const COPY: &str = "copy";
const COPY_MARKDOWN: &str = "copy-markdown";

fn more_menu() -> PopupMenu {
    PopupMenu::new()
        .item(PopupItem::new(COPY, "Copy Note"))
        .item(PopupItem::new(COPY_MARKDOWN, "Copy as Markdown"))
        .separator()
        .item(PopupItem::new("rename", "Rename"))
        .item(PopupItem::new("delete", "Delete Meeting…"))
}

fn export_menu() -> PopupMenu {
    PopupMenu::new()
        .item(PopupItem::new(Format::Plain.extension(), "Plain Text…"))
        .item(PopupItem::new(Format::Markdown.extension(), "Markdown…"))
}

fn format_of(picked: &str) -> Option<Format> {
    let mut formats = [Format::Plain, Format::Markdown].into_iter();
    formats.find(|it| it.extension() == picked)
}

fn aligned_with_words(content: El, margin: f32) -> El {
    row().w_full().pl(EDGE).pr(EDGE).justify_center().child(
        row()
            .grow(1.0)
            .max_w(INDENT + COLUMN + margin)
            .pl(INDENT)
            .pr(margin)
            .child(content.grow(1.0).min_w(0.0)),
    )
}

fn top(ui: &Ui, header: &Header, colors: &Colors) -> El {
    let said = &ui.note.said_by_panel;
    let is_said = said.iter().any(|it| it.starts_with(&header.line));
    let is_quiet = header.counts || header.line.is_empty() || is_said;
    let line = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .children(header.sign.map(|sign| icon(sign, colors)))
        .child(
            text(&header.line)
                .key("status")
                .role("status")
                .live_region(if is_quiet {
                    LiveRegion::Off
                } else {
                    LiveRegion::Polite
                })
                .font(SMALL)
                .color(colors.base.text_tertiary)
                .wrap()
                .shrink(),
        );
    let saved = ui.note.saved();
    let naming = ui.naming.as_ref().filter(|naming: &&Naming| {
        saved.is_some_and(|it| naming.is_at(WindowId::Note, Named::Title(it.id)))
    });
    let title = match naming {
        Some(naming) => naming::field(naming, NOTE_TITLE, colors),
        None => text(&header.title)
            .key("title")
            .role("heading")
            .font(NOTE_TITLE)
            .color(colors.base.text_primary)
            .wrap(),
    };
    let stop = header.stops.then(|| {
        button("stop", "Stop Meeting", colors).on_press(|ui: &mut Ui, _: &mut Tx| {
            if let Some(core) = &ui.core {
                core.stop_meeting();
            }
        })
    });
    let live = ui.note.live_note().and_then(|id| ui.library.note(id));
    let project = live.or(saved).map(|note| project_button(ui, note, colors));
    let controls = (stop.is_some() || project.is_some()).then(|| {
        row()
            .w_full()
            .mt(6.0)
            .gap(8.0)
            .children(project)
            .children(stop.map(|it| row().grow(1.0).justify_end().child(it)))
    });
    col()
        .gap(8.0)
        .child(line)
        .child(title)
        .children(controls)
        .children(
            header
                .message
                .as_ref()
                .map(|it| message(it.sign, &it.title, it.detail.as_deref(), colors).mt(6.0)),
        )
}

fn project_button(ui: &Ui, note: &NoteSummary, colors: &Colors) -> El {
    let id = note.id;
    let project = note.project.and_then(|it| ui.library.project_name(it));
    let name = project.unwrap_or(NO_PROJECT);
    let ink = colors.base.text_tertiary;
    capsule("project", &format!("Project, {name}"), colors)
        .has_popup(HasPopup::Menu)
        .min_w(0.0)
        .child(symbol(Symbol::Folder, 14.0, ink))
        .child(
            text(name)
                .font(CAPSULE)
                .color(colors.base.text_primary)
                .truncate()
                .max_w(320.0),
        )
        .child(symbol(Symbol::Down, 12.0, ink))
        .on_press(move |ui: &mut Ui, tx: &mut Tx| {
            let menu = project_menu(&ui.library, id);
            tx.popup_menu(menu, "project", move |ui: &mut Ui, picked, tx| {
                pick_for_note(ui, WindowId::Note, id, picked, tx);
            });
        })
}

fn line(row_: &Row, is_target: bool, clock: &Clock, colors: &Colors) -> El {
    match &row_.content {
        Content::Speaker { source, at } => row()
            .w_full()
            .pt(12.0)
            .pb(4.0)
            .gap(8.0)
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
            vietnamese,
            state,
        } => {
            let vietnamese = vietnamese.as_ref();
            speech(
                settled.as_ref(),
                text,
                vietnamese,
                *state,
                is_target,
                colors,
            )
        }
        Content::Gap(gap) => missing(gap_text(gap, clock), colors),
        Content::Unmarked(gaps) if gaps.warns => missing(unmarked_text(gaps), colors),
        Content::Unmarked(gaps) => row().w_full().pt(10.0).pl(INDENT).child(
            text(unmarked_text(gaps))
                .font(HELP)
                .color(colors.base.text_secondary)
                .wrap(),
        ),
    }
}

fn margin_text(words: String, colors: &Colors) -> El {
    row()
        .w(TIMES_WIDTH)
        .child(text(words).font(TIME).color(colors.base.text_tertiary))
}

const MARKED: &str = "Marked line";

fn speech(
    before: Option<&UserText>,
    words: &UserText,
    vietnamese: Option<&UserText>,
    state: SpeechState,
    is_target: bool,
    colors: &Colors,
) -> El {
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
        .fill(if is_target {
            colors.selected
        } else {
            colors.subtle
        })
        .shrink()
        .children(before.map(|before| words_in(before, settled)))
        .child(words_in(words, color))
        .children(vietnamese.map(|it| {
            let readable = if is_target {
                colors.base.text_secondary
            } else {
                colors.base.text_tertiary
            };
            words_in(it, readable).font(TRANSLATION)
        }))
        .children((state == SpeechState::Unconfirmed).then(|| {
            text("Not confirmed")
                .font(HELP)
                .color(colors.base.text_secondary)
        }));
    let line = row().w_full().pb(4.0);
    let line = if is_target {
        let bar = el()
            .w(MARK_WIDTH)
            .radius(MARK_WIDTH / 2.0)
            .fill(colors.base.accent);
        line.pl(INDENT - 2.0 * MARK_WIDTH)
            .gap(MARK_WIDTH)
            .child(bar)
            .child(bubble.role("group").label_static(MARKED))
    } else {
        line.pl(INDENT).child(bubble)
    };
    let may_grow_or_vanish = state == SpeechState::Open && before.is_none();
    if may_grow_or_vanish {
        line.no_scroll_anchor()
    } else {
        line
    }
}

fn missing(words: String, colors: &Colors) -> El {
    row()
        .w_full()
        .py(10.0)
        .pl(INDENT)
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

const NOT_EXPORTED: &str = "Couldn’t save the file. Try again, or choose another place.";
const NO_DIALOG: &str = "The save dialog couldn’t open. Try again.";

impl Ui {
    fn note_text(&self, format: Format) -> Option<(String, String)> {
        let note = self.note.saved()?;
        let clock = Clock {
            offset: self.note.offset,
            ..Clock::system()
        };
        let date = clock.whole_date(note::started(note));
        let line = format!("{date} · {}", note::times(note, &clock));
        let header = note::stored_header(note, None, &clock, SystemTime::now());
        let title = note.title.as_str();
        let (message, rows) = (header.message.as_ref(), self.note.rows());
        let text = note_text::text(format, title, &line, message, rows, &clock);
        Some((title.to_owned(), text))
    }

    pub fn copy_note(&mut self, format: Format, tx: &mut Tx) {
        if let Some((_, text)) = self.note_text(format) {
            tx.copy(text);
        }
    }

    /// Asks where, and writes the note there. What the note says when the user chose Export counts.
    pub fn export(&mut self, format: Format, _: &mut Tx) {
        let Some((title, text)) = self.note_text(format) else {
            return;
        };
        let window = self.note_window.as_ref();
        let (Some(window), Some(app)) = (window.and_then(|it| it.window_number()), &self.app)
        else {
            return;
        };
        let app = app.clone();
        let name = note_text::file_name(&title, format);
        let answer = move |path: Option<PathBuf>| {
            if let Some(path) = path {
                app.update(move |ui, tx| ui.write_export(path, text, tx));
            }
        };
        let opened = platform::ask_where_to_save(window, &name, format.extension(), answer);
        self.show_problem(WindowId::Note, (!opened).then_some(NO_DIALOG));
    }

    pub(crate) fn write_export(&mut self, path: PathBuf, text: String, tx: &mut Tx) {
        self.change(
            tx,
            move |_| std::fs::write(path, text),
            |ui, written, _| {
                ui.show_problem(WindowId::Note, written.err().map(|_| NOT_EXPORTED));
            },
        );
    }
}

#[cfg(test)]
#[path = "note_window_tests.rs"]
pub(crate) mod tests;
