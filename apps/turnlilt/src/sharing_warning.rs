//! Asks before suggestions are shown during a share.
//!
//! The core gives each question an ID and forgets it when the shares or the meeting change. Every
//! question has a window of its own, so no answer can reach a newer question.

use rune::{Cx, El, Tx, WindowHandle};
use turnlilt_core::PanelEvent;

use crate::app::Ui;
use crate::controls::Colors;
use crate::question::{self, Words};

/// The question on the screen and its window.
pub type Open = (u64, WindowHandle);

const WORDS: Words = Words {
    question: "Show suggestions while you share your screen?",
    detail: "People watching your screen may see them. This lasts until you stop sharing.",
    confirm: "Show",
    cancel: "Cancel",
};

fn key(warning: u64) -> String {
    format!("sharing-warning-{warning}")
}

/// Which question this window asks.
fn asked(key: Option<&str>) -> Option<u64> {
    key?.strip_prefix("sharing-warning-")?.parse().ok()
}

/// Shows the question with this ID, or closes the one that no longer applies.
pub fn show_warning(ui: &mut Ui, warning: Option<u64>, tx: &mut Tx) {
    if ui.warning.as_ref().map(|(shown, _)| *shown) == warning {
        return;
    }
    if let Some((_, window)) = ui.warning.take() {
        window.close();
    }
    ui.warning = warning.map(|new| {
        let window = question::window(key(new), WORDS.question.into(), WORDS.cancel, view);
        let window = window.on_close(|ui, tx| {
            if let Some(warning) = asked(tx.window_key()) {
                answer(ui, warning, false, tx);
            }
        });
        (new, tx.open_shared_window(window))
    });
}

fn answer(ui: &mut Ui, warning: u64, show: bool, tx: &mut Tx) {
    let shown = ui.warning.as_ref().map(|(shown, _)| *shown);
    if shown != Some(warning) {
        return;
    }
    let event = if show {
        PanelEvent::ConfirmShow { warning }
    } else {
        PanelEvent::CancelShow { warning }
    };
    ui.panel_event(event, tx);
}

fn view(_: &Ui, cx: &mut Cx<Ui>) -> El {
    let warning = asked(cx.window_key()).unwrap_or_default();
    question::view(&WORDS, &Colors::of(cx), move |ui, show, tx| {
        answer(ui, warning, show, tx);
    })
}

#[cfg(test)]
#[path = "sharing_warning_tests.rs"]
mod tests;
