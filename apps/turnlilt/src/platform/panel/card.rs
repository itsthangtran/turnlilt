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
use turnlilt_core::answers::{
    AnswerProblem, AnswerView, Certainty, Delivery, Facts, SpeakingStyle, Spoken, Wording,
};
use turnlilt_core::session::Source;

use super::parts::{
    ButtonTitle, Callback, ClipView, PROMINENT, PanelButton, TEXT_FIELD_INSET, cell,
    frame_with_margin, height, hide_cell_from_accessibility, natural_width, reduces_motion, styled,
    text_field,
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
const MOST_TALK_ROWS: f64 = 6.0;
const MOST_HEADER_ROWS: u8 = 2;
const STYLES: [(SpeakingStyle, &str); 3] = [
    (SpeakingStyle::Natural, "Natural"),
    (SpeakingStyle::Professional, "Professional"),
    (SpeakingStyle::Casual, "Casual"),
];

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
    talk: Retained<NSScrollView>,
    talk_page: Retained<ClipView>,
    styles_box: Retained<ClipView>,
    spinner: Retained<NSProgressIndicator>,
    show_text: Retained<PanelButton>,
    not_now: Retained<PanelButton>,
    send: Retained<PanelButton>,
    stop: Retained<PanelButton>,
    corner_close: Retained<PanelButton>,
    close: Retained<PanelButton>,
    styles: [Retained<PanelButton>; 3],
    copy: Retained<PanelButton>,
    sources: RefCell<Vec<Retained<PanelButton>>>,
    press: Rc<dyn Fn(Command)>,
    drawn: RefCell<Vec<Retained<NSView>>>,
    seconds: RefCell<Option<Retained<NSTextField>>>,
    shows_text: Rc<Cell<bool>>,
    drawn_text: Cell<bool>,
    shown: RefCell<Option<(AnswerCard, Look)>>,
    natural_height: Cell<f64>,
    focus_changed: RefCell<Option<Rc<dyn Fn()>>>,
    focusable: Cell<bool>,
    main: MainThreadMarker,
}

impl Card {
    /// `resized` is called when the user opens or closes the text that would be sent.
    pub fn new(main: MainThreadMarker, run: Rc<dyn Fn(Command)>, resized: Callback) -> Self {
        let button = |title: &str, label: &str, action| {
            let run = Rc::clone(&run);
            let pressed = Box::new(move || run(Command::Answer(action)));
            PanelButton::new(main, title, label, pressed)
        };
        let shows_text = Rc::new(Cell::new(false));
        let toggle = {
            let shows_text = Rc::clone(&shows_text);
            Box::new(move || {
                shows_text.set(!shows_text.get());
                resized();
            })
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
            talk: scroll_view(main),
            talk_page: ClipView::new(main),
            styles_box: ClipView::new(main),
            spinner: spinner(main),
            show_text: PanelButton::new(main, "", "", toggle),
            not_now: button("Not Now", "Not Now", AnswerAction::NotNow),
            send: button("Send", "Send", AnswerAction::Send),
            stop: button("Stop", "Stop Looking", AnswerAction::Stop),
            corner_close,
            close: button("Close", "Close", AnswerAction::Close),
            styles: STYLES.map(|(style, name)| button(name, name, AnswerAction::Style(style))),
            copy: button("Copy", "Copy Answer", AnswerAction::Copy),
            sources: RefCell::default(),
            press: run,
            drawn: RefCell::default(),
            seconds: RefCell::default(),
            shows_text,
            drawn_text: Cell::new(false),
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
        card.talk.setDocumentView(Some(&card.talk_page));
        let parts: [&NSView; 2] = [&card.talk, &card.spinner];
        for part in parts {
            card.page.addSubview(part);
        }
        card.footer.addSubview(&card.styles_box);
        card.show_text.setBordered(false);
        for button in card.styles.iter().chain([&card.send]) {
            button.setBordered(false);
            button.round(6.0);
        }
        card.header.addSubview(&card.corner_close);
        for button in [&card.show_text, &card.stop] {
            card.page.addSubview(button);
        }
        let below = [&card.not_now, &card.send, &card.close, &card.copy];
        for button in below.into_iter().chain(&card.styles) {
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
        let others = [
            &self.show_text,
            &self.not_now,
            &self.send,
            &self.stop,
            &self.corner_close,
            &self.close,
            &self.copy,
        ];
        others.into_iter().chain(&self.styles)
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
            let is_same_text = self.drawn_text.get() == self.shows_text.get();
            let is_same_note = old.source_missing == card.source_missing;
            let is_same_look = old_look == look && is_same_text;
            (is_same_view, is_same_view && is_same_note && is_same_look)
        });
        if !is_same_view {
            self.shows_text.set(false);
        }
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
        self.drawn_text.set(self.shows_text.get());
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
        let parts: [&NSView; 3] = [&self.styles_box, &self.talk, &self.spinner];
        let is_ready = matches!(card.view, AnswerView::Ready { .. });
        let looks = matches!(card.view, AnswerView::Looking { .. });
        let shown = [
            is_ready,
            self.shows_text.get() && is_open,
            looks && !reduces_motion(),
        ];
        for (part, shown) in parts.into_iter().zip(shown) {
            part.setHidden(!shown);
        }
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
            AnswerView::Consent {
                sentence,
                project,
                talk,
                instruction,
            } => {
                let question = [
                    ("Question", sentence.as_str()),
                    ("Your instruction", instruction.as_str()),
                ];
                self.consent(project.as_str(), talk, &question);
            }
            AnswerView::Looking { project, .. } => {
                self.looking(project.as_str(), card.seconds);
                self.y += EDGE;
            }
            AnswerView::Ready {
                project,
                facts,
                wording,
                next,
                style_failed,
                ..
            } => {
                self.answer(facts, wording, next.is_some());
                self.certainty(facts.certainty, project.as_str());
                self.sources(facts);
                if card.source_missing {
                    self.warning(messages::SOURCE_MISSING);
                }
                if *style_failed {
                    self.warning(messages::STYLE_NOT_CHANGED);
                }
                self.styles(next.unwrap_or(wording.style));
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

    fn consent(&mut self, project: &str, talk: &[Spoken], question: &[(&str, &str)]) {
        let Palette {
            text_primary,
            text_secondary,
            text_tertiary,
            ..
        } = self.palette;
        let body = self.text.body;
        self.line("Send this to Claude?", self.text.title, text_primary);
        self.y += 2.0;
        let column = (body.size * 5.0).round();
        let rest = self.width - column;
        let reads = format!(
            "{project}. Claude reads the files it needs. Files that look like passwords are left out."
        );
        for (name, words) in [
            ("Question", "The sentence you chose"),
            ("Talk", "The last 3 minutes, as text."),
            ("Project", &reads),
            ("Never", "Sound, or the rest of the meeting"),
        ] {
            self.y += ROW_GAP;
            self.words(name, body, text_tertiary, 0.0, column - 4.0);
            let height = self.words(words, body, text_secondary, column, rest);
            if name == "Talk" {
                self.show_text(words, column, rest, height);
                self.talk(talk, question);
            } else {
                self.y += height;
            }
        }
        self.y += 8.0;
        let applies = "Applies until this meeting ends. Each answer still needs your click.";
        self.line(applies, self.text.small, text_tertiary);
        let card = self.card;
        let not_now = card.not_now.intrinsicContentSize();
        let title = ButtonTitle::prominent("Send");
        card.send.show(&title);
        // Forced by AppKit: it draws no bezel color in a window that never becomes key.
        card.send.paint(Some(PROMINENT));
        let send = NSSize::new(title.width() + 24.0, not_now.height);
        let x = self.width - send.width;
        self.put(
            &card.not_now,
            x - ROW_GAP - not_now.width,
            SECTION_GAP,
            not_now,
        );
        self.put(&card.send, x, SECTION_GAP, send);
        self.footer = SECTION_GAP + not_now.height + EDGE;
    }

    fn show_text(&mut self, words: &str, column: f64, rest: f64, height: f64) {
        let (card, body) = (self.card, self.text.body);
        let title = if card.shows_text.get() {
            "Hide text"
        } else {
            "Show text"
        };
        let link = ButtonTitle::link(title, body, self.palette.text_secondary);
        card.show_text.show(&link);
        let size = NSSize::new(link.width(), body.line_height);
        let after = natural_width(&styled(words, body, &NSColor::blackColor())) + 4.0;
        if after + size.width <= rest && height <= body.line_height + 1.0 {
            self.put(&card.show_text, column + after, self.y, size);
            self.y += height;
        } else {
            self.y += height;
            self.put(&card.show_text, column, self.y, size);
            self.y += size.height;
        }
    }

    fn talk(&mut self, talk: &[Spoken], question: &[(&str, &str)]) {
        let card = self.card;
        if !card.shows_text.get() {
            return;
        }
        self.y += ROW_GAP;
        let (body, small) = (self.text.body, self.text.small);
        let (inset, width) = (10.0, self.width - 20.0);
        let mut y = 8.0;
        let said = talk.iter().map(|it| {
            let who = match it.source {
                Source::Microphone => "You",
                Source::SystemAudio => "Others",
            };
            (who, it.text.as_str())
        });
        let question = question.iter().copied().filter(|it| !it.1.is_empty());
        for (who, words) in said.chain(question) {
            for (words, size, ink) in [
                (who, small, self.palette.text_tertiary),
                (words, body, self.palette.text_secondary),
            ] {
                let at = NSRect::new(NSPoint::new(inset, y), NSSize::new(width, 0.0));
                let label = self.label_in(&card.talk_page, words, size, ink, at);
                y += label.frame().size.height;
            }
            y += ROW_GAP;
        }
        let whole = y + 2.0;
        let shown = whole.min(MOST_TALK_ROWS * body.line_height);
        card.talk_page.paint(self.palette.bg_panel, 0.0);
        let size = NSSize::new(self.width, whole);
        card.talk_page.setFrame(NSRect::new(NSPoint::ZERO, size));
        let origin = NSPoint::new(SIDE, self.y);
        let size = NSSize::new(self.width, shown);
        card.talk.setFrame(NSRect::new(origin, size));
        card.talk_page.scrollPoint(NSPoint::ZERO);
        self.y += shown;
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

    fn answer(&mut self, facts: &Arc<Facts>, wording: &Wording, changes: bool) {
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
        let ink = if changes {
            self.palette.text_tertiary
        } else {
            self.palette.text_primary
        };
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

    fn styles(&mut self, chosen: SpeakingStyle) {
        let (card, small) = (self.card, self.text.small);
        let row = small.line_height + 8.0;
        let copy = card.copy.intrinsicContentSize();
        let mut x = 2.0;
        for ((style, name), button) in STYLES.into_iter().zip(&card.styles) {
            let is_chosen = style == chosen;
            let ink = if is_chosen {
                self.palette.text_primary
            } else {
                self.palette.text_tertiary
            };
            let title = ButtonTitle::plain(name, small, ink);
            button.show(&title);
            button.paint(is_chosen.then_some(rune::Color {
                a: 0.14,
                ..self.palette.text_primary
            }));
            // SAFETY: a plain setter.
            unsafe {
                let () = msg_send![&**button, setAccessibilitySelected: is_chosen];
            }
            let width = title.width() + 18.0;
            self.put(button, x, SECTION_GAP + 2.0, NSSize::new(width, row - 4.0));
            x += width;
        }
        let whole = x + 2.0;
        let origin = NSPoint::new(SIDE, SECTION_GAP);
        let size = NSSize::new(whole, row);
        card.styles_box.setFrame(NSRect::new(origin, size));
        card.styles_box.paint(self.palette.bg_panel, 8.0);
        let fits_beside = whole + 8.0 + copy.width <= self.width;
        let (y, bottom) = if fits_beside {
            ((row - copy.height) / 2.0, row)
        } else {
            let y = row + ROW_GAP;
            (y, y + copy.height)
        };
        self.put(&card.copy, self.width - copy.width, SECTION_GAP + y, copy);
        self.footer = SECTION_GAP + bottom + EDGE;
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
