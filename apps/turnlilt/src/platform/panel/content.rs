//! Lays out one caption, and what the user must know about the recording. The sizes are the reading
//! sizes of docs/design/design-system/foundations/03-live-typography.md.

use std::cell::{Cell, OnceCell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibilityButtonRole, NSAccessibilityGroupRole, NSAnimationContext,
    NSAppearanceCustomization, NSBaselineOffsetAttributeName, NSBezelStyle, NSButton,
    NSCellImagePosition, NSColor, NSControlSize, NSEvent, NSFont, NSFontAttributeName,
    NSFontWeight, NSFontWeightMedium, NSFontWeightRegular, NSForegroundColorAttributeName,
    NSImageScaling, NSImageView, NSLineBreakMode, NSLineBreakStrategy, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSView,
    NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use objc2_quartz_core::{CAMediaTimingFunction, kCAMediaTimingFunctionEaseOut};

use turnlilt_core::captions::Vietnamese;

use crate::app::Command;
use crate::controls::Icon;
use crate::meeting_text::Controls;
use crate::panel_content::{Content, StyleChange, keep_end, larger, percent, smaller};
use crate::platform::observe::Observation;
use crate::platform::{color, symbol};
use crate::theme::{self, Palette, Reading, TypeSize};

const TOP_LINE: f64 = 24.0;
/// Between the top line and the caption.
const CAPTION_GAP: f64 = 8.0;
/// Between English and Vietnamese.
const LANGUAGE_GAP: f64 = 4.0;
/// A longer text keeps its end.
const MOST_ROWS: f64 = 2.0;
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

    fn set_focused(&self, focused: bool) {
        self.ivars().focused.set(focused);
        if let Some(changed) = self.ivars().focus_changed.get() {
            changed();
        }
    }
}

pub struct ViewState {
    /// Smaller, larger, opacity and Vietnamese.
    style: [Retained<PanelButton>; 4],
    /// Hide and Stop.
    meeting: [Retained<PanelButton>; 2],
    dismiss: Retained<PanelButton>,
    /// The state of the meeting that is on the screen, for Dismiss.
    revision: Rc<Cell<u64>>,
    icon: Retained<NSImageView>,
    microphone: Retained<NSImageView>,
    context: Retained<NSTextField>,
    /// They stay the same objects while their words change, so that VoiceOver keeps its place.
    english: Retained<NSTextField>,
    vietnamese: Retained<NSTextField>,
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
        let caption = || {
            let field = NSTextField::wrappingLabelWithString(&NSString::new(), main);
            field.setSelectable(false);
            field
        };
        let style = |name, label, change| {
            let button = PanelButton::new(main, "", label, press(Command::ChangeStyle(change)));
            button.setImagePosition(NSCellImagePosition::ImageOnly);
            button.show(name, label);
            button
        };
        let this = Self::alloc(main).set_ivars(ViewState {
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
                PanelButton::new(main, "Hide", "Hide Suggestions", press(Command::Hide)),
                PanelButton::new(main, "Stop", "Stop Meeting", press(Command::Stop)),
            ],
            dismiss: PanelButton::new(main, "Dismiss", "Dismiss", dismiss),
            revision,
            icon: NSImageView::new(main),
            microphone: NSImageView::new(main),
            context,
            english: caption(),
            vietnamese: caption(),
            shown: RefCell::default(),
            palette: Cell::new(Palette::LIGHT),
            fitting_height: Cell::new(0.0),
            top_height: Cell::new(TOP_LINE),
            hovered: Cell::new(false),
            controls_shown: Cell::new(true),
            resize: OnceCell::new(),
            attention: OnceCell::new(),
            contrast: OnceCell::new(),
        });
        let width = theme::reading(Content::default().style.size).width;
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(width, 0.0));
        // SAFETY: the designated initializer of NSView.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.set_up();
        this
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
            let () = msg_send![self, setAccessibilityLabel: &*NSString::from_str("Suggestions")];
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
        let parts: [&NSView; 5] = [
            &state.icon,
            &state.context,
            &state.microphone,
            &state.english,
            &state.vietnamese,
        ];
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
        let meeting = state.style.iter().chain(&state.meeting);
        meeting.chain(std::iter::once(&state.dismiss))
    }

    /// The buttons that this content offers, in reading order. A message needs the room of those
    /// for the style, which Settings has too.
    fn offered(&self) -> impl DoubleEndedIterator<Item = &Retained<PanelButton>> {
        let state = self.ivars();
        let (styles, others) = {
            let shown = state.shown.borrow();
            match shown.controls {
                Controls::Meeting if shown.icon.is_none() => (4, &state.meeting[..]),
                Controls::Meeting => (0, &state.meeting[..]),
                Controls::Saving => (0, &state.meeting[..1]),
                Controls::Outcome => (0, std::slice::from_ref(&state.dismiss)),
            }
        };
        state.style[..styles].iter().chain(others)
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
        let opacity = self.ivars().shown.borrow().style.opacity;
        if solid {
            palette.bg_panel
        } else {
            palette.background(opacity)
        }
    }

    /// The height that shows all of the content. The panel never scrolls.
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

    /// Returns whether there is something new to announce.
    pub fn show(&self, content: Content) -> bool {
        let state = self.ivars();
        let old = state.shown.replace(content);
        let shown = state.shown.borrow();
        let is_news = !shown.spoken().is_empty() && shown.spoken() != old.spoken();
        drop(shown);
        self.replace();
        self.setNeedsDisplay(true); // the opacity
        if let Some(resize) = self.ivars().resize.get() {
            resize();
        }
        is_news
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
        let lines = if message {
            self.message_height() + 4.0
        } else {
            0.0
        };
        state.top_height.set(lines.max(TOP_LINE));
        for button in self.buttons() {
            let offered = self.offered().any(|it| std::ptr::eq(&**it, &**button));
            button.setHidden(!offered);
        }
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
        let mut bottom = reading.top + state.top_height.get();
        let none = Vietnamese::None;
        let caption = shown.caption.as_ref();
        let english = caption.map(|caption| caption.english.as_str());
        let vietnamese = caption.map_or(&none, |caption| &caption.vietnamese);
        let (translated, is_awaited) = match vietnamese {
            Vietnamese::None => (None, false),
            Vietnamese::Awaited => (None, true),
            Vietnamese::Text(text) => (Some(text.as_str()), false),
        };
        for (field, text, size, ink, gap) in [
            (
                &state.english,
                english,
                reading.english,
                palette.text_secondary,
                CAPTION_GAP,
            ),
            (
                &state.vietnamese,
                translated,
                reading.vietnamese,
                palette.text_primary,
                LANGUAGE_GAP,
            ),
        ] {
            field.setHidden(text.is_none());
            let Some(text) = text else { continue };
            // A text field insets its text by two points on each side.
            let width = reading.measure() + 4.0;
            let height = set_caption(field, text, size, &color(ink), width);
            let origin = NSPoint::new(reading.inset - 2.0, bottom + gap);
            field.setFrame(NSRect::new(origin, NSSize::new(width, height)));
            cells.push(cell(field));
            bottom += gap + height;
        }
        if is_awaited {
            // The first row of the translation, so that the panel does not jump when it comes.
            bottom += LANGUAGE_GAP + reading.vietnamese.line_height;
        }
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
        for button in self.buttons() {
            if animated {
                fade(button, alpha, 0.12);
            } else {
                button.setAlphaValue(alpha);
            }
        }
    }
}

/// Sets a text that takes at most [`MOST_ROWS`] at this width, and returns its height.
fn set_caption(field: &NSTextField, text: &str, size: TypeSize, ink: &NSColor, width: f64) -> f64 {
    let highest = MOST_ROWS * size.line_height;
    let set = |text: &str| {
        field.setAttributedStringValue(&styled(text, size, ink));
        height(field, width)
    };
    let drawn = keep_end(text, |part| set(part) <= highest);
    let height = set(&drawn);
    // VoiceOver reads all of the line, also when its start is not drawn.
    if let Some(cell) = field.cell() {
        let value = NSString::from_str(text);
        // SAFETY: a string is a valid value of static text.
        unsafe {
            let () = msg_send![&*cell, setAccessibilityValue: &*value];
        }
    }
    height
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
