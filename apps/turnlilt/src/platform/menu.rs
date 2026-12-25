//! The menu bar item and its menu, in AppKit. Rune's tray cannot show a message at full contrast,
//! because AppKit dims the text of an item that does nothing. Order and words follow
//! docs/design/design-system/components/Native/README.md.
#![allow(unsafe_code)] // AppKit targets, actions and views that objc2 cannot check

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSEventModifierFlags, NSFont, NSImage, NSImageSymbolConfiguration, NSImageView, NSMenu,
    NSMenuDelegate, NSMenuItem, NSStatusBar, NSStatusItem, NSTextField, NSVariableStatusItemLength,
    NSView,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use turnlilt_core::{Presentation, Shortcut};

use crate::app::Command;
use crate::sample::SampleAction;

type Run = Box<dyn Fn(Command)>;

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Run]
    struct Target;

    // SAFETY: NSObjectProtocol has no rules.
    unsafe impl NSObjectProtocol for Target {}

    // SAFETY: the method has the signature of the protocol.
    unsafe impl NSMenuDelegate for Target {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            (self.ivars())(Command::MenuOpens);
        }
    }

    impl Target {
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            let command = usize::try_from(item.tag()).ok().and_then(|tag| COMMANDS.get(tag));
            if let Some((command, _)) = command {
                (self.ivars())(*command);
            }
        }
    }
);

/// What an item does, and its title. The item's tag is the index.
const COMMANDS: [(Command, &str); 9] = [
    (Command::Stop, "Stop Meeting"),
    (Command::Hide, "Hide Suggestions"),
    (Command::Show, "Show Suggestions"),
    (Command::Settings, "Settings…"),
    (Command::Sample(SampleAction::NextReply), "Next Reply"),
    (Command::Sample(SampleAction::StartSharing), "Start Sharing"),
    (Command::Sample(SampleAction::EndSharing), "End Sharing"),
    (
        Command::Sample(SampleAction::SwitchMeeting),
        "Switch Meeting",
    ),
    (Command::Sample(SampleAction::StartMeeting), "Start Meeting"),
];

/// What the menu shows.
pub struct MenuState<'a> {
    pub presentation: Presentation,
    /// The active Hide shortcut.
    pub shortcut: Option<Shortcut>,
    pub problem: Option<&'a str>,
    pub settings_enabled: bool,
}

pub struct StatusItem {
    item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    sample_header: Retained<NSMenuItem>,
    notice: Retained<NSMenuItem>,
    stop: Retained<NSMenuItem>,
    hide: Retained<NSMenuItem>,
    show: Retained<NSMenuItem>,
    settings: Retained<NSMenuItem>,
    sample: Retained<NSMenuItem>,
    separators: [Retained<NSMenuItem>; 3],
    /// Menu items and menus do not keep these alive.
    target: Retained<Target>,
    main: MainThreadMarker,
}

impl StatusItem {
    /// `run` is called on the main thread.
    pub fn new(main: MainThreadMarker, run: impl Fn(Command) + 'static) -> Self {
        let target = Target::alloc(main).set_ivars(Box::new(run) as Run);
        // SAFETY: NSObject's initializer.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        let menu = NSMenu::new(main);
        menu.setAutoenablesItems(false);
        let [stop, hide, show, settings] =
            [0, 1, 2, 3].map(|index| command_item(main, &target, index));
        let this = Self {
            item: NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength),
            sample_header: item(main, "Sample Data, Not Recording", None, ""),
            notice: item(main, "", None, ""),
            stop,
            hide,
            show,
            settings,
            sample: item(main, "Sample Data", None, ""),
            separators: std::array::from_fn(|_| NSMenuItem::separatorItem(main)),
            menu,
            target,
            main,
        };
        for item in [&this.sample_header, &this.notice] {
            item.setEnabled(false);
        }
        // SAFETY: a plain setter. The notice's view would make VoiceOver announce an action.
        unsafe {
            let () = msg_send![&*this.notice, setAccessibilityEnabled: false];
        }
        // Without a target it goes to the application.
        let quit = item(main, "Quit Turnlilt", Some(sel!(terminate:)), "q");
        for item in [
            &this.sample_header,
            &this.notice,
            &this.stop,
            &this.hide,
            &this.show,
            &this.separators[0],
            &this.sample,
            &this.separators[1],
            &this.settings,
            &this.separators[2],
            &quit,
        ] {
            this.menu.addItem(item);
        }
        this.render(&MenuState {
            presentation: Presentation::NoMeeting,
            shortcut: None,
            problem: None,
            settings_enabled: false,
        });
        if let Some(button) = this.item.button(main) {
            button.setTitle(&NSString::from_str("Turnlilt"));
        }
        this.menu
            .setDelegate(Some(ProtocolObject::from_ref(&*this.target)));
        this.item.setMenu(Some(&this.menu));
        this
    }

    /// Adds the menu that stands in for a call. Never present in an ordinary launch.
    pub fn add_sample(&self) {
        let items = NSMenu::new(self.main);
        items.setAutoenablesItems(false);
        for index in 4..COMMANDS.len() {
            items.addItem(&command_item(self.main, &self.target, index));
        }
        self.sample.setSubmenu(Some(&items));
    }

    pub fn render(&self, state: &MenuState) {
        let meeting = state.presentation != Presentation::NoMeeting;
        let visible = state.presentation == Presentation::Visible;
        let sample = self.sample.hasSubmenu();
        self.stop.setHidden(!meeting);
        self.hide.setHidden(!meeting || !visible);
        self.show.setHidden(!meeting || visible);
        self.sample_header.setHidden(!sample || !meeting);
        self.sample.setHidden(!sample);
        self.separators[0].setHidden(!meeting);
        self.separators[1].setHidden(!sample);
        self.settings.setEnabled(state.settings_enabled);
        let key = state
            .shortcut
            .map(|shortcut| shortcut.key.to_ascii_lowercase().to_string());
        self.hide
            .setKeyEquivalent(&NSString::from_str(&key.unwrap_or_default()));
        self.hide.setKeyEquivalentModifierMask(
            state.shortcut.map_or(NSEventModifierFlags::empty(), flags),
        );
        self.show_problem(state.problem);
    }

    fn show_problem(&self, message: Option<&str>) {
        let title = NSString::from_str(message.unwrap_or_default());
        if self.notice.title() == title && self.notice.isHidden() == message.is_none() {
            return;
        }
        self.notice.setTitle(&title);
        let line = message.map(|message| line(self.main, message));
        self.notice.setView(line.as_deref());
        self.notice.setHidden(message.is_none());
    }
}

impl Drop for StatusItem {
    fn drop(&mut self) {
        self.menu.setDelegate(None);
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

fn flags(shortcut: Shortcut) -> NSEventModifierFlags {
    let mut flags = NSEventModifierFlags::empty();
    flags.set(NSEventModifierFlags::Control, shortcut.control);
    flags.set(NSEventModifierFlags::Option, shortcut.alt);
    flags.set(NSEventModifierFlags::Shift, shortcut.shift);
    flags.set(NSEventModifierFlags::Command, shortcut.command);
    flags
}

fn command_item(main: MainThreadMarker, target: &Target, index: usize) -> Retained<NSMenuItem> {
    let item = item(main, COMMANDS[index].1, Some(sel!(choose:)), "");
    item.setTag(index as isize);
    // SAFETY: the target implements the action and lives as long as the item is in the menu.
    unsafe { item.setTarget(Some(target)) };
    item
}

fn item(
    main: MainThreadMarker,
    title: &str,
    action: Option<Sel>,
    key: &str,
) -> Retained<NSMenuItem> {
    // SAFETY: every action used here takes one sender.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(main),
            &NSString::from_str(title),
            action,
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
    icon.setContentTintColor(Some(&super::warning_color()));
    icon.sizeToFit();
    let (text, sign) = (label.frame().size, icon.frame().size);
    // The icon lines up with the items below.
    label.setFrameOrigin(NSPoint::new(14.0 + sign.width + 4.0, 3.0));
    icon.setFrameOrigin(NSPoint::new(14.0, 3.0 + (text.height - sign.height) / 2.0));
    let size = NSSize::new(
        14.0 + sign.width + 4.0 + text.width + 12.0,
        text.height + 6.0,
    );
    let view = NSView::initWithFrame(NSView::alloc(main), NSRect::new(NSPoint::ZERO, size));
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
