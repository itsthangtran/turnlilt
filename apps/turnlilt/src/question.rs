//! The small window for a question that must be answered now. It takes the keyboard, because the
//! user just asked for it in the menu, but it does not activate Turnlilt, so the call stays active.
//! The safe answer is the default: Return, Escape and closing the window give it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use rune::{Align, Cx, El, MacWindowOptions, SharedWindowSpec, Tx, WindowOptions, col, text};

use crate::app::Ui;
use crate::controls::{Colors, HELP, STRONG, button, default_button};
use crate::platform;
use crate::theme::RADIUS;

pub const SIZE: (f32, f32) = (260.0, 176.0);

pub struct Words<'a> {
    pub question: &'a str,
    pub detail: &'a str,
    pub confirm: &'static str,
    /// The safe answer.
    pub cancel: &'static str,
}

/// `cancel` is the title of the safe button in `view`.
pub fn window(
    key: String,
    question: String,
    cancel: &'static str,
    view: fn(&Ui, &mut Cx<Ui>) -> El,
) -> SharedWindowSpec<Ui> {
    let window = Arc::new(AtomicU32::new(0));
    let created = Arc::clone(&window);
    let mut named = false;
    SharedWindowSpec::new(key, question, SIZE, view)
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
            named = named || platform::set_default_button(window.load(Ordering::Relaxed), cancel);
        })
}

/// `answer` gets whether the user confirmed.
pub fn view(
    words: &Words,
    colors: &Colors,
    answer: impl Fn(&mut Ui, bool, &mut Tx) + Copy + 'static,
) -> El {
    let press = |button: El, confirmed: bool| {
        button
            .w_full()
            .on_press(move |ui: &mut Ui, tx: &mut Tx| answer(ui, confirmed, tx))
    };
    let line = |words: &str| text(words).align(Align::Center).wrap();
    col()
        .key("question")
        .role("alertdialog")
        .label(words.question)
        .w_full()
        .px(16.0)
        .pt(18.0)
        .pb(16.0)
        .gap(8.0)
        .fill(colors.elevated)
        .window_drag()
        .modal_tx(false, move |ui: &mut Ui, tx: &mut Tx| answer(ui, false, tx))
        .child(
            line(words.question)
                .font(STRONG)
                .color(colors.base.text_primary),
        )
        .child(
            line(words.detail)
                .font(HELP)
                .color(colors.base.text_secondary),
        )
        .child(press(button("confirm", words.confirm, colors), true).mt(6.0))
        .child(press(default_button("cancel", words.cancel, colors), false).autofocus())
}
