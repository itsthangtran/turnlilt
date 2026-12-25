import AppKit
import TurnliltBindings

/// The one setting so far: the shortcut for Hide Suggestions. The controls show the value the core
/// holds, never the value the user just asked for.
@MainActor
final class SettingsWindow: NSObject, NSWindowDelegate {
    private let preferences: PreferencesClient
    let modifiers = CommittedPopUp()
    let key = CommittedPopUp()
    private let problem = NSTextField(wrappingLabelWithString: "")
    private(set) lazy var window = makeWindow()
    var isActive: () -> Bool = { NSApp.isActive }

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
        // Comes to the Space the user is in. Otherwise it would pull the user out of a fullscreen call,
        // and closing it would leave the keyboard in another Space.
        window.collectionBehavior = .moveToActiveSpace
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
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    /// Gives the keyboard back to the app that the user was in last, which macOS knows best. The
    /// live panel and the warning stay on the screen, because they cannot be hidden this way.
    func windowWillClose(_ notification: Notification) {
        if isActive() { NSApp.hide(nil) }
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
        modifiers.show(index.map { $0 + 1 } ?? 0)
        key.show(shortcut.flatMap { Self.keys.firstIndex(of: $0.key) } ?? key.indexOfSelectedItem)
        let ready = preferences.state != nil && !preferences.isSavingShortcut
        modifiers.isEnabled = ready
        key.isEnabled = ready && shortcut != nil
        problem.stringValue = text ?? ""
        problem.isHidden = text == nil
    }

    func close() { window.close() }
}

/// AppKit shows a new choice while its menu still closes, before anything can be saved. This one
/// shows, and tells VoiceOver, only what `show` was given.
final class CommittedPopUp: NSPopUpButton {
    func show(_ index: Int) {
        selectItem(at: index)
        guard let cell = cell as? NSPopUpButtonCell else { return }
        let title = itemTitle(at: index)
        cell.usesItemFromMenu = false
        cell.menuItem = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        cell.setAccessibilityValue(title)
    }
}
