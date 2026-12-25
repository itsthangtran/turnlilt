//! Everything that calls AppKit. The only place in the app where `unsafe` is allowed.
#![allow(unsafe_code)] // plain AppKit getters and setters without a safe binding

mod displays;
mod menu;
mod observe;
mod panel;
mod settings_page;
mod shortcut;

use std::ptr::NonNull;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSColor, NSImage,
    NSImageSymbolConfiguration, NSModalPanelWindowLevel, NSWindow, NSWindowCollectionBehavior,
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    NSArray, NSDistributedNotificationCenter, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer,
    ns_string,
};
use rune::Color;

use crate::theme::Palette;
pub use menu::{MenuState, StatusItem};
pub use observe::Observation;
pub use panel::LivePanel;
pub use settings_page::open_settings_page;
pub use shortcut::{HideShortcut, Status as ShortcutStatus};

pub const MOVE_TO_ACTIVE_SPACE: usize = NSWindowCollectionBehavior::MoveToActiveSpace.0;
/// Over every Space and beside a fullscreen call.
pub const JOIN_ALL_SPACES: usize = NSWindowCollectionBehavior::CanJoinAllSpaces.0
    | NSWindowCollectionBehavior::FullScreenAuxiliary.0;
pub const MODAL_PANEL_LEVEL: isize = NSModalPanelWindowLevel;

/// Whether "Keyboard navigation" is on in System Settings.
pub fn keyboard_navigation() -> bool {
    MainThreadMarker::new()
        .is_some_and(|main| NSApplication::sharedApplication(main).isFullKeyboardAccessEnabled())
}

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

/// Tells assistive technology which button Return presses. Rune does not. False until the window
/// has a button with that label in its accessibility tree.
pub fn set_default_button(number: u32, label: &str) -> bool {
    let window = MainThreadMarker::new().and_then(|main| {
        NSApplication::sharedApplication(main).windowWithWindowNumber(number as isize)
    });
    let Some(window) = window else { return false };
    let Some(button) = find_button(&window, &NSString::from_str(label)) else {
        return false;
    };
    // SAFETY: a setter of every window, which takes an accessibility element.
    unsafe {
        let () = msg_send![&*window, setAccessibilityDefaultButton: &*button];
    }
    true
}

fn find_button(parent: &AnyObject, label: &NSString) -> Option<Retained<AnyObject>> {
    let answers = |object: &AnyObject, question: Sel| -> bool {
        // SAFETY: every object answers this. AppKit's own elements do not know every question.
        unsafe { msg_send![object, respondsToSelector: question] }
    };
    if !answers(parent, sel!(accessibilityChildren)) {
        return None;
    }
    // SAFETY: the element knows the question, and answers with an array or nil.
    let children: Option<Retained<NSArray<AnyObject>>> =
        unsafe { msg_send![parent, accessibilityChildren] };
    children?.iter().find_map(|child| {
        if answers(&child, sel!(accessibilityLabel)) {
            // SAFETY: the element knows the question, and answers with a string or nil.
            let name: Option<Retained<NSString>> =
                unsafe { msg_send![&*child, accessibilityLabel] };
            if name.is_some_and(|name| *name == *label) {
                return Some(child);
            }
        }
        find_button(&child, label)
    })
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

/// A color of the palette that follows the appearance of the view that uses it.
fn following(ink: fn(&Palette) -> Color) -> Retained<NSColor> {
    let provider = RcBlock::new(move |appearance: NonNull<NSAppearance>| {
        // SAFETY: AppKit passes a live appearance.
        let color = color(ink(&palette(unsafe { appearance.as_ref() })));
        NonNull::new(Retained::autorelease_ptr(color)).expect("a retained object is never null")
    });
    // SAFETY: the provider returns a valid color.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
}

/// An SF Symbol.
fn symbol(name: &str, size: f64) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )?;
    // The value of NSFontWeightRegular.
    let size = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, 0.0);
    image.imageWithSymbolConfiguration(&size)
}

/// Calls back once on the main thread. Ends with its owner.
pub struct Timer(Retained<NSTimer>);

impl Timer {
    pub fn after(_: MainThreadMarker, delay: Duration, then: impl Fn() + 'static) -> Self {
        let block = RcBlock::new(move |_: NonNull<NSTimer>| then());
        // SAFETY: the timer runs on this thread's run loop, so its block never leaves the thread.
        // Common modes include the one of an open menu.
        unsafe {
            let timer =
                NSTimer::timerWithTimeInterval_repeats_block(delay.as_secs_f64(), false, &block);
            NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            Self(timer)
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.0.invalidate();
    }
}

/// Calls back on the main thread before the Mac sleeps, and after it woke.
pub fn observe_sleep(sleeps: impl Fn() + 'static, wakes: impl Fn() + 'static) -> [Observation; 2] {
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: AppKit posts both on the main thread.
    unsafe {
        [
            Observation::new(&center, NSWorkspaceWillSleepNotification, None, sleeps),
            Observation::new(&center, NSWorkspaceDidWakeNotification, None, wakes),
        ]
    }
}
