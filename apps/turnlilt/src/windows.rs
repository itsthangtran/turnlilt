//! Every ordinary window of the app. They all show the one `Ui`, so a change made in one is in
//! the others at the next frame.
//!
//! To add a window, add its ID and what it shows here, and open it with [`open`].

use rune::{Cx, El, SharedWindowSpec, Tx, col, text};

use crate::app::Ui;
use crate::platform;
use crate::theme::{self, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowId {
    Settings,
}

impl WindowId {
    /// The native title. Turnlilt Verify finds a window by it.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Settings => "Turnlilt Settings",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Settings => "settings",
        }
    }

    fn spec(self) -> SharedWindowSpec<Ui> {
        match self {
            Self::Settings => {
                SharedWindowSpec::new(self.key(), self.title(), (420.0, 140.0), settings)
                    // Comes to the Space the user is in. Otherwise it would pull the user out of a
                    // fullscreen call, and closing it would leave the keyboard in another Space.
                    .macos_window(
                        rune::MacWindowOptions::default()
                            .collection_behavior(platform::MOVE_TO_ACTIVE_SPACE),
                    )
                    .min_size((420.0, 140.0))
                    .on_close(|_, _| platform::give_keyboard_back())
            }
        }
    }
}

/// Opens the window, or brings the open one to the front.
pub fn open(tx: &mut Tx, id: WindowId) {
    tx.open_shared_window(id.spec());
}

fn settings(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let palette = Palette::current(cx.system_dark(), cx.system_increased_contrast());
    let shortcut = ui.preferences.as_ref().map(|preferences| {
        preferences
            .hide_shortcut
            .map_or("Off".to_owned(), |shortcut| shortcut.to_string())
    });
    col()
        .w_full()
        .h_full()
        .padding(24.0)
        .gap(8.0)
        .fill(palette.bg_panel)
        .child(
            text(format!(
                "Hide Suggestions: {}",
                shortcut.unwrap_or_default()
            ))
            .font(theme::BODY)
            .color(palette.text_primary),
        )
        .children(
            ui.problem
                .map(|problem| text(problem).font(theme::BODY).color(palette.warning)),
        )
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};
    use turnlilt_core::Core;

    use super::*;
    use crate::launch::LaunchOptions;

    /// A window drawn without a screen. It proves the layout and the words, never the focus.
    #[test]
    fn settings_shows_the_saved_shortcut() {
        let profile = tempfile::tempdir().unwrap();
        let core = Core::open(profile.path()).unwrap();
        for dark in [false, true] {
            let mut ui = Ui::new(LaunchOptions {
                profile: profile.path().to_owned(),
                sample_meeting: false,
            });
            ui.preferences = Some(core.preferences().unwrap());
            let mut window = Runtime::new(ui, settings, (420.0, 140.0), Env::new(dark, 2.0));
            window.frame(0.0);
            let tree = format!("{:?}", window.accessibility_tree());
            assert!(tree.contains("control+shift+command+H"), "{tree}");
        }
    }
}
