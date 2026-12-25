// How long a key event waits before the listener's handler has returned it while the main thread is
// busy, and whether a switch is selected before the next letter is handled.
//
// Copy this file into Tests/KeyboardSwitcherCoreTests of the tree to measure and run
// `swift test --filter TapStall` there; take it out again afterwards. Only the adapter section below
// names the listener's API, so a new listener changes that section and nothing else.
//
// Nothing here creates an event tap, posts a key, calls start() or switches a real input source:
// every event is made up and the input source service is a fake. That start() puts the tap on the run
// loop the events are fed to here is what ListenerThreadTests checks.
//
// How it measures: the test adds its own CFRunLoopSource, in the common modes, to the run loop the
// listener puts its tap on. A sender thread queues an event under a lock and signals the source; the
// source's callback takes one event per call (a tap gets one message per callback, while signals
// coalesce), hands it to the handler and, when more are queued, signals again. An event's interval
// runs from the moment it was queued and signalled to the moment the handler returned, both read
// from CLOCK_UPTIME_RAW in nanoseconds on whichever thread is involved.

import CoreGraphics
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

#if os(macOS) && DEBUG

// MARK: - Adapter: the only section a new listener changes.

private enum TapStallAdapter {
    typealias Listener = EventTapMonitor

    /// start() adds the tap's run loop source to the same run loop as `listenerRunLoop` returns.
    /// Written from the start() source; the test prints the line it reads it from.
    static let startSameLoop = true
    /// Where start() is, relative to this file's directory once copied into the tests.
    static let startSourcePath = "../../Sources/KeyboardSwitcherCore/EventTapMonitor.swift"
    static let startSourceMarker = "CFRunLoopAddSource("

    /// The run loop the listener puts its tap on, and the mode it adds the tap's source in.
    static func listenerRunLoop(_ listener: Listener) -> CFRunLoop {
        CFRunLoopGetMain()
    }

    static let listenerRunLoopMode = CFRunLoopMode.commonModes

    /// Hands one event to the handler, the way the tap callback does (handleEvent dispatches by type).
    static func deliver(_ event: CGEvent, type: CGEventType, to listener: Listener) {
        switch type {
        case .flagsChanged:
            listener.handleFlagsChangedForTesting(event)
        case .keyDown:
            listener.handleKeyDownForTesting(event)
        case .keyUp:
            listener.handleKeyUpForTesting(event)
        default:
            preconditionFailure("the test makes keyboard events only")
        }
    }

    /// A listener as the app builds one, never started. Bindings the events rely on: a single tap of
    /// left-command selects ABC, a single tap of right-command and option+j select Pinyin. No double
    /// taps (a single tap would wait for a second), no sendKey, no source with a Kana prelude.
    static func makeListener(
        onSelect: @escaping (String) -> Void,
        onSwitchDone: @escaping () -> Void
    ) -> Listener {
        let english = InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true)
        let chinese = InputSourceInfo(id: "com.apple.inputmethod.SCIM.ITABC", localizedName: "Pinyin - Simplified", languages: ["zh-Hans"], isSelectCapable: true)
        let config = SwitcherConfig(
            bindings: [
                KeyBinding(trigger: KeyTrigger(kind: .oneShotModifier, keyCode: 55, keyName: "left-command"), action: .switchInputSource(.english)),
                KeyBinding(trigger: KeyTrigger(kind: .oneShotModifier, keyCode: 54, keyName: "right-command"), action: .switchInputSource(.chinese)),
                KeyBinding(trigger: KeyTrigger(kind: .keyPress, keyCode: 38, keyName: "j", modifiers: [.option]), action: .switchInputSource(.chinese)),
            ],
            inputSources: [
                InputRole.english.rawValue: RoleInputSourcePreference(preferredIDs: [english.id], languagePrefixes: ["en"], nameContains: ["ABC"]),
                InputRole.chinese.rawValue: RoleInputSourcePreference(preferredIDs: [chinese.id], languagePrefixes: ["zh"], nameContains: ["Pinyin"]),
            ]
        )
        let listener = Listener(config: config, inputSources: FakeSources(sources: [english, chinese], onSelect: onSelect))
        listener.onSwitch = { _, _ in onSwitchDone() }
        return listener
    }

    /// Never calls TIS: selecting only remembers the id, which the next read reports.
    private final class FakeSources: InputSourceService, @unchecked Sendable {
        private let lock = NSLock()
        private let sources: [InputSourceInfo]
        private let onSelect: (String) -> Void
        private var selectedID: String?

        init(sources: [InputSourceInfo], onSelect: @escaping (String) -> Void) {
            self.sources = sources
            self.onSelect = onSelect
        }

        func listInputSources() throws -> [InputSourceInfo] {
            sources
        }

        func currentInputSource() throws -> InputSourceInfo? {
            lock.lock()
            defer { lock.unlock() }
            return sources.first { $0.id == selectedID }
        }

        func selectInputSource(id: String) throws {
            onSelect(id)
            lock.lock()
            selectedID = id
            lock.unlock()
        }
    }
}

// MARK: - Plan

private enum TapStallPlan {
    static let stallCount = 20
    static let stallMs: UInt64 = 300
    static let eventsPerStall = 10
    /// The k-th event of a stall is signalled firstSendMs + k * sendIntervalMs after the stall began,
    /// so the last one goes at 190 ms, before the 300 ms stall ends.
    static let firstSendMs: UInt64 = 10
    static let sendIntervalMs: UInt64 = 20
    static let orderCount = 200
    static let orderGapMs: UInt64 = 5
    static let waitSeconds: Double = 10
    static let runSeconds: Double = 300

    /// One stall's events in order: left-command pressed and released (the release switches), a,
    /// option+j (the press switches), then s and d.
    static let stallKeys: [TapStallKey] = [
        TapStallKey(type: .flagsChanged, keyCode: 55, flags: CGEventFlags(rawValue: CGEventFlags.maskCommand.rawValue | 0x8), switches: false),
        TapStallKey(type: .flagsChanged, keyCode: 55, flags: [], switches: true),
        TapStallKey(type: .keyDown, keyCode: 0, flags: [], switches: false),
        TapStallKey(type: .keyUp, keyCode: 0, flags: [], switches: false),
        TapStallKey(type: .keyDown, keyCode: 38, flags: CGEventFlags(rawValue: CGEventFlags.maskAlternate.rawValue | 0x20), switches: true),
        TapStallKey(type: .keyUp, keyCode: 38, flags: CGEventFlags(rawValue: CGEventFlags.maskAlternate.rawValue | 0x20), switches: false),
        TapStallKey(type: .keyDown, keyCode: 1, flags: [], switches: false),
        TapStallKey(type: .keyUp, keyCode: 1, flags: [], switches: false),
        TapStallKey(type: .keyDown, keyCode: 2, flags: [], switches: false),
        TapStallKey(type: .keyUp, keyCode: 2, flags: [], switches: false),
    ]

    /// Order sample i: press and release a trigger (left-command on even i, right-command on odd i,
    /// so every sample really changes the source), then the letter a.
    static func orderKeys(_ sample: Int) -> [TapStallKey] {
        let (keyCode, deviceBit): (Int, UInt64) = sample % 2 == 0 ? (55, 0x8) : (54, 0x10)
        return [
            TapStallKey(type: .flagsChanged, keyCode: keyCode, flags: CGEventFlags(rawValue: CGEventFlags.maskCommand.rawValue | deviceBit), switches: false),
            TapStallKey(type: .flagsChanged, keyCode: keyCode, flags: [], switches: true),
            TapStallKey(type: .keyDown, keyCode: 0, flags: [], switches: false),
        ]
    }
}

private struct TapStallKey: Sendable {
    let type: CGEventType
    let keyCode: Int
    let flags: CGEventFlags
    let switches: Bool

    func makeEvent() -> CGEvent {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(keyCode), keyDown: type != .keyUp)!
        event.type = type
        event.flags = flags
        return event
    }
}

// MARK: - Clock and waiting

private func tapStallNow() -> UInt64 {
    clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
}

private func tapStallNs(ms: UInt64) -> UInt64 {
    ms * 1_000_000
}

/// Spins until `deadline`. A sleep wakes late by up to tens of milliseconds in a test process
/// (timer slack), which would move sends and stretch stalls; spinning keeps both on plan.
private func tapStallSpin(until deadline: UInt64) {
    while tapStallNow() < deadline {}
}

private final class TapStallCounter: @unchecked Sendable {
    private let condition = NSCondition()
    private var count = 0

    var value: Int {
        condition.lock()
        defer { condition.unlock() }
        return count
    }

    func increment() {
        condition.lock()
        count += 1
        condition.broadcast()
        condition.unlock()
    }

    func wait(atLeast target: Int, seconds: Double) -> Bool {
        let deadline = Date(timeIntervalSinceNow: seconds)
        condition.lock()
        defer { condition.unlock() }
        while count < target {
            if !condition.wait(until: deadline) {
                return count >= target
            }
        }
        return true
    }
}

// MARK: - Feed: the test's own run loop source on the listener's run loop

private final class TapStallFeed: @unchecked Sendable {
    struct Handled {
        let signalNs: UInt64
        let returnNs: UInt64
    }

    let handledCount = TapStallCounter()
    private let lock = NSLock()
    private let runLoop: CFRunLoop
    private let deliver: (Int) -> Void
    private var waiting: [(index: Int, signalNs: UInt64)] = []
    private var head = 0
    private var handled: [Int: Handled] = [:]
    private var source: CFRunLoopSource?

    init(runLoop: CFRunLoop, deliver: @escaping (Int) -> Void) {
        self.runLoop = runLoop
        self.deliver = deliver
        var context = CFRunLoopSourceContext()
        context.info = Unmanaged.passUnretained(self).toOpaque()
        context.perform = { info in
            guard let info else { return }
            Unmanaged<TapStallFeed>.fromOpaque(info).takeUnretainedValue().handleOne()
        }
        source = CFRunLoopSourceCreate(kCFAllocatorDefault, 0, &context)
        CFRunLoopAddSource(runLoop, source, TapStallAdapter.listenerRunLoopMode)
    }

    /// Any thread. The event's interval starts now, as it is queued and the source signalled.
    @discardableResult
    func post(_ index: Int) -> UInt64 {
        lock.lock()
        let signalNs = tapStallNow()
        waiting.append((index, signalNs))
        lock.unlock()
        signal()
        return signalNs
    }

    func result(_ index: Int) -> Handled? {
        lock.lock()
        defer { lock.unlock() }
        return handled[index]
    }

    func invalidate() {
        if let source {
            CFRunLoopSourceInvalidate(source)
        }
    }

    private func signal() {
        guard let source else { return }
        CFRunLoopSourceSignal(source)
        CFRunLoopWakeUp(runLoop)
    }

    /// On the listener's run loop: one event per callback; signals again while more are queued.
    private func handleOne() {
        lock.lock()
        guard head < waiting.count else {
            lock.unlock()
            return
        }
        let next = waiting[head]
        head += 1
        lock.unlock()

        deliver(next.index)
        let returnNs = tapStallNow()

        lock.lock()
        handled[next.index] = Handled(signalNs: next.signalNs, returnNs: returnNs)
        let more = head < waiting.count
        lock.unlock()
        handledCount.increment()
        if more {
            signal()
        }
    }
}

// MARK: - Run

private final class TapStallRun: @unchecked Sendable {
    struct StallEvent {
        let switches: Bool
        let ms: Double
        let signalNs: UInt64
        /// When it was signalled, counted from the stall's start.
        let sentMs: Double
    }

    struct Stall {
        let startNs: UInt64
        let endNs: UInt64
        let events: [StallEvent]
    }

    struct OrderSample {
        let selectCallMs: Double
        let letterReturnMs: Double
        let actualGapMs: Double
        let selectOnMain: Bool
    }

    let finished = TapStallCounter()
    private let lock = NSLock()
    private var listener: TapStallAdapter.Listener!
    private var feed: TapStallFeed!
    private var events: [(event: CGEvent, key: TapStallKey)] = []
    private let switchesDone = TapStallCounter()
    private var selectCalls: [(ns: UInt64, onMain: Bool)] = []
    private var stalls: [Stall] = []
    private var order: [OrderSample] = []
    private var failures: [String] = []
    /// Select calls each event of one stall's pattern causes when sent alone, before the stalls.
    private var labelSelects: [Int] = []

    private static let orderBase = TapStallPlan.stallCount * TapStallPlan.eventsPerStall
    private static let labelBase = orderBase + TapStallPlan.orderCount * 3

    init() {
        for _ in 0 ..< TapStallPlan.stallCount {
            for key in TapStallPlan.stallKeys {
                events.append((key.makeEvent(), key))
            }
        }
        for sample in 0 ..< TapStallPlan.orderCount {
            for key in TapStallPlan.orderKeys(sample) {
                events.append((key.makeEvent(), key))
            }
        }
        for key in TapStallPlan.stallKeys {
            events.append((key.makeEvent(), key))
        }
        listener = TapStallAdapter.makeListener(
            onSelect: { [unowned self] _ in
                let call = (tapStallNow(), Thread.isMainThread)
                self.lock.lock()
                self.selectCalls.append(call)
                self.lock.unlock()
            },
            onSwitchDone: { [unowned self] in self.switchesDone.increment() }
        )
        feed = TapStallFeed(runLoop: TapStallAdapter.listenerRunLoop(listener)) { [unowned self] index in
            let item = self.events[index]
            TapStallAdapter.deliver(item.event, type: item.key.type, to: self.listener)
        }
    }

    var results: (stalls: [Stall], order: [OrderSample], failures: [String], labelSelects: [Int]) {
        lock.lock()
        defer { lock.unlock() }
        return (stalls, order, failures, labelSelects)
    }

    func close() {
        feed.invalidate()
    }

    /// On the sender thread.
    func drive() {
        defer { finished.increment() }
        guard checkLabels() else { return }
        for stall in 0 ..< TapStallPlan.stallCount {
            guard runStall(stall) else { return }
        }
        for sample in 0 ..< TapStallPlan.orderCount {
            guard runOrderSample(sample) else { return }
        }
    }

    private func fail(_ message: String) -> Bool {
        lock.lock()
        failures.append(message)
        lock.unlock()
        return false
    }

    /// Waits until everything queued on the main queue before now has run.
    private func drainMainQueue() -> Bool {
        let drained = TapStallCounter()
        DispatchQueue.main.async { drained.increment() }
        return drained.wait(atLeast: 1, seconds: TapStallPlan.waitSeconds)
    }

    /// Not timed: sends one stall's pattern an event at a time and counts the select calls each one
    /// causes, so the record's switch labels are what the listener did, not only what the plan says.
    private func checkLabels() -> Bool {
        var counts: [Int] = []
        for k in 0 ..< TapStallPlan.eventsPerStall {
            lock.lock()
            let before = selectCalls.count
            lock.unlock()
            let handledBefore = feed.handledCount.value
            feed.post(Self.labelBase + k)
            guard feed.handledCount.wait(atLeast: handledBefore + 1, seconds: TapStallPlan.waitSeconds), drainMainQueue() else {
                return fail("label check: event \(k) not handled")
            }
            lock.lock()
            counts.append(selectCalls.count - before)
            lock.unlock()
        }
        lock.lock()
        labelSelects = counts
        lock.unlock()
        return true
    }

    private func runStall(_ stall: Int) -> Bool {
        let times = TapStallStallTimes()
        // The stall is a block on the main queue; it says so as it begins, and only then are events sent.
        DispatchQueue.main.async {
            let startNs = tapStallNow()
            times.began(at: startNs)
            tapStallSpin(until: startNs + tapStallNs(ms: TapStallPlan.stallMs))
            times.ended(at: tapStallNow())
        }
        guard let startNs = times.waitForStart(seconds: TapStallPlan.waitSeconds) else {
            return fail("stall \(stall) never began")
        }
        let first = stall * TapStallPlan.eventsPerStall
        let handledBefore = feed.handledCount.value
        for k in 0 ..< TapStallPlan.eventsPerStall {
            tapStallSpin(until: startNs + tapStallNs(ms: TapStallPlan.firstSendMs + UInt64(k) * TapStallPlan.sendIntervalMs))
            feed.post(first + k)
        }
        guard feed.handledCount.wait(atLeast: handledBefore + TapStallPlan.eventsPerStall, seconds: TapStallPlan.waitSeconds) else {
            return fail("stall \(stall): \(feed.handledCount.value - handledBefore) of \(TapStallPlan.eventsPerStall) events handled")
        }
        guard drainMainQueue(), let endNs = times.endNs else {
            return fail("stall \(stall) did not end")
        }
        var stallEvents: [StallEvent] = []
        for k in 0 ..< TapStallPlan.eventsPerStall {
            guard let handled = feed.result(first + k) else {
                return fail("stall \(stall) event \(k) has no result")
            }
            stallEvents.append(StallEvent(
                switches: events[first + k].key.switches,
                ms: Double(handled.returnNs - handled.signalNs) / 1e6,
                signalNs: handled.signalNs,
                sentMs: Double(Int64(handled.signalNs) - Int64(startNs)) / 1e6
            ))
        }
        lock.lock()
        stalls.append(Stall(startNs: startNs, endNs: endNs, events: stallEvents))
        lock.unlock()
        return true
    }

    private func runOrderSample(_ sample: Int) -> Bool {
        let base = Self.orderBase + sample * 3
        let switchesBefore = switchesDone.value
        let handledBefore = feed.handledCount.value
        feed.post(base)
        guard feed.handledCount.wait(atLeast: handledBefore + 1, seconds: TapStallPlan.waitSeconds) else {
            return fail("order \(sample): trigger press not handled")
        }
        let triggerNs = feed.post(base + 1)
        tapStallSpin(until: triggerNs + tapStallNs(ms: TapStallPlan.orderGapMs))
        let letterNs = feed.post(base + 2)
        guard feed.handledCount.wait(atLeast: handledBefore + 3, seconds: TapStallPlan.waitSeconds) else {
            return fail("order \(sample): trigger release or letter not handled")
        }
        guard switchesDone.wait(atLeast: switchesBefore + 1, seconds: TapStallPlan.waitSeconds), drainMainQueue() else {
            return fail("order \(sample): switch never finished")
        }
        lock.lock()
        let select = selectCalls.first { $0.ns >= triggerNs }
        lock.unlock()
        guard let select, let letter = feed.result(base + 2) else {
            return fail("order \(sample): no select call or no letter result")
        }
        let sampleResult = OrderSample(
            selectCallMs: Double(Int64(select.ns) - Int64(triggerNs)) / 1e6,
            letterReturnMs: Double(Int64(letter.returnNs) - Int64(triggerNs)) / 1e6,
            actualGapMs: Double(letterNs - triggerNs) / 1e6,
            selectOnMain: select.onMain
        )
        lock.lock()
        order.append(sampleResult)
        lock.unlock()
        return true
    }
}

private final class TapStallStallTimes: @unchecked Sendable {
    private let condition = NSCondition()
    private var startNs: UInt64?
    private var end: UInt64?

    var endNs: UInt64? {
        condition.lock()
        defer { condition.unlock() }
        return end
    }

    func began(at ns: UInt64) {
        condition.lock()
        startNs = ns
        condition.broadcast()
        condition.unlock()
    }

    func ended(at ns: UInt64) {
        condition.lock()
        end = ns
        condition.unlock()
    }

    func waitForStart(seconds: Double) -> UInt64? {
        let deadline = Date(timeIntervalSinceNow: seconds)
        condition.lock()
        defer { condition.unlock() }
        while startNs == nil {
            if !condition.wait(until: deadline) { break }
        }
        return startNs
    }
}

// MARK: - Test

final class TapStallTests: XCTestCase {
    @MainActor
    func testTapStallBaseline() {
        Self.emit(Self.startLoopLines())

        // Timers and wake-ups of a test process get slack; ask for precise ones for the whole run.
        let activity = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .latencyCritical], reason: "tap stall timing")
        defer { ProcessInfo.processInfo.endActivity(activity) }
        let run = TapStallRun()
        let sender = Thread { run.drive() }
        sender.qualityOfService = .userInteractive
        sender.start()
        let deadline = Date(timeIntervalSinceNow: TapStallPlan.runSeconds)
        while run.finished.value == 0, Date() < deadline {
            _ = CFRunLoopRunInMode(CFRunLoopMode.defaultMode, 0.05, false)
        }
        run.close()
        let (stalls, order, failures, labelSelects) = run.results
        XCTAssertEqual(run.finished.value, 1, "the sender did not finish in \(TapStallPlan.runSeconds) s")
        for failure in failures {
            XCTFail(failure)
        }

        let stallMs = stalls.flatMap { $0.events.map(\.ms) }
        let lateSends = stalls.reduce(0) { count, stall in
            count + stall.events.filter { $0.signalNs >= stall.endNs }.count
        }
        let stallActual = stalls.map { Double($0.endNs - $0.startNs) / 1e6 }
        let sendLate = stalls.flatMap { stall in
            stall.events.enumerated().map { k, event in
                event.sentMs - Double(TapStallPlan.firstSendMs + UInt64(k) * TapStallPlan.sendIntervalMs)
            }
        }
        let labelsMatch = labelSelects.count == TapStallPlan.eventsPerStall
            && zip(labelSelects, TapStallPlan.stallKeys).allSatisfy { ($0 > 0) == $1.switches }
        let switchFirst = order.filter { $0.selectCallMs < $0.letterReturnMs }.count
        let selectOnMain = order.filter(\.selectOnMain).count
        Self.emit([
            "stall-check labels=\(labelsMatch ? "ok" : "mismatch") selects_per_pattern_event=\(labelSelects) planned_switches=\(TapStallPlan.stallKeys.map { $0.switches ? 1 : 0 })",
            String(
                format: "stall-check late_sends=%ld send_late_ms_max=%.3f stall_actual_ms_min=%.3f stall_actual_ms_max=%.3f order_select_before_letter=%ld/%ld order_select_on_main=%ld/%ld",
                lateSends, sendLate.max() ?? 0, stallActual.min() ?? 0, stallActual.max() ?? 0, switchFirst, order.count, selectOnMain, order.count
            ),
            "tap-stall p95_ms=" + Self.number(Self.nearestRankP95(stallMs)),
            "record " + Self.recordJSON(stalls: stalls, order: order),
        ])

        XCTAssertEqual(stalls.count, TapStallPlan.stallCount)
        XCTAssertTrue(stalls.allSatisfy { $0.events.count == TapStallPlan.eventsPerStall })
        XCTAssertEqual(stallMs.count, TapStallPlan.stallCount * TapStallPlan.eventsPerStall)
        XCTAssertEqual(order.count, TapStallPlan.orderCount)
        // What the numbers rest on. They are printed first, so that a run that fails here can still be read.
        XCTAssertTrue(labelsMatch, "the keys that switch are not the ones the pattern says: \(labelSelects)")
        XCTAssertEqual(lateSends, 0, "keys sent after the main thread was free again")
        XCTAssertEqual(selectOnMain, order.count, "sources selected off the main thread")
    }

    /// The start() line that adds the tap's source, with its line number, read from the source file.
    private static func startLoopLines() -> [String] {
        let url = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .appendingPathComponent(TapStallAdapter.startSourcePath)
            .standardizedFileURL
        guard let text = try? String(contentsOf: url, encoding: .utf8) else {
            return ["stall-source not found: \(TapStallAdapter.startSourcePath)"]
        }
        let found = text.components(separatedBy: "\n").enumerated().compactMap { offset, line -> String? in
            guard line.contains(TapStallAdapter.startSourceMarker) else { return nil }
            return "stall-source \(url.lastPathComponent):\(offset + 1): \(line.trimmingCharacters(in: .whitespaces))"
        }
        return found.isEmpty ? ["stall-source no line with \(TapStallAdapter.startSourceMarker)"] : found
    }

    /// Sorted ascending, the ceil(0.95 * n)-th value.
    private static func nearestRankP95(_ values: [Double]) -> Double {
        guard !values.isEmpty else { return 0 }
        let rank = Int((0.95 * Double(values.count)).rounded(.up))
        return values.sorted()[rank - 1]
    }

    private static func number(_ value: Double) -> String {
        String(format: "%.3f", value)
    }

    private static func recordJSON(stalls: [TapStallRun.Stall], order: [TapStallRun.OrderSample]) -> String {
        let stallsJSON = stalls.map { stall in
            let eventsJSON = stall.events.map { "{\"switch\":\($0.switches),\"ms\":\(number($0.ms)),\"sent_ms\":\(number($0.sentMs))}" }
            let actualMs = number(Double(stall.endNs - stall.startNs) / 1e6)
            return "{\"ms\":\(TapStallPlan.stallMs),\"actual_ms\":\(actualMs),\"events\":[\(eventsJSON.joined(separator: ","))]}"
        }
        let orderJSON = order.map {
            "{\"gap_ms\":\(TapStallPlan.orderGapMs),\"select_call_ms\":\(number($0.selectCallMs)),\"letter_return_ms\":\(number($0.letterReturnMs)),\"actual_gap_ms\":\(number($0.actualGapMs))}"
        }
        return "{\"source\":\"listener-run-loop\",\"interval\":\"signal-to-handler-return\",\"start_same_loop\":\(TapStallAdapter.startSameLoop),"
            + "\"stalls\":[\(stallsJSON.joined(separator: ","))],\"order\":[\(orderJSON.joined(separator: ","))]}"
    }

    /// One write per line set, after flushing stdout, so a long line is never split by other output.
    private static func emit(_ lines: [String]) {
        fflush(stdout)
        FileHandle.standardOutput.write(Data((lines.joined(separator: "\n") + "\n").utf8))
    }
}

#endif
