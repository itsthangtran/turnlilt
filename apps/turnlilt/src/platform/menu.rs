//! The menu bar item and its menu, in AppKit. Rune's tray has no line that is readable but not an
//! action (ADR-012). Order and words follow
//! docs/design/design-system/components/Native/README.md.
#![allow(unsafe_code)] // AppKit targets, actions and views that objc2 cannot check

mod rows;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSCellImagePosition, NSEventModifierFlags, NSFont, NSImageView, NSMenu, NSMenuDelegate,
    NSMenuDidBeginTrackingNotification, NSMenuDidEndTrackingNotification, NSMenuItem, NSStatusBar,
    NSStatusItem, NSTextField, NSVariableStatusItemLength, NSView,
};
use objc2_foundation::{
    NSNotificationCenter, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};
use rune::Color;
use turnlilt_core::{Presentation, Shortcut};

use self::rows::Rows;
use super::{Observation, Timer, following, symbol};
use crate::app::Command;
use crate::meeting_text::{EARLIER, Glyph, Menu};
use crate::sample::SampleAction;
use crate::theme::Palette;

/// Meeting titles can make a message longer than a menu should be wide.
const LINE_WIDTH: f64 = 480.0;

struct TargetState {
    run: Box<dyn Fn(Command)>,
    /// The state of the meeting that the menu shows.
    revision: Cell<u64>,
    /// The menu says that a meeting was saved.
    says_saved: Cell<bool>,
    /// The state that said so when the user opened the menu. Whoever closes the menu has read it.
    read: Cell<Option<u64>>,
    rows: Rc<Rows>,
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TargetState]
    struct Target;

    // SAFETY: NSObjectProtocol has no rules.
    unsafe impl NSObjectProtocol for Target {}

    // SAFETY: the methods have the signatures of the protocol.
    unsafe impl NSMenuDelegate for Target {
        // AppKit also calls these two when a program reads the closed menu through accessibility.
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            (self.ivars().run)(Command::MenuOpens);
        }

        #[unsafe(method(menuDidClose:))]
        fn menu_did_close(&self, _menu: &NSMenu) {
            (self.ivars().run)(Command::MenuCloses);
        }
    }

    impl Target {
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            let command = usize::try_from(item.tag()).ok().and_then(|tag| COMMANDS.get(tag));
            let revision = self.ivars().revision.get();
            match command {
                Some((Command::Dismiss(_), _)) => (self.ivars().run)(Command::Dismiss(revision)),
                Some((command, _)) => (self.ivars().run)(*command),
                None => {}
            }
        }
    }
);

impl Target {
    fn opened(&self) {
        let state = self.ivars();
        let saved = state.says_saved.get();
        state.read.set(saved.then(|| state.revision.get()));
        state.rows.opened();
    }

    fn closed(&self) {
        let state = self.ivars();
        state.rows.closed();
        if let Some(revision) = state.read.take() {
            (state.run)(Command::Dismiss(revision));
        }
    }
}

/// What an item does, and its title. The item's tag is the index.
const COMMANDS: [(Command, &str); SAMPLE + 6] = [
    (Command::Fix, "Fix…"),
    (Command::Dismiss(0), "Dismiss"),
    (Command::Start, "Start Meeting"),
    (Command::Stop, "Stop Meeting"),
    (Command::AskToSwitch, ""),
    (Command::KeepRecording, "Keep Recording"),
    (Command::Hide, "Hide Suggestions"),
    (Command::Show, "Show Suggestions"),
    (Command::OpenNote, "Open Note"),
    (Command::Settings, "Settings…"),
    (Command::Sample(SampleAction::NextReply), "Next Reply"),
    (Command::Sample(SampleAction::StartSharing), "Start Sharing"),
    (Command::Sample(SampleAction::EndSharing), "End Sharing"),
    (
        Command::Sample(SampleAction::SwitchWithoutAsking),
        "Switch Without Asking",
    ),
    (
        Command::Sample(SampleAction::BreakTranscript),
        "Break Transcript",
    ),
    (
        Command::Sample(SampleAction::RepairTranscript),
        "Repair Transcript",
    ),
];
/// The first command of the menu that stands in for a call.
const SAMPLE: usize = 10;

/// What the menu shows.
pub struct MenuState<'a> {
    pub meeting: &'a Menu,
    /// The state that `meeting` was made from.
    pub revision: u64,
    pub glyph: &'a Glyph,
    /// The title of the meeting that the user could switch to.
    pub next: Option<&'a str>,
    pub has_note: bool,
    /// What an earlier launch left behind.
    pub earlier: &'a [Option<String>; EARLIER],
    pub presentation: Presentation,
    /// The active Hide shortcut.
    pub shortcut: Option<Shortcut>,
    /// Where the user finds the setting that macOS did not open.
    pub fix_path: Option<&'a str>,
    /// A problem of the app itself. It shows while the meeting has none.
    pub problem: Option<&'a str>,
    pub settings_enabled: bool,
}

/// Lines that say something and do nothing.
struct Lines {
    outcome: Retained<NSMenuItem>,
    problem: Retained<NSMenuItem>,
    detail: Retained<NSMenuItem>,
    lost: Retained<NSMenuItem>,
    silence: Retained<NSMenuItem>,
    notice: Retained<NSMenuItem>,
    earlier: [Retained<NSMenuItem>; EARLIER],
    /// Below Start.
    speech: Retained<NSMenuItem>,
    keeps: Retained<NSMenuItem>,
}

pub struct StatusItem {
    item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    sample_header: Retained<NSMenuItem>,
    /// "Recording · 12 min" or "Saving…".
    header: Retained<NSMenuItem>,
    lines: Lines,
    folder: Retained<NSMenuItem>,
    /// In the order of [`COMMANDS`].
    commands: [Retained<NSMenuItem>; SAMPLE],
    sample: Retained<NSMenuItem>,
    separators: [Retained<NSMenuItem>; 3],
    /// Menu items and menus do not keep these alive.
    target: Retained<Target>,
    /// Only a menu that the user opens on the screen posts these.
    _tracking: [Observation; 2],
    main: MainThreadMarker,
}

impl StatusItem {
    /// `run` is called on the main thread.
    pub fn new(main: MainThreadMarker, run: impl Fn(Command) + 'static) -> Self {
        let menu = NSMenu::new(main);
        menu.setAutoenablesItems(false);
        let target = Target::alloc(main).set_ivars(TargetState {
            run: Box::new(run),
            revision: Cell::new(0),
            says_saved: Cell::new(false),
            read: Cell::new(None),
            rows: Rc::new(Rows::new(menu.clone(), main)),
        });
        // SAFETY: NSObject's initializer.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        let words = |title| {
            let item = item(main, title, None, "");
            item.setEnabled(false);
            item
        };
        let center = NSNotificationCenter::defaultCenter();
        let observe = |name, then: fn(&Target)| {
            let target = target.clone();
            // SAFETY: AppKit posts the names below on the main thread.
            unsafe { Observation::new(&center, name, Some(&menu), move || then(&target)) }
        };
        // SAFETY: constants of AppKit.
        let tracking = unsafe {
            [
                observe(NSMenuDidBeginTrackingNotification, Target::opened),
                observe(NSMenuDidEndTrackingNotification, Target::closed),
            ]
        };
        let this = Self {
            item: NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength),
            sample_header: words("Sample Data, Not Recording"),
            header: words(""),
            lines: Lines {
                outcome: words(""),
                problem: words(""),
                detail: words(""),
                lost: words(""),
                silence: words(""),
                notice: words(""),
                earlier: std::array::from_fn(|_| words("")),
                speech: words(""),
                keeps: words(""),
            },
            folder: words("No Folder"),
            commands: std::array::from_fn(|index| command_item(main, &target, index)),
            sample: item(main, "Sample Data", None, ""),
            separators: std::array::from_fn(|_| NSMenuItem::separatorItem(main)),
            menu,
            target,
            _tracking: tracking,
            main,
        };
        let lines = &this.lines;
        let told = [
            &lines.outcome,
            &lines.problem,
            &lines.detail,
            &lines.lost,
            &lines.silence,
            &lines.notice,
        ];
        let told = || {
            told.into_iter()
                .chain(&lines.earlier)
                .chain([&lines.speech, &lines.keeps])
        };
        for line in told() {
            // SAFETY: a plain setter. The view of a line would make VoiceOver announce an action.
            unsafe {
                let () = msg_send![&**line, setAccessibilityEnabled: false];
            }
        }
        // Without a target it goes to the application.
        let quit = item(main, "Quit Turnlilt", Some(sel!(terminate:)), "q");
        let [
            fix,
            dismiss,
            start,
            stop,
            switch,
            keep,
            hide,
            show,
            note,
            settings,
        ] = &this.commands;
        let first = [&this.sample_header, &this.header];
        let above = told().take(told().count() - 2); // the last two stand below Start
        for item in first.into_iter().chain(above).chain([
            fix,
            dismiss,
            start,
            &this.folder,
            &lines.speech,
            &lines.keeps,
            stop,
            switch,
            keep,
            hide,
            show,
            note,
            &this.separators[0],
            &this.sample,
            &this.separators[1],
            settings,
            &this.separators[2],
            &quit,
        ]) {
            this.target.ivars().rows.add(item);
        }
        if let Some(button) = this.item.button(main) {
            button.setTitle(&NSString::from_str("Turnlilt"));
        }
        this.render(&MenuState {
            meeting: &Menu::default(),
            revision: 0,
            glyph: &Glyph::default(),
            next: None,
            has_note: false,
            earlier: &Default::default(),
            presentation: Presentation::NoMeeting,
            shortcut: None,
            fix_path: None,
            problem: None,
            settings_enabled: false,
        });
        this.menu
            .setDelegate(Some(ProtocolObject::from_ref(&*this.target)));
        this.item.setMenu(Some(&this.menu));
        this
    }

    /// Adds the menu that stands in for a call. Never present in an ordinary launch.
    pub fn add_sample(&self) {
        let items = NSMenu::new(self.main);
        items.setAutoenablesItems(false);
        for index in SAMPLE..COMMANDS.len() {
            items.addItem(&command_item(self.main, &self.target, index));
        }
        self.sample.setSubmenu(Some(&items));
    }

    /// Opens the menu as a click does, once what runs now has returned. AppKit then runs the menu
    /// inside the callback of the timer.
    pub fn open_again(&self) -> Timer {
        let button = self.item.button(self.main);
        Timer::after(self.main, Duration::ZERO, move || {
            if let Some(button) = &button {
                // SAFETY: a button takes a click without a sender.
                unsafe { button.performClick(None) };
            }
        })
    }

    pub fn menu(&self) -> &NSMenu {
        &self.menu
    }

    pub fn render(&self, state: &MenuState) {
        let meeting = state.meeting;
        let target = self.target.ivars();
        let rows = &target.rows;
        target.revision.set(state.revision);
        let read_when_closed = meeting.outcome.is_some() && !meeting.offers_dismiss;
        target.says_saved.set(read_when_closed);

        let in_meeting = state.presentation != Presentation::NoMeeting;
        let visible = state.presentation == Presentation::Visible;
        let [
            fix,
            dismiss,
            start,
            stop,
            switch,
            keep,
            hide,
            show,
            note,
            settings,
        ] = &self.commands;
        let offers_start = meeting.offers_start;
        for (item, shown) in [
            (fix, meeting.fix.is_some()),
            (dismiss, meeting.offers_dismiss),
            (start, offers_start),
            (&self.folder, offers_start),
            (stop, meeting.offers_stop),
            (switch, meeting.offers_switch && state.next.is_some()),
            (keep, meeting.offers_keep_recording),
            (hide, in_meeting && visible),
            (show, in_meeting && !visible),
            (note, state.has_note),
        ] {
            rows.show(item, shown);
        }
        if let Some(title) = state.next {
            switch.setTitle(&NSString::from_str(&format!("Switch to {title}…")));
        }
        settings.setEnabled(state.settings_enabled);
        let key = state
            .shortcut
            .map(|shortcut| shortcut.key.to_ascii_lowercase().to_string());
        hide.setKeyEquivalent(&NSString::from_str(&key.unwrap_or_default()));
        hide.setKeyEquivalentModifierMask(
            state.shortcut.map_or(NSEventModifierFlags::empty(), flags),
        );

        let header = meeting.header.as_deref();
        rows.show(&self.header, header.is_some());
        if let Some(header) = header {
            self.header.setTitle(&NSString::from_str(header));
        }
        let warning = Some(("exclamationmark.triangle", WARNING));
        let ending = if meeting.outcome_failed {
            ("xmark.octagon", ERROR)
        } else if meeting.offers_dismiss {
            ("exclamationmark.triangle", WARNING)
        } else {
            ("checkmark.circle", ACCENT)
        };
        // One problem at a time, and the meeting comes first.
        let app_problem = state.problem.filter(|_| meeting.problem.is_none());
        let notice = state.fix_path.or(app_problem);
        let lines = &self.lines;
        self.say(&lines.outcome, meeting.outcome.as_deref(), Some(ending));
        self.say(&lines.problem, meeting.problem.as_deref(), warning);
        self.say(&lines.detail, meeting.detail, None);
        self.say(&lines.lost, meeting.lost, warning);
        self.say(&lines.silence, meeting.silence.as_deref(), None);
        self.say(&lines.notice, notice, warning);
        for (line, words) in lines.earlier.iter().zip(state.earlier) {
            self.say(line, words.as_deref(), warning);
        }
        let speech = meeting.speech.as_ref();
        let sign = warning.filter(|_| speech.is_some_and(|speech| speech.is_warning));
        self.say(&lines.speech, speech.map(|it| it.words.as_str()), sign);
        self.say(&lines.keeps, meeting.keeps.as_deref(), None);

        let sample = self.sample.hasSubmenu();
        rows.show(&self.sample, sample);
        rows.show(&self.separators[1], sample);
        rows.show(
            &self.sample_header,
            sample && (in_meeting || meeting.offers_stop),
        );
        // Between what belongs to the meeting and the rest of the menu.
        let of_meeting = [
            header.is_some(),
            meeting.outcome.is_some(),
            meeting.problem.is_some(),
            meeting.lost.is_some(),
            offers_start,
            meeting.offers_stop,
            in_meeting,
            state.has_note,
            state.earlier.iter().any(Option::is_some),
        ];
        rows.show(&self.separators[0], of_meeting.contains(&true));
        rows.arrange();

        let Some(button) = self.item.button(self.main) else {
            return;
        };
        let glyph = state.glyph;
        let image = glyph
            .symbol
            .and_then(|name| symbol(name, NSFont::systemFontSize()));
        button.setImagePosition(if image.is_some() {
            NSCellImagePosition::ImageTrailing
        } else {
            NSCellImagePosition::NoImage
        });
        button.setImage(image.as_deref());
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![&*button, setAccessibilityLabel: &*NSString::from_str(&glyph.label)];
        }
    }

    fn say(&self, item: &NSMenuItem, message: Option<&str>, sign: Option<Sign>) {
        let rows = &self.target.ivars().rows;
        rows.show(item, message.is_some());
        let Some(message) = message else { return };
        let title = NSString::from_str(message);
        if item.title() == title {
            return;
        }
        let line = line(self.main, message, sign);
        rows.make_room(item, line.frame().size.height);
        item.setTitle(&title);
        item.setView(Some(&line));
    }
}

type Sign = (&'static str, fn(&Palette) -> Color);
const WARNING: fn(&Palette) -> Color = |palette| palette.warning;
const ERROR: fn(&Palette) -> Color = |palette| palette.error;
const ACCENT: fn(&Palette) -> Color = |palette| palette.accent;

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

/// A view keeps the contrast of ordinary text, which AppKit dims in an item that does nothing, and
/// it never highlights. The sign tells it from an action.
fn line(main: MainThreadMarker, message: &str, sign: Option<Sign>) -> Retained<NSView> {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(message), main);
    label.setFont(Some(&NSFont::menuFontOfSize(0.0)));
    label.setSelectable(false);
    let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(LINE_WIDTH, f64::MAX));
    let text = label.cell().map(|cell| cell.cellSizeForBounds(bounds));
    let text = text.unwrap_or(NSSize::ZERO);
    label.setFrameSize(text);
    let one_line = NSTextField::labelWithString(&NSString::from_str("X"), main);
    one_line.setFont(Some(&NSFont::menuFontOfSize(0.0)));
    one_line.sizeToFit();
    let icon = NSImageView::new(main);
    // Without a sign it still takes the room, so that a second line starts below the first one.
    let (name, ink) = sign.unwrap_or(("exclamationmark.triangle", WARNING));
    icon.setImage(symbol(name, NSFont::systemFontSize()).as_deref());
    icon.setContentTintColor(Some(&following(ink)));
    icon.setHidden(sign.is_none());
    icon.sizeToFit();
    let size = icon.frame().size;
    // The icon lines up with the items below, and with the first line of the text.
    label.setFrameOrigin(NSPoint::new(14.0 + size.width + 4.0, 3.0));
    let first = (one_line.frame().size.height + size.height) / 2.0;
    icon.setFrameOrigin(NSPoint::new(14.0, 3.0 + text.height - first));
    let whole = NSSize::new(
        14.0 + size.width + 4.0 + text.width + 12.0,
        text.height + 6.0,
    );
    let view = NSView::initWithFrame(NSView::alloc(main), NSRect::new(NSPoint::ZERO, whole));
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
