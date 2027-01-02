use std::cell::{Cell, OnceCell};
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibilityButtonRole, NSAnimationContext, NSAttributedStringNSStringDrawing,
    NSBaselineOffsetAttributeName, NSBezelStyle, NSButton, NSColor, NSControlSize, NSEvent, NSFont,
    NSFontAttributeName, NSFontWeight, NSFontWeightMedium, NSFontWeightRegular,
    NSForegroundColorAttributeName, NSLineBreakMode, NSLineBreakStrategy, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSTextField, NSUnderlineStyleAttributeName, NSView, NSWorkspace,
};
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use objc2_quartz_core::{CAMediaTimingFunction, kCAMediaTimingFunctionEaseOut};

use crate::platform::{color, symbol};
use crate::theme::TypeSize;

// Forced by AppKit: a text field insets its text by this much on each side.
pub(super) const TEXT_FIELD_INSET: f64 = 2.0;

pub(super) struct ButtonTitle {
    words: Retained<NSString>,
    styled: Retained<NSAttributedString>,
}

impl ButtonTitle {
    pub(super) fn link(words: &str, size: TypeSize, ink: rune::Color) -> Self {
        let words = NSString::from_str(words);
        let (font, line) = (font(size), NSNumber::new_isize(1));
        // SAFETY: the types that AppKit documents for these attributes.
        let styled = unsafe {
            let attributes = NSDictionary::from_slices::<NSString>(
                &[
                    NSFontAttributeName,
                    NSForegroundColorAttributeName,
                    NSUnderlineStyleAttributeName,
                ],
                &[
                    &font as &AnyObject,
                    &color(ink) as &AnyObject,
                    &line as &AnyObject,
                ],
            );
            NSAttributedString::new_with_attributes(&words, &attributes)
        };
        Self { words, styled }
    }

    pub(super) fn width(&self) -> f64 {
        natural_width(&self.styled)
    }
}

pub(super) type Callback = Box<dyn Fn()>;

pub(super) struct ButtonState {
    pub(super) pressed: Callback,
    pub(super) focused: Cell<bool>,
    pub(super) focus_changed: OnceCell<Callback>,
    pub(super) unseen: Cell<bool>,
    pub(super) held: OnceCell<Box<dyn Fn(bool)>>,
}

define_class!(
    // SAFETY: the overridden methods keep the contracts of NSButton. No Drop implementation.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ButtonState]
    #[name = "TurnliltPanelButton"]
    pub(super) struct PanelButton;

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

        // Forced by AppKit: a button with no opacity still takes clicks.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            if self.ivars().unseen.get() {
                None
            } else {
                // SAFETY: the same method of the superclass.
                unsafe { msg_send![super(self), hitTest: point] }
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let held = self.ivars().held.get();
            if let Some(held) = held {
                held(true);
            }
            // SAFETY: the same method of the superclass. It returns when the mouse is released.
            unsafe {
                let () = msg_send![super(self), mouseDown: event];
            }
            if let Some(held) = held {
                held(false);
            }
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
    pub(super) fn new(
        main: MainThreadMarker,
        title: &str,
        label: &str,
        pressed: Callback,
    ) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(ButtonState {
            pressed,
            focused: Cell::new(false),
            focus_changed: OnceCell::new(),
            unseen: Cell::new(false),
            held: OnceCell::new(),
        });
        // SAFETY: the designated initializer of NSView.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setTitle(&NSString::from_str(title));
        this.setBezelStyle(NSBezelStyle::Push);
        this.setControlSize(NSControlSize::Regular);
        // Forced by AppKit: the cell of a button cannot take the focus of assistive technology.
        hide_cell_from_accessibility(&this);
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

    pub(super) fn show_symbol(&self, name: &str, label: &str) {
        self.setImage(symbol(name, 12.0).as_deref());
        let label = NSString::from_str(label);
        self.setToolTip(Some(&label));
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![self, setAccessibilityLabel: &*label];
        }
    }

    pub(super) fn show_title(&self, title: &str) {
        let title = NSString::from_str(title);
        self.setTitle(&title);
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![self, setAccessibilityLabel: &*title];
        }
    }

    pub(super) fn show(&self, title: &ButtonTitle) {
        self.setAttributedTitle(&title.styled);
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![self, setAccessibilityLabel: &*title.words];
        }
    }

    pub(super) fn show_project(&self, name: &str, ink: rune::Color) {
        let paragraph = NSMutableParagraphStyle::new();
        paragraph.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        let font = NSFont::systemFontOfSize(NSFont::smallSystemFontSize());
        let ink = color(ink);
        // SAFETY: the types that AppKit documents for these attributes.
        let title = unsafe {
            let attributes = NSDictionary::from_slices::<NSString>(
                &[
                    NSFontAttributeName,
                    NSForegroundColorAttributeName,
                    NSParagraphStyleAttributeName,
                ],
                &[
                    &font as &AnyObject,
                    &ink as &AnyObject,
                    &paragraph as &AnyObject,
                ],
            );
            let words = NSString::from_str(&format!("in {name}"));
            NSAttributedString::new_with_attributes(&words, &attributes)
        };
        self.setAttributedTitle(&title);
        self.setContentTintColor(Some(&ink));
        let name = NSString::from_str(name);
        // Forced by AppKit: setting the same words again takes the open tooltip away.
        if self.toolTip().is_some_and(|it| *it == *name) {
            return;
        }
        self.setToolTip(Some(&name));
        let label = NSString::from_str(&format!("Project, {name}"));
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![self, setAccessibilityLabel: &*label];
        }
    }

    pub(super) fn round(&self, radius: f64) {
        self.setWantsLayer(true);
        if let Some(layer) = self.layer() {
            layer.setCornerRadius(radius);
        }
    }

    pub(super) fn paint(&self, background: Option<rune::Color>) {
        if let Some(layer) = self.layer() {
            let background = background.map(color);
            layer.setBackgroundColor(background.map(|it| it.CGColor()).as_deref());
        }
    }

    pub(super) fn set_seen(&self, seen: bool) {
        self.ivars().unseen.set(!seen);
        self.setAlphaValue(if seen { 1.0 } else { 0.0 });
    }

    pub(super) fn is_seen(&self) -> bool {
        !self.ivars().unseen.get()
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
    pub(super) struct ClipView;

    impl ClipView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl ClipView {
    pub(super) fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(());
        // SAFETY: the designated initializer of NSView.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setClipsToBounds(true);
        this
    }

    pub(super) fn paint(&self, background: rune::Color, radius: f64) {
        self.setWantsLayer(true);
        if let Some(layer) = self.layer() {
            layer.setBackgroundColor(Some(&color(background).CGColor()));
            layer.setCornerRadius(radius);
        }
    }

    pub(super) fn outline(&self, ink: rune::Color, width: f64) {
        if let Some(layer) = self.layer() {
            layer.setBorderColor(Some(&color(ink).CGColor()));
            layer.setBorderWidth(width);
        }
    }
}

pub(super) fn natural_width(words: &NSAttributedString) -> f64 {
    words.size().width.ceil()
}

// Forced by AppKit: the size of a button leaves out the margin that its frame has.
pub(super) fn frame_with_margin(button: &PanelButton, visible: NSRect) -> NSRect {
    // SAFETY: a plain getter of NSView.
    unsafe { msg_send![button, frameForAlignmentRect: visible] }
}

pub(super) fn text_field(main: MainThreadMarker) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::new(), main);
    field.setSelectable(false);
    field
}

pub(super) fn styled(text: &str, size: TypeSize, ink: &NSColor) -> Retained<NSAttributedString> {
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setMinimumLineHeight(size.line_height);
    paragraph.setMaximumLineHeight(size.line_height);
    paragraph.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    paragraph.setLineBreakStrategy(NSLineBreakStrategy::PushOut);
    let font = font(size);
    // Forced by AppKit: it puts the extra line height above the text, and the design centers it.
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

pub(super) fn height(field: &NSTextField, width: f64) -> f64 {
    let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(width, f64::MAX));
    let size = field.cell().map(|cell| cell.cellSizeForBounds(bounds));
    size.map_or(0.0, |size| size.height.ceil())
}

pub(super) fn font(size: TypeSize) -> Retained<NSFont> {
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

pub(super) fn cell(field: &NSTextField) -> Option<Retained<AnyObject>> {
    field.cell().map(Into::into)
}

pub(super) fn hide_cell_from_accessibility(control: &objc2_app_kit::NSControl) {
    if let Some(cell) = control.cell() {
        // SAFETY: a plain setter.
        unsafe {
            let () = msg_send![&*cell, setAccessibilityElement: false];
        }
    }
}

pub(super) fn reduces_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

pub(super) fn fade(view: &NSView, alpha: f64, seconds: f64) {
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
