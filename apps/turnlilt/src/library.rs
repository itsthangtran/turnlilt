//! What the Library knows: every meeting and folder, the page that is open, and what a search found.
//! The core owns all of it. This only asks, off the main thread, and keeps the newest answer.

use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rune::{PopupItem, PopupMenu, TextEdit, Tx};
use turnlilt_core::notes::{Folder, FolderId, Found, NoteId, NoteSummary};
use turnlilt_core::{Core, CoreError};

use crate::app::Ui;
use crate::naming::Named;
use crate::note_window::Goal;
use crate::windows::{self, WindowId};

/// So many lines of one meeting show at most. The words are common then, and more of them help
/// nobody.
const MOST_LINES: usize = 20;

pub const UNREADABLE: &str = "Turnlilt couldn’t read your meetings.";
const NOT_FOUND: &str = "Couldn’t search your meetings. Try again.";
const GONE: &str = "This meeting was deleted.";
const NOT_MOVED: &str = "Couldn’t move the meeting. Try again.";
const NOT_DELETED: &str = "Couldn’t delete it. Try again.";
const IN_USE: &str = "This meeting is still being recorded or saved. Delete it after that.";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Place {
    /// Every meeting.
    #[default]
    Home,
    Folder(FolderId),
    NoFolder,
}

/// One line of the list of what a search found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// The meeting with this number.
    Note(usize),
    /// A line of it.
    Line(usize, usize),
    /// It has more lines than are listed.
    More(usize),
}

/// What waits for a yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doomed {
    Folder(FolderId),
    Note(NoteId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deleting {
    /// Where the question shows.
    pub window: WindowId,
    pub what: Doomed,
}

/// Without `Debug`, because names and titles are private.
pub struct Library {
    /// The revision of the core that was asked for last.
    revision: Option<u64>,
    /// Newest first.
    pub notes: Vec<NoteSummary>,
    /// In the order they were created.
    pub folders: Vec<Folder>,
    /// The first answer is there.
    pub is_read: bool,
    pub place: Place,
    /// The notes of `place`, as numbers in `notes`.
    pub shown: Vec<usize>,
    /// What went wrong last. It leaves with the next thing that works.
    pub problem: Option<&'static str>,
    pub sidebar: bool,
    pub query: TextEdit,
    /// The number of the newest search. An older one that still waits is left out.
    asked: Arc<AtomicU64>,
    /// `None` until the first answer. The last one stays while the next one is looked for.
    pub found: Option<Vec<Found>>,
    pub hits: Vec<Hit>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            revision: None,
            notes: Vec::new(),
            folders: Vec::new(),
            is_read: false,
            place: Place::Home,
            shown: Vec::new(),
            problem: None,
            sidebar: true,
            query: TextEdit::default(),
            asked: Arc::default(),
            found: None,
            hits: Vec::new(),
        }
    }
}

impl Library {
    pub fn note(&self, id: NoteId) -> Option<&NoteSummary> {
        self.notes.iter().find(|it| it.id == id)
    }

    pub fn folder_name(&self, id: FolderId) -> Option<&str> {
        let folder = self.folders.iter().find(|it| it.id == id);
        folder.map(|it| it.name.as_str())
    }

    pub fn is_searching(&self) -> bool {
        !self.words().trim().is_empty()
    }

    /// The words in the search field, also those that an input method still composes. With Telex that is
    /// the last word for as long as nothing follows it.
    pub fn words(&self) -> Cow<'_, str> {
        let edit = &self.query;
        match edit.preedit() {
            Some((composed, _)) if !composed.is_empty() => {
                let start = edit.anchor.min(edit.focus);
                let end = edit.anchor.max(edit.focus);
                Cow::Owned([&edit.text[..start], composed, &edit.text[end..]].concat())
            }
            _ => Cow::Borrowed(&edit.text),
        }
    }

    /// Opens a page and leaves the search.
    pub fn go(&mut self, place: Place) {
        self.place = place;
        self.query = TextEdit::default();
        self.leave_gone();
        self.forget_hits();
        self.arrange();
    }

    /// What was gone no longer matters once the user goes on.
    fn leave_gone(&mut self) {
        self.problem.take_if(|it| *it == GONE);
    }

    fn forget_hits(&mut self) {
        self.asked.fetch_add(1, Ordering::Relaxed);
        self.found = None;
        self.hits.clear();
    }

    fn arrange(&mut self) {
        let place = self.place;
        let is_here = |note: &NoteSummary| match place {
            Place::Home => true,
            Place::Folder(id) => note.folder == Some(id),
            Place::NoFolder => note.folder.is_none(),
        };
        let here = self.notes.iter().enumerate();
        self.shown = here
            .filter(|(_, note)| is_here(note))
            .map(|(at, _)| at)
            .collect();
    }

    /// Shows a new folder before the next list has it, so that it can get the keyboard at once.
    pub fn add_folder(&mut self, id: FolderId, name: String) {
        if self.folder_name(id).is_none() {
            self.folders.push(Folder {
                id,
                name: name.into(),
            });
        }
    }

    fn list(&mut self, answer: Result<(Vec<NoteSummary>, Vec<Folder>), CoreError>) {
        match answer {
            Ok((notes, folders)) => {
                (self.notes, self.folders, self.is_read) = (notes, folders, true);
                // A new folder can be open before the first list that has it, but not a deleted one.
                if let Place::Folder(id) = self.place
                    && self.folder_name(id).is_none()
                {
                    self.place = Place::Home;
                }
                if self.problem == Some(UNREADABLE) {
                    self.problem = None;
                }
            }
            Err(_) => {
                self.problem = Some(UNREADABLE);
                self.revision = None; // the next change of any kind tries again
            }
        }
        self.arrange();
    }

    pub(crate) fn take_found(&mut self, found: Vec<Found>) {
        self.hits.clear();
        for (number, note) in found.iter().enumerate() {
            self.hits.push(Hit::Note(number));
            let lines = 0..note.lines.len();
            self.hits.extend(lines.map(|line| Hit::Line(number, line)));
            if note.has_more {
                self.hits.push(Hit::More(number));
            }
        }
        self.found = Some(found);
    }
}

/// The ID as text, for keys and menus.
pub fn hex(id: &[u8; 16]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(32);
    for byte in id {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

impl Ui {
    /// Lists everything again when the core says that something changed.
    pub(crate) fn follow_library(&mut self, tx: &mut Tx) {
        let revision = self.state.as_ref().map(|state| state.library_revision);
        if self.library.revision == revision {
            return;
        }
        self.library.revision = revision;
        self.read(
            tx,
            |core| Ok((core.notes()?, core.folders()?)),
            |ui, answer, tx| {
                ui.library.list(answer);
                ui.note.name(&ui.library.notes);
                if ui.library.is_searching() {
                    ui.search(tx);
                }
            },
        );
    }

    /// Looks for the words in the search field.
    pub fn search(&mut self, tx: &mut Tx) {
        if !self.library.is_searching() {
            return self.library.forget_hits();
        }
        let words = self.library.words().trim().to_owned();
        let asked = Arc::clone(&self.library.asked);
        let number = asked.fetch_add(1, Ordering::Relaxed) + 1;
        self.read(
            tx,
            move |core| {
                // While the user types, only the newest words are worth a look.
                let is_newest = asked.load(Ordering::Relaxed) == number;
                is_newest.then(|| core.search(&words, MOST_LINES))
            },
            move |ui, found, _| {
                let library = &mut ui.library;
                if library.asked.load(Ordering::Relaxed) != number {
                    return;
                }
                match found {
                    Some(Ok(found)) => {
                        library.take_found(found);
                        if library.problem == Some(NOT_FOUND) {
                            library.problem = None;
                        }
                    }
                    Some(Err(_)) => {
                        library.take_found(Vec::new());
                        library.problem = Some(NOT_FOUND);
                    }
                    None => {}
                }
            },
        );
    }

    pub fn clear_search(&mut self) {
        // An edit that is not focused would take the keyboard from its field.
        let has_keyboard = self.library.query.focused;
        self.library.query = TextEdit::default();
        self.library.query.focused = has_keyboard;
        self.library.forget_hits();
    }

    /// Opens what a search found, at the line if it is one.
    pub fn open_hit(&mut self, hit: Hit, tx: &mut Tx) {
        let found = self.library.found.as_ref();
        let (Hit::Note(number) | Hit::Line(number, _) | Hit::More(number)) = hit;
        let Some(note) = found.and_then(|it| it.get(number)) else {
            return;
        };
        let line = match hit {
            Hit::Line(_, line) => note.lines.get(line),
            Hit::Note(_) | Hit::More(_) => None,
        };
        let goal = line.map(|line| Goal {
            session: line.session,
            place: line.sentence.places[0].clone(),
        });
        self.open_stored(note.note, goal, tx);
    }

    /// Shows this meeting in the note window. The one that records shows as Open Note shows it.
    pub fn open_stored(&mut self, id: NoteId, goal: Option<Goal>, tx: &mut Tx) {
        let is_live = self.library.note(id).is_some_and(NoteSummary::is_in_use);
        if is_live && self.recording_note() {
            self.note.choose(None, None);
            windows::open(self, tx, WindowId::Note);
            return;
        }
        self.note.choose(Some(id), goal);
        self.read(
            tx,
            move |core| core.note(&id),
            move |ui, note, tx| {
                // The list or the result can be older than a deletion.
                let is_gone = |error: &CoreError| error.code().as_str() == "request.invalid";
                if note.as_ref().is_err_and(is_gone) {
                    ui.library.problem = Some(GONE);
                    ui.forget_note(id);
                    ui.library.revision = None;
                    return ui.follow_library(tx);
                }
                ui.library.leave_gone();
                ui.note.chosen_opened(id, note);
                windows::open(ui, tx, WindowId::Note);
            },
        );
    }

    fn recording_note(&self) -> bool {
        let state = self.state.as_ref();
        state.is_some_and(|state| state.meeting.meeting.is_some())
    }

    pub(crate) fn read_chosen(&mut self, tx: &mut Tx) {
        let Some(id) = self.note.chosen() else { return };
        self.read(
            tx,
            move |core| core.note(&id),
            move |ui, note, _| ui.note.chosen_opened(id, note),
        );
    }

    pub fn move_note(&mut self, id: NoteId, folder: Option<FolderId>, tx: &mut Tx) {
        if self.library.note(id).is_some_and(|it| it.folder == folder) {
            return;
        }
        self.change(
            tx,
            move |core| core.move_note(&id, folder),
            |ui, moved, _| ui.library.problem = moved.err().map(|_| NOT_MOVED),
        );
    }

    /// Asks first. Nothing brings a deleted meeting back.
    pub fn ask_to_delete(&mut self, window: WindowId, what: Doomed) {
        self.deleting = Some(Deleting { window, what });
    }

    pub fn answer_delete(&mut self, confirmed: bool, tx: &mut Tx) {
        let Some(Deleting { what, .. }) = self.deleting.take().filter(|_| confirmed) else {
            return;
        };
        self.change(
            tx,
            move |core| match what {
                Doomed::Folder(id) => core.delete_folder(id),
                Doomed::Note(id) => core.delete_note(&id),
            },
            move |ui, deleted, _| {
                ui.library.problem = deleted.as_ref().err().map(|error| {
                    if error.code().as_str() == "note.in_use" {
                        IN_USE
                    } else {
                        NOT_DELETED
                    }
                });
                if let (Doomed::Note(id), Ok(())) = (what, deleted) {
                    ui.forget_note(id);
                }
            },
        );
    }

    /// The note is gone, so its words leave the screen at once.
    fn forget_note(&mut self, id: NoteId) {
        if self.note.shows(id)
            && let Some(window) = &self.note_window
        {
            window.close();
        }
        if self.note.forget(id) {
            self.read_note(None); // the menu offers the newest one that is left
        }
    }

    /// Reads the store off the main thread and brings the answer back.
    fn read<T: Send + 'static>(
        &mut self,
        tx: &mut Tx,
        read: impl FnOnce(&Core) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Tx) + Send + 'static,
    ) {
        self.off_thread(false, tx, read, then);
    }

    /// The same for a change. Changes and reads do not wait for each other.
    pub(crate) fn change<T: Send + 'static>(
        &mut self,
        tx: &mut Tx,
        change: impl FnOnce(&Core) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Tx) + Send + 'static,
    ) {
        self.off_thread(true, tx, change, then);
    }

    fn off_thread<T: Send + 'static>(
        &mut self,
        changes: bool,
        tx: &mut Tx,
        job: impl FnOnce(&Core) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Tx) + Send + 'static,
    ) {
        let worker = if changes { &self.saver } else { &self.reader };
        if let (Some(worker), Some(app)) = (worker, self.app.clone()) {
            worker.save(
                move |core, _| job(core),
                move |answer| app.update(move |ui, tx| then(ui, answer, tx)),
            );
        } else if let Some(core) = self.core.as_ref().map(|core| core.share()) {
            // Without an event loop, as in tests, nothing could bring the answer back.
            then(self, job(&core), tx);
            if changes {
                self.refresh(tx);
            }
        }
    }
}

// Menus

const OPEN: &str = "open";
const RENAME: &str = "rename";
const DELETE: &str = "delete";
const MOVE: &str = "move-";

/// The folders to choose from, with a check at the one that has the note.
pub fn folder_menu(library: &Library, id: NoteId) -> PopupMenu {
    let folder = library.note(id).and_then(|it| it.folder);
    let item = |id: Option<&[u8; 16]>, name: &str, is_here| {
        let id = id.map_or_else(|| "none".to_owned(), hex);
        PopupItem::new(format!("{MOVE}{id}"), name).checked(is_here)
    };
    let mut menu = PopupMenu::new().item(item(None, "No Folder", folder.is_none()));
    if !library.folders.is_empty() {
        menu = menu.separator();
    }
    menu.items(library.folders.iter().map(|it| {
        let is_here = folder == Some(it.id);
        item(Some(&it.id.0), it.name.as_str(), is_here)
    }))
}

/// For a meeting in a list.
pub fn note_menu(library: &Library, id: NoteId) -> PopupMenu {
    let is_free = !library.note(id).is_some_and(NoteSummary::is_in_use);
    PopupMenu::new()
        .item(PopupItem::new(OPEN, "Open"))
        .item(PopupItem::new(RENAME, "Rename").enabled(is_free))
        .submenu("Move to", folder_menu(library, id))
        .separator()
        .item(PopupItem::new(DELETE, "Delete Meeting…").enabled(is_free))
}

pub fn pick_for_note(ui: &mut Ui, window: WindowId, id: NoteId, picked: Option<&str>, tx: &mut Tx) {
    match picked {
        Some(OPEN) => ui.open_stored(id, None, tx),
        Some(RENAME) => {
            let what = if window == WindowId::Note {
                Named::Title(id)
            } else {
                Named::Row(id)
            };
            ui.start_naming(window, what, tx);
        }
        Some(DELETE) => ui.ask_to_delete(window, Doomed::Note(id)),
        Some(other) => {
            let folder = other.strip_prefix(MOVE);
            let mut folders = ui.library.folders.iter().map(|it| it.id);
            let chosen = folders.find(|it| folder == Some(hex(&it.0).as_str()));
            ui.move_note(id, chosen, tx);
        }
        None => {}
    }
}

/// For a folder in the sidebar.
pub fn sidebar_menu() -> PopupMenu {
    PopupMenu::new()
        .item(PopupItem::new(RENAME, "Rename"))
        .separator()
        .item(PopupItem::new(DELETE, "Delete Folder…"))
}

pub fn pick_for_folder(
    ui: &mut Ui,
    window: WindowId,
    id: FolderId,
    picked: Option<&str>,
    tx: &mut Tx,
) {
    match picked {
        Some(RENAME) => ui.start_naming(window, Named::Folder(id), tx),
        Some(DELETE) => ui.ask_to_delete(window, Doomed::Folder(id)),
        _ => {}
    }
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
