#if os(macOS)
import AppKit
import CmdimeCore
import Foundation

/// The listener: hands every key to the core's arbiter and carries out what that says. It decides
/// nothing itself. Switches go to the `InputSourceSwitcher`.
///
/// Keys are handled on the listener's own thread, so that a busy main thread never holds one back.
/// Everything public is for the main thread, and so are the callbacks that do not say otherwise.
public final class EventTapMonitor: @unchecked Sendable {
    public var onMessage: ((String) -> Void)?
    /// A peek binding fired.
    public var onPeek: (() -> Void)?
    /// Caps Lock turned on (true) or off.
    public var onCapsLockChange: ((Bool) -> Void)?
    /// Auto space (issue #10): reads the one character before the caret. Called off the main thread and
    /// off the listener's. Nil (the CLI, tests that do not set it) leaves auto space off.
    public var characterBeforeCaret: (@Sendable () -> String?)?
    /// A trigger that switches was pressed, or may turn out to be one once its wait is over: the time
    /// (system uptime) `InputSourceSwitcher.pendingTriggerAt` will give for it. Called on the listener's
    /// thread while the key waits, so it must return at once. Set it before `start()`.
    public var onTriggerPress: (@Sendable (TimeInterval) -> Void)?

    static let keyEvents: [CGEventType] = [.keyDown, .keyUp, .flagsChanged]
    /// What cancels a tap: a click, or a scroll (Command-scroll zooms, and releasing Command afterwards
    /// must not switch).
    static let pointerEvents: [CGEventType] = [.leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel]

    let switcher: InputSourceSwitcher
    let arbiter = Arbiter()
    let pointer: PointerWatch
    private let access: EventTapAccess
    private let loop: TapLoop
    /// Where the taps are handled. A test adds a source of its own here.
    var runLoop: CFRunLoop { loop.runLoop }
    /// Seconds of system uptime, the clock of every time the arbiter sees.
    private let now: () -> TimeInterval
    /// Posts a key of ours. Set by a test that wants to see it.
    var post: (CGEvent) -> Void

    /// Written only while no key can come in.
    private var keys: (any EventTap)?
    private var gapNotices: [(center: NotificationCenter, token: any NSObjectProtocol)] = []
    private var isCapturing = false
    private var config: SwitcherConfig

    /// Held from a verdict until the switches it asks for are on their way, so that new settings or a
    /// recording never land between the two.
    private let turn = NSLock()
    private var bindings: [KeyBinding] = []
    private var posted: [PostedKey?] = []
    /// Why the arbiter did not take the last bindings.
    private var bindingsFault: CoreFault?
    private var alarm: TapLoop.Alarm?
    /// When the wait for a second tap is over.
    private var waitEndsAt: TimeInterval?
    /// Counts the stops. What a listener that has stopped since left for the main thread to do is dropped.
    private var run = 0
    /// Counts the recordings of a shortcut, over or not. A Peek made before one started is dropped.
    private var recordings = 0
    let caretReads = DispatchQueue(label: "CmdIME caret reads", qos: .userInitiated, attributes: .concurrent)

    #if DEBUG
    /// How long the tap that waits for a second one still has, nil when none waits.
    var remainingWaitForTesting: TimeInterval? {
        turn.withLock { waitEndsAt.map { $0 - now() } }
    }
    #endif

    public convenience init(switcher: InputSourceSwitcher) {
        self.init(switcher: switcher, access: .system)
    }

    init(
        switcher: InputSourceSwitcher,
        access: EventTapAccess,
        loop: TapLoop = TapLoop(threadName: "CmdIME listener"),
        now: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime }
    ) {
        self.switcher = switcher
        config = switcher.config
        self.access = access
        self.loop = loop
        self.now = now
        post = access.post
        pointer = PointerWatch(arbiter: arbiter, loop: loop, now: now)
        alarm = TapLoop.Alarm(on: loop) { [weak self] in self?.waitIsOver() }
        setBindings(config.bindings, startsEpoch: true)
        switcher.onRequest = { [arbiter, pointer] in
            // A switch on its way may already be changing the source: the last one's chance of a space
            // ends here, not when this one is confirmed.
            arbiter.cancelSpace()
            pointer.update()
        }
        switcher.onTriggerLanded = { [weak self] in self?.armSpace(from: $0, to: $1) }
        switcher.onConfigChange = { [weak self] in self?.adopt($0) }
    }

    deinit {
        removeTaps()
        loop.end()
    }

    // MARK: - Starting and stopping

    public var isRunning: Bool {
        keys != nil
    }

    public func start() throws {
        guard !isRunning else {
            return
        }
        guard access.isPermitted() else {
            throw EventTapError.missingPermissions
        }
        // The first ones come before anybody listens to `onMessage`, and without them no trigger does anything.
        if let bindingsFault { throw bindingsFault }
        switcher.listenerWillStart()
        arbiter.seedCapsLock(isOn: access.isCapsLockOn())
        let keys = access.makeTap(Self.keyEvents, false) { [weak self] type, event in
            guard let self else { return Unmanaged.passUnretained(event) }
            return self.handle(type, event)
        }
        let clicks = access.makeTap(Self.pointerEvents, true) { [weak self] type, event in
            self?.handlePointer(type, event)
            return Unmanaged.passUnretained(event)
        }
        guard let keys, let clicks else {
            keys?.remove()
            clicks?.remove()
            throw EventTapError.failedToCreateEventTap
        }
        loop.sync { [self] in
            self.keys = keys
            keys.add(to: runLoop)
            keys.enable(true)
            pointer.watch(with: clicks, on: runLoop)
        }
        observeGaps()
        switcher.listenerDidStart()
        onMessage?(CoreLocalization.text("Listener started."))
    }

    public func stop() {
        guard isRunning else {
            return
        }
        removeTaps()
        turn.withLock {
            run += 1
            arbiter.interrupted()
            waitEndsAt = nil
        }
        switcher.listenerDidStop()
    }

    /// No key is being handled when this returns, and none will be.
    private func removeTaps() {
        for notice in gapNotices {
            notice.center.removeObserver(notice.token)
        }
        gapNotices.removeAll()
        guard let keys else {
            return
        }
        // Never `self`: a listener let go while it runs is past being held when this comes from its deinit.
        loop.sync { [pointer] in
            keys.remove()
            pointer.stop()
        }
        self.keys = nil
        alarm?.set(in: nil)
    }

    private func observeGaps() {
        gapNotices = access.gapSignals().map { center, name in
            (center, center.addObserver(forName: name, object: nil, queue: nil) { [arbiter, pointer] _ in
                arbiter.interrupted()
                pointer.update()
            })
        }
    }

    // MARK: - Settings

    /// While the settings window records a shortcut, keys go through and nothing fires. Neither half of
    /// a gesture crosses the start or the end of a recording.
    public var isCapturingShortcut: Bool {
        get {
            precondition(Thread.isMainThread)
            return isCapturing
        }
        set {
            precondition(Thread.isMainThread)
            guard isCapturing != newValue else { return }
            isCapturing = newValue
            turn.withLock {
                arbiter.setCapturing(newValue)
                // Also retire what was queued just before the recorder opened.
                if newValue {
                    switcher.retireSwitches()
                    recordings += 1
                }
                waitEndsAt = nil
            }
            pointer.update()
        }
    }

    private func adopt(_ next: SwitcherConfig) {
        setBindings(next.bindings, startsEpoch: config.startsEpoch(with: next))
        config = next
        if !next.autoSpaceBetweenChineseAndEnglish {
            cancelAutoSpace()
        }
    }

    private func setBindings(_ next: [KeyBinding], startsEpoch: Bool) {
        let nextPosted = PostedKey.all(for: next)
        bindingsFault = turn.withLock {
            // The arbiter goes on with the old ones when it does not read these, and so does what goes with them.
            if let fault = arbiter.take(next, startsEpoch: startsEpoch) { return fault }
            bindings = next
            posted = nextPosted
            return nil
        }
        if let bindingsFault {
            onMessage?(bindingsFault.localizedDescription)
            return
        }
        pointer.update()
    }

    // MARK: - Keys

    /// On the listener's thread.
    func handle(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        switch type {
        case .keyDown: handleKey(.keyDown, event)
        case .keyUp: handleKey(.keyUp, event)
        case .flagsChanged: handleKey(.flagsChanged, event)
        case .tapDisabledByTimeout, .tapDisabledByUserInput:
            resume(event)
        default: Unmanaged.passUnretained(event)
        }
    }

    /// macOS turned the tap off, and keys went by unseen.
    private func resume(_ event: CGEvent) -> Unmanaged<CGEvent> {
        keys?.enable(true)
        arbiter.interrupted()
        pointer.update()
        return Unmanaged.passUnretained(event)
    }

    private func handleKey(_ kind: KeyEvent.Kind, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        let arrivedAt = now()
        let isOwn = Self.isOwnSyntheticEvent(event)
        let key = KeyEvent(
            kind: kind,
            keyCode: event.getIntegerValueField(.keyboardEventKeycode),
            flags: event.flags.rawValue,
            isRepeat: event.getIntegerValueField(.keyboardEventAutorepeat) != 0,
            isOwn: isOwn,
            typed: kind == .keyDown && arbiter.wantsText ? Self.character(of: event) : nil,
            happenedAt: Self.uptime(ofStamp: event.timestamp, arrivedAt: arrivedAt),
            arrivedAt: arrivedAt
        )
        switch carryOut({ arbiter.handle(key) }) {
        case .swallow:
            return nil
        case .spaceFirst:
            // The key again after the space, and the original swallowed: that keeps their order.
            guard let again = event.copy() else { break }
            postOwn(PostedKey(keyCode: Self.spaceKeyCode, flags: 0))
            again.setIntegerValueField(.eventSourceUserData, value: Self.syntheticEventMarker)
            post(again)
            return nil
        case .pass:
            if kind == .keyDown, !isOwn { switcher.waitForMainThread() }
        }
        return Unmanaged.passUnretained(event)
    }

    /// The timer for the second tap went off; with an injected clock it may not have moved.
    private func waitIsOver() {
        carryOut {
            guard let waitEndsAt else { return nil }
            return arbiter.waitOver(at: max(now(), waitEndsAt))
        }
    }

    /// Drops a tap that waits for a second one when it was made in a launcher panel that has closed
    /// since: seen last without the panel at `openedAfter`, and last with it at `closedAfter`.
    public func dropWaitingTap(madeSince openedAfter: TimeInterval, before closedAfter: TimeInterval) {
        carryOut { arbiter.dropWaitingTap(madeSince: openedAfter, before: closedAfter) }
    }

    @discardableResult
    private func carryOut(_ decide: () -> Verdict?) -> Verdict.Fate {
        var remaps: [PostedKey] = []
        var peeks = 0
        turn.lock()
        guard let verdict = decide() else {
            turn.unlock()
            return .pass
        }
        for fired in verdict.fired {
            let binding = bindings[fired.binding]
            switch binding.action.type {
            case .switchInputSource:
                guard let slot = binding.action.role else { continue }
                requestSwitch(to: .slot(slot), by: binding.trigger, fired)
            case .toggleSlots:
                guard let slots = binding.action.roles, slots.count == 2 else { continue }
                requestSwitch(to: .toggle(slots[0], slots[1]), by: binding.trigger, fired)
            case .sendKey:
                if let key = posted[fired.binding] { remaps.append(key) }
            case .showIndicator:
                peeks += 1
            case .disable:
                break
            }
        }
        if waitEndsAt != verdict.deadline {
            waitEndsAt = verdict.deadline
            alarm?.set(in: verdict.deadline.map { max(0, $0 - now()) })
        }
        let run = run, recordings = recordings
        turn.unlock()

        pointer.update()
        remaps.forEach(postOwn)
        for _ in 0 ..< peeks {
            // Like a switch, a Peek does not cross the start of a recording, be it over by now.
            onMain(in: run) { if $0.recordings == recordings { $0.onPeek?() } }
        }
        if let isOn = verdict.capsLock {
            onMain(in: run) { $0.onCapsLockChange?(isOn) }
        }
        if let pressedAt = verdict.pressedAt {
            onTriggerPress?(pressedAt)
        }
        return verdict.fate
    }

    private func requestSwitch(to target: InputSourceSwitcher.Target, by trigger: KeyTrigger, _ fired: Verdict.Fired) {
        switcher.requestSwitch(to: target, press: InputSourceSwitcher.Press(
            trigger: trigger,
            pressedAt: fired.pressedAt,
            provesTrigger: { [weak self] in
                guard let self, let epoch = fired.epoch else { return false }
                return !self.isCapturing && epoch == self.arbiter.epoch
            }
        ))
    }

    private func onMain(in run: Int, _ work: @escaping @Sendable (EventTapMonitor) -> Void) {
        DispatchQueue.main.async { [weak self] in
            guard let self, self.turn.withLock({ self.run == run }) else { return }
            work(self)
        }
    }

    // MARK: - Clicks and scrolls

    /// On the listener's thread.
    func handlePointer(_ type: CGEventType, _ event: CGEvent) {
        switch type {
        case .tapDisabledByTimeout, .tapDisabledByUserInput:
            // A click may have gone by unseen.
            carryOut { arbiter.pointerUsed(isClick: true) }
            pointer.renew()
        case .scrollWheel:
            guard Self.isScrolling(event) else { return }
            // A scroll does not move the caret, so auto space waits on.
            carryOut { arbiter.pointerUsed(isClick: false) }
        default:
            carryOut { arbiter.pointerUsed(isClick: true) }
        }
    }

    /// Scroll momentum keeps arriving after the fingers lift, and a touch that does not move posts
    /// events without a distance; only a scroll the user is making counts.
    static func isScrolling(_ event: CGEvent) -> Bool {
        guard event.getIntegerValueField(.scrollWheelEventMomentumPhase) == 0 else {
            return false
        }
        let distances: [CGEventField] = [
            .scrollWheelEventDeltaAxis1, .scrollWheelEventDeltaAxis2,
            .scrollWheelEventPointDeltaAxis1, .scrollWheelEventPointDeltaAxis2,
            .scrollWheelEventFixedPtDeltaAxis1, .scrollWheelEventFixedPtDeltaAxis2,
        ]
        return distances.contains { event.getDoubleValueField($0) != 0 }
    }

    // MARK: - Auto space

    /// An app switch or a focus change: the caret the read looked at is no longer where keys go.
    public func cancelAutoSpace() {
        arbiter.cancelSpace()
        pointer.update()
    }

    /// A trigger's switch was confirmed: read the character before the caret and keep only whether the
    /// next key needs a space. No key waits on the read.
    private func armSpace(from previous: InputSourceInfo?, to current: InputSourceInfo) {
        guard config.autoSpaceBetweenChineseAndEnglish, let characterBeforeCaret,
              let isIntoChinese = AutoSpace.crossing(from: previous, to: current) else {
            cancelAutoSpace()
            return
        }
        let generation = arbiter.armSpace(intoChinese: isIntoChinese)
        pointer.update()
        caretReads.async { [arbiter, pointer] in
            arbiter.read(beforeCaret: AutoSpace.classify(characterBeforeCaret()), generation: generation)
            pointer.update()
        }
    }

    // MARK: - Events

    /// Marks the keys CmdIME posts, so that its own tap lets them through untouched.
    static let syntheticEventMarker: Int64 = 0x436D_6449_4D45

    static func isOwnSyntheticEvent(_ event: CGEvent) -> Bool {
        event.getIntegerValueField(.eventSourceUserData) == syntheticEventMarker
    }

    private static let spaceKeyCode = 49

    public static func postKanaKeyEvent() {
        for event in ownEvents(for: PostedKey(keyCode: SwitchActivationPolicy.kanaKeyCode, flags: 0)) {
            event.post(tap: .cghidEventTap)
        }
    }

    private func postOwn(_ key: PostedKey) {
        Self.ownEvents(for: key).forEach(post)
    }

    private static func ownEvents(for key: PostedKey) -> [CGEvent] {
        [true, false].compactMap { isDown in
            let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(key.keyCode), keyDown: isDown)
            event?.flags = CGEventFlags(rawValue: key.flags)
            event?.setIntegerValueField(.eventSourceUserData, value: syntheticEventMarker)
            return event
        }
    }

    /// The one character the key types, nil when it types none or several.
    private static func character(of event: CGEvent) -> Unicode.Scalar? {
        var length = 0
        var units = [UniChar](repeating: 0, count: 4)
        event.keyboardGetUnicodeString(maxStringLength: units.count, actualStringLength: &length, unicodeString: &units)
        let scalars = String(decoding: units.prefix(length), as: UTF16.self).unicodeScalars
        return scalars.count == 1 ? scalars.first : nil
    }

    /// When the event happened, in seconds of system uptime. Stamps come in nanoseconds or in ticks of
    /// the system's clock, depending on who made the event; one that fits neither says nothing.
    static func uptime(ofStamp stamp: CGEventTimestamp, arrivedAt: TimeInterval) -> TimeInterval {
        let readings = [Double(stamp) / 1e9, Double(stamp) * secondsPerTick]
        return readings.first { (0 ... 10).contains(arrivedAt - $0) } ?? arrivedAt
    }

    private static let secondsPerTick: Double = {
        var base = mach_timebase_info_data_t()
        mach_timebase_info(&base)
        return Double(base.numer) / Double(base.denom) / 1e9
    }()
}

/// Watches clicks and scrolls only while one would cancel something: a tap that may still count, or a
/// space to come. Its tap is off the rest of the time and costs nothing. Safe from any thread.
final class PointerWatch: @unchecked Sendable {
    private let arbiter: Arbiter
    private let now: () -> TimeInterval
    private let lock = NSLock()
    private var tap: (any EventTap)?
    /// Until when the tap is on; nil while it is off.
    private var until: TimeInterval?
    /// A key that is held too long is no tap any more, and no event says when.
    private var alarm: TapLoop.Alarm?

    init(arbiter: Arbiter, loop: TapLoop, now: @escaping () -> TimeInterval) {
        self.arbiter = arbiter
        self.now = now
        alarm = TapLoop.Alarm(on: loop) { [weak self] in self?.update(isDue: true) }
    }

    /// The arbiter's state may have changed.
    func update() {
        update(isDue: false)
    }

    private func update(isDue: Bool) {
        lock.withLock {
            guard let tap else { return }
            let time = now()
            let next = arbiter.watchesPointer(from: time)
            // An alarm that came early has to go off again.
            guard next != until || isDue else { return }
            if (next == nil) != (until == nil) { tap.enable(next != nil) }
            until = next
            alarm?.set(in: next.flatMap { $0.isFinite ? max(0, $0 - time) : nil })
        }
    }

    /// Call on the listener's thread, like `stop` and `renew`.
    func watch(with tap: any EventTap, on runLoop: CFRunLoop) {
        lock.withLock {
            self.tap = tap
            until = nil
            tap.enable(false)
            tap.add(to: runLoop)
        }
        update()
    }

    /// macOS turned the tap off by itself.
    func renew() {
        lock.withLock { tap?.enable(until != nil) }
    }

    func stop() {
        lock.withLock {
            tap?.remove()
            tap = nil
            until = nil
            alarm?.set(in: nil)
        }
    }
}
#endif
