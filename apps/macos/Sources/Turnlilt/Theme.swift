import AppKit

/// Colors and live type from docs/design/design-system/tokens.json.
enum Theme {
    struct Palette: Equatable {
        var bgPanel, textPrimary, textSecondary, textTertiary, accent: NSColor
        /// A solid outline, only with Increase Contrast.
        var outline: CGFloat = 0

        static let light = Palette(bgPanel: rgb(0xFAF9F6), textPrimary: rgb(0x1C1B19), textSecondary: rgb(0x45423D),
            textTertiary: rgb(0x6D6962), accent: rgb(0x2A6B57))
        static let dark = Palette(bgPanel: rgb(0x262624), textPrimary: rgb(0xF2F0EC), textSecondary: rgb(0xD2CEC6),
            textTertiary: rgb(0x9D9890), accent: rgb(0x79C1A6))
        static let lightContrast = Palette(bgPanel: rgb(0xFFFFFF), textPrimary: rgb(0x000000), textSecondary: rgb(0x22201C),
            textTertiary: rgb(0x45423C), accent: rgb(0x1D5141), outline: 1.5)
        static let darkContrast = Palette(bgPanel: rgb(0x121211), textPrimary: rgb(0xFFFFFF), textSecondary: rgb(0xEDE9E2),
            textTertiary: rgb(0xCFCAC1), accent: rgb(0x9AD7BF), outline: 1.5)

        /// Asks for the contrast setting directly. AppKit maps a high contrast appearance to the
        /// plain one while the setting is off, so an appearance alone cannot be tested.
        static func current(dark isDark: Bool, contrast: Bool) -> Palette {
            switch (isDark, contrast) {
            case (false, false): light
            case (true, false): dark
            case (false, true): lightContrast
            case (true, true): darkContrast
            }
        }
    }

    static let radius: CGFloat = 12

    static let warning = NSColor(name: nil) { appearance in
        let isDark = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        return switch (isDark, NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast) {
        case (false, false): rgb(0x8F4E0E)
        case (true, false): rgb(0xE9A55A)
        case (false, true): rgb(0x6E3A00)
        case (true, true): rgb(0xFFC07A)
        }
    }

    fileprivate static func rgb(_ value: UInt32) -> NSColor {
        NSColor(srgbRed: CGFloat(value >> 16 & 255) / 255, green: CGFloat(value >> 8 & 255) / 255,
            blue: CGFloat(value & 255) / 255, alpha: 1)
    }

    struct TextStyle {
        var size: CGFloat
        var lineHeight: CGFloat
        var weight: NSFont.Weight

        var font: NSFont { .systemFont(ofSize: size, weight: weight) }
    }

    static let opener = TextStyle(size: 22, lineHeight: 29, weight: .medium)
    static let follow = TextStyle(size: 19, lineHeight: 26, weight: .regular)
    static let context = TextStyle(size: 11, lineHeight: 14, weight: .regular)
    static let numberSize: CGFloat = 12
}
