//! Everything that calls AppKit. The only place in the app where `unsafe` is allowed.
#![allow(unsafe_code)]

mod clipboard;
mod displays;
mod finder;
mod menu;
mod observe;
mod open_panel;
mod panel;
mod project_menu;
mod save_panel;
mod screen;
mod settings_page;
mod shortcut;

use std::cell::{Cell, RefCell};
use std::mem;
use std::ptr::{self, NonNull};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{ClassType, MainThreadMarker, ffi, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    NSApplicationDidHideNotification, NSColor, NSImage, NSImageSymbolConfiguration,
    NSModalPanelWindowLevel, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior,
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    NSArray, NSNotificationCenter, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer, ns_string,
};
use objc2_quartz_core::CATransaction;
use rune::Color;

use crate::theme::Palette;
pub use clipboard::copy_text;
pub use finder::show_in_finder;
pub use menu::{MenuState, StatusItem};
pub use observe::Observation;
pub use open_panel::ask_for_folder;
pub use panel::LivePanel;
pub use save_panel::ask_where_to_save;
pub use screen::is_screen_captured;
pub use settings_page::open_settings_page;
pub use shortcut::{HideShortcut, Status as ShortcutStatus};

pub const MOVE_TO_ACTIVE_SPACE: usize = NSWindowCollectionBehavior::MoveToActiveSpace.0;
/// Over every Space and beside a fullscreen call.
pub const JOIN_ALL_SPACES: usize = NSWindowCollectionBehavior::CanJoinAllSpaces.0
    | NSWindowCollectionBehavior::FullScreenAuxiliary.0;
pub const MODAL_PANEL_LEVEL: isize = NSModalPanelWindowLevel;

thread_local! {
    static ONCE_HIDDEN: RefCell<Option<Observation>> = const { RefCell::new(None) };
}

/// Whether "Keyboard navigation" is on in System Settings.
pub fn keyboard_navigation() -> bool {
    MainThreadMarker::new()
        .is_some_and(|main| NSApplication::sharedApplication(main).isFullKeyboardAccessEnabled())
}

/// Hides the app if it is active. macOS then gives the keyboard back to the app that the user was
/// in last, which it knows best. The live panel stays, because it cannot be hidden this way. Then
/// the app shows again without becoming active, because macOS tells assistive technology that a
/// hidden app has no windows, and the panel would be gone for VoiceOver.
pub fn give_keyboard_back() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(main);
    if !app.isActive() {
        return;
    }
    let is_waiting = Cell::new(true);
    let shows_again = move || {
        if is_waiting.take() {
            NSApplication::sharedApplication(main).unhideWithoutActivation();
        }
    };
    // SAFETY: AppKit posts this notification on the main thread.
    let once_hidden = unsafe {
        Observation::new(
            &NSNotificationCenter::defaultCenter(),
            NSApplicationDidHideNotification,
            None,
            shows_again,
        )
    };
    ONCE_HIDDEN.set(Some(once_hidden));
    app.hide(None);
}

/// Takes every window off the screen now, because the event loop stands still during Quit. The sign
/// in the menu bar is a window too, and stays.
pub fn take_windows_off() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(main).windows() {
        if window.level() != NSStatusWindowLevel {
            window.orderOut(None);
        }
    }
    CATransaction::flush();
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

/// Tells assistive technology which button Return presses. Rune does not. The window looks for the
/// button whenever macOS asks, because Rune makes the buttons only after the first question about
/// them, on another thread, and says nothing when they are there.
pub fn answer_default_button(number: u32, title: &str) {
    type Getter = extern "C-unwind" fn(&NSWindow, Sel) -> *mut AnyObject;
    let window = MainThreadMarker::new().and_then(|main| {
        NSApplication::sharedApplication(main).windowWithWindowNumber(number as isize)
    });
    let Some(window) = window else { return };
    let window: &AnyObject = &window;
    let title = NSString::from_str(title);
    // SAFETY: the function has the signature of the getter that it overrides. Adding it again does
    // nothing. The window keeps the title.
    unsafe {
        let getter = mem::transmute::<Getter, Imp>(default_button);
        ffi::class_addMethod(
            ptr::from_ref(window.class()).cast_mut(),
            sel!(accessibilityDefaultButton),
            getter,
            c"@@:".as_ptr(),
        );
        ffi::objc_setAssociatedObject(
            ptr::from_ref(window).cast_mut(),
            (&raw const DEFAULT_BUTTON_KEY).cast(),
            Retained::as_ptr(&title).cast_mut().cast(),
            ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
        );
    }
}

static DEFAULT_BUTTON_KEY: u8 = 0;

extern "C-unwind" fn default_button(window: &NSWindow, _: Sel) -> *mut AnyObject {
    let object: &AnyObject = window;
    // SAFETY: only `answer_default_button` uses this key, and only for a string.
    let title = unsafe {
        ffi::objc_getAssociatedObject(object, (&raw const DEFAULT_BUTTON_KEY).cast())
            .cast::<NSString>()
            .as_ref()
    };
    match title {
        Some(title) => {
            find_button(object, title).map_or(ptr::null_mut(), Retained::autorelease_ptr)
        }
        // SAFETY: the getter that this one overrides, for the other windows of the same class.
        None => unsafe { msg_send![super(window, NSWindow::class()), accessibilityDefaultButton] },
    }
}

fn find_button(parent: &AnyObject, title: &NSString) -> Option<Retained<AnyObject>> {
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
        if answers(&child, sel!(accessibilityTitle)) {
            // SAFETY: the element knows the question, and answers with a string or nil.
            let name: Option<Retained<NSString>> =
                unsafe { msg_send![&*child, accessibilityTitle] };
            if name.is_some_and(|name| *name == *title) {
                return Some(child);
            }
        }
        find_button(&child, title)
    })
}

/// Calls back on the main thread when the user picks another keyboard layout.
pub fn observe_keyboard(main: MainThreadMarker, changed: impl Fn() + 'static) -> Observation {
    let name = ns_string!("com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged");
    Observation::of_other_apps(main, name, changed)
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

fn following_appearance(ink: fn(&Palette) -> Color) -> Retained<NSColor> {
    let provider = RcBlock::new(move |appearance: NonNull<NSAppearance>| {
        // SAFETY: AppKit passes a live appearance.
        let color = color(ink(&palette(unsafe { appearance.as_ref() })));
        NonNull::new(Retained::autorelease_ptr(color)).expect("a retained object is never null")
    });
    // SAFETY: the provider returns a valid color.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
}

fn symbol(name: &str, size: f64) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )?;
    const REGULAR_WEIGHT: f64 = 0.0;
    let size = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, REGULAR_WEIGHT);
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
