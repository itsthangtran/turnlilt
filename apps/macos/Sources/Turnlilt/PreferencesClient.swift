import Foundation
import TurnliltBindings

/// Sends preference changes to the core one at a time and reports what the core committed. It
/// keeps no value of its own: every change shown comes back from Rust with a revision.
@MainActor
final class PreferencesClient: PreferencesObserver {
    enum Request {
        case read, shortcut, placement
    }

    private(set) var state: PreferencesState?
    /// True while a shortcut change waits for the core.
    private(set) var isSavingShortcut = false
    private(set) var pending: Task<Void, Never>?
    /// Called after every change of `state` or `isSavingShortcut`.
    var changed: () -> Void = {}
    /// Called after every request, with the error of a failed one.
    var finished: (Request, Error?) -> Void = { _, _ in }

    private weak var core: TurnliltCore?
    private var subscription: PreferencesSubscription?
    private var closed = false

    func attach(to root: TurnliltCore) async {
        guard !closed else { return }
        core = root
        subscription = root.subscribePreferences(observer: self)
        submit(.read) { try root.preferences() }
        await pending?.value
    }

    func setHideShortcut(_ shortcut: Shortcut?) {
        guard let core, !isSavingShortcut, state != nil else { return }
        isSavingShortcut = true
        changed()
        let id = UUID().uuidString
        submit(.shortcut) { try core.setHideShortcut(requestId: id, shortcut: shortcut) }
    }

    /// Saves where the user last put the panel.
    func savePanelPlacement() {
        guard let core else { return }
        let id = UUID().uuidString
        submit(.placement) { try core.savePanelPlacement(requestId: id) }
    }

    private func submit(_ request: Request, _ operation: @escaping @Sendable () throws -> PreferencesState) {
        guard !closed else { return }
        let previous = pending
        pending = Task.detached { [weak self] in
            await previous?.value
            let result = Result(catching: operation)
            await self?.finish(request, result)
        }
    }

    private func finish(_ request: Request, _ result: Result<PreferencesState, Error>) {
        guard !closed else { return }
        if request == .shortcut { isSavingShortcut = false }
        switch result {
        case .success(let state):
            render(state)
            finished(request, nil)
        case .failure(let error):
            finished(request, error)
        }
        changed()
    }

    nonisolated func preferencesChanged(state: PreferencesState) {
        Task { @MainActor [weak self] in self?.render(state) }
    }

    /// Ignores a state older than the one shown.
    func render(_ new: PreferencesState) {
        guard !closed, state.map({ new.revision > $0.revision }) ?? true else { return }
        state = new
        changed()
    }

    /// Accepts no more requests or callbacks. A request that was already accepted still runs, so
    /// that a drag just before Quit is saved. Wait for `pending` before releasing the core.
    func close() {
        closed = true
        subscription?.cancel()
        subscription = nil
        core = nil
    }
}
