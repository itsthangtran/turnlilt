import AppKit
import Carbon.HIToolbox

/// Asks before suggestions are shown during a share. An NSAlert would have to run modally, which
/// would block Stop and the menu during a call. This one takes the keyboard, because the user
/// just asked for it in the menu, but it does not activate Turnlilt, so the call stays active.
@MainActor
final class SharingWarning {
    private var panel: WarningPanel?
    private var id: UInt64?

    /// Shows the warning with this ID, or closes the one that no longer applies.
    func update(_ new: UInt64?, answer: @escaping (_ id: UInt64, _ show: Bool) -> Void) {
        guard new != id else { return }
        close()
        guard let new else { return }
        id = new
        let panel = WarningPanel { answer(new, $0) }
        self.panel = panel
        panel.center()
        panel.makeKeyAndOrderFront(nil)
        panel.orderFrontRegardless()
    }

    func close() {
        id = nil
        panel?.orderOut(nil)
        panel = nil
    }
}

private final class WarningPanel: NSPanel {
    private let answer: (Bool) -> Void

    override var canBecomeKey: Bool { true }

    init(answer: @escaping (Bool) -> Void) {
        self.answer = answer
        super.init(contentRect: NSRect(x: 0, y: 0, width: 260, height: 100),
            styleMask: [.titled, .fullSizeContentView, .nonactivatingPanel], backing: .buffered, defer: true)
        let question = "Show suggestions while you share your screen?"
        title = question
        titleVisibility = .hidden
        titlebarAppearsTransparent = true
        level = .modalPanel
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        hidesOnDeactivate = false
        canHide = false
        isReleasedWhenClosed = false
        isRestorable = false

        let heading = NSTextField(wrappingLabelWithString: question)
        heading.font = .boldSystemFont(ofSize: NSFont.systemFontSize)
        let detail = NSTextField(wrappingLabelWithString:
            "People watching your screen may see them. This lasts until you stop sharing.")
        detail.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        let show = NSButton(title: "Show", target: self, action: #selector(confirm))
        let cancel = NSButton(title: "Cancel", target: self, action: #selector(cancel))
        cancel.keyEquivalent = "\r"
        let stack = NSStackView(views: [heading, detail, show, cancel])
        stack.orientation = .vertical
        stack.spacing = 8
        stack.setCustomSpacing(14, after: detail)
        stack.edgeInsets = NSEdgeInsets(top: 18, left: 16, bottom: 16, right: 16)
        for label in [heading, detail] {
            label.alignment = .center
            label.isSelectable = false
        }
        for view in stack.views { view.widthAnchor.constraint(equalToConstant: 228).isActive = true }
        contentView = stack
        setContentSize(stack.fittingSize)
        initialFirstResponder = cancel
    }

    /// Escape does not reach `cancelOperation` while a button has the focus.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard event.keyCode == kVK_Escape else { return super.performKeyEquivalent(with: event) }
        answer(false)
        return true
    }

    @objc private func confirm() { answer(true) }

    @objc private func cancel() { answer(false) }
}
