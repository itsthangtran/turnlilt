//! What the Library knows: every meeting and project, the page that is open, and what a search found.
//! The core owns all of it. This only asks, off the main thread, and keeps the newest answer.

use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rune::{PopupItem, PopupMenu, TextEdit, Tx};
use turnlilt_core::notes::{Found, NoteId, NoteSummary, Project, ProjectId};
use turnlilt_core::session::Phase;
use turnlilt_core::{Core, CoreError};

use crate::app::Ui;
use crate::naming::Named;
use crate::note_window::Goal;
use crate::project_choice::NO_PROJECT;
use crate::project_page::{CODE_TAKEN, Tab};
use crate::windows::{self, WindowId};

const MOST_LINES_PER_MEETING: usize = 20;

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
    Project(ProjectId),
    NoProject,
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
    Project(ProjectId),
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
    revision: Option<u64>,
    /// Newest first.
    pub notes: Vec<NoteSummary>,
    /// In the order they were created.
    pub projects: Vec<Project>,
    /// The first answer is there.
    pub is_read: bool,
    pub place: Place,
    /// What the page of a project shows.
    pub tab: Tab,
    /// The notes of `place`, as numbers in `notes`.
    pub shown: Vec<usize>,
    problem: Option<&'static str>,
    pub sidebar: bool,
    pub query: TextEdit,
    newest_search: Arc<AtomicU64>,
    /// `None` until the first answer. The last one stays while the next one is looked for.
    pub found: Option<Vec<Found>>,
    pub hits: Vec<Hit>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            revision: None,
            notes: Vec::new(),
            projects: Vec::new(),
            is_read: false,
            place: Place::Home,
            tab: Tab::default(),
            shown: Vec::new(),
            problem: None,
            sidebar: true,
            query: TextEdit::default(),
            newest_search: Arc::default(),
            found: None,
            hits: Vec::new(),
        }
    }
}

impl Library {
    /// What went wrong last. It leaves with the next thing that works.
    pub fn problem(&self) -> Option<&'static str> {
        self.problem
    }

    pub fn note(&self, id: NoteId) -> Option<&NoteSummary> {
        self.notes.iter().find(|it| it.id == id)
    }

    pub fn project(&self, id: ProjectId) -> Option<&Project> {
        self.projects.iter().find(|it| it.id == id)
    }

    pub fn project_name(&self, id: ProjectId) -> Option<&str> {
        self.project(id).map(|it| it.name.as_str())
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

    fn read_again_with_the_next_change(&mut self) {
        self.revision = None;
    }

    fn forget_hits(&mut self) {
        self.newest_search.fetch_add(1, Ordering::Relaxed);
        self.found = None;
        self.hits.clear();
    }

    fn arrange(&mut self) {
        let place = self.place;
        let is_here = |note: &NoteSummary| match place {
            Place::Home => true,
            Place::Project(id) => note.project == Some(id),
            Place::NoProject => note.project.is_none(),
        };
        let here = self.notes.iter().enumerate();
        self.shown = here
            .filter(|(_, note)| is_here(note))
            .map(|(at, _)| at)
            .collect();
    }

    fn list(&mut self, notes: Vec<NoteSummary>, projects: Vec<Project>) {
        (self.notes, self.projects, self.is_read) = (notes, projects, true);
        if let Place::Project(id) = self.place
            && self.project(id).is_none()
        {
            self.place = Place::Home;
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
    pub(crate) fn follow_library(&mut self, tx: &mut Tx) {
        let revision = self.state.as_ref().map(|state| state.library_revision);
        if self.library.revision == revision {
            return;
        }
        self.library.revision = revision;
        self.read(
            tx,
            |core| Ok((core.notes()?, core.projects()?)),
            |ui, answer: Result<_, CoreError>, tx| {
                match answer {
                    Ok((notes, projects)) => {
                        ui.library.list(notes, projects);
                        ui.solved(UNREADABLE);
                    }
                    Err(_) => {
                        ui.library.read_again_with_the_next_change();
                        if ui.library.problem != Some(UNREADABLE) {
                            ui.show_problem(WindowId::Library, Some(UNREADABLE));
                        }
                    }
                }
                ui.note.name(&ui.library.notes);
                if ui.library.is_searching() {
                    ui.search(tx);
                }
            },
        );
    }

    /// Opens a page and leaves the search.
    pub fn go(&mut self, place: Place) {
        self.library.place = place;
        self.library.tab = Tab::default();
        self.library.query = TextEdit::default();
        self.solved(GONE);
        self.solved(CODE_TAKEN);
        self.library.forget_hits();
        self.library.arrange();
    }

    /// Looks for the words in the search field.
    pub fn search(&mut self, tx: &mut Tx) {
        if !self.library.is_searching() {
            return self.library.forget_hits();
        }
        let words = self.library.words().trim().to_owned();
        let newest_search = Arc::clone(&self.library.newest_search);
        let number = newest_search.fetch_add(1, Ordering::Relaxed) + 1;
        self.read(
            tx,
            move |core| {
                let is_newest = newest_search.load(Ordering::Relaxed) == number;
                is_newest.then(|| core.search(&words, MOST_LINES_PER_MEETING))
            },
            move |ui, found, _| {
                let library = &mut ui.library;
                if library.newest_search.load(Ordering::Relaxed) != number {
                    return;
                }
                match found {
                    Some(Ok(found)) => {
                        library.take_found(found);
                        ui.solved(NOT_FOUND);
                    }
                    Some(Err(_)) => {
                        library.take_found(Vec::new());
                        ui.show_problem(WindowId::Library, Some(NOT_FOUND));
                    }
                    None => {}
                }
            },
        );
    }

    pub fn clear_search(&mut self) {
        // Forced by Rune: an edit that is not focused takes the keyboard from its field.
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
        self.open_stored(WindowId::Library, note.note, goal, tx);
    }

    /// Shows this meeting in the note window. The one that records shows as Open Note shows it.
    pub fn open_stored(&mut self, window: WindowId, id: NoteId, goal: Option<Goal>, tx: &mut Tx) {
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
                let is_gone = |error: &CoreError| error.code().as_str() == "request.invalid";
                if note.as_ref().is_err_and(is_gone) {
                    let note_closes = ui.note.shows(id);
                    let stays = if note_closes {
                        WindowId::Library
                    } else {
                        window
                    };
                    ui.show_problem(stays, Some(GONE));
                    ui.forget_note(id);
                    ui.library.revision = None;
                    return ui.follow_library(tx);
                }
                ui.solved(GONE);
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

    /// The note of a meeting that runs goes with the project of the meeting, so that its questions and
    /// its note never belong to two projects.
    pub fn move_note(
        &mut self,
        window: WindowId,
        id: NoteId,
        project: Option<ProjectId>,
        tx: &mut Tx,
    ) {
        if self
            .library
            .note(id)
            .is_some_and(|it| it.project == project)
        {
            return;
        }
        self.change(
            tx,
            move |core| {
                let state = core.state();
                let meeting = state.meeting.meeting.as_ref();
                let is_live = meeting.is_some_and(|it| it.saved.is_some_and(|it| it.note == id))
                    && matches!(state.meeting.phase, Phase::Preparing | Phase::Recording);
                if is_live {
                    core.choose_project(project)
                } else {
                    core.move_note(&id, project)
                }
            },
            move |ui, moved, _| ui.show_problem(window, moved.err().map(|_| NOT_MOVED)),
        );
    }

    pub(crate) fn show_problem(&mut self, window: WindowId, problem: Option<&'static str>) {
        let gone = std::mem::replace(&mut self.library.problem, problem);
        if let Some(problem) = problem {
            self.say(window, problem);
        } else {
            self.unsaid.take_if(|it| Some(it.words) == gone);
        }
    }

    fn solved(&mut self, problem: &'static str) {
        if self.library.problem == Some(problem) {
            self.show_problem(WindowId::Library, None);
        }
    }

    /// Asks first. Nothing brings a deleted meeting back.
    pub fn ask_to_delete(&mut self, window: WindowId, what: Doomed) {
        self.deleting = Some(Deleting { window, what });
    }

    pub fn answer_delete(&mut self, confirmed: bool, tx: &mut Tx) {
        let Some(Deleting { window, what }) = self.deleting.take().filter(|_| confirmed) else {
            return;
        };
        self.change(
            tx,
            move |core| match what {
                Doomed::Project(id) => core.delete_project(id),
                Doomed::Note(id) => core.delete_note(&id),
            },
            move |ui, deleted, _| {
                let problem = deleted.as_ref().err().map(|error| {
                    if error.code().as_str() == "note.in_use" {
                        IN_USE
                    } else {
                        NOT_DELETED
                    }
                });
                ui.show_problem(window, problem);
                if let (Doomed::Note(id), Ok(())) = (what, deleted) {
                    ui.forget_note(id);
                }
            },
        );
    }

    fn forget_note(&mut self, id: NoteId) {
        if self.note.shows(id)
            && let Some(window) = &self.note_window
        {
            window.close();
        }
        if self.note.forget(id) {
            self.read_note(None);
        }
    }

    fn read<T: Send + 'static>(
        &mut self,
        tx: &mut Tx,
        read: impl FnOnce(&Core) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Tx) + Send + 'static,
    ) {
        self.off_thread(false, tx, read, then);
    }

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
            worker.save(job, move |answer| {
                app.update(move |ui, tx| then(ui, answer, tx))
            });
        } else if let Some(core) = self.core.as_ref().map(|core| core.share()) {
            then(self, job(&core), tx);
            if changes {
                self.refresh(tx);
            }
        }
    }
}

const OPEN: &str = "open";
const RENAME: &str = "rename";
const DELETE: &str = "delete";
const MOVE: &str = "move-";

/// The projects to choose from, with a check at the one that has the note.
pub fn project_menu(library: &Library, id: NoteId) -> PopupMenu {
    let project = library.note(id).and_then(|it| it.project);
    let item = |id: Option<&[u8; 16]>, name: &str, is_here| {
        let id = id.map_or_else(|| "none".to_owned(), hex);
        PopupItem::new(format!("{MOVE}{id}"), name).checked(is_here)
    };
    let mut menu = PopupMenu::new().item(item(None, NO_PROJECT, project.is_none()));
    if !library.projects.is_empty() {
        menu = menu.separator();
    }
    menu.items(library.projects.iter().map(|it| {
        let is_here = project == Some(it.id);
        item(Some(&it.id.0), it.name.as_str(), is_here)
    }))
}

/// For a meeting in a list.
pub fn note_menu(library: &Library, id: NoteId) -> PopupMenu {
    let is_free = !library.note(id).is_some_and(NoteSummary::is_in_use);
    PopupMenu::new()
        .item(PopupItem::new(OPEN, "Open"))
        .item(PopupItem::new(RENAME, "Rename").enabled(is_free))
        .submenu("Move to Project", project_menu(library, id))
        .separator()
        .item(PopupItem::new(DELETE, "Delete Meeting…").enabled(is_free))
}

pub fn pick_for_note(ui: &mut Ui, window: WindowId, id: NoteId, picked: Option<&str>, tx: &mut Tx) {
    match picked {
        Some(OPEN) => ui.open_stored(window, id, None, tx),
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
            let project = other.strip_prefix(MOVE);
            let mut projects = ui.library.projects.iter().map(|it| it.id);
            let chosen = projects.find(|it| project == Some(hex(&it.0).as_str()));
            ui.move_note(window, id, chosen, tx);
        }
        None => {}
    }
}

/// For a project in the sidebar.
pub fn sidebar_menu() -> PopupMenu {
    PopupMenu::new()
        .item(PopupItem::new(RENAME, "Rename"))
        .separator()
        .item(PopupItem::new(DELETE, "Delete Project…"))
}

pub fn pick_for_project(
    ui: &mut Ui,
    window: WindowId,
    id: ProjectId,
    picked: Option<&str>,
    tx: &mut Tx,
) {
    match picked {
        Some(RENAME) => ui.start_naming(window, Named::Project(id), tx),
        Some(DELETE) => ui.ask_to_delete(window, Doomed::Project(id)),
        _ => {}
    }
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
