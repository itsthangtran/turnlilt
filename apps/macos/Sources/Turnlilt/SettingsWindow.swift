import AppKit
import TurnliltBindings

/// The one setting so far: the shortcut for Hide Suggestions. The controls show the value the core
/// holds, never the value the user just asked for.
@MainActor
final class SettingsWindow: NSObject, NSWindowDelegate {
    private let preferences: PreferencesClient
    let modifiers = NSPopUpButton()
    let key = NSPopUpButton()
    private let problem = NSTextField(wrappingLabelWithString: "")
    private(set) lazy var window = makeWindow()
    /// The app that had the keyboard when the user opened Settings, usually the call.
    private var previous: NSRunningApplication?

    /// Every combination with Control or Command, simplest first. Index 0 of the menu is Off.
    static let combinations: [Shortcut] = (1..<16).map { bits in
        Shortcut(key: "", control: bits & 1 != 0, alt: bits & 4 != 0, shift: bits & 8 != 0, command: bits & 2 != 0)
    }.filter { $0.control || $0.command }.sorted { $0.symbols.count < $1.symbols.count }
    static let keys = (65...90).map { String(UnicodeScalar($0)) } + (0...9).map(String.init)

    init(preferences: PreferencesClient) {
        self.preferences = preferences
        super.init()
        modifiers.addItems(withTitles: ["Off"] + Self.combinations.map { "\($0.symbols)  \($0.words)" })
        key.addItems(withTitles: Self.keys)
        for (control, label) in [(modifiers, "Shortcut modifiers"), (key, "Shortcut key")] {
            control.target = self
            control.action = #selector(choose)
            control.cell?.setAccessibilityLabel(label) // the cell is what VoiceOver finds
        }
        problem.isSelectable = false
        problem.isHidden = true
    }

    private func makeWindow() -> NSWindow {
        let label = NSTextField(labelWithString: "Hide Suggestions shortcut:")
        let controls = NSStackView(views: [modifiers, key])
        let help = NSTextField(wrappingLabelWithString: "Works in every app. It only hides, and never shows them again.")
        for text in [help, problem] {
            text.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
            text.preferredMaxLayoutWidth = 300
        }
        help.textColor = .secondaryLabelColor
        let grid = NSGridView(views: [[label, controls], [NSGridCell.emptyContentView, help],
            [NSGridCell.emptyContentView, problem]])
        grid.rowAlignment = .firstBaseline
        grid.column(at: 0).xPlacement = .trailing
        grid.row(at: 2).isHidden = false
        grid.translatesAutoresizingMaskIntoConstraints = false
        let window = NSWindow(contentRect: .zero, styleMask: [.titled, .closable], backing: .buffered, defer: true)
        window.title = "Turnlilt Settings"
        window.isReleasedWhenClosed = false
        window.isRestorable = false
        window.delegate = self
        let content = NSView()
        content.addSubview(grid)
        NSLayoutConstraint.activate([
            grid.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 24),
            grid.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -24),
            grid.topAnchor.constraint(equalTo: content.topAnchor, constant: 24),
            grid.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -24),
        ])
        window.contentView = content
        return window
    }

    func show() {
        if !window.isVisible { window.center() }
        if let front = NSWorkspace.shared.frontmostApplication, front != .current { previous = front }
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    /// Gives the keyboard back. macOS would leave it with Turnlilt, which has no other window.
    func windowWillClose(_ notification: Notification) {
        guard NSApp.isActive, let previous, !previous.isTerminated else { return }
        NSApp.yieldActivation(to: previous)
        previous.activate(from: .current)
    }

    @objc private func choose() {
        var shortcut: Shortcut?
        if modifiers.indexOfSelectedItem > 0 {
            shortcut = Self.combinations[modifiers.indexOfSelectedItem - 1]
            shortcut?.key = Self.keys[key.indexOfSelectedItem]
        }
        preferences.setHideShortcut(shortcut)
        render(problem: problem.isHidden ? nil : problem.stringValue)
    }

    func render(problem text: String?) {
        let shortcut = preferences.state?.hideShortcut
        let index = Self.combinations.firstIndex { $0.modifiers == shortcut?.modifiers }
        modifiers.selectItem(at: index.map { $0 + 1 } ?? 0)
        if let shortcut { key.selectItem(withTitle: shortcut.key) }
        let ready = preferences.state != nil && !preferences.isSavingShortcut
        modifiers.isEnabled = ready
        key.isEnabled = ready && shortcut != nil
        problem.stringValue = text ?? ""
        problem.isHidden = text == nil
    }

    func close() { window.close() }
}
