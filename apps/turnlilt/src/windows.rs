//! Every ordinary window of the app. They all show the one `Ui`, so a change made in one is in
//! the others at the next frame.
//!
//! To add a window, add its ID and what it shows here, and open it with [`open`].

use rune::{Chrome, MacWindowOptions, SharedWindowSpec, Tx, WindowOptions};

use crate::app::Ui;
use crate::controls::load_serif;
use crate::{note_window, platform, settings};

/// The ordinary title bar of macOS, above the content.
const TITLED: Chrome = Chrome {
    full_size_content: false,
    ..Chrome::DEFAULT
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowId {
    Settings,
    /// One meeting with its transcript.
    Note,
}

impl WindowId {
    /// The native title. Turnlilt Verify finds a window by it.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Settings => "Turnlilt Settings",
            Self::Note => "Meeting Note",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::Note => "note",
        }
    }

    fn spec(self) -> SharedWindowSpec<Ui> {
        let spec = match self {
            Self::Settings => {
                SharedWindowSpec::new(self.key(), self.title(), settings::SIZE, settings::view)
                    .options(WindowOptions::default().resizable(false))
                    .min_size((settings::SIZE.0, 0.0))
                    .fit_content_height()
            }
            Self::Note => SharedWindowSpec::new(
                self.key(),
                self.title(),
                note_window::SIZE,
                note_window::view,
            )
            .min_size(note_window::MIN_SIZE),
        };
        // Comes to the Space the user is in. Otherwise it would pull the user out of a fullscreen
        // call, and closing it would leave the keyboard in another Space.
        spec.chrome(TITLED)
            .centered()
            .macos_window(
                MacWindowOptions::default().collection_behavior(platform::MOVE_TO_ACTIVE_SPACE),
            )
            .on_close(|_, _| platform::give_keyboard_back())
    }
}

/// Opens the window, or brings the open one to the front.
pub fn open(tx: &mut Tx, id: WindowId) {
    if id == WindowId::Note {
        load_serif(tx);
    }
    tx.open_shared_window(id.spec());
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
