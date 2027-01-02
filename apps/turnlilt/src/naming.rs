//! Typing the name of a project or of a meeting, in the place where the name stands. Return and
//! leaving the field save it, Escape keeps the old one. The store checks the name.

use rune::{El, Key, KeyEvent, LiveRegion, TextEdit, Tx, col, el};
use turnlilt_core::CoreError;
use turnlilt_core::notes::{NoteId, ProjectId};

use crate::app::Ui;
use crate::controls::{Colors, field_problem, name_field};
use crate::library::hex;
use crate::project_page::create;
use crate::windows::WindowId;

/// Where a name is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    NewProject,
    Project(ProjectId),
    /// In a list of the Library.
    Row(NoteId),
    /// Above the note.
    Title(NoteId),
}

impl Named {
    const fn label(self) -> &'static str {
        match self {
            Self::NewProject | Self::Project(_) => "Project name",
            Self::Row(_) | Self::Title(_) => "Meeting title",
        }
    }

    // Forced by Rune: it gives the keyboard of a field that goes to whatever comes next.
    fn focus_after(self, created: Option<ProjectId>) -> String {
        match (self, created) {
            (Self::Project(id), _) | (Self::NewProject, Some(id)) => {
                format!("project-{}", hex(&id.0))
            }
            (Self::NewProject, None) => "add-project".to_owned(),
            (Self::Row(id), _) => format!("note-{}", hex(&id.0)),
            (Self::Title(_), _) => "more".to_owned(),
        }
    }
}

/// The one name that is being typed. Without `Debug`, because names are private.
pub struct Naming {
    pub window: WindowId,
    pub what: Named,
    edit: TextEdit,
    before: String,
    problem: Option<&'static str>,
    saving: bool,
    user_left: bool,
}

impl Naming {
    pub fn is_at(&self, window: WindowId, what: Named) -> bool {
        self.window == window && self.what == what
    }
}

const NOT_SAVED: &str = "Couldn’t save the name. Try again.";

fn problem(error: &CoreError, what: Named) -> &'static str {
    match (error.code().as_str(), what) {
        ("name.taken", _) => "Another project has this name.",
        ("name.invalid", Named::NewProject | Named::Project(_)) => {
            "Use a name with 1 to 60 characters."
        }
        ("name.invalid", Named::Row(_) | Named::Title(_)) => {
            "Use a title with 1 to 200 characters."
        }
        _ => NOT_SAVED,
    }
}

/// The field, with what is wrong with the name.
pub fn field(naming: &Naming, style: rune::tok::TextStyle, colors: &Colors) -> El {
    let field = name_field(&naming.edit, style, naming.what.label(), colors)
        .on_edit(|ui: &mut Ui| {
            let naming = ui.naming.get_or_insert_with(Naming::none);
            &mut naming.edit
        })
        .on_submit(|ui: &mut Ui, tx: &mut Tx| ui.save_name(tx))
        .on_key_preview(|ui: &mut Ui, key: &KeyEvent, tx: &mut Tx| {
            let leaves = key.key == Key::Escape;
            if leaves && let Some(naming) = ui.naming.take() {
                tx.focus_when_shown(naming.what.focus_after(None), true);
            }
            leaves
        })
        .on_focus_change(|ui: &mut Ui, has_focus, tx: &mut Tx| {
            if !has_focus {
                ui.leave_name(tx);
            }
        })
        .w_full();
    col().grow(1.0).gap(4.0).child(field).children(
        naming
            .problem
            .map(|it| field_problem(it, LiveRegion::Off, colors)),
    )
}

/// Gives the keyboard to what should have it next. An answer of the store comes without a window, and
/// only something in the window can ask for its keyboard.
pub fn next_focus(ui: &Ui, window: WindowId) -> Option<El> {
    let (_, key) = ui.next_focus.as_ref().filter(|it| it.0 == window)?;
    let asks = el()
        .key(format!("focus-{key}"))
        .on_mount(|ui: &mut Ui, tx: &mut Tx| {
            if let Some((_, key)) = ui.next_focus.take() {
                tx.focus_when_shown(key, true);
            }
        });
    Some(asks)
}

impl Naming {
    fn none() -> Self {
        Self {
            window: WindowId::Library,
            what: Named::NewProject,
            edit: TextEdit::default(),
            before: String::new(),
            problem: None,
            saving: false,
            user_left: false,
        }
    }
}

impl Ui {
    pub fn start_naming(&mut self, window: WindowId, what: Named, tx: &mut Tx) {
        let before = match what {
            Named::NewProject => String::new(),
            Named::Project(id) => self.library.project_name(id).unwrap_or_default().to_owned(),
            Named::Row(id) | Named::Title(id) => {
                let note = self.library.note(id);
                note.map_or_else(String::new, |it| it.title.as_str().to_owned())
            }
        };
        let mut edit = TextEdit::new(before.as_str());
        (edit.anchor, edit.focus) = (0, before.len());
        self.naming = Some(Naming {
            window,
            what,
            edit,
            before,
            ..Naming::none()
        });
        tx.focus_when_shown("name", true);
    }

    fn leave_name(&mut self, tx: &mut Tx) {
        let has_no_name_to_save = |it: &Naming| it.edit.text.trim().is_empty();
        if self.naming.as_ref().is_some_and(has_no_name_to_save) {
            self.naming = None;
        } else if let Some(naming) = &mut self.naming {
            naming.user_left = true;
            self.save_name(tx);
        }
    }

    pub fn save_name(&mut self, tx: &mut Tx) {
        let Some(naming) = self.naming.as_mut().filter(|it| !it.saving) else {
            return;
        };
        let name = naming.edit.text.trim().to_owned();
        let (window, what) = (naming.window, naming.what);
        if name == naming.before && !name.is_empty() {
            if !naming.user_left {
                tx.focus_when_shown(what.focus_after(None), true);
            }
            self.naming = None;
            return;
        }
        naming.saving = true;
        self.change(
            tx,
            move |core| match what {
                Named::NewProject => create(core, |core| core.create_project(&name)).map(Some),
                Named::Project(id) => core.rename_project(id, &name).map(|()| None),
                Named::Row(id) | Named::Title(id) => core.rename_note(&id, &name).map(|()| None),
            },
            move |ui, saved, tx| {
                let shown = ui.naming.as_mut().filter(|it| it.what == what);
                match saved {
                    Ok(created) => {
                        if let Some(naming) = shown {
                            if !naming.user_left {
                                let id = created.as_ref().map(|it| it.0);
                                ui.next_focus = Some((naming.window, what.focus_after(id)));
                            }
                            ui.naming = None;
                        }
                        if let Some(created) = created {
                            ui.project_created(created, tx);
                        }
                    }
                    Err(error) => match shown {
                        Some(naming) => {
                            naming.saving = false;
                            naming.user_left = false;
                            let problem = problem(&error, what);
                            naming.problem = Some(problem);
                            ui.say(window, problem);
                        }
                        None => ui.show_problem(window, Some(NOT_SAVED)),
                    },
                }
            },
        );
    }

    #[cfg(test)]
    pub fn type_name(&mut self, name: &str) {
        self.naming.as_mut().unwrap().edit = TextEdit::new(name);
    }
}
