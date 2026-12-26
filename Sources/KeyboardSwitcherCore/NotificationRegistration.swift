import Foundation

/// Which notifications of an app are still to be registered for. An app that is just starting refuses
/// them, and without them a change in it is never noticed, so what is missing is tried again: a limited
/// number of times, with a longer pause each time.
public struct NotificationRegistration: Equatable, Sendable {
    public enum Answer: Sendable {
        case registered
        /// The app never posts this one.
        case unsupported
        case failed
    }

    static let pauses: [TimeInterval] = [0.2, 0.5, 1, 2, 4]

    public private(set) var missing: [String]
    private var attempts = 0

    public init(_ names: [String]) {
        missing = names
    }

    /// Registers for what is missing. Returns how long to wait before the next attempt, nil when there is
    /// none to make: nothing is missing any more, or it was tried often enough.
    public mutating func attempt(_ register: (String) -> Answer) -> TimeInterval? {
        missing = missing.filter { register($0) == .failed }
        defer { attempts += 1 }
        guard !missing.isEmpty, attempts < Self.pauses.count else { return nil }
        return Self.pauses[attempts]
    }
}
