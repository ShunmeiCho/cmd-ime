#if os(macOS)
import CoreGraphics
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// Stands in for the system's taps: no permission is needed, and keys come only from the test.
final class FakeTaps: @unchecked Sendable {
    private let lock = NSLock()
    private var made: [FakeTap] = []
    /// Where the test says that keys may have gone by unseen.
    let notices = NotificationCenter()
    static let woke = Notification.Name("woke")

    var all: [FakeTap] { lock.withLock { made } }
    var keys: FakeTap { all.last { !$0.isListenOnly }! }
    var pointer: FakeTap { all.last { $0.isListenOnly }! }

    var access: EventTapAccess {
        EventTapAccess(
            isPermitted: { true },
            isCapsLockOn: { false },
            makeTap: { events, isListenOnly, handler in
                let tap = FakeTap(events: events, isListenOnly: isListenOnly, handler: handler)
                self.lock.withLock { self.made.append(tap) }
                return tap
            },
            gapSignals: { [(self.notices, Self.woke)] }
        )
    }
}

final class FakeTap: EventTap, @unchecked Sendable {
    let events: [CGEventType]
    let isListenOnly: Bool
    private let handler: EventTapAccess.Handler
    private let lock = NSLock()
    private var state = (runLoop: CFRunLoop?.none, isOn: true, isRemoved: false)

    init(events: [CGEventType], isListenOnly: Bool, handler: @escaping EventTapAccess.Handler) {
        self.events = events
        self.isListenOnly = isListenOnly
        self.handler = handler
    }

    var runLoop: CFRunLoop? { lock.withLock { state.runLoop } }
    var isOn: Bool { lock.withLock { state.isOn } }
    var isRemoved: Bool { lock.withLock { state.isRemoved } }

    func add(to runLoop: CFRunLoop) { lock.withLock { state.runLoop = runLoop } }
    func enable(_ isOn: Bool) { lock.withLock { state.isOn = isOn } }
    func remove() { lock.withLock { state.isRemoved = true } }

    /// What became of an event: known once the handler has returned.
    final class Reply: @unchecked Sendable {
        private let isIn = DispatchSemaphore(value: 0)
        private var passed = false

        func came(_ passed: Bool) {
            self.passed = passed
            isIn.signal()
        }

        /// Whether the event was let through, nil when nothing came back in time.
        func wait(_ seconds: TimeInterval = 5) -> Bool? {
            isIn.wait(timeout: .now() + seconds) == .success ? passed : nil
        }
    }

    /// Hands an event to the handler as the system does: on the tap's run loop, after those sent before.
    @discardableResult
    func send(_ type: CGEventType, _ event: CGEvent) -> Reply {
        let reply = Reply()
        nonisolated(unsafe) let event = event
        let handler = handler
        let runLoop = runLoop!
        CFRunLoopPerformBlock(runLoop, CFRunLoopMode.commonModes.rawValue) {
            reply.came(handler(type, event) != nil)
        }
        CFRunLoopWakeUp(runLoop)
        return reply
    }

    @discardableResult
    func press(_ keyCode: Int, flags: CGEventFlags = []) -> Reply {
        send(.keyDown, Self.key(keyCode, flags))
    }

    @discardableResult
    func modifier(_ keyCode: Int, flags: CGEventFlags = []) -> Reply {
        send(.flagsChanged, Self.key(keyCode, flags))
    }

    func tapLeftCommand() {
        modifier(55, flags: .maskCommand)
        modifier(55)
    }

    private static func key(_ keyCode: Int, _ flags: CGEventFlags) -> CGEvent {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(keyCode), keyDown: true)!
        event.flags = flags
        return event
    }
}

/// Selecting only remembers the source. Safe from any thread.
final class RememberingSources: InputSourceService, @unchecked Sendable {
    static let abc = InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true)
    static let kana = InputSourceInfo(id: "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", localizedName: "Hiragana", languages: ["ja"], isSelectCapable: true)
    static let pinyin = InputSourceInfo(id: "com.apple.inputmethod.SCIM.ITABC", localizedName: "Pinyin - Simplified", languages: ["zh-Hans"], isSelectCapable: true)

    private let lock = NSLock()
    private let sources: [InputSourceInfo]
    private var selected: [String] = []

    init(_ sources: [InputSourceInfo] = [abc, kana, pinyin]) {
        self.sources = sources
    }

    var selectedIDs: [String] { lock.withLock { selected } }

    func listInputSources() throws -> [InputSourceInfo] { sources }
    /// The system can select a source that this process does not list, and says so.
    func currentInputSource() throws -> InputSourceInfo? {
        selectedIDs.last.map { id in
            sources.first { $0.id == id } ?? InputSourceInfo(id: id, localizedName: id, languages: [], isSelectCapable: true)
        }
    }

    func selectInputSource(id: String) throws { lock.withLock { selected.append(id) } }
}

/// The listener as the app runs it, on a thread of its own, with the system's taps stood in for. The
/// main thread is busy in these tests unless they run its loop.
final class ListenerThreadTests: XCTestCase {
    private let taps = FakeTaps()
    private let sources = RememberingSources()
    private var listener: EventTapMonitor!

    override func tearDown() {
        listener?.stop()
        listener = nil
    }

    /// Left Command switches to English, Right Command to Chinese, Option+J to Japanese.
    private func startListener(_ config: SwitcherConfig = .default, onLoop loop: TapLoop = TapLoop(threadName: "listener test")) throws {
        let switcher = InputSourceSwitcher(config: config, inputSources: sources, postKana: nil)
        listener = EventTapMonitor(switcher: switcher, access: taps.access, loop: loop)
        listener.post = { _ in }
        try listener.start()
    }

    private func withDoubleTap() throws -> SwitcherConfig {
        var config = SwitcherConfig.default
        config.bindings.append(KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.japanese)))
        return config
    }

    /// Runs the main thread's work until `isDone`, for at most five seconds.
    private func runMainLoop(until isDone: () -> Bool) {
        let end = Date(timeIntervalSinceNow: 5)
        while !isDone(), Date() < end {
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.005))
        }
    }

    func testStartPutsTheTapsOnTheListenersOwnRunLoopAndNotOnTheMainOne() throws {
        try startListener()

        XCTAssertTrue(taps.keys.runLoop === listener.runLoop)
        XCTAssertTrue(taps.pointer.runLoop === listener.runLoop)
        XCTAssertFalse(listener.runLoop === CFRunLoopGetMain())
    }

    func testKeysAreHandledWhileTheMainThreadIsBusy() throws {
        try startListener()

        XCTAssertEqual(taps.keys.press(0).wait(), true, "a letter goes on to the app")
        XCTAssertEqual(taps.keys.press(38, flags: .maskAlternate).wait(), false, "a trigger is kept from it")
    }

    func testLettersAfterATriggerAreNotHeldBackByABusyMainThread() throws {
        try startListener()
        taps.keys.tapLeftCommand()

        XCTAssertEqual((0 ..< 3).map { _ in taps.keys.press(0).wait() }, [true, true, true])
        XCTAssertEqual(sources.selectedIDs, [], "the switch comes when the main thread gets to it")
        runMainLoop { !sources.selectedIDs.isEmpty }
        XCTAssertEqual(sources.selectedIDs, [RememberingSources.abc.id])
    }

    func testAStoppedListenerLeavesKeysAloneAndStartsAgain() throws {
        try startListener()
        let first = taps.keys
        taps.keys.modifier(55, flags: .maskCommand)
        listener.stop()
        XCTAssertTrue(taps.all.allSatisfy(\.isRemoved))

        try listener.start()
        XCTAssertFalse(taps.keys === first)
        XCTAssertFalse(taps.keys.isRemoved)
        XCTAssertEqual(taps.keys.modifier(55).wait(), true, "the release of a Command pressed before the stop is no tap")
        XCTAssertEqual(taps.keys.press(38, flags: .maskAlternate).wait(), false)
        runMainLoop { !sources.selectedIDs.isEmpty }
        XCTAssertEqual(sources.selectedIDs, [RememberingSources.kana.id])
    }

    func testASwitchOnItsWayEndsWithTheListener() throws {
        try startListener()
        taps.keys.tapLeftCommand()
        XCTAssertEqual(taps.keys.press(0).wait(), true)

        listener.stop()
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))

        XCTAssertEqual(sources.selectedIDs, [])
    }

    // MARK: - Clicks and scrolls (E4)

    func testClicksAreWatchedOnlyWhileOneWouldCancelSomething() throws {
        try startListener(withDoubleTap())
        XCTAssertFalse(taps.pointer.isOn, "nothing waits")

        XCTAssertEqual(taps.keys.modifier(55, flags: .maskCommand).wait(), true)
        XCTAssertTrue(taps.pointer.isOn, "a click now makes this Command-click, not a tap")
        XCTAssertEqual(taps.keys.press(8, flags: .maskCommand).wait(), true)
        XCTAssertFalse(taps.pointer.isOn, "Command+C is no tap any more")
        XCTAssertEqual(taps.keys.modifier(55).wait(), true)

        taps.keys.modifier(55, flags: .maskCommand)
        XCTAssertEqual(taps.keys.modifier(55).wait(), true)
        XCTAssertTrue(taps.pointer.isOn, "the tap waits for a second one")
        runMainLoop { !taps.pointer.isOn }
        XCTAssertFalse(taps.pointer.isOn, "the wait is over")
        runMainLoop { !sources.selectedIDs.isEmpty }
        XCTAssertEqual(sources.selectedIDs, [RememberingSources.abc.id])
    }

    func testAClickCancelsATapThoughTheMainThreadIsBusy() throws {
        try startListener()
        XCTAssertEqual(taps.keys.modifier(55, flags: .maskCommand).wait(), true)
        XCTAssertTrue(taps.pointer.isOn)

        let click = CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: .zero, mouseButton: .left)!
        XCTAssertEqual(taps.pointer.send(.leftMouseDown, click).wait(), true)
        XCTAssertFalse(taps.pointer.isOn)
        XCTAssertEqual(taps.keys.modifier(55).wait(), true)
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))

        XCTAssertEqual(sources.selectedIDs, [])
    }

    func testClicksAreWatchedWhileASpaceIsToCome() throws {
        var config = SwitcherConfig.default
        config.autoSpaceBetweenChineseAndEnglish = true
        try sources.selectInputSource(id: RememberingSources.pinyin.id)
        try startListener(config)
        listener.characterBeforeCaret = { "中" }
        taps.keys.tapLeftCommand()
        runMainLoop { taps.pointer.isOn && sources.selectedIDs.count == 2 }
        XCTAssertTrue(taps.pointer.isOn)

        listener.cancelAutoSpace()

        XCTAssertFalse(taps.pointer.isOn)
    }

    // MARK: - Keys that went by unseen (B1)

    /// The release of a Command that went by unseen must not turn the next one into a tap, nor the next
    /// press into a release.
    func testAGestureDoesNotCrossAGap() throws {
        let gaps: [(String, (FakeTaps) -> Void)] = [
            ("turned off", { taps in
                taps.keys.enable(false)
                _ = taps.keys.send(.tapDisabledByTimeout, CGEvent(source: nil)!).wait()
            }),
            ("woke or unlocked", { $0.notices.post(name: FakeTaps.woke, object: nil) }),
        ]
        for (name, gap) in gaps {
            try startListener()
            let selectedBefore = sources.selectedIDs.count
            XCTAssertEqual(taps.keys.modifier(55, flags: .maskCommand).wait(), true)

            gap(taps)
            XCTAssertTrue(taps.keys.isOn, name)
            XCTAssertEqual(taps.keys.modifier(55).wait(), true)
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
            XCTAssertEqual(sources.selectedIDs.count, selectedBefore, name)

            taps.keys.tapLeftCommand()
            runMainLoop { sources.selectedIDs.count > selectedBefore }
            XCTAssertEqual(sources.selectedIDs.last, RememberingSources.abc.id, "\(name): the next tap counts")
            listener.stop()
        }
    }

    func testTheSystemTellsOfWakingAndUnlocking() {
        let signals = EventTapAccess.system.gapSignals()

        XCTAssertEqual(signals.map(\.name), [NSWorkspace.didWakeNotification, Notification.Name("com.apple.screenIsUnlocked")])
        XCTAssertTrue(signals[0].center === NSWorkspace.shared.notificationCenter)
        XCTAssertTrue(signals[1].center === DistributedNotificationCenter.default())
    }

    // MARK: - The event's own time (T1)

    private func stamped(_ seconds: TimeInterval, flags: CGEventFlags = []) -> CGEvent {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: 55, keyDown: true)!
        event.flags = flags
        event.timestamp = CGEventTimestamp(seconds * 1e9)
        return event
    }

    /// Both events were held up in the queue, so they arrive together or far apart for no reason of the user's.
    func testHowLongAModifierWasHeldIsReadFromTheEvents() throws {
        for (heldFor, arrivesAfter, expected) in [(0.9, 0.01, [String]()), (0.1, 0.95, [RememberingSources.abc.id])] {
            let sources = RememberingSources()
            let switcher = InputSourceSwitcher(config: .default, inputSources: sources, postKana: nil)
            var clock: TimeInterval = 5_000
            let listener = EventTapMonitor(switcher: switcher, access: taps.access, loop: TapLoop(CFRunLoopGetMain()), now: { clock })

            _ = listener.handle(.flagsChanged, stamped(4_999, flags: .maskCommand))
            clock += arrivesAfter
            _ = listener.handle(.flagsChanged, stamped(4_999 + heldFor))
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))

            XCTAssertEqual(sources.selectedIDs, expected, "held for \(heldFor)")
        }
    }

    func testAStampIsReadInNanosecondsOrTicksAndIgnoredWhenItFitsNeither() {
        var base = mach_timebase_info_data_t()
        mach_timebase_info(&base)
        let ticksPerSecond = 1e9 * Double(base.denom) / Double(base.numer)

        XCTAssertEqual(EventTapMonitor.uptime(ofStamp: 4_999_500_000_000, arrivedAt: 5_000), 4_999.5, accuracy: 1e-6)
        XCTAssertEqual(EventTapMonitor.uptime(ofStamp: CGEventTimestamp(4_999.5 * ticksPerSecond), arrivedAt: 5_000), 4_999.5, accuracy: 1e-6)
        for stamp in [0, 4_900_000_000_000, 5_001_000_000_000] as [CGEventTimestamp] {
            XCTAssertEqual(EventTapMonitor.uptime(ofStamp: stamp, arrivedAt: 5_000), 5_000)
        }
    }

    /// Whichever unit macOS stamps its events in, one made just now reads as just now.
    func testAnEventOfTheSystemsReadsAsJustNow() {
        let event = CGEvent(keyboardEventSource: CGEventSource(stateID: .hidSystemState), virtualKey: 0, keyDown: true)!
        event.timestamp = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        let now = ProcessInfo.processInfo.systemUptime

        XCTAssertEqual(EventTapMonitor.uptime(ofStamp: event.timestamp, arrivedAt: now), now, accuracy: 0.05)
    }
}

/// A key waits for a switch that is being made, and not for a main thread that is busy elsewhere.
final class SwitchQueueTests: XCTestCase {
    /// How long a key on another thread waits, and whether the main thread was done with the switch then.
    private func wait(for queue: SwitchQueue, isDone: @escaping @Sendable () -> Bool = { false }) -> (seconds: TimeInterval, wasDone: Bool) {
        let result = Recorded<(TimeInterval, Bool)>()
        let ended = DispatchSemaphore(value: 0)
        Thread {
            let begun = ProcessInfo.processInfo.systemUptime
            queue.waitForMainThread()
            result.values = [(ProcessInfo.processInfo.systemUptime - begun, isDone())]
            ended.signal()
        }.start()
        ended.wait()
        return result.values[0]
    }

    func testNothingAskedForIsNotWaitedFor() {
        let queue = SwitchQueue(patience: 5, patienceWhileSelecting: 5)
        XCTAssertLessThan(wait(for: queue).seconds, 1)

        let number = queue.add(askedAt: 1)
        queue.mainThread(isAt: number)
        queue.mainThread(isPast: number)
        XCTAssertLessThan(wait(for: queue).seconds, 1)
    }

    func testAKeyWaitsUntilTheSourceIsSelected() {
        let queue = SwitchQueue(patience: 5, patienceWhileSelecting: 5)
        let number = queue.add(askedAt: 1)
        let isSelected = Recorded<Bool>()
        let lock = NSLock()
        DispatchQueue.global().asyncAfter(deadline: .now() + 0.02) {
            queue.mainThread(isAt: number)
            Thread.sleep(forTimeInterval: 0.02)
            lock.withLock { isSelected.values = [true] }
            queue.mainThread(isPast: number)
        }

        XCTAssertTrue(wait(for: queue) { lock.withLock { isSelected.values == [true] } }.wasDone)
    }

    func testABusyMainThreadIsWaitedForOnceAndBriefly() {
        let queue = SwitchQueue(patience: 0.1, patienceWhileSelecting: 60)
        _ = queue.add(askedAt: 1)

        XCTAssertGreaterThanOrEqual(wait(for: queue).seconds, 0.09)
        XCTAssertLessThan(wait(for: queue).seconds, 0.09, "the next letter does not wait for the same switch again")

        _ = queue.add(askedAt: 2)
        XCTAssertGreaterThanOrEqual(wait(for: queue).seconds, 0.09, "a new switch is worth a new wait")
    }

    func testASelectionThatHangsIsGivenUpToo() {
        let queue = SwitchQueue(patience: 0.01, patienceWhileSelecting: 0.1)
        queue.mainThread(isAt: queue.add(askedAt: 1))

        let waited = wait(for: queue).seconds
        XCTAssertGreaterThanOrEqual(waited, 0.09)
        XCTAssertLessThan(waited, 5)
    }

    func testARetiredSwitchIsNotWaitedFor() {
        let queue = SwitchQueue(patience: 5, patienceWhileSelecting: 5)
        _ = queue.add(askedAt: 1)
        queue.retire()

        XCTAssertLessThan(wait(for: queue).seconds, 1)
        XCTAssertFalse(queue.isPending)
    }
}
#endif
