import AppKit

/// What the panel shows. A reply has one to three sentences, each split at natural pauses.
struct PanelContent: Equatable {
    var context: String
    var sentences: [[String]] = []

    static let listening = PanelContent(context: "Suggestions appear here when there’s something useful to say.")

    var spoken: String { sentences.map { $0.joined(separator: " ") }.joined(separator: " ") }
}

/// The one floating panel. It can never take the keyboard or activate Turnlilt, so the call keeps
/// both whatever happens here. Its controls still work with one click and through VoiceOver.
final class LivePanel: NSPanel {
    let content = LivePanelView()
    /// Called when assistive technology moves the panel, which is an explicit move by the user.
    var movedByAssistant: () -> Void = {}

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    init() {
        super.init(contentRect: NSRect(x: 0, y: 0, width: LivePanelView.width, height: 50),
            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        title = "Suggestions"
        level = .floating
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        hidesOnDeactivate = false
        canHide = false // Settings hides the app when it closes
        isReleasedWhenClosed = false
        isRestorable = false
        isMovableByWindowBackground = true
        backgroundColor = .clear
        isOpaque = false
        hasShadow = true
        contentView = content
    }

    /// Where assistive technology asks AppKit to move a window. The system and Turnlilt itself
    /// never come through here. AppKit has no newer method that sees the request.
    @available(macOS, deprecated: 10.10)
    override func accessibilitySetValue(_ value: Any?, forAttribute attribute: NSAccessibility.Attribute) {
        super.accessibilitySetValue(value, forAttribute: attribute)
        // AppKit answers assistive technology on the main thread.
        if attribute == .position { MainActor.assumeIsolated { movedByAssistant() } }
    }
}

/// Lays out one reply at reading size M (docs/design/design-system/foundations/03-live-typography.md).
final class LivePanelView: NSView {
    static let width: CGFloat = 440
    private static let insets = NSEdgeInsets(top: 14, left: 36, bottom: 12, right: 20)
    private static let numberMargin: CGFloat = 22
    private static let sentenceGap: CGFloat = 12
    private static let topLine: CGFloat = 24
    private static let measure = width - insets.left - insets.right

    let hide = PanelButton(title: "Hide", label: "Hide Suggestions")
    let stop = PanelButton(title: "Stop", label: "Stop Meeting")
    private let context = NSTextField(labelWithString: "")
    /// Everything below the top line, which is what fades when a reply changes.
    private let reply = FlippedView()
    private(set) var shown = PanelContent.listening
    private var sentences: [NSTextField] = []
    private var hovered = false
    /// Counts replacements, so that a late fade cannot bring back an older reply.
    private var replacement = 0
    var palette = Theme.Palette.light {
        didSet {
            guard palette != oldValue else { return }
            replace(with: shown)
            needsDisplay = true
        }
    }

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: Self.width, height: 0))
        wantsLayer = true
        layer?.cornerRadius = Theme.radius
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Suggestion")
        context.font = Theme.context.font
        context.lineBreakMode = .byTruncatingTail
        [context, hide, stop, reply].forEach(addSubview)
        for button in [hide, stop] {
            button.focusChanged = { [weak self] in self?.updateControls() }
        }
        updateControls()
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self))
        NSWorkspace.shared.notificationCenter.addObserver(self, selector: #selector(updatePalette),
            name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
        replace(with: shown)
        updatePalette()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    // MARK: Content

    /// The height that shows all of the content. The panel never scrolls.
    private(set) var fittingHeight: CGFloat = 0

    /// Shows a new reply. `resize` runs between the fades, so the panel changes size in one step.
    func show(_ content: PanelContent, animated: Bool, resize: @escaping () -> Void) {
        guard content != shown else { return }
        replacement += 1
        let current = replacement
        shown = content
        let swap = { [weak self] in
            guard let self, current == self.replacement else { return }
            self.replace(with: content)
            resize()
        }
        guard animated else {
            reply.alphaValue = 1
            return swap()
        }
        let reduced = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        fade(reply, to: 0, seconds: reduced ? 0.05 : 0.08, .easeIn) { [weak self] in
            swap()
            guard let self, current == self.replacement else { return }
            self.fade(self.reply, to: 1, seconds: reduced ? 0.05 : 0.16, .easeOut)
        }
    }

    private func replace(with content: PanelContent) {
        context.stringValue = content.context
        context.textColor = palette.textTertiary
        reply.subviews.forEach { $0.removeFromSuperview() }
        sentences = []
        var y: CGFloat = 0
        for (index, phrases) in content.sentences.enumerated() {
            let style = index == 0 ? Theme.opener : Theme.follow
            let sentence = SentenceField(phrases: phrases, style: style,
                color: index == 0 ? palette.textPrimary : palette.textSecondary)
            let height = sentence.height(forWidth: Self.measure)
            // A text field insets its text by two points on each side.
            sentence.frame = NSRect(x: Self.numberMargin - 2, y: y, width: Self.measure + 4, height: height)
            let cue = content.sentences.count == 1
                ? dash(lineHeight: style.lineHeight)
                : number(index + 1, lineHeight: style.lineHeight)
            cue.frame.origin.y += y
            [cue, sentence].forEach(reply.addSubview)
            sentences.append(sentence)
            y += height + Self.sentenceGap
        }
        let height = max(0, y - Self.sentenceGap)
        let top = Self.insets.top + Self.topLine
        reply.frame = NSRect(x: Self.insets.left - Self.numberMargin, y: top + 8,
            width: Self.numberMargin + Self.measure + 2, height: height)
        fittingHeight = top + (height > 0 ? 8 + height : 0) + Self.insets.bottom
        needsLayout = true
        // VoiceOver reads the reply in this order. The controls come first, in the top line.
        setAccessibilityChildren([context.cell as Any, hide, stop]
            + sentences.map { $0.cell as Any })
    }

    private func number(_ value: Int, lineHeight: CGFloat) -> NSView {
        let label = NSTextField(labelWithString: String(value))
        label.font = .monospacedDigitSystemFont(ofSize: Theme.numberSize, weight: value == 1 ? .semibold : .medium)
        label.textColor = value == 1 ? palette.accent : palette.textTertiary
        label.setAccessibilityElement(false)
        label.cell?.setAccessibilityElement(false)
        label.sizeToFit()
        // 7 of 29 and 5 of 26 in the design, which puts it on the first baseline.
        label.frame.origin = NSPoint(x: -2, y: lineHeight == Theme.opener.lineHeight ? 7 : 5)
        return label
    }

    private func dash(lineHeight: CGFloat) -> NSView {
        let dash = NSView()
        dash.wantsLayer = true
        dash.layer?.cornerRadius = 1
        dash.layer?.backgroundColor = palette.accent.cgColor
        dash.frame = NSRect(x: 0, y: (lineHeight - 3) / 2, width: 8, height: 2)
        return dash
    }

    override func layout() {
        super.layout()
        let top = Self.insets.top
        var right = bounds.width - Self.insets.right
        for button in [stop, hide] {
            let size = button.intrinsicContentSize
            right -= size.width
            // The size leaves out the margin that AppKit keeps around a button.
            button.frame = button.frame(forAlignmentRect: NSRect(x: right,
                y: top + (Self.topLine - size.height) / 2, width: size.width, height: size.height))
            right -= 6
        }
        // The controls cover the end of the line only while they show, so nothing moves.
        let end = controlsShown ? right : bounds.width - Self.insets.right
        let height = context.intrinsicContentSize.height
        context.frame = NSRect(x: Self.insets.left - 2, y: top + (Self.topLine - height) / 2,
            width: end - Self.insets.left + 4, height: height)
    }

    // MARK: Appearance

    override var wantsUpdateLayer: Bool { true }

    override func updateLayer() {
        layer?.backgroundColor = palette.bgPanel.cgColor
        layer?.borderColor = palette.textPrimary.cgColor
        layer?.borderWidth = palette.outline
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        updatePalette()
    }

    @objc private func updatePalette() {
        palette = .current(dark: effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua,
            contrast: NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast)
    }

    // MARK: Hide and Stop

    private(set) var controlsShown = true

    override func mouseEntered(with event: NSEvent) {
        hovered = true
        updateControls()
    }

    override func mouseExited(with event: NSEvent) {
        hovered = false
        updateControls()
    }

    /// Transparent, never removed, so VoiceOver can always reach them.
    private func updateControls() {
        let show = hovered || hide.isFocused || stop.isFocused
        guard show != controlsShown else { return }
        controlsShown = show
        needsLayout = true
        for button in [hide, stop] {
            if window?.isVisible == true, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                fade(button, to: show ? 1 : 0, seconds: 0.12, .easeOut)
            } else {
                button.alphaValue = show ? 1 : 0
            }
        }
    }

    private func fade(_ view: NSView, to alpha: CGFloat, seconds: Double, _ curve: CAMediaTimingFunctionName,
        then: (@MainActor @Sendable () -> Void)? = nil) {
        let done: (@Sendable () -> Void)? = then.map { then in { @Sendable in MainActor.assumeIsolated(then) } }
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = seconds
            context.timingFunction = CAMediaTimingFunction(name: curve)
            view.animator().alphaValue = alpha
        }, completionHandler: done)
    }
}

/// A button that works on the first click in a panel that never becomes key.
final class PanelButton: NSButton {
    var focusChanged: () -> Void = {}
    var pressed: () -> Void = {}
    /// The keyboard focus of Full Keyboard Access or VoiceOver. It does not need a key window.
    private(set) var isFocused = false {
        didSet { focusChanged() }
    }

    init(title: String, label: String) {
        super.init(frame: .zero)
        self.title = title
        bezelStyle = .push
        controlSize = .regular
        // The button itself, because its cell cannot take the focus of assistive technology.
        cell?.setAccessibilityElement(false)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(label)
        target = self
        action = #selector(press)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    @objc private func press() { pressed() }

    override func accessibilityPerformPress() -> Bool {
        performClick(nil)
        return true
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func becomeFirstResponder() -> Bool {
        isFocused = super.becomeFirstResponder()
        return isFocused
    }

    override func resignFirstResponder() -> Bool {
        isFocused = false
        return super.resignFirstResponder()
    }
}

/// One sentence with a line per phrase. A phrase that is too long wraps with a hanging indent.
private final class SentenceField: NSTextField {
    init(phrases: [String], style: Theme.TextStyle, color: NSColor) {
        super.init(frame: .zero)
        isEditable = false
        isSelectable = false
        isBordered = false
        drawsBackground = false
        maximumNumberOfLines = 0
        cell?.wraps = true
        cell?.isScrollable = false
        let paragraph = NSMutableParagraphStyle()
        paragraph.minimumLineHeight = style.lineHeight
        paragraph.maximumLineHeight = style.lineHeight
        paragraph.headIndent = (0.9 * style.size).rounded()
        paragraph.lineBreakMode = .byWordWrapping
        paragraph.lineBreakStrategy = .pushOut
        let font = style.font
        // AppKit puts the extra line height above the text. The design centers it.
        let extra = style.lineHeight - (font.ascender - font.descender + font.leading)
        attributedStringValue = NSAttributedString(string: phrases.joined(separator: "\n"), attributes: [
            .font: font, .foregroundColor: color, .paragraphStyle: paragraph, .baselineOffset: max(0, extra / 2),
        ])
        // Read as one sentence, without pauses at the line breaks.
        cell?.setAccessibilityValue(phrases.joined(separator: " "))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func height(forWidth width: CGFloat) -> CGFloat {
        let bounds = NSRect(x: 0, y: 0, width: width + 4, height: .greatestFiniteMagnitude)
        return (cell?.cellSize(forBounds: bounds).height ?? 0).rounded(.up)
    }
}

private final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}
