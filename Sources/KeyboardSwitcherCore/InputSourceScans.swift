#if os(macOS)
import Foundation

/// Has the input sources listed by a process of its own, and has the switcher go by what that found. A newer request
/// supersedes one still on its way.
@MainActor
public final class InputSourceScans {
    public enum Outcome: Equatable, Sendable {
        /// What it found.
        case taken([InputSourceInfo])
        /// Why it failed, and the list to go by meanwhile, nil when nothing could be listed.
        case failed(String, sources: [InputSourceInfo]?)
        /// It was cancelled, or a later one says how things are.
        case passedOver
    }

    /// Every scan but one passed over.
    public var onScan: ((Outcome) -> Void)?
    /// What the user has to know of a list that may be out of date, nil once it is not.
    public var onNotice: ((String?) -> Void)?

    private let switcher: InputSourceSwitcher
    private let scan: () async throws -> InputSourceRefreshResult
    private let pause: (Duration) async -> Void
    private var begun = 0

    public convenience init(for switcher: InputSourceSwitcher, scan: @escaping () async throws -> InputSourceRefreshResult) {
        self.init(for: switcher, pause: { try? await Task.sleep(for: $0) }, scan: scan)
    }

    /// `pause` waits between two tries.
    init(
        for switcher: InputSourceSwitcher, pause: @escaping (Duration) async -> Void,
        scan: @escaping () async throws -> InputSourceRefreshResult
    ) {
        self.switcher = switcher
        self.pause = pause
        self.scan = scan
    }

    /// Call when macOS says that the sources changed, and when the user may be about to look at them. Not on a key.
    @discardableResult
    public func refresh() async -> Outcome {
        begun += 1
        let number = begun
        let outcome: Outcome
        do {
            let result = try await scan()
            guard number == begun else { return .passedOver }
            switcher.updateConfig(switcher.config, scan: result)
            outcome = result.fallbackReason.map { .failed($0, sources: result.sources) } ?? .taken(result.sources)
        } catch is CancellationError {
            return .passedOver
        } catch {
            guard number == begun else { return .passedOver }
            outcome = .failed(error.localizedDescription, sources: nil)
        }
        onScan?(outcome)
        return outcome
    }
}
#endif
