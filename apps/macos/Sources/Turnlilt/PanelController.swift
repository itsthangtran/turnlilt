import AppKit
import TurnliltBindings

/// Reports what happens to the core and shows what the core allows. It never decides on its own
/// to reveal the panel.
@MainActor
final class PanelController: NSObject, NSWindowDelegate {
    private let core: TurnliltCore
    private let preferences: PreferencesClient
    private let displays = Displays()
    private let warning = SharingWarning()
    let panel = LivePanel()
    private(set) var presentation = Presentation.noMeeting
    /// Called after every change of `presentation`.
    var changed: () -> Void = {}
    var stop: () -> Void = {}

    private var isPlacing = false
    private var closed = false
    var isMouseDown: () -> Bool = { NSEvent.pressedMouseButtons & 1 != 0 }
    private var settling: Task<Void, Never>?

    init(core: TurnliltCore, preferences: PreferencesClient) {
        self.core = core
        self.preferences = preferences
        super.init()
        panel.delegate = self
        panel.content.hide.pressed = { [weak self] in self?.send(.hide) }
        panel.content.stop.pressed = { [weak self] in self?.stop() }
        panel.movedByAssistant = { [weak self] in self?.userMoved() }
        displays.changed = { [weak self] in self?.displaysChanged() }
    }

    func send(_ event: PanelEvent) {
        guard !closed else { return }
        let state = core.panelEvent(event: event)
        presentation = state.presentation
        update()
        warning.update(state.warning) { [weak self] id, show in
            self?.send(show ? .confirmShow(warning: id) : .cancelShow(warning: id))
        }
        changed()
    }

    /// A new reply. It never reveals a hidden panel.
    func show(_ content: PanelContent) {
        let visible = panel.isVisible
        panel.content.show(content, animated: visible) { [weak self] in
            guard let self, self.panel.isVisible else { return }
            self.update()
        }
        if visible, !content.sentences.isEmpty {
            NSAccessibility.post(element: panel, notification: .announcementRequested,
                userInfo: [.announcement: content.spoken, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        }
    }

    /// Puts the panel where it belongs, or takes it off the screen.
    private func update() {
        guard !closed, presentation == .visible,
              let frame = core.panelFrame(displays: displays.current(), width: LivePanelView.width,
                  height: panel.content.fittingHeight) else {
            settling?.cancel()
            settling = nil
            panel.makeFirstResponder(nil)
            // A fade would leave the reply in the first frames that others see.
            if presentation == .hiddenForSharing { panel.animationBehavior = .none }
            panel.orderOut(nil)
            return
        }
        // Leaves a panel alone while the user holds it.
        if settling == nil, panel.frame != frame.frame {
            isPlacing = true
            panel.setFrame(frame.frame, display: true)
            isPlacing = false
        }
        panel.animationBehavior = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? .none : .utilityWindow
        if !panel.isVisible { panel.orderFrontRegardless() }
    }

    /// The system may already have moved the window to a remaining display. That is not a choice
    /// by the user, so nothing is saved.
    private func displaysChanged() {
        settling?.cancel()
        settling = nil
        update()
    }

    // MARK: Moves

    /// A move counts as the user's only while the primary button is down.
    func windowDidMove(_ notification: Notification) {
        guard !isPlacing, settling == nil, isMouseDown() else { return }
        settling = Task { [weak self] in
            while self?.isMouseDown() == true {
                try? await Task.sleep(for: .milliseconds(20))
                if Task.isCancelled { return }
            }
            self?.settling = nil
            self?.userMoved()
        }
    }

    func userMoved() {
        guard core.panelMoved(displays: displays.current(), frame: Rect(panel.frame)) else { return }
        update() // brings a panel that was dropped partly off the screen back into view
        preferences.savePanelPlacement()
    }

    /// Takes everything off the screen for good, whatever is still reported.
    func close() {
        closed = true
        settling?.cancel()
        warning.close()
        panel.orderOut(nil)
    }
}
