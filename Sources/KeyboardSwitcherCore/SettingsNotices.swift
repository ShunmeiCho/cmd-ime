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
    }

    private struct Failure: Equatable, Sendable {
        let kind: FailureKind
        let text: String
    }

    public var board: BoardNotice?
    private var failures: [Failure] = []

    public init() {}

    /// The failure to show in the settings window: the latest one still standing.
    public var failure: String? { failures.last?.text }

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

    /// Takes down the failure on show; an earlier one still standing shows next.
    public mutating func dismissFailure() {
        _ = failures.popLast()
    }

    private mutating func report(_ kind: FailureKind, _ text: String) {
        failures.removeAll { $0.kind == kind }
        failures.append(Failure(kind: kind, text: text))
    }
}
