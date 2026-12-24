import Foundation

/// Where a release's files live and how its published checksum is read.
public enum UpdatePackage {
    public static let repository = "ShunmeiCho/cmd-ime"

    /// The zip and the `.sha256` file that `script/package_app.sh` publishes beside it.
    public static func assetURLs(version: String) -> (zip: URL, checksum: URL)? {
        // Only a plain X.Y.Z may reach a URL.
        guard version.range(of: #"^\d+\.\d+\.\d+$"#, options: .regularExpression) != nil,
              let zip = URL(string: "https://github.com/\(repository)/releases/download/v\(version)/CmdIME-\(version).zip")
        else { return nil }
        return (zip, zip.appendingPathExtension("sha256"))
    }

    /// `shasum -a 256` output: the digest, two spaces, the file name. Only the digest matters.
    public static func publishedChecksum(from text: String) -> String? {
        guard let token = text.split(whereSeparator: \.isWhitespace).first.map(String.init) else { return nil }
        let digest = token.lowercased()
        return digest.range(of: "^[0-9a-f]{64}$", options: .regularExpression) != nil ? digest : nil
    }
}

/// How often the background check may run. Six hours is the default: a fix reaches a
/// windowless app the same day, and the unauthenticated GitHub limit (60 requests an hour)
/// stays far away.
public enum UpdateCheckFrequency: String, CaseIterable, Sendable {
    case sixHours
    case daily
    case weekly

    public var interval: TimeInterval {
        switch self {
        case .sixHours: 6 * 60 * 60
        case .daily: 24 * 60 * 60
        case .weekly: 7 * 24 * 60 * 60
        }
    }

    public var title: String {
        switch self {
        case .sixHours: CoreLocalization.text("6 hours")
        case .daily: CoreLocalization.text("Daily")
        case .weekly: CoreLocalization.text("Weekly")
        }
    }
}

/// What the background update reminder remembers between launches.
public struct UpdateReminderState: Equatable, Sendable {
    public var isEnabled: Bool
    public var frequency: UpdateCheckFrequency
    /// Off: updates still show in the settings window, but no system notification is posted.
    public var notifies: Bool
    public var lastCheck: Date?
    public var lastNotifiedVersion: String?
    public var skippedVersion: String?

    public init(isEnabled: Bool = true, frequency: UpdateCheckFrequency = .sixHours, notifies: Bool = true,
                lastCheck: Date? = nil, lastNotifiedVersion: String? = nil, skippedVersion: String? = nil) {
        self.isEnabled = isEnabled
        self.frequency = frequency
        self.notifies = notifies
        self.lastCheck = lastCheck
        self.lastNotifiedVersion = lastNotifiedVersion
        self.skippedVersion = skippedVersion
    }
}

public enum UpdateReminderPolicy {
    public static func shouldCheck(now: Date, state: UpdateReminderState) -> Bool {
        guard state.isEnabled else { return false }
        guard let last = state.lastCheck else { return true }
        // A clock set backwards must not silence the reminder for good.
        return now < last || now.timeIntervalSince(last) >= state.frequency.interval
    }

    /// One notification per version, and none for a version the user chose to skip.
    public static func shouldNotify(latest: String, current: String, state: UpdateReminderState) -> Bool {
        guard state.isEnabled, state.notifies, AppVersion(latest) > AppVersion(current) else { return false }
        return latest != state.lastNotifiedVersion && latest != state.skippedVersion
    }

    /// Whether a found version is brought up. One the user skipped waits for a newer version, or for
    /// the user's own Check for Updates.
    public static func shouldOffer(latest: String, state: UpdateReminderState, askedByUser: Bool) -> Bool {
        askedByUser || latest != state.skippedVersion
    }
}

/// The background check itself: one at a time, and only an answered one counts as a check.
@MainActor
public final class UpdateReminderCheck {
    private var isRunning = false
    private var lastOneFailed = false

    public init() {}

    /// Runs `check` when one is due, and `answered` right after it returns. Nil when none was due,
    /// one is still running, or this one failed. After a failure only the hourly call tries again,
    /// not one made because a setting changed.
    public func runIfDue<Answer: Sendable>(
        isHourly: Bool,
        now: Date,
        state: UpdateReminderState,
        check: @MainActor () async throws -> Answer,
        answered: () -> Void
    ) async -> Answer? {
        guard !isRunning, isHourly || !lastOneFailed,
              UpdateReminderPolicy.shouldCheck(now: now, state: state) else { return nil }
        isRunning = true
        defer { isRunning = false }
        lastOneFailed = true
        guard let answer = try? await check() else { return nil }
        lastOneFailed = false
        answered()
        return answer
    }
}
