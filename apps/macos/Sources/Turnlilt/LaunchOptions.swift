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
        // Most Mac volumes ignore case. Refusing a name that differs only by case is safe on the others.
        guard let resolved, own.map({ resolved.compare($0, options: .caseInsensitive) != .orderedSame }) ?? true else {
            throw Self.notSeparate
        }
    }

    private static let notSeparate = Invalid(message: "\(sampleArgument) needs --profile with a separate directory")

    /// Creates the profile of a sample meeting and compares files, not names, because two paths can
    /// lead to one folder. Removes the folder again if it turns out to be the user's own.
    static func prepareSampleProfile(_ profile: String, ownProfile: String? = ownProfile()) throws {
        let files = FileManager.default
        let isNew = !files.fileExists(atPath: profile)
        do {
            try files.createDirectory(atPath: profile, withIntermediateDirectories: true)
        } catch {
            throw Invalid(message: "the --profile directory could not be created")
        }
        guard let ownProfile else { return }
        for file in ["", "/turnlilt.sqlite3"] {
            guard let identity = identity(profile + file), identity == Self.identity(ownProfile + file) else { continue }
            if isNew { rmdir(profile) }
            throw notSeparate
        }
    }

    /// The volume and file number, after symbolic links.
    private static func identity(_ path: String) -> [UInt64]? {
        var info = stat()
        return stat(path, &info) == 0 ? [UInt64(truncatingIfNeeded: info.st_dev), info.st_ino] : nil
    }

    static func ownProfile() -> String? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("com.itsthangtran.turnlilt").path
    }
}
