import AppKit
import TurnliltBindings

/// The menu bar menu. Order and words follow docs/design/design-system/components/Native/README.md.
@MainActor
final class StatusMenu {
    /// Only the first one present is shown.
    enum Problem: Int, CaseIterable {
        case profile, shortcutSave, placementSave, shortcutConflict
    }

    let menu = NSMenu()
    let notice = NSMenuItem()
    let settings: ActionItem
    private let sampleHeader = NSMenuItem(title: "Sample Data, Not Recording", action: nil, keyEquivalent: "")
    let stop: ActionItem
    let hide: ActionItem
    let show: ActionItem
    private let sample = NSMenuItem(title: "Sample Data", action: nil, keyEquivalent: "")
    private let separators = [NSMenuItem.separator(), .separator(), .separator()]
    private var problems: [Problem: String] = [:]

    init(settings openSettings: @escaping () -> Void) {
        settings = ActionItem("Settings…", openSettings)
        stop = ActionItem("Stop Meeting")
        hide = ActionItem("Hide Suggestions")
        show = ActionItem("Show Suggestions")
        menu.autoenablesItems = false
        for item in [notice, sampleHeader] { item.isEnabled = false }
        notice.setAccessibilityEnabled(false) // its view would make VoiceOver announce an action
        settings.isEnabled = false
        let quit = NSMenuItem(title: "Quit Turnlilt", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        for item in [sampleHeader, notice, stop, hide, show, separators[0], sample, separators[1], settings,
            separators[2], quit] { menu.addItem(item) }
        render(.noMeeting, shortcut: nil)
        showProblem()
    }

    /// Adds the menu that stands in for a call. Never present in an ordinary launch.
    func addSample(_ items: NSMenu) { sample.submenu = items }

    func render(_ presentation: Presentation, shortcut: Shortcut?) {
        let meeting = presentation != .noMeeting
        stop.isHidden = !meeting
        hide.isHidden = !meeting || presentation != .visible
        show.isHidden = !meeting || presentation == .visible
        sampleHeader.isHidden = sample.submenu == nil || !meeting
        sample.isHidden = sample.submenu == nil
        separators[0].isHidden = !meeting
        separators[1].isHidden = sample.isHidden
        hide.keyEquivalent = shortcut?.key.lowercased() ?? ""
        hide.keyEquivalentModifierMask = shortcut?.menuModifiers ?? []
    }

    func set(_ problem: Problem, _ message: String?) {
        problems[problem] = message
        showProblem()
    }

    private func showProblem() {
        let message = Problem.allCases.lazy.compactMap { self.problems[$0] }.first
        notice.title = message ?? ""
        notice.view = message.map(Self.line)
        notice.isHidden = message == nil
    }

    /// AppKit dims the text of an item that does nothing, whatever its color. A view keeps the
    /// contrast of ordinary text and never highlights. The icon tells it from an action.
    private static func line(_ message: String) -> NSView {
        let label = NSTextField(labelWithString: message)
        label.font = .menuFont(ofSize: 0)
        label.sizeToFit()
        let symbol = NSImage(systemSymbolName: "exclamationmark.triangle", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: NSFont.systemFontSize, weight: .regular))
        let icon = NSImageView(image: symbol ?? NSImage())
        icon.contentTintColor = Theme.warning
        icon.sizeToFit()
        icon.setAccessibilityElement(false)
        icon.cell?.setAccessibilityElement(false)
        label.setFrameOrigin(NSPoint(x: 14 + icon.frame.width + 4, y: 3)) // the icon lines up with the items below
        icon.setFrameOrigin(NSPoint(x: 14, y: 3 + (label.frame.height - icon.frame.height) / 2))
        label.setAccessibilityElement(false)
        label.cell?.setAccessibilityElement(false) // the item already has the text as its title
        let view = NSView(frame: NSRect(x: 0, y: 0, width: label.frame.maxX + 12, height: label.frame.height + 6))
        [icon, label].forEach(view.addSubview)
        return view
    }

    /// Nil when a retry worked.
    func finished(_ request: PreferencesClient.Request, _ error: Error?) {
        switch request {
        case .read: set(.profile, error.map(Self.message))
        case .shortcut: set(.shortcutSave, error.map { _ in "Couldn’t save the shortcut. Try again." })
        case .placement:
            set(.placementSave, error.map { _ in "Couldn’t save the panel position. Move the panel to try again." })
        }
    }

    /// Why the profile could not be opened or read.
    static func message(for error: Error) -> String {
        switch error as? TurnliltError {
        case .Failed("store.in_use", _): "Another copy of Turnlilt is using this profile."
        case .Failed("store.incompatible", _): "This profile needs a newer version of Turnlilt."
        case .Failed("store.migration_failed", _): "Couldn’t update this profile. Your data is unchanged."
        case .Failed("store.unavailable", _): "Turnlilt couldn’t read this profile."
        default: "Turnlilt couldn’t complete this request."
        }
    }
}

final class ActionItem: NSMenuItem {
    var run: () -> Void

    init(_ title: String, _ run: @escaping () -> Void = {}) {
        self.run = run
        super.init(title: title, action: #selector(choose), keyEquivalent: "")
        target = self
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError("not used") }

    @objc private func choose() { run() }
}
