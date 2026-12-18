import AppKit
import XCTest
import TurnliltBindings
@testable import Turnlilt

@MainActor
final class PreferencesMenuTests: XCTestCase {
    private let profile = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)

    private func open() throws -> TurnliltCore {
        _ = NSApplication.shared
        guard bindingsMatchLinkedCore() else { throw CocoaError(.executableLoad) }
        return try TurnliltCore.open(profileDir: profile.path)
    }

    func testTwoMenusAndDetachedObserver() async throws {
        defer { try? FileManager.default.removeItem(at: profile) }
        let root = try open()
        let first = PreferencesMenu(), second = PreferencesMenu()
        defer { first.close(); second.close() }
        await first.attach(to: root)
        await second.attach(to: root)
        first.menu.performActionForItem(at: 1)
        XCTAssertEqual(first.menu.items[1].state, .off)
        await first.pending?.value
        for _ in 0..<100 where second.menu.items[1].state != .on {
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertEqual(second.menu.items[1].state, .on)
        first.close()
        second.menu.performActionForItem(at: 1)
        await second.pending?.value
        XCTAssertEqual(second.menu.items[1].state, .off)
        XCTAssertEqual(first.menu.items[1].state, .on)
        second.render(PreferencesState(keepSuggestionsFloating: true, revision: 1))
        XCTAssertEqual(second.menu.items[1].state, .off)
        XCTAssertEqual(try root.preferences().revision, 2)
    }

    func testCloseWhilePendingInvalidatesQueuedCallback() async throws {
        defer { try? FileManager.default.removeItem(at: profile) }
        let root = try open()
        var view: PreferencesMenu? = PreferencesMenu()
        let released = { [weak view] in view == nil }
        await view?.attach(to: root)
        let item = try XCTUnwrap(view?.menu.items[1])
        view?.menu.performActionForItem(at: 1)
        let work = try XCTUnwrap(view?.pending)
        view?.preferencesChanged(state: PreferencesState(keepSuggestionsFloating: true, revision: 1))
        view?.close()
        view = nil
        await work.value
        await Task.yield()
        XCTAssertTrue(work.isCancelled)
        XCTAssertTrue(released())
        XCTAssertFalse(item.isEnabled)
        XCTAssertEqual(item.state, .off)
    }

    func testWriteFailureAndUnknownCodeDoNotCheckItem() async throws {
        defer { try? FileManager.default.removeItem(at: profile) }
        _ = try open().preferences()
        let sqlite = Process()
        sqlite.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        sqlite.arguments = [profile.appendingPathComponent("turnlilt.sqlite3").path,
            "CREATE TRIGGER reject BEFORE UPDATE ON preferences BEGIN SELECT RAISE(ABORT,'test'); END;"]
        try sqlite.run()
        sqlite.waitUntilExit()
        XCTAssertEqual(sqlite.terminationStatus, 0)
        let root = try open()
        let view = PreferencesMenu()
        defer { view.close() }
        await view.attach(to: root)
        view.menu.performActionForItem(at: 1)
        await view.pending?.value
        XCTAssertEqual(view.menu.items[1].state, .off)
        XCTAssertFalse(view.menu.items[0].isHidden)
        XCTAssertTrue(view.menu.items[0].title.contains("save"))
        XCTAssertThrowsError(try root.setKeepSuggestionsFloating(requestId: "req", value: true)) {
            XCTAssertEqual($0 as? TurnliltError, .Failed(code: "store.write_failed", requestId: "req"))
        }
        let unknown = TurnliltError.Failed(code: "future.code", requestId: "request")
        let decoded = try FfiConverterTypeTurnliltError_lift(FfiConverterTypeTurnliltError_lower(unknown))
        XCTAssertEqual(decoded, unknown)
        view.fail(decoded)
        XCTAssertEqual(view.menu.items[0].title, "Turnlilt couldn’t complete this request.")
        XCTAssertEqual(view.menu.items[1].state, .off)
        XCTAssertEqual(try root.preferences().revision, 0)
    }
}
