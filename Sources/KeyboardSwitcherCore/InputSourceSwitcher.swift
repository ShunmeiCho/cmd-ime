#if os(macOS)
import Foundation

/// Carries out every switch the app makes: a trigger's, App Memory's and the settings window's. There
/// is one at a time, the newest wins, and only a confirmed one is reported.
///
/// Reading, selecting and reporting happen on the main thread, where the input source calls live, and
/// so does every callback. `SwitchQueue` is the only part another thread touches.
public final class InputSourceSwitcher: @unchecked Sendable {
    public private(set) var config: SwitcherConfig
    public var onMessage: ((String) -> Void)?
    public var onSwitch: ((InputRole, InputSourceInfo) -> Void)?
    /// A confirmed switch a trigger asked for, including the binding that actually fired.
    public var onTriggeredSwitch: ((InputRole, InputSourceInfo, KeyTrigger) -> Void)?
    /// A confirmed switch with no slot to report (`requestSwitch(to:reportingAs: nil)`), so
    /// the app still knows the change was its own.
    public var onSilentSwitch: ((InputSourceInfo) -> Void)?
    /// How each switch ended, unless a newer one took its place. `onMessage` has the same failures as
    /// text among other lines, which nobody can tell apart from a success.
    public var onSwitchOutcome: ((SwitchOutcome) -> Void)?
    /// The user's recipes from `ActivationRecipeStore`; they take precedence over the built-in ones.
    public var activationRecipes: [ActivationRecipe] = []

    // For the listener. The first is called on whichever thread asks for a switch.
    var onRequest: (@Sendable () -> Void)?
    var onTriggerLanded: ((_ previous: InputSourceInfo?, _ current: InputSourceInfo) -> Void)?
    var onConfigChange: ((SwitcherConfig) -> Void)?
    // For the scans. The second is there while the last one that worked may be out of date. It gets the source a slot
    // would have had if that one had not found it gone.
    var onListenerChange: ((_ isRunning: Bool) -> Void)?
    var onLeftOut: ((InputSourceInfo) -> Void)?

    private let inputSources: InputSourceService
    /// Nil posts nothing: a listener that never starts has nothing to activate.
    var postKana: (() -> Void)?
    private let queue: SwitchQueue
    private var resolvedSources: [InputRole: InputSourceInfo] = [:]
    /// The last scan that worked.
    private var scan: InputSourceRefreshResult?
    /// Slots a switch was confirmed to, most recent first; a Toggle reads it.
    private(set) var recentSlots: [InputRole] = []
    /// When the last posted Kana key has had time to take effect.
    private var kanaSettlesAt = Date.distantPast
    private static let confirmationRetryDelays: [TimeInterval] = [0.01]

    /// What a switch aims at: a slot resolved through the matcher, or one concrete source
    /// (App Memory restores a source the user had, which may belong to no slot).
    enum Target: Sendable {
        case slot(InputRole)
        case source(InputSourceInfo, reportingAs: InputRole?)
        /// A Toggle: becomes `.slot` on the main queue, once the source in front can be read.
        case toggle(InputRole, InputRole)

        var role: InputRole? {
            switch self {
            case .slot(let role): role
            case .source(_, let role): role
            case .toggle: nil
            }
        }
    }

    /// The trigger behind a switch.
    struct Press: Sendable {
        let trigger: KeyTrigger
        /// System uptime.
        let pressedAt: TimeInterval
        /// Whether the settings it was pressed under still stand, so that the switch shows it works.
        let provesTrigger: @Sendable () -> Bool
    }

    /// One switch on its way through the main thread.
    private struct Switch {
        let number: Int
        let target: Target
        let press: Press?
        /// The source in front when it began, read only while auto space is on.
        var previous: InputSourceInfo?
        let onEnd: ((SwitchOutcome) -> Void)?
    }

    public convenience init(
        config: SwitcherConfig, inputSources: InputSourceService = MacInputSourceService(), postKana: (() -> Void)?
    ) {
        self.init(config: config, inputSources: inputSources, postKana: postKana, queue: SwitchQueue())
    }

    init(config: SwitcherConfig, inputSources: InputSourceService, postKana: (() -> Void)?, queue: SwitchQueue) {
        self.config = config
        self.inputSources = inputSources
        self.postKana = postKana
        self.queue = queue
    }

    // MARK: - Settings and sources

    public func updateConfig(_ config: SwitcherConfig) {
        self.config = config
        onConfigChange?(config)
        refreshResolvedSources()
    }

    /// Takes in a source list made outside this process, which `currentSources` goes by until
    /// the next one. A scan that failed and fell back on what this process lists replaces nothing.
    public func updateConfig(_ config: SwitcherConfig, scan: InputSourceRefreshResult) {
        if scan.fallbackReason == nil {
            self.scan = scan
        }
        updateConfig(config)
    }

    func listenerWillStart() {
        refreshResolvedSources()
    }

    func listenerDidStart() {
        onListenerChange?(true)
    }

    /// What this process lists now, less what the last scan found gone. A long-running process can keep listing
    /// sources the user removed: those it listed when the scan began and the scan did not find. Never kept: the scan
    /// may be older than the last change, and this process may see a change at any time.
    func currentSources() throws -> [InputSourceInfo] {
        inUse(of: try listedSources())
    }

    /// Nil when the last scan has to do.
    private func listedSources() throws -> [InputSourceInfo]? {
        guard let scan else { return try inputSources.listInputSources() }
        // Without the first nothing says which ones the scan found gone. Then a list is only good for what is told.
        guard scan.listedBefore != nil || onLeftOut != nil else { return nil }
        do {
            return try inputSources.listInputSources()
        } catch {
            reportRefreshFailure(error)
            return nil
        }
    }

    private func inUse(of listed: [InputSourceInfo]?) -> [InputSourceInfo] {
        guard let scan else { return listed ?? [] }
        guard let listed, let before = scan.listedBefore else { return scan.sources }
        let now = Set(listed.map(\.id)), known = before.union(scan.sources.map(\.id))
        return scan.sources.filter { now.contains($0.id) } + listed.filter { !known.contains($0.id) }
    }

    /// Returns what this process listed for it.
    @discardableResult
    private func refreshResolvedSources() -> [InputSourceInfo]? {
        do {
            let listed = try listedSources()
            resolvedSources = InputSourceMatcher.bestMatches(sources: inUse(of: listed), config: config)
            return listed
        } catch {
            resolvedSources.removeAll()
            reportRefreshFailure(error)
            return nil
        }
    }

    private func reportRefreshFailure(_ error: any Error) {
        onMessage?(CoreLocalization.text("Input source refresh failed: %@", String(describing: error.localizedDescription)))
    }

    // MARK: - What is in flight

    /// True while a switch is still in flight. Input-source changes seen meanwhile are its own
    /// intermediate steps (a Kana prelude, a retry), not the user's.
    public var isSwitchPending: Bool {
        precondition(Thread.isMainThread)
        return queue.isPending
    }

    /// True while the switch in flight is one of `requestSwitch(to:reportingAs:)`, never one the user
    /// asked for: only such a switch may be put back when the app it was meant for is left.
    public var isSourceSwitchPending: Bool {
        precondition(Thread.isMainThread)
        return queue.isPending && queue.isAutomatic
    }

    /// When the user asked for the switch in flight (system uptime): the press of its trigger. Nil for a
    /// switch nobody asked for. Means nothing once `isSwitchPending` is false.
    public var pendingTriggerAt: TimeInterval? {
        queue.askedAt
    }

    // MARK: - Asking

    /// Selects one concrete source through the same path as a trigger: a newer switch or
    /// trigger supersedes it, the Kana prelude applies, and only a confirmed selection reports.
    /// `role` is the slot `onSwitch` reports, if the source belongs to one; without it the
    /// switch is silent. Call on the main thread.
    public func requestSwitch(to source: InputSourceInfo, reportingAs role: InputRole?) {
        precondition(Thread.isMainThread)
        ask(for: .source(source, reportingAs: role), askedAt: nil, press: nil)
    }

    /// The settings window's Switch button: the user's own choice, like a trigger's, though no trigger
    /// was pressed. `onEnd` says how it went, unless a newer switch took its place. Call on the main thread.
    public func requestSwitch(toSlot slot: InputRole, onEnd: @escaping (SwitchOutcome) -> Void) {
        precondition(Thread.isMainThread)
        ask(for: .slot(slot), askedAt: ProcessInfo.processInfo.systemUptime, press: nil, onEnd: onEnd)
    }

    /// Called from the listener's thread: only records the request and returns, so the key that follows
    /// never waits on a selection or its confirmation retries.
    func requestSwitch(to target: Target, press: Press) {
        ask(for: target, askedAt: press.pressedAt, press: press)
    }

    private func ask(for target: Target, askedAt: TimeInterval?, press: Press?, onEnd: ((SwitchOutcome) -> Void)? = nil) {
        onRequest?()
        // Only ever read on the main thread, where the block below runs.
        nonisolated(unsafe) let asked = Switch(number: queue.add(askedAt: askedAt), target: target, press: press, onEnd: onEnd)
        Self.scheduleOnMainQueue(after: 0) { [weak self] in
            guard let self else { return }
            self.queue.mainThread(isAt: asked.number)
            defer { self.queue.mainThread(isPast: asked.number) }
            self.begin(asked)
        }
    }

    /// Drops every switch asked for so far: a shortcut is being recorded.
    func retireSwitches() {
        queue.retire()
    }

    /// The listener stopped: input sources are left alone from now on, and a Toggle starts over.
    func listenerDidStop() {
        queue.retire()
        recentSlots.removeAll()
        onListenerChange?(false)
    }

    /// Lets the main thread select what was asked for so far, so that the next letter lands in the new
    /// source. See `SwitchQueue.waitForMainThread`.
    func waitForMainThread() {
        guard !Thread.isMainThread else { return }
        queue.waitForMainThread()
    }

    public static func scheduleOnMainQueue(after delay: TimeInterval, _ work: @escaping () -> Void) {
        // All TIS calls live on the main thread, and `work` only ever runs there, so handing it to the
        // main queue is safe.
        nonisolated(unsafe) let work = work
        if delay <= 0 {
            DispatchQueue.main.async { work() }
        } else {
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { work() }
        }
    }

    // MARK: - Carrying out

    private func begin(_ asked: Switch) {
        guard queue.isCurrent(asked.number) else {
            return
        }
        var current = asked
        // Auto space arms only for a switch that leaves another kind of source; read before anything selects.
        current.previous = config.autoSpaceBetweenChineseAndEnglish ? (try? inputSources.currentInputSource()) : nil
        let target: Target
        do {
            target = try decided(asked.target)
        } catch {
            fail(current, error.localizedDescription)
            return
        }
        guard let source = resolvedSource(for: target) else {
            fail(current, CoreLocalization.text("No input method matched this switch slot."))
            return
        }
        // The strategy check comes first so unlisted input methods do no extra work, not even a TIS read.
        guard let postKana,
              case let recipe = SwitchActivationPolicy.plan(for: source, activationRecipes),
              recipe.strategy == .kanaThenSelect,
              SwitchActivationPolicy.needsKanaPrelude(target: source, current: try? inputSources.currentInputSource(), userRecipes: activationRecipes) else {
            // A Kana key from a switch this one superseded may still be taking effect; selecting
            // before it lands would let the system's Kana switch override this one.
            select(source, target: target, for: current, after: kanaSettlesAt.timeIntervalSinceNow)
            return
        }
        postKana()
        kanaSettlesAt = Date(timeIntervalSinceNow: recipe.delay)
        select(source, target: target, for: current, after: recipe.delay)
    }

    /// A Toggle goes to the other slot when the source in front belongs to one of its two, else to
    /// the one switched to last. "Belongs to" is the matcher Peek uses, over every slot in order, so a
    /// source an earlier slot falls back to counts as that slot's, not as one of the Toggle's.
    private func decided(_ target: Target) throws(CoreFault) -> Target {
        guard case let .toggle(first, second) = target else {
            return target
        }
        let currentID = (try? inputSources.currentInputSource())?.id
        var current: InputRole?
        if let sources = try? currentSources() {
            current = try InputSourceMatcher.slot(ofSelectedSourceID: currentID, sources: sources, config: config)
        }
        return .slot(try ToggleDecision.decided(first: first, second: second, current: current, recentSlots: recentSlots))
    }

    private func resolvedSource(for target: Target) -> InputSourceInfo? {
        let role: InputRole
        switch target {
        case .source(let source, _):
            return source
        case .slot(let slot):
            role = slot
        case .toggle:
            return nil
        }
        if resolvedSources[role] == nil {
            tellWhatWasLeftOut(of: role, among: refreshResolvedSources())
        } else if resolvedSources[role]?.id != config.preference(for: role).preferredIDs.first {
            // A fallback is provisional: the preferred source may have appeared
            // since the last scan. Re-match only this slot; first-ID hits stay fast.
            do {
                let listed = try listedSources()
                resolvedSources[role] = InputSourceMatcher.bestMatch(for: role, sources: inUse(of: listed), config: config)
                tellWhatWasLeftOut(of: role, among: listed)
            } catch {
                resolvedSources[role] = nil
                reportRefreshFailure(error)
            }
        }
        return resolvedSources[role]
    }

    /// Goes by the list the slot was just matched from. One made later could differ from it.
    private func tellWhatWasLeftOut(of slot: InputRole, among listed: [InputSourceInfo]?) {
        guard let onLeftOut, let listed else { return }
        // A slot that has its first choice misses nothing.
        if let source = resolvedSources[slot], source.id == config.preference(for: slot).preferredIDs.first { return }
        // In the order this process lists them, which decides between two that suit a slot alike.
        guard let best = InputSourceMatcher.bestMatch(for: slot, sources: listed, config: config),
              !inUse(of: listed).contains(where: { $0.id == best.id }) else { return }
        onLeftOut(best)
    }

    private func select(_ source: InputSourceInfo, target: Target, for current: Switch, after delay: TimeInterval) {
        guard delay <= 0 else {
            Self.scheduleOnMainQueue(after: delay) { [weak self] in
                guard let self, self.queue.isCurrent(current.number) else {
                    return
                }
                self.select(source, target: target, for: current, after: 0)
            }
            return
        }
        selectAndReport(source, role: target.role, for: current, prefix: nil) { [weak self] originalError in
            guard let self else {
                return
            }
            // Only a slot can fall back; a concrete source either selects or it does not.
            guard case .slot(let slot) = target else {
                self.fail(current, CoreLocalization.text("Could not select %@: %@", String(describing: source.localizedName), String(describing: originalError.localizedDescription)))
                return
            }
            self.tellWhatWasLeftOut(of: slot, among: self.refreshResolvedSources())
            guard let fallback = self.resolvedSources[slot], fallback.id != source.id else {
                // No different source to fall back to; surface the real reason
                // instead of the generic "Action failed".
                self.fail(current, CoreLocalization.text("Could not switch this slot: %@", String(describing: originalError.localizedDescription)))
                return
            }
            self.selectAndReport(
                fallback,
                role: slot,
                for: current,
                prefix: CoreLocalization.text("%@ failed: %@", String(describing: source.localizedName), String(describing: originalError.localizedDescription))
            ) { [weak self] error in
                self?.fail(current, CoreLocalization.text("Action failed: %@", String(describing: error.localizedDescription)))
            }
        }
    }

    /// Selects `source` and reports only once the selection is confirmed; retries are scheduled, not slept.
    private func selectAndReport(
        _ source: InputSourceInfo, role: InputRole?, for current: Switch, prefix: String?, onError: @escaping (Error) -> Void
    ) {
        inputSources.selectInputSourceAndConfirm(
            id: source.id,
            retryDelays: Self.confirmationRetryDelays,
            schedule: Self.scheduleOnMainQueue,
            shouldContinue: { [weak self] in
                self?.queue.isCurrent(current.number) ?? false
            },
            completion: { [weak self] result in
                switch result {
                case .success(let selected):
                    self?.report(selected, requested: source, role: role, for: current, prefix: prefix)
                case .failure(let error):
                    onError(error)
                }
            }
        )
    }

    private func fail(_ current: Switch, _ message: String) {
        onMessage?(message)
        onSwitchOutcome?(.failed(message))
        current.onEnd?(.failed(message))
        queue.end(current.number)
    }

    private func report(_ selected: InputSourceInfo?, requested source: InputSourceInfo, role: InputRole?, for current: Switch, prefix: String?) {
        guard selected?.id == source.id else {
            fail(current, InputSourceInfo.verificationMessage(requested: source, current: selected))
            return
        }
        // The callbacks still see this switch as pending: its end comes last.
        defer { queue.end(current.number) }
        onSwitchOutcome?(.confirmed)
        if let role {
            recentSlots.removeAll { $0 == role }
            recentSlots.insert(role, at: 0)
            onSwitch?(role, source)
            if let press = current.press, press.provesTrigger() {
                onTriggeredSwitch?(role, source, press.trigger)
                onTriggerLanded?(current.previous, source)
            }
        } else {
            onSilentSwitch?(source)
        }
        current.onEnd?(.confirmed)
        if let prefix {
            onMessage?(CoreLocalization.text("%@. Selected refreshed input method %@.", String(describing: prefix), String(describing: source.localizedName)))
        } else {
            onMessage?(CoreLocalization.text("Selected %@.", String(describing: source.localizedName)))
        }
    }
}

/// Which switch is the newest, and how far the main thread has got. The listener's thread adds to it and
/// waits on it; everything else happens on the main thread. Every field is read and written under the lock.
final class SwitchQueue: @unchecked Sendable {
    /// Covers the longest Kana delay plus the confirmation retry, so a switch that never reports cannot
    /// stay pending.
    static let pendingBudget: TimeInterval = 1.0
    /// How long a key waits for the main thread to get to a switch.
    private let patience: TimeInterval
    /// How long it waits in all once the main thread is selecting the source.
    private let patienceWhileSelecting: TimeInterval

    private let condition = NSCondition()
    /// Ends a wait on time. The system lets the timeout of a wait run over, by 100 ms and more in a process
    /// it takes for a background one; a strict timer is left alone.
    private let alarm = DispatchSource.makeTimerSource(
        flags: .strict, queue: DispatchQueue(label: "CmdIME switch patience", qos: .userInteractive)
    )
    /// Bumped on every request; a switch whose number is no longer the last abandons its pending start
    /// and confirmation retries.
    private var last = 0
    /// How far the main thread has got: the newest switch it has taken up, and the newest it is done with.
    private var takenUp = 0
    private var done = 0
    /// The newest switch a key has waited for in vain.
    private var givenUpOn = 0
    /// Set while the last switch is neither confirmed nor abandoned.
    private var deadline: Date?
    private var lastAskedAt: TimeInterval?

    /// Seconds of system uptime.
    private let now: () -> TimeInterval
    /// Waits for something to change, for so many seconds at most.
    private let pause: (NSCondition, TimeInterval) -> Void

    init(
        patience: TimeInterval = 0.015, patienceWhileSelecting: TimeInterval = 0.05,
        now: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
        pause: @escaping (NSCondition, TimeInterval) -> Void = { $0.wait(until: Date(timeIntervalSinceNow: $1)) }
    ) {
        self.patience = patience
        self.patienceWhileSelecting = patienceWhileSelecting
        self.now = now
        self.pause = pause
        alarm.setEventHandler { [weak self] in
            self?.locked { self?.condition.broadcast() }
        }
        alarm.activate()
    }

    deinit {
        alarm.cancel()
    }

    private func locked<Result>(_ body: () -> Result) -> Result {
        condition.lock()
        defer { condition.unlock() }
        return body()
    }

    func add(askedAt: TimeInterval?) -> Int {
        locked {
            last += 1
            deadline = Date(timeIntervalSinceNow: Self.pendingBudget)
            lastAskedAt = askedAt
            return last
        }
    }

    func retire() {
        locked {
            last += 1
            deadline = nil
            // The main thread hears nothing of this number.
            takenUp = last
            done = last
            condition.broadcast()
        }
    }

    func isCurrent(_ number: Int) -> Bool {
        locked { number == last }
    }

    func mainThread(isAt number: Int) {
        locked {
            takenUp = max(takenUp, number)
            condition.broadcast()
        }
    }

    func mainThread(isPast number: Int) {
        locked {
            done = max(done, number)
            condition.broadcast()
        }
    }

    /// A superseded switch leaves the deadline to its successor.
    func end(_ number: Int) {
        locked {
            if number == last { deadline = nil }
        }
    }

    var isPending: Bool {
        locked { (deadline?.timeIntervalSinceNow ?? 0) > 0 }
    }

    var isAutomatic: Bool {
        locked { lastAskedAt == nil }
    }

    var askedAt: TimeInterval? {
        locked { lastAskedAt }
    }

    /// Returns once the main thread is done with every switch asked for so far. A busy one is not waited
    /// for: not longer than the patience above, and only by the first key after a switch.
    func waitForMainThread() {
        locked {
            let awaited = last
            guard done < awaited, givenUpOn < awaited else { return }
            let begunAt = now()
            while done < awaited {
                let isSelecting = takenUp >= awaited
                let left = begunAt + (isSelecting ? patienceWhileSelecting : patience) - now()
                guard left > 0 else {
                    givenUpOn = awaited
                    return
                }
                alarm.schedule(deadline: .now() + left, leeway: .nanoseconds(0))
                // The timeout is for an alarm that comes late or not at all.
                pause(condition, left)
            }
        }
    }
}
#endif
