//! Every ordinary window of the app. They all show the one `Ui`, so a change made in one is in
//! the others at the next frame.
//!
//! To add a window, add its ID and what it shows here, and open it with [`open`].

use rune::{Chrome, MacWindowOptions, SharedWindowSpec, Tx, WindowHandle, WindowOptions};

use crate::app::Ui;
use crate::controls::load_serif;
use crate::{library_window, note_window, platform, settings};

/// The ordinary title bar of macOS, above the content.
const TITLED: Chrome = Chrome {
    full_size_content: false,
    ..Chrome::DEFAULT
};
/// The content reaches the top, and the buttons of the window stand in it, 26 points from there.
const FULL: Chrome = Chrome {
    full_size_content: true,
    traffic_lights: Some((18.0, 19.0)),
    ..Chrome::DEFAULT
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowId {
    /// Every meeting.
    Library,
    Settings,
    /// One meeting with its transcript.
    Note,
}

impl WindowId {
    /// The native title. Turnlilt Verify finds a window by it.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Library => "Turnlilt",
            Self::Settings => "Turnlilt Settings",
            Self::Note => "Meeting Note",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Settings => "settings",
            Self::Note => "note",
        }
    }

    /// Exists while the window is open.
    const fn window(self, ui: &mut Ui) -> &mut Option<WindowHandle> {
        match self {
            Self::Library => &mut ui.library_window,
            Self::Settings => &mut ui.settings_window,
            Self::Note => &mut ui.note_window,
        }
    }

    fn spec(self) -> SharedWindowSpec<Ui> {
        let spec = match self {
            Self::Library => SharedWindowSpec::new(
                self.key(),
                self.title(),
                library_window::SIZE,
                library_window::view,
            )
            .min_size(library_window::MIN_SIZE)
            .on_close(|ui, _| closed(ui, Self::Library)),
            Self::Settings => {
                SharedWindowSpec::new(self.key(), self.title(), settings::SIZE, settings::view)
                    .options(WindowOptions::default().resizable(false))
                    .min_size((settings::SIZE.0, 0.0))
                    .fit_content_height()
                    .on_close(|ui, _| closed(ui, Self::Settings))
            }
            Self::Note => SharedWindowSpec::new(
                self.key(),
                self.title(),
                note_window::SIZE,
                note_window::view,
            )
            .min_size(note_window::MIN_SIZE)
            .on_close(|ui, _| closed(ui, Self::Note)),
        };
        // Comes to the Space the user is in. Otherwise it would pull the user out of a fullscreen
        // call, and closing it would leave the keyboard in another Space.
        let chrome = match self {
            Self::Settings => TITLED,
            Self::Library | Self::Note => FULL,
        };
        spec.chrome(chrome).centered().macos_window(
            MacWindowOptions::default().collection_behavior(platform::MOVE_TO_ACTIVE_SPACE),
        )
    }
}

fn closed(ui: &mut Ui, id: WindowId) {
    *id.window(ui) = None;
    ui.naming.take_if(|it| it.window == id);
    ui.deleting.take_if(|it| it.window == id);
    // Another window may still be in use, and giving the keyboard back hides all of them.
    let windows = [&ui.library_window, &ui.note_window, &ui.settings_window];
    let is_open = |it: &&Option<WindowHandle>| it.as_ref().is_some_and(|it| !it.is_closed());
    if !windows.iter().any(is_open) {
        platform::give_keyboard_back();
    }
}

/// Opens the window, or brings the open one to the front.
pub fn open(ui: &mut Ui, tx: &mut Tx, id: WindowId) {
    if id != WindowId::Settings {
        load_serif(tx);
    }
    let window = id.window(ui);
    // Closed without `on_close` when it could not open.
    if window.as_ref().is_none_or(WindowHandle::is_closed) {
        *window = Some(tx.open_shared_window(id.spec()));
    }
    // Rune opens the window first. A new one would stay behind the app in front without this,
    // because Rune does not activate the app for it.
    tx.focus_window(id.key());
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
