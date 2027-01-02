#![allow(unsafe_code)]

mod asking;
mod card;
mod content;
mod parts;

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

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

use super::observe::Observation;
use super::{Timer, displays};
use crate::app::Command;
use crate::panel_content::Content;
use content::PanelView;

// Forced by AppKit: it reports no end of a window drag, so a timer looks for it.
const DRAG_CHECK_SECONDS: f64 = 0.02;
// Forced by macOS: Full Keyboard Access gives the focus to a button of a window soon after it appears.
const MACOS_MOVES_THE_FOCUS: Duration = Duration::from_secs(1);

struct WindowState {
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

        // Forced by AppKit: only this old method sees that assistive technology moves the window.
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
    moves_itself: Cell<bool>,
    is_mouse_down: Cell<fn() -> bool>,
    drag: RefCell<Option<Retained<NSTimer>>>,
    refuses_focus: RefCell<Option<Timer>>,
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
            moves_itself: Cell::new(false),
            is_mouse_down: Cell::new(is_mouse_down),
            drag: RefCell::new(None),
            refuses_focus: RefCell::new(None),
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
    /// `content` is about. Returns whether VoiceOver got its message.
    pub fn render(&self, presentation: Presentation, content: Content, revision: u64) -> bool {
        if presentation == Presentation::NoMeeting {
            self.present(presentation);
            return false;
        }
        self.inner.view.set_revision(revision);
        if self.inner.window.isVisible() {
            self.present(presentation);
            self.show(content)
        } else {
            self.appear_with(content, presentation)
        }
    }

    fn appear_with(&self, content: Content, presentation: Presentation) -> bool {
        let is_said = self.show(content);
        self.present(presentation);
        is_said
    }

    fn present(&self, presentation: Presentation) {
        self.inner.presentation.set(presentation);
        self.inner.place();
    }

    /// Never reveals a hidden panel. Returns whether VoiceOver got the message.
    pub fn show(&self, content: Content) -> bool {
        let (window, view) = (&self.inner.window, &self.inner.view);
        if view.shows(&content) {
            return false;
        }
        let old = view.show(content.clone());
        let news = content.news(&old, window.isVisible());
        if let Some(news) = news {
            announce(window, news);
        }
        if window.isVisible()
            && let Some(answer) = content.answer.news(&old.answer)
        {
            announce(window, &answer);
        }
        news.is_some()
    }
}

impl Drop for LivePanel {
    fn drop(&mut self) {
        self.inner.end_drag();
        self.inner.window.orderOut(None);
    }
}

impl Inner {
    fn place(&self) {
        let window = &self.window;
        let frame = (self.presentation.get() == Presentation::Visible)
            .then(|| {
                let displays = displays::current(self.main);
                let frame = || {
                    let (width, height) = (self.view.width(), self.view.fitting_height());
                    self.core.panel_frame(&displays, width, height)
                };
                let display = area_with(&displays, frame()?);
                let height = display.map_or(f64::INFINITY, |it| it.height);
                self.view.set_display_height(height);
                let frame = frame()?;
                let bottom = display.map_or(f64::INFINITY, |it| it.y + it.height);
                self.view.set_room_below(bottom - frame.y);
                Some(frame)
            })
            .flatten();
        let Some(frame) = frame else {
            self.end_drag();
            window.makeFirstResponder(None);
            // Forced by AppKit: a fade would leave the caption in the first frames that others see.
            if self.presentation.get() == Presentation::HiddenForSharing {
                window.setAnimationBehavior(NSWindowAnimationBehavior::None);
            }
            window.orderOut(None);
            self.view.leave();
            // Forced by Core Animation: else it leaves at the end of this turn of the event loop.
            if self.presentation.get() == Presentation::HiddenForSharing {
                CATransaction::flush();
            }
            return;
        };
        let frame = displays::unflip(frame, displays::top(self.main));
        if self.drag.borrow().is_none() && window.frame() != frame {
            self.moves_itself.set(true);
            window.setFrame_display(frame, true);
            self.moves_itself.set(false);
        }
        let reduced = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        window.setAnimationBehavior(if reduced {
            NSWindowAnimationBehavior::None
        } else {
            NSWindowAnimationBehavior::UtilityWindow
        });
        if !window.isVisible() {
            // Forced by macOS: it focuses a button of a window that appears. With "Keyboard navigation"
            // AppKit does it at once, and Full Keyboard Access a little later from its own process.
            // Only the user may do that here.
            self.view.set_focusable(false);
            window.orderFrontRegardless();
            let view = Retained::clone(&self.view);
            let ended = move || view.set_focusable(true);
            *self.refuses_focus.borrow_mut() =
                Some(Timer::after(self.main, MACOS_MOVES_THE_FOCUS, ended));
        }
    }

    fn window_moved(self: &Rc<Self>) {
        if self.moves_itself.get() || self.drag.borrow().is_some() || !self.is_mouse_down.get()() {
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
            let timer =
                NSTimer::timerWithTimeInterval_repeats_block(DRAG_CHECK_SECONDS, true, &check);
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
            self.place();
            (self.run)(Command::PanelMoved);
        }
    }
}

fn area_with(displays: &[Display], panel: Rect) -> Option<Rect> {
    let (x, y) = (panel.x + panel.width / 2.0, panel.y + panel.height / 2.0);
    let has = |it: &&Display| {
        let area = it.visible;
        (area.x..area.x + area.width).contains(&x) && (area.y..area.y + area.height).contains(&y)
    };
    let display = displays.iter().find(has).or(displays.first());
    display.map(|it| it.visible)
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
    window.setCanHide(false);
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

// Forced by macOS: it drops an announcement from the window of the menu bar item.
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
