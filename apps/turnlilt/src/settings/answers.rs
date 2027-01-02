use rune::{El, Key, KeyEvent, LiveRegion, TextEdit, Tx, col, el, row, text};
use turnlilt_core::ANSWER_INSTRUCTION;
use turnlilt_core::answers::{AnswerSettings, SpeakingStyle};

use crate::app::{Request, Ui};
use crate::controls::{Colors, HELP, LABEL, STRONG, button, field_problem, name_field, toggle};
use crate::messages;
use crate::speaking_style::{OF_THE_USER, style_button};
use crate::windows::{self, WindowId};

/// What Settings knows of the answers beyond the saved preferences. Without `Debug`, because the
/// instruction is private.
#[derive(Default)]
pub struct AnswerControls {
    pub switch: Saves,
    pub style: Saves,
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

const SWITCH: &str = "Answers with Claude Code";
const WHAT_IS_SENT: &str = "Find Answer sends the question, the last 3 minutes of talk, and the code and documents it reads to your Claude account. Never sound. Nothing is sent without your click.";
const OTHERS_TOO: &str = "This includes the words of the other people in the call.";
const TOO_LONG: &str = "Use at most 200 characters.";
const _: () = assert!(ANSWER_INSTRUCTION == 200);

fn one_line(typed: &str) -> String {
    typed.split_whitespace().collect::<Vec<_>>().join(" ")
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

    fn choose_style(&mut self, style: SpeakingStyle) {
        self.settings.answers.style.waiting += 1;
        self.save(Request::AnswerStyle, move |core| {
            core.set_answer_style(style)
        });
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

/// The group below the other settings.
pub fn view(ui: &Ui, colors: &Colors) -> El {
    let rows = [
        switch_row(ui, colors),
        style_row(ui, colors),
        instruction_row(ui, colors),
        projects_row(colors),
    ];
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
            text("Answers")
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

fn projects_row(colors: &Colors) -> El {
    let help = "Each has its own code and style, in the Library.";
    group_row().child(label("Projects", help, colors)).child(
        button("open-library", "Open Library", colors)
            .on_press(|ui: &mut Ui, tx: &mut Tx| windows::open(ui, tx, WindowId::Library)),
    )
}

fn style_row(ui: &Ui, colors: &Colors) -> El {
    let saves = &ui.settings.answers.style;
    let style = ui.answers().map(|it| it.style).unwrap_or_default();
    let button = style_button(
        "answer-style",
        "Style",
        (OF_THE_USER, Some(style)),
        ui.preferences().is_some() && saves.waiting == 0,
        colors,
        |ui, style, _| {
            if let Some(style) = style {
                ui.choose_style(style);
            }
        },
    );
    let help = "A project can have its own.";
    let row = group_row()
        .child(label("Style", help, colors))
        .child(button);
    let problem = saves.failed.then_some(messages::SETTING_NOT_SAVED);
    with_problem(row, "answer-style-problem", problem, colors)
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
