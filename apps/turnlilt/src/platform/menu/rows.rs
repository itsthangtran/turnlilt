//! Keeps every row of the open menu where the user saw it. Otherwise a line that comes or goes would
//! put "Quit Turnlilt" under a pointer that is on its way to "Settings…".

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, Message, msg_send};
use objc2_app_kit::{NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, ns_string};

use crate::platform::Timer;

/// An item of the menu, whether it is visible or not.
struct Row {
    item: Retained<NSMenuItem>,
    wanted: Cell<bool>,
    /// A command that can no longer run. It keeps its place in the open menu.
    is_gone: Cell<bool>,
}

pub struct Rows {
    menu: Retained<NSMenu>,
    /// In the order of the closed menu.
    rows: RefCell<Vec<Row>>,
    is_open: Cell<bool>,
    /// The open menu has other rows than [`Self::rows`], or in another order.
    is_changed: Cell<bool>,
    tidies: RefCell<Option<Timer>>,
    main: MainThreadMarker,
}

impl Rows {
    pub fn new(menu: Retained<NSMenu>, main: MainThreadMarker) -> Self {
        Self {
            menu,
            rows: RefCell::default(),
            is_open: Cell::new(false),
            is_changed: Cell::new(false),
            tidies: RefCell::default(),
            main,
        }
    }

    pub fn add(&self, item: &NSMenuItem) {
        self.menu.addItem(item);
        self.rows.borrow_mut().push(Row {
            item: item.retain(),
            wanted: Cell::new(true),
            is_gone: Cell::new(false),
        });
    }

    /// The user opened the menu on the screen.
    pub fn opened(&self) {
        self.arrange();
        self.is_open.set(true);
    }

    /// The rows go back to their places a moment later, because AppKit may still look up the item that
    /// the user chose.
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

    /// Takes effect with [`Self::arrange`].
    pub fn show(&self, item: &NSMenuItem, wanted: bool) {
        let rows = self.rows.borrow();
        let row = rows.iter().find(|row| &*row.item == item);
        row.expect("an item of this menu").wanted.set(wanted);
    }

    /// Call it before a line gets a view of another height.
    pub fn make_room(&self, item: &NSMenuItem, height: f64) {
        let old = item.view().map(|view| view.frame().size.height);
        if self.is_open.get() && !item.isHidden() && old != Some(height) {
            self.blank_out(item);
        }
    }

    /// In the open menu nothing moves: what goes leaves its room, and what comes stands at the end.
    pub fn arrange(&self) {
        let rows = self.rows.borrow();
        if !self.is_open.get() {
            if self.is_changed.take() {
                self.menu.removeAllItems();
                for row in rows.iter() {
                    self.menu.addItem(&row.item);
                    if row.is_gone.take() {
                        row.item.setEnabled(true);
                    }
                }
            }
            for row in rows.iter() {
                row.item.setHidden(!row.wanted.get());
            }
            return;
        }
        for row in rows.iter() {
            let item = &row.item;
            let is_command = item.action().is_some();
            match (row.wanted.get(), !item.isHidden()) {
                (true, true) => {
                    if row.is_gone.take() {
                        item.setEnabled(true);
                    }
                }
                (false, true) if is_command => {
                    row.is_gone.set(true);
                    item.setEnabled(false);
                    self.is_changed.set(true);
                }
                (false, true) if !item.isSeparatorItem() => self.blank_out(item),
                (true, false) if !item.isSeparatorItem() => {
                    // SAFETY: a plain getter.
                    if unsafe { item.menu() }.is_some() {
                        self.menu.removeItem(item);
                    }
                    self.menu.addItem(item);
                    item.setHidden(false);
                    self.is_changed.set(true);
                }
                _ => {}
            }
        }
    }

    /// Puts an empty row of the same height in place of a line, which leaves the menu.
    fn blank_out(&self, item: &NSMenuItem) {
        let blank = NSMenuItem::new(self.main);
        blank.setTitle(ns_string!(" "));
        blank.setEnabled(false);
        if let Some(view) = item.view() {
            let size = NSSize::new(0.0, view.frame().size.height);
            let frame = NSRect::new(NSPoint::ZERO, size);
            let empty = NSView::initWithFrame(NSView::alloc(self.main), frame);
            blank.setView(Some(&empty));
        }
        // SAFETY: a plain setter. There is nothing to read in this row.
        unsafe {
            let () = msg_send![&*blank, setAccessibilityElement: false];
        }
        let index = self.menu.indexOfItem(item);
        self.menu.insertItem_atIndex(&blank, index);
        self.menu.removeItem(item);
        item.setHidden(true);
        self.is_changed.set(true);
    }
}
