import AppKit
import TurnliltBindings

@MainActor
final class Application: NSObject, NSApplicationDelegate {
    private var status: NSStatusItem?
    private var core: TurnliltCore?
    private let preferences = PreferencesMenu()
    private var startup: Task<TurnliltCore, Error>?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        status = item
        item.button?.title = "Turnlilt"
        item.menu = preferences.menu
        guard bindingsMatchLinkedCore() else {
            preferences.showProblem("Turnlilt components don’t match. Rebuild the app.")
            return
        }
        let arguments = CommandLine.arguments
        let opening = Task.detached {
            let path: String
            if let index = arguments.firstIndex(of: "--profile") {
                guard index + 1 < arguments.count else { throw CocoaError(.fileNoSuchFile) }
                path = arguments[index + 1]
            } else {
                path = try FileManager.default.url(for: .applicationSupportDirectory,
                    in: .userDomainMask, appropriateFor: nil, create: true)
                    .appendingPathComponent("com.itsthangtran.turnlilt").path
            }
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
            } catch {
                if !opening.isCancelled { preferences.fail(error) }
            }
        }
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        startup?.cancel()
        preferences.close()
        Task {
            _ = await startup?.result
            await preferences.pending?.value
            core = nil
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}

let app = NSApplication.shared
let delegate = Application()
app.delegate = delegate
app.run()
