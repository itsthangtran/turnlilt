//! The closed menu has every row that the state wants, in one order. While it is open, each row stays
//! where the user saw it. Otherwise a line that comes or goes would put "Quit Turnlilt" under a
//! pointer that is on its way to "Settings…".
//!
//! An open menu never gains, loses or moves an item, because AppKit then draws wrong titles. Items are
//! only shown, hidden and changed. So the menu ends with hidden spare items for what comes late.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, Message, msg_send};
use objc2_app_kit::{NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};

use super::{Sign, line};
use crate::platform::Timer;

/// Far more than can come late while a user looks at the menu. A row that finds none left shows when
/// the menu opens again.
const SPARES: usize = 24;

/// The words of a row that does nothing.
#[derive(Clone)]
struct Words {
    text: String,
    sign: Option<Sign>,
    /// Drawn by [`line`]. Otherwise it is an ordinary title.
    is_line: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Nowhere,
    Home,
    Spare(usize),
}

struct Row {
    /// Its item in the closed menu.
    home: Retained<NSMenuItem>,
    is_wanted: Cell<bool>,
    /// A command that can no longer run. It keeps its room in the open menu.
    is_gone: Cell<bool>,
    /// The room that it has on the screen, also when it is no longer wanted.
    place: Cell<Place>,
    /// `None` for a command and a separator.
    words: RefCell<Option<Words>>,
    /// What its item says now. Empty for a room without words.
    says: RefCell<String>,
}

pub struct Rows {
    menu: Retained<NSMenu>,
    rows: RefCell<Vec<Row>>,
    spares: RefCell<Vec<Retained<NSMenuItem>>>,
    used: Cell<usize>,
    is_open: Cell<bool>,
    /// What the user saw may differ from the closed menu.
    is_changed: Cell<bool>,
    tidies: RefCell<Option<Timer>>,
    main: MainThreadMarker,
}

impl Rows {
    pub fn new(menu: Retained<NSMenu>, main: MainThreadMarker) -> Self {
        Self {
            menu,
            rows: RefCell::default(),
            spares: RefCell::default(),
            used: Cell::new(0),
            is_open: Cell::new(false),
            is_changed: Cell::new(false),
            tidies: RefCell::default(),
            main,
        }
    }

    /// Adds an item below the ones before it.
    pub fn add(&self, item: &NSMenuItem) {
        self.menu.addItem(item);
        let has_words = item.action().is_none() && !item.isSeparatorItem() && !item.hasSubmenu();
        let title = item.title().to_string();
        self.rows.borrow_mut().push(Row {
            home: item.retain(),
            is_wanted: Cell::new(true),
            is_gone: Cell::new(false),
            place: Cell::new(Place::Home),
            words: RefCell::new(has_words.then(|| Words {
                text: title.clone(),
                sign: None,
                is_line: false,
            })),
            says: RefCell::new(title),
        });
    }

    /// Call it after the last [`Self::add`].
    pub fn add_spares(&self) {
        for _ in 0..SPARES {
            let spare = NSMenuItem::new(self.main);
            spare.setHidden(true);
            self.menu.addItem(&spare);
            self.spares.borrow_mut().push(spare);
        }
    }

    /// The user opened the menu on the screen.
    pub fn opened(&self) {
        self.arrange();
        self.is_open.set(true);
        self.is_changed.set(true);
    }

    /// The closed menu is whole again a moment later, because AppKit may still ask the item that the
    /// user chose for its action.
    pub fn closed(self: &Rc<Self>) {
        self.is_open.set(false);
        let rows = Rc::downgrade(self);
        let tidies = Timer::after(self.main, Duration::ZERO, move || {
            if let Some(rows) = rows.upgrade() {
                rows.arrange();
            }
        });
        self.tidies.replace(Some(tidies));
    }

    /// Takes effect with [`Self::arrange`], as everything below.
    pub fn show(&self, item: &NSMenuItem, is_wanted: bool) {
        self.with(item, |row| row.is_wanted.set(is_wanted));
    }

    pub fn say(&self, item: &NSMenuItem, text: Option<&str>) {
        self.set_words(item, text, None, false);
    }

    /// A line that stays readable although it does nothing.
    pub fn say_line(&self, item: &NSMenuItem, text: Option<&str>, sign: Option<Sign>) {
        self.set_words(item, text, sign, true);
    }

    fn set_words(&self, item: &NSMenuItem, text: Option<&str>, sign: Option<Sign>, is_line: bool) {
        self.with(item, |row| {
            row.is_wanted.set(text.is_some());
            if let Some(text) = text {
                row.words.replace(Some(Words {
                    text: text.to_owned(),
                    sign,
                    is_line,
                }));
            }
        });
    }

    fn with(&self, item: &NSMenuItem, then: impl Fn(&Row)) {
        let rows = self.rows.borrow();
        let row = rows.iter().find(|row| &*row.home == item);
        then(row.expect("an item of this menu"));
    }

    pub fn arrange(&self) {
        let rows = self.rows.borrow();
        if self.is_open.get() {
            rows.iter().for_each(|row| self.keep_in_place(row));
            return;
        }
        if self.is_changed.take() {
            for spare in self.spares.borrow().iter().take(self.used.take()) {
                spare.setHidden(true);
                spare.setView(None);
                // SAFETY: an item without an action does nothing.
                unsafe { spare.setAction(None) };
            }
            for row in rows.iter() {
                if row.is_gone.take() {
                    row.home.setEnabled(true);
                }
                if let Place::Spare(_) = row.place.get() {
                    row.says.borrow_mut().clear();
                }
            }
        }
        for row in rows.iter() {
            let is_wanted = row.is_wanted.get();
            row.place.set(if is_wanted {
                Place::Home
            } else {
                Place::Nowhere
            });
            if is_wanted {
                self.write(row, &row.home);
            }
            row.home.setHidden(!is_wanted);
        }
    }

    /// For the open menu: what goes leaves its room empty, and what comes stands below the last row.
    fn keep_in_place(&self, row: &Row) {
        let is_wanted = row.is_wanted.get();
        let item = match row.place.get() {
            Place::Nowhere if is_wanted && !row.home.isSeparatorItem() => {
                return self.use_spare(row);
            }
            Place::Nowhere => return,
            Place::Home => row.home.clone(),
            Place::Spare(index) => self.spares.borrow()[index].clone(),
        };
        if row.words.borrow().is_none() {
            if row.home.action().is_some() && row.is_gone.replace(!is_wanted) == is_wanted {
                item.setEnabled(is_wanted);
            }
            return;
        }
        if !is_wanted {
            self.blank(row, &item);
        } else if !self.write(row, &item) {
            self.blank(row, &item);
            self.use_spare(row);
        }
    }

    fn use_spare(&self, row: &Row) {
        let index = self.used.get();
        let spares = self.spares.borrow();
        let Some(spare) = spares.get(index) else {
            return row.place.set(Place::Nowhere);
        };
        self.used.set(index + 1);
        let home = &row.home;
        spare.setTitle(&home.title());
        // SAFETY: the same action and target as those of the item it stands in for.
        unsafe {
            spare.setTarget(home.target().as_deref());
            spare.setAction(home.action());
        }
        spare.setTag(home.tag());
        spare.setKeyEquivalent(&home.keyEquivalent());
        spare.setKeyEquivalentModifierMask(home.keyEquivalentModifierMask());
        let is_command = home.action().is_some();
        spare.setEnabled(is_command);
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![&**spare, setAccessibilityEnabled: is_command];
        }
        row.place.set(Place::Spare(index));
        row.says.borrow_mut().clear();
        spare.setView(None);
        self.write(row, spare);
        spare.setHidden(false);
    }

    /// Returns false without a change if the words need a room of another height.
    fn write(&self, row: &Row, item: &NSMenuItem) -> bool {
        let words = row.words.borrow();
        let Some(words) = words.as_ref() else {
            return true;
        };
        if *row.says.borrow() == words.text {
            return true;
        }
        let view = words
            .is_line
            .then(|| line(self.main, &words.text, words.sign));
        let height = |view: &NSView| view.frame().size.height;
        let is_seen = self.is_open.get() && !item.isHidden();
        if is_seen && item.view().as_deref().map(height) != view.as_deref().map(height) {
            return false;
        }
        item.setTitle(&NSString::from_str(&words.text));
        item.setView(view.as_deref());
        read_aloud(item, true);
        row.says.borrow_mut().clone_from(&words.text);
        true
    }

    /// Leaves an empty room of the same height.
    fn blank(&self, row: &Row, item: &NSMenuItem) {
        if row.says.borrow().is_empty() {
            return;
        }
        if let Some(view) = item.view() {
            let size = NSSize::new(0.0, view.frame().size.height);
            let frame = NSRect::new(NSPoint::ZERO, size);
            let empty = NSView::initWithFrame(NSView::alloc(self.main), frame);
            item.setView(Some(&empty));
        }
        item.setTitle(ns_string!(""));
        read_aloud(item, false);
        row.says.borrow_mut().clear();
    }
}

/// Whether assistive technology finds this item.
fn read_aloud(item: &NSMenuItem, reads: bool) {
    // SAFETY: a plain setter.
    unsafe {
        let () = msg_send![item, setAccessibilityElement: reads];
    }
}
