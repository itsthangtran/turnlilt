//! The Library: every stored meeting, in folders or not, and a search over all of them.
//! docs/design/canvas/Library.dc.html, without what later parts bring.

use std::ops::Range;

use rune::{
    Cx, El, GrowthSpec, HasPopup, HourCycle, KeyEvent, ScrollSpec, TextHighlight, Tx, col, el, row,
    text, text_input,
};
use turnlilt_core::notes::{Found, NoteSummary, SessionState};

use crate::app::Ui;
use crate::controls::{
    Colors, DATE, HELP, Icon, LABEL, NOTE_TITLE, ROW_TITLE, SECTION, SMALL, SMALL_STRONG, SPEECH,
    Symbol, TIME, TRANSLATION, focus_first, message, symbol, symbol_button, with_menu,
};
use crate::library::{Doomed, Hit, Library, Place, hex, note_menu, pick_for_note};
use crate::meeting_text;
use crate::naming::{self, Named};
use crate::note::{self, Clock, epoch_ms, speaker};
use crate::question::{self, Words};
use crate::sidebar::{self, BAND, LIGHTS};
use crate::theme::RADIUS;
use crate::windows::WindowId;

pub const SIZE: (f32, f32) = (1200.0, 820.0);
pub const MIN_SIZE: (f32, f32) = (640.0, 400.0);
const COLUMN: f32 = 600.0;
/// Rows reach this far beyond the column on both sides, so that their words line up with it.
const BLEED: f32 = 10.0;
const ROW: f32 = 60.0;

pub fn clock(ui: &Ui, cx: &mut Cx<Ui>) -> Clock {
    Clock {
        offset: ui.note.offset,
        twelve_hours: cx.system_hour_cycle() == HourCycle::H12,
    }
}

pub fn view(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let colors = Colors::of(cx);
    let clock = clock(ui, cx);
    let library = &ui.library;
    let now = epoch_ms(cx.wall_time());
    // The rows say "Today" and for how long a meeting records.
    let records = library.notes.iter().any(NoteSummary::is_in_use);
    let minute = 60_000 - now.rem_euclid(60_000);
    let changes = if records {
        minute
    } else {
        clock.until_midnight(now)
    };
    cx.wake_at_unix(now + changes);

    let band = row()
        .w_full()
        .h(BAND)
        .pl(if library.sidebar { 18.0 } else { LIGHTS })
        .pr(18.0)
        .items_center()
        .justify_between()
        .window_drag()
        .child(if library.sidebar {
            el()
        } else {
            sidebar::show_button(WindowId::Library, &colors)
        })
        .child(search_field(ui, &colors));
    let page = if library.is_searching() {
        found_page(library, clock, colors)
    } else {
        place_page(library, clock, now, colors)
    };
    let problem = library.problem.map(|problem| {
        row().w_full().justify_center().px(24.0).pb(12.0).child(
            message(Icon::Warning, problem, None, &colors)
                .max_w(COLUMN)
                .grow(1.0),
        )
    });
    let main = col()
        .key("main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(colors.window)
        .child(band)
        .children(problem)
        .child(page);
    focus_first(row(), "home")
        .key("library")
        .w_full()
        .h_full()
        .on_key(|_: &mut Ui, key: &KeyEvent, tx: &mut Tx| {
            let finds = key.is_command('f');
            if finds {
                tx.focus("search", true);
            }
            finds
        })
        .children(
            library
                .sidebar
                .then(|| sidebar::view(ui, WindowId::Library, &colors)),
        )
        .child(main)
        .children(naming::next_focus(ui, WindowId::Library))
        .children(question(ui, WindowId::Library, &colors))
}

fn search_field(ui: &Ui, colors: &Colors) -> El {
    let library = &ui.library;
    let field = text_input(&library.query, LABEL)
        .single_line()
        .key("search")
        .role("searchbox")
        .label_static("Search meetings")
        .placeholder("Search meetings", colors.base.text_tertiary)
        .color(colors.base.text_primary)
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|ui: &mut Ui| &mut ui.library.query)
        .on_submit(|_: &mut Ui, tx: &mut Tx| tx.focus("hit-0", true))
        .on_key_preview(|ui: &mut Ui, key: &KeyEvent, _: &mut Tx| {
            let clears = key.key == rune::Key::Escape && ui.library.is_searching();
            if clears {
                ui.clear_search();
            }
            clears
        });
    let clear = library.is_searching().then(|| {
        symbol_button("clear-search", "Clear Search", Symbol::Clear, 18.0, colors).on_press(
            |ui: &mut Ui, tx: &mut Tx| {
                ui.clear_search();
                tx.focus("search", true);
            },
        )
    });
    // Rune tells of a change only when the text has it, which is after an input method is done with it.
    let words = el()
        .key(format!("words-{}", library.words().trim()))
        .on_mount(|ui: &mut Ui, tx: &mut Tx| ui.search(tx));
    row()
        .no_window_drag()
        .w(230.0)
        .h(28.0)
        .pl(10.0)
        .pr(6.0)
        .gap(6.0)
        .items_center()
        .radius(14.0)
        .fill(colors.elevated)
        .border(1.0, colors.border)
        .focus_within_ring(3.0, 0.0, colors.base.accent)
        .child(
            row()
                .child(words)
                .child(symbol(Symbol::Search, 13.0, colors.base.text_tertiary)),
        )
        .child(field)
        .children(clear)
}

/// A page that scrolls, with its heading above the rows.
fn page(key: String, heading: El, rows: El) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .max_w(COLUMN + 48.0)
                .px(24.0)
                .pt(60.0 - BAND)
                .pb(40.0)
                .child(heading)
                .child(rows),
        )
}

fn title(words: &str, colors: &Colors) -> El {
    text(words)
        .key("title")
        .role("heading")
        .font(NOTE_TITLE)
        .color(colors.base.text_primary)
        .wrap()
}

fn quiet(words: impl Into<String>, colors: &Colors) -> El {
    text(words.into())
        .key("empty")
        .role("status")
        .font(LABEL)
        .color(colors.base.text_tertiary)
        .wrap()
}

/// The rows of a list. Arrow keys move in it, so Tab passes a long list with one press.
fn list(label: &'static str) -> El {
    col()
        .key("rows")
        .role("list")
        .label_static(label)
        .focus_group()
        .mx(-BLEED)
        .growth(GrowthSpec::default())
}

fn place_page(library: &Library, clock: Clock, now: i64, colors: Colors) -> El {
    let (name, section, empty) = match library.place {
        Place::Home => ("Home", "Recent", "Your meeting notes appear here."),
        Place::Folder(id) => (
            library.folder_name(id).unwrap_or_default(),
            "Meetings",
            "No meetings in this folder.",
        ),
        Place::NoFolder => ("No Folder", "Meetings", "Every meeting is in a folder."),
    };
    let is_empty = library.shown.is_empty();
    let empty = if library.notes.is_empty() {
        "Your meeting notes appear here."
    } else {
        empty
    };
    let heading = col()
        .w_full()
        .gap(32.0)
        .child(title(name, &colors))
        .children((!is_empty).then(|| {
            text(section)
                .role("heading")
                .font(SECTION)
                .color(colors.base.text_primary)
                .mb(8.0)
        }))
        // Nothing is said before the first answer, because it could be wrong.
        .children((is_empty && library.is_read).then(|| quiet(empty, &colors)));
    let rows = list("Meetings").virtual_rows(
        library.shown.len(),
        ROW,
        |ui: &Ui, index| note_key(&ui.library, index).into(),
        move |ui: &Ui, index| {
            let library = &ui.library;
            let note = &library.notes[library.shown[index]];
            note_row(ui, note, &clock, now, &colors)
        },
    );
    let key = match library.place {
        Place::Home => "home-page".to_owned(),
        Place::Folder(id) => format!("page-{}", hex(&id.0)),
        Place::NoFolder => "no-folder-page".to_owned(),
    };
    page(key, heading, rows)
}

fn note_key(library: &Library, index: usize) -> String {
    let note = &library.notes[library.shown[index]];
    format!("note-{}", hex(&note.id.0))
}

/// "Recording · 12 min", or when it was and in which folder.
fn about(library: &Library, note: &NoteSummary, clock: &Clock, now: i64) -> String {
    let last = note.sessions.last();
    match last.map(|it| (it.state, it.started_at)) {
        Some((SessionState::Preparing | SessionState::Recording, started)) => {
            let length = std::time::Duration::from_millis((now - started).max(0).unsigned_abs());
            format!("Recording · {}", meeting_text::length(length))
        }
        Some((SessionState::Stopping, _)) => "Saving…".to_owned(),
        _ => {
            let times = note::times(note, clock);
            // The page of a folder has its name above.
            let folder = note.folder.filter(|_| library.place == Place::Home);
            match folder.and_then(|id| library.folder_name(id)) {
                Some(folder) => format!("{times} · {folder}"),
                None => times,
            }
        }
    }
}

fn note_row(ui: &Ui, note: &NoteSummary, clock: &Clock, now: i64, colors: &Colors) -> El {
    let library = &ui.library;
    let id = note.id;
    let started = note::started(note);
    let date = match library.place {
        Place::Home => clock.near_date(started, now),
        Place::Folder(_) | Place::NoFolder => clock.short_date(started, now),
    };
    let about = about(library, note, clock, now);
    let naming = ui.naming.as_ref();
    let naming = naming.filter(|it| it.is_at(WindowId::Library, Named::Row(id)));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(match naming {
            Some(naming) => naming::field(naming, ROW_TITLE, colors),
            None => row_title(note.title.as_str(), &[], colors),
        })
        .child(
            text(&about)
                .font(SMALL)
                .color(colors.base.text_tertiary)
                .truncate(),
        );
    let row = list_row(colors)
        .min_h(56.0)
        .items_center()
        .child(date_text(&date, colors))
        .child(words);
    let row = match naming {
        Some(_) => row,
        None => {
            let label = format!("{}, {date}, {about}", note.title.as_str());
            row.role("button")
                .label(label)
                .has_popup(HasPopup::Menu)
                .focusable(true)
                .hover(colors.hover)
                .focus_ring(3.0, 0.0, colors.base.accent)
                .on_press(move |ui: &mut Ui, tx: &mut Tx| ui.open_stored(id, None, tx))
        }
    }
    .mb(4.0);
    let key = format!("note-{}", hex(&id.0));
    if naming.is_some() {
        return row.key(key);
    }
    with_menu(row, key, move |ui, at, tx| {
        let menu = note_menu(&ui.library, id);
        tx.popup_menu(menu, at, move |ui: &mut Ui, picked, tx| {
            pick_for_note(ui, WindowId::Library, id, picked, tx);
        });
    })
}

fn list_row(colors: &Colors) -> El {
    row()
        .w_full()
        .gap(14.0)
        .px(BLEED)
        .py(4.0)
        .radius(6.0)
        .fill(colors.window)
}

fn date_text(date: &str, colors: &Colors) -> El {
    text(date)
        .font(DATE)
        .color(colors.base.text_tertiary)
        .min_w(44.0)
}

fn row_title(title: &str, marks: &[Range<usize>], colors: &Colors) -> El {
    marked(title, marks, colors)
        .font(ROW_TITLE)
        .color(colors.base.text_primary)
        .truncate()
        .help_when_truncated(title)
}

/// Text with what the search matched.
fn marked(words: &str, marks: &[Range<usize>], colors: &Colors) -> El {
    let marks = marks.iter().cloned();
    text(words).text_highlights(marks.map(|it| TextHighlight::new(it, colors.selected)))
}

fn found_page(library: &Library, clock: Clock, colors: Colors) -> El {
    let count = library.found.as_ref().map(Vec::len);
    let says = match count {
        Some(0) => Some(format!("No meetings match “{}”.", library.words().trim())),
        Some(1) => Some("1 meeting".to_owned()),
        Some(count) => Some(format!("{count} meetings")),
        None => None,
    };
    let heading = col()
        .w_full()
        .gap(8.0)
        .mb(20.0)
        .child(title("Search", &colors))
        .children(says.map(|it| quiet(it, &colors)));
    let rows = list("Search results").virtual_rows(
        library.hits.len(),
        ROW,
        |_: &Ui, index| format!("hit-{index}").into(),
        move |ui: &Ui, index| hit_row(&ui.library, index, &clock, &colors),
    );
    page("search-page".to_owned(), heading, rows)
}

fn hit_row(library: &Library, index: usize, clock: &Clock, colors: &Colors) -> El {
    let hit = library.hits[index];
    let (Hit::Note(number) | Hit::Line(number, _) | Hit::More(number)) = hit;
    let note = library.found.as_ref().and_then(|it| it.get(number));
    let Some(note) = note else { return el() };
    let (label, content) = match hit {
        Hit::Note(_) => found_note(library, note, clock, colors),
        Hit::Line(_, line) => found_line(note, line, colors),
        Hit::More(_) => {
            let words = text("More lines match in this meeting.")
                .font(HELP)
                .color(colors.base.text_tertiary);
            return row().w_full().pl(BLEED + 58.0).pb(8.0).child(words);
        }
    };
    content
        .key(format!("hit-{index}"))
        .role("button")
        .label(label)
        .focusable(true)
        .hover(colors.hover)
        .focus_ring(3.0, 0.0, colors.base.accent)
        .on_press(move |ui: &mut Ui, tx: &mut Tx| ui.open_hit(hit, tx))
}

fn found_note(library: &Library, note: &Found, clock: &Clock, colors: &Colors) -> (String, El) {
    let known = library.note(note.note);
    let started = known.map_or(note.created_at, note::started);
    // The year is always there, because the hits can be from any time.
    let date = clock.whole_date(started);
    let folder = note.folder.and_then(|id| library.folder_name(id));
    let about = match folder {
        Some(folder) => format!("{date} · {folder}"),
        None => date,
    };
    let title = note.title.as_str();
    let content = list_row(colors)
        .mt(if note.lines.is_empty() { 0.0 } else { 8.0 })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(row_title(title, &note.title_matches, colors))
                .child(
                    text(&about)
                        .font(SMALL)
                        .color(colors.base.text_tertiary)
                        .truncate(),
                ),
        );
    (format!("{title}, {about}"), content)
}

fn found_line(note: &Found, line: usize, colors: &Colors) -> (String, El) {
    let line = &note.lines[line];
    let sentence = &line.sentence;
    let at = std::time::Duration::from_nanos(sentence.start_ns.max(0).unsigned_abs());
    let (at, name) = (meeting_text::clock(at), speaker(sentence.source));
    let english = sentence.english.as_str();
    let vietnamese = sentence.vietnamese.as_ref().map(|it| it.as_str());
    let label = format!("{name}, {at}: {english} {}", vietnamese.unwrap_or_default());
    let content = list_row(colors)
        .child(
            text(at)
                .font(TIME)
                .color(colors.base.text_tertiary)
                .min_w(44.0)
                .pt(2.0),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(name)
                        .font(SMALL_STRONG)
                        .color(colors.base.text_secondary),
                )
                .child(
                    marked(english, &line.english, colors)
                        .font(SPEECH)
                        .color(colors.base.text_primary)
                        .wrap(),
                )
                .children(vietnamese.map(|it| {
                    marked(it, &line.vietnamese, colors)
                        .font(TRANSLATION)
                        .color(colors.base.text_secondary)
                        .wrap()
                })),
        );
    (label.trim_end().to_owned(), content)
}

/// The question before something is deleted, over the window that asked for it.
pub fn question(ui: &Ui, window: WindowId, colors: &Colors) -> Option<El> {
    let deleting = ui.deleting.filter(|it| it.window == window)?;
    let library = &ui.library;
    let (name, detail) = match deleting.what {
        Doomed::Folder(id) => {
            let here = library.notes.iter();
            let count = here.filter(|it| it.folder == Some(id)).count();
            let detail = match count {
                0 => "It has no meetings.".to_owned(),
                1 => "Its meeting moves to No Folder.".to_owned(),
                count => format!("Its {count} meetings move to No Folder."),
            };
            (library.folder_name(id).unwrap_or_default(), detail)
        }
        Doomed::Note(id) => {
            let title = library.note(id).map(|it| it.title.as_str());
            let detail = "Its words, their Vietnamese and any kept audio are deleted from this \
                          Mac. You can’t undo this.";
            (title.unwrap_or_default(), detail.to_owned())
        }
    };
    let words = Words {
        question: &format!("Delete “{name}”?"),
        detail: &detail,
        confirm: "Delete",
        cancel: "Cancel",
        destructive: true,
    };
    let content = question::view(&words, colors, |ui: &mut Ui, confirmed, tx: &mut Tx| {
        ui.answer_delete(confirmed, tx);
    });
    let sheet = col()
        .w(question::SIZE.0)
        .radius(RADIUS)
        .border(1.0, colors.separator)
        .shadow(
            6.0,
            18.0,
            rune::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.22,
            },
        )
        .child(content.radius(RADIUS));
    let layer = col().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    Some(layer.key("deleting").center().child(sheet))
}

#[cfg(test)]
#[path = "library_window_tests.rs"]
mod tests;
