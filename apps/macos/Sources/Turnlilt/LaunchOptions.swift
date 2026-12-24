import Foundation

/// What the command line asks for. An ordinary launch has no arguments.
struct LaunchOptions: Equatable, Sendable {
    static let sampleArgument = "--sample-meeting"

    struct Invalid: Error, Equatable {
        var message: String
    }

    /// Nil means the user's own profile.
    var profile: String?
    /// Shows made-up replies and sharing signals. Never records.
    var sampleMeeting = false

    init(arguments: [String], ownProfile: String? = LaunchOptions.ownProfile()) throws {
        if let index = arguments.firstIndex(of: "--profile") {
            guard index + 1 < arguments.count, arguments[index + 1].hasPrefix("/") else {
                throw Invalid(message: "--profile needs an absolute path")
            }
            profile = arguments[index + 1]
        }
        sampleMeeting = arguments.contains(Self.sampleArgument)
        guard sampleMeeting else { return }
        let resolved = profile.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path }
        let own = ownProfile.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path }
        guard let resolved, resolved != own else {
            throw Invalid(message: "\(Self.sampleArgument) needs --profile with a separate directory")
        }
    }

    static func ownProfile() -> String? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("com.itsthangtran.turnlilt").path
    }
}
