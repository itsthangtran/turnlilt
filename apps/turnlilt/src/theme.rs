//! Colors and live type from docs/design/design-system/tokens.json.

use rune::Color;
use rune::tok::{Family, TextStyle};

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
pub struct TextSize {
    pub size: f64,
    pub line_height: f64,
    pub medium: bool,
}

pub const OPENER_SIZE: TextSize = text_size(22.0, 29.0, true);
pub const FOLLOW_SIZE: TextSize = text_size(19.0, 26.0, false);
pub const CONTEXT_SIZE: TextSize = text_size(11.0, 14.0, false);

const fn text_size(size: f64, line_height: f64, medium: bool) -> TextSize {
    TextSize {
        size,
        line_height,
        medium,
    }
}

pub const OPENER: TextStyle = style(OPENER_SIZE);
pub const FOLLOW: TextStyle = style(FOLLOW_SIZE);
pub const CONTEXT: TextStyle = style(CONTEXT_SIZE);
pub const BODY: TextStyle = style(text_size(13.0, 16.0, false));

const fn style(size: TextSize) -> TextStyle {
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
                let (a, b) = (luminance(color), luminance(palette.bg_panel));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(
                    ratio >= floor,
                    "{ratio} in dark {dark}, contrast {contrast}"
                );
            }
        }
    }
}
