//! The menu bar item and its menu, in AppKit. Rune's tray has no line that is readable but not an
//! action (ADR-012). Order and words follow
//! docs/design/design-system/components/Native/README.md.
//!
//! An open menu stays as the user saw it. Otherwise a line that comes or goes would put "Quit
//! Turnlilt" under a pointer that is on its way to "Settings…". The core refuses what is out of date.
#![allow(unsafe_code)] // AppKit targets, actions and views that objc2 cannot check

use std::cell::Cell;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSCellImagePosition, NSEventModifierFlags, NSFont, NSImageView, NSMenu,
    NSMenuDidBeginTrackingNotification, NSMenuDidEndTrackingNotification, NSMenuItem, NSStatusBar,
    NSStatusItem, NSTextField, NSVariableStatusItemLength, NSView,
};
use objc2_foundation::{NSNotificationCenter, NSObject, NSPoint, NSRect, NSSize, NSString};
use rune::Color;
use turnlilt_core::{Presentation, Shortcut};

use super::panel::announce;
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
    /// It warns below Start.
    warns: Cell<bool>,
    /// The user sees the menu.
    is_open: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TargetState]
    struct Target;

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
        self.ivars().is_open.set(true);
        (self.ivars().run)(Command::MenuOpens);
    }

    fn closed(&self) {
        let state = self.ivars();
        if state.is_open.take() {
            (state.run)(Command::MenuCloses);
            if state.says_saved.get() {
                (state.run)(Command::Dismiss(state.revision.get())); // the user has read it
            }
        }
    }
}

/// What an item does, and its title. The item's tag is the index.
const COMMANDS: [(Command, &str); SAMPLE + 7] = [
    (Command::Fix, "Fix…"),
    (Command::Dismiss(0), "Dismiss"),
    (Command::Start, "Start Meeting"),
    (Command::Stop, "Stop Meeting"),
    (Command::AskToSwitch, ""),
    (Command::KeepRecording, "Keep Recording"),
    (Command::Hide, "Hide Captions"),
    (Command::Show, "Show Captions"),
    (Command::OpenNote, "Open Note"),
    (Command::OpenLibrary, "Open Turnlilt"),
    (Command::Settings, "Settings…"),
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
    (
        Command::Sample(SampleAction::BreakTranslation),
        "Break Translation",
    ),
    (
        Command::Sample(SampleAction::RepairTranslation),
        "Repair Translation",
    ),
];
/// The first command of the menu that stands in for a call.
const SAMPLE: usize = 11;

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
    /// The profile is open, so the Library and Settings have something to show.
    pub is_open: bool,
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
    /// Only a menu that the user opens on the screen posts these. A delegate would also hear of a
    /// program that reads the closed menu through accessibility.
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
            warns: Cell::new(false),
            is_open: Cell::new(false),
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
            library,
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
            library,
            settings,
            &this.separators[2],
            &quit,
        ]) {
            this.menu.addItem(item);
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
            is_open: false,
        });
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
        self.render_button(state.glyph);
        let meeting = state.meeting;
        let target = self.target.ivars();
        let speech = meeting.speech.as_ref();
        let warning = speech.filter(|speech| meeting.offers_start && speech.is_warning);
        let warns = warning.is_some();
        if target.is_open.get() {
            // Nobody starts a meeting without this warning. It is there when the menu opens again.
            if let Some(warning) = warning
                && !target.warns.get()
            {
                self.menu.cancelTracking();
                let button = self.item.button(self.main);
                if let Some(window) = button.and_then(|button| button.window()) {
                    announce(&window, &warning.words);
                }
            }
            return;
        }
        target.warns.set(warns);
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
            library,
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
            item.setHidden(!shown);
        }
        if let Some(title) = state.next {
            switch.setTitle(&NSString::from_str(&format!("Switch to {title}…")));
        }
        library.setEnabled(state.is_open);
        settings.setEnabled(state.is_open);
        let key = state
            .shortcut
            .map(|shortcut| shortcut.key.to_ascii_lowercase().to_string());
        hide.setKeyEquivalent(&NSString::from_str(&key.unwrap_or_default()));
        hide.setKeyEquivalentModifierMask(
            state.shortcut.map_or(NSEventModifierFlags::empty(), flags),
        );

        let header = meeting.header.as_deref();
        if let Some(header) = header {
            self.header.setTitle(&NSString::from_str(header));
        }
        self.header.setHidden(header.is_none());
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
        let sign = warning.filter(|_| speech.is_some_and(|speech| speech.is_warning));
        self.say(&lines.speech, speech.map(|it| it.words.as_str()), sign);
        self.say(&lines.keeps, meeting.keeps.as_deref(), None);

        let sample = self.sample.hasSubmenu();
        self.sample.setHidden(!sample);
        self.separators[1].setHidden(!sample);
        self.sample_header
            .setHidden(!sample || !(in_meeting || meeting.offers_stop));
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
        self.separators[0].setHidden(!of_meeting.contains(&true));
    }

    /// A line that stays readable although it does nothing.
    fn say(&self, item: &NSMenuItem, words: Option<&str>, sign: Option<Sign>) {
        if let Some(words) = words
            && item.title().to_string() != words
        {
            item.setTitle(&NSString::from_str(words));
            item.setView(Some(&line(self.main, words, sign)));
        }
        item.setHidden(words.is_none());
    }

    fn render_button(&self, glyph: &Glyph) {
        let Some(button) = self.item.button(self.main) else {
            return;
        };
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
}

type Sign = (&'static str, fn(&Palette) -> Color);
const WARNING: fn(&Palette) -> Color = |palette| palette.warning;
const ERROR: fn(&Palette) -> Color = |palette| palette.error;
const ACCENT: fn(&Palette) -> Color = |palette| palette.accent;

impl Drop for StatusItem {
    fn drop(&mut self) {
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
