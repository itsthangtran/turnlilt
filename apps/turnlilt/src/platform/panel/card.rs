use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, msg_send};
use objc2_app_kit::{
    NSAccessibilityGroupRole, NSCellImagePosition, NSColor, NSControlSize, NSImageScaling,
    NSImageView, NSLineBreakMode, NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView,
    NSScrollerStyle, NSTextField, NSView,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};
use turnlilt_core::TextSize;
use turnlilt_core::answers::{AnswerProblem, AnswerView, Certainty, Delivery, Facts, Wording};

use super::parts::{
    ButtonTitle, ClipView, PanelButton, TEXT_FIELD_INSET, cell, frame_with_margin, height,
    hide_cell_from_accessibility, natural_width, reduces_motion, styled, text_field,
};
use crate::app::Command;
use crate::messages;
use crate::panel_content::{AnswerAction, AnswerCard};
use crate::platform::{color, symbol};
use crate::theme::{CardText, Palette, RADIUS, TypeSize, card_text};

const SIDE: f64 = 16.0;
const EDGE: f64 = 14.0;
const ROW_GAP: f64 = 6.0;
const SECTION_GAP: f64 = 12.0;
const SIGN_ROOM: f64 = 23.0;
const MOST_HEADER_ROWS: u8 = 2;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Look {
    pub size: TextSize,
    pub width: f64,
    pub palette: Palette,
}

pub(super) struct Card {
    pub view: Retained<ClipView>,
    scroll: Retained<NSScrollView>,
    page: Retained<ClipView>,
    header: Retained<ClipView>,
    footer: Retained<ClipView>,
    header_height: Cell<f64>,
    footer_height: Cell<f64>,
    spinner: Retained<NSProgressIndicator>,
    stop: Retained<PanelButton>,
    corner_close: Retained<PanelButton>,
    close: Retained<PanelButton>,
    copy: Retained<PanelButton>,
    sources: RefCell<Vec<Retained<PanelButton>>>,
    press: Rc<dyn Fn(Command)>,
    drawn: RefCell<Vec<Retained<NSView>>>,
    seconds: RefCell<Option<Retained<NSTextField>>>,
    shown: RefCell<Option<(AnswerCard, Look)>>,
    natural_height: Cell<f64>,
    focus_changed: RefCell<Option<Rc<dyn Fn()>>>,
    focusable: Cell<bool>,
    main: MainThreadMarker,
}

impl Card {
    pub fn new(main: MainThreadMarker, run: Rc<dyn Fn(Command)>) -> Self {
        let button = |title: &str, label: &str, action| {
            let run = Rc::clone(&run);
            let pressed = Box::new(move || run(Command::Answer(action)));
            PanelButton::new(main, title, label, pressed)
        };
        let corner_close = button("", "Close", AnswerAction::Close);
        corner_close.setImagePosition(NSCellImagePosition::ImageOnly);
        corner_close.show_symbol("xmark", "Close");
        corner_close.setBordered(false);
        let card = Self {
            view: ClipView::new(main),
            scroll: scroll_view(main),
            page: ClipView::new(main),
            header: ClipView::new(main),
            footer: ClipView::new(main),
            header_height: Cell::new(0.0),
            footer_height: Cell::new(0.0),
            spinner: spinner(main),
            stop: button("Stop", "Stop Looking", AnswerAction::Stop),
            corner_close,
            close: button("Close", "Close", AnswerAction::Close),
            copy: button("Copy", "Copy Answer", AnswerAction::Copy),
            sources: RefCell::default(),
            press: run,
            drawn: RefCell::default(),
            seconds: RefCell::default(),
            shown: RefCell::default(),
            natural_height: Cell::new(0.0),
            focus_changed: RefCell::default(),
            focusable: Cell::new(true),
            main,
        };
        let parts: [&NSView; 3] = [&card.scroll, &card.header, &card.footer];
        for part in parts {
            card.view.addSubview(part);
        }
        card.scroll.setDocumentView(Some(&card.page));
        card.page.addSubview(&card.spinner);
        card.header.addSubview(&card.corner_close);
        card.page.addSubview(&card.stop);
        for button in [&card.close, &card.copy] {
            card.footer.addSubview(button);
        }
        // SAFETY: plain setters with the types that AppKit documents.
        unsafe {
            let () = msg_send![&*card.view, setAccessibilityElement: true];
            let () = msg_send![&*card.view, setAccessibilityRole: NSAccessibilityGroupRole];
            let () = msg_send![&*card.view, setAccessibilityLabel: &*NSString::from_str("Answer")];
            let () = msg_send![&*card.spinner, setAccessibilityElement: false];
        }
        card.view.setHidden(true);
        card
    }

    fn fixed_buttons(&self) -> impl Iterator<Item = &Retained<PanelButton>> {
        [&self.stop, &self.corner_close, &self.close, &self.copy].into_iter()
    }

    pub fn on_focus(&self, changed: Rc<dyn Fn()>) {
        for button in self.fixed_buttons() {
            let changed = Rc::clone(&changed);
            let _ = button
                .ivars()
                .focus_changed
                .set(Box::new(move || changed()));
        }
        *self.focus_changed.borrow_mut() = Some(changed);
    }

    pub fn has_focus(&self) -> bool {
        let focused = |it: &Retained<PanelButton>| it.ivars().focused.get();
        self.fixed_buttons().any(focused) || self.sources.borrow().iter().any(focused)
    }

    pub fn set_focusable(&self, focusable: bool) {
        self.focusable.set(focusable);
        let sources = self.sources.borrow();
        for button in self.fixed_buttons().chain(&*sources) {
            button.setRefusesFirstResponder(!focusable);
        }
    }

    /// The button that gets the keyboard focus when the focused one went away.
    pub fn first_button(&self) -> Option<Retained<PanelButton>> {
        let mut buttons = self.fixed_buttons().filter(|it| !it.isHidden());
        buttons.next().cloned()
    }

    /// Returns the height that shows all of it. Nothing if the card is closed.
    pub fn show(&self, card: &AnswerCard, look: Look) -> f64 {
        let is_open = card.view != AnswerView::Closed;
        self.view.setHidden(!is_open);
        let old = self.shown.replace(Some((card.clone(), look)));
        let (is_same_view, is_same) = old.map_or((false, false), |(old, old_look)| {
            let is_same_view = old.view == card.view;
            let is_same_note = old.source_missing == card.source_missing;
            (
                is_same_view,
                is_same_view && is_same_note && old_look == look,
            )
        });
        if is_same {
            if let (Some(label), AnswerView::Looking { project, .. }) =
                (&*self.seconds.borrow(), &card.view)
            {
                let words = looking(project.as_str(), card.seconds);
                let (size, ink) = (card_text(look.size).body, look.palette.text_secondary);
                label.setAttributedStringValue(&styled(&words, size, &color(ink)));
            }
            return self.natural_height.get();
        }
        for old in self.drawn.take() {
            old.removeFromSuperview();
        }
        self.seconds.take();
        let mut page = Page::new(self, look);
        let height = if is_open { page.draw(card) } else { 0.0 };
        let Page {
            used,
            children,
            header,
            footer,
            ..
        } = page;
        self.header_height.set(header);
        self.footer_height.set(footer);
        let sources = self.sources.borrow();
        for button in self.fixed_buttons().chain(&*sources) {
            button.setHidden(!used.iter().any(|it| std::ptr::eq(&**it, &**button)));
        }
        let looks = matches!(card.view, AnswerView::Looking { .. });
        self.spinner.setHidden(!looks || reduces_motion());
        // SAFETY: a plain method that takes any sender.
        unsafe {
            if looks {
                self.spinner.startAnimation(None);
            } else {
                self.spinner.stopAnimation(None);
            }
        }
        let children = NSArray::from_retained_slice(&children);
        // SAFETY: every child is an accessibility element.
        unsafe {
            let () = msg_send![&*self.view, setAccessibilityChildren: &*children];
        }
        let palette = look.palette;
        let edge = if palette.outline > 0.0 { 1.0 } else { 0.14 };
        let edge = rune::Color {
            a: edge,
            ..palette.text_primary
        };
        self.view.paint(palette.card(), RADIUS.into());
        self.view.outline(edge, f64::from(palette.outline).max(0.5));
        let size = NSSize::new(look.width, height);
        self.page.setFrame(NSRect::new(NSPoint::ZERO, size));
        if !is_same_view {
            self.page.scrollPoint(NSPoint::ZERO);
        }
        let height = header + height + footer;
        self.natural_height.set(height);
        height
    }

    /// The height that shows all of it.
    pub fn natural_height(&self) -> f64 {
        self.natural_height.get()
    }

    /// A lower card than its content scrolls. Its buttons stay where they can be seen.
    pub fn place(&self, frame: NSRect) {
        self.view.setFrame(frame);
        let NSSize { width, height } = frame.size;
        let (header, footer) = (self.header_height.get(), self.footer_height.get());
        let part = |y, height| NSRect::new(NSPoint::new(0.0, y), NSSize::new(width, height));
        self.header.setFrame(part(0.0, header));
        self.footer.setFrame(part(height - footer, footer));
        let inside = part(header, (height - header - footer).max(0.0));
        if self.scroll.frame() != inside {
            self.scroll.setFrame(inside);
            if frame.size.height < self.natural_height.get() {
                self.scroll.flashScrollers();
            }
        }
    }

    fn source(&self, index: usize) -> Retained<PanelButton> {
        let mut sources = self.sources.borrow_mut();
        while sources.len() <= index {
            let (run, action) = (Rc::clone(&self.press), AnswerAction::Source(sources.len()));
            let pressed = Box::new(move || run(Command::Answer(action)));
            let button = PanelButton::new(self.main, "", "", pressed);
            button.setBordered(false);
            button.setRefusesFirstResponder(!self.focusable.get());
            if let Some(cell) = button.cell() {
                cell.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
            }
            if let Some(changed) = self.focus_changed.borrow().clone() {
                let _ = button
                    .ivars()
                    .focus_changed
                    .set(Box::new(move || changed()));
            }
            self.page.addSubview(&button);
            sources.push(button);
        }
        Retained::clone(&sources[index])
    }
}

struct Page<'a> {
    card: &'a Card,
    palette: Palette,
    text: CardText,
    width: f64,
    y: f64,
    header: f64,
    footer: f64,
    used: Vec<Retained<PanelButton>>,
    children: Vec<Retained<AnyObject>>,
}

impl<'a> Page<'a> {
    fn new(card: &'a Card, look: Look) -> Self {
        Self {
            card,
            palette: look.palette,
            text: card_text(look.size),
            width: look.width - 2.0 * SIDE,
            y: EDGE,
            header: 0.0,
            footer: 0.0,
            used: Vec::new(),
            children: Vec::new(),
        }
    }

    fn draw(&mut self, card: &AnswerCard) -> f64 {
        match &card.view {
            AnswerView::Closed => {}
            AnswerView::Looking { project, .. } => {
                self.looking(project.as_str(), card.seconds);
                self.y += EDGE;
            }
            AnswerView::Ready {
                project,
                facts,
                wording,
                ..
            } => {
                self.answer(facts, wording);
                self.certainty(facts.certainty, project.as_str());
                self.sources(facts);
                if card.source_missing {
                    self.warning(messages::SOURCE_MISSING);
                }
                self.copy();
            }
            AnswerView::Stopped { delivery, .. } => self.ended(None, *delivery),
            AnswerView::Failed {
                problem, delivery, ..
            } => self.ended(Some(*problem), *delivery),
        }
        self.y
    }

    fn label_in(
        &mut self,
        parent: &NSView,
        words: &str,
        size: TypeSize,
        ink: rune::Color,
        at: NSRect,
    ) -> Retained<NSTextField> {
        let label = text_field(self.card.main);
        label.setAttributedStringValue(&styled(words, size, &color(ink)));
        let width = at.size.width + 2.0 * TEXT_FIELD_INSET;
        let origin = NSPoint::new(at.origin.x - TEXT_FIELD_INSET, at.origin.y);
        let height = height(&label, width);
        label.setFrame(NSRect::new(origin, NSSize::new(width, height)));
        parent.addSubview(&label);
        self.card
            .drawn
            .borrow_mut()
            .push(Retained::clone(&label).into_super().into_super());
        self.children.extend(cell(&label));
        label
    }

    fn words(&mut self, words: &str, size: TypeSize, ink: rune::Color, x: f64, width: f64) -> f64 {
        let card = self.card;
        let at = NSRect::new(NSPoint::new(SIDE + x, self.y), NSSize::new(width, 0.0));
        let label = self.label_in(&card.page, words, size, ink, at);
        label.frame().size.height
    }

    fn line(&mut self, words: &str, size: TypeSize, ink: rune::Color) {
        self.y += self.words(words, size, ink, 0.0, self.width);
    }

    fn put(&mut self, button: &Retained<PanelButton>, x: f64, y: f64, size: NSSize) {
        let visible = NSRect::new(NSPoint::new(SIDE + x, y), size);
        button.setFrame(frame_with_margin(button, visible));
        self.children.push(Retained::clone(button).into());
        self.used.push(Retained::clone(button));
    }

    fn sign(&mut self, name: &str, ink: rune::Color, row: f64) {
        let image = NSImageView::new(self.card.main);
        image.setImage(symbol(name, 13.0).as_deref());
        image.setImageScaling(NSImageScaling::ScaleNone);
        image.setContentTintColor(Some(&color(ink)));
        hide_cell_from_accessibility(&image);
        let origin = NSPoint::new(SIDE, self.y);
        image.setFrame(NSRect::new(origin, NSSize::new(16.0, row)));
        self.card.page.addSubview(&image);
        let view = image.into_super().into_super();
        self.card.drawn.borrow_mut().push(view);
    }

    fn signed(&mut self, sign: &str, words: &str, ink: rune::Color) {
        let size = self.text.small;
        self.sign(sign, ink, size.line_height);
        self.y += self.words(words, size, ink, SIGN_ROOM, self.width - SIGN_ROOM);
    }

    fn looking(&mut self, project: &str, seconds: u64) {
        let card = self.card;
        let (body, ink) = (self.text.body, self.palette.text_secondary);
        let stop = card.stop.intrinsicContentSize();
        let width = self.width - SIGN_ROOM - stop.width - 8.0;
        let top = self.y;
        let text_top = top + ((stop.height - body.line_height) / 2.0).max(0.0);
        self.y = text_top;
        if reduces_motion() {
            self.sign("magnifyingglass", ink, body.line_height);
        } else {
            let y = text_top + (body.line_height - 16.0) / 2.0;
            let size = NSSize::new(16.0, 16.0);
            card.spinner
                .setFrame(NSRect::new(NSPoint::new(SIDE, y), size));
        }
        let at = NSPoint::new(SIDE + SIGN_ROOM, text_top);
        let at = NSRect::new(at, NSSize::new(width, 0.0));
        let words = looking(project, seconds);
        let label = self.label_in(&card.page, &words, body, ink, at);
        let text_bottom = text_top + label.frame().size.height;
        *card.seconds.borrow_mut() = Some(label);
        self.put(&card.stop, self.width - stop.width, top, stop);
        self.y = text_bottom.max(top + stop.height);
    }

    fn answer(&mut self, facts: &Arc<Facts>, wording: &Wording) {
        let card = self.card;
        let small = self.text.small;
        let size = NSSize::new(18.0, 18.0);
        let (meant, ink) = (facts.meant.as_str(), self.palette.text_tertiary);
        let at = NSRect::new(
            NSPoint::new(SIDE, EDGE),
            NSSize::new(self.width - 28.0, 0.0),
        );
        let label = self.label_in(&card.header, meant, small, ink, at);
        let most = f64::from(MOST_HEADER_ROWS) * small.line_height;
        let NSRect { origin, size: all } = label.frame();
        if all.height > most {
            label.setMaximumNumberOfLines(MOST_HEADER_ROWS.into());
            if let Some(cell) = label.cell() {
                cell.setTruncatesLastVisibleLine(true);
            }
            label.setToolTip(Some(&NSString::from_str(meant)));
            label.setFrame(NSRect::new(origin, NSSize::new(all.width, most)));
        }
        let middle = EDGE + (small.line_height - size.height) / 2.0;
        card.corner_close.setContentTintColor(Some(&color(ink)));
        self.put(&card.corner_close, self.width - size.width, middle, size);
        self.header = EDGE + all.height.min(most) + 8.0;
        self.y = 0.0;
        let ink = self.palette.text_primary;
        self.line(wording.english.as_str(), self.text.say, ink);
        self.y += 8.0;
        let (meaning, ink) = (self.text.meaning, self.palette.text_secondary);
        self.line(wording.vietnamese.as_str(), meaning, ink);
        self.y += SECTION_GAP;
    }

    fn certainty(&mut self, certainty: Certainty, project: &str) {
        let (sign, ink) = match certainty {
            Certainty::FoundInCode => ("checkmark.circle", self.palette.accent),
            Certainty::NotCertain => ("exclamationmark.triangle", self.palette.warning),
            Certainty::NotFound => ("magnifyingglass", self.palette.text_tertiary),
        };
        self.signed(sign, &messages::certainty(certainty, project), ink);
    }

    fn sources(&mut self, facts: &Facts) {
        if facts.proofs.is_empty() {
            return;
        }
        self.y += ROW_GAP;
        let small = self.text.small;
        let dot = " · ";
        let dot_width = natural_width(&styled(dot, small, &NSColor::blackColor()));
        let mut x = 0.0;
        for (index, proof) in facts.proofs.iter().enumerate() {
            let name = proof.file.file_name().unwrap_or(proof.file.as_os_str());
            let title = format!("{}, line {}", name.to_string_lossy(), proof.line);
            let link = ButtonTitle::link(&title, small, self.palette.accent);
            let width = link.width().min(self.width);
            if x > 0.0 {
                if x + dot_width + width <= self.width {
                    self.words(dot, small, self.palette.text_secondary, x, dot_width);
                    x += dot_width;
                } else {
                    self.y += small.line_height;
                    x = 0.0;
                }
            }
            let button = self.card.source(index);
            button.show(&link);
            let quote = NSString::from_str(proof.quote.as_str());
            button.setToolTip(Some(&quote));
            self.put(&button, x, self.y, NSSize::new(width, small.line_height));
            x += width;
        }
        self.y += small.line_height;
    }

    fn warning(&mut self, words: &str) {
        self.y += ROW_GAP;
        self.signed("exclamationmark.triangle", words, self.palette.warning);
    }

    fn copy(&mut self) {
        let card = self.card;
        let copy = card.copy.intrinsicContentSize();
        self.put(&card.copy, self.width - copy.width, SECTION_GAP, copy);
        self.footer = SECTION_GAP + copy.height + EDGE;
    }

    fn ended(&mut self, problem: Option<AnswerProblem>, delivery: Delivery) {
        let Palette {
            text_primary,
            text_secondary,
            ..
        } = self.palette;
        let body = self.text.body;
        if let Some(problem) = problem {
            self.line(messages::answer_problem(problem), body, text_primary);
            self.y += 4.0;
        }
        self.line(messages::delivery(delivery), body, text_secondary);
        let card = self.card;
        let close = card.close.intrinsicContentSize();
        self.put(&card.close, self.width - close.width, SECTION_GAP, close);
        self.footer = SECTION_GAP + close.height + EDGE;
    }
}

fn looking(project: &str, seconds: u64) -> String {
    format!("Looking in {project}… {seconds} s")
}

fn scroll_view(main: MainThreadMarker) -> Retained<NSScrollView> {
    let view = NSScrollView::new(main);
    view.setDrawsBackground(false);
    view.setHasVerticalScroller(true);
    view.setAutohidesScrollers(true);
    view.setScrollerStyle(NSScrollerStyle::Overlay);
    view
}

fn spinner(main: MainThreadMarker) -> Retained<NSProgressIndicator> {
    let spinner =
        NSProgressIndicator::initWithFrame(NSProgressIndicator::alloc(main), NSRect::ZERO);
    spinner.setStyle(NSProgressIndicatorStyle::Spinning);
    spinner.setControlSize(NSControlSize::Small);
    spinner.setDisplayedWhenStopped(false);
    spinner
}
