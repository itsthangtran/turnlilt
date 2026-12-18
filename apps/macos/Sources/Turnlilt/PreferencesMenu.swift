import AppKit
import TurnliltBindings

@MainActor
final class PreferencesMenu: NSObject, PreferencesObserver {
    let menu = NSMenu()
    private let notice = NSMenuItem()
    private let floating = NSMenuItem(title: "Keep Suggestions Floating", action: nil, keyEquivalent: "")
    private weak var core: TurnliltCore?
    private var subscription: PreferencesSubscription?
    private var revision: UInt64?
    private var closed = false
    private(set) var pending: Task<Void, Never>?

    override init() {
        super.init()
        menu.autoenablesItems = false
        notice.isEnabled = false
        notice.isHidden = true
        menu.addItem(notice)
        floating.target = self
        floating.action = #selector(change)
        floating.isEnabled = false
        menu.addItem(floating)
        menu.addItem(.separator())
        menu.addItem(withTitle: "Quit Turnlilt", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
    }

    func attach(to root: TurnliltCore) async {
        guard !closed else { return }
        core = root
        subscription = root.subscribePreferences(observer: self)
        submit { try root.preferences() }
        await pending?.value
    }

    @objc private func change() {
        guard let core, !closed, pending == nil, revision != nil else { return }
        let value = floating.state != .on
        let id = UUID().uuidString
        submit { try core.setKeepSuggestionsFloating(requestId: id, value: value) }
    }

    private func submit(_ operation: @escaping @Sendable () throws -> PreferencesState) {
        floating.isEnabled = false
        pending = Task.detached { [weak self] in
            guard !Task.isCancelled else { return }
            let result = Result(catching: operation)
            await self?.finish(result)
        }
    }

    private func finish(_ result: Result<PreferencesState, Error>) {
        pending = nil
        guard !closed else { return }
        switch result {
        case .success(let state):
            render(state)
            notice.isHidden = true
        case .failure(let error): fail(error)
        }
        floating.isEnabled = revision != nil
    }

    nonisolated func preferencesChanged(state: PreferencesState) {
        Task { @MainActor [weak self] in self?.render(state) }
    }

    func render(_ state: PreferencesState) {
        guard !closed, revision.map({ state.revision > $0 }) ?? true else { return }
        revision = state.revision
        floating.state = state.keepSuggestionsFloating ? .on : .off
    }

    func fail(_ error: Error) {
        switch error as? TurnliltError {
        case .Failed("store.in_use", _): showProblem("Another copy of Turnlilt is using this profile.")
        case .Failed("store.incompatible", _): showProblem("This profile needs a newer version of Turnlilt.")
        case .Failed("store.write_failed", _): showProblem("Couldn’t save this preference. Try again.")
        case .Failed("store.unavailable", _): showProblem("Turnlilt couldn’t read this profile.")
        default: showProblem("Turnlilt couldn’t complete this request.")
        }
    }

    func showProblem(_ message: String) {
        notice.title = message
        notice.isHidden = false
    }

    func close() {
        closed = true
        floating.isEnabled = false
        pending?.cancel()
        subscription?.cancel()
        subscription = nil
        core = nil
    }
}
