use std::path::PathBuf;

use objc2::MainThreadMarker;
use objc2_app_kit::NSOpenPanel;
use objc2_foundation::ns_string;

use super::save_panel::ask_on;

/// Asks on the window with this number for a folder that exists. `answer` runs later on the main
/// thread, with nothing when the user cancels. Returns whether the dialog opened.
pub fn ask_for_folder(window: u32, answer: impl FnOnce(Option<PathBuf>) + 'static) -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let panel = NSOpenPanel::openPanel(main);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(ns_string!("Choose")));
    ask_on(main, window, &panel, answer)
}
