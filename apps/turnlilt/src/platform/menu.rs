//! The menu bar item and its menu, in AppKit. Rune's tray cannot show a message at full contrast,
//! because AppKit dims the text of an item that does nothing.
#![allow(unsafe_code)] // AppKit targets, actions and views that objc2 cannot check

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSColor, NSFont, NSImage, NSImageSymbolConfiguration, NSImageView, NSMenu, NSMenuItem,
    NSStatusBar, NSStatusItem, NSTextField, NSVariableStatusItemLength, NSView,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};

use crate::app::Command;

type Run = Box<dyn Fn(Command)>;

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Run]
    struct Target;

    impl Target {
        #[unsafe(method(settings:))]
        fn settings(&self, _sender: Option<&AnyObject>) {
            (self.ivars())(Command::Settings);
        }
    }
);

pub struct StatusItem {
    item: Retained<NSStatusItem>,
    notice: Retained<NSMenuItem>,
    settings: Retained<NSMenuItem>,
    /// Menu items do not keep their target alive.
    _target: Retained<Target>,
    main: MainThreadMarker,
}

impl StatusItem {
    /// `run` is called on the main thread.
    pub fn new(run: impl Fn(Command) + 'static) -> Self {
        let main = MainThreadMarker::new().expect("the interface starts on the main thread");
        let target = Target::alloc(main).set_ivars(Box::new(run));
        // SAFETY: NSObject's initializer.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        let menu = NSMenu::new(main);
        menu.setAutoenablesItems(false);
        let notice = NSMenuItem::new(main);
        notice.setEnabled(false);
        notice.setHidden(true);
        // SAFETY: a plain setter. Its view would make VoiceOver announce an action.
        unsafe {
            let () = msg_send![&*notice, setAccessibilityEnabled: false];
        }
        let settings = item(main, "Settings…", sel!(settings:), "");
        // SAFETY: the target implements the action and lives as long as the item.
        unsafe { settings.setTarget(Some(&target)) };
        settings.setEnabled(false);
        // Without a target it goes to the application.
        let quit = item(main, "Quit Turnlilt", sel!(terminate:), "q");
        for item in [&notice, &settings, &NSMenuItem::separatorItem(main), &quit] {
            menu.addItem(item);
        }
        let status =
            NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = status.button(main) {
            button.setTitle(&NSString::from_str("Turnlilt"));
        }
        status.setMenu(Some(&menu));
        Self {
            item: status,
            notice,
            settings,
            _target: target,
            main,
        }
    }

    pub fn set_usable(&self, usable: bool) {
        self.settings.setEnabled(usable);
    }

    pub fn set_problem(&self, message: Option<&str>) {
        self.notice
            .setTitle(&NSString::from_str(message.unwrap_or_default()));
        let line = message.map(|message| line(self.main, message));
        self.notice.setView(line.as_deref());
        self.notice.setHidden(message.is_none());
    }
}

impl Drop for StatusItem {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

fn item(
    main: MainThreadMarker,
    title: &str,
    action: objc2::runtime::Sel,
    key: &str,
) -> Retained<NSMenuItem> {
    // SAFETY: both actions take one optional sender.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(main),
            &NSString::from_str(title),
            Some(action),
            &NSString::from_str(key),
        )
    }
}

/// A view keeps the contrast of ordinary text and never highlights. The icon tells it from an
/// action.
fn line(main: MainThreadMarker, message: &str) -> Retained<NSView> {
    let label = NSTextField::labelWithString(&NSString::from_str(message), main);
    label.setFont(Some(&NSFont::menuFontOfSize(0.0)));
    label.sizeToFit();
    let symbol = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str("exclamationmark.triangle"),
        None,
    )
    .and_then(|image| {
        // The value of NSFontWeightRegular.
        let size = NSImageSymbolConfiguration::configurationWithPointSize_weight(
            NSFont::systemFontSize(),
            0.0,
        );
        image.imageWithSymbolConfiguration(&size)
    })
    .unwrap_or_default();
    let icon = NSImageView::imageViewWithImage(&symbol, main);
    icon.setContentTintColor(Some(&NSColor::systemOrangeColor()));
    icon.sizeToFit();
    let (text, sign) = (label.frame().size, icon.frame().size);
    // The icon lines up with the items below.
    label.setFrameOrigin(NSPoint::new(14.0 + sign.width + 4.0, 3.0));
    icon.setFrameOrigin(NSPoint::new(14.0, 3.0 + (text.height - sign.height) / 2.0));
    let frame = NSRect::new(
        NSPoint::ZERO,
        NSSize::new(
            14.0 + sign.width + 4.0 + text.width + 12.0,
            text.height + 6.0,
        ),
    );
    let view = NSView::initWithFrame(NSView::alloc(main), frame);
    for part in [&**icon as &NSView, &**label as &NSView] {
        // SAFETY: plain setters. The item already has the text as its title.
        unsafe {
            let () = msg_send![part, setAccessibilityElement: false];
            let cell: Option<Retained<AnyObject>> = msg_send![part, cell];
            if let Some(cell) = cell {
                let () = msg_send![&*cell, setAccessibilityElement: false];
            }
        }
        view.addSubview(part);
    }
    view
}
