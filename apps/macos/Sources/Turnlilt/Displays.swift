import AppKit
import ColorSync
import TurnliltBindings

/// Describes the connected displays for the core and reports when they change. Uses public
/// CoreGraphics and AppKit calls and no camera.
@MainActor
final class Displays {
    var changed: () -> Void = {}

    init() {
        NotificationCenter.default.addObserver(self, selector: #selector(update),
            name: NSApplication.didChangeScreenParametersNotification, object: nil)
    }

    @objc private func update() { changed() }

    func current() -> [Display] {
        var count: UInt32 = 0
        CGGetOnlineDisplayList(0, nil, &count)
        var ids = [CGDirectDisplayID](repeating: 0, count: Int(count))
        CGGetOnlineDisplayList(count, &ids, &count)
        ids = Array(ids.prefix(Int(count)))
        let screens = Dictionary(NSScreen.screens.compactMap { screen in Self.id(of: screen).map { ($0, screen) } },
            uniquingKeysWith: { first, _ in first })
        let main = NSScreen.main.flatMap(Self.id(of:))
        return ids.map { id in
            let source = CGDisplayMirrorsDisplay(id)
            return Display(id: Self.stableID(id),
                visible: Self.visibleArea(screens[id], CGDisplayBounds(id)),
                mirrors: source == kCGNullDirectDisplay ? nil : ids.firstIndex(of: source).map(UInt32.init),
                // The camera of a Mac with a built-in display sits in that display. An external
                // camera cannot be matched to a display without opening it.
                hasCamera: CGDisplayIsBuiltin(id) != 0,
                isCurrent: id == main)
        }
    }

    private static func id(of screen: NSScreen) -> CGDirectDisplayID? {
        screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID
    }

    private static func stableID(_ id: CGDirectDisplayID) -> String {
        if let uuid = CGDisplayCreateUUIDFromDisplayID(id)?.takeRetainedValue() {
            return CFUUIDCreateString(nil, uuid) as String
        }
        return "\(CGDisplayVendorNumber(id))-\(CGDisplayModelNumber(id))-\(CGDisplaySerialNumber(id))"
    }

    /// A mirrored display has no screen of its own.
    private static func visibleArea(_ screen: NSScreen?, _ bounds: CGRect) -> Rect {
        screen.map { Rect($0.visibleFrame) }
            ?? Rect(x: bounds.minX, y: bounds.minY, width: bounds.width, height: bounds.height)
    }
}

extension Rect {
    /// AppKit's origin is the bottom left of the first screen. The core's is its top left.
    @MainActor
    init(_ frame: NSRect) {
        self.init(x: frame.minX, y: (NSScreen.screens.first?.frame.maxY ?? 0) - frame.maxY,
            width: frame.width, height: frame.height)
    }

    @MainActor
    var frame: NSRect {
        NSRect(x: x, y: (NSScreen.screens.first?.frame.maxY ?? 0) - y - height, width: width, height: height)
    }
}
