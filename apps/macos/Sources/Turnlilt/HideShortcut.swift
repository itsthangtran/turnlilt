import AppKit
import Carbon.HIToolbox
import TurnliltBindings

/// Registers the global shortcut with Carbon hot keys, which need no permission.
@MainActor
final class HideShortcut {
    enum Status {
        case off, active
        /// macOS uses it, another app holds it exclusively, or this keyboard has no such key.
        case unavailable
    }

    private(set) var status = Status.off
    private(set) var shortcut: Shortcut?
    var pressed: () -> Void = {}
    private var hotKey: EventHotKeyRef?
    private var handler: EventHandlerRef?
    private static let id = EventHotKeyID(signature: 0x546C_6C74, id: 1) // "Tllt"

    init() {
        var kind = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, _, context in
            // Carbon delivers to the application target on the main thread.
            MainActor.assumeIsolated { Unmanaged<HideShortcut>.fromOpaque(context!).takeUnretainedValue().pressed() }
            return noErr
        }, 1, &kind, Unmanaged.passUnretained(self).toOpaque(), &handler)
    }

    /// Registers this shortcut in place of the last one. Call it again to retry after a conflict.
    func register(_ new: Shortcut?) {
        if new == shortcut, status != .unavailable, (new == nil) == (hotKey == nil) { return }
        release()
        shortcut = new
        guard let new else {
            status = .off
            return
        }
        guard let code = Self.keyCode(for: new.key), !Self.isUsedByMacOS(code, new.modifiers) else {
            status = .unavailable
            return
        }
        // Exclusive, because macOS reports a conflict only between exclusive shortcuts, and
        // because Hide must not also trigger something in another app.
        let result = RegisterEventHotKey(UInt32(code), new.modifiers, Self.id, GetApplicationEventTarget(),
            OptionBits(kEventHotKeyExclusive), &hotKey)
        status = result == noErr ? .active : .unavailable
    }

    private func release() {
        if let hotKey { UnregisterEventHotKey(hotKey) }
        hotKey = nil
    }

    func close() {
        release()
        if let handler { RemoveEventHandler(handler) }
        handler = nil
    }

    private static func isUsedByMacOS(_ code: Int, _ modifiers: UInt32) -> Bool {
        var list: Unmanaged<CFArray>?
        guard CopySymbolicHotKeys(&list) == noErr,
              let keys = list?.takeRetainedValue() as? [[String: Any]] else { return false }
        return keys.contains {
            $0[kHISymbolicHotKeyEnabled as String] as? Bool == true && $0[kHISymbolicHotKeyCode as String] as? Int == code
                && $0[kHISymbolicHotKeyModifiers as String] as? UInt32 == modifiers
        }
    }

    /// The key that types this character on the current keyboard layout.
    static func keyCode(for character: String) -> Int? {
        guard let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource()?.takeRetainedValue(),
              let property = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return nil }
        let data = Unmanaged<CFData>.fromOpaque(property).takeUnretainedValue() as Data
        return data.withUnsafeBytes { bytes in
            guard let layout = bytes.bindMemory(to: UCKeyboardLayout.self).baseAddress else { return nil }
            // Codes from 50 on are not in the main block of letters and digits.
            return (0..<50).first { code in
                var dead: UInt32 = 0
                var length = 0
                var typed = [UniChar](repeating: 0, count: 4)
                let result = UCKeyTranslate(layout, UInt16(code), UInt16(kUCKeyActionDown), 0, UInt32(LMGetKbdType()),
                    OptionBits(kUCKeyTranslateNoDeadKeysMask), &dead, typed.count, &length, &typed)
                return result == noErr && String(utf16CodeUnits: typed, count: length).uppercased() == character
            }
        }
    }
}

extension Shortcut {
    private var held: [(symbol: String, word: String)] {
        [(control, "⌃", "Control"), (alt, "⌥", "Option"), (shift, "⇧", "Shift"), (command, "⌘", "Command")]
            .filter(\.0).map { ($0.1, $0.2) }
    }

    var symbols: String { held.map(\.symbol).joined() }
    var words: String { held.map(\.word).joined(separator: "-") }

    /// Carbon's mask.
    var modifiers: UInt32 {
        UInt32((control ? controlKey : 0) | (alt ? optionKey : 0) | (shift ? shiftKey : 0) | (command ? cmdKey : 0))
    }

    var menuModifiers: NSEvent.ModifierFlags {
        var flags: NSEvent.ModifierFlags = []
        if control { flags.insert(.control) }
        if alt { flags.insert(.option) }
        if shift { flags.insert(.shift) }
        if command { flags.insert(.command) }
        return flags
    }
}
