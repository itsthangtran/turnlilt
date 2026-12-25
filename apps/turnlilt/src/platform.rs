//! Everything that calls AppKit. The only place in the app where `unsafe` is allowed.
#![allow(unsafe_code)] // plain AppKit getters and setters without a safe binding

mod displays;
mod menu;
mod observe;
mod panel;
mod shortcut;

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSColor,
    NSModalPanelWindowLevel, NSWindow, NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_foundation::{NSArray, NSDistributedNotificationCenter, NSString, ns_string};
use rune::Color;

use crate::theme::Palette;
pub use menu::{MenuState, StatusItem};
pub use observe::Observation;
pub use panel::LivePanel;
pub use shortcut::{HideShortcut, Status as ShortcutStatus};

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

/// Keeps a window on the screen when the app hides, and out of what macOS restores at launch.
/// `number` is the window's number.
pub fn keep_when_hidden(number: u32) {
    let window = MainThreadMarker::new().and_then(|main| {
        NSApplication::sharedApplication(main).windowWithWindowNumber(number as isize)
    });
    if let Some(window) = window {
        window.setCanHide(false);
        set_restorable(&window, false);
    }
}

/// Calls back on the main thread when the user picks another keyboard layout.
pub fn observe_keyboard(changed: impl Fn() + 'static) -> Observation {
    let center = NSDistributedNotificationCenter::defaultCenter();
    // The value of kTISNotifySelectedKeyboardInputSourceChanged.
    let name = ns_string!("com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged");
    // SAFETY: distributed notifications arrive on the main thread's run loop.
    unsafe { Observation::new(&Retained::into_super(center), name, None, changed) }
}

fn set_restorable(window: &NSWindow, restorable: bool) {
    // SAFETY: a plain setter of every window.
    unsafe {
        let () = msg_send![window, setRestorable: restorable];
    }
}

fn color(color: Color) -> Retained<NSColor> {
    let [red, green, blue, alpha] = [color.r, color.g, color.b, color.a].map(f64::from);
    NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, alpha)
}

fn palette(appearance: &NSAppearance) -> Palette {
    // SAFETY: constants of AppKit.
    let (light, dark): (&NSString, &NSString) =
        unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let best = appearance.bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[light, dark]));
    let contrast = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    Palette::current(best.is_some_and(|best| *best == *dark), contrast)
}

/// Follows the appearance of the view that uses it.
fn warning_color() -> Retained<NSColor> {
    let provider = RcBlock::new(|appearance: NonNull<NSAppearance>| {
        // SAFETY: AppKit passes a live appearance.
        let color = color(palette(unsafe { appearance.as_ref() }).warning);
        NonNull::new(Retained::autorelease_ptr(color)).expect("a retained object is never null")
    });
    // SAFETY: the provider returns a valid color.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
}
