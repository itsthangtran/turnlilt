//! The controls and colors that the ordinary windows share. The values come from
//! docs/design/design-system/tokens.json.

use rune::tok::{Family, TextStyle};
use rune::{Color, Cx, El, HasPopup, LineCap, Shape, col, el, row, text};

use crate::theme::{self, Palette};

/// The colors of a window with ordinary content. The panel needs only [`Palette`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub base: Palette,
    pub window: Color,
    pub elevated: Color,
    pub subtle: Color,
    pub separator: Color,
    /// The edge of a control.
    pub border: Color,
    pub error: Color,
    pub accent_fill: Color,
    pub on_accent: Color,
    /// Drawn over a control under the pointer.
    pub hover: Color,
}

impl Colors {
    pub fn of<S>(cx: &Cx<S>) -> Self {
        Self::current(cx.system_dark(), cx.system_increased_contrast())
    }

    pub const fn current(dark: bool, contrast: bool) -> Self {
        let [
            window,
            elevated,
            subtle,
            separator,
            border,
            error,
            accent_fill,
        ] = match (dark, contrast) {
            (false, false) => [
                0xFCFBF9, 0xFFFFFF, 0xF1EFEB, 0xE2DFD9, 0x8C877F, 0xB42318, 0x2A6B57,
            ],
            (true, false) => [
                0x1C1C1B, 0x2C2C2A, 0x2F2F2C, 0x3A3936, 0x7C7871, 0xFF8A80, 0x2E7D64,
            ],
            (false, true) => [
                0xFFFFFF, 0xFFFFFF, 0xE9E6E1, 0x8F8A82, 0x4A4741, 0x8E1B12, 0x1D5141,
            ],
            (true, true) => [
                0x0F0F0E, 0x1E1E1D, 0x2A2A28, 0x7A766F, 0xB5B0A7, 0xFFB0A8, 0x246150,
            ],
        };
        let shade = if dark { 1.0 } else { 0.0 };
        let strength = match (dark, contrast) {
            (false, false) => 0.05,
            (true, false) => 0.08,
            (false, true) => 0.10,
            (true, true) => 0.16,
        };
        Self {
            base: Palette::current(dark, contrast),
            window: theme::rgb(window),
            elevated: theme::rgb(elevated),
            subtle: theme::rgb(subtle),
            separator: theme::rgb(separator),
            border: theme::rgb(border),
            error: theme::rgb(error),
            accent_fill: theme::rgb(accent_fill),
            on_accent: Color::WHITE,
            hover: Color {
                r: shade,
                g: shade,
                b: shade,
                a: strength,
            },
        }
    }
}

const fn style(size: f32, line_height: f32, weight: f32) -> TextStyle {
    TextStyle {
        size,
        weight,
        line_height,
        ..theme::BODY
    }
}

pub const LABEL: TextStyle = style(13.0, 18.0, 400.0);
pub const STRONG: TextStyle = style(13.0, 18.0, 600.0);
pub const HELP: TextStyle = style(11.0, 15.0, 400.0);
pub const TIME: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..HELP
};
pub const SPEAKER: TextStyle = style(12.0, 16.0, 600.0);
pub const SPEECH: TextStyle = style(14.0, 21.0, 400.0);
pub const NOTE_TITLE: TextStyle = TextStyle {
    family: Family::Named("ui-serif, New York"),
    ..style(26.0, 39.0, 600.0)
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Busy,
    Done,
    Warning,
    Error,
}

impl Icon {
    /// The same sign in SF Symbols, for AppKit.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Busy => "ellipsis.circle",
            Self::Done => "checkmark.circle",
            Self::Warning => "exclamationmark.triangle",
            Self::Error => "xmark.octagon",
        }
    }
}

/// The words beside it say the same, so assistive technology skips it.
pub fn icon(icon: Icon, colors: &Colors) -> El {
    let (paths, color): (&[&str], _) = match icon {
        Icon::Busy => (
            &[CIRCLE, "M8 12h.01M12 12h.01M16 12h.01"],
            colors.base.text_tertiary,
        ),
        Icon::Done => (&[CIRCLE, "M8.4 12.3l2.4 2.4 4.8-5"], colors.base.accent),
        Icon::Warning => (
            &[
                "M10.4 4.4c.7-1.25 2.5-1.25 3.2 0l7.5 13.1c.7 1.25-.2 2.8-1.6 2.8H4.5c-1.4 0-2.3-1.55-1.6-2.8z",
                "M12 9.6v4M12 16.9h.01",
            ],
            colors.base.warning,
        ),
        Icon::Error => (
            &[
                "M8.8 3.6h6.4c.4 0 .8.2 1.1.5l3.6 3.6c.3.3.5.7.5 1.1v6.4c0 .4-.2.8-.5 1.1l-3.6 3.6c-.3.3-.7.5-1.1.5H8.8c-.4 0-.8-.2-1.1-.5l-3.6-3.6c-.3-.3-.5-.7-.5-1.1V8.8c0-.4.2-.8.5-1.1l3.6-3.6c.3-.3.7-.5 1.1-.5z",
                "M9.6 9.6l4.8 4.8M14.4 9.6l-4.8 4.8",
            ],
            colors.error,
        ),
    };
    drawing(paths, 24.0, 15.0, 1.7, color)
}

const CIRCLE: &str = "M12 3.4a8.6 8.6 0 1 0 0 17.2a8.6 8.6 0 1 0 0-17.2z";

/// Lines on a square canvas of `canvas` units, shown `size` points wide.
fn drawing(paths: &[&str], canvas: f32, size: f32, width: f32, color: Color) -> El {
    let scale = size / canvas;
    let shape = paths.iter().fold(Shape::new(), |shape, path| {
        shape.stroke_svg(path, width, LineCap::Round, color)
    });
    el().size(size, size)
        .a11y_hidden()
        .shape(shape.view_box(canvas, canvas))
        .min_w(canvas * scale)
}

/// Shows `value` and opens a menu. The value is always the one it was given, never the one the
/// user just asked for.
pub fn pop_up_button(
    key: &'static str,
    name: &'static str,
    value: &str,
    enabled: bool,
    colors: &Colors,
) -> El {
    let color = if enabled {
        colors.base.text_primary
    } else {
        colors.base.text_tertiary
    };
    let arrows = &["M5.5 6L8 3.5L10.5 6", "M5.5 10L8 12.5L10.5 10"];
    row()
        .key(key)
        .role("combobox")
        .has_popup(HasPopup::Menu)
        .label_static(name)
        .a11y_value(value)
        .disabled(!enabled)
        .focusable(enabled)
        .h(24.0)
        .pl(9.0)
        .pr(5.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .radius(6.0)
        .fill(colors.elevated)
        .border(1.0, colors.border)
        .hover(colors.hover)
        .focus_ring(3.0, 1.0, colors.base.accent)
        .child(text(value).font(LABEL).color(color).a11y_hidden())
        .child(drawing(arrows, 16.0, 14.0, 1.4, color))
}

pub fn button(key: &'static str, title: &'static str, colors: &Colors) -> El {
    row()
        .key(key)
        .role("button")
        .label_static(title)
        .focusable(true)
        .h(24.0)
        .px(12.0)
        .center()
        .radius(6.0)
        .fill(colors.elevated)
        .border(1.0, colors.border)
        .hover(colors.hover)
        .focus_ring(3.0, 1.0, colors.base.accent)
        .child(text(title).font(LABEL).color(colors.base.text_primary))
}

/// The button that Return presses.
pub fn default_button(key: &'static str, title: &'static str, colors: &Colors) -> El {
    row()
        .key(key)
        .role("button")
        .label_static(title)
        .default_button()
        .focusable(true)
        .h(24.0)
        .px(12.0)
        .center()
        .radius(6.0)
        .fill(colors.accent_fill)
        .hover(colors.hover)
        .focus_ring(3.0, 1.0, colors.base.accent)
        .child(text(title).font(LABEL).color(colors.on_accent))
}

/// A sentence about a problem under the control it belongs to.
pub fn field_problem(problem: &str, colors: &Colors) -> El {
    row()
        .w_full()
        .gap(6.0)
        .child(icon(Icon::Warning, colors))
        .child(
            text(problem)
                .font(HELP)
                .color(colors.base.text_primary)
                .wrap()
                .grow(1.0),
        )
}

/// Says in a window what happened, and what still works.
pub fn message(sign: Icon, title: &str, detail: Option<&str>, colors: &Colors) -> El {
    row()
        .key("message")
        .role("status")
        .w_full()
        .gap(10.0)
        .px(14.0)
        .py(12.0)
        .radius(6.0)
        .fill(colors.subtle)
        .child(icon(sign, colors).mt(2.0))
        .child(
            col()
                .grow(1.0)
                .child(
                    text(title)
                        .font(STRONG)
                        .color(colors.base.text_primary)
                        .wrap(),
                )
                .children(detail.map(|detail| {
                    text(detail)
                        .font(LABEL)
                        .color(colors.base.text_secondary)
                        .wrap()
                })),
        )
}
