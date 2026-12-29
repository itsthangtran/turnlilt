//! Lays out the captions, and what the user must know about the recording. The sizes are the reading
//! sizes of docs/design/design-system/foundations/03-live-typography.md.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibilityButtonRole, NSAccessibilityGroupRole, NSAnimationContext,
    NSAppearanceCustomization, NSBaselineOffsetAttributeName, NSBezelStyle, NSButton,
    NSCellImagePosition, NSColor, NSControlSize, NSEvent, NSEventPhase, NSFont,
    NSFontAttributeName, NSFontWeight, NSFontWeightMedium, NSFontWeightRegular,
    NSForegroundColorAttributeName, NSImageScaling, NSImageView, NSLineBreakMode,
    NSLineBreakStrategy, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextField,
    NSTrackingArea, NSTrackingAreaOptions, NSView, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use objc2_quartz_core::{CAMediaTimingFunction, kCAMediaTimingFunctionEaseOut};

use turnlilt_core::captions::{Caption, CaptionId, Vietnamese};

use crate::app::Command;
use crate::caption_scroll::{GAP, Scroll, back_title, total};
use crate::controls::Icon;
use crate::meeting_text::Controls;
use crate::panel_content::{Content, StyleChange, WAITS, larger, percent, smaller};
use crate::platform::observe::Observation;
use crate::platform::{color, symbol};
use crate::theme::{self, Palette, Reading, TypeSize};

const TOP_LINE: f64 = 24.0;
/// Between the top line and the captions.
const CAPTION_GAP: f64 = 8.0;
/// Between English and Vietnamese.
const LANGUAGE_GAP: f64 = 4.0;
/// Between two sentences of the live view.
const SENTENCE_GAP: f64 = 10.0;
/// What is being said shows only its newest rows.
const SPOKEN_ROWS: f64 = 2.0;
/// The captions are never higher than so many rows of Vietnamese.
const MOST_ROWS: f64 = 14.0;
/// The panel is never higher than this share of the display.
const DISPLAY_SHARE: f64 = 0.6;
/// The line of the button under the history.
const BACK_LINE: f64 = 34.0;
/// The share of the view that the buttons for earlier and later sentences move by.
const PAGE: f64 = 0.8;
/// A finger that only rests on the trackpad does not leave the live view.
const PULL: f64 = 8.0;
/// What a wheel with steps moves in one of them.
const WHEEL_STEP: f64 = 22.0;
/// The sign before a message, with the space after it.
const ICON_WIDTH: f64 = 20.0;
const BUTTON_GAP: f64 = 6.0;

type Callback = Box<dyn Fn()>;

struct ButtonState {
    pressed: Callback,
    /// The keyboard focus of Full Keyboard Access or VoiceOver. It does not need a key window.
    focused: Cell<bool>,
    focus_changed: OnceCell<Callback>,
}

define_class!(
    // SAFETY: the overridden methods keep the contracts of NSButton. No Drop implementation.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ButtonState]
    #[name = "TurnliltPanelButton"]
    struct PanelButton;

    /// A button that works on the first click in a panel that never becomes key.
    impl PanelButton {
        #[unsafe(method(press:))]
        fn press(&self, _sender: Option<&AnyObject>) {
            (self.ivars().pressed)();
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_press(&self) -> bool {
            // SAFETY: the button itself is a valid sender.
            unsafe { self.performClick(None) };
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: the same method of the superclass.
            let focused = unsafe { msg_send![super(self), becomeFirstResponder] };
            self.set_focused(focused);
            focused
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            self.set_focused(false);
            // SAFETY: the same method of the superclass.
            unsafe { msg_send![super(self), resignFirstResponder] }
        }
    }
);

impl PanelButton {
    fn new(main: MainThreadMarker, title: &str, label: &str, pressed: Callback) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(ButtonState {
            pressed,
            focused: Cell::new(false),
            focus_changed: OnceCell::new(),
        });
        // SAFETY: the designated initializer of NSView.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setTitle(&NSString::from_str(title));
        this.setBezelStyle(NSBezelStyle::Push);
        this.setControlSize(NSControlSize::Regular);
        // The button itself, because its cell cannot take the focus of assistive technology.
        hide_cell(&this);
        // SAFETY: plain setters. The target is the button itself, which AppKit does not retain.
        unsafe {
            let () = msg_send![&*this, setAccessibilityElement: true];
            let () = msg_send![&*this, setAccessibilityRole: NSAccessibilityButtonRole];
            let () = msg_send![&*this, setAccessibilityLabel: &*NSString::from_str(label)];
            this.setTarget(Some(&this));
            this.setAction(Some(sel!(press:)));
        }
        this
    }

    /// A button without words: a symbol, and its name for VoiceOver and the pointer.
    fn show(&self, name: &str, label: &str) {
        self.setImage(symbol(name, 12.0).as_deref());
        let label = NSString::from_str(label);
        self.setToolTip(Some(&label));
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![self, setAccessibilityLabel: &*label];
        }
    }

    /// A button with these words, also for VoiceOver.
    fn name(&self, title: &str) {
        let title = NSString::from_str(title);
        self.setTitle(&title);
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![self, setAccessibilityLabel: &*title];
        }
    }

    fn set_focused(&self, focused: bool) {
        self.ivars().focused.set(focused);
        if let Some(changed) = self.ivars().focus_changed.get() {
            changed();
        }
    }
}

define_class!(
    // SAFETY: the overridden method keeps the contract of NSView. No Drop implementation.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TurnliltClipView"]
    struct ClipView;

    /// Cuts off what is outside of it. Its content goes from the top down, like in the panel.
    impl ClipView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl ClipView {
    fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(());
        // SAFETY: the designated initializer of NSView.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setClipsToBounds(true);
        this
    }
}

/// What shows of one sentence.
struct Sentence<'a> {
    /// The Vietnamese, or the English in its place.
    main: &'a str,
    /// Under it in the history.
    small: Option<&'a str>,
    /// The Vietnamese is still to come.
    waits: bool,
}

impl Sentence<'_> {
    /// English that only stands in for Vietnamese is not emphasized.
    const fn size(&self, reading: &Reading) -> TypeSize {
        TypeSize {
            medium: !self.waits,
            ..reading.vietnamese
        }
    }
}

/// The measured heights of a sentence.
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

/// The height of a sentence in the list, with the space below it.
fn entry_height(main: f64, small: f64) -> f64 {
    let small = if small > 0.0 {
        LANGUAGE_GAP + small
    } else {
        0.0
    };
    main + small + GAP
}

pub struct ViewState {
    /// Smaller, larger, opacity and Vietnamese.
    style: [Retained<PanelButton>; 4],
    /// Hide and Stop.
    meeting: [Retained<PanelButton>; 2],
    dismiss: Retained<PanelButton>,
    /// For the history without a pointer.
    earlier: Retained<PanelButton>,
    later: Retained<PanelButton>,
    back: Retained<PanelButton>,
    /// The state of the meeting that is on the screen, for Dismiss.
    revision: Rc<Cell<u64>>,
    icon: Retained<NSImageView>,
    microphone: Retained<NSImageView>,
    context: Retained<NSTextField>,
    /// The part of the panel with the captions.
    stage: Retained<ClipView>,
    /// The live view. They stay the same objects while their words change, so that VoiceOver keeps
    /// its place.
    before: Retained<NSTextField>,
    now: Retained<NSTextField>,
    speaking: Retained<NSTextField>,
    speaking_clip: Retained<ClipView>,
    /// The history: both texts of each sentence on the screen.
    pairs: RefCell<Vec<[Retained<NSTextField>; 2]>>,
    /// Only measures.
    ruler: Retained<NSTextField>,
    rooms: RefCell<HashMap<CaptionId, Room>>,
    /// Where the user reads back. `None` in the live view.
    scroll: RefCell<Option<Scroll>>,
    /// How much of the history shows, and where it starts in the panel. Its end stays in place until
    /// the user scrolls.
    viewport: Cell<f64>,
    history_top: Cell<f64>,
    /// How far the user has pulled in the live view.
    pull: Cell<f64>,
    display_height: Cell<f64>,
    shown: RefCell<Content>,
    palette: Cell<Palette>,
    fitting_height: Cell<f64>,
    /// Higher than one line when a message wraps.
    top_height: Cell<f64>,
    hovered: Cell<bool>,
    controls_shown: Cell<bool>,
    /// Runs after each change, because the panel is as high as its content.
    resize: OnceCell<Callback>,
    /// The user came to the panel or left it.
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
        fn mouse_entered(&self, _event: &NSEvent) {
            self.set_hovered(true);
        }

        /// macOS sends it to the window under the pointer, also when that is never key.
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let state = self.ivars();
            let mut by = event.scrollingDeltaY();
            if !event.hasPreciseScrollingDeltas() {
                by *= WHEEL_STEP;
            }
            if !self.reads_back() {
                // What is left of a movement that ended in the live view does not leave it again.
                if event.momentumPhase() != NSEventPhase::None {
                    return;
                }
                if event.phase() == NSEventPhase::Began {
                    state.pull.set(0.0);
                }
                by = (state.pull.get() + by).max(0.0);
                if by < PULL {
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
            button.show(name, label);
            button
        };
        let style = |name, label, change| {
            let button = PanelButton::new(main, "", label, press(Command::ChangeStyle(change)));
            button.setImagePosition(NSCellImagePosition::ImageOnly);
            button.show(name, label);
            button
        };
        let ivars = ViewState {
            style: [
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
            meeting: [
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
            icon: NSImageView::new(main),
            microphone: NSImageView::new(main),
            context,
            stage: ClipView::new(main),
            before: text_field(main),
            now: text_field(main),
            speaking: text_field(main),
            speaking_clip: ClipView::new(main),
            pairs: RefCell::default(),
            ruler: text_field(main),
            rooms: RefCell::default(),
            scroll: RefCell::default(),
            viewport: Cell::new(0.0),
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
        hide_cell(&state.icon);
        state.speaking_clip.addSubview(&state.speaking);
        let live: [&NSView; 3] = [&state.before, &state.now, &state.speaking_clip];
        for part in live {
            state.stage.addSubview(part);
        }
        let parts: [&NSView; 4] = [&state.icon, &state.context, &state.microphone, &state.stage];
        for part in parts {
            self.addSubview(part);
        }
        for button in self.buttons() {
            self.addSubview(button);
        }
        for button in self.buttons() {
            let changed = self.callback(Self::attention_changed);
            let _ = button.ivars().focus_changed.set(changed);
        }
        self.update_controls();
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: the view implements both methods of the owner, and removes the area when it goes.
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
        for button in self.buttons() {
            button.setRefusesFirstResponder(!focusable);
        }
    }

    fn has_focus(&self) -> bool {
        let mut buttons = self.buttons();
        buttons.any(|button| button.ivars().focused.get())
    }

    fn set_hovered(&self, hovered: bool) {
        self.ivars().hovered.set(hovered);
        self.attention_changed();
    }

    fn attention_changed(&self) {
        self.update_controls();
        if let Some(changed) = self.ivars().attention.get() {
            changed();
        }
    }

    fn buttons(&self) -> impl Iterator<Item = &Retained<PanelButton>> {
        let state = self.ivars();
        let history = [&state.earlier, &state.later, &state.back, &state.dismiss];
        history
            .into_iter()
            .chain(&state.style)
            .chain(&state.meeting)
    }

    /// The buttons in the top line, in reading order. Those for the style, which Settings has too,
    /// leave their room to a message and to the history.
    fn offered(&self) -> impl DoubleEndedIterator<Item = &Retained<PanelButton>> {
        let state = self.ivars();
        let reads_back = self.reads_back();
        let (has_history, styles, others) = {
            let shown = state.shown.borrow();
            let has_history = !shown.captions.sentences.is_empty();
            let (styles, others) = match shown.controls {
                Controls::Meeting if shown.icon.is_none() && !reads_back => (4, &state.meeting[..]),
                Controls::Meeting => (0, &state.meeting[..]),
                Controls::Saving => (0, &state.meeting[..1]),
                Controls::Outcome => (0, std::slice::from_ref(&state.dismiss)),
            };
            (has_history, styles, others)
        };
        let earlier = has_history.then_some(&state.earlier).into_iter();
        let history = earlier.chain(reads_back.then_some(&state.later));
        history.chain(&state.style[..styles]).chain(others)
    }

    fn reading(&self) -> Reading {
        theme::reading(self.ivars().shown.borrow().style.size)
    }

    pub fn width(&self) -> f64 {
        self.reading().width
    }

    /// Solid whenever the user asked macOS for that.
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

    // Content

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
            if shown.captions.sentences.is_empty() {
                *scroll = None; // the meeting is over
            } else if let Some(scroll) = scroll.as_mut() {
                let old = state.rooms.borrow().get(&scroll.anchor()).map(Room::height);
                let joined = scroll.follow(&shown.captions.sentences);
                if let (Some(old), Some(index)) = (old, joined) {
                    scroll.shift(old - self.entry_height(&shown, index));
                }
            }
        }
        self.replace();
        self.setNeedsDisplay(true); // the opacity
        self.resized();
        old
    }

    fn replace(&self) {
        let state = self.ivars();
        let (shown, palette) = (state.shown.borrow(), state.palette.get());
        let reading = theme::reading(shown.style.size);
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
        let mut cells = Vec::new();
        if !shown.context.is_empty() {
            cells.push(cell(&state.context));
        }
        if shown.microphone {
            cells.push(Some(Retained::clone(&state.microphone).into()));
        }
        cells.extend(
            self.offered()
                .map(|button| Some(Retained::clone(button).into())),
        );
        let top = reading.top + state.top_height.get();
        let bottom = if self.reads_back() {
            self.lay_out_history(&shown, &reading, top, &mut cells)
        } else {
            self.lay_out_live(&shown, &reading, top, &mut cells)
        };
        state.fitting_height.set(bottom + reading.bottom);
        self.setNeedsLayout(true);
        // VoiceOver reads the panel in this order. The controls come first, in the top line.
        let cells: Vec<Retained<AnyObject>> = cells.into_iter().flatten().collect();
        let cells = NSArray::from_retained_slice(&cells);
        // SAFETY: every child is an accessibility element.
        unsafe {
            let () = msg_send![self, setAccessibilityChildren: &*cells];
        }
    }

    /// The sentence before, the one to read now and the newest rows of what is being said. What does
    /// not fit goes at the top, where the user can scroll to it. Returns where it ends.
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
        for field in state.pairs.borrow().iter().flatten() {
            field.setHidden(true);
        }
        let speaking = captions.speaking.as_str();
        state.speaking_clip.setHidden(speaking.is_empty());
        let palette = state.palette.get();
        let width = text_width(reading);
        // Each part with its place, before it is known how much of it fits.
        let (mut y, mut places) = (0.0, Vec::new());
        for (field, back) in [(&state.before, 1), (&state.now, 0)] {
            let index = live.end.checked_sub(back + 1);
            let index = index.filter(|index| live.contains(index));
            field.setHidden(index.is_none());
            let Some(index) = index else { continue };
            let sentence = self.sentence(shown, index);
            let ink = match (back, sentence.waits) {
                (0, false) => palette.text_primary,
                (0, true) => palette.text_secondary,
                _ => palette.faint(shown.style.opacity),
            };
            let (text, size) = (sentence.main, sentence.size(reading));
            field.setAttributedStringValue(&styled(text, size, &color(ink)));
            cells.push(cell(field));
            let height = self.room(shown, index, false).0;
            let view: &NSView = field;
            places.push((view, y, height));
            y += height + SENTENCE_GAP;
        }
        if !speaking.is_empty() {
            let field = &state.speaking;
            let ink = color(palette.text_secondary);
            field.setAttributedStringValue(&styled(speaking, reading.english, &ink));
            cells.push(cell(field));
            let whole = height(field, width);
            let part = whole.min(SPOKEN_ROWS * reading.english.line_height);
            let origin = NSPoint::new(0.0, part - whole);
            field.setFrame(NSRect::new(origin, NSSize::new(width, whole)));
            let view: &NSView = &state.speaking_clip;
            places.push((view, y, part));
            y += part + SENTENCE_GAP;
        }
        if places.is_empty() {
            state.stage.setHidden(true);
            return top;
        }
        let whole = y - SENTENCE_GAP;
        let height = whole.min(self.most_room(reading, top, 0.0));
        for (view, y, part) in places {
            let origin = NSPoint::new(0.0, y + height - whole);
            view.setFrame(NSRect::new(origin, NSSize::new(width, part)));
        }
        self.set_stage(reading, top, height)
    }

    /// All sentences of the meeting, from where the user has scrolled to, and the button that goes
    /// back. Returns where it ends.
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
        // A message of several rows covers what is under it and moves nothing.
        let down = top - state.history_top.replace(top);
        // Below zero while a message needs more room than a short history has.
        state.viewport.set(state.viewport.get() - down);
        let (count, room) = (sentences.len(), state.viewport.get().max(0.0));
        let mut heights = |index| self.entry_height(shown, index);
        let (rows, unseen) = {
            let mut scroll = state.scroll.borrow_mut();
            let Some(scroll) = scroll.as_mut() else {
                return top;
            };
            if down != 0.0 {
                scroll.move_edge(sentences, down, &mut heights);
            }
            (
                scroll.rows(sentences, room, &mut heights),
                scroll.unseen(count),
            )
        };
        let mut pairs = state.pairs.borrow_mut();
        while pairs.len() < rows.len() {
            let pair = [(); 2].map(|()| text_field(self.mtm()));
            pair.iter().for_each(|field| state.stage.addSubview(field));
            pairs.push(pair);
        }
        for (number, [main, small]) in pairs.iter().enumerate() {
            let row = rows.get(number);
            main.setHidden(row.is_none());
            small.setHidden(true);
            let Some(&(index, y)) = row else { continue };
            let sentence = self.sentence(shown, index);
            let (main_room, small_room) = self.room(shown, index, true);
            let faint = palette.faint(shown.style.opacity);
            let inks = if sentence.waits {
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
        state.back.name(&back_title(unseen));
        let size = state.back.intrinsicContentSize();
        let origin = NSPoint::new(reading.inset, bottom + (BACK_LINE - size.height));
        let visible = NSRect::new(origin, size);
        // SAFETY: a plain getter of NSView.
        let frame = unsafe { msg_send![&*state.back, frameForAlignmentRect: visible] };
        state.back.setFrame(frame);
        cells.push(Some(Retained::clone(&state.back).into()));
        bottom + BACK_LINE
    }

    /// Shows the captions in this part of the panel. Returns where it ends.
    fn set_stage(&self, reading: &Reading, top: f64, height: f64) -> f64 {
        let stage = &self.ivars().stage;
        stage.setHidden(false);
        // A text field insets its text by two points on each side.
        let origin = NSPoint::new(reading.inset - 2.0, top + CAPTION_GAP);
        let size = NSSize::new(text_width(reading), height);
        stage.setFrame(NSRect::new(origin, size));
        top + CAPTION_GAP + height
    }

    /// The most room for captions below `top` and above `line`, so that the panel leaves the call
    /// visible.
    fn most_room(&self, reading: &Reading, top: f64, line: f64) -> f64 {
        let others = top + CAPTION_GAP + line + reading.bottom;
        let row = reading.vietnamese.line_height;
        let left = self.ivars().display_height.get() * DISPLAY_SHARE - others;
        left.min(MOST_ROWS * row).max(2.0 * row).round()
    }

    /// What shows of a sentence.
    fn sentence<'a>(&self, shown: &'a Content, index: usize) -> Sentence<'a> {
        let caption = &shown.captions.sentences[index];
        let english = caption.english.as_str();
        let translation = caption.translation().filter(|_| shown.style.vietnamese);
        let waits = shown.captions.translates
            && shown.style.vietnamese
            && caption.vietnamese == Vietnamese::Awaited;
        Sentence {
            main: translation.map_or(english, |text| text.as_str()),
            small: match translation {
                Some(_) => Some(english),
                None => waits.then_some(WAITS),
            },
            waits,
        }
    }

    /// The height of a sentence and, for the list, of the small text under it. It keeps the room for
    /// what is still to come, and never shrinks while it is on the screen, so that nothing jumps.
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
        // Vietnamese takes about as much room as the same in English.
        if sentence.waits || matches!(caption.vietnamese, Vietnamese::Partial(_)) {
            main = main.max(measure(english, reading.vietnamese));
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
        // Its parts had places of their own, and nothing below them moves.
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
        entry_height(main, small)
    }

    // Reading back

    /// Whether the user has scrolled up. The meeting goes on, but nothing on the screen moves.
    pub fn reads_back(&self) -> bool {
        self.ivars().scroll.borrow().is_some()
    }

    /// Moves the captions down by `by`, or up if that is negative. The way down ends in the live view.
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
            if is_new {
                state.rooms.borrow_mut().clear(); // the list has room for both languages
            }
            let mut heights = |index| self.entry_height(&shown, index);
            let most = self.most_room(&reading, top, BACK_LINE);
            let room = total(sentences.len(), most, &mut heights);
            state.viewport.set(room);
            state.history_top.set(top);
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
        self.resized();
    }

    /// Most of a view further, so that the user sees where it went on.
    fn turn_page(&self, direction: f64) {
        let state = self.ivars();
        let page = if self.reads_back() {
            state.viewport.get().max(0.0) * PAGE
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
        let had_focus = [&state.back, &state.later]
            .iter()
            .any(|button| button.ivars().focused.get());
        self.replace();
        if had_focus && let Some(window) = self.window() {
            window.makeFirstResponder(Some(&state.earlier)); // the focused button is gone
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

    /// What the buttons for the style do next.
    fn name_style_buttons(&self, shown: &Content) {
        let [down, up, opacity, vietnamese] = &self.ivars().style;
        down.setEnabled(smaller(shown.style.size).is_some());
        up.setEnabled(larger(shown.style.size).is_some());
        let percent = percent(shown.style.opacity);
        opacity.show("circle.lefthalf.filled", &format!("Opacity, {percent}"));
        if shown.style.vietnamese {
            vietnamese.show("character.bubble.fill", "Hide Vietnamese");
        } else {
            vietnamese.show("character.bubble", "Show Vietnamese");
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
            // The size leaves out the margin that AppKit keeps around a button.
            // SAFETY: a plain getter of NSView.
            button.setFrame(unsafe { msg_send![&**button, frameForAlignmentRect: visible] });
            right -= BUTTON_GAP;
        }
        if state.shown.borrow().icon.is_some() {
            return self.lay_out_message();
        }
        // The controls cover the end of the line only while they show, so nothing moves.
        let end = if state.controls_shown.get() {
            right
        } else {
            end
        };
        let height = state.context.intrinsicContentSize().height;
        state.context.setFrame(NSRect::new(
            NSPoint::new(reading.inset - 2.0, reading.top + (TOP_LINE - height) / 2.0),
            NSSize::new(end - reading.inset + 4.0, height),
        ));
    }

    /// The controls keep their place beside a message, so that it reads the same with and without
    /// them.
    fn message_width(&self) -> f64 {
        let buttons = self.offered();
        let widths = buttons.map(|button| button.intrinsicContentSize().width + BUTTON_GAP);
        self.reading().measure() - ICON_WIDTH - widths.sum::<f64>()
    }

    fn message_height(&self) -> f64 {
        // A text field insets its text by two points on each side.
        height(&self.ivars().context, self.message_width() + 4.0)
    }

    fn lay_out_message(&self) {
        let (state, reading) = (self.ivars(), self.reading());
        let (height, room) = (self.message_height(), state.top_height.get());
        let y = reading.top + (room - height) / 2.0;
        state.context.setFrame(NSRect::new(
            NSPoint::new(reading.inset + ICON_WIDTH - 2.0, y),
            NSSize::new(self.message_width() + 4.0, height),
        ));
        // On the first line.
        let top = if room > TOP_LINE {
            y - 5.0
        } else {
            reading.top
        };
        state.icon.setFrame(NSRect::new(
            NSPoint::new(reading.inset - 1.0, top),
            NSSize::new(16.0, TOP_LINE),
        ));
    }

    // Appearance

    fn update_palette(&self) {
        let palette = crate::platform::palette(&self.effectiveAppearance());
        if palette != self.ivars().palette.get() {
            self.ivars().palette.set(palette);
            self.replace();
        }
        self.setNeedsDisplay(true); // Reduce Transparency is not in the palette
    }

    /// Transparent, never removed, so VoiceOver can always reach them.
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

/// A text field insets its text by two points on each side.
fn text_width(reading: &Reading) -> f64 {
    reading.measure() + 4.0
}

fn text_field(main: MainThreadMarker) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::new(), main);
    field.setSelectable(false);
    field
}

fn styled(text: &str, size: TypeSize, ink: &NSColor) -> Retained<NSAttributedString> {
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setMinimumLineHeight(size.line_height);
    paragraph.setMaximumLineHeight(size.line_height);
    paragraph.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    paragraph.setLineBreakStrategy(NSLineBreakStrategy::PushOut);
    let font = font(size);
    // AppKit puts the extra line height above the text. The design centers it.
    let extra = size.line_height - (font.ascender() - font.descender() + font.leading());
    let offset = NSNumber::new_f64((extra / 2.0).max(0.0));
    // SAFETY: the types that AppKit documents for these attributes.
    unsafe {
        let attributes = NSDictionary::from_slices::<NSString>(
            &[
                NSFontAttributeName,
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
                NSBaselineOffsetAttributeName,
            ],
            &[
                &font as &AnyObject,
                ink as &AnyObject,
                &paragraph as &AnyObject,
                &offset as &AnyObject,
            ],
        );
        NSAttributedString::new_with_attributes(&NSString::from_str(text), &attributes)
    }
}

/// The height of the text when it wraps at this width.
fn height(field: &NSTextField, width: f64) -> f64 {
    let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(width, f64::MAX));
    let size = field.cell().map(|cell| cell.cellSizeForBounds(bounds));
    size.map_or(0.0, |size| size.height.ceil())
}

fn font(size: TypeSize) -> Retained<NSFont> {
    // SAFETY: constants of AppKit.
    let weight: NSFontWeight = unsafe {
        if size.medium {
            NSFontWeightMedium
        } else {
            NSFontWeightRegular
        }
    };
    NSFont::systemFontOfSize_weight(size.size, weight)
}

fn cell(field: &NSTextField) -> Option<Retained<AnyObject>> {
    field.cell().map(Into::into)
}

/// Leaves the cell of a control out of the accessibility tree.
fn hide_cell(control: &objc2_app_kit::NSControl) {
    if let Some(cell) = control.cell() {
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![&*cell, setAccessibilityElement: false];
        }
    }
}

fn reduces_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

fn fade(view: &NSView, alpha: f64, seconds: f64) {
    let changes = |context: NonNull<NSAnimationContext>| {
        // SAFETY: AppKit passes a live context.
        let context = unsafe { context.as_ref() };
        context.setDuration(seconds);
        // SAFETY: a constant of QuartzCore, and AppKit's proxy for the same view.
        unsafe {
            let ease_out = CAMediaTimingFunction::functionWithName(kCAMediaTimingFunctionEaseOut);
            context.setTimingFunction(Some(&ease_out));
            let animator: Retained<NSView> = msg_send![view, animator];
            animator.setAlphaValue(alpha);
        }
    };
    let changes = block2::StackBlock::new(changes);
    NSAnimationContext::runAnimationGroup_completionHandler(&changes, None);
}
