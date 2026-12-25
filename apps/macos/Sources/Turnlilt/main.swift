import AppKit
import Carbon.HIToolbox
import TurnliltBindings

@MainActor
final class Application: NSObject, NSApplicationDelegate, NSMenuDelegate {
    private let options: LaunchOptions
    private var status: NSStatusItem?
    private var core: TurnliltCore?
    private var startup: Task<TurnliltCore, Error>?
    let preferences = PreferencesClient()
    private let shortcut = HideShortcut()
    private lazy var settings = SettingsWindow(preferences: preferences)
    private lazy var menu = StatusMenu { [weak self] in self?.settings.show() }
    private(set) var panel: PanelController?
    private var sample: SampleMeeting?

    init(options: LaunchOptions) {
        self.options = options
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.mainMenu = Self.mainMenu()
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        status = item
        item.button?.title = "Turnlilt"
        item.menu = menu.menu
        guard bindingsMatchLinkedCore() else {
            menu.set(.profile, "Turnlilt components don’t match. Rebuild the app.")
            return
        }
        menu.menu.delegate = self
        preferences.changed = { [weak self] in self?.render() }
        preferences.finished = { [weak self] in self?.menu.finished($0, $1) }
        shortcut.pressed = { [weak self] in self?.panel?.send(.hide) }
        // The same letter can be on another key now.
        DistributedNotificationCenter.default().addObserver(self, selector: #selector(keyboardChanged),
            name: NSNotification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String), object: nil)
        let path = options.profile ?? LaunchOptions.ownProfile()
        let opening = Task.detached {
            guard let path else { throw CocoaError(.fileNoSuchFile) }
            try Task.checkCancellation()
            return try TurnliltCore.open(profileDir: path)
        }
        startup = opening
        Task {
            defer { startup = nil }
            do {
                let root = try await opening.value
                guard !opening.isCancelled else { return }
                core = root
                await preferences.attach(to: root)
                guard !opening.isCancelled else { return }
                start(root)
            } catch {
                if !opening.isCancelled { menu.set(.profile, StatusMenu.message(for: error)) }
            }
        }
    }

    private func start(_ core: TurnliltCore) {
        let panel = PanelController(core: core, preferences: preferences)
        self.panel = panel
        panel.changed = { [weak self] in self?.render() }
        menu.hide.run = { [weak panel] in panel?.send(.hide) }
        menu.show.run = { [weak panel] in panel?.send(.show) }
        menu.stop.run = { [weak panel] in panel?.stop() }
        if options.sampleMeeting {
            let sample = SampleMeeting(panel: panel)
            self.sample = sample
            menu.addSample(sample.makeMenu())
            sample.start()
        }
        render()
    }

    /// Shows the committed preferences and the panel's state in the menu and Settings.
    private func render() {
        menu.settings.isEnabled = preferences.state != nil && panel != nil
        shortcut.register(preferences.state?.hideShortcut)
        let conflict = shortcut.status == .unavailable
            ? shortcut.shortcut.map { "\($0.symbols)\($0.key) is used by macOS or another app. Choose another shortcut in Settings." }
            : nil
        menu.set(.shortcutConflict, conflict)
        menu.render(panel?.presentation ?? .noMeeting,
            shortcut: shortcut.status == .active ? shortcut.shortcut : nil)
        settings.render(problem: menu.notice.isHidden ? nil : menu.notice.title)
    }

    @objc private func keyboardChanged() {
        shortcut.register(nil)
        render()
    }

    /// Tries a shortcut again whose other user may have quit.
    func menuNeedsUpdate(_ menu: NSMenu) {
        if shortcut.status == .unavailable { render() }
    }

    /// Never shown, because Turnlilt has no Dock icon. It gives its windows the usual shortcuts.
    private static func mainMenu() -> NSMenu {
        let file = NSMenu(title: "File")
        file.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        let main = NSMenu()
        main.addItem(withTitle: "File", action: nil, keyEquivalent: "").submenu = file
        return main
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        close()
        Task {
            await finish()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }

    /// Takes everything off the screen and accepts nothing new.
    func close() {
        startup?.cancel()
        preferences.close()
        shortcut.close()
        panel?.close()
        settings.close()
    }

    /// Waits for saves that were already accepted, then releases the profile.
    func finish() async {
        _ = await startup?.result
        await preferences.pending?.value
        sample = nil
        panel = nil
        core = nil
    }
}

let options: LaunchOptions
do {
    options = try LaunchOptions(arguments: CommandLine.arguments)
    if options.sampleMeeting, let profile = options.profile { try LaunchOptions.prepareSampleProfile(profile) }
} catch let error as LaunchOptions.Invalid {
    FileHandle.standardError.write(Data("Turnlilt: \(error.message)\n".utf8))
    exit(64)
}
let app = NSApplication.shared
let delegate = Application(options: options)
app.delegate = delegate
app.run()
