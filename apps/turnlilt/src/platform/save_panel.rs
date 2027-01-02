use std::cell::Cell;
use std::path::PathBuf;

use block2::RcBlock;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSApplication, NSModalResponse, NSModalResponseOK, NSSavePanel};
use objc2_foundation::{NSArray, NSString};

/// Asks on the window with this number where to save a file. `answer` runs later on the main thread,
/// with nothing when the user cancels. Returns whether the dialog opened.
pub fn ask_where_to_save(
    window: u32,
    name: &str,
    extension: &str,
    answer: impl FnOnce(Option<PathBuf>) + 'static,
) -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let panel = NSSavePanel::savePanel(main);
    let extensions = NSArray::from_retained_slice(&[NSString::from_str(extension)]);
    #[allow(deprecated)]
    panel.setAllowedFileTypes(Some(&extensions));
    panel.setExtensionHidden(false);
    panel.setNameFieldStringValue(&NSString::from_str(name));
    ask_on(main, window, &panel, answer)
}

pub(super) fn ask_on(
    main: MainThreadMarker,
    window: u32,
    panel: &NSSavePanel,
    answer: impl FnOnce(Option<PathBuf>) + 'static,
) -> bool {
    let app = NSApplication::sharedApplication(main);
    let Some(window) = app.windowWithWindowNumber(window as isize) else {
        return false;
    };
    let answer = Cell::new(Some(answer));
    let chosen = panel.retain();
    let done = RcBlock::new(move |response: NSModalResponse| {
        let url = chosen.URL().filter(|_| response == NSModalResponseOK);
        let path = url.and_then(|url| url.path());
        if let Some(answer) = answer.take() {
            answer(path.map(|path| PathBuf::from(path.to_string())));
        }
    });
    panel.beginSheetModalForWindow_completionHandler(&window, &done);
    true
}
