//! The one floating panel, in AppKit. It can never take the keyboard or activate Turnlilt, so the
//! call keeps both whatever happens here. Its controls still work with one click and through
//! VoiceOver.
//!
//! It is not a Rune overlay for two reasons (ADR-012). Rune reports focus to assistive technology
//! only in a key window, and this panel is never key. And Rune does not report when assistive
//! technology moves the panel, so that position would be lost.
#![allow(unsafe_code)] // AppKit subclasses, and setters that objc2 cannot check

mod content;

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
    NSAccessibilityPositionAttribute, NSAccessibilityPostNotificationWithUserInfo,
    NSAccessibilityPriorityKey, NSAccessibilityPriorityLevel,
    NSApplicationDidChangeScreenParametersNotification, NSBackingStoreType, NSColor, NSEvent,
    NSFloatingWindowLevel, NSPanel, NSWindow, NSWindowAnimationBehavior,
    NSWindowCollectionBehavior, NSWindowDidMoveNotification, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSDictionary, NSNotificationCenter, NSNumber, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes,
    NSSize, NSString, NSTimer,
};
use objc2_quartz_core::CATransaction;
use turnlilt_core::{Core, Display, Presentation, Rect};

use super::displays;
use super::observe::Observation;
use crate::app::Command;
use crate::panel_content::Content;
use content::PanelView;

/// How often a drag is checked for its end. AppKit reports no end of a window drag.
const DRAG_CHECK: f64 = 0.02;

struct WindowState {
    /// Assistive technology moved the panel, which is an explicit move by the user.
    moved_by_assistant: RefCell<Option<Box<dyn Fn()>>>,
}

define_class!(
    // SAFETY: the overridden methods keep the contracts of NSPanel. No Drop implementation.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[ivars = WindowState]
    #[name = "TurnliltLivePanel"]
    struct PanelWindow;

    impl PanelWindow {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            false
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }

        /// Where assistive technology asks AppKit to move a window. The system and Turnlilt itself
        /// never come through here. AppKit has no newer method that sees the request.
        #[unsafe(method(accessibilitySetValue:forAttribute:))]
        fn set_accessibility_value(&self, value: Option<&AnyObject>, attribute: &NSString) {
            // SAFETY: the same method of the superclass with the same arguments.
            unsafe {
                let () = msg_send![super(self), accessibilitySetValue: value, forAttribute: attribute];
            }
            // SAFETY: a constant of AppKit.
            if attribute == unsafe { NSAccessibilityPositionAttribute }
                && let Some(moved) = &*self.ivars().moved_by_assistant.borrow()
            {
                moved();
            }
        }
    }
);

struct Inner {
    window: Retained<PanelWindow>,
    view: Retained<PanelView>,
    core: Arc<Core>,
    run: Rc<dyn Fn(Command)>,
    presentation: Cell<Presentation>,
    /// Set while Turnlilt itself moves the window.
    placing: Cell<bool>,
    /// Whether the user holds the primary button. Tests answer for the mouse.
    is_mouse_down: Cell<fn() -> bool>,
    /// Runs while the user holds the panel. A held panel is left alone.
    drag: RefCell<Option<Retained<NSTimer>>>,
    main: MainThreadMarker,
}

pub struct LivePanel {
    inner: Rc<Inner>,
    _observations: [Observation; 2],
}

impl LivePanel {
    /// `run` gets Hide, Stop and `PanelMoved`, on the main thread.
    pub fn new(main: MainThreadMarker, core: Arc<Core>, run: Rc<dyn Fn(Command)>) -> Self {
        let view = PanelView::new(main, Rc::clone(&run));
        let window = window(main, &view);
        let inner = Rc::new(Inner {
            window,
            view,
            core,
            run,
            presentation: Cell::new(Presentation::NoMeeting),
            placing: Cell::new(false),
            is_mouse_down: Cell::new(is_mouse_down),
            drag: RefCell::new(None),
            main,
        });
        let on = |then: fn(&Rc<Inner>)| {
            let inner = Rc::downgrade(&inner);
            move || {
                if let Some(inner) = Weak::upgrade(&inner) {
                    then(&inner);
                }
            }
        };
        inner.view.on_resize(on(|inner| {
            if inner.window.isVisible() {
                inner.place();
            }
        }));
        inner
            .view
            .on_attention(on(|inner| (inner.run)(Command::Attention)));
        let moved = Box::new(on(Inner::user_moved));
        *inner.window.ivars().moved_by_assistant.borrow_mut() = Some(moved);
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: names of notifications that AppKit posts on the main thread.
        let observations = unsafe {
            [
                Observation::new(
                    &center,
                    NSWindowDidMoveNotification,
                    Some(&inner.window),
                    on(Inner::window_moved),
                ),
                // The system may already have moved the window to a remaining display. That is not
                // a choice by the user, so nothing is saved.
                Observation::new(
                    &center,
                    NSApplicationDidChangeScreenParametersNotification,
                    None,
                    on(|inner| {
                        inner.end_drag();
                        inner.place();
                    }),
                ),
            ]
        };
        Self {
            inner,
            _observations: observations,
        }
    }

    pub fn window(&self) -> &NSWindow {
        &self.inner.window
    }

    /// Asks `is_mouse_down` instead of the mouse.
    pub fn use_mouse(&self, is_mouse_down: fn() -> bool) {
        self.inner.is_mouse_down.set(is_mouse_down);
    }

    /// The height of the panel with what it shows now.
    pub fn height(&self) -> f64 {
        self.inner.view.fitting_height()
    }

    pub fn width(&self) -> f64 {
        self.inner.view.width()
    }

    /// The user points at the panel or has the keyboard focus in it.
    pub fn has_attention(&self) -> bool {
        self.inner.view.has_attention()
    }

    /// Shows or hides the panel, as the core decided. `revision` is the state of the meeting that
    /// `content` is about.
    pub fn render(&self, presentation: Presentation, content: Content, revision: u64) {
        if presentation == Presentation::NoMeeting {
            return self.present(presentation); // keeps its content while it leaves the screen
        }
        self.inner.view.set_revision(revision);
        if self.inner.window.isVisible() {
            self.present(presentation);
            self.show(content);
        } else {
            self.show(content); // so that it appears with its new content
            self.present(presentation);
        }
    }

    fn present(&self, presentation: Presentation) {
        self.inner.presentation.set(presentation);
        self.inner.place();
    }

    /// Never reveals a hidden panel.
    pub fn show(&self, content: Content) {
        let (window, view) = (&self.inner.window, &self.inner.view);
        if view.shows(&content) {
            return;
        }
        let old = view.show(content.clone());
        if let Some(news) = content.news(&old, window.isVisible()) {
            announce(window, news);
        }
    }
}

impl Drop for LivePanel {
    fn drop(&mut self) {
        self.inner.end_drag();
        self.inner.window.orderOut(None);
    }
}

impl Inner {
    /// Puts the panel where it belongs, or takes it off the screen.
    fn place(&self) {
        let window = &self.window;
        let frame = (self.presentation.get() == Presentation::Visible)
            .then(|| {
                let displays = displays::current(self.main);
                let frame = || {
                    let (width, height) = (self.view.width(), self.view.fitting_height());
                    self.core.panel_frame(&displays, width, height)
                };
                // How high the panel can be depends on the display that it is on.
                let display = display_of(&displays, frame()?);
                self.view.set_display_height(display);
                frame()
            })
            .flatten();
        let Some(frame) = frame else {
            self.end_drag();
            window.makeFirstResponder(None);
            // A fade would leave the caption in the first frames that others see.
            if self.presentation.get() == Presentation::HiddenForSharing {
                window.setAnimationBehavior(NSWindowAnimationBehavior::None);
            }
            window.orderOut(None);
            self.view.back_to_now(); // it comes back with what is said then
            if self.presentation.get() == Presentation::HiddenForSharing {
                CATransaction::flush(); // now, and not at the end of this turn of the event loop
            }
            return;
        };
        let frame = displays::unflip(frame, displays::top(self.main));
        if self.drag.borrow().is_none() && window.frame() != frame {
            self.placing.set(true);
            window.setFrame_display(frame, true);
            self.placing.set(false);
        }
        let reduced = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        window.setAnimationBehavior(if reduced {
            NSWindowAnimationBehavior::None
        } else {
            NSWindowAnimationBehavior::UtilityWindow
        });
        if !window.isVisible() {
            // With "Keyboard navigation" on, AppKit focuses the first button of a window that
            // appears, also when it cannot have the keyboard. Only the user may do that here.
            self.view.set_focusable(false);
            window.orderFrontRegardless();
            self.view.set_focusable(true);
        }
    }

    /// A move counts as the user's only while the primary button is down.
    fn window_moved(self: &Rc<Self>) {
        if self.placing.get() || self.drag.borrow().is_some() || !self.is_mouse_down.get()() {
            return;
        }
        let inner = Rc::downgrade(self);
        let check = RcBlock::new(move |_: NonNull<NSTimer>| {
            if let Some(inner) = inner.upgrade()
                && !inner.is_mouse_down.get()()
            {
                inner.end_drag();
                inner.user_moved();
            }
        });
        // SAFETY: the timer runs on this thread's run loop, so its block never leaves the thread.
        // Common modes include the one of a drag.
        let timer = unsafe {
            let timer = NSTimer::timerWithTimeInterval_repeats_block(DRAG_CHECK, true, &check);
            NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            timer
        };
        *self.drag.borrow_mut() = Some(timer);
    }

    fn end_drag(&self) {
        if let Some(timer) = self.drag.take() {
            timer.invalidate();
        }
    }

    fn user_moved(self: &Rc<Self>) {
        let frame = displays::flip(self.window.frame(), displays::top(self.main));
        if self.core.panel_moved(&displays::current(self.main), frame) {
            self.place(); // brings a panel that was dropped partly off the screen back into view
            (self.run)(Command::PanelMoved);
        }
    }
}

/// The height of the display with the middle of this panel.
fn display_of(displays: &[Display], panel: Rect) -> f64 {
    let (x, y) = (panel.x + panel.width / 2.0, panel.y + panel.height / 2.0);
    let has = |it: &&Display| {
        let area = it.visible;
        (area.x..area.x + area.width).contains(&x) && (area.y..area.y + area.height).contains(&y)
    };
    let display = displays.iter().find(has).or(displays.first());
    display.map_or(f64::INFINITY, |it| it.visible.height)
}

fn is_mouse_down() -> bool {
    NSEvent::pressedMouseButtons() & 1 != 0
}

fn window(main: MainThreadMarker, view: &PanelView) -> Retained<PanelWindow> {
    let window = PanelWindow::alloc(main).set_ivars(WindowState {
        moved_by_assistant: RefCell::new(None),
    });
    let frame = NSRect::new(
        NSPoint::ZERO,
        NSSize::new(view.width(), view.fitting_height()),
    );
    // SAFETY: the designated initializer of NSWindow.
    let window: Retained<PanelWindow> = unsafe {
        msg_send![
            super(window),
            initWithContentRect: frame,
            styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            backing: NSBackingStoreType::Buffered,
            defer: true,
        ]
    };
    window.setTitle(&NSString::from_str("Captions"));
    window.setLevel(NSFloatingWindowLevel);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    window.setHidesOnDeactivate(false);
    window.setCanHide(false); // closing Settings hides the app
    // SAFETY: this app keeps the window, so closing must not release it as well.
    unsafe { window.setReleasedWhenClosed(false) };
    super::set_restorable(&window, false);
    window.setMovableByWindowBackground(true);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setOpaque(false);
    window.setHasShadow(true);
    window.setContentView(Some(view));
    window
}

/// VoiceOver reads a new message without moving its cursor. `from` is a window of the app or the
/// application. macOS drops what comes from the window of the menu bar item.
pub(super) fn announce(from: &AnyObject, text: &str) {
    let text = NSString::from_str(text);
    let priority = NSNumber::new_isize(NSAccessibilityPriorityLevel::Medium.0);
    // SAFETY: the keys and values that AppKit documents for an announcement.
    unsafe {
        let info = NSDictionary::from_slices::<NSString>(
            &[NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey],
            &[&text as &AnyObject, &priority as &AnyObject],
        );
        NSAccessibilityPostNotificationWithUserInfo(
            from,
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        );
    }
}
