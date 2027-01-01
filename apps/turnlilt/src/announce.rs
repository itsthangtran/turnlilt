//! What VoiceOver says about something the user just did, once and in one window.

use rune::{El, LiveRegion, Tx, WindowHandle, el};

use crate::app::Ui;
use crate::windows::WindowId;

/// Waits to be said.
#[derive(Debug, Clone, Copy)]
pub struct Unsaid {
    pub window: WindowId,
    pub words: &'static str,
    is_shown: bool,
}

impl Ui {
    pub(crate) fn say(&mut self, window: WindowId, words: &'static str) {
        let is_open = |it: &Option<WindowHandle>| it.as_ref().is_some_and(|it| !it.is_closed());
        let window = match (is_open(&self.library_window), is_open(&self.note_window)) {
            (true, false) => WindowId::Library,
            (false, true) => WindowId::Note,
            _ => window,
        };
        let waiting = self.unsaid.filter(|it| it.window == window);
        self.unsaid = Some(Unsaid {
            window,
            words,
            is_shown: waiting.is_some_and(|it| it.is_shown),
        });
    }
}

/// Says it in the frame after the one that shows it. The keyboard moved in that one if a question closed,
/// and VoiceOver drops what it is asked to say in the same moment.
pub fn next(ui: &Ui, window: WindowId) -> Option<El> {
    let unsaid = ui.unsaid.filter(|it| it.window == window)?;
    Some(if unsaid.is_shown {
        el().key("say").on_mount(|ui: &mut Ui, tx: &mut Tx| {
            if let Some(unsaid) = ui.unsaid.take() {
                tx.announce(unsaid.words, LiveRegion::Polite);
            }
        })
    } else {
        el().key("show").on_mount(|ui: &mut Ui, _: &mut Tx| {
            let shown = |ui: &mut Ui| {
                if let Some(unsaid) = &mut ui.unsaid {
                    unsaid.is_shown = true;
                }
            };
            match &ui.app {
                Some(app) => app.update(move |ui, _| shown(ui)),
                None => shown(ui),
            }
        })
    })
}
