import AppKit
import XCTest
import TurnliltBindings
@testable import Turnlilt

/// Makes every later change of the preferences take a good part of a second.
func slowDownSaves(in profile: URL) throws {
    let sqlite = Process()
    sqlite.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
    sqlite.arguments = [profile.appendingPathComponent("turnlilt.sqlite3").path, """
        CREATE VIEW slow AS WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 3000000) SELECT count(*) AS n FROM c;
        CREATE TRIGGER slow_save BEFORE UPDATE ON preferences BEGIN SELECT n FROM slow; END;
        """]
    try sqlite.run()
    sqlite.waitUntilExit()
    XCTAssertEqual(sqlite.terminationStatus, 0)
}

@MainActor
final class PreferencesTests: XCTestCase {
    private let profile = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    private let other = Shortcut(key: "J", control: true, alt: false, shift: false, command: true)

    override func tearDown() async throws { try? FileManager.default.removeItem(at: profile) }

    private func open() throws -> TurnliltCore {
        _ = NSApplication.shared
        guard bindingsMatchLinkedCore() else { throw CocoaError(.executableLoad) }
        return try TurnliltCore.open(profileDir: profile.path)
    }

    func testTwoClientsAndDetachedObserver() async throws {
        let root = try open()
        let first = PreferencesClient(), second = PreferencesClient()
        await first.attach(to: root)
        await second.attach(to: root)
        let before = first.state
        first.setHideShortcut(other)
        XCTAssertEqual(first.state, before, "nothing changes before the core has saved it")
        XCTAssertTrue(first.isSavingShortcut)
        await first.pending?.value
        XCTAssertEqual(first.state?.hideShortcut, other)
        for _ in 0..<100 where second.state?.revision != 1 { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(second.state?.hideShortcut, other)
        first.close()
        second.setHideShortcut(nil)
        await second.pending?.value
        XCTAssertNil(second.state?.hideShortcut)
        XCTAssertEqual(first.state?.revision, 1)
        second.render(PreferencesState(hideShortcut: other, revision: 1))
        XCTAssertEqual(second.state?.revision, 2, "an older state is ignored")
        second.close()
    }

    func testCloseKeepsAnAcceptedRequestAndDropsLateCallbacks() async throws {
        let root = try open()
        var client: PreferencesClient? = PreferencesClient()
        let released = { [weak client] in client == nil }
        await client?.attach(to: root)
        var changes = 0
        client?.changed = { changes += 1 }
        client?.setHideShortcut(other)
        let work = try XCTUnwrap(client?.pending)
        client?.preferencesChanged(state: PreferencesState(hideShortcut: nil, revision: 9))
        client?.close()
        changes = 0
        client = nil
        await work.value
        await Task.yield()
        XCTAssertTrue(released())
        XCTAssertEqual(changes, 0)
        XCTAssertEqual(try root.preferences().hideShortcut, other)
    }

    func testCloseCancelsNoAcceptedSave() async throws {
        _ = try open().preferences()
        try slowDownSaves(in: profile)
        let root = try open()
        let client = PreferencesClient()
        await client.attach(to: root)
        client.setHideShortcut(other)
        XCTAssertTrue(root.panelMoved(displays: [Display(id: "a", visible: Rect(x: 0, y: 0, width: 1000, height: 800),
            mirrors: nil, hasCamera: false, isCurrent: true)], frame: Rect(x: 10, y: 10, width: 440, height: 50)))
        client.savePanelPlacement() // still waits for the first save when the client closes
        let work = client.pending
        client.close()
        await work?.value
        XCTAssertEqual(try root.preferences(), PreferencesState(hideShortcut: other, revision: 2))
    }

    func testWriteFailureAndUnknownCodeChangeNothing() async throws {
        _ = try open().preferences()
        let sqlite = Process()
        sqlite.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        sqlite.arguments = [profile.appendingPathComponent("turnlilt.sqlite3").path,
            "CREATE TRIGGER reject BEFORE UPDATE ON preferences BEGIN SELECT RAISE(ABORT,'test'); END;"]
        try sqlite.run()
        sqlite.waitUntilExit()
        XCTAssertEqual(sqlite.terminationStatus, 0)
        let root = try open()
        let client = PreferencesClient()
        defer { client.close() }
        let menu = StatusMenu {}
        client.finished = { menu.finished($0, $1) }
        await client.attach(to: root)
        let before = client.state
        client.setHideShortcut(other)
        await client.pending?.value
        XCTAssertEqual(client.state, before)
        XCTAssertFalse(client.isSavingShortcut)
        XCTAssertFalse(menu.notice.isHidden)
        XCTAssertEqual(menu.notice.title, "Couldn’t save the shortcut. Try again.")
        XCTAssertThrowsError(try root.setHideShortcut(requestId: "req", shortcut: nil)) {
            XCTAssertEqual($0 as? TurnliltError, .Failed(code: "store.write_failed", requestId: "req"))
        }
        let unknown = TurnliltError.Failed(code: "future.code", requestId: "request")
        let decoded = try FfiConverterTypeTurnliltError_lift(FfiConverterTypeTurnliltError_lower(unknown))
        XCTAssertEqual(decoded, unknown)
        XCTAssertEqual(StatusMenu.message(for: decoded), "Turnlilt couldn’t complete this request.")
    }

    func testSettingsShowOnlyTheCommittedShortcut() async throws {
        let root = try open()
        let client = PreferencesClient()
        defer { client.close() }
        let settings = SettingsWindow(preferences: client)
        client.changed = { settings.render(problem: nil) }
        await client.attach(to: root)
        XCTAssertEqual(settings.modifiers.titleOfSelectedItem, "⌃⇧⌘  Control-Shift-Command")
        XCTAssertEqual(settings.key.titleOfSelectedItem, "H")
        settings.key.selectItem(withTitle: "J") // as AppKit does before it sends the action
        XCTAssertEqual(settings.key.title, "H")
        XCTAssertEqual(settings.key.cell?.accessibilityValue() as? String, "H")
        _ = settings.key.sendAction(settings.key.action, to: settings.key.target)
        XCTAssertEqual(settings.key.titleOfSelectedItem, "H")
        XCTAssertFalse(settings.key.isEnabled)
        await client.pending?.value
        XCTAssertEqual(settings.key.titleOfSelectedItem, "J")
        XCTAssertTrue(settings.key.isEnabled)
        settings.modifiers.selectItem(at: 0)
        _ = settings.modifiers.sendAction(settings.modifiers.action, to: settings.modifiers.target)
        await client.pending?.value
        XCTAssertNil(try root.preferences().hideShortcut)
        XCTAssertFalse(settings.key.isEnabled)
    }

    func testLaunchOptions() throws {
        let ordinary = try LaunchOptions(arguments: ["Turnlilt"], ownProfile: "/own")
        XCTAssertNil(ordinary.profile)
        XCTAssertFalse(ordinary.sampleMeeting)
        let sample = try LaunchOptions(arguments: ["Turnlilt", "--sample-meeting", "--profile", "/tmp/p"], ownProfile: "/own")
        XCTAssertEqual(sample.profile, "/tmp/p")
        XCTAssertTrue(sample.sampleMeeting)
        for arguments in [["--sample-meeting"], ["--sample-meeting", "--profile", "/x/../own"], ["--profile"], ["--profile", "relative"]] {
            XCTAssertThrowsError(try LaunchOptions(arguments: ["Turnlilt"] + arguments, ownProfile: "/own"), "\(arguments)")
        }
        XCTAssertThrowsError(try LaunchOptions(arguments: ["Turnlilt", "--sample-meeting", "--profile", "/OWN"], ownProfile: "/own"))
    }

    func testASampleNeverReachesTheUsersProfile() throws {
        let files = FileManager.default
        let own = profile.appendingPathComponent("own").path
        try files.createDirectory(at: profile, withIntermediateDirectories: true)
        try files.createSymbolicLink(atPath: profile.appendingPathComponent("link").path, withDestinationPath: profile.path)
        let ignoresCase = files.fileExists(atPath: profile.path.uppercased())
        let aliases = ["link/own"] + (ignoresCase ? ["OWN"] : [])
        // The user's folder does not exist yet. A refused sample must not leave one behind.
        for alias in aliases {
            XCTAssertThrowsError(try LaunchOptions.prepareSampleProfile(profile.path + "/" + alias, ownProfile: own), alias)
            XCTAssertFalse(files.fileExists(atPath: own), alias)
        }
        try files.createDirectory(atPath: own, withIntermediateDirectories: true)
        let store = own + "/turnlilt.sqlite3"
        XCTAssertTrue(files.createFile(atPath: store, contents: Data("mine".utf8)))
        for alias in aliases {
            XCTAssertThrowsError(try LaunchOptions.prepareSampleProfile(profile.path + "/" + alias, ownProfile: own), alias)
        }
        let other = profile.path + "/other"
        XCTAssertNoThrow(try LaunchOptions.prepareSampleProfile(other, ownProfile: own))
        XCTAssertTrue(files.fileExists(atPath: other))
        try files.createSymbolicLink(atPath: other + "/turnlilt.sqlite3", withDestinationPath: store)
        XCTAssertThrowsError(try LaunchOptions.prepareSampleProfile(other, ownProfile: own))
        XCTAssertEqual(files.contents(atPath: store), Data("mine".utf8))
    }
}
