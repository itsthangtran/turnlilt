//! The page of a project in the Library, with its meetings and its context. What the user does with a
//! project is here too, whatever window or menu he does it in.

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use rune::{Color, El, PopupItem, PopupMenu, Tx, col, row, text};
use turnlilt_core::answers::SpeakingStyle;
use turnlilt_core::notes::{Project, ProjectId};
use turnlilt_core::session::Phase;
use turnlilt_core::{Core, CoreError};

use crate::app::{Command, Ui};
use crate::controls::{Colors, HELP, LABEL, STRONG, button, main_button};
use crate::library::{Place, hex};
use crate::library_window::{meetings, page, quiet, title};
use crate::meeting_text;
use crate::messages;
use crate::naming::Named;
use crate::note::Clock;
use crate::platform;
use crate::speaking_style::{OF_A_PROJECT, style_button};
use crate::windows::WindowId;

const ONLY_TRACKED: &str =
    "Only files that Git tracks. Nothing is read until you click Find Answer.";
const EMPTY: &str = "No meetings in this project.";
const NEW: &str = "new";
const FROM_FOLDER: &str = "from-folder";

pub const CODE_TAKEN: &str = "Another project already uses this folder. Choose a different one.";
const NOT_A_FOLDER: &str = "This folder can’t be used. Choose a different one.";
const NO_DIALOG: &str = "The folder dialog couldn’t open. Try again.";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Meetings,
    Context,
}

/// What a folder from the dialog is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeFor {
    ANewProject,
    Project(ProjectId),
}

/// A new project, and every project that there is now.
pub type Created = (ProjectId, Vec<Project>);

pub fn create(
    core: &Core,
    make: impl FnOnce(&Core) -> Result<ProjectId, CoreError>,
) -> Result<Created, CoreError> {
    let id = make(core)?;
    Ok((id, core.projects()?))
}

fn problem(error: &CoreError) -> &'static str {
    match error.code().as_str() {
        "project.code_taken" => CODE_TAKEN,
        "request.invalid" => NOT_A_FOLDER,
        _ => messages::PROJECT_NOT_CHANGED,
    }
}

/// For the + beside Projects.
pub fn add_menu() -> PopupMenu {
    PopupMenu::new()
        .item(PopupItem::new(NEW, "New Project"))
        .item(PopupItem::new(FROM_FOLDER, "From a Code Folder…"))
}

pub fn pick_to_add(ui: &mut Ui, window: WindowId, picked: Option<&str>, tx: &mut Tx) {
    match picked {
        Some(NEW) => ui.start_naming(window, Named::NewProject, tx),
        Some(FROM_FOLDER) => ui.ask_for_code(window, CodeFor::ANewProject),
        _ => {}
    }
}

impl Ui {
    /// Answers and new meetings use this project from now on, and so does the meeting that records.
    pub fn choose_project(&mut self, project: Option<ProjectId>, tx: &mut Tx) {
        self.change(
            tx,
            move |core| core.choose_project(project),
            |ui, chosen, _| ui.project_chosen(chosen.is_err()),
        );
    }

    /// Starts a meeting that belongs to this project.
    pub fn start_in(&mut self, project: ProjectId, tx: &mut Tx) {
        self.change(
            tx,
            move |core| core.choose_project(Some(project)),
            |ui, chosen, tx| {
                let problem = chosen.as_ref().err().map(problem);
                ui.show_problem(WindowId::Library, problem);
                ui.project_chosen(false);
                if chosen.is_ok() {
                    ui.run(Command::Start, tx);
                }
            },
        );
    }

    fn project_chosen(&mut self, failed: bool) {
        self.problems.project_not_chosen = failed;
        self.render();
    }

    fn ask_for_code(&mut self, window: WindowId, code_for: CodeFor) {
        let number = window.window(self).as_ref();
        let number = number.and_then(|it| it.window_number());
        let (Some(number), Some(app)) = (number, self.app.clone()) else {
            return;
        };
        let opened = platform::ask_for_folder(number, move |folder| {
            if let Some(folder) = folder {
                app.update(move |ui, tx| ui.use_code(window, code_for, folder, tx));
            }
        });
        self.show_problem(window, (!opened).then_some(NO_DIALOG));
    }

    /// The user picked this folder in the dialog.
    pub fn use_code(&mut self, window: WindowId, code_for: CodeFor, folder: PathBuf, tx: &mut Tx) {
        match code_for {
            CodeFor::Project(id) => {
                self.change_project(tx, move |core| core.set_project_code(id, Some(&folder)));
            }
            CodeFor::ANewProject => self.change(
                tx,
                move |core| create(core, |core| core.create_project_from(&folder)),
                move |ui, created, tx| {
                    ui.show_problem(window, created.as_ref().err().map(problem));
                    if let Ok(created) = created {
                        let row = format!("project-{}", hex(&created.0.0));
                        ui.next_focus = Some((window, row));
                        ui.project_created(created, tx);
                    }
                },
            ),
        }
    }

    /// Opens the page of a new project. The first one is used at once, but never for a meeting that
    /// began without it.
    pub fn project_created(&mut self, (id, projects): Created, tx: &mut Tx) {
        self.library.projects = projects;
        self.go(Place::Project(id));
        let state = self.core.as_ref().map(|core| core.state());
        let is_first = state.is_some_and(|state| {
            let answers = &state.preferences.answers;
            state.meeting.phase == Phase::Idle
                && answers.chosen.is_none()
                && answers.projects.len() == 1
        });
        if is_first {
            self.choose_project(Some(id), tx);
        }
    }

    fn change_project(
        &mut self,
        tx: &mut Tx,
        change: impl FnOnce(&Core) -> Result<(), CoreError> + Send + 'static,
    ) {
        self.change(tx, change, |ui, changed, _| {
            ui.show_problem(WindowId::Library, changed.as_ref().err().map(problem));
        });
    }

    fn set_style(&mut self, id: ProjectId, style: Option<SpeakingStyle>, tx: &mut Tx) {
        self.change_project(tx, move |core| core.set_project_style(id, style));
    }
}

pub fn view(ui: &Ui, project: &Project, clock: Clock, now: i64, colors: Colors) -> El {
    let library = &ui.library;
    let tab = library.tab;
    let heading = row()
        .w_full()
        .gap(16.0)
        .justify_between()
        .child(title(project.name.as_str(), &colors).shrink().min_w(0.0))
        .child(start(ui, project.id, now, &colors));
    let tabs = row()
        .w_full()
        .gap(16.0)
        .mt(12.0)
        .mb(20.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], colors.separator)
        .child(tab_button(
            "meetings",
            "Meetings",
            Tab::Meetings,
            tab,
            &colors,
        ))
        .child(tab_button("context", "Context", Tab::Context, tab, &colors));
    let is_empty = library.shown.is_empty() && library.is_read && tab == Tab::Meetings;
    let heading = col()
        .w_full()
        .child(heading)
        .child(tabs)
        .children(is_empty.then(|| quiet(EMPTY, &colors)));
    let content = match tab {
        Tab::Meetings => meetings(library, clock, now, colors),
        Tab::Context => context(project, std::env::home_dir().as_deref(), &colors),
    };
    page(format!("page-{}", hex(&project.id.0)), heading, content)
}

fn start(ui: &Ui, project: ProjectId, now: i64, colors: &Colors) -> El {
    let now = UNIX_EPOCH + Duration::from_millis(now.max(0).unsigned_abs());
    let state = ui.state.as_ref();
    let menu = state.map(|state| meeting_text::menu(&state.meeting, true, now));
    if menu.as_ref().is_some_and(|it| it.fix.is_some()) {
        let fix = button("fix", "Fix…", colors);
        return fix.on_press(|ui: &mut Ui, tx: &mut Tx| ui.run(Command::Fix, tx));
    }
    let can_start = menu.is_some_and(|it| it.offers_start);
    main_button("start", "Start Meeting", can_start, colors)
        .on_press(move |ui: &mut Ui, tx: &mut Tx| ui.start_in(project, tx))
}

fn tab_button(key: &'static str, name: &'static str, tab: Tab, shown: Tab, colors: &Colors) -> El {
    let is_shown = tab == shown;
    let (ink, line) = if is_shown {
        (colors.base.text_primary, colors.base.accent)
    } else {
        (colors.base.text_secondary, Color::TRANSPARENT)
    };
    row()
        .key(key)
        .role("button")
        .label_static(name)
        .a11y_selected(is_shown)
        .focusable(true)
        .pt(4.0)
        .pb(6.0)
        .border_sides([0.0, 0.0, 2.0, 0.0], line)
        .hover(colors.hover)
        .focus_ring(3.0, 0.0, colors.base.accent)
        .on_press(move |ui: &mut Ui, _: &mut Tx| ui.library.tab = tab)
        .child(text(name).font(LABEL).color(ink))
}

fn section(name: &'static str, help: &'static str, content: El, colors: &Colors) -> El {
    let help = text(help)
        .font(HELP)
        .color(colors.base.text_tertiary)
        .wrap()
        .w_full();
    col()
        .w_full()
        .gap(6.0)
        .child(
            text(name)
                .role("heading")
                .font(STRONG)
                .color(colors.base.text_primary),
        )
        .child(content)
        .child(help)
}

fn context(project: &Project, home: Option<&Path>, colors: &Colors) -> El {
    let id = project.id;
    let code = project.code.as_deref();
    let folder = code.map(|it| with_tilde_for_home(it, home));
    let (folder, ink, choose) = match &folder {
        Some(folder) => (folder.as_str(), colors.base.text_primary, "Change…"),
        None => ("No code folder", colors.base.text_tertiary, "Choose…"),
    };
    let choose = button("code", choose, colors).on_press(move |ui: &mut Ui, _: &mut Tx| {
        ui.ask_for_code(WindowId::Library, CodeFor::Project(id));
    });
    let remove = code.map(|_| {
        button("remove-code", "Remove", colors).on_press(move |ui: &mut Ui, tx: &mut Tx| {
            // Forced by Rune: the keyboard of a button that goes is lost.
            tx.focus("code", tx.focus_visible());
            ui.change_project(tx, move |core| core.set_project_code(id, None));
        })
    });
    let folder = text(folder)
        .font(LABEL)
        .color(ink)
        .truncate()
        .help_when_truncated(folder)
        .grow(1.0)
        .min_w(0.0);
    let place = row()
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(colors.elevated)
        .border(1.0, colors.separator)
        .child(folder)
        .child(choose)
        .children(remove);
    let choice = (OF_A_PROJECT, project.style);
    let style = style_button(
        "style",
        "Style",
        choice,
        true,
        colors,
        move |ui, style, tx| {
            ui.set_style(id, style, tx);
        },
    );
    col()
        .w_full()
        .gap(24.0)
        .child(section("Code", ONLY_TRACKED, place, colors))
        .child(section(
            "Style",
            "How an answer about this project speaks.",
            style.self_start(),
            colors,
        ))
}

fn with_tilde_for_home(folder: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(below) if below.as_os_str().is_empty() => "~".to_owned(),
        Some(below) => format!("~/{}", below.display()),
        None => folder.display().to_string(),
    }
}

#[cfg(test)]
#[path = "project_page_tests.rs"]
mod tests;
