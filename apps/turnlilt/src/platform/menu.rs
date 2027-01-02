#![allow(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSCellImagePosition, NSEventModifierFlags, NSFont, NSImageView, NSMenu,
    NSMenuDidBeginTrackingNotification, NSMenuDidEndTrackingNotification, NSMenuItem, NSStatusBar,
    NSStatusItem, NSTextField, NSVariableStatusItemLength, NSView,
};
use objc2_foundation::{NSNotificationCenter, NSObject, NSPoint, NSRect, NSSize, NSString};
use rune::Color;
use turnlilt_core::{Presentation, Shortcut};

use super::panel::announce;
use super::project_menu::ProjectMenu;
use super::{Observation, Timer, following_appearance, symbol};
use crate::app::Command;
use crate::meeting_text::{EARLIER, Glyph, Menu};
use crate::messages;
use crate::project_choice::{NO_PROJECT, ProjectChoice};
use crate::sample::SampleAction;
use crate::theme::Palette;

const MOST_LINE_WIDTH: f64 = 480.0;

struct TargetState {
    run: Rc<dyn Fn(Command)>,
    revision: Cell<u64>,
    says_saved: Cell<bool>,
    warns_below_start: Cell<bool>,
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
                (state.run)(Command::Dismiss(state.revision.get()));
            }
        }
    }
}

const COMMANDS: [(Command, &str); FIRST_SAMPLE_COMMAND + 7] = [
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
const FIRST_SAMPLE_COMMAND: usize = 11;

/// What the menu shows.
pub struct MenuState<'a> {
    pub meeting: &'a Menu,
    /// The state that `meeting` was made from.
    pub revision: u64,
    pub glyph: &'a Glyph,
    /// The title of the meeting that the user could switch to.
    pub next: Option<&'a str>,
    pub projects: &'a ProjectChoice,
    pub has_note: bool,
    /// What an earlier launch left behind.
    pub earlier: &'a [Option<String>; EARLIER],
    pub presentation: Presentation,
    /// Something captures the screen, so the title names no project, also while the menu is open.
    pub is_shared: bool,
    /// The active Hide shortcut.
    pub shortcut: Option<Shortcut>,
    /// Where the user finds the setting that macOS did not open.
    pub fix_path: Option<&'a str>,
    /// A problem of the app itself. It shows while the meeting has none.
    pub problem: Option<&'a str>,
    /// The profile is open, so the Library and Settings have something to show.
    pub is_open: bool,
}

const LINES_BELOW_START: usize = 2;

struct Lines {
    outcome: Retained<NSMenuItem>,
    problem: Retained<NSMenuItem>,
    detail: Retained<NSMenuItem>,
    lost: Retained<NSMenuItem>,
    silence: Retained<NSMenuItem>,
    notice: Retained<NSMenuItem>,
    hidden: Retained<NSMenuItem>,
    earlier: [Retained<NSMenuItem>; EARLIER],
    speech: Retained<NSMenuItem>,
    keeps: Retained<NSMenuItem>,
}

pub struct StatusItem {
    item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    sample_header: Retained<NSMenuItem>,
    header: Retained<NSMenuItem>,
    lines: Lines,
    project: Retained<NSMenuItem>,
    projects: ProjectMenu,
    commands: [Retained<NSMenuItem>; FIRST_SAMPLE_COMMAND],
    sample: Retained<NSMenuItem>,
    separators: [Retained<NSMenuItem>; 3],
    // Forced by AppKit: menu items and menus do not keep their target alive.
    target: Retained<Target>,
    // Forced by AppKit: a delegate would also hear of a program that reads the closed menu.
    _tracking: [Observation; 2],
    main: MainThreadMarker,
}

impl StatusItem {
    /// `run` is called on the main thread.
    pub fn new(main: MainThreadMarker, run: impl Fn(Command) + 'static) -> Self {
        let menu = NSMenu::new(main);
        menu.setAutoenablesItems(false);
        let run: Rc<dyn Fn(Command)> = Rc::new(run);
        let projects = ProjectMenu::new(main, Rc::clone(&run));
        let project = item(main, NO_PROJECT, None, "");
        project.setSubmenu(Some(&projects.menu));
        let target = Target::alloc(main).set_ivars(TargetState {
            run,
            revision: Cell::new(0),
            says_saved: Cell::new(false),
            warns_below_start: Cell::new(false),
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
                hidden: words(""),
                earlier: std::array::from_fn(|_| words("")),
                speech: words(""),
                keeps: words(""),
            },
            project,
            projects,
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
            &lines.hidden,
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
        // Forced by AppKit: without a target the action goes to the application.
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
        let above = told().take(told().count() - LINES_BELOW_START);
        for item in first.into_iter().chain(above).chain([
            fix,
            dismiss,
            start,
            &this.project,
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
            projects: &ProjectChoice::default(),
            has_note: false,
            earlier: &Default::default(),
            presentation: Presentation::NoMeeting,
            is_shared: false,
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
        for index in FIRST_SAMPLE_COMMAND..COMMANDS.len() {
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
        let title = match state.projects.name() {
            Some(_) if state.is_shared => "Project",
            Some(name) => &format!("Project: {name}"),
            None => NO_PROJECT,
        };
        self.project.setTitle(&NSString::from_str(title));
        let meeting = state.meeting;
        let target = self.target.ivars();
        let speech = meeting.speech.as_ref();
        let warning = speech.filter(|speech| meeting.offers_start && speech.is_warning);
        let warns_below_start = warning.is_some();
        if target.is_open.get() {
            if let Some(warning) = warning
                && !target.warns_below_start.get()
            {
                self.menu.cancelTracking();
                announce(&NSApplication::sharedApplication(self.main), &warning.words);
            }
            return;
        }
        target.warns_below_start.set(warns_below_start);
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
            (&self.project, offers_start || meeting.offers_stop),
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
        self.projects.show(state.projects);
        self.project.setEnabled(state.is_open);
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
        let app_problem = state.problem.filter(|_| meeting.problem.is_none());
        let notice = state.fix_path.or(app_problem);
        let lines = &self.lines;
        self.say(&lines.outcome, meeting.outcome.as_deref(), Some(ending));
        self.say(&lines.problem, meeting.problem.as_deref(), warning);
        self.say(&lines.detail, meeting.detail, None);
        self.say(&lines.lost, meeting.lost, warning);
        self.say(&lines.silence, meeting.silence.as_deref(), None);
        self.say(&lines.notice, notice, warning);
        let for_sharing = state.presentation == Presentation::HiddenForSharing;
        let hidden = for_sharing.then_some(messages::HIDDEN_FOR_SHARING);
        self.say(&lines.hidden, hidden, None);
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

pub(super) fn item(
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

// Forced by AppKit: it dims the title of an item that does nothing, but not a view.
fn line(main: MainThreadMarker, message: &str, sign: Option<Sign>) -> Retained<NSView> {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(message), main);
    label.setFont(Some(&NSFont::menuFontOfSize(0.0)));
    label.setSelectable(false);
    let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(MOST_LINE_WIDTH, f64::MAX));
    let text = label.cell().map(|cell| cell.cellSizeForBounds(bounds));
    let text = text.unwrap_or(NSSize::ZERO);
    label.setFrameSize(text);
    let one_line = NSTextField::labelWithString(&NSString::from_str("X"), main);
    one_line.setFont(Some(&NSFont::menuFontOfSize(0.0)));
    one_line.sizeToFit();
    let icon = NSImageView::new(main);
    let keeps_the_room_of_a_sign = ("exclamationmark.triangle", WARNING);
    let (name, ink) = sign.unwrap_or(keeps_the_room_of_a_sign);
    icon.setImage(symbol(name, NSFont::systemFontSize()).as_deref());
    icon.setContentTintColor(Some(&following_appearance(ink)));
    icon.setHidden(sign.is_none());
    icon.sizeToFit();
    let size = icon.frame().size;
    label.setFrameOrigin(NSPoint::new(14.0 + size.width + 4.0, 3.0));
    let beside_first_line = (one_line.frame().size.height + size.height) / 2.0;
    icon.setFrameOrigin(NSPoint::new(14.0, 3.0 + text.height - beside_first_line));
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
