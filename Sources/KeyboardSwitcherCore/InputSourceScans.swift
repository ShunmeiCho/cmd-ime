#if os(macOS)
import Foundation

/// Has the input sources listed by a process of its own, and has the switcher go by what that found (B6). This process
/// can go on listing a source that was removed, so only such a scan tells it from one that was put back.
///
/// Scans can overlap and end in any order. Each counts for the moment it began: what one found stands until one that
/// began later has worked, whatever became of those in between.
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

    /// Every scan but one passed over, also one that nobody called `refresh` for.
    public var onScan: ((Outcome) -> Void)?
    /// What the user has to know of a list that may be out of date, nil once it is not.
    public var onNotice: ((String?) -> Void)?

    /// Before each further try. For some seconds after a source was added, a new process can need longer to list them all
    /// than a scan is given.
    private static let waits: [Duration] = [.seconds(1), .seconds(2), .seconds(4), .seconds(8)]

    /// What was asked for once, and is scanned for again while it fails.
    @MainActor
    private final class Request {
        /// The number of its last scan. All scans are numbered as they begin.
        var number: Int
        /// Why that one failed, nil while it is on its way.
        var problem: String?
        var isWaiting = false
        var waits = InputSourceScans.waits[...]

        init(number: Int) { self.number = number }
    }

    private let switcher: InputSourceSwitcher
    private let scan: () async throws -> InputSourceRefreshResult
    private let pause: (Duration) async -> Void
    private var lastNumber = 0
    /// The number of the last begun of the scans that worked.
    private var taken = 0
    /// The requests later than that one, the latest last: those on their way, after at most one that failed. While there
    /// is one, a source may have come or gone since.
    private var open: [Request] = [] {
        didSet { openChanged() }
    }
    /// The scan the listener that runs began with, nil when none runs.
    private var run: Int?
    /// The last that was told. The user may have taken it down.
    private var said: String? {
        didSet { onNotice?(said) }
    }
    /// The last failure that was told, with the number of its scan. That is so until a scan begun later has worked, also
    /// once its request has given way to a later one that failed without a word.
    private var told: (number: Int, text: String)?

    #if DEBUG
    var requestsKeptForTesting: Int { open.count }
    #endif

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
        switcher.onListenerChange = { [weak self] isRunning in
            MainActor.assumeIsolated { self?.listenerChanged(isRunning: isRunning) }
        }
    }

    /// Call when macOS says that the sources changed, and when the user may be about to look at them. Not on a key.
    /// Once cancelled, it is as if nobody had asked.
    @discardableResult
    public func refresh() async -> Outcome {
        await scan(for: ask())
    }

    /// Whatever the last scan found, a source may have come or gone in the pause. Keys do not wait for this one.
    private func listenerChanged(isRunning: Bool) {
        guard isRunning else { return run = nil }
        let request = ask()
        run = request.number
        Task { await scan(for: request) }
    }

    private func ask() -> Request {
        lastNumber += 1
        let request = Request(number: lastNumber)
        open.append(request)
        return request
    }

    private func openChanged() {
        guard !open.isEmpty else {
            switcher.onLeftOut = nil
            said = nil
            return
        }
        switcher.onLeftOut = { [weak self] source in
            MainActor.assumeIsolated {
                self?.said = CoreLocalization.text(
                    "%@ was not used: the last check of the input sources did not find it, and none has worked since.", source.localizedName
                )
            }
        }
    }

    @discardableResult
    private func scan(for request: Request, isWanted: () -> Bool = { true }) async -> Outcome {
        let number = request.number
        var result: InputSourceRefreshResult?
        var problem: String?
        do {
            result = try await scan()
            problem = result?.fallbackReason
        } catch {
            problem = error.localizedDescription
        }
        guard isWanted() else { return .passedOver }
        guard !Task.isCancelled else {
            open.removeAll { $0 === request }
            // One before it may have failed without a word, because this one was to say how things are.
            if let latest = open.last, let problem = latest.problem { failed(latest, problem) }
            return .passedOver
        }
        let outcome: Outcome
        if let problem {
            request.problem = problem
            // Those before it have nothing more to say, except that they worked.
            open.removeAll { $0.number < number }
            guard request === open.last else { return .passedOver }
            switcher.updateConfig(switcher.config)
            outcome = .failed(problem, sources: try? switcher.currentSources())
            failed(request, problem)
        } else if let result, number > taken {
            taken = number
            switcher.updateConfig(switcher.config, scan: result)
            outcome = .taken(result.sources)
            open.removeAll { $0.number <= number }
            if let failure = told, failure.number < number { told = nil }
            // What was said of a source left out is over. A failure of one begun later is not.
            if said != told?.text { said = told?.text }
        } else {
            return .passedOver
        }
        onScan?(outcome)
        return outcome
    }

    private func failed(_ request: Request, _ problem: String) {
        if told?.number != request.number {
            let text = CoreLocalization.text("Input source refresh failed: %@", problem)
            told = (request.number, text)
            said = text
        }
        // Nobody presses anything while no listener runs, and the next one has the sources scanned for.
        guard let run, !request.isWaiting, let wait = request.waits.popFirst() else { return }
        request.isWaiting = true
        Task {
            await pause(wait)
            request.isWaiting = false
            // A later request is scanned for again itself.
            guard run == self.run, request === open.last else { return }
            lastNumber += 1
            request.number = lastNumber
            request.problem = nil
            await scan(for: request) { run == self.run }
        }
    }
}
#endif
