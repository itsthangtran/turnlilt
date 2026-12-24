import AppKit
import TurnliltBindings

/// A made-up meeting for trying and testing the panel. It records nothing, detects nothing and
/// runs only with `--sample-meeting` and a separate profile. S02 brings real meetings.
@MainActor
final class SampleMeeting {
    static let contents = [
        PanelContent.listening,
        PanelContent(context: "Sample · QA sign-off", sentences: [["I’d like to check the error rates first."]]),
        PanelContent(context: "Sample · rollout plan", sentences: [
            ["I see the risk with a full rollout."],
            ["Could we start at 10%", "and watch errors for a day?"],
            ["If QA approves,", "we expand on Thursday."],
        ]),
        PanelContent(context: "Sample · orders-v2 release", sentences: [
            ["Let’s start with 10%, as planned, because the rollback is still untested."],
            ["If something goes wrong with orders-v2, fewer users are affected and p95 stays under 250 ms."],
            ["We can expand once Nguyễn Thị Phương Thảo confirms that QA approves the release."],
        ]),
    ]

    private let panel: PanelController
    private var next = 0
    private var meetings = 0
    private var shares: [String] = []
    private var lastShare = 0
    private var meeting: String { "sample-\(meetings)" }

    init(panel: PanelController) {
        self.panel = panel
        panel.stop = { [weak self] in self?.stop() }
    }

    func makeMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.items = [
            ActionItem("Next Reply") { [weak self] in self?.showNext() },
            ActionItem("Start Sharing") { [weak self] in self?.startSharing() },
            ActionItem("End Sharing") { [weak self] in self?.endSharing() },
            ActionItem("Switch Meeting") { [weak self] in self?.switchMeeting() },
            ActionItem("Start Meeting") { [weak self] in self?.start() },
        ]
        return menu
    }

    func start() {
        guard panel.presentation == .noMeeting else { return }
        meetings += 1
        next = 0
        showNext()
        panel.send(.meetingStarted(meeting: meeting))
    }

    private func stop() { panel.send(.meetingEnded(meeting: meeting)) }

    private func showNext() {
        panel.show(Self.contents[next])
        next = (next + 1) % Self.contents.count
    }

    private func startSharing() {
        lastShare += 1
        shares.append("share-\(lastShare)")
        panel.send(.sharingStarted(share: shares.last!))
    }

    private func endSharing() {
        guard let share = shares.popLast() else { return }
        panel.send(.sharingEnded(share: share))
    }

    private func switchMeeting() {
        guard panel.presentation != .noMeeting else { return }
        let old = meeting
        meetings += 1
        panel.send(.meetingSwitched(from: old, to: meeting))
    }
}
