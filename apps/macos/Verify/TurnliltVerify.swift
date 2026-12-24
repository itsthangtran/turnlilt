// Turnlilt Verify drives one Turnlilt process through its real status menu, one step per launch.
// It observes and acts only. journeys.mjs decides whether what it saw is correct.
//
//   open -W -n "Turnlilt Verify.app" --args --step <name> --dir <step dir> --owner <pid> [--pid <pid>]
//
// Steps: doctor, inspect, toggle, quit. The result is <step dir>/result.json. While the menu is
// open it writes window.json and waits for `captured`, so the runner can take a screenshot.
// It exits early when the runner removes the step directory or dies.
import AppKit
import ApplicationServices

let toggleTitle = "Keep Suggestions Floating"
let quitTitle = "Quit Turnlilt"
/// Only catches a hang. The slow writes that journeys plant take many times longer on a busy Mac.
let patience = 120.0
/// How long a chosen action may take to show any effect before it counts as ignored.
let reaction = 30.0

struct Item: Codable, Equatable {
    var title: String
    var enabled: Bool
    var checked: Bool
}

struct Window: Codable {
    var layer: Int
    var width: Double
    var height: Double
}

struct Sample: Codable {
    /// Read no later than this many milliseconds after the press.
    var ms: Int
    var items: [Item]
}

struct StepResult: Codable {
    var step: String
    /// `done`, `failed` (Turnlilt could not be driven) or `environment`.
    var outcome = "done"
    var reason: String?
    var trusted: Bool?
    var screenLocked: Bool?
    var statusTitle: String?
    /// False when Turnlilt did not finish starting, or the change, in time.
    var settled: Bool?
    /// The open menu, before any action.
    var menu: [Item]?
    /// Whether Turnlilt has a Dock icon.
    var dockIcon: Bool?
    /// Turnlilt's windows on screen after the menu closed, without the menu bar item.
    var windows: [Window]?
    /// The titles of the windows Turnlilt offers through the Accessibility API.
    var windowTitles: [String]?
    /// When the toggle was pressed, in milliseconds since 1970.
    var pressedAt: Int?
    /// Each distinct menu state after the press.
    var samples: [Sample]?
}

enum StepError: Error {
    case failed(String)
    case environment(String)
}

/// Polls until `body` returns a value or the time is up.
func poll<T>(_ seconds: Double, _ body: () throws -> T?) rethrows -> T? {
    let deadline = Date().addingTimeInterval(seconds)
    repeat {
        if let value = try body() { return value }
        Thread.sleep(forTimeInterval: 0.02)
    } while Date() < deadline
    return nil
}

struct StatusMenu {
    private let pid: pid_t
    private let application: AXUIElement

    init(pid: pid_t) {
        self.pid = pid
        application = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(application, 2)
    }

    /// Nil when the element does not have the attribute. Waits while Turnlilt is too busy to
    /// answer, so that a missing answer is never read as an unchecked or disabled item.
    private func attribute(_ element: AXUIElement, _ name: String) throws -> CFTypeRef? {
        var value: CFTypeRef?
        let answer = try poll(patience) { () throws -> AXError? in
            guard kill(pid, 0) == 0 else { throw StepError.failed("Turnlilt ended by itself") }
            let result = AXUIElementCopyAttributeValue(element, name as CFString, &value)
            return result == .cannotComplete ? nil : result
        }
        switch answer {
        case .success: return value
        case .noValue, .attributeUnsupported, .invalidUIElement: return nil
        case .apiDisabled: throw StepError.environment("macOS refused control of Turnlilt")
        case nil: throw StepError.failed("Turnlilt does not answer")
        case let error?:
            throw StepError.environment("reading the menu returned the unexpected error \(error.rawValue)")
        }
    }

    private func children(_ element: AXUIElement) throws -> [AXUIElement] {
        try attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? []
    }

    private func title(_ element: AXUIElement) throws -> String {
        try attribute(element, kAXTitleAttribute) as? String ?? ""
    }

    private func statusItem() throws -> AXUIElement? {
        guard let bar = try attribute(application, "AXExtrasMenuBar") else { return nil }
        return try children(bar as! AXUIElement).first // The attribute's only type is an element.
    }

    private func menu() throws -> AXUIElement? {
        try statusItem().flatMap { try children($0).first }
    }

    func statusTitle() throws -> String? {
        try statusItem().map(title)
    }

    /// Separators have no title and are left out.
    func items() throws -> [Item] {
        guard let menu = try menu() else { return [] }
        return try children(menu).compactMap { element in
            let title = try title(element)
            guard !title.isEmpty else { return nil }
            return Item(title: title,
                enabled: try attribute(element, kAXEnabledAttribute) as? Bool ?? false,
                checked: !(try attribute(element, kAXMenuItemMarkCharAttribute) as? String ?? "").isEmpty)
        }
    }

    private func onScreen() -> [[CFString: Any]] {
        let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[CFString: Any]]
        return windows?.filter { $0[kCGWindowOwnerPID] as? pid_t == pid } ?? []
    }

    /// Windows at the level of an open menu. Any that exist before the menu opens are not the menu.
    private func menuLevelWindows() -> Set<CGWindowID> {
        Set(onScreen().compactMap {
            $0[kCGWindowLayer] as? Int == Int(CGWindowLevelForKey(.popUpMenuWindow))
                ? $0[kCGWindowNumber] as? CGWindowID : nil
        })
    }

    /// Call this while the menu is closed. Some macOS versions give the menu bar item a window of
    /// its own, which is left out by its level and height.
    func windows() -> [Window] {
        onScreen().compactMap {
            let layer = $0[kCGWindowLayer] as? Int ?? 0
            let bounds = $0[kCGWindowBounds] as? [String: Double] ?? [:]
            let window = Window(layer: layer, width: bounds["Width"] ?? 0, height: bounds["Height"] ?? 0)
            return layer == Int(CGWindowLevelForKey(.statusWindow)) && window.height <= 40 ? nil : window
        }
    }

    func windowTitles() throws -> [String] {
        try (attribute(application, kAXWindowsAttribute) as? [AXUIElement] ?? []).map(title)
    }

    func open() throws -> CGWindowID {
        guard let item = try statusItem() else { throw StepError.failed("Turnlilt shows no status item") }
        let before = menuLevelWindows()
        // The press can return only after the menu closes, so it gets its own thread. The
        // element is immutable and is not used again here.
        nonisolated(unsafe) let target = item
        Thread.detachNewThread { _ = AXUIElementPerformAction(target, kAXPressAction as CFString) }
        guard let window = poll(patience, { menuLevelWindows().subtracting(before).first }) else { throw StepError.failed("the menu did not open") }
        return window
    }

    func press(_ name: String) throws {
        guard let menu = try menu(), let item = try children(menu).first(where: { try title($0) == name }) else {
            throw StepError.failed("the menu has no item named \(name)")
        }
        let result = AXUIElementPerformAction(item, kAXPressAction as CFString)
        guard result == .success else { throw StepError.failed("pressing \(name) returned \(result.rawValue)") }
    }

    func close(_ window: CGWindowID) throws {
        if let menu = try menu() { AXUIElementPerformAction(menu, kAXCancelAction as CFString) }
        guard poll(patience, { menuLevelWindows().contains(window) ? nil : true }) != nil else {
            throw StepError.failed("the menu did not close")
        }
    }
}

struct Step: Sendable {
    let name: String
    let dir: URL
    let owner: pid_t
    let pid: pid_t?

    init?(arguments: [String]) {
        func option(_ name: String) -> String? {
            guard let index = arguments.firstIndex(of: name), index + 1 < arguments.count else { return nil }
            return arguments[index + 1]
        }
        guard let name = option("--step"), let dir = option("--dir"),
              let owner = option("--owner").flatMap({ pid_t($0) }) else { return nil }
        self.name = name
        self.dir = URL(fileURLWithPath: dir)
        self.owner = owner
        pid = option("--pid").flatMap { pid_t($0) }
    }

    private func exists(_ name: String) -> Bool {
        FileManager.default.fileExists(atPath: dir.appendingPathComponent(name).path)
    }

    private func write(_ value: some Encodable, to name: String) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(value).write(to: dir.appendingPathComponent(name), options: .atomic)
    }

    func watchRunner() {
        while FileManager.default.fileExists(atPath: dir.path), kill(owner, 0) == 0 {
            Thread.sleep(forTimeInterval: 0.05)
        }
        exit(1)
    }

    func runAndExit() {
        var result = StepResult(step: name)
        do {
            try perform(&result)
        } catch StepError.failed(let reason) {
            result.outcome = "failed"
            result.reason = reason
        } catch StepError.environment(let reason) {
            result.outcome = "environment"
            result.reason = reason
        } catch {
            result.outcome = "environment"
            result.reason = "Turnlilt Verify could not write to the step directory"
        }
        // The runner treats a missing result as an environment problem.
        exit((try? write(result, to: "result.json")) == nil ? 1 : 0)
    }

    private func perform(_ result: inout StepResult) throws {
        let session = CGSessionCopyCurrentDictionary() as? [String: Any]
        result.screenLocked = session?["CGSSessionScreenIsLocked"] as? Bool ?? false
        if name == "doctor" {
            // Never prompts. True means this app holds a grant; only a step against Turnlilt
            // proves that the grant covers Turnlilt.
            result.trusted = AXIsProcessTrusted()
            return
        }
        guard ["inspect", "toggle", "quit"].contains(name), let pid else {
            throw StepError.environment("unknown step or missing --pid")
        }
        let menu = StatusMenu(pid: pid)
        result.settled = try poll(patience) { Self.hasStarted(try menu.items()) ? true : nil } ?? false
        let window = try menu.open()
        result.statusTitle = try menu.statusTitle()
        result.menu = try menu.items()
        try write(["windowID": window], to: "window.json")
        guard poll(patience, { exists("captured") ? true : nil }) != nil else {
            throw StepError.environment("the runner took no screenshot")
        }
        switch name {
        case "toggle":
            let start = Date()
            result.pressedAt = Int(start.timeIntervalSince1970 * 1000)
            try menu.press(toggleTitle)
            var samples: [Sample] = []
            var pending = false
            result.settled = try poll(patience) {
                let items = try menu.items()
                guard let toggle = items.first(where: { $0.title == toggleTitle }) else { return nil }
                let elapsed = Date().timeIntervalSince(start)
                if samples.last?.items != items {
                    samples.append(Sample(ms: Int(elapsed * 1000) + 1, items: items))
                }
                pending = pending || !toggle.enabled
                if pending { return toggle.enabled ? true : nil }
                return elapsed > reaction ? false : nil
            } ?? false
            result.samples = samples
        case "quit": try menu.press(quitTitle)
        default:
            try menu.close(window)
            // Last, so that a window which opens a moment after the menu item is seen too.
            result.dockIcon = NSRunningApplication(processIdentifier: pid)?.activationPolicy == .regular
            result.windows = menu.windows()
            result.windowTitles = try menu.windowTitles()
        }
    }

    /// Startup is over when the action is usable or the menu shows a problem.
    private static func hasStarted(_ items: [Item]) -> Bool {
        items.contains { $0.title == toggleTitle ? $0.enabled : $0.title != quitTitle }
    }
}

@main
enum TurnliltVerify {
    @MainActor
    static func main() {
        guard let step = Step(arguments: CommandLine.arguments) else {
            FileHandle.standardError.write(Data("usage: --step <name> --dir <dir> --owner <pid> [--pid <pid>]\n".utf8))
            exit(64)
        }
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        Thread.detachNewThread(step.watchRunner)
        Thread.detachNewThread(step.runAndExit)
        app.run()
    }
}
