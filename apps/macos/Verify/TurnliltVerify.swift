// Turnlilt Verify drives one Turnlilt process, one step per launch. It observes and acts only.
// journeys.mjs decides whether what it saw is correct.
//
//   open -W -n "Turnlilt Verify.app" --args --step <name> --dir <step dir> --owner <pid> [--pid <pid>]
//
// Steps:
//   doctor   reports the permission and the lock state
//   inspect  opens the menu, has it captured and closes it
//   act      runs the actions in <step dir>/actions.json and records what each one led to
//   focus    the same, behind a fullscreen window of its own that is being typed in. Writes
//            ready.json when the typing has started and waits for app.json with Turnlilt's PID,
//            so that the launch itself is covered. Needs an unlocked screen.
//   other    is another app with an ordinary window until <step dir>/release exists
//   hold     holds a global shortcut until <step dir>/release exists
//   quit     opens the menu, has it captured and chooses Quit
//
// The result is <step dir>/result.json. For a picture it writes capture.json and waits until the
// runner removes that file. It exits early when the runner removes the step directory or dies.
import AppKit
import ApplicationServices
import Carbon.HIToolbox

struct Action: Codable {
    /// What to do. `Step.act` lists the names.
    var `do`: String
    /// The item, button, value or message.
    var title: String?
    /// The title of the window, or none for the panel.
    var window: String?
    /// The menu items that lead to the wanted one, or the words to write.
    var path: [String]?
    var x: Double?
    var y: Double?
}

struct Point: Codable {
    var x: Double
    var y: Double
}

struct ActionResult: Codable {
    var action: Action
    var startedAt: Int
    /// False when the state never settled, or the awaited message never came.
    var settled: Bool
    /// Every distinct state after the action. The last one is where it settled.
    var samples: [Sample]
    /// For shortcut: whether another app holds it. For offers: whether the item can be chosen.
    var taken: Bool?
    /// For copies: what the button put on the clipboard.
    var copied: String?
    /// For keyboard: whether the call had it in time. For inView: whether it came into view.
    var reached: Bool?
    /// In the focus step: whether the user is still in the fullscreen Space of the call.
    var inCall: Bool?
}

struct StepResult: Codable {
    var step: String
    /// `done`, `failed` (Turnlilt could not be driven) or `environment`.
    var outcome = "done"
    var reason: String?
    var trusted: Bool?
    /// Where the user's pointer is, from the top left corner of the first screen.
    var pointer: Point?
    var screenLocked: Bool?
    /// False when Turnlilt did not finish starting in time.
    var settled: Bool?
    var statusTitle: String?
    /// The open menu.
    var menu: [Item]?
    /// Whether Turnlilt has a Dock icon.
    var dockIcon: Bool?
    /// Turnlilt's windows on screen after the menu closed, without the menu bar item.
    var windows: [Window]?
    /// The titles of the windows Turnlilt offers through the Accessibility API.
    var windowTitles: [String]?
    /// The usable area of the display where the panel first belongs, from the top left corner.
    var display: Box?
    var before: Snapshot?
    var actions: [ActionResult]?
    var typing: Typing?
}

/// The test shortcut for `hold` and `shortcut`: Control-Shift-Command with this letter.
@MainActor
enum Shortcuts {
    private static let codes = ["H": kVK_ANSI_H, "J": kVK_ANSI_J]
    private static var held: EventHotKeyRef?

    /// False when another app holds it. Keeps it only when asked to.
    static func take(_ letter: String, keep: Bool) -> Bool? {
        guard let code = codes[letter] else { return nil }
        var hotKey: EventHotKeyRef?
        let result = RegisterEventHotKey(UInt32(code), UInt32(controlKey | shiftKey | cmdKey),
            EventHotKeyID(signature: 0x546C_5666, id: 1), GetApplicationEventTarget(),
            OptionBits(kEventHotKeyExclusive), &hotKey)
        if keep { held = hotKey } else if let hotKey { UnregisterEventHotKey(hotKey) }
        switch Int(result) {
        case Int(noErr): return true
        case eventHotKeyExistsErr: return false
        default: return nil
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
            result.reason = "Turnlilt Verify could not use the step directory"
        }
        // The runner treats a missing result as an environment problem.
        exit((try? write(result, to: "result.json")) == nil ? 1 : 0)
    }

    /// Has the runner take a picture of one window.
    private func capture(_ window: CGWindowID?, _ name: String, mayBeSparse: Bool = false) throws {
        guard let window else { throw StepError.failed("there is no window to capture for \(name)") }
        struct Request: Encodable {
            var windowID: CGWindowID
            var name: String
            var mayBeSparse: Bool
        }
        try write(Request(windowID: window, name: name, mayBeSparse: mayBeSparse), to: "capture.json")
        guard poll(patience, { exists("capture.json") ? nil : true }) != nil else {
            throw StepError.environment("the runner took no picture")
        }
    }

    static func isLocked() -> Bool {
        (CGSessionCopyCurrentDictionary() as? [String: Any])?["CGSSessionScreenIsLocked"] as? Bool ?? false
    }

    private func perform(_ result: inout StepResult) throws {
        result.screenLocked = Self.isLocked()
        switch name {
        case "doctor":
            // Never prompts. True means this app holds a grant; only a step against Turnlilt
            // proves that the grant covers Turnlilt.
            result.trusted = AXIsProcessTrusted()
            result.display = firstDisplay()
            result.pointer = onMain {
                Point(x: NSEvent.mouseLocation.x, y: (NSScreen.screens.first?.frame.maxY ?? 0) - NSEvent.mouseLocation.y)
            }
            return
        case "other":
            let window = onMain {
                let window = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 400, height: 200), styleMask: [.titled],
                    backing: .buffered, defer: false)
                window.title = "Turnlilt Verify other app"
                window.isReleasedWhenClosed = false
                NSApp.setActivationPolicy(.regular)
                window.makeKeyAndOrderFront(nil)
                return window
            }
            defer { onMain { window.orderOut(nil) } }
            try write(["ready"], to: "holding.json")
            while !exists("release") { Thread.sleep(forTimeInterval: 0.02) }
            return
        case "hold":
            guard let action = try actions().first, let letter = action.title,
                  onMain({ Shortcuts.take(letter, keep: true) }) == true else {
                throw StepError.environment("another app already holds the test shortcut")
            }
            try write([letter], to: "holding.json")
            while !exists("release") { Thread.sleep(forTimeInterval: 0.02) }
            return
        default: break
        }
        if name == "focus" { return try focus(&result) }
        guard let pid else { throw StepError.environment("missing --pid") }
        let app = TurnliltApp(pid: pid)
        if name == "firstMenu" {
            // Reading the closed menu makes the app build it again, which would hide a menu that is
            // out of date. So nothing reads it before it opens, and only time tells that the app is ready.
            guard try poll(patience, { try app.statusTitle() == nil ? nil : true }) != nil else {
                throw StepError.failed("Turnlilt shows no status item")
            }
            Thread.sleep(forTimeInterval: 5)
            let window = try app.openMenu()
            Thread.sleep(forTimeInterval: 1) // for what comes late
            result.menu = try app.items()
            try capture(window, "first-menu")
            return try app.closeMenu(window)
        }
        result.settled = try app.waitForStart()
        switch name {
        case "inspect", "quit":
            let window = try app.openMenu()
            result.statusTitle = try app.statusTitle()
            result.menu = try app.items()
            try capture(window, "menu")
            if name == "quit" { return try app.choose(TurnliltApp.quitItem) }
            try app.closeMenu(window)
            // Last, so that a window which opens a moment after the menu item is seen too.
            result.dockIcon = NSRunningApplication(processIdentifier: pid)?.activationPolicy == .regular
            result.windows = app.windows()
            result.windowTitles = try app.windowTitles()
        case "act":
            try act(app, &result)
        default: throw StepError.environment("unknown step")
        }
    }

    private func focus(_ result: inout StepResult) throws {
        guard !Self.isLocked() else {
            throw StepError.environment("the screen is locked, and no window can have the keyboard behind the lock")
        }
        let desk = onMain { TypingDesk() }
        guard poll(20, { onMain { desk.isReady } ? true : nil }) != nil else {
            throw StepError.environment("the test window did not get the keyboard in fullscreen")
        }
        onMain { desk.start() }
        try write(["typing"], to: "ready.json")
        guard poll(patience, { exists("app.json") ? true : nil }) != nil else {
            throw StepError.environment("the runner did not start Turnlilt")
        }
        let app = TurnliltApp(pid: try JSONDecoder().decode([pid_t].self,
            from: Data(contentsOf: dir.appendingPathComponent("app.json")))[0])
        let pid = app.pid
        onMain { desk.watch(pid) }
        defer {
            result.typing = onMain { desk.stop() }
            onMain { desk.leaveFullscreen() }
            _ = poll(20) { onMain { desk.hasLeft } ? true : nil }
        }
        result.settled = try app.waitForStart()
        try act(app, &result, desk)
    }

    private func onMain<T: Sendable>(_ body: @MainActor () -> T) -> T {
        DispatchQueue.main.sync { MainActor.assumeIsolated(body) }
    }

    private func actions() throws -> [Action] {
        try JSONDecoder().decode([Action].self, from: Data(contentsOf: dir.appendingPathComponent("actions.json")))
    }

    /// Where the panel first belongs: the built-in display, or else the current one.
    private func firstDisplay() -> Box? {
        onMain {
            let screens = NSScreen.screens
            let builtIn = screens.first {
                ($0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID).map(CGDisplayIsBuiltin) == 1
            }
            return (builtIn ?? NSScreen.main).map { screen in
                Box(x: screen.visibleFrame.minX, y: screens[0].frame.maxY - screen.visibleFrame.maxY,
                    width: screen.visibleFrame.width, height: screen.visibleFrame.height)
            }
        }
    }

    /// For moves between apps that this harness makes and macOS can refuse. They say nothing about
    /// Turnlilt, so a refusal ends the run and is neither a pass nor a failure of the journey.
    private func require(_ problem: String, _ holds: () -> Bool) throws {
        guard poll(reaction / 3, { holds() ? true : nil }) != nil else { throw StepError.environment(problem) }
    }

    /// Whether `holds` becomes true in time and then stays true for `seconds`.
    private func lasting(_ seconds: Double, _ holds: () -> Bool) -> Bool {
        var since: Date?
        return poll(reaction / 3 + seconds) {
            guard holds() else { since = nil; return nil }
            let start = since ?? Date()
            since = start
            return Date().timeIntervalSince(start) >= seconds ? true : nil
        } ?? false
    }

    /// What `press` puts on the clipboard. The user gets back what he had there, and no result holds it.
    private func copied(by press: () throws -> Void) throws -> String? {
        let (saved, empty) = onMain {
            let board = NSPasteboard.general
            let saved = (board.pasteboardItems ?? []).map { item in
                item.types.reduce(into: [String: Data]()) { $0[$1.rawValue] = item.data(forType: $1) }
            }
            return (saved, board.clearContents())
        }
        defer {
            onMain {
                let board = NSPasteboard.general
                board.clearContents()
                board.writeObjects(saved.map { parts in
                    let item = NSPasteboardItem()
                    for (type, data) in parts { item.setData(data, forType: NSPasteboard.PasteboardType(type)) }
                    return item
                })
            }
        }
        try press()
        return poll(reaction / 3) {
            onMain { NSPasteboard.general.changeCount == empty ? nil : NSPasteboard.general.string(forType: .string) }
        }
    }

    private func act(_ app: TurnliltApp, _ result: inout StepResult, _ desk: TypingDesk? = nil) throws {
        result.display = firstDisplay()
        result.before = try app.settle().samples.last?.state
        result.actions = []
        for action in try actions() {
            var done = ActionResult(action: action, startedAt: Int(Date().timeIntervalSince1970 * 1000), settled: true, samples: [])
            let title = action.title ?? ""
            var awaited: ((Snapshot) -> Bool)?
            // The sample talk repeats after 44 seconds, so a caption can take longer than a reaction.
            var limit: Double?
            switch action.do {
            case "menu": try app.choose(title)
            case "button": try app.pressPanelButton(title)
            case "copies": done.copied = try copied(by: { try app.pressPanelButton(title) })
            case "pickInPanel": try app.pickInPanel(action.path?.first ?? "", of: title)
            case "focusButton": try app.focusPanelButton(title)
            case "scroll": try app.scrollPanel(by: action.y ?? 0)
            case "move": try app.movePanel(by: action.x ?? 0, action.y ?? 0)
            case "press": try app.press(title, in: action.window ?? "")
            case "pick", "pickInRow":
                try app.pick(action.path ?? [], of: title, in: action.window ?? "", isRow: action.do == "pickInRow")
            case "offers": // whether the menu of a row has it
                done.taken = try app.offers(action.path?.first ?? "", of: title, in: action.window ?? "")
            case "write": try app.write(action.path?.first ?? "", into: title, in: action.window ?? "")
            case "return": try app.pressReturn()
            case "save": try app.save(into: title) // `title` is the folder
            case "inView":
                done.reached = lasting(0.5) { (try? app.isInView(title, in: action.window ?? "")) ?? false }
            case "waitForWords": // in the note or in the Library
                awaited = { state in
                    let page = action.window == TurnliltApp.noteTitle ? state.note : state.library
                    return page.map { $0.texts.contains(title) || $0.buttons.contains { $0.contains(title) } } ?? false
                }
            case "closeSettings": try app.closeSettings()
            case "inFront": // `title` is the one of the window
                // It has to last, because macOS can pick another app at the end of a change of Space.
                done.reached = lasting(1) { (try? app.hasKeyboard(title)) ?? false }
            case "switchTo": // `title` is `call` or `other`
                guard let desk else { throw StepError.environment("only the focus step has a call") }
                if title == "call" {
                    onMain { desk.takeFront() }
                    try require("macOS did not let the test call come to the front") { onMain { desk.hasKeyboard } }
                } else {
                    let other = onMain { desk.giveFront() }
                    try require("macOS did not let the second test app come to the front") {
                        !onMain { desk.hasKeyboard }
                            && other.flatMap(NSRunningApplication.init(processIdentifier:))?.isActive == true
                    }
                }
            case "keyboard":
                guard let desk else { throw StepError.environment("only the focus step has a call") }
                done.reached = lasting(2) { onMain { desk.hasKeyboard } } // the call has to keep it
            case "modifiers": try app.chooseSetting(0, title)
            case "key": try app.chooseSetting(1, title)
            case "waitFor": awaited = { $0.menu.contains { $0.title == title } }
            case "waitForNoPanel": awaited = { $0.panel == nil }
            case "waitForHeight": (awaited, limit) = ({ $0.panel?.box.height == action.y }, patience)
            case "waitForText": (awaited, limit) = ({ $0.panel?.texts?.contains(title) == true }, patience)
            case "waitForButton": (awaited, limit) = ({ $0.panel?.buttons?.contains(title) == true }, patience)
            case "waitForSeconds": (awaited, limit) = ({ _ in false }, action.y ?? 0)
            case "capture":
                try capture(app.panelID, title)
            case "captureSettings", "captureNote", "captureLibrary": // the one in front
                try capture(app.windowID(layer: 0), title, mayBeSparse: action.do != "captureSettings")
            case "shortcut":
                let free = onMain { Shortcuts.take(title, keep: false) }
                guard let free else { throw StepError.environment("the test shortcut could not be tried") }
                done.taken = !free
            default: throw StepError.environment("unknown action \(action.do)")
            }
            (done.samples, done.settled) = try app.settle(until: awaited, within: limit)
            done.inCall = desk.map { desk in onMain { desk.isInFront } }
            result.actions!.append(done)
            // The journey fails here. Going on could end in an environment problem that hides it.
            if done.reached == false { return }
        }
        // What was read before and after the change does not fit together.
        if Self.isLocked() != result.screenLocked {
            throw StepError.environment("the screen was locked or unlocked during the step")
        }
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
