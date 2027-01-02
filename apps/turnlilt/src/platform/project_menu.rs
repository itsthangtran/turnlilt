#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSObject, NSPoint};
use turnlilt_core::notes::ProjectId;

use super::menu::item;
use crate::app::Command;
use crate::project_choice::{NO_PROJECT, ProjectChoice};

const GAP_BELOW_THE_BUTTON: f64 = 4.0;

struct TargetState {
    run: Rc<dyn Fn(Command)>,
    offered: RefCell<Vec<Option<ProjectId>>>,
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
            let state = self.ivars();
            let index = usize::try_from(item.tag()).ok();
            let project = index.and_then(|index| state.offered.borrow().get(index).copied());
            if let Some(project) = project {
                (state.run)(Command::ChooseProject(project));
            }
        }
    }
);

pub(super) struct ProjectMenu {
    pub menu: Retained<NSMenu>,
    // Forced by AppKit: menu items do not keep their target alive.
    target: Retained<Target>,
    shown: RefCell<Option<ProjectChoice>>,
    is_open: Cell<bool>,
    main: MainThreadMarker,
}

impl ProjectMenu {
    pub fn new(main: MainThreadMarker, run: Rc<dyn Fn(Command)>) -> Self {
        let menu = NSMenu::new(main);
        menu.setAutoenablesItems(false);
        let target = Target::alloc(main).set_ivars(TargetState {
            run,
            offered: RefCell::default(),
        });
        // SAFETY: NSObject's initializer.
        let target = unsafe { msg_send![super(target), init] };
        Self {
            menu,
            target,
            shown: RefCell::new(None),
            is_open: Cell::new(false),
            main,
        }
    }

    pub fn show(&self, choice: &ProjectChoice) {
        if self.shown.borrow().as_ref() == Some(choice) {
            return;
        }
        self.shown.replace(Some(choice.clone()));
        self.menu.removeAllItems();
        let mut offered = Vec::with_capacity(choice.projects.len() + 1);
        let mut add = |title: &str, project| {
            let item = item(self.main, title, Some(sel!(choose:)), "");
            item.setTag(offered.len() as isize);
            item.setState(if project == choice.chosen {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            // SAFETY: the target implements the action and lives as long as the menu.
            unsafe { item.setTarget(Some(&self.target)) };
            self.menu.addItem(&item);
            offered.push(project);
        };
        add(NO_PROJECT, None);
        if !choice.projects.is_empty() {
            self.menu.addItem(&NSMenuItem::separatorItem(self.main));
        }
        for (id, name) in &choice.projects {
            add(name.as_str(), Some(*id));
        }
        self.target.ivars().offered.replace(offered);
    }

    /// Opens it below this button and returns once it is closed. AppKit neither activates the app nor
    /// gives the window the keyboard for it.
    pub fn open_below(&self, button: &NSView) {
        let y = if button.isFlipped() {
            button.bounds().size.height + GAP_BELOW_THE_BUTTON
        } else {
            -GAP_BELOW_THE_BUTTON
        };
        self.is_open.set(true);
        let at = NSPoint::new(0.0, y);
        self.menu
            .popUpMenuPositioningItem_atLocation_inView(None, at, Some(button));
        self.is_open.set(false);
    }

    pub fn is_open(&self) -> bool {
        self.is_open.get()
    }

    /// Takes the menu off the screen at once.
    pub fn close(&self) {
        if self.is_open() {
            self.menu.cancelTrackingWithoutAnimation();
        }
    }
}
