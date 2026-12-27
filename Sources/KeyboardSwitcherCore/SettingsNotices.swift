import Foundation

/// The Slots page's notice, one at a time.
public enum BoardNotice: Equatable, Sendable {
    case rejected(String)
    /// Something the app tried to do did not work; the text is what went wrong.
    case failed(String)
    case removed(slotName: String)
    case found(sourceID: String, name: String)
}

/// How a switch the event tap or App Memory asked for ended.
public enum SwitchOutcome: Equatable, Sendable {
    case confirmed
    case failed(String)
}

/// What the settings window has to tell. Failures nobody was looking at when they happened stay
/// apart from the board's notice, so finding a new input source cannot replace them.
public struct SettingsNotices: Equatable, Sendable {
    public enum FailureKind: Equatable, Sendable {
        /// The settings are not the ones the user left. Only the user takes this one down.
        case configReset
        case configReload
        case switching
        case sourceScan
    }

    public struct Failure: Equatable, Sendable, Identifiable {
        public let kind: FailureKind
        public let text: String
        public var id: FailureKind { kind }
    }

    public var board: BoardNotice?
    /// What the settings window shows, oldest first, at most one of each kind. All of them show at
    /// once: none may hide another that is still true.
    public private(set) var failures: [Failure] = []

    public init() {}

    public func failure(_ kind: FailureKind) -> String? {
        failures.first { $0.kind == kind }?.text
    }

    public mutating func configWasReset(_ text: String) {
        report(.configReset, text)
    }

    /// config.json changed on disk. Settings that read fine again, the ones already in use
    /// included, end an earlier failure.
    public mutating func configReloaded(_ decision: ConfigReloadDecision) {
        switch decision {
        case .unchanged, .apply:
            failures.removeAll { $0.kind == .configReload }
        case let .unreadable(reason):
            report(.configReload, CoreLocalization.text(
                "config.json changed but could not be read (%@). Keeping the current settings.", reason
            ))
        }
    }

    public mutating func switchEnded(_ outcome: SwitchOutcome) {
        switch outcome {
        case .confirmed:
            failures.removeAll { $0.kind == .switching }
        case let .failed(text):
            report(.switching, text)
        }
    }

    /// Nil when the list of input sources is known to be right again.
    public mutating func sourcesScanned(_ problem: String?) {
        if let problem { report(.sourceScan, problem) } else { dismissFailure(.sourceScan) }
    }

    public mutating func dismissFailure(_ kind: FailureKind) {
        failures.removeAll { $0.kind == kind }
    }

    private mutating func report(_ kind: FailureKind, _ text: String) {
        failures.removeAll { $0.kind == kind }
        failures.append(Failure(kind: kind, text: text))
    }
}
