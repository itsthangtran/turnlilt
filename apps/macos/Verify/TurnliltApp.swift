// Reads and drives one Turnlilt process through the Accessibility API and the window list.
import AppKit
import ApplicationServices

/// Only catches a hang. The slow writes that journeys plant take many times longer on a busy Mac.
let patience = 120.0
/// How long an awaited message may take before it counts as missing.
let reaction = 30.0
let warningLayer = Int(CGWindowLevelForKey(.modalPanelWindow))
/// A state counts as settled when nothing changed for this long.
let quiet = 0.4

struct Item: Codable, Equatable {
    var title: String
    var enabled: Bool
}

struct Box: Codable, Equatable {
    var x: Double
    var y: Double
    var width: Double
    var height: Double
}

struct Window: Codable, Equatable {
    var layer: Int
    var box: Box
}

/// The live panel while it is on screen. What is in it can be read only on an unlocked screen.
struct Panel: Codable, Equatable {
    var box: Box
    /// Every text that VoiceOver reads, in order.
    var texts: [String]?
    /// The accessibility names of the buttons.
    var buttons: [String]?
}

/// The question on the screen: about sharing, or about leaving a meeting.
struct Warning: Codable, Equatable {
    /// Can be read only on an unlocked screen, like all of it.
    var title: String?
    var buttons: [String]?
    /// The button that Return presses.
    var defaultButton: String?
}

struct Settings: Codable, Equatable {
    var modifiers: String
    var key: String
    /// False while a change waits for the core.
    var enabled: Bool
    var texts: [String]
}

/// The note window or the Library.
struct Note: Codable, Equatable {
    /// Every text that VoiceOver reads, in order.
    var texts: [String]
    var buttons: [String]
    /// The name of what has the keyboard focus in Turnlilt.
    var focused: String?
}

struct Snapshot: Codable, Equatable {
    /// The menu items that show, without separators. Items of the sample menu are left out.
    var menu: [Item]
    var panel: Panel?
    var warning: Warning?
    /// Nil also while the screen is locked.
    var settings: Settings?
    /// Nil also while the screen is locked.
    var note: Note?
    /// Nil also while the screen is locked.
    var library: Note?
    /// Whether Turnlilt is the active app.
    var active: Bool
}

extension Snapshot {
    /// Without the captions, which go on changing while people speak.
    var steady: Snapshot {
        var state = self
        state.panel?.texts = nil
        state.panel?.box.height = 0
        return state
    }
}

struct Sample: Codable {
    /// Read no later than this, in milliseconds since 1970.
    var at: Int
    var state: Snapshot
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

func milliseconds() -> Int { Int((Date().timeIntervalSince1970 * 1000).rounded(.up)) }

struct TurnliltApp {
    let pid: pid_t
    private let application: AXUIElement
    private static let panelTitle = "Captions"
    private static let settingsTitle = "Turnlilt Settings"
    static let noteTitle = "Meeting Note"
    static let libraryTitle = "Turnlilt"
    static let settingsItem = "Settings…"
    static let quitItem = "Quit Turnlilt"
    static let libraryItem = "Open Turnlilt"

    init(pid: pid_t) {
        self.pid = pid
        application = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(application, 2)
    }

    // MARK: Accessibility

    /// AppKit replaced the element, for example the title of a window that it draws again. The old one
    /// fails every request from then on.
    private struct Replaced: Error { let attribute: String }

    /// Reads again from the start after an element was replaced, so that no reading is a mix or lacks a part.
    private func whole<T>(_ read: () throws -> T) throws -> T {
        var last = ""
        let value = try poll(reaction) { () throws -> T? in
            do { return try read() } catch let gone as Replaced { last = gone.attribute; return nil }
        }
        guard let value else { throw StepError.environment("reading \(last) of Turnlilt keeps failing") }
        return value
    }

    /// Nil when the element does not have the attribute. Waits while Turnlilt is too busy to
    /// answer, so that a missing answer is never read as a missing or disabled control.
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
        case .illegalArgument: throw Replaced(attribute: name)
        case let error?:
            throw StepError.environment("reading \(name) of Turnlilt returned the unexpected error \(error.rawValue)")
        }
    }

    private func children(_ element: AXUIElement) throws -> [AXUIElement] {
        try attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? []
    }

    private func text(_ element: AXUIElement, _ name: String) throws -> String {
        try attribute(element, name) as? String ?? ""
    }

    private func title(_ element: AXUIElement) throws -> String { try text(element, kAXTitleAttribute) }

    private func enabled(_ element: AXUIElement) throws -> Bool {
        try attribute(element, kAXEnabledAttribute) as? Bool ?? false
    }

    private func perform(_ action: String, on element: AXUIElement, _ name: String) throws {
        let result = AXUIElementPerformAction(element, action as CFString)
        // A button can close its own window before it answers.
        guard [.success, .cannotComplete, .invalidUIElement].contains(result) else {
            throw StepError.failed("pressing \(name) returned \(result.rawValue)")
        }
    }

    /// The element and everything in it, in reading order, without what is inside a button. macOS
    /// lets a system process draw part of the zoom button. That part names Turnlilt as its owner,
    /// but the permission does not cover it. A refusal anywhere else still ends the step.
    private func tree(_ element: AXUIElement) throws -> [AXUIElement] {
        if try text(element, kAXRoleAttribute) == kAXButtonRole { return [element] }
        return try [element] + children(element).flatMap(tree)
    }

    /// Nil while the screen is locked. macOS then names the application itself in place of every
    /// window of every app, so nothing in a window can be read or used.
    private func readableWindows() throws -> [AXUIElement]? {
        let windows = try attribute(application, kAXWindowsAttribute) as? [AXUIElement] ?? []
        return windows.contains { CFEqual($0, application) } ? nil : windows
    }

    private func window(_ name: String) throws -> AXUIElement? {
        guard let windows = try readableWindows() else {
            throw StepError.environment("the screen is locked, and macOS hides what is in a window behind the lock")
        }
        return try windows.first { try title($0) == name }
    }

    private func elements(in window: AXUIElement, role: String) throws -> [AXUIElement] {
        try whole { try tree(window).filter { try text($0, kAXRoleAttribute) == role } }
    }

    /// What VoiceOver calls a control.
    private func name(_ element: AXUIElement) throws -> String {
        let label = try text(element, kAXDescriptionAttribute)
        return label.isEmpty ? try title(element) : label
    }

    // MARK: Menu

    private func statusItem() throws -> AXUIElement? {
        guard let bar = try attribute(application, "AXExtrasMenuBar") else { return nil }
        return try children(bar as! AXUIElement).first // The attribute's only type is an element.
    }

    private func menu() throws -> AXUIElement? { try statusItem().flatMap { try children($0).first } }

    func statusTitle() throws -> String? { try statusItem().map(title) }

    func items() throws -> [Item] {
        guard let menu = try menu() else { return [] }
        return try children(menu).compactMap { element in
            let title = try title(element)
            return title.isEmpty ? nil : Item(title: title, enabled: try enabled(element))
        }
    }

    /// Starting is over when Settings is usable or the menu shows a problem.
    func waitForStart() throws -> Bool {
        try poll(patience) {
            let items = try items()
            let problem = items.contains { ![Self.libraryItem, Self.settingsItem, Self.quitItem].contains($0.title) }
            return problem || items.contains { $0.title == Self.settingsItem && $0.enabled } ? true : nil
        } ?? false
    }

    func openMenu() throws -> CGWindowID {
        guard let item = try statusItem() else { throw StepError.failed("Turnlilt shows no status item") }
        return try openMenu(of: item)
    }

    private func openMenu(of element: AXUIElement, by action: String = kAXPressAction) throws -> CGWindowID {
        let before = menuLevelWindows()
        // The press can return only after the menu closes, so it gets its own thread. The
        // element is immutable and is only pressed there.
        nonisolated(unsafe) let target = element
        Thread.detachNewThread { _ = AXUIElementPerformAction(target, action as CFString) }
        guard let window = poll(patience, { menuLevelWindows().subtracting(before).first }) else {
            throw StepError.failed("the menu did not open")
        }
        return window
    }

    func closeMenu(_ window: CGWindowID) throws {
        if let menu = try menu() { AXUIElementPerformAction(menu, kAXCancelAction as CFString) }
        try waitUntilClosed(window)
    }

    private func waitUntilClosed(_ window: CGWindowID) throws {
        guard poll(patience, { menuLevelWindows().contains(window) ? nil : true }) != nil else {
            throw StepError.failed("the menu did not close")
        }
    }

    /// Chooses an item of the menu, or of the sample menu inside it.
    func choose(_ name: String) throws {
        let items = try menu().map { menu in
            try children(menu).flatMap { item in try [item] + children(item).flatMap(children) }
        } ?? []
        guard let item = try items.first(where: { try title($0) == name }) else {
            throw StepError.failed("the menu has no item named \(name)")
        }
        guard try enabled(item) else { throw StepError.failed("the menu item \(name) is disabled") }
        try perform(kAXPressAction, on: item, name)
    }

    // MARK: Windows

    private func onScreen() -> [[CFString: Any]] {
        let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[CFString: Any]]
        return windows?.filter { $0[kCGWindowOwnerPID] as? pid_t == pid } ?? []
    }

    private func box(_ window: [CFString: Any]) -> Box {
        let bounds = window[kCGWindowBounds] as? [String: Double] ?? [:]
        return Box(x: bounds["X"] ?? 0, y: bounds["Y"] ?? 0, width: bounds["Width"] ?? 0, height: bounds["Height"] ?? 0)
    }

    /// Windows at the level of an open menu. Any that exist before the menu opens are not the menu.
    private func menuLevelWindows() -> Set<CGWindowID> {
        Set(onScreen().compactMap {
            $0[kCGWindowLayer] as? Int == Int(CGWindowLevelForKey(.popUpMenuWindow))
                ? $0[kCGWindowNumber] as? CGWindowID : nil
        })
    }

    /// Call this while the menu is closed.
    func windows() -> [Window] {
        onScreen().map { Window(layer: $0[kCGWindowLayer] as? Int ?? 0, box: box($0)) }
    }

    func windowTitles() throws -> [String] {
        try (attribute(application, kAXWindowsAttribute) as? [AXUIElement] ?? []).map(title)
    }

    private func panelWindow() -> [CFString: Any]? {
        onScreen().first { $0[kCGWindowLayer] as? Int == Int(CGWindowLevelForKey(.floatingWindow)) }
    }

    var panelID: CGWindowID? { panelWindow()?[kCGWindowNumber] as? CGWindowID }

    func windowID(layer: Int) -> CGWindowID? {
        onScreen().first { $0[kCGWindowLayer] as? Int == layer }?[kCGWindowNumber] as? CGWindowID
    }

    // MARK: State

    private func panel(readable: Bool) throws -> Panel? {
        guard let info = panelWindow() else { return nil }
        var panel = Panel(box: box(info))
        guard readable, let window = try window(Self.panelTitle) else { return panel }
        panel.buttons = try elements(in: window, role: kAXButtonRole).map(name)
        let texts = try elements(in: window, role: kAXStaticTextRole)
        panel.texts = try texts.map { try text($0, kAXValueAttribute) }
        return panel
    }

    /// The only window that is neither the panel nor Settings. Every other one ends in a question mark.
    private func question() throws -> AXUIElement? {
        guard let windows = try readableWindows() else { return nil }
        return try windows.first { try title($0).hasSuffix("?") }
    }

    private func warning(readable: Bool) throws -> Warning? {
        guard windowID(layer: warningLayer) != nil else { return nil }
        guard readable, let window = try question() else { return Warning() }
        return Warning(title: try title(window), buttons: try elements(in: window, role: kAXButtonRole).map(name).filter { !$0.isEmpty },
            defaultButton: try attribute(window, kAXDefaultButtonAttribute).map { try name($0 as! AXUIElement) })
    }

    private func settings() throws -> Settings? {
        guard let window = try window(Self.settingsTitle) else { return nil }
        let controls = try elements(in: window, role: kAXPopUpButtonRole)
        guard controls.count >= 2 else { return nil }
        return Settings(modifiers: try text(controls[0], kAXValueAttribute), key: try text(controls[1], kAXValueAttribute),
            enabled: try enabled(controls[0]),
            texts: try elements(in: window, role: kAXStaticTextRole).map { try text($0, kAXValueAttribute) })
    }

    private func page(_ title: String) throws -> Note? {
        guard let window = try window(title) else { return nil }
        let focused = try attribute(application, kAXFocusedUIElementAttribute)
        return Note(texts: try elements(in: window, role: kAXStaticTextRole).map { try text($0, kAXValueAttribute) },
            buttons: try elements(in: window, role: kAXButtonRole).map(name),
            focused: try focused.map { try name($0 as! AXUIElement) }) // The attribute's only type is an element.
    }

    func snapshot() throws -> Snapshot {
        try whole {
            // An app without windows has none that macOS hides, so the list alone would call a locked
            // screen readable, and a panel that appears during this snapshot would then end the step.
            let readable = try !Step.isLocked() && readableWindows() != nil
            return Snapshot(menu: try items(), panel: try panel(readable: readable), warning: try warning(readable: readable),
                settings: readable ? try settings() : nil, note: readable ? try page(Self.noteTitle) : nil,
                library: readable ? try page(Self.libraryTitle) : nil, active: isActive)
        }
    }

    /// Every distinct state until nothing but the captions changes any more, or until `done` holds.
    func settle(until done: ((Snapshot) -> Bool)? = nil, within seconds: Double? = nil) throws -> (samples: [Sample], settled: Bool) {
        var samples: [Sample] = []
        var changed = Date()
        let settled: Bool? = try poll(seconds ?? (done == nil ? patience : reaction)) {
            let state = try snapshot()
            let last = samples.last?.state
            if last != state {
                if last?.steady != state.steady { changed = Date() }
                samples.append(Sample(at: milliseconds(), state: state))
            }
            if let done { return done(state) ? true : nil }
            let saving = state.settings?.enabled == false || state.menu.contains { $0.title == "Saving…" }
            return !saving && Date().timeIntervalSince(changed) > quiet ? true : nil
        }
        return (samples, settled ?? false)
    }

    // MARK: Actions

    func pressPanelButton(_ wanted: String) throws {
        guard let window = try window(Self.panelTitle), let button = try elements(in: window, role: kAXButtonRole)
            .first(where: { try name($0) == wanted }) else {
            throw StepError.failed("the panel has no button named \(wanted)")
        }
        try perform(kAXPressAction, on: button, wanted)
    }

    /// Gives the button the keyboard focus of assistive technology.
    func focusPanelButton(_ wanted: String) throws {
        guard let window = try window(Self.panelTitle), let button = try elements(in: window, role: kAXButtonRole)
            .first(where: { try name($0) == wanted }) else {
            throw StepError.failed("the panel has no button named \(wanted)")
        }
        let result = AXUIElementSetAttributeValue(button, kAXFocusedAttribute as CFString, kCFBooleanTrue)
        guard result == .success else { throw StepError.failed("focusing \(wanted) returned \(result.rawValue)") }
    }

    /// Moves the panel as assistive technology does.
    func movePanel(by dx: Double, _ dy: Double) throws {
        guard let window = try window(Self.panelTitle), let info = panelWindow() else {
            throw StepError.failed("there is no panel to move")
        }
        var point = CGPoint(x: box(info).x + dx, y: box(info).y + dy)
        let result = AXUIElementSetAttributeValue(window, kAXPositionAttribute as CFString, AXValueCreate(.cgPoint, &point)!)
        guard result == .success else { throw StepError.failed("moving the panel returned \(result.rawValue)") }
    }

    /// Scrolls with the pointer over the panel, and puts the pointer back.
    func scrollPanel(by points: Double) throws {
        guard let info = panelWindow() else { throw StepError.failed("there is no panel to scroll") }
        let (box, before) = (box(info), CGEvent(source: nil)?.location)
        // Below the top line, where no button is.
        CGWarpMouseCursorPosition(CGPoint(x: box.x + 30, y: box.y + min(box.height - 6, 70)))
        Thread.sleep(forTimeInterval: 0.1)
        let event = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: Int32(points), wheel2: 0, wheel3: 0)
        guard let event else { throw StepError.environment("macOS made no scroll event") }
        event.post(tap: .cghidEventTap)
        Thread.sleep(forTimeInterval: 0.1)
        if let before { CGWarpMouseCursorPosition(before) }
    }

    func answerWarning(_ button: String) throws {
        guard let window = try question(),
              let target = try elements(in: window, role: kAXButtonRole).first(where: { try name($0) == button }) else {
            throw StepError.failed("the warning has no button named \(button)")
        }
        try perform(kAXPressAction, on: target, button)
    }

    var isActive: Bool { NSRunningApplication(processIdentifier: pid)?.isActive ?? false }

    /// Whether this window of Turnlilt has the keyboard.
    func hasKeyboard(_ wanted: String) throws -> Bool {
        guard isActive, let window = try attribute(application, kAXFocusedWindowAttribute) else { return false }
        return try title(window as! AXUIElement) == wanted // The attribute's only type is an element.
    }

    func closeSettings() throws {
        // macOS lists the window only after it has finished leaving a fullscreen Space.
        let button = try poll(reaction) { try window(Self.settingsTitle).flatMap { try attribute($0, kAXCloseButtonAttribute) } }
        guard let button else {
            throw StepError.failed("Settings is not open")
        }
        try perform(kAXPressAction, on: button as! AXUIElement, "the close button")
    }

    /// A button of an ordinary window by its name, or by the name up to a comma: a meeting in a list
    /// also says when it was.
    private func control(_ wanted: String, in title: String) throws -> (window: AXUIElement, button: AXUIElement) {
        guard let window = try window(title) else { throw StepError.failed("the window \(title) is not open") }
        let button = try poll(reaction) {
            try elements(in: window, role: kAXButtonRole).first {
                let name = try name($0)
                return name == wanted || name.hasPrefix(wanted + ",")
            }
        }
        guard let button else { throw StepError.failed("the window \(title) has no button named \(wanted)") }
        return (window, button)
    }

    func press(_ wanted: String, in title: String) throws {
        try perform(kAXPressAction, on: control(wanted, in: title).button, wanted)
    }

    /// The action of VoiceOver that opens the menu which a right click opens. macOS makes its name from a
    /// title and an address.
    private func showMenu(of element: AXUIElement) throws -> String {
        var names: CFArray?
        AXUIElementCopyActionNames(element, &names)
        guard let name = (names as? [String])?.first(where: { $0.hasPrefix("Name:Show Menu\n") }) else {
            throw StepError.failed("VoiceOver has no action that shows the menu")
        }
        return name
    }

    /// Opens the menu of a button, or the menu that a row of a list has for itself, and chooses an item by
    /// the titles that lead to it.
    func pick(_ path: [String], of wanted: String, in title: String, isRow: Bool) throws {
        let (window, button) = try control(wanted, in: title)
        let opened = try openMenu(of: button, by: isRow ? showMenu(of: button) : kAXPressAction)
        let menus = try poll(patience) { () throws -> [AXUIElement]? in
            let menus = try (children(window) + children(button)).filter { try text($0, kAXRoleAttribute) == kAXMenuRole }
            return menus.isEmpty ? nil : menus
        }
        var items = try (menus ?? []).flatMap(children)
        for (depth, name) in path.enumerated() {
            guard let item = try items.first(where: { try self.title($0) == name }) else {
                throw StepError.failed("the menu of \(wanted) has no item named \(name)")
            }
            guard depth == path.count - 1 else {
                items = try children(item).flatMap(children)
                continue
            }
            guard try enabled(item) else { throw StepError.failed("the item \(name) of \(wanted) is disabled") }
            try perform(kAXPressAction, on: item, name)
        }
        try waitUntilClosed(opened)
    }

    /// Whether the menu of a row has this item, and whether it can be chosen.
    func offers(_ name: String, of wanted: String, in title: String) throws -> Bool {
        let (window, button) = try control(wanted, in: title)
        let opened = try openMenu(of: button, by: showMenu(of: button))
        let menu = try poll(patience) {
            try (children(window) + children(button)).first { try text($0, kAXRoleAttribute) == kAXMenuRole }
        }
        guard let menu else { throw StepError.failed("\(wanted) has no menu") }
        let item = try children(menu).first { try self.title($0) == name }
        let offers = try item.map(enabled) ?? false
        AXUIElementPerformAction(menu, kAXCancelAction as CFString)
        try waitUntilClosed(opened)
        return offers
    }

    /// Writes into the text field that has this name, as assistive technology does.
    func write(_ words: String, into field: String, in title: String) throws {
        guard let window = try window(title) else { throw StepError.failed("the window \(title) is not open") }
        let element = try poll(reaction) {
            try whole { try tree(window) }.first {
                let role = try text($0, kAXRoleAttribute)
                guard [kAXTextFieldRole, kAXTextAreaRole].contains(role) else { return false }
                return try name($0) == field
            }
        }
        guard let element else { throw StepError.failed("the window \(title) has no field named \(field)") }
        AXUIElementSetAttributeValue(element, kAXFocusedAttribute as CFString, kCFBooleanTrue)
        let result = AXUIElementSetAttributeValue(element, kAXValueAttribute as CFString, words as CFString)
        guard result == .success else { throw StepError.failed("writing into \(field) returned \(result.rawValue)") }
    }

    /// Presses a key in the window of Turnlilt that has the keyboard. `writes` is what the key writes,
    /// if it is not what the keyboard layout says. `toWhateverHasIt` types as the keyboard does, and only while Turnlilt
    /// is in front.
    private func press(key: CGKeyCode, _ flags: CGEventFlags = [], writes: Character? = nil, toWhateverHasIt isShared: Bool = false) throws {
        for down in [true, false] {
            guard let event = CGEvent(keyboardEventSource: nil, virtualKey: key, keyDown: down) else {
                throw StepError.environment("macOS made no key event")
            }
            event.flags = flags
            if let units = writes.map({ Array(String($0).utf16) }) {
                event.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
            }
            guard isShared else {
                event.postToPid(pid)
                continue
            }
            guard isActive else { throw StepError.environment("another app has the keyboard") }
            event.post(tap: .cghidEventTap)
        }
    }

    func pressReturn() throws { try press(key: 0x24) }

    private func frame(_ element: AXUIElement) throws -> CGRect? {
        guard let place = try attribute(element, kAXPositionAttribute), let size = try attribute(element, kAXSizeAttribute) else { return nil }
        var frame = CGRect.zero
        // The two attributes only have these types.
        AXValueGetValue(place as! AXValue, .cgPoint, &frame.origin)
        AXValueGetValue(size as! AXValue, .cgSize, &frame.size)
        return frame
    }

    /// Goes to this folder in the save dialog of the note, as Command-Shift-G does, and presses Save. Only
    /// when the dialog says that it is there, so that no file ever lands among the user's own.
    func save(into folder: String) throws {
        let sheet = try poll(reaction) { () throws -> AXUIElement? in
            guard let window = try window(Self.noteTitle) else { return nil }
            return try children(window).first { try text($0, kAXRoleAttribute) == kAXSheetRole }
        }
        guard let sheet else { throw StepError.failed("no save dialog came") }
        let button = try poll(reaction) { try whole { try tree(sheet) }.first { try text($0, kAXIdentifierAttribute) == "OKButton" } }
        guard let button else { throw StepError.failed("the save dialog has no Save button") }
        // macOS draws the dialog in a process of its own, which never sees keys that are sent to Turnlilt.
        try press(key: 0x05, [.maskCommand, .maskShift], toWhateverHasIt: true)
        Thread.sleep(forTimeInterval: 1) // the field for the path slides in
        for letter in folder { try press(key: 0, writes: letter, toWhateverHasIt: true) }
        Thread.sleep(forTimeInterval: 1) // the dialog looks for the folder
        try press(key: 0x24, toWhateverHasIt: true)
        let name = URL(fileURLWithPath: folder).lastPathComponent
        let isThere = try poll(reaction) {
            try elements(in: sheet, role: kAXPopUpButtonRole).contains { try text($0, kAXValueAttribute) == name } ? true : nil
        }
        guard isThere != nil else {
            throw StepError.environment("the save dialog did not go to the folder of the test")
        }
        try perform(kAXPressAction, on: button, "Save")
        guard try poll(reaction, { try window(Self.noteTitle).map(children)?.contains { try text($0, kAXRoleAttribute) == kAXSheetRole } == true ? nil : true }) != nil else {
            throw StepError.failed("the save dialog did not close")
        }
    }

    /// Whether the window shows this text where it can be read, and not only further down.
    func isInView(_ words: String, in title: String) throws -> Bool {
        guard let window = try window(title), let visible = try frame(window) else { return false }
        return try elements(in: window, role: kAXStaticTextRole).contains {
            guard try text($0, kAXValueAttribute) == words, let frame = try frame($0) else { return false }
            return frame.height > 0 && visible.contains(frame)
        }
    }

    /// Chooses a value in one of the two pop-up buttons in Settings.
    func chooseSetting(_ control: Int, _ value: String) throws {
        guard let window = try window(Self.settingsTitle) else { throw StepError.failed("Settings is not open") }
        let popUp = try elements(in: window, role: kAXPopUpButtonRole)[control]
        let menu = try openMenu(of: popUp)
        // AppKit lists the open menu under its button. Rune opens it from the window, so macOS lists it
        // directly there. VoiceOver is told about both in the same way. Nowhere else counts.
        let item = try poll(patience) {
            try children(popUp).flatMap(children).first { try title($0) == value }
                ?? children(window).filter { try text($0, kAXRoleAttribute) == kAXMenuRole }
                .flatMap(children).first { try title($0) == value }
        }
        guard let item else { throw StepError.failed("Settings offers no \(value)") }
        try perform(kAXPressAction, on: item, value)
        // Turnlilt learns the choice only when the menu has closed, which can take longer than `quiet`.
        try waitUntilClosed(menu)
    }
}
