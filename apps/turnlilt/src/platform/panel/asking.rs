use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker};
use objc2_app_kit::NSCellImagePosition;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use turnlilt_core::captions::CaptionId;

use super::parts::{Callback, ClipView, PanelButton, frame_with_margin};
use crate::app::Command;
use crate::panel_content::Content;
use crate::platform::project_menu::ProjectMenu;
use crate::platform::symbol;
use crate::theme::{Palette, Reading};

pub(super) const ROOM: f64 = 34.0;
const GAP_ABOVE: f64 = 6.0;
const AROUND: f64 = 5.0;
const BESIDE: f64 = 10.0;
const BEFORE_THE_PROJECT: f64 = 4.0;
const AROUND_THE_PROJECT: f64 = 6.0;
const MOST_PROJECT_OVER_TEXT: f64 = 150.0;

#[derive(Debug, Clone, Copy)]
pub(super) struct Spot {
    pub id: CaptionId,
    pub top: f64,
    pub bottom: f64,
}

pub(super) struct Asking {
    pub button: Retained<PanelButton>,
    /// The project that the answer comes from.
    pub project: Retained<PanelButton>,
    pub projects: ProjectMenu,
    pub highlight: Retained<ClipView>,
    target: Rc<Cell<Option<CaptionId>>>,
    pointer: Cell<Option<NSPoint>>,
    hovered: Cell<Option<CaptionId>>,
    opened: RefCell<Vec<CaptionId>>,
    spots: RefCell<Vec<Spot>>,
    is_possible: Cell<bool>,
    pub room_below: Cell<f64>,
}

impl Asking {
    /// `choose` opens the menu of the projects.
    pub fn new(main: MainThreadMarker, run: Rc<dyn Fn(Command)>, choose: Callback) -> Self {
        let projects = ProjectMenu::new(main, Rc::clone(&run));
        let project = PanelButton::new(main, "", "Project", choose);
        project.setBordered(false);
        project.setImage(symbol("chevron.down", 9.0).as_deref());
        project.setImagePosition(NSCellImagePosition::ImageTrailing);
        project.setImageHugsTitle(true);
        project.setHidden(true);
        project.set_seen(false);
        project.round(6.0);
        let target = Rc::new(Cell::new(None));
        let held_at = Rc::new(Cell::new(None));
        let pressed = {
            let (target, held_at) = (Rc::clone(&target), Rc::clone(&held_at));
            Box::new(move || {
                let is_same = |it: &CaptionId| held_at.get().is_none_or(|held| held == *it);
                if let Some(sentence) = target.get().filter(is_same) {
                    run(Command::FindAnswer(sentence));
                }
            })
        };
        let button = PanelButton::new(main, "Find Answer", "Find Answer", pressed);
        button.setImage(symbol("magnifyingglass", 12.0).as_deref());
        button.setImagePosition(NSCellImagePosition::ImageLeading);
        button.setHidden(true);
        button.set_seen(false);
        button.round(6.0);
        let held = {
            let target = Rc::clone(&target);
            move |is_down: bool| held_at.set(target.get().filter(|_| is_down))
        };
        let _ = button.ivars().held.set(Box::new(held));
        let highlight = ClipView::new(main);
        highlight.setHidden(true);
        Self {
            button,
            project,
            projects,
            highlight,
            target,
            pointer: Cell::new(None),
            hovered: Cell::new(None),
            opened: RefCell::default(),
            spots: RefCell::default(),
            is_possible: Cell::new(false),
            room_below: Cell::new(f64::INFINITY),
        }
    }

    pub fn buttons(&self) -> [&Retained<PanelButton>; 2] {
        [&self.button, &self.project]
    }

    /// The buttons that assistive technology finds, in their order.
    pub fn offered(&self) -> impl Iterator<Item = Option<Retained<AnyObject>>> {
        let buttons = self.buttons().into_iter().filter(|it| !it.isHidden());
        buttons.map(|it| Some(Retained::clone(it).into()))
    }

    pub fn is_focused(&self) -> bool {
        self.buttons().iter().any(|it| it.ivars().focused.get())
    }

    /// The sentence whose button shows. Another button never comes under a pointer that rests.
    pub fn shown(&self) -> Option<CaptionId> {
        let focused = self.target.get().filter(|_| self.is_focused());
        self.hovered.get().or(focused)
    }

    pub fn room(&self, sentence: CaptionId) -> f64 {
        if self.opened.borrow().contains(&sentence) {
            ROOM
        } else {
            0.0
        }
    }

    pub fn open(&self, sentence: CaptionId) {
        self.opened.borrow_mut().push(sentence);
    }

    /// Follows the pointer, except while it is in the menu. Returns whether it came to another
    /// sentence.
    pub fn point(&self, pointer: Option<NSPoint>) -> bool {
        if self.projects.is_open() {
            return false;
        }
        self.pointer.set(pointer);
        let spots = self.spots.borrow();
        let is_at = |it: &&Spot| {
            let bottom = it.bottom + self.room(it.id) + AROUND;
            pointer.is_some_and(|at| (it.top - AROUND..bottom).contains(&at.y))
        };
        let hovered = spots.iter().find(is_at).map(|it| it.id);
        let hovered = hovered.filter(|_| self.is_possible.get());
        self.hovered.replace(hovered) != hovered
    }

    /// The same after what is under the pointer moved.
    pub fn point_again(&self) -> bool {
        self.point(self.pointer.get())
    }

    /// Takes all the room back. Returns whether there was any.
    pub fn close(&self) -> bool {
        self.pointer.set(None);
        self.hovered.set(None);
        !self.opened.take().is_empty()
    }

    /// Puts the buttons to their sentence, within `top` and `bottom`. Without a pointer they wait
    /// unseen at the newest sentence, for the keyboard and for assistive technology.
    pub fn place(
        &self,
        spots: Vec<Spot>,
        content: &Content,
        (top, bottom): (f64, f64),
        reading: &Reading,
        palette: &Palette,
    ) {
        let is_possible = content.answer.is_possible;
        let find = |id: Option<CaptionId>| spots.iter().find(|it| Some(it.id) == id);
        let shown = find(self.shown()).filter(|_| is_possible);
        let spot = shown.or(spots.last()).filter(|_| is_possible);
        self.is_possible.set(is_possible);
        self.target.set(spot.map(|it| it.id));
        self.button.setHidden(spot.is_none());
        let is_shown = shown.is_some();
        self.button.set_seen(is_shown);
        let project = content.projects.name().filter(|_| spot.is_some());
        self.project.setHidden(project.is_none());
        self.project.set_seen(is_shown);
        if let Some(name) = project {
            self.project.show_project(name, palette.text_secondary);
        }
        self.highlight.setHidden(!is_shown);
        if let Some(spot) = spot {
            let size = self.button.intrinsicContentSize();
            let has_room = self.room(spot.id) > 0.0;
            let (gap, most) = if has_room {
                let left = reading.measure() - size.width - BEFORE_THE_PROJECT;
                (BEFORE_THE_PROJECT, left)
            } else {
                let no_text_shows_between = 0.0;
                (no_text_shows_between, MOST_PROJECT_OVER_TEXT)
            };
            let beside = project.map_or(0.0, |_| {
                let words = self.project.intrinsicContentSize().width;
                (words.ceil() + 2.0 * AROUND_THE_PROJECT).min(most)
            });
            let (x, y) = if has_room {
                (reading.inset, spot.bottom + GAP_ABOVE)
            } else {
                let right = reading.inset + reading.measure() - size.width - beside;
                (right, spot.bottom - size.height)
            };
            let at = NSPoint::new(x, y.min(bottom - size.height).max(top));
            for button in self.buttons() {
                button.paint((!has_room).then(|| palette.card()));
            }
            let visible = NSRect::new(at, size);
            self.button
                .setFrame(frame_with_margin(&self.button, visible));
            let at = NSPoint::new(at.x + size.width + gap, at.y);
            let visible = NSRect::new(at, NSSize::new(beside, size.height));
            self.project
                .setFrame(frame_with_margin(&self.project, visible));
            let from = (spot.top - AROUND).max(top - AROUND);
            let to = (spot.bottom + self.room(spot.id) + AROUND).min(bottom + AROUND);
            let origin = NSPoint::new(reading.inset - BESIDE, from);
            let size = NSSize::new(reading.measure() + 2.0 * BESIDE, (to - from).max(0.0));
            self.highlight.setFrame(NSRect::new(origin, size));
            let ink = rune::Color {
                a: 0.08,
                ..palette.text_primary
            };
            self.highlight.paint(ink, 10.0);
        }
        *self.spots.borrow_mut() = spots;
    }
}
