//! Colors and live type from docs/design/design-system/tokens.json.

use rune::Color;
use rune::tok::{Family, TextStyle};
use turnlilt_core::{Opacity, TextSize};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg_panel: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_tertiary: Color,
    pub accent: Color,
    pub warning: Color,
    pub error: Color,
    /// The width of a solid outline, only with Increase Contrast.
    pub outline: f32,
}

impl Palette {
    pub const LIGHT: Self = Self::new(
        [
            0xFAF9F6, 0x1C1B19, 0x45423D, 0x6D6962, 0x2A6B57, 0x8F4E0E, 0xB42318,
        ],
        0.0,
    );
    pub const DARK: Self = Self::new(
        [
            0x262624, 0xF2F0EC, 0xD2CEC6, 0x9D9890, 0x79C1A6, 0xE9A55A, 0xFF8A80,
        ],
        0.0,
    );
    pub const LIGHT_CONTRAST: Self = Self::new(
        [
            0xFFFFFF, 0x000000, 0x22201C, 0x45423C, 0x1D5141, 0x6E3A00, 0x8E1B12,
        ],
        1.5,
    );
    pub const DARK_CONTRAST: Self = Self::new(
        [
            0x121211, 0xFFFFFF, 0xEDE9E2, 0xCFCAC1, 0x9AD7BF, 0xFFC07A, 0xFFB0A8,
        ],
        1.5,
    );

    const fn new(colors: [u32; 7], outline: f32) -> Self {
        let [
            bg_panel,
            text_primary,
            text_secondary,
            text_tertiary,
            accent,
            warning,
            error,
        ] = colors;
        Self {
            bg_panel: rgb(bg_panel),
            text_primary: rgb(text_primary),
            text_secondary: rgb(text_secondary),
            text_tertiary: rgb(text_tertiary),
            accent: rgb(accent),
            warning: rgb(warning),
            error: rgb(error),
            outline,
        }
    }

    /// The background of the panel. What is behind it shines through, but never through the text, and
    /// not at all when the user asked macOS for `solid` backgrounds.
    pub fn background(&self, opacity: Opacity, solid: bool) -> Color {
        let a = match opacity {
            _ if solid => 1.0,
            Opacity::Full => 1.0,
            Opacity::Percent90 => 0.9,
            Opacity::Percent80 => 0.8,
        };
        Color { a, ..self.bg_panel }
    }

    /// Quiet text in the panel. The faintest color needs a solid background.
    pub fn faint(&self, opacity: Opacity) -> Color {
        if opacity == Opacity::Full {
            self.text_tertiary
        } else {
            self.text_secondary
        }
    }

    /// The background of the card in the panel. Always solid, so that its small text stays readable.
    pub fn card(&self) -> Color {
        let mix = |back: f32, ink: f32| back + (ink - back) * 0.04;
        Color {
            r: mix(self.bg_panel.r, self.text_primary.r),
            g: mix(self.bg_panel.g, self.text_primary.g),
            b: mix(self.bg_panel.b, self.text_primary.b),
            a: 1.0,
        }
    }

    pub const fn current(dark: bool, contrast: bool) -> Self {
        match (dark, contrast) {
            (false, false) => Self::LIGHT,
            (true, false) => Self::DARK,
            (false, true) => Self::LIGHT_CONTRAST,
            (true, true) => Self::DARK_CONTRAST,
        }
    }
}

const fn rgb(value: u32) -> Color {
    Color {
        r: (value >> 16 & 255) as f32 / 255.0,
        g: (value >> 8 & 255) as f32 / 255.0,
        b: (value & 255) as f32 / 255.0,
        a: 1.0,
    }
}

pub const RADIUS: f32 = 12.0;

/// A size of text, also for the panel in AppKit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeSize {
    pub size: f64,
    pub line_height: f64,
    pub medium: bool,
}

/// The panel at one reading size. Everything grows with the text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub width: f64,
    /// On both sides.
    pub inset: f64,
    pub top: f64,
    pub bottom: f64,
    pub english: TypeSize,
    pub vietnamese: TypeSize,
}

impl Reading {
    /// The width of the text.
    pub const fn measure(&self) -> f64 {
        self.width - 2.0 * self.inset
    }
}

/// Vietnamese has the size of a `live-opener`. English has that of a `live-follow` two sizes
/// smaller, but never less than the smallest live size.
pub const fn reading(size: TextSize) -> Reading {
    let ([width, inset, top, bottom], english, vietnamese) = match size {
        TextSize::S => (
            [380.0, 18.0, 12.0, 10.0],
            text_size(16.0, 22.0, false),
            text_size(19.0, 25.0, true),
        ),
        TextSize::M => (
            [440.0, 20.0, 14.0, 12.0],
            text_size(16.0, 22.0, false),
            OPENER_SIZE,
        ),
        TextSize::L => (
            [500.0, 22.0, 16.0, 14.0],
            text_size(16.0, 22.0, false),
            text_size(26.0, 34.0, true),
        ),
        TextSize::XL => (
            [560.0, 24.0, 18.0, 16.0],
            FOLLOW_SIZE,
            text_size(30.0, 39.0, true),
        ),
    };
    Reading {
        width,
        inset,
        top,
        bottom,
        english,
        vietnamese,
    }
}

const OPENER_SIZE: TypeSize = text_size(22.0, 29.0, true);
const FOLLOW_SIZE: TypeSize = text_size(19.0, 26.0, false);
pub const CONTEXT_SIZE: TypeSize = text_size(11.0, 14.0, false);

const fn text_size(size: f64, line_height: f64, medium: bool) -> TypeSize {
    TypeSize {
        size,
        line_height,
        medium,
    }
}

/// The text of the card in the panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardText {
    pub title: TypeSize,
    /// What the user can say.
    pub say: TypeSize,
    pub meaning: TypeSize,
    pub body: TypeSize,
    pub small: TypeSize,
}

pub const fn card_text(size: TextSize) -> CardText {
    let (title, say, meaning, body, small) = match size {
        TextSize::S => ((16.0, 22.0), (18.0, 25.0), (14.0, 20.0), (13.0, 18.0), 12.0),
        TextSize::M => ((17.0, 23.0), (20.0, 28.0), (15.0, 21.0), (14.0, 20.0), 13.0),
        TextSize::L => ((19.0, 25.0), (23.0, 31.0), (16.0, 22.0), (15.0, 21.0), 13.0),
        TextSize::XL => ((21.0, 28.0), (27.0, 36.0), (19.0, 26.0), (17.0, 24.0), 15.0),
    };
    CardText {
        title: text_size(title.0, title.1, true),
        say: text_size(say.0, say.1, true),
        meaning: text_size(meaning.0, meaning.1, false),
        body: text_size(body.0, body.1, false),
        small: text_size(small, small + 5.0, false),
    }
}

pub const BODY: TextStyle = style(text_size(13.0, 16.0, false));

const fn style(size: TypeSize) -> TextStyle {
    TextStyle {
        size: size.size as f32,
        weight: if size.medium { 500.0 } else { 400.0 },
        family: Family::Sans,
        line_height: size.line_height as f32,
        ..rune::tok::type_::BODY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color) -> f32 {
        let part = |value: f32| {
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b)
    }

    #[test]
    fn captions_stay_readable_over_anything() {
        for dark in [false, true] {
            let palette = Palette::current(dark, false);
            for opacity in [Opacity::Full, Opacity::Percent90, Opacity::Percent80] {
                let solid = palette.background(opacity, true);
                assert_eq!(solid, palette.bg_panel, "{opacity:?}");
                let panel = palette.background(opacity, false);
                let (black_window, white_window) = (0.0, 1.0);
                for behind in [black_window, white_window] {
                    let mix = |part: f32| part * panel.a + behind * (1.0 - panel.a);
                    let panel = Color {
                        r: mix(panel.r),
                        g: mix(panel.g),
                        b: mix(panel.b),
                        a: 1.0,
                    };
                    for (color, floor) in [
                        (palette.text_primary, 4.5),
                        (palette.text_secondary, 4.5),
                        (palette.faint(opacity), 4.5),
                        (palette.warning, 3.0),
                        (palette.error, 3.0),
                    ] {
                        let ratio = ratio(color, panel);
                        assert!(ratio >= floor, "{ratio} in dark {dark} at {opacity:?}");
                    }
                }
            }
        }
    }

    fn ratio(a: Color, b: Color) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn contrast_floors_in_every_appearance() {
        for (dark, contrast) in [(false, false), (true, false), (false, true), (true, true)] {
            let palette = Palette::current(dark, contrast);
            let small = if contrast { 7.0 } else { 4.5 };
            for (color, floor) in [
                (palette.text_primary, 7.0),
                (palette.text_secondary, 7.0),
                (palette.text_tertiary, small),
                (palette.accent, 4.5),
                (palette.warning, 3.0),
                (palette.error, 3.0),
            ] {
                let ratio = ratio(color, palette.bg_panel);
                assert!(
                    ratio >= floor,
                    "{ratio} in dark {dark}, contrast {contrast}"
                );
            }
            for color in [
                palette.text_primary,
                palette.text_secondary,
                palette.text_tertiary,
                palette.accent,
                palette.warning,
            ] {
                let ratio = ratio(color, palette.card());
                assert!(
                    ratio >= 4.5,
                    "{ratio} on the card in dark {dark}, contrast {contrast}"
                );
            }
        }
    }
}
