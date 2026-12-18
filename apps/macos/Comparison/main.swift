// S00 binding comparison: the same preference round trip through UniFFI and the thin C ABI,
// each on its own throwaway profile with real persistence. Built and run by run.sh only.
//
//   turnlilt-comparison [echo_iterations] [read_iterations] [write_iterations]
import Foundation
import turnlilt_bindingsFFI

struct State: Equatable {
    var on: Bool
    var revision: UInt64
}

struct BoundaryError: Error, Equatable {
    var code: String
    var requestId: String?
}

protocol Session: AnyObject {
    func preferences() throws -> State
    func set(_ requestId: String, _ value: Bool) throws -> State
    /// Releases the core and its profile lock before the next open.
    func close()
}

struct Boundary {
    let name: String
    let open: (String) throws -> Session
    /// Crosses the boundary with one state and back, converting only.
    let echo: (State) -> State
}

// MARK: UniFFI

func uniffiMapped<T>(_ body: () throws -> T) throws -> T {
    do {
        return try body()
    } catch let TurnliltError.Failed(code, requestId) {
        throw BoundaryError(code: code, requestId: requestId)
    }
}

final class UniFFISession: Session {
    private var core: TurnliltCore?

    init(_ profile: String) throws {
        core = try uniffiMapped { try TurnliltCore.open(profileDir: profile) }
    }

    private func live() throws -> TurnliltCore {
        guard let core else { throw BoundaryError(code: "closed", requestId: nil) }
        return core
    }

    func preferences() throws -> State {
        try uniffiMapped { State(try live().preferences()) }
    }

    func set(_ requestId: String, _ value: Bool) throws -> State {
        try uniffiMapped { State(try live().setKeepSuggestionsFloating(requestId: requestId, value: value)) }
    }

    func close() { core = nil }
}

extension State {
    init(_ state: PreferencesState) { self.init(on: state.keepSuggestionsFloating, revision: state.revision) }
    init(_ state: TurnliltCmpState) { self.init(on: state.keep_suggestions_floating, revision: state.revision) }
}

let uniffiBoundary = Boundary(name: "uniffi", open: { try UniFFISession($0) }) { state in
    let input = FfiConverterTypePreferencesState_lower(
        PreferencesState(keepSuggestionsFloating: state.on, revision: state.revision))
    var output = RustBuffer()
    precondition(turnlilt_cmp_uniffi_echo(input, &output) == 0, "uniffi echo failed")
    return State(try! FfiConverterTypePreferencesState_lift(output))
}

// MARK: Thin C ABI

func cChecked(_ call: (UnsafeMutablePointer<TurnliltCmpError>) -> Int32) throws {
    var error = TurnliltCmpError(code: nil, request_id: nil)
    guard call(&error) != 0 else { return }
    defer { turnlilt_cmp_error_free(&error) }
    throw BoundaryError(
        code: error.code.map { String(cString: $0) } ?? "",
        requestId: error.request_id.map { String(cString: $0) })
}

final class CSession: Session {
    private var core: OpaquePointer?

    init(_ profile: String) throws {
        var opened: OpaquePointer?
        try cChecked { turnlilt_cmp_open(profile, &opened, $0) }
        core = opened
    }

    deinit { close() }

    func preferences() throws -> State {
        var state = TurnliltCmpState()
        try cChecked { turnlilt_cmp_preferences(core, &state, $0) }
        return State(state)
    }

    func set(_ requestId: String, _ value: Bool) throws -> State {
        var state = TurnliltCmpState()
        try cChecked { turnlilt_cmp_set_keep_suggestions_floating(core, requestId, value, &state, $0) }
        return State(state)
    }

    func close() {
        turnlilt_cmp_close(core)
        core = nil
    }
}

let cBoundary = Boundary(name: "c-abi", open: { try CSession($0) }) { state in
    State(turnlilt_cmp_echo(TurnliltCmpState(keep_suggestions_floating: state.on, revision: state.revision)))
}

// MARK: Checks

var failures = 0

func expect(_ ok: @autoclosure () throws -> Bool, _ what: String) {
    do {
        if try ok() { return }
        print("FAIL \(what)")
    } catch {
        print("FAIL \(what): unexpected \(error)")
    }
    failures += 1
}

func expectError<T>(_ expected: BoundaryError, _ what: String, _ body: () throws -> T) {
    do {
        _ = try body()
        print("FAIL \(what): succeeded")
    } catch let error as BoundaryError where error == expected {
        return
    } catch {
        print("FAIL \(what): got \(error), want \(expected)")
    }
    failures += 1
}

/// Same failure the core suite injects: every preference update aborts inside SQLite.
func injectWriteFailure(_ profile: String) throws {
    let sqlite = Process()
    sqlite.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
    // turnlilt_core::DATABASE_FILE
    sqlite.arguments = [
        profile + "/turnlilt.sqlite3",
        "CREATE TRIGGER fail_writes BEFORE UPDATE ON preferences BEGIN SELECT RAISE(ABORT, 'injected'); END;",
    ]
    try sqlite.run()
    sqlite.waitUntilExit()
    guard sqlite.terminationStatus == 0 else { throw BoundaryError(code: "inject.failed", requestId: nil) }
}

func roundTrip(_ boundary: Boundary, profile: String) throws {
    let name = boundary.name
    var session = try boundary.open(profile)
    expect(try session.preferences() == State(on: false, revision: 0), "\(name): empty store default")
    expect(try session.set("r1", true) == State(on: true, revision: 1), "\(name): explicit value")
    expectError(BoundaryError(code: "store.in_use", requestId: nil), "\(name): second root refused") {
        try boundary.open(profile)
    }
    session.close()

    session = try boundary.open(profile)
    expect(try session.preferences() == State(on: true, revision: 1), "\(name): durable after reopen")
    expect(try session.set("r2", true) == State(on: true, revision: 1), "\(name): repeat changes nothing")
    expectError(BoundaryError(code: "request.invalid", requestId: nil), "\(name): empty request id") {
        try session.set("", false)
    }
    session.close()

    try injectWriteFailure(profile)
    session = try boundary.open(profile)
    expectError(BoundaryError(code: "store.write_failed", requestId: "r3"), "\(name): failed write keeps request id") {
        try session.set("r3", false)
    }
    expect(try session.preferences() == State(on: true, revision: 1), "\(name): failed write keeps state")
    session.close()
}

// MARK: Timing

/// Median ns per operation over five rounds after one warm-up round.
func nsPerOp(_ count: Int, _ body: (Int) throws -> Void) rethrows -> Double {
    var rounds: [Double] = []
    for round in 0...5 {
        let start = ContinuousClock.now
        for index in 0..<count { try body(index) }
        let elapsed = (ContinuousClock.now - start).components
        if round > 0 {
            rounds.append((Double(elapsed.seconds) * 1e9 + Double(elapsed.attoseconds) / 1e9) / Double(count))
        }
    }
    return rounds.sorted()[rounds.count / 2]
}

func measure(_ boundary: Boundary, profile: String, echoes: Int, reads: Int, writes: Int) throws -> [Double] {
    var state = State(on: true, revision: 1)
    let echo = nsPerOp(echoes) { _ in state = boundary.echo(state) }
    precondition(state == State(on: true, revision: 1), "echo changed the state")
    let session = try boundary.open(profile)
    defer { session.close() }
    let read = try nsPerOp(reads) { _ in _ = try session.preferences() }
    var request = 0
    // Alternates the value so every write commits; ids stay unique across rounds.
    let write = try nsPerOp(writes) { index in
        request += 1
        _ = try session.set("w\(request)", index % 2 == 0)
    }
    return [echo, read, write]
}

// MARK: Run

func iterations(_ index: Int, _ fallback: Int) -> Int {
    let arguments = CommandLine.arguments
    guard arguments.count > index else { return fallback }
    guard let value = Int(arguments[index]), value > 0 else {
        print("usage: turnlilt-comparison [echo_iterations] [read_iterations] [write_iterations]")
        exit(64)
    }
    return value
}

func run() throws -> Int32 {
    guard bindingsMatchLinkedCore() else {
        print("stale bindings: rerun apps/macos/scripts/build.sh, then run.sh")
        return 2
    }
    let echoes = iterations(1, 200_000), reads = iterations(2, 20_000), writes = iterations(3, 300)
    let root = FileManager.default.temporaryDirectory
        .appendingPathComponent("turnlilt-comparison-\(UUID().uuidString)", isDirectory: true)
    defer { try? FileManager.default.removeItem(at: root) }

    let info = ProcessInfo.processInfo
    print("macOS \(info.operatingSystemVersionString), \(info.activeProcessorCount) cores")
    print("iterations: echo \(echoes), read \(reads), write \(writes); median of 5 rounds, ns/op")
    print("boundary  echo(no-op)  read  write")
    for boundary in [uniffiBoundary, cBoundary] {
        try roundTrip(boundary, profile: root.appendingPathComponent("\(boundary.name)-roundtrip").path)
        let times = try measure(
            boundary, profile: root.appendingPathComponent("\(boundary.name)-timing").path,
            echoes: echoes, reads: reads, writes: writes)
        print(boundary.name, times.map { String(format: "%.0f", $0) }.joined(separator: "  "))
    }
    print(failures == 0 ? "checks: pass" : "checks: \(failures) failed")
    return failures == 0 ? 0 : 1
}

let status: Int32
do {
    status = try run()
} catch {
    print("FAIL \(error)")
    status = 1
}
exit(status)
