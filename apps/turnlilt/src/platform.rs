//! Everything that calls AppKit. The only place in the app where `unsafe` is allowed.

mod menu;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSModalPanelWindowLevel, NSWindowCollectionBehavior};

pub use menu::StatusItem;

pub const MOVE_TO_ACTIVE_SPACE: usize = NSWindowCollectionBehavior::MoveToActiveSpace.0;
/// Over every Space and beside a fullscreen call.
pub const JOIN_ALL_SPACES: usize = NSWindowCollectionBehavior::CanJoinAllSpaces.0
    | NSWindowCollectionBehavior::FullScreenAuxiliary.0;
pub const MODAL_PANEL_LEVEL: isize = NSModalPanelWindowLevel;

/// Hides the app if it is active. macOS then gives the keyboard back to the app that the user was
/// in last, which it knows best. The live panel stays, because it cannot be hidden this way.
pub fn give_keyboard_back() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(main);
    if app.isActive() {
        app.hide(None);
    }
}
