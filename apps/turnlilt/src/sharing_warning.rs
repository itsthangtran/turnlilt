//! Asks before suggestions are shown during a share. The window takes the keyboard, because the
//! user just asked for it in the menu, but it does not activate Turnlilt, so the call stays active.
//!
//! The core gives each question an ID and forgets it when the shares or the meeting change. Every
//! question has a window of its own, so no answer can reach a newer question.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use rune::{
    Align, Cx, El, MacWindowOptions, SharedWindowSpec, Tx, WindowHandle, WindowOptions, col, text,
};
use turnlilt_core::PanelEvent;

use crate::app::Ui;
use crate::controls::{Colors, HELP, STRONG, button, default_button};
use crate::platform;
use crate::theme::RADIUS;

pub type Open = (u64, WindowHandle);

pub const QUESTION: &str = "Show suggestions while you share your screen?";
const CANCEL: &str = "Cancel";
const DETAIL: &str = "People watching your screen may see them. This lasts until you stop sharing.";
pub const SIZE: (f32, f32) = (260.0, 176.0);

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
    ui.warning = warning.map(|new| (new, tx.open_shared_window(spec(new))));
}

fn spec(warning: u64) -> SharedWindowSpec<Ui> {
    let window = Arc::new(AtomicU32::new(0));
    let created = Arc::clone(&window);
    let mut named = false;
    SharedWindowSpec::new(key(warning), QUESTION, SIZE, view)
        .options(
            WindowOptions::default()
                .borderless(true)
                .transparent(true)
                .resizable(false),
        )
        .macos_window(
            MacWindowOptions::default()
                .nonactivating_panel(true)
                .level(platform::MODAL_PANEL_LEVEL)
                .collection_behavior(platform::JOIN_ALL_SPACES)
                .shadow(true)
                .corner_radius(RADIUS),
        )
        .min_size((SIZE.0, 0.0))
        .fit_content_height()
        .centered()
        .on_created(move |window| {
            if let Some(number) = window.window_number() {
                platform::keep_when_hidden(number);
                created.store(number, Ordering::Relaxed);
            }
        })
        .on_frame_presented(move |_| {
            // The button is there only once something has asked for the accessibility tree.
            named = named || platform::set_default_button(window.load(Ordering::Relaxed), CANCEL);
        })
        .on_close(|ui, tx| {
            if let Some(warning) = asked(tx.window_key()) {
                answer(ui, warning, false, tx);
            }
        })
}

fn answer(ui: &mut Ui, warning: u64, show: bool, tx: &mut Tx) {
    if ui
        .warning
        .as_ref()
        .is_none_or(|(shown, _)| *shown != warning)
    {
        return;
    }
    let event = if show {
        PanelEvent::ConfirmShow { warning }
    } else {
        PanelEvent::CancelShow { warning }
    };
    ui.panel_event(event, tx);
}

pub fn view(_: &Ui, cx: &mut Cx<Ui>) -> El {
    let colors = Colors::of(cx);
    let warning = asked(cx.window_key()).unwrap_or_default();
    let press = move |button: El, show: bool| {
        button.w_full().on_press(move |ui: &mut Ui, tx: &mut Tx| {
            answer(ui, warning, show, tx);
        })
    };
    col()
        .key("warning")
        .role("alertdialog")
        .label_static(QUESTION)
        .w_full()
        .px(16.0)
        .pt(18.0)
        .pb(16.0)
        .gap(8.0)
        .fill(colors.elevated)
        .window_drag()
        .modal_tx(false, move |ui: &mut Ui, tx: &mut Tx| {
            answer(ui, warning, false, tx);
        })
        .child(
            text(QUESTION)
                .font(STRONG)
                .color(colors.base.text_primary)
                .align(Align::Center)
                .wrap(),
        )
        .child(
            text(DETAIL)
                .font(HELP)
                .color(colors.base.text_secondary)
                .align(Align::Center)
                .wrap(),
        )
        .child(press(button("show", "Show", &colors), true).mt(6.0))
        .child(press(default_button("cancel", CANCEL, &colors), false).autofocus())
}

#[cfg(test)]
#[path = "sharing_warning_tests.rs"]
mod tests;
