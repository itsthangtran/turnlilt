use std::path::{Path, PathBuf};

use rune::{
    El, HasPopup, Key, KeyEvent, LiveRegion, PopupItem, PopupMenu, TextEdit, Tx, col, el, row, text,
};
use turnlilt_core::ANSWER_INSTRUCTION;
use turnlilt_core::answers::{AnswerSettings, Project, ProjectId, SpeakingStyle};

use crate::app::{Request, Ui};
use crate::controls::{
    Colors, HELP, LABEL, STRONG, Symbol, button, field_problem, name_field, pop_up_button, symbol,
    toggle, with_menu,
};
use crate::messages;
use crate::platform;

/// What Settings knows of the answers beyond the saved preferences. Without `Debug`, because the
/// instruction is private.
#[derive(Default)]
pub struct AnswerControls {
    pub switch: Saves,
    pub projects: Saves,
    pub new_style: Saves,
    draft: Option<TextEdit>,
    instruction_problem: Option<&'static str>,
    has_claude_code: bool,
}

/// Changes on their way to the store. They are saved in order, and none is refused.
#[derive(Debug, Default)]
pub struct Saves {
    waiting: usize,
    failed: bool,
    failed_while_others_wait: bool,
}

impl Saves {
    /// A failure stays until a change that was made after it works.
    pub const fn finished(&mut self, failed: bool) {
        self.waiting = self.waiting.saturating_sub(1);
        self.failed = failed || self.failed_while_others_wait;
        self.failed_while_others_wait = self.failed && self.waiting > 0;
    }
}

const STYLES: [(SpeakingStyle, &str); 3] = [
    (SpeakingStyle::Natural, "Simple & Natural"),
    (SpeakingStyle::Professional, "Professional"),
    (SpeakingStyle::Casual, "Casual"),
];
const STYLE_WIDTH: f32 = 150.0;
const SWITCH: &str = "Answers with Claude Code";
const WHAT_IS_SENT: &str = "Find Answer sends the question, the last 3 minutes of talk, and the code and documents it reads to your Claude account. Never sound. Nothing is sent without your click.";
const OTHERS_TOO: &str = "This includes the words of the other people in the call.";
const USE: &str = "use";
const REMOVE: &str = "remove";
const TOO_LONG: &str = "Use at most 200 characters.";
const _: () = assert!(ANSWER_INSTRUCTION == 200);

const fn style_title(style: SpeakingStyle) -> &'static str {
    match style {
        SpeakingStyle::Natural => STYLES[0].1,
        SpeakingStyle::Professional => STYLES[1].1,
        SpeakingStyle::Casual => STYLES[2].1,
    }
}

fn style_named(picked: Option<&str>) -> Option<SpeakingStyle> {
    let style = STYLES.iter().find(|(_, title)| Some(*title) == picked);
    style.map(|(style, _)| *style)
}

fn style_menu(style: SpeakingStyle) -> PopupMenu {
    PopupMenu::picker(STYLES.map(|(_, title)| (title, title)), style_title(style))
}

fn project_menu(is_chosen: bool) -> PopupMenu {
    PopupMenu::new()
        .item(PopupItem::new(USE, "Use for Answers").checked(is_chosen))
        .separator()
        .item(PopupItem::new(REMOVE, "Remove"))
}

fn one_line(typed: &str) -> String {
    typed.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn with_tilde_for_home(folder: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(below) if below.as_os_str().is_empty() => "~".to_owned(),
        Some(below) => format!("~/{}", below.display()),
        None => folder.display().to_string(),
    }
}

/// Whether the program of Claude Code is on this Mac. It looks for the file only.
pub fn has_claude_code() -> bool {
    turnlilt_answer::find_claude_code().is_some()
}

impl Ui {
    fn answers(&self) -> Option<&AnswerSettings> {
        self.preferences().map(|it| &it.answers)
    }

    /// Looks again whether Claude Code is there, because the user may have installed it since.
    pub fn look_for_claude_code(&mut self) {
        self.settings.answers.has_claude_code = (self.has_claude_code)();
    }

    /// Off holds at once, and on only after it is saved.
    pub fn turn_answers(&mut self, is_on: bool) {
        let Some(state) = self.state.clone() else {
            return;
        };
        if self.settings.answers.switch.waiting > 0 {
            return;
        }
        self.settings.answers.switch.waiting += 1;
        if !is_on {
            self.answering.turn_off();
            self.follow_answers(&state);
            self.render();
        }
        self.save(Request::AnswersOn, move |core| core.set_answers_on(is_on));
    }

    fn ask_for_project(&mut self) {
        let window = self.settings_window.as_ref();
        let (Some(window), Some(app)) = (window.and_then(|it| it.window_number()), &self.app)
        else {
            return;
        };
        let app = app.clone();
        let opened = platform::ask_for_folder(window, move |folder| {
            if let Some(folder) = folder {
                app.update(move |ui, _| ui.add_project(folder));
            }
        });
        if !opened {
            self.settings.answers.projects.failed = true;
        }
    }

    /// The user picked this folder in the dialog.
    pub fn add_project(&mut self, folder: PathBuf) {
        self.settings.answers.projects.waiting += 1;
        self.save(Request::Projects, move |core| core.add_project(&folder));
    }

    fn pick_for_project(&mut self, id: ProjectId, picked: Option<&str>, tx: &mut Tx) {
        let saves = &mut self.settings.answers.projects;
        match picked {
            Some(USE) => {
                saves.waiting += 1;
                self.save(Request::Projects, move |core| core.choose_project(id));
            }
            Some(REMOVE) => {
                saves.waiting += 1;
                // Forced by Rune: the keyboard of a row that goes is lost.
                tx.focus("add-project", tx.focus_visible());
                self.save(Request::Projects, move |core| core.remove_project(id));
            }
            _ => {}
        }
    }

    fn choose_project_style(&mut self, id: ProjectId, picked: Option<&str>) {
        if let Some(style) = style_named(picked) {
            self.settings.answers.projects.waiting += 1;
            self.save(Request::Projects, move |core| {
                core.set_project_style(id, style)
            });
        }
    }

    fn choose_new_style(&mut self, picked: Option<&str>) {
        if let Some(style) = style_named(picked) {
            self.settings.answers.new_style.waiting += 1;
            self.save(Request::NewStyle, move |core| core.set_answer_style(style));
        }
    }

    fn saved_instruction(&self) -> &str {
        self.answers().map_or("", |it| it.instruction.as_str())
    }

    /// Saves what is in the field, if it is not saved yet.
    pub fn save_instruction(&mut self) {
        let Some(draft) = &self.settings.answers.draft else {
            return;
        };
        let text = one_line(&draft.text);
        if text.chars().count() > ANSWER_INSTRUCTION {
            self.settings.answers.instruction_problem = Some(TOO_LONG);
            return;
        }
        self.save(Request::Instruction, move |core| {
            core.set_answer_instruction(&text)
        });
    }

    /// Settings closed, perhaps with the keyboard in the field.
    pub fn leave_instruction(&mut self) {
        if let Some(draft) = &mut self.settings.answers.draft {
            draft.focused = false;
        }
        self.save_instruction();
    }

    /// The store answered. What was typed since then stays in the field.
    pub fn instruction_saved(&mut self, failed: bool) {
        let problem = failed.then_some(messages::SETTING_NOT_SAVED);
        self.settings.answers.instruction_problem = problem;
        let saved = self.saved_instruction().to_owned();
        let draft = &mut self.settings.answers.draft;
        draft.take_if(|it| !failed && !it.focused && one_line(&it.text) == saved);
    }

    fn restore_instruction(&mut self) -> bool {
        let saved = self.saved_instruction().to_owned();
        let controls = &mut self.settings.answers;
        controls.instruction_problem = None;
        match &mut controls.draft {
            Some(draft) if draft.text != saved => {
                draft.replace_text(saved);
                true
            }
            _ => false,
        }
    }

    fn typed_instruction(&mut self) -> &mut TextEdit {
        let saved = self.saved_instruction().to_owned();
        let draft = &mut self.settings.answers.draft;
        draft.get_or_insert_with(|| TextEdit::new(saved))
    }
}

/// The groups below the other settings.
pub fn view(ui: &Ui, colors: &Colors) -> [El; 3] {
    let home = std::env::home_dir();
    let answers = ui.answers();
    let projects = answers.into_iter().flat_map(|answers| {
        let chosen = answers.chosen;
        let home = home.as_deref();
        answers
            .projects
            .iter()
            .map(move |it| project_row(ui, it, chosen == Some(it.id), home, colors))
    });
    let rows = projects.chain([add_row(ui, colors)]).collect();
    let wording = vec![new_style_row(ui, colors), instruction_row(ui, colors)];
    [
        group("Answers", vec![switch_row(ui, colors)], colors),
        group("Projects", rows, colors),
        group("Wording", wording, colors),
    ]
}

fn group(title: &'static str, rows: Vec<El>, colors: &Colors) -> El {
    let rows = rows.into_iter().enumerate().map(|(index, row)| {
        if index == 0 {
            row
        } else {
            row.border_sides([1.0, 0.0, 0.0, 0.0], colors.separator)
        }
    });
    col()
        .w_full()
        .gap(8.0)
        .child(
            text(title)
                .role("heading")
                .font(STRONG)
                .color(colors.base.text_primary),
        )
        .child(
            col()
                .w_full()
                .radius(8.0)
                .fill(colors.elevated)
                .border(1.0, colors.separator)
                .children(rows),
        )
}

fn group_row() -> El {
    row()
        .w_full()
        .px(12.0)
        .py(9.0)
        .gap(12.0)
        .items_center()
        .justify_between()
}

fn with_problem(row: El, key: &'static str, problem: Option<&str>, colors: &Colors) -> El {
    let problem = problem.map(|problem| {
        el().key(key)
            .w_full()
            .px(12.0)
            .pb(9.0)
            .on_mount(move |_: &mut Ui, tx: &mut Tx| tx.scroll_into_view(key))
            .child(field_problem(problem, LiveRegion::Polite, colors))
    });
    col()
        .key(format!("{key}-row"))
        .w_full()
        .child(row)
        .children(problem)
}

fn label(title: &str, help: &str, colors: &Colors) -> El {
    col()
        .child(
            text(title)
                .font(LABEL)
                .color(colors.base.text_primary)
                .truncate()
                .help_when_truncated(title),
        )
        .child(
            text(help)
                .font(HELP)
                .color(colors.base.text_tertiary)
                .truncate()
                .help_when_truncated(help),
        )
}

fn style_button(
    key: String,
    name: String,
    style: SpeakingStyle,
    ready: bool,
    colors: &Colors,
    pick: impl Fn(&mut Ui, Option<&str>) + Clone + 'static,
) -> El {
    pop_up_button(key.clone(), name, style_title(style), ready, colors)
        .w(STYLE_WIDTH)
        .on_press(move |_: &mut Ui, tx: &mut Tx| {
            let pick = pick.clone();
            tx.popup_menu(
                style_menu(style),
                key.as_str(),
                move |ui: &mut Ui, picked, _| pick(ui, picked),
            );
        })
}

fn project_row(
    ui: &Ui,
    project: &Project,
    is_chosen: bool,
    home: Option<&Path>,
    colors: &Colors,
) -> El {
    let id = project.id;
    let key = format!("project-{}", id.0);
    let name = project.name.as_str();
    let folder = with_tilde_for_home(&project.folder, home);
    let check = if is_chosen {
        symbol(Symbol::Check, 14.0, colors.base.accent)
    } else {
        el().size(14.0, 14.0)
    };
    let open = move |ui: &mut Ui, at: rune::PopupAnchor, tx: &mut Tx| {
        let is_chosen = ui.answers().is_some_and(|it| it.chosen == Some(id));
        tx.popup_menu(
            project_menu(is_chosen),
            at,
            move |ui: &mut Ui, picked, tx| {
                ui.pick_for_project(id, picked, tx);
            },
        );
    };
    let at = key.clone();
    let place = row()
        .role("button")
        .has_popup(HasPopup::Menu)
        .label(format!("{name}, {folder}"))
        .a11y_selected(is_chosen)
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .px(4.0)
        .py(2.0)
        .gap(6.0)
        .radius(6.0)
        .hover(colors.hover)
        .focus_ring(3.0, 0.0, colors.base.accent)
        .on_press(move |ui: &mut Ui, tx: &mut Tx| open(ui, at.as_str().into(), tx))
        .child(check.mt(2.0))
        .child(label(name, &folder, colors).grow(1.0).min_w(0.0));
    let style = style_button(
        format!("style-{}", id.0),
        format!("Style for {name}"),
        project.style,
        ui.settings.answers.projects.waiting == 0,
        colors,
        move |ui, picked| ui.choose_project_style(id, picked),
    );
    group_row()
        .key(format!("{key}-row"))
        .pl(8.0)
        .child(with_menu(place, key, open))
        .child(style)
}

fn add_row(ui: &Ui, colors: &Colors) -> El {
    let ready = ui.preferences().is_some();
    let add = button("add-project", "Add Project…", colors)
        .disabled(!ready)
        .focusable(ready)
        .on_press(|ui: &mut Ui, _: &mut Tx| ui.ask_for_project());
    let row = group_row().child(add);
    let failed = ui.settings.answers.projects.failed;
    let problem = failed.then_some(messages::PROJECTS_NOT_SAVED);
    with_problem(row, "projects-problem", problem, colors)
}

fn new_style_row(ui: &Ui, colors: &Colors) -> El {
    let saves = &ui.settings.answers.new_style;
    let style = ui.answers().map(|it| it.new_style).unwrap_or_default();
    let name = "Style for new projects";
    let style = style_button(
        "new-style".to_owned(),
        name.to_owned(),
        style,
        ui.preferences().is_some() && saves.waiting == 0,
        colors,
        Ui::choose_new_style,
    );
    let title = text(name).font(LABEL).color(colors.base.text_primary);
    let row = group_row().child(title).child(style);
    let problem = saves.failed.then_some(messages::SETTING_NOT_SAVED);
    with_problem(row, "new-style-problem", problem, colors)
}

fn instruction_row(ui: &Ui, colors: &Colors) -> El {
    let controls = &ui.settings.answers;
    let ready = ui.preferences().is_some();
    let saved;
    let edit = match &controls.draft {
        Some(draft) => draft,
        None => {
            saved = TextEdit::new(ui.saved_instruction());
            &saved
        }
    };
    let field = name_field(edit, LABEL, "Your instruction", colors)
        .key("instruction")
        .disabled(!ready)
        .on_edit(Ui::typed_instruction)
        .on_submit(|ui: &mut Ui, _: &mut Tx| ui.save_instruction())
        .on_key_preview(|ui: &mut Ui, key: &KeyEvent, _: &mut Tx| {
            key.key == Key::Escape && ui.restore_instruction()
        })
        .on_focus_lost(|ui: &mut Ui, _: &mut Tx| ui.save_instruction());
    let row = group_row()
        .child(label(
            "Your instruction",
            "Optional. Goes to Claude too.",
            colors,
        ))
        .child(field.max_w(330.0));
    with_problem(
        row,
        "instruction-problem",
        controls.instruction_problem,
        colors,
    )
}

fn switch_row(ui: &Ui, colors: &Colors) -> El {
    let controls = &ui.settings.answers;
    let (state, color) = if controls.has_claude_code {
        ("Installed", colors.base.accent)
    } else {
        ("Not installed", colors.base.text_secondary)
    };
    let ready = ui.preferences().is_some() && controls.switch.waiting == 0;
    let is_turned_off = ui.answering.is_turned_off();
    let is_on = !is_turned_off && ui.answers().is_some_and(|it| it.is_on);
    let switch = toggle("answers-on", SWITCH, is_on, ready, colors)
        .on_press(move |ui: &mut Ui, _: &mut Tx| ui.turn_answers(!is_on));
    let title = text(SWITCH).font(LABEL).color(colors.base.text_primary);
    let help = |words| {
        text(words)
            .font(HELP)
            .color(colors.base.text_secondary)
            .wrap()
            .w_full()
    };
    let first = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(title.grow(1.0))
        .child(text(state).font(HELP).color(color))
        .child(switch);
    let row = col()
        .w_full()
        .px(12.0)
        .py(9.0)
        .gap(6.0)
        .child(first)
        .child(help(WHAT_IS_SENT))
        .child(help(OTHERS_TOO));
    let problem = if is_turned_off {
        messages::OFF_NOT_SAVED
    } else {
        messages::SETTING_NOT_SAVED
    };
    let problem = controls.switch.failed.then_some(problem);
    with_problem(row, "answers-on-problem", problem, colors)
}

#[cfg(test)]
#[path = "answers_tests.rs"]
mod tests;
