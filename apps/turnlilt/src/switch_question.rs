//! Asks once before a meeting ends for another one, and names both. Leaving the question alone keeps
//! the meeting.

use rune::{Cx, El, Tx, WindowHandle};
use turnlilt_core::session::{Destination, Generation, Phase};

use crate::app::Ui;
use crate::controls::Colors;
use crate::meeting_text::switch_question;
use crate::question::{self, Words};

/// What the open question is about.
pub struct Leaving {
    from: Generation,
    title: String,
    to: Destination,
    window: WindowHandle,
}

const KEEP: &str = "Keep Recording";

/// Asks whether to end the meeting that records now.
pub fn ask(ui: &mut Ui, to: Destination, tx: &mut Tx) {
    let Some((from, title)) = ui.recording() else {
        return;
    };
    close(ui);
    let words = switch_question(&title, to.setup.title.as_str());
    // Every question has a window of its own, so that no answer reaches another one.
    let key = format!("switch-{}-{}", from.0, ui.questions);
    ui.questions += 1;
    let window =
        question::window(key, words.question, KEEP, view).on_close(|ui, tx| answer(ui, false, tx));
    ui.leaving = Some(Leaving {
        from,
        title,
        to,
        window: tx.open_shared_window(window),
    });
}

/// Closes a question whose meeting no longer records.
pub fn follow(ui: &mut Ui) {
    let asked = ui.leaving.as_ref().map(|leaving| leaving.from);
    let current = ui.state.as_ref().map(|state| &state.meeting);
    let recording = current.filter(|meeting| meeting.phase == Phase::Recording);
    if asked.is_some() && asked != recording.map(|meeting| meeting.generation) {
        close(ui);
    }
}

fn close(ui: &mut Ui) {
    if let Some(leaving) = ui.leaving.take() {
        leaving.window.close();
    }
}

fn answer(ui: &mut Ui, confirmed: bool, tx: &mut Tx) {
    let Some(leaving) = ui.leaving.take() else {
        return;
    };
    leaving.window.close();
    if confirmed {
        ui.switch_meeting(leaving.from, leaving.to, tx);
    }
}

fn view(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let (from, to) = match &ui.leaving {
        Some(leaving) => (leaving.title.as_str(), leaving.to.setup.title.as_str()),
        None => ("", ""), // it is closing
    };
    let words = switch_question(from, to);
    let words = Words {
        question: &words.question,
        detail: &words.detail,
        confirm: words.confirm,
        cancel: words.cancel,
        destructive: false,
    };
    question::view(&words, &Colors::of(cx), answer)
}
