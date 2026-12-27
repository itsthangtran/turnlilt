// Starts Turnlilt.app with a sample profile, looks at its menu bar item and its panel, and quits it.
// Takes no picture. macOS lists no window of the app for the item, so this reads it through
// accessibility. The terminal needs that permission, which GitHub's runners have. It never asks.
//
//   swift apps/turnlilt/scripts/launch-check.swift <Turnlilt.app>
import AppKit

func fail(_ message: String) -> Never {
    print("FAIL \(message)")
    exit(1)
}

/// Waits on the run loop, which NSRunningApplication needs to notice changes.
func wait(_ seconds: Double, for condition: () -> Bool) -> Bool {
    let end = Date(timeIntervalSinceNow: seconds)
    while Date() < end {
        if condition() { return true }
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
    }
    return condition()
}

func layers(of pid: pid_t) -> [Int] {
    let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[CFString: Any]] ?? []
    return windows.filter { $0[kCGWindowOwnerPID] as? pid_t == pid }.compactMap { $0[kCGWindowLayer] as? Int }
}

func menuBarItems(of pid: pid_t) -> Int {
    var bar: CFTypeRef?
    var items: CFTypeRef?
    let app = AXUIElementCreateApplication(pid)
    guard AXUIElementCopyAttributeValue(app, "AXExtrasMenuBar" as CFString, &bar) == .success, let bar,
          AXUIElementCopyAttributeValue(bar as! AXUIElement, kAXChildrenAttribute as CFString, &items) == .success
    else { return 0 }
    return (items as? [AXUIElement])?.count ?? 0
}

guard CommandLine.arguments.count == 2 else { fail("usage: launch-check.swift <Turnlilt.app>") }
guard AXIsProcessTrusted() else { fail("no accessibility permission, so nothing was checked") }
let program = URL(fileURLWithPath: CommandLine.arguments[1]).appendingPathComponent("Contents/MacOS/Turnlilt")
let profile = FileManager.default.temporaryDirectory.appendingPathComponent("turnlilt-launch-\(UUID().uuidString)")
defer { try? FileManager.default.removeItem(at: profile) }

let app = Process()
app.executableURL = program
app.arguments = ["--profile", profile.path, "--sample-meeting"]
do { try app.run() } catch { fail("the app did not start: \(error.localizedDescription)") }
print("info macOS \(ProcessInfo.processInfo.operatingSystemVersionString)")

guard wait(20, for: { !app.isRunning || menuBarItems(of: app.processIdentifier) > 0 }), app.isRunning else {
    let seen = layers(of: app.processIdentifier)
    let running = app.isRunning
    app.terminate()
    fail("no menu bar item; running \(running), layers \(seen)")
}
_ = wait(2, for: { false })
let items = menuBarItems(of: app.processIdentifier)
let panels = layers(of: app.processIdentifier).filter { $0 == Int(CGWindowLevelForKey(.floatingWindow)) }.count
let memory = Process()
memory.executableURL = URL(fileURLWithPath: "/usr/bin/footprint")
memory.arguments = [String(app.processIdentifier)]
if (try? memory.run()) != nil { memory.waitUntilExit() }
print("info window layers: \(layers(of: app.processIdentifier))")
guard FileManager.default.fileExists(atPath: profile.appendingPathComponent("turnlilt.sqlite3").path) else {
    app.terminate()
    fail("the profile was not opened")
}
guard let running = NSRunningApplication(processIdentifier: app.processIdentifier) else { fail("the app is not registered") }
guard !running.isActive else { fail("the app took the keyboard at launch") }
_ = running.terminate()
guard wait(10, for: { !app.isRunning }) else {
    app.terminate()
    fail("Quit did not end the app")
}
guard app.terminationReason == .exit, app.terminationStatus == 0 else {
    fail("the app ended with \(app.terminationReason.rawValue), status \(app.terminationStatus)")
}
guard items == 1 else { fail("\(items) menu bar items, expected 1") }
guard panels == 1 else { fail("\(panels) panels, expected 1") }
print("ok   started, one menu bar item, one panel, profile opened, not active, clean quit")
