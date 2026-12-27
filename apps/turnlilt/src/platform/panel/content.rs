//! Lays out one reply, and what the user must know about the recording, at reading size M (docs/design/design-system/foundations/03-live-typography.md).

use std::cell::{Cell, OnceCell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibilityButtonRole, NSAccessibilityGroupRole, NSAnimationContext,
    NSAppearanceCustomization, NSBaselineOffsetAttributeName, NSBezelStyle, NSButton, NSColor,
    NSControlSize, NSEvent, NSFont, NSFontAttributeName, NSFontWeight, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSImageScaling,
    NSImageView, NSLineBreakMode, NSLineBreakStrategy, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSView,
    NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSDictionary, NSEdgeInsets, NSNumber, NSPoint, NSRect, NSSize,
    NSString,
};
use objc2_quartz_core::{
    CAMediaTimingFunction, kCAMediaTimingFunctionEaseIn, kCAMediaTimingFunctionEaseOut,
};

use crate::app::Command;
use crate::controls::Icon;
use crate::meeting_text::Controls;
use crate::platform::observe::Observation;
use crate::platform::{color, symbol};
use crate::reply::{Content, Reply};
use crate::theme::{self, Palette, TextSize};

pub const WIDTH: f64 = 440.0;
const INSETS: NSEdgeInsets = NSEdgeInsets {
    top: 14.0,
    left: 36.0,
    bottom: 12.0,
    right: 20.0,
};
const NUMBER_MARGIN: f64 = 22.0;
const NUMBER_SIZE: f64 = 12.0;
const SENTENCE_GAP: f64 = 12.0;
const TOP_LINE: f64 = 24.0;
const MEASURE: f64 = WIDTH - INSETS.left - INSETS.right;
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

    fn set_focused(&self, focused: bool) {
        self.ivars().focused.set(focused);
        if let Some(changed) = self.ivars().focus_changed.get() {
            changed();
        }
    }
}

define_class!(
    // SAFETY: NSView has no rules for this override. No Drop implementation.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TurnliltFlippedView"]
    struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

pub struct ViewState {
    /// Hide and Stop.
    meeting: [Retained<PanelButton>; 2],
    dismiss: Retained<PanelButton>,
    /// The state of the meeting that is on the screen, for Dismiss.
    revision: Rc<Cell<u64>>,
    icon: Retained<NSImageView>,
    microphone: Retained<NSImageView>,
    context: Retained<NSTextField>,
    /// Everything below the top line, which is what fades when a reply changes.
    reply: Retained<FlippedView>,
    shown: RefCell<Content>,
    palette: Cell<Palette>,
    fitting_height: Cell<f64>,
    /// Higher than one line when a message wraps.
    top_height: Cell<f64>,
    hovered: Cell<bool>,
    controls_shown: Cell<bool>,
    /// Counts replacements, so that a late fade cannot bring back an older reply.
    replacement: Cell<u64>,
    /// Runs between the fades, so the panel changes size in one step.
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
                layer.setBackgroundColor(Some(&color(palette.bg_panel).CGColor()));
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
        // SAFETY: the initializer of NSView.
        let reply: Retained<FlippedView> =
            unsafe { msg_send![FlippedView::alloc(main), initWithFrame: NSRect::ZERO] };
        let this = Self::alloc(main).set_ivars(ViewState {
            meeting: [
                PanelButton::new(main, "Hide", "Hide Suggestions", press(Command::Hide)),
                PanelButton::new(main, "Stop", "Stop Meeting", press(Command::Stop)),
            ],
            dismiss: PanelButton::new(main, "Dismiss", "Dismiss", dismiss),
            revision,
            icon: NSImageView::new(main),
            microphone: NSImageView::new(main),
            context,
            reply,
            shown: RefCell::new(Reply::listening().into()),
            palette: Cell::new(Palette::LIGHT),
            fitting_height: Cell::new(0.0),
            top_height: Cell::new(TOP_LINE),
            hovered: Cell::new(false),
            controls_shown: Cell::new(true),
            replacement: Cell::new(0),
            resize: OnceCell::new(),
            attention: OnceCell::new(),
            contrast: OnceCell::new(),
        });
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH, 0.0));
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
            let () = msg_send![self, setAccessibilityLabel: &*NSString::from_str("Suggestion")];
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
        let parts: [&NSView; 4] = [&state.icon, &state.context, &state.microphone, &state.reply];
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
        let mut buttons = self.buttons().into_iter();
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

    fn buttons(&self) -> [&Retained<PanelButton>; 3] {
        let state = self.ivars();
        let [hide, stop] = &state.meeting;
        [hide, stop, &state.dismiss]
    }

    /// The buttons that this content offers, in reading order.
    fn offered(&self) -> &[Retained<PanelButton>] {
        let state = self.ivars();
        match state.shown.borrow().controls {
            Controls::Meeting => &state.meeting,
            Controls::Saving => &state.meeting[..1],
            Controls::Outcome => std::slice::from_ref(&state.dismiss),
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

    pub fn show(&self, content: Content, animated: bool) {
        let state = self.ivars();
        *state.shown.borrow_mut() = content;
        let current = state.replacement.get() + 1;
        state.replacement.set(current);
        if !animated {
            state.reply.setAlphaValue(1.0);
            return self.swap();
        }
        let this = Weak::from(self);
        let reduced = reduces_motion();
        let out = if reduced { 0.05 } else { 0.08 };
        fade(&state.reply, 0.0, out, Curve::In, move || {
            let Some(this) = this.load() else { return };
            if this.ivars().replacement.get() != current {
                return;
            }
            this.swap();
            let back = if reduced { 0.05 } else { 0.16 };
            fade(&this.ivars().reply, 1.0, back, Curve::Out, || {});
        });
    }

    fn swap(&self) {
        self.replace();
        if let Some(resize) = self.ivars().resize.get() {
            resize();
        }
    }

    fn replace(&self) {
        let state = self.ivars();
        let (shown, palette) = (state.shown.borrow(), state.palette.get());
        state
            .context
            .setStringValue(&NSString::from_str(&shown.context));
        let message = shown.icon.is_some();
        state.context.setTextColor(Some(&color(if message {
            palette.text_primary
        } else {
            palette.text_tertiary
        })));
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
        let faint = color(palette.text_tertiary);
        state.microphone.setContentTintColor(Some(&faint));
        let lines = if message {
            self.message_height() + 4.0
        } else {
            0.0
        };
        state.top_height.set(lines.max(TOP_LINE));
        for button in self.buttons() {
            let offered = self
                .offered()
                .iter()
                .any(|it| std::ptr::eq(&**it, &**button));
            button.setHidden(!offered);
        }
        self.update_controls();
        for old in state.reply.subviews() {
            old.removeFromSuperview();
        }
        let mut cells = vec![cell(&state.context)];
        if shown.microphone {
            cells.push(Some(Retained::clone(&state.microphone).into()));
        }
        cells.extend(
            self.offered()
                .iter()
                .map(|button| Some(Retained::clone(button).into())),
        );
        let mut y = 0.0;
        for (index, phrases) in shown.sentences.iter().enumerate() {
            let (size, ink) = if index == 0 {
                (theme::OPENER_SIZE, palette.text_primary)
            } else {
                (theme::FOLLOW_SIZE, palette.text_secondary)
            };
            let sentence = sentence(self.mtm(), phrases, size, &color(ink));
            // A text field insets its text by two points on each side.
            let height = height(&sentence, MEASURE + 4.0);
            sentence.setFrame(NSRect::new(
                NSPoint::new(NUMBER_MARGIN - 2.0, y),
                NSSize::new(MEASURE + 4.0, height),
            ));
            let cue = if shown.sentences.len() == 1 {
                self.dash(size)
            } else {
                self.number(index + 1, size)
            };
            let origin = cue.frame().origin;
            cue.setFrameOrigin(NSPoint::new(origin.x, origin.y + y));
            state.reply.addSubview(&cue);
            state.reply.addSubview(&sentence);
            cells.push(cell(&sentence));
            y += height + SENTENCE_GAP;
        }
        let height = (y - SENTENCE_GAP).max(0.0);
        let top = INSETS.top + state.top_height.get();
        state.reply.setFrame(NSRect::new(
            NSPoint::new(INSETS.left - NUMBER_MARGIN, top + 8.0),
            NSSize::new(NUMBER_MARGIN + MEASURE + 2.0, height),
        ));
        let below = if height > 0.0 { 8.0 + height } else { 0.0 };
        state.fitting_height.set(top + below + INSETS.bottom);
        self.setNeedsLayout(true);
        // VoiceOver reads the reply in this order. The controls come first, in the top line.
        let cells: Vec<Retained<AnyObject>> = cells.into_iter().flatten().collect();
        let cells = NSArray::from_retained_slice(&cells);
        // SAFETY: every child is an accessibility element.
        unsafe {
            let () = msg_send![self, setAccessibilityChildren: &*cells];
        }
    }

    fn number(&self, value: usize, size: TextSize) -> Retained<NSView> {
        let (first, palette) = (value == 1, self.ivars().palette.get());
        let label =
            NSTextField::labelWithString(&NSString::from_str(&value.to_string()), self.mtm());
        // SAFETY: constants of AppKit.
        let weight = unsafe {
            if first {
                NSFontWeightSemibold
            } else {
                NSFontWeightMedium
            }
        };
        label.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
            NUMBER_SIZE,
            weight,
        )));
        let ink = if first {
            palette.accent
        } else {
            palette.text_tertiary
        };
        label.setTextColor(Some(&color(ink)));
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![&*label, setAccessibilityElement: false];
        }
        hide_cell(&label);
        label.sizeToFit();
        // 7 of 29 and 5 of 26 in the design, which puts it on the first baseline.
        let y = if size == theme::OPENER_SIZE { 7.0 } else { 5.0 };
        label.setFrameOrigin(NSPoint::new(-2.0, y));
        Retained::into_super(Retained::into_super(label))
    }

    fn dash(&self, size: TextSize) -> Retained<NSView> {
        let y = (size.line_height - 3.0) / 2.0;
        let frame = NSRect::new(NSPoint::new(0.0, y), NSSize::new(8.0, 2.0));
        let dash = NSView::initWithFrame(NSView::alloc(self.mtm()), frame);
        dash.setWantsLayer(true);
        if let Some(layer) = dash.layer() {
            layer.setCornerRadius(1.0);
            let accent = color(self.ivars().palette.get().accent);
            layer.setBackgroundColor(Some(&accent.CGColor()));
        }
        dash
    }

    fn lay_out_top_line(&self) {
        let state = self.ivars();
        let mut right = self.bounds().size.width - INSETS.right;
        if !state.microphone.isHidden() {
            let size = NSSize::new(12.0, TOP_LINE);
            let origin = NSPoint::new(right - size.width, INSETS.top);
            state.microphone.setFrame(NSRect::new(origin, size));
            right -= 18.0;
        }
        let end = right;
        for button in self.offered().iter().rev() {
            let size = button.intrinsicContentSize();
            right -= size.width;
            let y = INSETS.top + (TOP_LINE - size.height) / 2.0;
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
            NSPoint::new(INSETS.left - 2.0, INSETS.top + (TOP_LINE - height) / 2.0),
            NSSize::new(end - INSETS.left + 4.0, height),
        ));
    }

    /// The controls keep their place beside a message, so that it reads the same with and without
    /// them.
    fn message_width(&self) -> f64 {
        let buttons = self.offered().iter();
        let widths = buttons.map(|button| button.intrinsicContentSize().width + BUTTON_GAP);
        MEASURE - ICON_WIDTH - widths.sum::<f64>()
    }

    fn message_height(&self) -> f64 {
        // A text field insets its text by two points on each side.
        height(&self.ivars().context, self.message_width() + 4.0)
    }

    fn lay_out_message(&self) {
        let state = self.ivars();
        let (height, room) = (self.message_height(), state.top_height.get());
        let y = INSETS.top + (room - height) / 2.0;
        state.context.setFrame(NSRect::new(
            NSPoint::new(INSETS.left + ICON_WIDTH - 2.0, y),
            NSSize::new(self.message_width() + 4.0, height),
        ));
        // On the first line.
        let top = if room > TOP_LINE { y - 5.0 } else { INSETS.top };
        state.icon.setFrame(NSRect::new(
            NSPoint::new(INSETS.left - 1.0, top),
            NSSize::new(16.0, TOP_LINE),
        ));
    }

    // Appearance

    fn update_palette(&self) {
        let palette = crate::platform::palette(&self.effectiveAppearance());
        if palette != self.ivars().palette.get() {
            self.ivars().palette.set(palette);
            self.replace();
            self.setNeedsDisplay(true);
        }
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
                fade(button, alpha, 0.12, Curve::Out, || {});
            } else {
                button.setAlphaValue(alpha);
            }
        }
    }
}

/// One sentence with a line per phrase. A phrase that is too long wraps with a hanging indent.
fn sentence(
    main: MainThreadMarker,
    phrases: &[String],
    size: TextSize,
    ink: &NSColor,
) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::new(), main);
    field.setSelectable(false);
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setMinimumLineHeight(size.line_height);
    paragraph.setMaximumLineHeight(size.line_height);
    paragraph.setHeadIndent((0.9 * size.size).round());
    paragraph.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    paragraph.setLineBreakStrategy(NSLineBreakStrategy::PushOut);
    let font = font(size);
    // AppKit puts the extra line height above the text. The design centers it.
    let extra = size.line_height - (font.ascender() - font.descender() + font.leading());
    let offset = NSNumber::new_f64((extra / 2.0).max(0.0));
    // SAFETY: the types that AppKit documents for these attributes.
    let text = unsafe {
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
        NSAttributedString::new_with_attributes(
            &NSString::from_str(&phrases.join("\n")),
            &attributes,
        )
    };
    field.setAttributedStringValue(&text);
    // Read as one sentence, without pauses at the line breaks.
    if let Some(cell) = field.cell() {
        let value = NSString::from_str(&phrases.join(" "));
        // SAFETY: a string is a valid value of static text.
        unsafe {
            let () = msg_send![&*cell, setAccessibilityValue: &*value];
        }
    }
    field
}

/// The height of the text when it wraps at this width.
fn height(field: &NSTextField, width: f64) -> f64 {
    let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(width, f64::MAX));
    let size = field.cell().map(|cell| cell.cellSizeForBounds(bounds));
    size.map_or(0.0, |size| size.height.ceil())
}

fn font(size: TextSize) -> Retained<NSFont> {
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

#[derive(Clone, Copy)]
enum Curve {
    In,
    Out,
}

fn fade(view: &NSView, alpha: f64, seconds: f64, curve: Curve, then: impl Fn() + 'static) {
    let changes = |context: NonNull<NSAnimationContext>| {
        // SAFETY: AppKit passes a live context.
        let context = unsafe { context.as_ref() };
        context.setDuration(seconds);
        // SAFETY: a constant of QuartzCore, and AppKit's proxy for the same view.
        unsafe {
            let name = match curve {
                Curve::In => kCAMediaTimingFunctionEaseIn,
                Curve::Out => kCAMediaTimingFunctionEaseOut,
            };
            context.setTimingFunction(Some(&CAMediaTimingFunction::functionWithName(name)));
            let animator: Retained<NSView> = msg_send![view, animator];
            animator.setAlphaValue(alpha);
        }
    };
    let changes = block2::StackBlock::new(changes);
    NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&RcBlock::new(then)));
}
