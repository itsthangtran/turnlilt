use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibilityGroupRole, NSAppearanceCustomization, NSCellImagePosition, NSColor, NSEvent,
    NSEventPhase, NSImageScaling, NSImageView, NSLineBreakMode, NSResponder, NSTextField,
    NSTrackingArea, NSTrackingAreaOptions, NSView, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};

use turnlilt_core::captions::{Caption, CaptionId, Vietnamese};

use super::asking::{self, Asking, Spot};
use super::card::{Card, Look};
use super::parts::{
    Callback, ClipView, PanelButton, TEXT_FIELD_INSET, cell, fade, font, frame_with_margin, height,
    hide_cell_from_accessibility, reduces_motion, styled, text_field,
};
use crate::app::Command;
use crate::caption_scroll::{GAP, Scroll, back_title, total};
use crate::controls::Icon;
use crate::meeting_text::Controls;
use crate::panel_content::{Content, StyleChange, WAITS, larger, percent, smaller};
use crate::platform::observe::Observation;
use crate::platform::{color, symbol};
use crate::theme::{self, Palette, Reading, TypeSize};

const TOP_LINE: f64 = 24.0;
const CAPTION_GAP: f64 = 8.0;
const LANGUAGE_GAP: f64 = 4.0;
const LIVE_SENTENCE_GAP: f64 = 10.0;
const MOST_SPOKEN_ROWS: f64 = 2.0;
const MOST_CAPTION_ROWS: f64 = 14.0;
const MOST_DISPLAY_SHARE: f64 = 0.6;
const BACK_BUTTON_LINE: f64 = 34.0;
const PAGE_SHARE: f64 = 0.8;
const LEAST_PULL: f64 = 8.0;
const POINTS_PER_WHEEL_STEP: f64 = 22.0;
const ICON_ROOM: f64 = 20.0;
const BUTTON_GAP: f64 = 6.0;
const CARD_GAP: f64 = 14.0;
const LEAST_HISTORY_ROWS: f64 = 4.0;

struct Sentence<'a> {
    main: &'a str,
    small: Option<&'a str>,
    awaits_vietnamese: bool,
}

impl Sentence<'_> {
    const fn size(&self, reading: &Reading) -> TypeSize {
        TypeSize {
            medium: !self.awaits_vietnamese,
            ..reading.vietnamese
        }
    }
}

struct Room {
    caption: Arc<Caption>,
    translates: bool,
    main: f64,
    small: f64,
}

impl Room {
    fn height(&self) -> f64 {
        entry_height(self.main, self.small)
    }
}

fn entry_height(main: f64, small: f64) -> f64 {
    let small = if small > 0.0 {
        LANGUAGE_GAP + small
    } else {
        0.0
    };
    main + small + GAP
}

pub struct ViewState {
    style_buttons: [Retained<PanelButton>; 4],
    hide_and_stop: [Retained<PanelButton>; 2],
    dismiss: Retained<PanelButton>,
    earlier: Retained<PanelButton>,
    later: Retained<PanelButton>,
    back: Retained<PanelButton>,
    revision: Rc<Cell<u64>>,
    asking: Asking,
    card: Card,
    card_height: Cell<f64>,
    laying_out: Cell<bool>,
    icon: Retained<NSImageView>,
    microphone: Retained<NSImageView>,
    context: Retained<NSTextField>,
    stage: Retained<ClipView>,
    before: Retained<NSTextField>,
    now: Retained<NSTextField>,
    speaking: Retained<NSTextField>,
    speaking_clip: Retained<ClipView>,
    history_pairs: RefCell<Vec<[Retained<NSTextField>; 2]>>,
    ruler: Retained<NSTextField>,
    rooms: RefCell<HashMap<CaptionId, Room>>,
    scroll: RefCell<Option<Scroll>>,
    history_height: Cell<f64>,
    history_top: Cell<f64>,
    pull: Cell<f64>,
    display_height: Cell<f64>,
    shown: RefCell<Content>,
    palette: Cell<Palette>,
    fitting_height: Cell<f64>,
    top_height: Cell<f64>,
    hovered: Cell<bool>,
    controls_shown: Cell<bool>,
    resize: OnceCell<Callback>,
    attention: OnceCell<Callback>,
    contrast: OnceCell<Observation>,
}

define_class!(
    // SAFETY: the overridden methods keep the contracts of NSView. No Drop implementation.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ViewState]
    #[name = "TurnliltPanelView"]
    pub struct PanelView;

    impl PanelView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let palette = self.ivars().palette.get();
            if let Some(layer) = self.layer() {
                let background = color(self.background(palette));
                layer.setBackgroundColor(Some(&background.CGColor()));
                layer.setBorderColor(Some(&color(palette.text_primary).CGColor()));
                layer.setBorderWidth(palette.outline.into());
            }
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            // SAFETY: the same method of the superclass.
            unsafe {
                let () = msg_send![super(self), layout];
            }
            self.lay_out_top_line();
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            // SAFETY: the same method of the superclass.
            unsafe {
                let () = msg_send![super(self), viewDidChangeEffectiveAppearance];
            }
            self.update_palette();
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, event: &NSEvent) {
            self.set_hovered(true);
            self.point(event);
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.point(event);
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let state = self.ivars();
            let mut by = event.scrollingDeltaY();
            if !event.hasPreciseScrollingDeltas() {
                by *= POINTS_PER_WHEEL_STEP;
            }
            if !self.reads_back() {
                let goes_on_by_itself = event.momentumPhase() != NSEventPhase::None;
                if goes_on_by_itself {
                    return;
                }
                if event.phase() == NSEventPhase::Began {
                    state.pull.set(0.0);
                }
                by = (state.pull.get() + by).max(0.0);
                if by < LEAST_PULL {
                    return state.pull.set(by);
                }
                state.pull.set(0.0);
            }
            if by != 0.0 {
                self.scroll(by);
            }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.set_hovered(false);
        }
    }
);

impl PanelView {
    pub fn new(main: MainThreadMarker, run: Rc<dyn Fn(Command)>) -> Retained<Self> {
        let press = |command| {
            let run = Rc::clone(&run);
            Box::new(move || run(command)) as Callback
        };
        let context = NSTextField::labelWithString(&NSString::new(), main);
        let revision = Rc::new(Cell::new(0));
        let dismiss = {
            let (run, revision) = (Rc::clone(&run), Rc::clone(&revision));
            Box::new(move || run(Command::Dismiss(revision.get()))) as Callback
        };
        let this: Rc<OnceCell<Weak<Self>>> = Rc::default();
        let here = |then: fn(&Self)| {
            let this = Rc::clone(&this);
            Box::new(move || {
                if let Some(view) = this.get().and_then(Weak::load) {
                    then(&view);
                }
            }) as Callback
        };
        let turn = |name, label, then| {
            let button = PanelButton::new(main, "", label, here(then));
            button.setImagePosition(NSCellImagePosition::ImageOnly);
            button.show_symbol(name, label);
            button
        };
        let style = |name, label, change| {
            let button = PanelButton::new(main, "", label, press(Command::ChangeStyle(change)));
            button.setImagePosition(NSCellImagePosition::ImageOnly);
            button.show_symbol(name, label);
            button
        };
        let ivars = ViewState {
            style_buttons: [
                style(
                    "textformat.size.smaller",
                    "Smaller Text",
                    StyleChange::Smaller,
                ),
                style("textformat.size.larger", "Larger Text", StyleChange::Larger),
                style(
                    "circle.lefthalf.filled",
                    "Opacity",
                    StyleChange::NextOpacity,
                ),
                style("character.bubble", "", StyleChange::Vietnamese),
            ],
            hide_and_stop: [
                PanelButton::new(main, "Hide", "Hide Captions", press(Command::Hide)),
                PanelButton::new(main, "Stop", "Stop Meeting", press(Command::Stop)),
            ],
            dismiss: PanelButton::new(main, "Dismiss", "Dismiss", dismiss),
            earlier: turn("chevron.up", "Earlier Sentences", |view| {
                view.turn_page(1.0)
            }),
            later: turn("chevron.down", "Later Sentences", |view| {
                view.turn_page(-1.0)
            }),
            back: PanelButton::new(main, "", "", here(Self::back_to_now)),
            revision,
            asking: Asking::new(main, Rc::clone(&run)),
            card: Card::new(main, Rc::clone(&run), here(Self::lay_out_again)),
            card_height: Cell::new(0.0),
            laying_out: Cell::new(false),
            icon: NSImageView::new(main),
            microphone: NSImageView::new(main),
            context,
            stage: ClipView::new(main),
            before: text_field(main),
            now: text_field(main),
            speaking: text_field(main),
            speaking_clip: ClipView::new(main),
            history_pairs: RefCell::default(),
            ruler: text_field(main),
            rooms: RefCell::default(),
            scroll: RefCell::default(),
            history_height: Cell::new(0.0),
            history_top: Cell::new(0.0),
            pull: Cell::new(0.0),
            display_height: Cell::new(f64::INFINITY),
            shown: RefCell::default(),
            palette: Cell::new(Palette::LIGHT),
            fitting_height: Cell::new(0.0),
            top_height: Cell::new(TOP_LINE),
            hovered: Cell::new(false),
            controls_shown: Cell::new(true),
            resize: OnceCell::new(),
            attention: OnceCell::new(),
            contrast: OnceCell::new(),
        };
        let width = theme::reading(Content::default().style.size).width;
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(width, 0.0));
        // SAFETY: the designated initializer of NSView.
        let view: Retained<Self> =
            unsafe { msg_send![super(Self::alloc(main).set_ivars(ivars)), initWithFrame: frame] };
        let _ = this.set(Weak::from(&*view));
        view.set_up();
        view
    }

    fn set_up(&self) {
        let state = self.ivars();
        self.setWantsLayer(true);
        if let Some(layer) = self.layer() {
            layer.setCornerRadius(theme::RADIUS.into());
        }
        // SAFETY: plain setters with the types that AppKit documents.
        unsafe {
            let () = msg_send![self, setAccessibilityElement: true];
            let () = msg_send![self, setAccessibilityRole: NSAccessibilityGroupRole];
            let () = msg_send![self, setAccessibilityLabel: &*NSString::from_str("Captions")];
        }
        state.context.setFont(Some(&font(theme::CONTEXT_SIZE)));
        state.context.setMaximumNumberOfLines(0);
        for image in [&state.icon, &state.microphone] {
            image.setImageScaling(NSImageScaling::ScaleNone);
        }
        state.microphone.setImage(symbol("mic", 11.0).as_deref());
        // SAFETY: plain setters. The words beside the icon say the same.
        unsafe {
            let () = msg_send![&*state.icon, setAccessibilityElement: false];
            let label = NSString::from_str("Microphone on");
            let () = msg_send![&*state.microphone, setAccessibilityLabel: &*label];
        }
        hide_cell_from_accessibility(&state.icon);
        state.speaking_clip.addSubview(&state.speaking);
        let live: [&NSView; 3] = [&state.before, &state.now, &state.speaking_clip];
        for part in live {
            state.stage.addSubview(part);
        }
        let parts: [&NSView; 7] = [
            &state.icon,
            &state.context,
            &state.microphone,
            &state.asking.highlight,
            &state.stage,
            &state.asking.button,
            &state.card.view,
        ];
        for part in parts {
            self.addSubview(part);
        }
        for button in self.buttons() {
            self.addSubview(button);
        }
        for button in self.buttons().chain([&state.asking.button]) {
            let changed = self.callback(Self::attention_changed);
            let _ = button.ivars().focus_changed.set(changed);
        }
        let changed = self.callback(Self::attention_changed);
        state.card.on_focus(changed.into());
        self.update_controls();
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: the view implements the methods of the owner, and removes the area when it goes.
        unsafe {
            let area = NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(self),
                None,
            );
            self.addTrackingArea(&area);
        }
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: AppKit posts it on the main thread.
        let contrast = unsafe {
            Observation::new(
                &center,
                NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                None,
                self.callback(Self::update_palette),
            )
        };
        let _ = state.contrast.set(contrast);
        self.replace();
        self.update_palette();
    }

    fn callback(&self, then: fn(&Self)) -> Callback {
        let this = Weak::from(self);
        Box::new(move || {
            if let Some(this) = this.load() {
                then(&this);
            }
        })
    }

    pub fn on_resize(&self, resize: impl Fn() + 'static) {
        let _ = self.ivars().resize.set(Box::new(resize));
    }

    pub fn on_attention(&self, changed: impl Fn() + 'static) {
        let _ = self.ivars().attention.set(Box::new(changed));
    }

    /// The user points at the panel or has the keyboard focus in it.
    pub fn has_attention(&self) -> bool {
        self.ivars().hovered.get() || self.has_focus()
    }

    /// Whether a button can get the keyboard focus.
    pub fn set_focusable(&self, focusable: bool) {
        let state = self.ivars();
        for button in self.buttons().chain([&state.asking.button]) {
            button.setRefusesFirstResponder(!focusable);
        }
        state.card.set_focusable(focusable);
    }

    fn has_focus(&self) -> bool {
        let state = self.ivars();
        let mut buttons = self.buttons().chain([&state.asking.button]);
        buttons.any(|button| button.ivars().focused.get()) || state.card.has_focus()
    }

    fn point(&self, event: &NSEvent) {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        if self.ivars().asking.point(Some(at)) {
            self.lay_out_again();
        }
    }

    fn follow_attention(&self) {
        let state = self.ivars();
        if state.laying_out.get() {
            return;
        }
        let asking = &state.asking;
        let is_drawn = asking.button.is_seen();
        let gave_room_back = !self.has_attention() && asking.close();
        if gave_room_back && self.reads_back() {
            self.end_without_room();
        }
        if gave_room_back || asking.shown().is_some() != is_drawn {
            self.lay_out_again();
        }
    }

    fn end_without_room(&self) {
        let state = self.ivars();
        let shown = state.shown.borrow();
        let sentences = &shown.captions.sentences;
        let reading = theme::reading(shown.style.size);
        let top = state.history_top.get();
        let mut heights = |index| self.entry_height(&shown, index);
        let height = state.history_height.get();
        let height = total(sentences.len(), height, &mut heights);
        state.history_height.set(height);
        state.card_height.set(state.card.natural_height());
        let room = self.share_history(&reading, top).0;
        if let Some(scroll) = state.scroll.borrow_mut().as_mut() {
            scroll.scroll(sentences, 0.0, room, &mut heights);
        }
    }

    /// The panel leaves the screen, and the pointer with it.
    pub fn leave(&self) {
        let asking = &self.ivars().asking;
        if asking.close() || asking.button.is_seen() {
            self.lay_out_again();
        }
        self.back_to_now();
    }

    fn lay_out_again(&self) {
        self.replace();
        self.resized();
    }

    /// How far down the panel can reach before it has to move up.
    pub fn set_room_below(&self, room: f64) {
        self.ivars().asking.room_below.set(room);
    }

    fn set_hovered(&self, hovered: bool) {
        self.ivars().hovered.set(hovered);
        self.attention_changed();
    }

    fn attention_changed(&self) {
        self.update_controls();
        self.follow_attention();
        if let Some(changed) = self.ivars().attention.get() {
            changed();
        }
    }

    fn buttons(&self) -> impl Iterator<Item = &Retained<PanelButton>> {
        let state = self.ivars();
        let history = [&state.earlier, &state.later, &state.back, &state.dismiss];
        history
            .into_iter()
            .chain(&state.style_buttons)
            .chain(&state.hide_and_stop)
    }

    fn offered(&self) -> impl DoubleEndedIterator<Item = &Retained<PanelButton>> {
        let state = self.ivars();
        let reads_back = self.reads_back();
        let (has_history, styles, others) = {
            let shown = state.shown.borrow();
            let has_history = !shown.captions.sentences.is_empty();
            let (styles, others) = match shown.controls {
                Controls::Meeting if shown.icon.is_none() && !reads_back => {
                    (4, &state.hide_and_stop[..])
                }
                Controls::Meeting => (0, &state.hide_and_stop[..]),
                Controls::Saving => (0, &state.hide_and_stop[..1]),
                Controls::Outcome => (0, std::slice::from_ref(&state.dismiss)),
            };
            (has_history, styles, others)
        };
        let earlier = has_history.then_some(&state.earlier).into_iter();
        let history = earlier.chain(reads_back.then_some(&state.later));
        history.chain(&state.style_buttons[..styles]).chain(others)
    }

    fn reading(&self) -> Reading {
        theme::reading(self.ivars().shown.borrow().style.size)
    }

    pub fn width(&self) -> f64 {
        self.reading().width
    }

    fn background(&self, palette: Palette) -> rune::Color {
        let workspace = NSWorkspace::sharedWorkspace();
        let solid = workspace.accessibilityDisplayShouldReduceTransparency()
            || workspace.accessibilityDisplayShouldIncreaseContrast();
        palette.background(self.ivars().shown.borrow().style.opacity, solid)
    }

    /// The height of the panel with this content.
    pub fn fitting_height(&self) -> f64 {
        self.ivars().fitting_height.get()
    }

    /// Which state of the meeting the panel shows from now on.
    pub fn set_revision(&self, revision: u64) {
        self.ivars().revision.set(revision);
    }

    pub fn shows(&self, content: &Content) -> bool {
        *self.ivars().shown.borrow() == *content
    }

    /// Returns the content before.
    pub fn show(&self, content: Content) -> Content {
        let state = self.ivars();
        let old = state.shown.replace(content);
        {
            let shown = state.shown.borrow();
            if shown.style != old.style {
                state.rooms.borrow_mut().clear();
            }
            let mut scroll = state.scroll.borrow_mut();
            let meeting_is_over = shown.captions.sentences.is_empty();
            if meeting_is_over {
                *scroll = None;
            } else if let Some(scroll) = scroll.as_mut() {
                let anchor = scroll.anchor();
                let old = state.rooms.borrow().get(&anchor).map(Room::height);
                let old = old.map(|it| it + state.asking.room(anchor));
                let joined = scroll.follow(&shown.captions.sentences);
                if let (Some(old), Some(index)) = (old, joined) {
                    scroll.shift(old - self.entry_height(&shown, index));
                }
            }
        }
        self.replace();
        self.redraw_background();
        self.resized();
        old
    }

    fn redraw_background(&self) {
        self.setNeedsDisplay(true);
    }

    fn replace(&self) {
        let state = self.ivars();
        let is_outer = !state.laying_out.replace(true);
        let card_had_focus = state.card.has_focus();
        self.lay_out_content();
        if is_outer {
            state.laying_out.set(false);
        }
        if card_had_focus
            && !state.card.has_focus()
            && let Some(window) = self.window()
        {
            let next = state.card.first_button();
            let next = next.or_else(|| {
                let find = &state.asking.button;
                (!find.isHidden()).then(|| Retained::clone(find))
            });
            let next = next.as_ref().map(|it| &***it as &NSResponder);
            window.makeFirstResponder(next);
        }
    }

    fn lay_out_content(&self) {
        let state = self.ivars();
        let (shown, palette) = (state.shown.borrow(), state.palette.get());
        let reading = theme::reading(shown.style.size);
        let look = Look {
            size: shown.style.size,
            width: reading.measure(),
            palette,
        };
        let card_height = state.card.show(&shown.answer, look);
        state.card_height.set(card_height);
        let faint = color(palette.faint(shown.style.opacity));
        state
            .context
            .setStringValue(&NSString::from_str(&shown.context));
        let message = shown.icon.is_some();
        state.context.setHidden(shown.context.is_empty());
        let ink = color(palette.text_primary);
        state
            .context
            .setTextColor(Some(if message { &ink } else { &faint }));
        if let Some(cell) = state.context.cell() {
            cell.setWraps(message);
        }
        state.context.setLineBreakMode(if message {
            NSLineBreakMode::ByWordWrapping
        } else {
            NSLineBreakMode::ByTruncatingTail
        });
        state.icon.setHidden(!message);
        if let Some(icon) = shown.icon {
            state.icon.setImage(symbol(icon.symbol(), 12.0).as_deref());
            let tint = match icon {
                Icon::Warning => palette.warning,
                Icon::Error => palette.error,
                Icon::Done => palette.accent,
                Icon::Busy => palette.text_tertiary,
            };
            state.icon.setContentTintColor(Some(&color(tint)));
        }
        state.microphone.setHidden(!shown.microphone);
        state.microphone.setContentTintColor(Some(&faint));
        self.name_style_buttons(&shown);
        for button in self.buttons() {
            let offered = self.offered().any(|it| std::ptr::eq(&**it, &**button));
            button.setHidden(!offered);
        }
        state.back.setHidden(!self.reads_back());
        let lines = if message {
            self.message_height() + 4.0
        } else {
            0.0
        };
        state.top_height.set(lines.max(TOP_LINE));
        self.update_controls();
        let mut voiceover_order = Vec::new();
        if !shown.context.is_empty() {
            voiceover_order.push(cell(&state.context));
        }
        if shown.microphone {
            voiceover_order.push(Some(Retained::clone(&state.microphone).into()));
        }
        voiceover_order.extend(
            self.offered()
                .map(|button| Some(Retained::clone(button).into())),
        );
        let top = reading.top + state.top_height.get();
        let bottom = if self.reads_back() {
            self.lay_out_history(&shown, &reading, top, &mut voiceover_order)
        } else {
            self.lay_out_live(&shown, &reading, top, &mut voiceover_order)
        };
        let card_height = state.card_height.get();
        let bottom = if card_height > 0.0 {
            let origin = NSPoint::new(reading.inset, bottom + CARD_GAP);
            let size = NSSize::new(reading.measure(), card_height);
            state.card.place(NSRect::new(origin, size));
            voiceover_order.push(Some(Retained::clone(&state.card.view).into()));
            bottom + CARD_GAP + card_height
        } else {
            bottom
        };
        state.fitting_height.set(bottom + reading.bottom);
        self.setNeedsLayout(true);
        let children: Vec<Retained<AnyObject>> = voiceover_order.into_iter().flatten().collect();
        let children = NSArray::from_retained_slice(&children);
        // SAFETY: every child is an accessibility element.
        unsafe {
            let () = msg_send![self, setAccessibilityChildren: &*children];
        }
    }

    fn lay_out_live(
        &self,
        shown: &Content,
        reading: &Reading,
        top: f64,
        cells: &mut Vec<Option<Retained<AnyObject>>>,
    ) -> f64 {
        let state = self.ivars();
        let captions = &shown.captions;
        let live = captions.live.clone();
        state.rooms.borrow_mut().retain(|id, _| {
            let sentences = captions.sentences[live.clone()].iter();
            sentences.into_iter().any(|it| it.id == *id)
        });
        for field in state.history_pairs.borrow().iter().flatten() {
            field.setHidden(true);
        }
        let speaking = captions.speaking.as_str();
        state.speaking_clip.setHidden(speaking.is_empty());
        let palette = state.palette.get();
        let width = text_width(reading);
        let mut lines: Vec<(&NSView, f64, Option<CaptionId>)> = Vec::new();
        for (field, back) in [(&state.before, 1), (&state.now, 0)] {
            let index = live.end.checked_sub(back + 1);
            let index = index.filter(|index| live.contains(index));
            field.setHidden(index.is_none());
            let Some(index) = index else { continue };
            let sentence = self.sentence(shown, index);
            let ink = match (back, sentence.awaits_vietnamese) {
                (0, false) => palette.text_primary,
                (0, true) => palette.text_secondary,
                _ => palette.faint(shown.style.opacity),
            };
            let (text, size) = (sentence.main, sentence.size(reading));
            field.setAttributedStringValue(&styled(text, size, &color(ink)));
            cells.push(cell(field));
            let height = self.room(shown, index, false).0;
            lines.push((field, height, Some(captions.sentences[index].id)));
        }
        if !speaking.is_empty() {
            let field = &state.speaking;
            let ink = color(palette.text_secondary);
            field.setAttributedStringValue(&styled(speaking, reading.english, &ink));
            cells.push(cell(field));
            let whole = height(field, width);
            let part = whole.min(MOST_SPOKEN_ROWS * reading.english.line_height);
            let origin = NSPoint::new(0.0, part - whole);
            field.setFrame(NSRect::new(origin, NSSize::new(width, whole)));
            lines.push((&state.speaking_clip, part, None));
        }
        let asking = &state.asking;
        let is_possible = shown.answer.is_possible;
        if lines.is_empty() {
            state.stage.setHidden(true);
            asking.place(Vec::new(), is_possible, (top, top), reading, &palette);
            let card = self.share_room(0.0, 0.0, reading, top, 0.0).1;
            state.card_height.set(card);
            return top;
        }
        let heights = |lines: &[(&NSView, f64, Option<CaptionId>)]| {
            let heights = lines
                .iter()
                .map(|(_, height, id)| height + id.map_or(0.0, |id| asking.room(id)));
            heights.sum::<f64>() + LIVE_SENTENCE_GAP * lines.len().saturating_sub(1) as f64
        };
        let newest = lines.len() - if speaking.is_empty() { 1 } else { 2 }.min(lines.len());
        if let Some(wanted) = asking.shown().filter(|_| is_possible)
            && lines.iter().any(|it| it.2 == Some(wanted))
            && asking.room(wanted) == 0.0
        {
            let whole = heights(&lines) + asking::ROOM;
            let least = heights(&lines[newest..]) + asking::ROOM;
            let (height, card) = self.share_room(whole, least, reading, top, 0.0);
            let card = if card > 0.0 { CARD_GAP + card } else { 0.0 };
            let bottom = top + CAPTION_GAP + height + card + reading.bottom;
            if height >= whole && bottom <= asking.room_below.get() {
                asking.open(wanted);
            }
        }
        let (whole, least) = (heights(&lines), heights(&lines[newest..]));
        let (height, card) = self.share_room(whole, least, reading, top, 0.0);
        state.card_height.set(card);
        let (mut y, mut spots) = (height - whole, Vec::new());
        let start = top + CAPTION_GAP;
        for (view, part, id) in lines {
            let origin = NSPoint::new(0.0, y);
            view.setFrame(NSRect::new(origin, NSSize::new(width, part)));
            if let Some(id) = id {
                spots.push(Spot {
                    id,
                    top: start + y,
                    bottom: start + y + part,
                });
                y += asking.room(id);
            }
            y += part + LIVE_SENTENCE_GAP;
        }
        let bottom = self.set_stage(reading, top, height);
        if asking.place(spots, is_possible, (start, bottom), reading, &palette) {
            cells.push(Some(Retained::clone(&asking.button).into()));
        }
        bottom
    }

    fn share_room(
        &self,
        whole: f64,
        least: f64,
        reading: &Reading,
        top: f64,
        line: f64,
    ) -> (f64, f64) {
        let most = self.most_room_for_captions(reading, top, line);
        let card = self.ivars().card_height.get();
        if card == 0.0 {
            return (whole.min(most), 0.0);
        }
        let most = most - CARD_GAP;
        let least = least.min(whole).min((most / 2.0).round());
        let card = card.min(most - least);
        (whole.min(most - card), card)
    }

    fn lay_out_history(
        &self,
        shown: &Content,
        reading: &Reading,
        top: f64,
        cells: &mut Vec<Option<Retained<AnyObject>>>,
    ) -> f64 {
        let state = self.ivars();
        let (palette, width) = (state.palette.get(), text_width(reading));
        for view in [&*state.before, &*state.now] {
            view.setHidden(true);
        }
        state.speaking_clip.setHidden(true);
        let sentences = &shown.captions.sentences;
        let down = top - state.history_top.replace(top);
        state.history_height.set(state.history_height.get() - down);
        let count = sentences.len();
        let (room, card) = self.share_history(reading, top);
        state.card_height.set(card);
        let mut heights = |index| self.entry_height(shown, index);
        let (asking, is_possible) = (&state.asking, shown.answer.is_possible);
        let (rows, unseen) = {
            let mut scroll = state.scroll.borrow_mut();
            let Some(scroll) = scroll.as_mut() else {
                return top;
            };
            if down != 0.0 {
                scroll.move_edge(sentences, down, &mut heights);
            }
            let mut rows = scroll.rows(sentences, room, &mut heights);
            if let Some(wanted) = asking.shown().filter(|_| is_possible)
                && asking.room(wanted) == 0.0
                && let Some((index, y)) = rows.iter().find(|it| sentences[it.0].id == wanted)
                && y + heights(*index) + asking::ROOM <= room + GAP
            {
                asking.open(wanted);
                rows = scroll.rows(sentences, room, &mut heights);
            }
            (rows, scroll.unseen(count))
        };
        let start = top + CAPTION_GAP;
        let spots = rows.iter().map(|&(index, y)| {
            let id = sentences[index].id;
            let text = self.entry_height(shown, index) - asking.room(id) - GAP;
            Spot {
                id,
                top: start + y,
                bottom: start + y + text,
            }
        });
        let spots = spots.filter(|it| it.bottom > start && it.top < start + room);
        let spots: Vec<_> = spots.collect();
        let mut history_pairs = state.history_pairs.borrow_mut();
        while history_pairs.len() < rows.len() {
            let pair = [(); 2].map(|()| text_field(self.mtm()));
            pair.iter().for_each(|field| state.stage.addSubview(field));
            history_pairs.push(pair);
        }
        for (number, [main, small]) in history_pairs.iter().enumerate() {
            let row = rows.get(number);
            main.setHidden(row.is_none());
            small.setHidden(true);
            let Some(&(index, y)) = row else { continue };
            let sentence = self.sentence(shown, index);
            let (main_room, small_room) = self.room(shown, index, true);
            let faint = palette.faint(shown.style.opacity);
            let inks = if sentence.awaits_vietnamese {
                (palette.text_secondary, faint)
            } else {
                (palette.text_primary, palette.text_secondary)
            };
            let text = styled(sentence.main, sentence.size(reading), &color(inks.0));
            main.setAttributedStringValue(&text);
            let size = NSSize::new(width, main_room);
            main.setFrame(NSRect::new(NSPoint::new(0.0, y), size));
            cells.push(cell(main));
            if let Some(text) = sentence.small {
                small.setHidden(false);
                small.setAttributedStringValue(&styled(text, reading.english, &color(inks.1)));
                let origin = NSPoint::new(0.0, y + main_room + LANGUAGE_GAP);
                small.setFrame(NSRect::new(origin, NSSize::new(width, small_room)));
                cells.push(cell(small));
            }
        }
        let bottom = self.set_stage(reading, top, room);
        if asking.place(spots, is_possible, (start, bottom), reading, &palette) {
            cells.push(Some(Retained::clone(&asking.button).into()));
        }
        state.back.show_title(&back_title(unseen));
        let size = state.back.intrinsicContentSize();
        let origin = NSPoint::new(reading.inset, bottom + (BACK_BUTTON_LINE - size.height));
        let visible = NSRect::new(origin, size);
        state.back.setFrame(frame_with_margin(&state.back, visible));
        cells.push(Some(Retained::clone(&state.back).into()));
        bottom + BACK_BUTTON_LINE
    }

    fn share_history(&self, reading: &Reading, top: f64) -> (f64, f64) {
        let whole = self.ivars().history_height.get().max(0.0);
        let least = LEAST_HISTORY_ROWS * reading.vietnamese.line_height;
        self.share_room(whole, least, reading, top, BACK_BUTTON_LINE)
    }

    fn set_stage(&self, reading: &Reading, top: f64, height: f64) -> f64 {
        let stage = &self.ivars().stage;
        stage.setHidden(false);
        let origin = NSPoint::new(reading.inset - TEXT_FIELD_INSET, top + CAPTION_GAP);
        let size = NSSize::new(text_width(reading), height);
        stage.setFrame(NSRect::new(origin, size));
        top + CAPTION_GAP + height
    }

    fn most_room_for_captions(&self, reading: &Reading, top: f64, line: f64) -> f64 {
        let others = top + CAPTION_GAP + line + reading.bottom;
        let row = reading.vietnamese.line_height;
        let left = self.ivars().display_height.get() * MOST_DISPLAY_SHARE - others;
        left.min(MOST_CAPTION_ROWS * row).max(2.0 * row).round()
    }

    fn sentence<'a>(&self, shown: &'a Content, index: usize) -> Sentence<'a> {
        let caption = &shown.captions.sentences[index];
        let english = caption.english.as_str();
        let translation = caption.translation().filter(|_| shown.style.vietnamese);
        let awaits_vietnamese = shown.captions.translates
            && shown.style.vietnamese
            && caption.vietnamese == Vietnamese::Awaited;
        Sentence {
            main: translation.map_or(english, |text| text.as_str()),
            small: match translation {
                Some(_) => Some(english),
                None => awaits_vietnamese.then_some(WAITS),
            },
            awaits_vietnamese,
        }
    }

    fn room(&self, shown: &Content, index: usize, lists: bool) -> (f64, f64) {
        let state = self.ivars();
        let (captions, reading) = (&shown.captions, theme::reading(shown.style.size));
        let caption = &captions.sentences[index];
        let mut rooms = state.rooms.borrow_mut();
        let known = rooms.get(&caption.id);
        if let Some(known) = known
            && Arc::ptr_eq(&known.caption, caption)
            && known.translates == captions.translates
        {
            return (known.main, known.small);
        }
        let measure = |text: &str, size| {
            state
                .ruler
                .setAttributedStringValue(&styled(text, size, &NSColor::blackColor()));
            height(&state.ruler, text_width(&reading))
        };
        let sentence = self.sentence(shown, index);
        let english = caption.english.as_str();
        let mut main = measure(sentence.main, sentence.size(&reading));
        if sentence.awaits_vietnamese || matches!(caption.vietnamese, Vietnamese::Partial(_)) {
            let expected_vietnamese = measure(english, reading.vietnamese);
            main = main.max(expected_vietnamese);
        }
        let mut small = 0.0;
        if lists && sentence.small.is_some() {
            small = measure(english, reading.english);
        }
        if let Some(known) = known {
            (main, small) = (main.max(known.main), small.max(known.small));
        }
        let old = known.map(Room::height);
        let mut room = Room {
            caption: Arc::clone(caption),
            translates: captions.translates,
            main,
            small,
        };
        let parts = caption.joined.iter().filter_map(|id| rooms.remove(id));
        let parts: f64 = parts.map(|it| it.height()).sum();
        if let Some(old) = old.filter(|_| lists && parts > 0.0) {
            let left = (old + parts - room.height()).max(0.0);
            if sentence.small.is_some() {
                room.small += left;
            } else {
                room.main += left;
            }
        }
        let places = (room.main, room.small);
        rooms.insert(caption.id, room);
        places
    }

    fn entry_height(&self, shown: &Content, index: usize) -> f64 {
        let (main, small) = self.room(shown, index, true);
        let sentence = shown.captions.sentences[index].id;
        entry_height(main, small) + self.ivars().asking.room(sentence)
    }

    /// Whether the user has scrolled up. The meeting goes on, but nothing on the screen moves.
    pub fn reads_back(&self) -> bool {
        self.ivars().scroll.borrow().is_some()
    }

    fn scroll(&self, by: f64) {
        let state = self.ivars();
        let ended = {
            let shown = state.shown.borrow();
            let sentences = &shown.captions.sentences;
            let reading = theme::reading(shown.style.size);
            let top = reading.top + state.top_height.get();
            let is_new = !self.reads_back();
            if sentences.is_empty() || is_new && by <= 0.0 {
                return;
            }
            let has_rooms_for_one_language = is_new;
            if has_rooms_for_one_language {
                state.rooms.borrow_mut().clear();
            }
            let mut heights = |index| self.entry_height(&shown, index);
            let most = self.most_room_for_captions(&reading, top, BACK_BUTTON_LINE);
            let room = total(sentences.len(), most, &mut heights);
            state.history_height.set(room);
            state.history_top.set(top);
            state.card_height.set(state.card.natural_height());
            let room = self.share_history(&reading, top).0;
            let mut scroll = state.scroll.borrow_mut();
            if is_new {
                *scroll = Scroll::at_end(sentences, room, &mut heights);
            }
            let scroll = scroll.as_mut();
            scroll.is_some_and(|it| it.scroll(sentences, by, room, &mut heights) && by < 0.0)
        };
        if ended {
            return self.back_to_now();
        }
        self.replace();
        if state.asking.point_again() {
            self.replace();
        }
        self.resized();
    }

    fn turn_page(&self, direction: f64) {
        let state = self.ivars();
        let page = if self.reads_back() {
            state.history_height.get().max(0.0) * PAGE_SHARE
        } else {
            self.reading().vietnamese.line_height
        };
        self.scroll(direction * page);
    }

    /// Shows the live view again.
    pub fn back_to_now(&self) {
        let state = self.ivars();
        if state.scroll.take().is_none() {
            return;
        }
        state.rooms.borrow_mut().clear();
        let focused_button_goes = [&state.back, &state.later]
            .iter()
            .any(|button| button.ivars().focused.get());
        self.replace();
        if focused_button_goes && let Some(window) = self.window() {
            window.makeFirstResponder(Some(&state.earlier));
        }
        self.resized();
    }

    fn resized(&self) {
        if let Some(resize) = self.ivars().resize.get() {
            resize();
        }
    }

    /// How high the display is on which the panel shows.
    pub fn set_display_height(&self, height: f64) {
        if self.ivars().display_height.replace(height) != height {
            self.replace();
        }
    }

    fn name_style_buttons(&self, shown: &Content) {
        let [down, up, opacity, vietnamese] = &self.ivars().style_buttons;
        down.setEnabled(smaller(shown.style.size).is_some());
        up.setEnabled(larger(shown.style.size).is_some());
        let percent = percent(shown.style.opacity);
        opacity.show_symbol("circle.lefthalf.filled", &format!("Opacity, {percent}"));
        if shown.style.vietnamese {
            vietnamese.show_symbol("character.bubble.fill", "Hide Vietnamese");
        } else {
            vietnamese.show_symbol("character.bubble", "Show Vietnamese");
        }
    }

    fn lay_out_top_line(&self) {
        let (state, reading) = (self.ivars(), self.reading());
        let mut right = self.bounds().size.width - reading.inset;
        if !state.microphone.isHidden() {
            let size = NSSize::new(12.0, TOP_LINE);
            let origin = NSPoint::new(right - size.width, reading.top);
            state.microphone.setFrame(NSRect::new(origin, size));
            right -= 18.0;
        }
        let end = right;
        for button in self.offered().rev() {
            let size = button.intrinsicContentSize();
            right -= size.width;
            let y = reading.top + (TOP_LINE - size.height) / 2.0;
            let visible = NSRect::new(NSPoint::new(right, y), size);
            button.setFrame(frame_with_margin(button, visible));
            right -= BUTTON_GAP;
        }
        if state.shown.borrow().icon.is_some() {
            return self.lay_out_message();
        }
        let uncovered_end = if state.controls_shown.get() {
            right
        } else {
            end
        };
        let height = state.context.intrinsicContentSize().height;
        state.context.setFrame(NSRect::new(
            NSPoint::new(
                reading.inset - TEXT_FIELD_INSET,
                reading.top + (TOP_LINE - height) / 2.0,
            ),
            NSSize::new(
                uncovered_end - reading.inset + 2.0 * TEXT_FIELD_INSET,
                height,
            ),
        ));
    }

    fn message_width_beside_controls(&self) -> f64 {
        let buttons = self.offered();
        let widths = buttons.map(|button| button.intrinsicContentSize().width + BUTTON_GAP);
        self.reading().measure() - ICON_ROOM - widths.sum::<f64>()
    }

    fn message_height(&self) -> f64 {
        height(
            &self.ivars().context,
            self.message_width_beside_controls() + 2.0 * TEXT_FIELD_INSET,
        )
    }

    fn lay_out_message(&self) {
        let (state, reading) = (self.ivars(), self.reading());
        let (height, room) = (self.message_height(), state.top_height.get());
        let y = reading.top + (room - height) / 2.0;
        state.context.setFrame(NSRect::new(
            NSPoint::new(reading.inset + ICON_ROOM - TEXT_FIELD_INSET, y),
            NSSize::new(
                self.message_width_beside_controls() + 2.0 * TEXT_FIELD_INSET,
                height,
            ),
        ));
        let first_line = if room > TOP_LINE {
            y - 5.0
        } else {
            reading.top
        };
        state.icon.setFrame(NSRect::new(
            NSPoint::new(reading.inset - 1.0, first_line),
            NSSize::new(16.0, TOP_LINE),
        ));
    }

    fn update_palette(&self) {
        let palette = crate::platform::palette(&self.effectiveAppearance());
        if palette != self.ivars().palette.get() {
            self.ivars().palette.set(palette);
            self.replace();
        }
        self.redraw_background();
    }

    fn update_controls(&self) {
        let state = self.ivars();
        let focused = self.has_focus();
        let outcome = state.shown.borrow().controls == Controls::Outcome;
        let show = state.hovered.get() || focused || outcome;
        if show == state.controls_shown.get() {
            return;
        }
        state.controls_shown.set(show);
        self.setNeedsLayout(true);
        let alpha = if show { 1.0 } else { 0.0 };
        let animated = self.window().is_some_and(|window| window.isVisible()) && !reduces_motion();
        let back: *const PanelButton = &*state.back;
        for button in self.buttons().filter(|it| !std::ptr::eq(&***it, back)) {
            if animated {
                fade(button, alpha, 0.12);
            } else {
                button.setAlphaValue(alpha);
            }
        }
    }
}

fn text_width(reading: &Reading) -> f64 {
    reading.measure() + 2.0 * TEXT_FIELD_INSET
}
