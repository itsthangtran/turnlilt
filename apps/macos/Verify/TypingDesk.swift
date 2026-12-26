// The call in the focus journey: a fullscreen window with a focused text field. Letters arrive in
// the app's event queue all the time, addressed to whatever window has the keyboard, and the desk
// counts each moment at which it was not this one.
//
// These are not real key presses. Posting those needs a wider permission than this app may have.
// The desk proves that the call's app stays active and its window keeps the keyboard, which decides
// where macOS sends real keys. Real typing is on the device checklist.
import AppKit

struct Typing: Codable {
    var sent: Int
    /// What arrived in the text field, compared with what was sent.
    var received: Int
    var matches: Bool
    /// How often the window lost the keyboard, and the app lost its active state.
    var resignedKey: Int
    var resignedActive: Int
    /// Letters sent while the window did not have the keyboard.
    var awayTicks: Int
    /// Ticks with the panel on screen, and those where it was in front of the fullscreen window.
    var panelTicks: Int
    var panelInFrontTicks: Int
    /// Whether the window was still fullscreen at the end.
    var fullscreen: Bool
}

/// Inserts exactly what arrives. An input method or autocorrection would change the letters.
private final class PlainField: NSTextView {
    override func keyDown(with event: NSEvent) {
        textStorage?.append(NSAttributedString(string: event.characters ?? ""))
    }
}

@MainActor
final class TypingDesk {
    private let window: NSWindow
    private let field = PlainField(frame: NSRect(x: 0, y: 0, width: 800, height: 400))
    private var timer: Timer?
    private var app: TurnliltApp?
    private var sent = ""
    private var typing = Typing(sent: 0, received: 0, matches: false, resignedKey: 0, resignedActive: 0,
        awayTicks: 0, panelTicks: 0, panelInFrontTicks: 0, fullscreen: false)
    private var entered = false
    private(set) var hasLeft = false

    init() {
        // For this process only, and never stored. While a fullscreen window hides the menu bar, macOS
        // does not offer the items in it to the Accessibility API.
        UserDefaults.standard.setVolatileDomain(["AppleMenuBarVisibleInFullscreen": true], forName: UserDefaults.argumentDomain)
        window = NSWindow(contentRect: NSRect(x: 100, y: 100, width: 800, height: 500),
            styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        window.title = "Turnlilt Verify call"
        window.isReleasedWhenClosed = false
        window.collectionBehavior = [.fullScreenPrimary]
        window.contentView = field
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(field)
        NotificationCenter.default.addObserver(forName: NSWindow.didEnterFullScreenNotification, object: window, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.entered = true }
        }
        NotificationCenter.default.addObserver(forName: NSWindow.didExitFullScreenNotification, object: window, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.hasLeft = true }
        }
        window.toggleFullScreen(nil)
    }

    var hasKeyboard: Bool { NSApp.isActive && window.isKeyWindow && window.firstResponder === field }
    /// Whether the user still sees the fullscreen Space of the call.
    var isInFront: Bool { window.isOnActiveSpace }
    var isReady: Bool { entered && hasKeyboard }

    /// Goes to the front, as when the user clicks the call.
    func takeFront() {
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
    }

    /// Lets the second copy of this app go to the front, as when the user switches to another app.
    /// Returns its PID. macOS can still refuse.
    func giveFront() -> pid_t? {
        let copies = NSRunningApplication.runningApplications(withBundleIdentifier: Bundle.main.bundleIdentifier ?? "")
        guard let other = copies.first(where: { $0 != .current }) else { return nil }
        NSApp.yieldActivation(to: other)
        other.activate(from: .current)
        return other.processIdentifier
    }

    func watch(_ pid: pid_t) { app = TurnliltApp(pid: pid) }

    func start() {
        let center = NotificationCenter.default
        center.addObserver(forName: NSWindow.didResignKeyNotification, object: window, queue: nil) { [weak self] _ in
            MainActor.assumeIsolated { self?.typing.resignedKey += 1 }
        }
        center.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: nil) { [weak self] _ in
            MainActor.assumeIsolated { self?.typing.resignedActive += 1 }
        }
        timer = Timer.scheduledTimer(withTimeInterval: 0.03, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
    }

    private func tick() {
        if !hasKeyboard { typing.awayTicks += 1 }
        let letter = String(UnicodeScalar(UInt8(97 + sent.count % 26)))
        sent += letter
        // Without a key window the event has no window, and AppKit drops it, like a real lost key.
        let target = NSApp.isActive ? NSApp.keyWindow?.windowNumber ?? 0 : 0
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            NSApp.postEvent(NSEvent.keyEvent(with: type, location: .zero, modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: target, context: nil,
                characters: letter, charactersIgnoringModifiers: letter, isARepeat: false, keyCode: 0)!, atStart: false)
        }
        // Front to back.
        let order = (CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[CFString: Any]] ?? [])
            .compactMap { $0[kCGWindowNumber] as? CGWindowID }
        if let panel = app?.panelID, let front = order.firstIndex(of: panel) {
            typing.panelTicks += 1
            if let call = order.firstIndex(of: CGWindowID(window.windowNumber)), front < call { typing.panelInFrontTicks += 1 }
        }
    }

    /// Call this after `stop`. The change of Space would close a menu that the next step opens.
    func leaveFullscreen() { window.toggleFullScreen(nil) }

    func stop() -> Typing {
        timer?.invalidate()
        // Lets the letters that are still queued arrive.
        while let event = NSApp.nextEvent(matching: .any, until: nil, inMode: .default, dequeue: true) { NSApp.sendEvent(event) }
        typing.sent = sent.count
        typing.received = field.string.count
        typing.matches = field.string == sent
        typing.fullscreen = window.styleMask.contains(.fullScreen)
        return typing
    }
}
