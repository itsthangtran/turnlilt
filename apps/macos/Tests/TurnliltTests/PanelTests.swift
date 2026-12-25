import AppKit
import Carbon.HIToolbox
import XCTest
import TurnliltBindings
@testable import Turnlilt

@MainActor
final class PanelTests: XCTestCase {
    private let profile = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)

    override func setUp() async throws { _ = NSApplication.shared }
    override func tearDown() async throws { try? FileManager.default.removeItem(at: profile) }

    private func texts(in view: NSView) -> [NSTextField] {
        view.subviews.flatMap { ($0 as? NSTextField).map { [$0] } ?? texts(in: $0) }
    }

    func testEverySampleFitsWithoutScrollingOrCutting() throws {
        let view = LivePanelView()
        for sample in SampleMeeting.contents {
            view.show(sample, animated: false) {}
            view.frame.size.height = view.fittingHeight
            view.layoutSubtreeIfNeeded()
            for phrase in sample.sentences.map({ $0.joined(separator: "\n") }) {
                let field = try XCTUnwrap(texts(in: view).first { $0.stringValue == phrase }, phrase)
                // Laid out again at its own width, the text needs no more room than it has.
                let needed = try XCTUnwrap(field.cell).cellSize(forBounds: NSRect(x: 0, y: 0, width: field.frame.width, height: 9999))
                XCTAssertLessThanOrEqual(needed.height, field.frame.height, phrase)
                XCTAssertLessThanOrEqual(needed.width, field.frame.width, phrase)
                XCTAssertTrue(view.bounds.contains(field.convert(field.bounds, to: view)), phrase)
            }
        }
    }

    func testTitlesOfTheButtonsAreNotCut() throws {
        for name in [NSAppearance.Name.aqua, .darkAqua] {
            let view = LivePanelView()
            view.appearance = NSAppearance(named: name)
            // This style has a margin in every process. AppKit gives the panel's own style one in the app,
            // but none here, because it looks at the SDK that the running program was linked with.
            for button in [view.hide, view.stop] { button.bezelStyle = .toolbar }
            view.frame.size.height = view.fittingHeight
            view.layoutSubtreeIfNeeded()
            for button in [view.hide, view.stop] {
                XCTAssertGreaterThan(button.alignmentRectInsets.left, 0)
                let room = button.alignmentRect(forFrame: button.frame).size
                XCTAssertGreaterThanOrEqual(room.width, button.intrinsicContentSize.width, "\(button.title) \(name.rawValue)")
                XCTAssertGreaterThanOrEqual(room.height, button.intrinsicContentSize.height, "\(button.title) \(name.rawValue)")
            }
        }
    }

    func testPhrasesBreakWhereTheyAreDelivered() throws {
        let view = LivePanelView()
        view.show(SampleMeeting.contents[2], animated: false) {}
        // 14 + 24 + 8 + 29 + 12 + 2 × 26 + 12 + 2 × 26 + 12, as in the design.
        XCTAssertEqual(view.fittingHeight, 215)
    }

    private func luminance(_ color: NSColor) -> Double {
        let rgb = color.usingColorSpace(.sRGB)!
        let part = { (value: CGFloat) in value <= 0.03928 ? Double(value) / 12.92 : pow((Double(value) + 0.055) / 1.055, 2.4) }
        return 0.2126 * part(rgb.redComponent) + 0.7152 * part(rgb.greenComponent) + 0.0722 * part(rgb.blueComponent)
    }

    private static let palettes: [(String, Theme.Palette)] =
        [("light", .light), ("dark", .dark), ("light-contrast", .lightContrast), ("dark-contrast", .darkContrast)]

    func testContrastFloorsInEveryAppearance() {
        for (name, palette) in Self.palettes {
            let small = palette.outline > 0 ? 7.0 : 4.5
            for (color, floor) in [(palette.textPrimary, 7), (palette.textSecondary, 7), (palette.textTertiary, small), (palette.accent, 4.5)] {
                let pair = [luminance(color), luminance(palette.bgPanel)].sorted()
                XCTAssertGreaterThanOrEqual((pair[1] + 0.05) / (pair[0] + 0.05), floor, name)
            }
        }
        XCTAssertEqual(Set(Self.palettes.map(\.1.bgPanel)).count, 4)
    }

    func testControlsAppearOnFocusWithoutAKeyWindow() {
        let panel = LivePanel()
        XCTAssertFalse(panel.canBecomeKey)
        XCTAssertFalse(panel.canBecomeMain)
        XCTAssertTrue(panel.styleMask.contains(.nonactivatingPanel))
        XCTAssertEqual(panel.sharingType, .readOnly, "never claims to be hidden from a share")
        XCTAssertFalse(panel.content.controlsShown)
        XCTAssertTrue(panel.makeFirstResponder(panel.content.stop))
        XCTAssertTrue(panel.content.controlsShown)
        panel.makeFirstResponder(panel.content.hide)
        XCTAssertTrue(panel.content.controlsShown)
        panel.makeFirstResponder(nil)
        XCTAssertFalse(panel.content.controlsShown)
        for button in [panel.content.hide, panel.content.stop] { XCTAssertTrue(button.acceptsFirstMouse(for: nil)) }
    }

    private func controller() async throws -> (PanelController, PreferencesClient, TurnliltCore) {
        let core = try TurnliltCore.open(profileDir: profile.path)
        let preferences = PreferencesClient()
        await preferences.attach(to: core)
        return (PanelController(core: core, preferences: preferences), preferences, core)
    }

    func testOnlyShowRevealsAHiddenPanel() async throws {
        let (controller, preferences, _) = try await controller()
        defer { controller.close(); preferences.close() }
        controller.show(SampleMeeting.contents[1])
        XCTAssertFalse(controller.panel.isVisible, "no meeting")
        controller.send(.meetingStarted(meeting: "a"))
        XCTAssertTrue(controller.panel.isVisible)
        controller.panel.content.hide.performClick(nil)
        XCTAssertEqual(controller.presentation, .hiddenByUser)
        for content in SampleMeeting.contents { controller.show(content) }
        NotificationCenter.default.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        controller.send(.sharingStarted(share: "s"))
        controller.send(.sharingEnded(share: "s"))
        XCTAssertFalse(controller.panel.isVisible)
        controller.send(.show)
        XCTAssertTrue(controller.panel.isVisible)
        XCTAssertFalse(controller.panel.isKeyWindow)
        XCTAssertEqual(controller.panel.frame.height, controller.panel.content.fittingHeight)
    }

    func testNothingReturnsAfterClose() async throws {
        let (controller, preferences, _) = try await controller()
        defer { preferences.close() }
        controller.send(.meetingStarted(meeting: "a"))
        XCTAssertTrue(controller.panel.isVisible)
        controller.close()
        NotificationCenter.default.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        XCTAssertFalse(controller.panel.isVisible)
        controller.send(.hide)
        controller.send(.show)
        controller.show(SampleMeeting.contents[1])
        XCTAssertFalse(controller.panel.isVisible)
    }

    func testClosingSettingsHidesTheAppButNeverThePanel() async throws {
        let (controller, preferences, _) = try await controller()
        defer { controller.close(); preferences.close(); NSApp.unhideWithoutActivation() }
        let settings = SettingsWindow(preferences: preferences)
        // Asks macOS, because isVisible also says so for a window that went away with the app.
        let onScreen = { (window: NSWindow) in
            (CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[CFString: Any]] ?? [])
                .contains { $0[kCGWindowNumber] as? Int == window.windowNumber }
        }
        controller.send(.meetingStarted(meeting: "a"))
        for active in [false, true] {
            settings.isActive = { active }
            settings.window.orderFrontRegardless()
            settings.window.close()
            for _ in 0..<50 where NSApp.isHidden != active { try await Task.sleep(for: .milliseconds(20)) }
            try await Task.sleep(for: .milliseconds(200))
            XCTAssertEqual(NSApp.isHidden, active, "only an active app has a keyboard to give back")
            XCTAssertTrue(onScreen(controller.panel))
        }
        controller.send(.sharingStarted(share: "s"))
        controller.send(.show)
        let warning = try XCTUnwrap(NSApp.windows.first { $0.isVisible && $0.level == .modalPanel })
        XCTAssertFalse(warning.canHide)
        controller.send(.sharingEnded(share: "s"))
        XCTAssertTrue(controller.panel.isVisible, "the panel can come back while the app is hidden")
        NSApp.unhideWithoutActivation()
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertFalse(settings.window.isVisible)
    }

    func testSharingHidesWithoutAFade() async throws {
        let (controller, preferences, _) = try await controller()
        defer { controller.close(); preferences.close() }
        controller.send(.meetingStarted(meeting: "a"))
        controller.panel.animationBehavior = .utilityWindow
        controller.send(.sharingStarted(share: "s"))
        XCTAssertFalse(controller.panel.isVisible)
        XCTAssertEqual(controller.panel.animationBehavior, .none)
    }

    private func key(_ code: Int, _ character: String, in window: NSWindow) throws -> NSEvent {
        try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
            windowNumber: window.windowNumber, context: nil, characters: character, charactersIgnoringModifiers: character,
            isARepeat: false, keyCode: UInt16(code)))
    }

    func testReturnAndEscapeCancelTheWarning() async throws {
        let (controller, preferences, _) = try await controller()
        defer { controller.close(); preferences.close() }
        controller.send(.meetingStarted(meeting: "a"))
        controller.send(.sharingStarted(share: "s"))
        let warning = { NSApp.windows.first { $0.isVisible && $0.level == .modalPanel } }
        for (code, character) in [(kVK_Return, "\r"), (kVK_Escape, "\u{1b}")] {
            controller.send(.show)
            let window = try XCTUnwrap(warning())
            let event = try key(code, character, in: window)
            // AppKit offers a key to the buttons first and then to the focused view.
            if !window.performKeyEquivalent(with: event) { window.sendEvent(event) }
            XCTAssertNil(warning(), character.debugDescription)
            XCTAssertEqual(controller.presentation, .hiddenForSharing)
            XCTAssertFalse(controller.panel.isVisible)
        }
    }

    func testAMouseDragIsSavedOnceWhenTheButtonIsReleased() async throws {
        let (controller, preferences, core) = try await controller()
        defer { controller.close(); preferences.close() }
        controller.show(SampleMeeting.contents[3])
        controller.send(.meetingStarted(meeting: "a"))
        // AppKit starts a drag from any view that allows it, so the text must not get in the way.
        XCTAssertTrue(controller.panel.isMovableByWindowBackground)
        let content = controller.panel.content
        content.layoutSubtreeIfNeeded()
        for y in stride(from: 4, to: content.bounds.height, by: 12) {
            let hit = try XCTUnwrap(content.hitTest(NSPoint(x: 120, y: y)))
            XCTAssertTrue(hit.mouseDownCanMoveWindow, "\(type(of: hit)) at \(y)")
        }
        var isDown = true
        controller.isMouseDown = { isDown }
        let start = controller.panel.frame.origin
        for step in 1...3 {
            controller.panel.setFrameOrigin(NSPoint(x: start.x - CGFloat(step * 20), y: start.y - 30))
            try await Task.sleep(for: .milliseconds(30))
        }
        XCTAssertEqual(try core.preferences().revision, 0, "nothing is saved during the drag")
        isDown = false
        for _ in 0..<100 where preferences.pending == nil || preferences.state?.revision == 0 { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(try core.preferences().revision, 1)
        XCTAssertEqual(controller.panel.frame.origin, NSPoint(x: start.x - 60, y: start.y - 30))
    }

    /// The whole app with a made-up meeting, as main.swift starts it.
    private func application() async throws -> (Application, PanelController) {
        let options = try LaunchOptions(arguments: ["Turnlilt", "--sample-meeting", "--profile", profile.path])
        let application = Application(options: options)
        application.applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
        for _ in 0..<500 where application.panel == nil { try await Task.sleep(for: .milliseconds(10)) }
        return (application, try XCTUnwrap(application.panel))
    }

    func testTheShortcutOnlyEverHides() async throws {
        let (application, panel) = try await application()
        let press = {
            var event: EventRef?
            CreateEvent(nil, OSType(kEventClassKeyboard), UInt32(kEventHotKeyPressed), 0, 0, &event)
            SendEventToEventTarget(event, GetApplicationEventTarget())
        }
        XCTAssertEqual(panel.presentation, .visible)
        for _ in 0..<3 {
            press()
            XCTAssertEqual(panel.presentation, .hiddenByUser)
            XCTAssertFalse(panel.panel.isVisible)
        }
        application.close()
        await application.finish()
    }

    func testQuitWaitsForSavesInProgress() async throws {
        do { _ = try TurnliltCore.open(profileDir: profile.path) }
        try slowDownSaves(in: profile)
        let (application, _) = try await application()
        let new = Shortcut(key: "K", control: true, alt: false, shift: true, command: true)
        application.preferences.setHideShortcut(new)
        application.close()
        await application.finish()
        let saved = try TurnliltCore.open(profileDir: profile.path).preferences()
        XCTAssertEqual(saved.hideShortcut, new)
    }

    func testMenuProblemsAreNotActions() {
        let menu = StatusMenu {}
        menu.set(.profile, "Problem")
        XCTAssertFalse(menu.notice.isEnabled)
        XCTAssertNil(menu.notice.action)
        XCTAssertEqual(menu.notice.title, "Problem")
        let icon = menu.notice.view?.subviews.compactMap { $0 as? NSImageView }.first
        XCTAssertEqual(icon?.image?.size.width ?? 0 > 8, true, "a warning icon tells it from an action")
        menu.set(.profile, nil)
        XCTAssertNil(menu.notice.view)
    }

    func testOnlyAUserMoveIsSaved() async throws {
        let (controller, preferences, core) = try await controller()
        defer { controller.close(); preferences.close() }
        controller.send(.meetingStarted(meeting: "a"))
        let first = controller.panel.frame
        // The system moves the window, as when a display goes away.
        controller.panel.setFrameOrigin(NSPoint(x: first.minX - 60, y: first.minY - 60))
        NotificationCenter.default.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        await preferences.pending?.value
        XCTAssertEqual(controller.panel.frame, first)
        XCTAssertEqual(try core.preferences().revision, 0)
        let moved = NSPoint(x: first.minX - 80, y: first.minY - 90)
        controller.panel.setFrameOrigin(moved)
        controller.userMoved()
        await preferences.pending?.value
        XCTAssertEqual(try core.preferences().revision, 1)
        controller.send(.hide)
        controller.send(.show)
        XCTAssertEqual(controller.panel.frame.origin, moved)
    }

    /// Everything in an element, in the order in which VoiceOver walks it.
    private func tree(_ element: Any) -> [any NSAccessibilityProtocol] {
        guard let element = element as? any NSAccessibilityProtocol else { return [] }
        return [element] + (element.accessibilityChildren() ?? []).flatMap(tree)
    }

    func testVoiceOverReadsRepliesInOrderAndCanUseTheButtons() async throws {
        let (controller, preferences, _) = try await controller()
        defer { controller.close(); preferences.close() }
        controller.send(.meetingStarted(meeting: "a"))
        for sample in SampleMeeting.contents {
            controller.show(sample)
            // The reply changes at the end of a fade.
            let texts = { self.tree(controller.panel).filter { $0.accessibilityRole() == .staticText }.compactMap { $0.accessibilityValue() as? String } }
            let expected = [sample.context] + sample.sentences.map { $0.joined(separator: " ") }
            for _ in 0..<100 where texts() != expected { try await Task.sleep(for: .milliseconds(20)) }
            XCTAssertEqual(texts(), expected)
        }
        let buttons = tree(controller.panel).filter { $0.accessibilityRole() == .button }
        XCTAssertEqual(buttons.map { $0.accessibilityLabel() }, ["Hide Suggestions", "Stop Meeting"])
        XCTAssertFalse(controller.panel.content.controlsShown)
        // The verification app sees the buttons appear by the shorter line beside them.
        let line = { self.tree(controller.panel).first { $0.accessibilityRole() == .staticText }?.accessibilityFrame().width ?? 0 }
        controller.panel.content.layoutSubtreeIfNeeded()
        let before = line()
        buttons[0].setAccessibilityFocused(true)
        XCTAssertTrue(controller.panel.content.controlsShown)
        controller.panel.content.layoutSubtreeIfNeeded()
        XCTAssertLessThan(line(), before - 60)
        var stopped = false
        controller.stop = { stopped = true }
        XCTAssertTrue(buttons[1].accessibilityPerformPress())
        XCTAssertTrue(stopped)
        XCTAssertTrue(buttons[0].accessibilityPerformPress())
        XCTAssertEqual(controller.presentation, .hiddenByUser)
    }

    func testAMoveByAssistiveTechnologyIsSaved() async throws {
        let (controller, preferences, core) = try await controller()
        defer { controller.close(); preferences.close() }
        controller.send(.meetingStarted(meeting: "a"))
        let origin = NSPoint(x: controller.panel.frame.minX - 70, y: controller.panel.frame.minY - 40)
        // The method that AppKit calls for a request from another process.
        controller.panel.perform(NSSelectorFromString("accessibilitySetValue:forAttribute:"),
            with: NSValue(point: origin), with: NSAccessibility.Attribute.position.rawValue)
        await preferences.pending?.value
        XCTAssertEqual(controller.panel.frame.origin, origin)
        XCTAssertEqual(try core.preferences().revision, 1)
    }

    func testHotKeyEventRunsHideAndConflictIsReported() throws {
        let shortcut = Shortcut(key: "9", control: true, alt: true, shift: true, command: true)
        var presses = 0
        let first = HideShortcut(), second = HideShortcut()
        defer { first.close(); second.close() }
        second.pressed = { presses += 1 }
        first.register(shortcut)
        XCTAssertEqual(first.status, .active)
        second.register(shortcut)
        XCTAssertEqual(second.status, .unavailable)
        first.register(nil)
        second.register(shortcut)
        XCTAssertEqual(second.status, .active, "it can be tried again")
        var event: EventRef?
        CreateEvent(nil, OSType(kEventClassKeyboard), UInt32(kEventHotKeyPressed), 0, 0, &event)
        SendEventToEventTarget(event, GetApplicationEventTarget())
        XCTAssertEqual(presses, 1)
    }

    func testMenuOffersOneOfHideAndShowOnlyDuringAMeeting() {
        let menu = StatusMenu {}
        let visible = { menu.menu.items.filter { !$0.isHidden && !$0.isSeparatorItem }.map(\.title) }
        XCTAssertEqual(visible(), ["Settings…", "Quit Turnlilt"])
        let shortcut = Shortcut(key: "H", control: true, alt: false, shift: true, command: true)
        menu.render(.visible, shortcut: shortcut)
        XCTAssertEqual(visible(), ["Stop Meeting", "Hide Suggestions", "Settings…", "Quit Turnlilt"])
        XCTAssertEqual(menu.hide.keyEquivalent, "h")
        for hidden in [Presentation.hiddenByUser, .hiddenForSharing] {
            menu.render(hidden, shortcut: shortcut)
            XCTAssertEqual(visible(), ["Stop Meeting", "Show Suggestions", "Settings…", "Quit Turnlilt"])
        }
    }

    /// Writes pictures of every sample in every appearance for a review by eye.
    func testDrawsInEveryAppearance() throws {
        let output = ProcessInfo.processInfo.environment["TURNLILT_PICTURES"].map { URL(fileURLWithPath: $0) }
        var pictures = Set<Data>()
        for (name, palette) in Self.palettes {
            for (index, sample) in SampleMeeting.contents.enumerated() {
                let panel = LivePanel()
                panel.appearance = NSAppearance(named: name.hasPrefix("dark") ? .darkAqua : .aqua)
                panel.content.palette = palette
                panel.content.show(sample, animated: false) {}
                if index == 1 { panel.makeFirstResponder(panel.content.hide) }
                panel.setContentSize(NSSize(width: LivePanelView.width, height: panel.content.fittingHeight))
                panel.content.layoutSubtreeIfNeeded()
                panel.content.displayIfNeeded()
                let bitmap = try XCTUnwrap(panel.content.bitmapImageRepForCachingDisplay(in: panel.content.bounds))
                panel.content.cacheDisplay(in: panel.content.bounds, to: bitmap)
                let png = try XCTUnwrap(bitmap.representation(using: .png, properties: [:]))
                pictures.insert(png)
                try output.map { try png.write(to: $0.appendingPathComponent("\(name)-\(index).png")) }
            }
        }
        XCTAssertEqual(pictures.count, Self.palettes.count * SampleMeeting.contents.count, "every picture differs")
    }
}
