import XCTest
@testable import KeyboardSwitcherCore

#if os(macOS)
/// Values a callback on another thread may report.
final class Recorded<Value>: @unchecked Sendable {
    var values: [Value] = []
}

/// An event CmdIME posted; one without our mark is recorded as such, since the tap would take it for a key.
struct PostedEvent: Equatable {
    var keyCode: Int64
    var isDown: Bool
    var flags: UInt64 = 0
    var isMarked = true
}

/// Events go in here the way the tap hands them over, on the main run loop and without a tap, and the
/// switches are watched at the switcher behind the listener.
private extension EventTapMonitor {
    convenience init(
        config: SwitcherConfig,
        inputSources: InputSourceService,
        now: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime }
    ) {
        let switcher = InputSourceSwitcher(config: config, inputSources: inputSources, postKana: nil)
        self.init(switcher: switcher, access: FakeTaps().access, loop: TapLoop(CFRunLoopGetMain()), now: now)
    }

    var onSwitch: ((InputRole, InputSourceInfo) -> Void)? {
        get { switcher.onSwitch }
        set { switcher.onSwitch = newValue }
    }

    var onTriggeredSwitch: ((InputRole, InputSourceInfo, KeyTrigger) -> Void)? {
        get { switcher.onTriggeredSwitch }
        set { switcher.onTriggeredSwitch = newValue }
    }

    var onSilentSwitch: ((InputSourceInfo) -> Void)? {
        get { switcher.onSilentSwitch }
        set { switcher.onSilentSwitch = newValue }
    }

    var onSwitchOutcome: ((SwitchOutcome) -> Void)? {
        get { switcher.onSwitchOutcome }
        set { switcher.onSwitchOutcome = newValue }
    }

    var isSwitchPending: Bool { switcher.isSwitchPending }
    var isSourceSwitchPending: Bool { switcher.isSourceSwitchPending }
    var pendingTriggerAt: TimeInterval? { switcher.pendingTriggerAt }

    func updateConfig(_ config: SwitcherConfig) {
        switcher.updateConfig(config)
    }

    func updateConfig(_ config: SwitcherConfig, sources: [InputSourceInfo]) {
        switcher.updateConfig(config, scan: InputSourceRefreshResult(sources: sources, listedBefore: nil, fallbackReason: nil))
    }

    func requestSwitch(to source: InputSourceInfo, reportingAs role: InputRole?) {
        switcher.requestSwitch(to: source, reportingAs: role)
    }

    @discardableResult
    func handleFlagsChangedForTesting(_ event: CGEvent) -> Unmanaged<CGEvent>? {
        handle(.flagsChanged, event)
    }

    @discardableResult
    func handleKeyDownForTesting(_ event: CGEvent) -> Unmanaged<CGEvent>? {
        handle(.keyDown, event)
    }

    @discardableResult
    func handleKeyUpForTesting(_ event: CGEvent) -> Unmanaged<CGEvent>? {
        handle(.keyUp, event)
    }

    /// True until the wait for a second tap has ended or been cancelled.
    #if DEBUG
    var hasPendingSingleTapForTesting: Bool {
        remainingWaitForTesting != nil
    }
    #endif

    func waitForCaretReads() {
        caretReads.sync(flags: .barrier) {}
    }

    /// Records what the listener posts instead of posting it.
    func recordPosts() -> Recorded<PostedEvent> {
        let posted = Recorded<PostedEvent>()
        post = {
            posted.values.append(PostedEvent(
                keyCode: $0.getIntegerValueField(.keyboardEventKeycode), isDown: $0.type == .keyDown,
                flags: $0.flags.rawValue, isMarked: EventTapMonitor.isOwnSyntheticEvent($0)
            ))
        }
        return posted
    }
}

final class EventTapMonitorTests: XCTestCase {
    func testActiveEventTapMaskIncludesKeyboardAndExcludesMouseEvents() {
        XCTAssertEqual(Set(EventTapMonitor.keyEvents), [.keyDown, .keyUp, .flagsChanged])
        XCTAssertEqual(Set(EventTapMonitor.pointerEvents), [.leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel])
    }

    func testStopRemovesMouseDownMonitors() throws {
        let (monitor, taps) = try startedMonitor(StubInputSourceService())
        let first = taps.all
        try monitor.start()
        XCTAssertEqual(taps.all.map(\.events), [EventTapMonitor.keyEvents, EventTapMonitor.pointerEvents])
        XCTAssertEqual(taps.all.map(\.isListenOnly), [false, true])
        XCTAssertTrue(zip(taps.all, first).allSatisfy { $0 === $1 }, "a second start makes no second set")
        XCTAssertEqual(taps.all.map(\.isRemoved), [false, false])
        let click = makeClick(.leftMouseDown)
        XCTAssertTrue(whatGoesOn(from: taps, .leftMouseDown, click) === click)
        monitor.stop()

        XCTAssertEqual(taps.all.map(\.isRemoved), [true, true])
        XCTAssertFalse(monitor.isRunning)
    }

    #if DEBUG
    /// Nobody listens to its messages yet when it is made, so the start has to say it.
    func testAListenerWhoseBindingsTheCoreDoesNotTakeSaysSoWhenItIsStarted() throws {
        try inAProcessOfItsOwn {
            let taps = FakeTaps()
            let switcher = InputSourceSwitcher(config: .default, inputSources: StubInputSourceService(), postKana: nil)
            let monitor = whileTheCoreCrashes(on: "arbiter.setBindings") {
                EventTapMonitor(switcher: switcher, access: taps.access, loop: TapLoop(CFRunLoopGetMain()))
            }
            var messages: [String] = []
            monitor.onMessage = { messages.append($0) }

            XCTAssertEqual(CoreFault.first?.cause, "arbiter.setBindings: refused")
            XCTAssertThrowsError(try monitor.start()) { XCTAssertTrue($0 is CoreFault, "\($0)") }
            XCTAssertTrue(taps.all.isEmpty)

            monitor.updateConfig(.default)
            try monitor.start()
            XCTAssertEqual(messages.count, 1)
            whileTheCoreCrashes(on: "arbiter.setBindings") { monitor.updateConfig(.default) }
            XCTAssertEqual(messages.last, CoreFault.first?.localizedDescription)
            XCTAssertTrue(monitor.isRunning, "it goes on with the bindings it has")
            monitor.stop()
        }
    }
    #endif

    /// The same listener started again owes nothing to what was read or queued before.
    func testASpaceThatWasToComeEndsWithTheListener() throws {
        var config = SwitcherConfig.default
        config.autoSpaceBetweenChineseAndEnglish = true
        for isStopped in [false, true] {
            let sources = RememberingSources()
            try sources.selectInputSource(id: RememberingSources.pinyin.id)
            let taps = FakeTaps()
            let switcher = InputSourceSwitcher(config: config, inputSources: sources, postKana: nil)
            let monitor = EventTapMonitor(switcher: switcher, access: taps.access, loop: TapLoop(CFRunLoopGetMain()))
            let posted = monitor.recordPosts()
            // The app in front takes its time to say what is before the caret.
            let isAnswered = DispatchSemaphore(value: 0)
            monitor.characterBeforeCaret = {
                isAnswered.wait()
                return "中"
            }
            try monitor.start()
            for flags in [CGEventFlags.leftCommand, []] {
                _ = monitor.handle(.flagsChanged, makeKeyboardEvent(keyCode: 55, flags: flags))
            }
            runMainLoop { sources.selectedIDs.count == 2 }
            XCTAssertEqual(sources.selectedIDs.last, RememberingSources.abc.id)

            if isStopped {
                monitor.stop()
                try monitor.start()
            }
            isAnswered.signal()
            monitor.waitForCaretReads()
            XCTAssertEqual(taps.pointer.isOn, !isStopped, "a click would cancel the space that is to come")
            let letter = makeTypedEvent(keyCode: 0, character: "a")
            _ = withExtendedLifetime(letter) { monitor.handle(.keyDown, letter) }

            XCTAssertEqual(posted.values.isEmpty, isStopped)
            monitor.stop()
        }
    }

    /// What was reported on the main thread's queue is dropped when the listener has stopped since, and a
    /// Peek also when a recording has begun since.
    func testAPeekDoesNotOutliveTheListenerNorCrossTheStartOfARecording() throws {
        let config = try SwitcherConfig.default.replacingPeekBinding(with: ShortcutParser.parse("right-option"))
        let taps = FakeTaps()
        let switcher = InputSourceSwitcher(config: config, inputSources: RememberingSources(), postKana: nil)
        let monitor = EventTapMonitor(switcher: switcher, access: taps.access, loop: TapLoop(CFRunLoopGetMain()))
        var peeks = 0
        var locks: [Bool] = []
        monitor.onPeek = { peeks += 1 }
        monitor.onCapsLockChange = { locks.append($0) }
        func tapRightOptionAndCapsLock(_ lock: CGEventFlags) {
            _ = monitor.handle(.flagsChanged, makeKeyboardEvent(keyCode: 61, flags: [.maskAlternate]))
            _ = monitor.handle(.flagsChanged, makeKeyboardEvent(keyCode: 61))
            _ = monitor.handle(.flagsChanged, makeKeyboardEvent(keyCode: 57, flags: lock))
        }

        try monitor.start()
        tapRightOptionAndCapsLock(.maskAlphaShift)
        monitor.stop()
        try monitor.start()
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        XCTAssertEqual(peeks, 0)
        XCTAssertEqual(locks, [])

        tapRightOptionAndCapsLock(.maskAlphaShift)
        monitor.isCapturingShortcut = true
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        XCTAssertEqual(peeks, 0)
        XCTAssertEqual(locks, [true], "what the lock is at is no gesture")
        monitor.isCapturingShortcut = false

        // A recording that is over before the main thread gets to the Peek has started since all the same.
        tapRightOptionAndCapsLock([])
        monitor.isCapturingShortcut = true
        monitor.isCapturingShortcut = false
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        XCTAssertEqual(peeks, 0)
        XCTAssertEqual(locks, [true, false])

        tapRightOptionAndCapsLock(.maskAlphaShift)
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        XCTAssertEqual(peeks, 1)
        XCTAssertEqual(locks, [true, false, true])
        monitor.stop()
    }

    /// Runs the main thread's work until `isDone`, for at most five seconds.
    private func runMainLoop(until isDone: () -> Bool) {
        let end = Date(timeIntervalSinceNow: 5)
        while !isDone(), Date() < end {
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.005))
        }
    }

    #if DEBUG
    private let sidedModifierCases: [(name: String, flag: CGEventFlags, left: UInt64, right: UInt64)] = [
        ("control", .maskControl, 0x1, 0x2000),
        ("shift", .maskShift, 0x2, 0x4),
        ("command", .maskCommand, 0x8, 0x10),
        ("option", .maskAlternate, 0x20, 0x40),
    ]

    private func sidedChord(_ modifier: String, side: String) throws -> KeyTrigger {
        let json = """
        {"kind":"keyPress","gesture":"tap","keyCode":38,"keyName":"j","modifiers":["\(modifier)"],"modifierSides":{"\(modifier)":"\(side)"}}
        """
        return try JSONDecoder().decode(KeyTrigger.self, from: Data(json.utf8))
    }

    private func chordIsConsumed(_ trigger: KeyTrigger, flags: CGEventFlags) -> Bool {
        let config = SwitcherConfig(bindings: [KeyBinding(trigger: trigger, action: BindingAction(type: .disable))], inputSources: [:])
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService())
        return monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: flags)) == nil
    }

    func testSidedChordMatchesOnlyLeftWithLeftDeviceBit() throws {
        for item in sidedModifierCases {
            let flags = CGEventFlags(rawValue: item.flag.rawValue | item.left)
            XCTAssertTrue(chordIsConsumed(try sidedChord(item.name, side: "left"), flags: flags), item.name)
            XCTAssertFalse(chordIsConsumed(try sidedChord(item.name, side: "right"), flags: flags), item.name)
        }
    }

    func testSidedChordMatchesOnlyRightWithRightDeviceBit() throws {
        for item in sidedModifierCases {
            let flags = CGEventFlags(rawValue: item.flag.rawValue | item.right)
            XCTAssertTrue(chordIsConsumed(try sidedChord(item.name, side: "right"), flags: flags), item.name)
            XCTAssertFalse(chordIsConsumed(try sidedChord(item.name, side: "left"), flags: flags), item.name)
        }
    }

    func testSidedChordRejectsBothDeviceBits() throws {
        for item in sidedModifierCases {
            let flags = CGEventFlags(rawValue: item.flag.rawValue | item.left | item.right)
            for side in ["left", "right"] {
                XCTAssertFalse(chordIsConsumed(try sidedChord(item.name, side: side), flags: flags), item.name)
            }
        }
    }

    func testSidedChordFallsBackToEitherSideWithoutDeviceBits() throws {
        for item in sidedModifierCases {
            for side in ["left", "right"] {
                XCTAssertTrue(chordIsConsumed(try sidedChord(item.name, side: side), flags: item.flag), item.name)
            }
        }
    }

    func testEitherSideChordAcceptsEveryDeviceBitCombination() throws {
        for item in sidedModifierCases {
            let trigger = try ShortcutParser.parse("\(item.name)+j")
            for bits in [0, item.left, item.right, item.left | item.right] {
                XCTAssertTrue(chordIsConsumed(trigger, flags: CGEventFlags(rawValue: item.flag.rawValue | bits)), item.name)
            }
        }
    }

    func testSidedChordKeepsAggregateAndLatchingRules() throws {
        let trigger = try sidedChord("option", side: "left")
        let leftOption = CGEventFlags(rawValue: CGEventFlags.maskAlternate.rawValue | 0x20)
        XCTAssertTrue(chordIsConsumed(trigger, flags: leftOption.union([.maskAlphaShift, .maskSecondaryFn])))
        XCTAssertFalse(chordIsConsumed(trigger, flags: leftOption.union(.maskCommand)))
        XCTAssertFalse(chordIsConsumed(trigger, flags: CGEventFlags(rawValue: 0x20)))
    }

    func testSidedBindingBeatsEitherSideRegardlessOfOrder() throws {
        let generic = KeyBinding(trigger: try ShortcutParser.parse("option+j"), action: BindingAction(type: .disable))
        let specific = KeyBinding(trigger: try sidedChord("option", side: "left"), action: .showIndicator)
        for bindings in [[generic, specific], [specific, generic]] {
            let monitor = EventTapMonitor(config: SwitcherConfig(bindings: bindings, inputSources: [:]), inputSources: StubInputSourceService())
            var peeks = 0
            monitor.onPeek = { peeks += 1 }
            XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: CGEventFlags(rawValue: CGEventFlags.maskAlternate.rawValue | 0x20))))
            drainMainQueue()
            XCTAssertEqual(peeks, 1)
        }
    }

    func testMoreSidedModifiersBeatLessSpecificBinding() throws {
        let lessSpecific = KeyBinding(trigger: try ShortcutParser.parse("left-option+shift+j"), action: BindingAction(type: .disable))
        let moreSpecific = KeyBinding(trigger: try ShortcutParser.parse("left-option+right-shift+j"), action: .showIndicator)
        for bindings in [[lessSpecific, moreSpecific], [moreSpecific, lessSpecific]] {
            let monitor = EventTapMonitor(config: SwitcherConfig(bindings: bindings, inputSources: [:]), inputSources: StubInputSourceService())
            var peeks = 0
            monitor.onPeek = { peeks += 1 }
            let flags = CGEventFlags(rawValue: CGEventFlags.maskAlternate.rawValue | CGEventFlags.maskShift.rawValue | 0x20 | 0x4)
            XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: flags)))
            drainMainQueue()
            XCTAssertEqual(peeks, 1)
        }
    }

    func testEqualSpecificityKeepsFirstMatchingBindingForSyntheticEvent() throws {
        let first = KeyBinding(trigger: try sidedChord("option", side: "left"), action: .showIndicator)
        let second = KeyBinding(trigger: try sidedChord("option", side: "right"), action: BindingAction(type: .disable))
        for (bindings, expectedPeeks) in [([first, second], 1), ([second, first], 0)] {
            let monitor = EventTapMonitor(config: SwitcherConfig(bindings: bindings, inputSources: [:]), inputSources: StubInputSourceService())
            var peeks = 0
            monitor.onPeek = { peeks += 1 }
            XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: .maskAlternate)))
            drainMainQueue()
            XCTAssertEqual(peeks, expectedPeeks)
        }
    }

    func testRepeatOfAConsumedSidedChordStaysConsumedWhenTheOtherSideIsAdded() throws {
        let binding = KeyBinding(trigger: try sidedChord("shift", side: "left"), action: BindingAction(type: .disable))
        let monitor = EventTapMonitor(config: SwitcherConfig(bindings: [binding], inputSources: [:]), inputSources: StubInputSourceService())
        let leftOnly = CGEventFlags(rawValue: CGEventFlags.maskShift.rawValue | 0x2)
        let bothSides = CGEventFlags(rawValue: CGEventFlags.maskShift.rawValue | 0x2 | 0x4)
        let repeated = makeKeyboardEvent(keyCode: 38, flags: bothSides)
        repeated.setIntegerValueField(.keyboardEventAutorepeat, value: 1)

        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: leftOnly)))
        XCTAssertNil(monitor.handleKeyDownForTesting(repeated))
        XCTAssertNil(monitor.handleKeyUpForTesting(makeKeyboardEvent(keyCode: 38, flags: bothSides, keyDown: false)))
        // A fresh press with both sides held is still no match.
        let freshPress = makeKeyboardEvent(keyCode: 38, flags: bothSides)
        XCTAssertFalse(monitor.handleKeyDownForTesting(freshPress) == nil)
    }

    func testAFailedSwitchStandsAsAFailureUntilASwitchWorks() {
        let sources = makeSwitchSources()
        let service = StubInputSourceService(sources: sources)
        service.failingSelectIDs = [sources[2].id]
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var notices = SettingsNotices()
        monitor.onSwitchOutcome = { notices.switchEnded($0) }

        monitor.requestSwitch(to: sources[2], reportingAs: .chinese)
        drainMainQueue()
        XCTAssertNotNil(notices.failure(.switching))

        monitor.requestSwitch(to: sources[0], reportingAs: .english)
        drainMainQueue()
        XCTAssertNil(notices.failure(.switching))
    }

    func testASwitchThatWorksIsNotShownAsAFailure() {
        let sources = makeSwitchSources()
        let monitor = EventTapMonitor(config: .default, inputSources: StubInputSourceService(sources: sources))
        var outcomes: [SwitchOutcome] = []
        monitor.onSwitchOutcome = { outcomes.append($0) }

        monitor.requestSwitch(to: sources[0], reportingAs: .english)
        drainMainQueue()

        XCTAssertEqual(outcomes, [.confirmed])
    }

    /// The handler hands the event back unretained, so it has to outlive the check.
    private func isPassedOn(_ event: CGEvent, by handle: (CGEvent) -> Unmanaged<CGEvent>?) -> Bool {
        withExtendedLifetime(event) { handle(event) != nil }
    }

    private func makeRepeat(keyCode: Int, flags: CGEventFlags) -> CGEvent {
        let event = makeKeyboardEvent(keyCode: keyCode, flags: flags)
        event.setIntegerValueField(.keyboardEventAutorepeat, value: 1)
        return event
    }

    func testAHeldSwitchChordSwitchesOnce() throws {
        // Option+J belongs to Japanese in the legacy defaults.
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }

        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: .maskAlternate)))
        drainMainQueue()
        for _ in 0..<5 {
            XCTAssertNil(monitor.handleKeyDownForTesting(makeRepeat(keyCode: 38, flags: .maskAlternate)))
            drainMainQueue()
        }

        XCTAssertEqual(roles, [.japanese])
        XCTAssertEqual(service.selectedIDs.count, 1)
    }

    func testAHeldToggleChordSwitchesOnce() throws {
        let config = try SwitcherConfig.default.replacingToggleBinding(with: ShortcutParser.parse("option+t"), slots: .english, .chinese)
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }

        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 17, flags: .maskAlternate)))
        drainMainQueue()
        for _ in 0..<5 {
            XCTAssertNil(monitor.handleKeyDownForTesting(makeRepeat(keyCode: 17, flags: .maskAlternate)))
            drainMainQueue()
        }

        XCTAssertEqual(roles, [.english])
    }

    func testAHeldPeekChordPeeksOnce() throws {
        let config = try SwitcherConfig.default.replacingPeekBinding(with: ShortcutParser.parse("option+p"))
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var peeks = 0
        monitor.onPeek = { peeks += 1 }

        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 35, flags: .maskAlternate)))
        for _ in 0..<5 {
            XCTAssertNil(monitor.handleKeyDownForTesting(makeRepeat(keyCode: 35, flags: .maskAlternate)))
        }
        drainMainQueue()

        XCTAssertEqual(peeks, 1)
    }

    /// The letter went to the app before the modifier made it a trigger, so its release must too.
    func testAddingTheModifierToAHeldLetterNeitherSwitchesNorKeepsTheRelease() throws {
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: service)

        XCTAssertTrue(isPassedOn(makeKeyboardEvent(keyCode: 38), by: monitor.handleKeyDownForTesting))
        for _ in 0..<3 {
            XCTAssertNil(monitor.handleKeyDownForTesting(makeRepeat(keyCode: 38, flags: .maskAlternate)))
        }
        drainMainQueue()

        XCTAssertEqual(service.selectedIDs, [])
        XCTAssertTrue(isPassedOn(makeKeyboardEvent(keyCode: 38, keyDown: false), by: monitor.handleKeyUpForTesting))
    }

    func testAHeldRemappedKeyKeepsRepeating() throws {
        let binding = KeyBinding(trigger: try ShortcutParser.parse("option+j"), action: .sendKey(try ShortcutParser.parse("escape")))
        let monitor = EventTapMonitor(config: SwitcherConfig(bindings: [binding], inputSources: [:]), inputSources: StubInputSourceService())
        let sent = monitor.recordPosts()

        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: .maskAlternate)))
        for _ in 0..<5 {
            XCTAssertNil(monitor.handleKeyDownForTesting(makeRepeat(keyCode: 38, flags: .maskAlternate)))
        }

        XCTAssertEqual(sent.values, Array(repeating: [PostedEvent(keyCode: 53, isDown: true), PostedEvent(keyCode: 53, isDown: false)], count: 6).flatMap { $0 })
        XCTAssertNil(monitor.handleKeyUpForTesting(makeKeyboardEvent(keyCode: 38, keyDown: false)))
    }

    func testAChordFiresAgainAfterItsRelease() throws {
        let config = try SwitcherConfig.default.replacingToggleBinding(with: ShortcutParser.parse("option+t"), slots: .english, .chinese)
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }

        for _ in 0..<2 {
            XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 17, flags: .maskAlternate)))
            XCTAssertNil(monitor.handleKeyDownForTesting(makeRepeat(keyCode: 17, flags: .maskAlternate)))
            XCTAssertNil(monitor.handleKeyUpForTesting(makeKeyboardEvent(keyCode: 17, flags: .maskAlternate, keyDown: false)))
            drainMainQueue()
        }

        XCTAssertEqual(roles, [.english, .chinese])
    }

    func testRemapOutputCarriesTheDeviceBitOfItsSide() throws {
        for (output, flags) in [("right-option+k", CGEventFlags.maskAlternate.rawValue | 0x40), ("option+k", CGEventFlags.maskAlternate.rawValue)] {
            let binding = KeyBinding(trigger: try ShortcutParser.parse("f5"), action: .sendKey(try ShortcutParser.parse(output)))
            let monitor = EventTapMonitor(config: SwitcherConfig(bindings: [binding], inputSources: [:]), inputSources: StubInputSourceService())
            let sent = monitor.recordPosts()

            XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 96)))

            XCTAssertEqual(sent.values, [
                PostedEvent(keyCode: 40, isDown: true, flags: flags), PostedEvent(keyCode: 40, isDown: false, flags: flags),
            ])
        }
    }

    /// Two remaps that stand for each other would otherwise go round for ever, and the key a remap
    /// posts would set off the trigger bound to it.
    func testAKeyARemapPostedIsNoTrigger() throws {
        let bindings = [("f5", "f6"), ("f6", "f5")].map { from, to in
            KeyBinding(trigger: try! ShortcutParser.parse(from), action: .sendKey(try! ShortcutParser.parse(to)))
        }
        let monitor = EventTapMonitor(config: SwitcherConfig(bindings: bindings, inputSources: [:]), inputSources: StubInputSourceService())
        var posted: [CGEvent] = []
        monitor.post = { posted.append($0) }

        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 96)))
        XCTAssertEqual(posted.count, 2)

        for event in posted {
            XCTAssertTrue(isPassedOn(event) { monitor.handle($0.type, $0) })
        }
        XCTAssertEqual(posted.count, 2, "nothing more is posted for them")
    }

    func testDisabledSidedBindingDoesNotBeatEitherSide() throws {
        let generic = KeyBinding(trigger: try ShortcutParser.parse("option+j"), action: .showIndicator)
        let specific = KeyBinding(trigger: try sidedChord("option", side: "left"), action: BindingAction(type: .disable), enabled: false)
        let monitor = EventTapMonitor(config: SwitcherConfig(bindings: [specific, generic], inputSources: [:]), inputSources: StubInputSourceService())
        var peeks = 0
        monitor.onPeek = { peeks += 1 }
        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: CGEventFlags(rawValue: CGEventFlags.maskAlternate.rawValue | 0x20))))
        drainMainQueue()
        XCTAssertEqual(peeks, 1)
    }

    func testTriggeredSwitchRejectsPendingSingleTapEvidenceAfterRecreation() throws {
        var config = SwitcherConfig.default
        config.bindings.append(KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.english)))
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var legacy = 0
        var proofs = 0
        monitor.onSwitch = { _, _ in legacy += 1 }
        monitor.onTriggeredSwitch = { _, _, _ in proofs += 1 }
        tapLeftCommand(monitor)
        monitor.updateConfig(try config.removingSlot(.english))
        monitor.updateConfig(config)
        drainSingleTapTimer(monitor)
        XCTAssertEqual(legacy, 1)
        XCTAssertEqual(proofs, 0)
        tapLeftCommand(monitor)
        drainSingleTapTimer(monitor)
        XCTAssertEqual(proofs, 1)
    }

    func testTriggeredSwitchRejectsHeldModifierEvidenceAfterRecreation() throws {
        let config = SwitcherConfig.default
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var legacy = 0
        var proofs = 0
        monitor.onSwitch = { _, _ in legacy += 1 }
        monitor.onTriggeredSwitch = { _, _, _ in proofs += 1 }
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        monitor.updateConfig(try config.removingSlot(.english))
        monitor.updateConfig(config)
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        XCTAssertEqual(legacy, 1)
        XCTAssertEqual(proofs, 0)
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(proofs, 1)
    }

    func testTriggeredSwitchRejectsQueuedEvidenceAfterSlotRecreationButKeepsLegacyDelivery() throws {
        let config = SwitcherConfig.default
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var legacy = 0
        var proofs = 0
        monitor.onSwitch = { _, _ in legacy += 1 }
        monitor.onTriggeredSwitch = { _, _, _ in proofs += 1 }
        tapLeftCommand(monitor)
        monitor.updateConfig(try config.removingSlot(.english))
        monitor.updateConfig(config)
        drainMainQueue()
        XCTAssertEqual(legacy, 1)
        XCTAssertEqual(proofs, 0)

        tapLeftCommand(monitor)
        var restyled = config
        restyled.slots[0].tintHex = "#123456"
        restyled.showSwitchIndicator.toggle()
        monitor.updateConfig(restyled)
        drainMainQueue()
        XCTAssertEqual(legacy, 2)
        XCTAssertEqual(proofs, 1)
    }

    func testTriggeredSwitchReportsActualSingleTapAfterConfirmation() throws {
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var events: [SetupTriggeredSwitch] = []
        var legacyCalls = 0
        monitor.onSwitch = { _, _ in legacyCalls += 1 }
        monitor.onTriggeredSwitch = { slot, source, trigger in
            XCTAssertTrue(Thread.isMainThread)
            XCTAssertEqual(legacyCalls, 1)
            events.append(SetupTriggeredSwitch(slotID: slot, sourceID: source.id, trigger: trigger))
        }
        tapLeftCommand(monitor)
        XCTAssertTrue(events.isEmpty)
        drainMainQueue()
        XCTAssertEqual(events, [SetupTriggeredSwitch(slotID: .english, sourceID: "com.apple.keylayout.ABC", trigger: try ShortcutParser.parse("left-command"))])
    }

    func testTriggeredSwitchReportsActualDoubleTap() throws {
        var config = SwitcherConfig.default
        let trigger = try ShortcutParser.parse("double-left-command")
        config.bindings.append(KeyBinding(trigger: trigger, action: .switchInputSource(.english)))
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var triggers: [KeyTrigger] = []
        monitor.onTriggeredSwitch = { _, _, trigger in triggers.append(trigger) }
        tapLeftCommand(monitor)
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(triggers, [trigger])
    }

    func testTriggeredSwitchReportsActualChordWhenSlotHasOtherBindings() throws {
        var config = SwitcherConfig.default
        let chord = try ShortcutParser.parse("option+j")
        // A first-binding lookup would incorrectly report Left Command for English.
        config.bindings.removeAll { $0.trigger == chord }
        config.bindings.append(KeyBinding(trigger: chord, action: .switchInputSource(.english)))
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var events: [SetupTriggeredSwitch] = []
        monitor.onTriggeredSwitch = { slot, source, trigger in
            events.append(SetupTriggeredSwitch(slotID: slot, sourceID: source.id, trigger: trigger))
        }
        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])))
        XCTAssertNil(monitor.handleKeyUpForTesting(makeKeyboardEvent(keyCode: 38, keyDown: false)))
        drainMainQueue()
        XCTAssertEqual(events, [SetupTriggeredSwitch(slotID: .english, sourceID: "com.apple.keylayout.ABC", trigger: chord)])
    }

    func testTriggeredSwitchDoesNotReportDuringRecording() throws {
        var config = SwitcherConfig.default
        config.bindings.append(KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.english)))
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var count = 0
        monitor.onTriggeredSwitch = { _, _, _ in count += 1 }
        monitor.isCapturingShortcut = true
        tapLeftCommand(monitor)
        tapLeftCommand(monitor)
        let chord = makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])
        XCTAssertTrue(monitor.handleKeyDownForTesting(chord)?.takeUnretainedValue() === chord)
        drainSingleTapTimer(monitor)
        XCTAssertEqual(count, 0)
        monitor.isCapturingShortcut = false
        drainSingleTapTimer(monitor)
        XCTAssertEqual(count, 0)
    }

    func testShortcutCaptureSuppressesModifierTapAndResumesFirstTap() {
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }
        monitor.isCapturingShortcut = true
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, [])
        XCTAssertEqual(roles, [])

        monitor.isCapturingShortcut = false
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(roles, [.english])
        XCTAssertEqual(service.selectedIDs, ["com.apple.keylayout.ABC"])
    }

    func testShortcutCaptureSuppressesDoubleTapAndDoesNotCarryPendingTapAcrossExit() throws {
        var config = SwitcherConfig.default
        config.bindings.append(KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.chinese)))
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: config, inputSources: service)
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }
        monitor.isCapturingShortcut = true
        tapLeftCommand(monitor)
        tapLeftCommand(monitor)
        drainSingleTapTimer(monitor)
        XCTAssertEqual(roles, [])
        XCTAssertEqual(service.selectedIDs, [])

        // A final recorded tap must not become the first half of a runtime double tap.
        tapLeftCommand(monitor)
        monitor.isCapturingShortcut = false
        tapLeftCommand(monitor)
        drainSingleTapTimer(monitor)
        XCTAssertEqual(roles, [.english])
        tapLeftCommand(monitor)
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(roles, [.english, .chinese])
    }

    func testModifierPressedBeforeCaptureAndReleasedDuringCaptureDoesNotSwitch() {
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        monitor.isCapturingShortcut = true
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        monitor.isCapturingShortcut = false
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, [])
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, ["com.apple.keylayout.ABC"])
    }

    func testModifierPressedDuringCaptureAndReleasedAfterCaptureDoesNotSwitch() {
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        monitor.isCapturingShortcut = true
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        monitor.isCapturingShortcut = false
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, [])
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, ["com.apple.keylayout.ABC"])
    }

    func testShortcutCaptureCancelsSingleTapTimerPendingBeforeEntry() throws {
        var config = SwitcherConfig.default
        config.bindings.append(KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.chinese)))
        for endCaptureBeforeTimer in [false, true] {
            let service = StubInputSourceService(sources: makeSwitchSources())
            let monitor = EventTapMonitor(config: config, inputSources: service)
            tapLeftCommand(monitor)
            monitor.isCapturingShortcut = true
            if endCaptureBeforeTimer { monitor.isCapturingShortcut = false }
            drainSingleTapTimer(monitor)
            XCTAssertEqual(service.selectedIDs, [])
            monitor.isCapturingShortcut = false
            tapLeftCommand(monitor)
            drainSingleTapTimer(monitor)
            XCTAssertEqual(service.selectedIDs, ["com.apple.keylayout.ABC"])
        }
    }

    func testShortcutCaptureRetiresSwitchQueuedBeforeEntry() {
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        tapLeftCommand(monitor)
        monitor.isCapturingShortcut = true
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, [])
        monitor.isCapturingShortcut = false
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, ["com.apple.keylayout.ABC"])
    }

    func testShortcutCapturePreservesPhysicalSidesAcrossBoundary() {
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        monitor.isCapturingShortcut = true
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))
        monitor.isCapturingShortcut = false
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, [])
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, ["com.apple.keylayout.ABC"])
    }

    func testSwitchToJapaneseFromALayoutPostsKanaBeforeSelecting() {
        var sources = makeSwitchSources()
        sources[1] = InputSourceInfo(id: "com.google.inputmethod.Japanese.base", localizedName: "Hiragana (Google)", languages: ["ja"], isSelectCapable: true)
        var config = SwitcherConfig.default
        config.inputSources[InputRole.japanese.rawValue] = RoleInputSourcePreference(preferredIDs: [sources[1].id], fallbackLanguage: "ja")
        let service = StubInputSourceService(sources: sources)
        let monitor = EventTapMonitor(config: config, inputSources: service)
        var order: [String] = []
        monitor.switcher.postKana = { order.append("kana") }
        monitor.onSwitch = { _, source in order.append(source.id) }
        tapLeftCommand(monitor)
        drainMainQueue()

        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])))
        drainMainQueue()
        XCTAssertEqual(order, ["com.apple.keylayout.ABC", "kana"], "the slot's source waits for the Kana switch")
        drainSingleTapTimer(monitor)
        XCTAssertEqual(order, ["com.apple.keylayout.ABC", "kana", "com.google.inputmethod.Japanese.base"])
    }

    func testSwitchThatSupersedesAKanaPreludeWaitsForTheKanaKeyToSettle() {
        var sources = makeSwitchSources()
        sources[1] = InputSourceInfo(id: "com.google.inputmethod.Japanese.base", localizedName: "Hiragana (Google)", languages: ["ja"], isSelectCapable: true)
        var config = SwitcherConfig.default
        config.inputSources[InputRole.japanese.rawValue] = RoleInputSourcePreference(preferredIDs: [sources[1].id], fallbackLanguage: "ja")
        let service = StubInputSourceService(sources: sources)
        let monitor = EventTapMonitor(config: config, inputSources: service)
        monitor.switcher.postKana = {}

        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])))
        drainMainQueue()
        tapLeftCommand(monitor)
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, [], "selecting ABC now would race the Kana key already posted")
        drainSingleTapTimer(monitor)
        XCTAssertEqual(service.selectedIDs, ["com.apple.keylayout.ABC"], "the superseded Japanese select never runs")
    }

    func testOwnSyntheticKanaKeyPassesThroughTheTapUntouched() {
        let monitor = EventTapMonitor(config: .default, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }
        for (marker, expected) in [(EventTapMonitor.syntheticEventMarker, [InputRole.english]), (0, [])] {
            roles = []
            let kana = makeKeyboardEvent(keyCode: SwitchActivationPolicy.kanaKeyCode)
            kana.setIntegerValueField(.eventSourceUserData, value: marker)

            monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
            XCTAssertTrue(monitor.handleKeyDownForTesting(kana)?.takeUnretainedValue() === kana)
            monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
            drainMainQueue()

            XCTAssertEqual(roles, expected, "somebody else's key ends the Command tap, ours does not")
        }
    }

    private func tapLeftCommand(_ monitor: EventTapMonitor) {
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
    }

    /// Runs the main run loop past the single-tap window and until the monitor's flush timer has
    /// actually fired; a loaded CI runner can fire it well after the nominal window.
    private func drainSingleTapTimer(_ monitor: EventTapMonitor) {
        let minimumWait = Date(timeIntervalSinceNow: 0.3)
        let deadline = Date(timeIntervalSinceNow: 2)
        while Date() < deadline, Date() < minimumWait || monitor.hasPendingSingleTapForTesting {
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
        }
        // Let work the flush dispatched to the main queue run too.
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
    }

    func testCachedFallbackRecoversPreferredSourceWithoutRefreshingOtherSlots() {
        let originalSources = makeSwitchSources()
        let preferred = originalSources[1]
        let fallback = InputSourceInfo(
            id: "fallback.japanese", localizedName: "Fallback Japanese",
            languages: ["ja"], isSelectCapable: true
        )
        let service = StubInputSourceService(sources: [originalSources[0], fallback])
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var reportedSources: [InputSourceInfo] = []
        monitor.onSwitch = { _, source in reportedSources.append(source) }
        monitor.updateConfig(.default)

        triggerJapaneseSwitch(monitor)
        XCTAssertEqual(service.selectedIDs, [fallback.id])
        let readsBeforeRecovery = service.listCallCount

        let renamedEnglish = InputSourceInfo(
            id: originalSources[0].id, localizedName: "Renamed English",
            languages: ["en"], isSelectCapable: true
        )
        service.sources = [renamedEnglish, fallback, preferred]
        triggerJapaneseSwitch(monitor)
        XCTAssertEqual(service.selectedIDs, [fallback.id, preferred.id])
        XCTAssertEqual(service.listCallCount, readsBeforeRecovery + 1)

        // Recovery must not replace even the metadata cached for unrelated slots.
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        XCTAssertEqual(reportedSources.last?.localizedName, originalSources[0].localizedName)
        XCTAssertEqual(service.listCallCount, readsBeforeRecovery + 1)
    }

    func testAcceptedSnapshotOverridesStaleInProcessEnumeration() {
        let originalSources = makeSwitchSources()
        let removedPreferred = originalSources[1]
        let fallback = InputSourceInfo(
            id: "fallback.japanese", localizedName: "Fallback Japanese",
            languages: ["ja"], isSelectCapable: true
        )
        // The long-running process still lists the removed source.
        let service = StubInputSourceService(sources: [originalSources[0], removedPreferred, fallback])
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        monitor.updateConfig(.default, sources: [originalSources[0], fallback])
        let readsAfterSnapshot = service.listCallCount

        triggerJapaneseSwitch(monitor)
        triggerJapaneseSwitch(monitor)

        XCTAssertEqual(service.selectedIDs, [fallback.id, fallback.id])
        XCTAssertEqual(service.listCallCount, readsAfterSnapshot)
    }

    func testCachedFirstPreferredIDDoesNotRelistSources() {
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        monitor.updateConfig(.default)
        let initialReads = service.listCallCount

        triggerJapaneseSwitch(monitor)
        triggerJapaneseSwitch(monitor)

        XCTAssertEqual(service.selectedIDs, Array(repeating: makeSwitchSources()[1].id, count: 2))
        XCTAssertEqual(service.listCallCount, initialReads)
    }

    func testCachedSecondaryPreferredIDKeepsStaticMatcherResult() {
        let fallback = InputSourceInfo(
            id: "com.apple.inputmethod.Kotoeri.RomajiTyping", localizedName: "Japanese",
            languages: ["ja"], isSelectCapable: true
        )
        let service = StubInputSourceService(sources: [fallback])
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        monitor.updateConfig(.default)
        let initialReads = service.listCallCount

        triggerJapaneseSwitch(monitor)
        triggerJapaneseSwitch(monitor)

        XCTAssertEqual(service.selectedIDs, [fallback.id, fallback.id])
        XCTAssertEqual(service.listCallCount, initialReads + 2)
    }

    private func triggerJapaneseSwitch(_ monitor: EventTapMonitor) {
        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])))
        XCTAssertNil(monitor.handleKeyUpForTesting(makeKeyboardEvent(keyCode: 38, keyDown: false)))
        drainMainQueue()
    }

    func testShortcutCapturePassesBoundChordAndKeyUpThenResumesConsumption() {
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: inputSources)
        var switchedRoles: [InputRole] = []
        monitor.onSwitch = { role, _ in switchedRoles.append(role) }
        let down = makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])
        let up = makeKeyboardEvent(keyCode: 38, keyDown: false)

        monitor.isCapturingShortcut = true
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 58, flags: [.maskAlternate]))
        XCTAssertTrue(monitor.handleKeyDownForTesting(down)?.takeUnretainedValue() === down)
        // Committing a recording can end capture before the physical key is released.
        monitor.isCapturingShortcut = false
        XCTAssertTrue(monitor.handleKeyUpForTesting(up)?.takeUnretainedValue() === up)
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 58))
        drainMainQueue()
        XCTAssertEqual(switchedRoles, [])
        XCTAssertEqual(inputSources.selectedIDs, [])

        XCTAssertNil(monitor.handleKeyDownForTesting(down))
        XCTAssertNil(monitor.handleKeyUpForTesting(up))
        drainMainQueue()
        XCTAssertEqual(switchedRoles, [.japanese])
        XCTAssertEqual(inputSources.selectedIDs, ["com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"])
    }

    func testShortcutCaptureStillCancelsOneShotAndPassesRemap() throws {
        var config = SwitcherConfig.default
        let chord = try ShortcutParser.parse("command+k")
        config.upsertRemapBinding(trigger: chord, output: try ShortcutParser.parse("a"))
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: config, inputSources: inputSources)
        let down = makeKeyboardEvent(keyCode: 40, flags: [.maskCommand])
        let up = makeKeyboardEvent(keyCode: 40, keyDown: false)
        monitor.isCapturingShortcut = true
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        XCTAssertTrue(monitor.handleKeyDownForTesting(down)?.takeUnretainedValue() === down)
        XCTAssertTrue(monitor.handleKeyUpForTesting(up)?.takeUnretainedValue() === up)
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        XCTAssertEqual(inputSources.selectedIDs, [])
    }

    func testShortcutCapturePassesReleaseOfPreviouslyConsumedRepeatingKey() {
        let monitor = EventTapMonitor(config: .default, inputSources: StubInputSourceService())
        let down = makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])
        let up = makeKeyboardEvent(keyCode: 38, keyDown: false)
        XCTAssertNil(monitor.handleKeyDownForTesting(down))
        monitor.isCapturingShortcut = true
        down.setIntegerValueField(.keyboardEventAutorepeat, value: 1)
        XCTAssertTrue(monitor.handleKeyDownForTesting(down)?.takeUnretainedValue() === down)
        monitor.isCapturingShortcut = false
        XCTAssertTrue(monitor.handleKeyUpForTesting(up)?.takeUnretainedValue() === up)
    }

    func testCustomSlotSwitchAndDuplicateIDsRemainSafe() throws {
        let source = InputSourceInfo(id: "custom.korean", localizedName: "Korean", languages: ["ko"], isSelectCapable: true)
        let added = try SwitcherConfig(bindings: [], inputSources: [:]).addingSlot(for: source)
        var config = added.config
        config.slots.append(added.slot)
        let service = StubInputSourceService(sources: [source])
        let monitor = EventTapMonitor(config: config, inputSources: service)
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }
        monitor.updateConfig(config)
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        XCTAssertEqual(service.selectedIDs, [source.id])
        XCTAssertEqual(roles, [added.slot.id])
    }

    /// What a tap of left Command switches to when these come in while it is held.
    private func rolesOfATap(with events: [(CGEventType, CGEvent)]) throws -> [InputRole] {
        let (monitor, taps) = try startedMonitor(StubInputSourceService(sources: makeSwitchSources()))
        defer { monitor.stop() }
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        for (type, event) in events {
            XCTAssertTrue(taps.pointer.isOn)
            XCTAssertTrue(whatGoesOn(from: taps, type, event) === event)
        }
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        return roles
    }

    func testMouseDownMonitorsCancelPendingOneShotModifier() throws {
        for type in [CGEventType.leftMouseDown, .rightMouseDown, .otherMouseDown] {
            XCTAssertEqual(try rolesOfATap(with: [(type, makeClick(type))]), [])
        }
    }

    func testScrollCancelsPendingOneShotModifier() throws {
        XCTAssertEqual(try rolesOfATap(with: [(.scrollWheel, makeScrollEvent(deltaY: 4))]), [])
    }

    func testScrollMomentumAndMotionlessTouchesDoNotCancelOneShotModifier() throws {
        let roles = try rolesOfATap(with: [
            (.scrollWheel, makeScrollEvent(deltaY: 4, momentumPhase: .continuous)),
            (.scrollWheel, makeScrollEvent(deltaY: 0)),
        ])
        XCTAssertEqual(roles, [.english])
    }

    /// macOS can turn the tap for clicks off by itself, and then one may have gone by.
    func testATapThatClicksMayHaveBeenMissedInDoesNotCount() throws {
        XCTAssertEqual(try rolesOfATap(with: [(.tapDisabledByTimeout, makeClick(.leftMouseDown))]), [])
    }

    func testModifierHeldPastTheHoldCapDoesNotSwitch() {
        var clock: TimeInterval = 100
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: inputSources, now: { clock })
        var switchedRoles: [InputRole] = []
        monitor.onSwitch = { role, _ in switchedRoles.append(role) }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        clock += TapTiming.maximumTapHold + 0.1
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        XCTAssertEqual(switchedRoles, [])

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        clock += 0.1
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        XCTAssertEqual(switchedRoles, [.english])
    }

    func testATriggersSwitchSaysWhenItWasPressedAndARestoreDoesNot() {
        var clock: TimeInterval = 100
        let sources = makeSwitchSources()
        let monitor = EventTapMonitor(config: .default, inputSources: StubInputSourceService(sources: sources), now: { clock })
        var pressedAt: [TimeInterval?] = []
        monitor.onSwitch = { [unowned monitor] _, _ in pressedAt.append(monitor.pendingTriggerAt) }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        clock = 100.1
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        clock = 100.5
        drainMainQueue()
        monitor.requestSwitch(to: sources[2], reportingAs: .chinese)
        drainMainQueue()

        XCTAssertEqual(pressedAt, [100.1, nil])
    }

    /// Whoever looks at what is in front when a trigger is pressed looks at the press, not at the
    /// switch, which a tap that waits for a second one asks for only later.
    func testAPressIsToldAtOnceAndDatesTheSwitchThatFollows() throws {
        var config = SwitcherConfig.default
        config.bindings.append(
            KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.japanese))
        )
        var clock: TimeInterval = 100
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()), now: { clock })
        let lookedAt = Recorded<TimeInterval>()
        var pressedAt: [TimeInterval?] = []
        monitor.onTriggerPress = { lookedAt.values.append($0) }
        monitor.onSwitch = { [unowned monitor] _, _ in pressedAt.append(monitor.pendingTriggerAt) }

        // Right Command has no double tap: its switch is asked for at the press.
        for (keyCode, time) in [(54, 100.1), (55, 200.1)] {
            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: keyCode, flags: [.maskCommand]))
            clock = time
            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: keyCode))
            XCTAssertEqual(lookedAt.values.last, time)
            clock = time + 0.4
            waitOutASecondTap(until: { pressedAt.count == lookedAt.values.count })
            clock = 200
        }

        XCTAssertEqual(lookedAt.values, [100.1, 200.1])
        XCTAssertEqual(pressedAt, [100.1, 200.1])
    }

    /// The panel a tap was made in closed before the wait for a second tap ended.
    func testAWaitingTapIsDroppedOnlyWhenItWasMadeInThePanelThatClosed() throws {
        var config = SwitcherConfig.default
        config.bindings.append(
            KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.japanese))
        )
        for (openedAfter, closedAfter, isDropped) in [(99.9, 100.2, true), (99.9, 100.1, false), (100.2, 100.3, false)] {
            var clock: TimeInterval = 100
            let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()), now: { clock })
            var switchedRoles: [InputRole] = []
            monitor.onSwitch = { role, _ in switchedRoles.append(role) }

            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
            clock = 100.1
            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
            monitor.dropWaitingTap(madeSince: openedAfter, before: closedAfter)
            waitOutASecondTap(until: { isDropped || !switchedRoles.isEmpty })

            XCTAssertEqual(switchedRoles, isDropped ? [] : [.english], "\(openedAfter) to \(closedAfter)")
        }
    }

    /// Left Command, tapped in the panel, may still be the first of two taps when Right Command goes down in
    /// the app underneath. That says at once that it was a single tap (B3): it switches first, for the
    /// panel, and Right Command after it, once, for the app. The closing finds nothing left to drop.
    func testAModifierHeldAsAWaitingTapIsDroppedStillActsOnce() throws {
        let result = try holding(54, asTheWaitingTapIsDropped: 100.2)
        XCTAssertEqual(result.roles, [.english, .chinese])
        XCTAssertEqual(result.roles.filter { $0 == .chinese }.count, 1)
        XCTAssertFalse(result.waitedBeforeTheDrop)
    }

    func testTheKeyOfADroppedTapStartsOverWithASingleTap() throws {
        let result = try holding(55, asTheWaitingTapIsDropped: 100.2)
        XCTAssertEqual(result.roles, [.english])
        XCTAssertTrue(result.waitedBeforeTheDrop)
    }

    /// Left Command, which has a single and a double tap, is tapped in a launcher panel. The panel closes,
    /// `keyCode` goes down in the app underneath, and only then does the panel's closing drop the tap.
    private func holding(
        _ keyCode: Int, asTheWaitingTapIsDropped droppedAt: TimeInterval
    ) throws -> (roles: [InputRole], waitedBeforeTheDrop: Bool) {
        var config = SwitcherConfig.default
        config.bindings.append(
            KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.japanese))
        )
        var clock: TimeInterval = 99.95
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()), now: { clock })
        var switchedRoles: [InputRole] = []
        monitor.onSwitch = { role, _ in switchedRoles.append(role) }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        clock = 100
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        clock = 100.13
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: keyCode, flags: [.maskCommand]))
        drainMainQueue()
        clock = droppedAt
        let waited = monitor.hasPendingSingleTapForTesting
        monitor.dropWaitingTap(madeSince: 99.9, before: 100.12)
        clock = droppedAt + 0.01
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: keyCode))
        waitOutASecondTap(until: { !switchedRoles.isEmpty })
        return (switchedRoles, waited)
    }

    /// The same moments, up to what App Memory makes of them: the panel's English must not be taken for the
    /// app underneath, whether it lands before the app hears that the panel has closed or after.
    func testAPanelsWaitingTapStaysInThePanelWhenAnotherTriggerFollowsInTheApp() throws {
        for isLateToLand in [false, true] {
            let sources = makeSwitchSources()
            let (abc, kana, pinyin) = (sources[0].id, sources[1].id, sources[2].id)
            let slots: [String: InputRole] = [abc: .english, kana: .japanese, pinyin: .chinese]
            func source(_ id: String) -> InputSourceInfo { sources.first { $0.id == id }! }
            var config = SwitcherConfig.default
            config.bindings.append(
                KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.japanese))
            )
            var clock: TimeInterval = 99
            let service = StubInputSourceService(sources: sources)
            let monitor = EventTapMonitor(config: config, inputSources: service, now: { clock })
            let settings = AppActivationSettings(remembersPerApp: true, slotIDs: Set(slots.values), launcherSlot: .chinese)
            let (app, panel) = ("com.tencent.xinWeChat", "com.raycast.macos")
            var front = app
            var tracker = AppMemoryTracker(ownAppID: "com.shunmei.cmd-ime", frontmostAppID: app, settings: settings)
            func context() -> AppMemoryContext {
                AppMemoryContext(
                    isOwnSwitchPending: monitor.isSwitchPending, isRestorePending: monitor.isSourceSwitchPending,
                    triggerPressedAt: monitor.pendingTriggerAt
                )
            }
            // What AppMemoryController does with a confirmed switch and with a panel that opens or closes.
            monitor.onSwitch = { _, source in
                if context().isTriggerPending {
                    tracker.triggerConfirmed(sourceID: source.id, actualFrontmostAppID: front, context: context())
                } else {
                    tracker.switchConfirmed(sourceID: source.id, context: context())
                }
            }
            func panelChanged(front now: String, changedAfter: TimeInterval) {
                front = now
                let restore = tracker.appActivated(
                    now, currentSourceID: try? service.currentInputSource()?.id, context: context(), panelChangedAfter: changedAfter,
                    slotOfSource: { slots[$0] }
                )
                switch restore {
                case .none: break
                case .select(let id): monitor.requestSwitch(to: source(id), reportingAs: slots[id])
                case .putBack(let id): monitor.requestSwitch(to: source(id), reportingAs: nil)
                case .selectSlot(let slot): monitor.requestSwitch(to: source(slots.first { $0.value == slot }!.key), reportingAs: slot)
                }
            }

            try service.selectInputSource(id: kana)
            tracker.sourceChanged(to: kana, context: AppMemoryContext())
            clock = 99.93
            panelChanged(front: panel, changedAfter: 99.9)
            drainMainQueue()
            clock = 99.95
            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
            clock = 100
            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
            clock = 100.13
            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))
            if !isLateToLand { drainMainQueue() }
            clock = 100.2
            if let openedAfter = tracker.panelOpenedAfter { monitor.dropWaitingTap(madeSince: openedAfter, before: 100.12) }
            panelChanged(front: app, changedAfter: 100.12)
            drainMainQueue()
            XCTAssertNotEqual(tracker.rememberedSources[app], abc, "the English was the panel's")
            clock = 100.21
            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54))
            drainMainQueue()

            XCTAssertEqual(service.selectedIDs.last, pinyin)
            XCTAssertEqual(tracker.rememberedSources[app], pinyin, "late to land: \(isLateToLand)")
        }
    }

    func testDoubleTapOnlyKeyWaitsLongerForTheSecondTapThanASharedKey() throws {
        let doubleTap = try ShortcutParser.parse("double-left-command")
        var doubleTapOnly = SwitcherConfig.default
        doubleTapOnly.bindings.removeAll { $0.trigger.kind == .oneShotModifier && $0.trigger.keyCode == 55 }
        doubleTapOnly.bindings.append(KeyBinding(trigger: doubleTap, action: .switchInputSource(.japanese)))
        var shared = SwitcherConfig.default
        shared.bindings.append(KeyBinding(trigger: doubleTap, action: .switchInputSource(.japanese)))

        for (config, window) in [
            (doubleTapOnly, TapTiming.doubleTapOnlyWindow),
            (shared, TapTiming.doubleTapWindow),
        ] {
            let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
            _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))

            let remaining = try XCTUnwrap(monitor.remainingWaitForTesting)
            XCTAssertEqual(remaining, window, accuracy: 0.05)
            monitor.stop()
        }
    }

    func testDoubleTapOnlyKeyAcceptsASecondTapAfterTheSharedWindow() throws {
        var config = SwitcherConfig.default
        config.bindings.removeAll { $0.trigger.kind == .oneShotModifier && $0.trigger.keyCode == 55 }
        config.bindings.append(KeyBinding(trigger: try ShortcutParser.parse("double-left-command"), action: .switchInputSource(.japanese)))
        var clock: TimeInterval = 100
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()), now: { clock })
        var switchedRoles: [InputRole] = []
        monitor.onSwitch = { role, _ in switchedRoles.append(role) }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        // Only the clock moves: on a busy machine the wait itself would run out meanwhile.
        clock += TapTiming.doubleTapWindow + 0.05
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()

        XCTAssertEqual(switchedRoles, [.japanese])
    }

    func testUnboundModifierShortcutDoesNotPoisonNextOneShotModifier() {
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: inputSources)
        var switchedRoles: [InputRole] = []
        monitor.onSwitch = { role, _ in
            switchedRoles.append(role)
        }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 58, flags: [.maskAlternate]))
        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])))
        XCTAssertNil(monitor.handleKeyUpForTesting(makeKeyboardEvent(keyCode: 38, keyDown: false)))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 58))
        drainMainQueue()

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()

        XCTAssertEqual(switchedRoles, [.japanese, .english])
        XCTAssertEqual(
            inputSources.selectedIDs,
            [
                "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese",
                "com.apple.keylayout.ABC",
            ]
        )
    }

    func testRightUnboundModifierShortcutDoesNotPoisonNextOneShotModifier() {
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: inputSources)
        var switchedRoles: [InputRole] = []
        monitor.onSwitch = { role, _ in
            switchedRoles.append(role)
        }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 61, flags: [.maskAlternate]))
        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])))
        XCTAssertNil(monitor.handleKeyUpForTesting(makeKeyboardEvent(keyCode: 38, keyDown: false)))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 61))
        drainMainQueue()

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54))
        drainMainQueue()

        XCTAssertEqual(switchedRoles, [.japanese, .chinese])
        XCTAssertEqual(
            inputSources.selectedIDs,
            [
                "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese",
                "com.apple.inputmethod.SCIM.ITABC",
            ]
        )
    }

    func testModifierChordStillCancelsOneShotAfterUnboundModifierShortcut() {
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: inputSources)
        var switchedRoles: [InputRole] = []
        monitor.onSwitch = { role, _ in
            switchedRoles.append(role)
        }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 58, flags: [.maskAlternate]))
        XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 38, flags: [.maskAlternate])))
        XCTAssertNil(monitor.handleKeyUpForTesting(makeKeyboardEvent(keyCode: 38, keyDown: false)))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 58))
        drainMainQueue()

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 8, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()

        XCTAssertEqual(switchedRoles, [.japanese])
        XCTAssertEqual(inputSources.selectedIDs, ["com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"])
    }

    func testRightCommandReleaseWhileLeftCommandHeldIsTrackedAsRelease() {
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: .default, inputSources: inputSources)
        var switchedRoles: [InputRole] = []
        monitor.onSwitch = { role, _ in
            switchedRoles.append(role)
        }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))

        // Aggregate .maskCommand stays set because left-command is still held.
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        XCTAssertEqual(switchedRoles, [])

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54))
        drainMainQueue()

        XCTAssertEqual(switchedRoles, [.chinese])
        XCTAssertEqual(inputSources.selectedIDs, ["com.apple.inputmethod.SCIM.ITABC"])
    }

    func testTapWhileOppositeCommandPhysicallyHeldIsChord() throws {
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        let (monitor, taps) = try startedMonitor(inputSources)
        defer { monitor.stop() }
        var switchedRoles: [InputRole] = []
        monitor.onSwitch = { role, _ in
            switchedRoles.append(role)
        }

        // Right-command held, a click cancels the pending one-shot, then left-command
        // is tapped while right-command is still physically down.
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))
        let click = makeClick(.leftMouseDown)
        XCTAssertTrue(whatGoesOn(from: taps, .leftMouseDown, click) === click)
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54))
        drainMainQueue()

        XCTAssertEqual(switchedRoles, [])
        XCTAssertEqual(inputSources.selectedIDs, [])
    }

    func testSwitchLeavesTapCallbackAndReportsOnlyAfterConfirmation() {
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        inputSources.unconfirmedReads["com.apple.keylayout.ABC"] = 1
        let monitor = EventTapMonitor(config: .default, inputSources: inputSources)
        let switched = expectation(description: "english confirmed")
        monitor.onSwitch = { role, source in
            XCTAssertTrue(Thread.isMainThread)
            XCTAssertEqual(role, .english)
            inputSources.log.append("onSwitch:\(source.id)")
            switched.fulfill()
        }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        // The tap callback returned without touching the input source service.
        XCTAssertEqual(inputSources.log, [])

        wait(for: [switched], timeout: 1)
        XCTAssertEqual(
            inputSources.log,
            [
                "select:com.apple.keylayout.ABC",
                "current:nil",
                "current:com.apple.keylayout.ABC",
                "onSwitch:com.apple.keylayout.ABC",
            ]
        )
    }

    func testNewerSwitchSupersedesPendingRetriesOfOlderSwitch() {
        let inputSources = StubInputSourceService(sources: makeSwitchSources())
        inputSources.unconfirmedReads["com.apple.keylayout.ABC"] = 1
        let monitor = EventTapMonitor(config: .default, inputSources: inputSources)
        var switchedRoles: [InputRole] = []
        let chineseSwitched = expectation(description: "chinese confirmed")
        let englishSwitched = expectation(description: "superseded english never reported")
        englishSwitched.isInverted = true
        monitor.onSwitch = { role, _ in
            switchedRoles.append(role)
            if role == .chinese {
                chineseSwitched.fulfill()
            } else {
                englishSwitched.fulfill()
            }
        }

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 55))
        drainMainQueue()
        // English was selected but not yet confirmed, so a retry is pending.
        XCTAssertEqual(inputSources.log, ["select:com.apple.keylayout.ABC", "current:nil"])

        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))
        _ = monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54))

        wait(for: [chineseSwitched], timeout: 1)
        // Well past the English retry delay: the stale retry must not reselect or report.
        wait(for: [englishSwitched], timeout: 0.2)
        XCTAssertEqual(switchedRoles, [.chinese])
        XCTAssertEqual(
            inputSources.selectedIDs,
            ["com.apple.keylayout.ABC", "com.apple.inputmethod.SCIM.ITABC"]
        )
    }

    func testSourceSwitchSelectsThatSourceAndReportsItsSlot() {
        let sources = makeSwitchSources()
        let service = StubInputSourceService(sources: sources)
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var reported: [(InputRole, String)] = []
        monitor.onSwitch = { role, source in reported.append((role, source.id)) }

        monitor.requestSwitch(to: sources[2], reportingAs: .chinese)
        drainMainQueue()

        XCTAssertEqual(service.selectedIDs, ["com.apple.inputmethod.SCIM.ITABC"])
        XCTAssertEqual(reported.map(\.0), [.chinese])
        XCTAssertEqual(reported.map(\.1), ["com.apple.inputmethod.SCIM.ITABC"])
    }

    func testSourceSwitchSelectsTheGivenSourceEvenWhenTheSlotMatchesAnother() {
        let shuangpin = InputSourceInfo(id: "com.apple.inputmethod.SCIM.Shuangpin", localizedName: "Shuangpin - Simplified", languages: ["zh-Hans"], isSelectCapable: true)
        let service = StubInputSourceService(sources: makeSwitchSources() + [shuangpin])
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var reported: [String] = []
        monitor.onSwitch = { _, source in reported.append(source.id) }

        monitor.requestSwitch(to: shuangpin, reportingAs: .chinese)
        drainMainQueue()

        XCTAssertEqual(service.selectedIDs, [shuangpin.id], "a restore selects what the user had, not the slot's best match")
        XCTAssertEqual(reported, [shuangpin.id])
    }

    func testSourceSwitchOutsideEverySlotSelectsWithoutReporting() {
        let other = InputSourceInfo(id: "com.apple.inputmethod.Korean.2SetKorean", localizedName: "2-Set Korean", languages: ["ko"], isSelectCapable: true)
        let service = StubInputSourceService(sources: makeSwitchSources() + [other])
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var reports = 0
        var silent: [String] = []
        monitor.onSwitch = { _, _ in reports += 1 }
        monitor.onSilentSwitch = { silent.append($0.id) }

        monitor.requestSwitch(to: other, reportingAs: nil)
        drainMainQueue()

        XCTAssertEqual(service.selectedIDs, [other.id])
        XCTAssertEqual(reports, 0)
        XCTAssertEqual(silent, [other.id], "the app still learns the change was its own")
    }

    func testSwitchStaysPendingUntilItIsConfirmed() {
        let sources = makeSwitchSources()
        let service = StubInputSourceService(sources: sources)
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        XCTAssertFalse(monitor.isSwitchPending)

        monitor.requestSwitch(to: sources[0], reportingAs: .english)
        XCTAssertTrue(monitor.isSwitchPending, "changes seen before the select runs are the switch's own")
        drainMainQueue()

        XCTAssertFalse(monitor.isSwitchPending)
    }

    func testSwitchStaysPendingThroughTheKanaPrelude() {
        let japanese = InputSourceInfo(id: "com.google.inputmethod.Japanese.base", localizedName: "Hiragana (Google)", languages: ["ja"], isSelectCapable: true)
        let service = StubInputSourceService(sources: makeSwitchSources() + [japanese])
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var kanaPosted = false
        monitor.switcher.postKana = { kanaPosted = true }

        monitor.requestSwitch(to: japanese, reportingAs: nil)
        drainMainQueue()
        XCTAssertTrue(kanaPosted)
        XCTAssertEqual(service.selectedIDs, [])
        XCTAssertTrue(monitor.isSwitchPending, "the source the Kana key brings in meanwhile is the switch's own step")
        drainSingleTapTimer(monitor)

        XCTAssertEqual(service.selectedIDs, [japanese.id])
        XCTAssertFalse(monitor.isSwitchPending)
    }

    func testOnlyASourceSwitchCountsAsAPendingRestore() {
        let sources = makeSwitchSources()
        let service = StubInputSourceService(sources: sources)
        let monitor = EventTapMonitor(config: .default, inputSources: service)

        monitor.requestSwitch(to: sources[2], reportingAs: .chinese)
        XCTAssertTrue(monitor.isSourceSwitchPending)
        tapLeftCommand(monitor)

        XCTAssertTrue(monitor.isSwitchPending)
        XCTAssertFalse(monitor.isSourceSwitchPending, "a trigger in flight must never be put back")
    }

    func testSwitchWithNoMatchingSourceIsNoLongerPending() {
        let monitor = EventTapMonitor(config: .default, inputSources: StubInputSourceService(sources: []))
        var messages: [String] = []
        monitor.switcher.onMessage = { messages.append($0) }

        tapLeftCommand(monitor)
        drainMainQueue()

        XCTAssertFalse(monitor.isSwitchPending)
        XCTAssertEqual(messages.last, "No input method matched this switch slot.")
    }

    func testFailedSourceSwitchEndsWithoutFallingBack() {
        let sources = makeSwitchSources()
        let service = StubInputSourceService(sources: sources)
        service.failingSelectIDs = [sources[2].id]
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        var messages: [String] = []
        monitor.switcher.onMessage = { messages.append($0) }

        monitor.requestSwitch(to: sources[2], reportingAs: .chinese)
        drainMainQueue()

        XCTAssertEqual(service.selectedIDs, [], "a concrete source has no fallback to try")
        XCTAssertFalse(monitor.isSwitchPending)
        XCTAssertEqual(messages.last?.hasPrefix("Could not select Pinyin - Simplified"), true)
    }

    func testTriggerSupersedesAPendingSourceSwitch() {
        let japanese = InputSourceInfo(id: "com.google.inputmethod.Japanese.base", localizedName: "Hiragana (Google)", languages: ["ja"], isSelectCapable: true)
        let service = StubInputSourceService(sources: makeSwitchSources() + [japanese])
        let monitor = EventTapMonitor(config: .default, inputSources: service)
        // The stub's nil current source stands in for a non-Japanese layout.
        var kanaPosted = false
        monitor.switcher.postKana = { kanaPosted = true }

        monitor.requestSwitch(to: japanese, reportingAs: nil)
        drainMainQueue()
        XCTAssertTrue(kanaPosted)
        XCTAssertEqual(service.selectedIDs, [], "the restore waits behind its Kana prelude")
        tapLeftCommand(monitor)
        drainSingleTapTimer(monitor)

        XCTAssertEqual(service.selectedIDs, ["com.apple.keylayout.ABC"], "the trigger pressed after a restore wins; the restore never selects")
    }

    func testPeekChordIsConsumedAndReportedWithoutSwitching() throws {
        let config = try SwitcherConfig.default.replacingPeekBinding(with: ShortcutParser.parse("option+p"))
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: config, inputSources: service)
        var peeks = 0
        monitor.onPeek = { peeks += 1 }

        let keyDown = makeKeyboardEvent(keyCode: 35, flags: [.maskAlternate])
        XCTAssertNil(monitor.handleKeyDownForTesting(keyDown), "a peek chord is consumed like any bound chord")
        XCTAssertEqual(peeks, 0, "reported after the tap callback returns, never inside it")
        drainMainQueue()

        XCTAssertEqual(peeks, 1)
        XCTAssertEqual(service.selectedIDs, [])
    }

    func testToggleSwitchesBetweenItsTwoSlots() throws {
        let config = try SwitcherConfig.default.replacingToggleBinding(with: ShortcutParser.parse("option+t"), slots: .english, .chinese)
        let service = StubInputSourceService(sources: makeSwitchSources())
        let monitor = EventTapMonitor(config: config, inputSources: service)
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }

        for _ in 0..<3 {
            XCTAssertNil(monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 17, flags: [.maskAlternate])), "a toggle chord is consumed")
            drainMainQueue()
        }

        XCTAssertEqual(roles, [.english, .chinese, .english], "nothing known goes to the first slot, then back and forth")
    }

    func testToggleFromAThirdSourceGoesToTheSlotUsedLast() throws {
        let config = try SwitcherConfig.default.replacingToggleBinding(with: ShortcutParser.parse("option+t"), slots: .english, .chinese)
        let sources = makeSwitchSources()
        let service = StubInputSourceService(sources: sources)
        let monitor = EventTapMonitor(config: config, inputSources: service)
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }

        monitor.requestSwitch(to: sources[2], reportingAs: .chinese)
        drainMainQueue()
        monitor.requestSwitch(to: sources[1], reportingAs: .japanese)
        drainMainQueue()
        _ = monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 17, flags: [.maskAlternate]))
        drainMainQueue()

        XCTAssertEqual(roles, [.chinese, .japanese, .chinese])
    }

    func testToggleCountsASourceAnEarlierSlotFallsBackToAsThatSlots() throws {
        // An earlier slot whose own source is gone falls back to ABC, so ABC belongs to it, not to
        // the Toggle's English: from there the Toggle goes to the one used last.
        var config = try SwitcherConfig.default.replacingToggleBinding(with: ShortcutParser.parse("option+t"), slots: .english, .chinese)
        let other = InputRole(rawValue: "other-english")
        config.slots.insert(SwitchSlot(id: other, name: "Other", tintHex: "#888888"), at: 0)
        config.inputSources[other.rawValue] = RoleInputSourcePreference(preferredIDs: ["com.example.missing"], fallbackLanguage: "en")
        let sources = makeSwitchSources()
        let service = StubInputSourceService(sources: sources)
        let monitor = EventTapMonitor(config: config, inputSources: service)
        var roles: [InputRole] = []
        monitor.onSwitch = { role, _ in roles.append(role) }

        monitor.requestSwitch(to: sources[0], reportingAs: .english)
        drainMainQueue()
        _ = monitor.handleKeyDownForTesting(makeKeyboardEvent(keyCode: 17, flags: [.maskAlternate]))
        drainMainQueue()

        XCTAssertEqual(roles, [.english, .english])
        XCTAssertEqual(service.selectedIDs.last, "com.apple.keylayout.ABC")
    }

    func testAutoSpacePostsASpaceBeforeTheFirstLetterAfterHan() {
        var config = SwitcherConfig.default
        config.autoSpaceBetweenChineseAndEnglish = true
        let service = StubInputSourceService(sources: makeSwitchSources())
        try? service.selectInputSource(id: "com.apple.inputmethod.SCIM.ITABC")  // the switch leaves another kind of source
        let monitor = EventTapMonitor(config: config, inputSources: service)
        monitor.characterBeforeCaret = { "中" }
        let posted = monitor.recordPosts()

        tapLeftCommand(monitor)
        drainMainQueue()
        monitor.waitForCaretReads()
        let first = makeTypedEvent(keyCode: 0, character: "a")
        XCTAssertNil(monitor.handleKeyDownForTesting(first), "the original key is swallowed and posted again after the space")
        let second = makeTypedEvent(keyCode: 0, character: "a")

        XCTAssertEqual(posted.values, [
            PostedEvent(keyCode: 49, isDown: true), PostedEvent(keyCode: 49, isDown: false), PostedEvent(keyCode: 0, isDown: true),
        ])
        XCTAssertTrue(monitor.handleKeyDownForTesting(second)?.takeUnretainedValue() === second, "only the first key gets a space")
    }

    func testAutoSpaceGoingIntoChinesePostsASpaceBeforeTheFirstPinyinLetterAfterEnglish() {
        var config = SwitcherConfig.default
        config.autoSpaceBetweenChineseAndEnglish = true
        let service = StubInputSourceService(sources: makeSwitchSources())
        try? service.selectInputSource(id: "com.apple.keylayout.ABC")  // the switch leaves another kind of source
        let monitor = EventTapMonitor(config: config, inputSources: service)
        monitor.characterBeforeCaret = { "s" }
        let posted = monitor.recordPosts()

        // Right Command is the Chinese slot (Pinyin) in the legacy defaults.
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54))
        drainMainQueue()
        monitor.waitForCaretReads()

        XCTAssertNil(monitor.handleKeyDownForTesting(makeTypedEvent(keyCode: 45, character: "n")))
        XCTAssertEqual(posted.values.map(\.keyCode), [49, 49, 45])
    }

    func testAutoSpaceStaysOffWhenTheSettingIsOffOrTheCaretFollowsNoHan() {
        for (enabled, before) in [(false, "中"), (true, "a"), (true, "，")] {
            var config = SwitcherConfig.default
            config.autoSpaceBetweenChineseAndEnglish = enabled
            let service = StubInputSourceService(sources: makeSwitchSources())
        try? service.selectInputSource(id: "com.apple.inputmethod.SCIM.ITABC")  // the switch leaves another kind of source
        let monitor = EventTapMonitor(config: config, inputSources: service)
            monitor.characterBeforeCaret = { before }
            var posted = 0
            monitor.post = { _ in posted += 1 }

            tapLeftCommand(monitor)
            drainMainQueue()
            monitor.waitForCaretReads()
            let key = makeTypedEvent(keyCode: 0, character: "a")

            XCTAssertTrue(monitor.handleKeyDownForTesting(key)?.takeUnretainedValue() === key)
            XCTAssertEqual(posted, 0)
        }
    }

    func testAutoSpaceIsDroppedByAClickOrAnAppSwitch() {
        var config = SwitcherConfig.default
        config.autoSpaceBetweenChineseAndEnglish = true
        let service = StubInputSourceService(sources: makeSwitchSources())
        try? service.selectInputSource(id: "com.apple.inputmethod.SCIM.ITABC")  // the switch leaves another kind of source
        let monitor = EventTapMonitor(config: config, inputSources: service)
        monitor.characterBeforeCaret = { "中" }
        var posted = 0
        monitor.post = { _ in posted += 1 }

        tapLeftCommand(monitor)
        drainMainQueue()
        monitor.waitForCaretReads()
        monitor.cancelAutoSpace()
        let key = makeTypedEvent(keyCode: 0, character: "a")

        XCTAssertTrue(monitor.handleKeyDownForTesting(key)?.takeUnretainedValue() === key)
        XCTAssertEqual(posted, 0)
    }

    func testAutoSpaceNeverTakesAKeyABindingAnswersTo() throws {
        var config = SwitcherConfig.default
        config.autoSpaceBetweenChineseAndEnglish = true
        config.bindings.append(KeyBinding(trigger: try ShortcutParser.parse("shift+a"), action: .switchInputSource(.chinese)))
        let service = StubInputSourceService(sources: makeSwitchSources())
        try? service.selectInputSource(id: "com.apple.inputmethod.SCIM.ITABC")
        let monitor = EventTapMonitor(config: config, inputSources: service)
        monitor.characterBeforeCaret = { "中" }
        var posted = 0
        monitor.post = { _ in posted += 1 }

        tapLeftCommand(monitor)
        drainMainQueue()
        monitor.waitForCaretReads()
        let shiftA = makeTypedEvent(keyCode: 0, character: "A")
        shiftA.flags = [.maskShift]
        XCTAssertNil(monitor.handleKeyDownForTesting(shiftA), "the trigger is consumed")
        drainMainQueue()

        XCTAssertEqual(posted, 0)
        XCTAssertEqual(service.selectedIDs.last, "com.apple.inputmethod.SCIM.ITABC")
        // The English switch's space is gone, and the Chinese switch the binding made asks for none after Han.
        monitor.waitForCaretReads()
        XCTAssertTrue(isPassedOn(makeTypedEvent(keyCode: 0, character: "a"), by: monitor.handleKeyDownForTesting))
        XCTAssertEqual(posted, 0)
    }

    func testAutoSpaceEndsWhenTheSettingTurnsOffRecordingStartsOrAnotherSwitchIsRequested() {
        var config = SwitcherConfig.default
        config.autoSpaceBetweenChineseAndEnglish = true
        for interruption in 0..<3 {
            let service = StubInputSourceService(sources: makeSwitchSources())
        try? service.selectInputSource(id: "com.apple.inputmethod.SCIM.ITABC")  // the switch leaves another kind of source
        let monitor = EventTapMonitor(config: config, inputSources: service)
            monitor.characterBeforeCaret = { "中" }
            tapLeftCommand(monitor)
            drainMainQueue()
            monitor.waitForCaretReads()
            XCTAssertNotNil(monitor.arbiter.watchesPointer(from: 0), "a space is to come, which a click would cancel")

            switch interruption {
            case 0:
                var off = config
                off.autoSpaceBetweenChineseAndEnglish = false
                monitor.updateConfig(off)
            case 1:
                monitor.isCapturingShortcut = true
            default:
                monitor.requestSwitch(to: makeSwitchSources()[1], reportingAs: nil)
            }

            XCTAssertNil(monitor.arbiter.watchesPointer(from: 0), "interruption \(interruption)")
            monitor.isCapturingShortcut = false
            XCTAssertTrue(isPassedOn(makeTypedEvent(keyCode: 0, character: "a"), by: monitor.handleKeyDownForTesting))
        }
    }

    func testAutoSpaceDoesNotArmWhenTheTriggerReselectsTheSourceInFront() {
        // A Chinese trigger pressed while Chinese is in front: the character before the caret can be marked
        // pinyin, and a space would commit its candidate (review A2).
        var config = SwitcherConfig.default
        config.autoSpaceBetweenChineseAndEnglish = true
        let service = StubInputSourceService(sources: makeSwitchSources())
        try? service.selectInputSource(id: "com.apple.inputmethod.SCIM.ITABC")
        let monitor = EventTapMonitor(config: config, inputSources: service)
        monitor.characterBeforeCaret = { "i" }
        var posted = 0
        monitor.post = { _ in posted += 1 }

        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54, flags: [.maskCommand]))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 54))
        drainMainQueue()
        monitor.waitForCaretReads()
        let key = makeTypedEvent(keyCode: 4, character: "h")

        XCTAssertTrue(monitor.handleKeyDownForTesting(key)?.takeUnretainedValue() === key)
        XCTAssertEqual(posted, 0)
    }

    func testPeekOnAOneShotModifierFiresOnTheTap() throws {
        let config = try SwitcherConfig.default.replacingPeekBinding(with: ShortcutParser.parse("right-option"))
        let monitor = EventTapMonitor(config: config, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var peeks = 0
        monitor.onPeek = { peeks += 1 }

        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 61, flags: [.maskAlternate]))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 61))
        drainMainQueue()

        XCTAssertEqual(peeks, 1)
    }

    func testCapsLockKeyReportsOnlyRealToggles() {
        let monitor = EventTapMonitor(config: .default, inputSources: StubInputSourceService(sources: makeSwitchSources()))
        var reports: [Bool] = []
        monitor.onCapsLockChange = { reports.append($0) }

        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 57, flags: [.maskAlphaShift]))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 57))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 57))
        // Another key's event without the lock bit (a posted one, say) says nothing about the lock.
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 57, flags: [.maskAlphaShift]))
        monitor.handleFlagsChangedForTesting(makeKeyboardEvent(keyCode: 56, flags: [.maskShift]))
        drainMainQueue()

        XCTAssertEqual(reports, [false, true], "the first reading only seeds; an unchanged lock reports nothing")
    }

    /// Lets the wait for a second tap end. A busy machine ends it late, so this goes on until `isDone`,
    /// for at most five seconds more.
    private func waitOutASecondTap(until isDone: () -> Bool) {
        RunLoop.current.run(until: Date().addingTimeInterval(TapTiming.doubleTapWindow + 0.05))
        let end = Date(timeIntervalSinceNow: 5)
        while !isDone(), Date() < end {
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.01))
        }
        drainMainQueue()
    }

    private func drainMainQueue() {
        let drained = expectation(description: "main queue drained")
        DispatchQueue.main.async {
            drained.fulfill()
        }
        wait(for: [drained], timeout: 1)
    }
    #endif

    /// A listener that runs on the main run loop, and the taps it asked for.
    private func startedMonitor(_ inputSources: InputSourceService) throws -> (EventTapMonitor, FakeTaps) {
        let taps = FakeTaps()
        let switcher = InputSourceSwitcher(config: .default, inputSources: inputSources, postKana: nil)
        let monitor = EventTapMonitor(switcher: switcher, access: taps.access, loop: TapLoop(CFRunLoopGetMain()))
        try monitor.start()
        return (monitor, taps)
    }

    /// Hands a click or a scroll to what the listener registered for them, as macOS does, and says what goes on to the app.
    private func whatGoesOn(from taps: FakeTaps, _ type: CGEventType, _ event: CGEvent) -> CGEvent? {
        let reply = taps.pointer.send(type, event)
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
        return reply.event()
    }
}

private func makeClick(_ type: CGEventType) -> CGEvent {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: .zero, mouseButton: .left)!
}

private func makeScrollEvent(deltaY: Int32, momentumPhase: CGMomentumScrollPhase = .none) -> CGEvent {
    let event = CGEvent(
        scrollWheelEvent2Source: nil,
        units: .pixel,
        wheelCount: 1,
        wheel1: deltaY,
        wheel2: 0,
        wheel3: 0
    )!
    event.setIntegerValueField(.scrollWheelEventMomentumPhase, value: Int64(momentumPhase.rawValue))
    return event
}

private func makeKeyboardEvent(keyCode: Int, flags: CGEventFlags = [], keyDown: Bool = true) -> CGEvent {
    let event = CGEvent(
        keyboardEventSource: nil,
        virtualKey: CGKeyCode(keyCode),
        keyDown: keyDown
    )!
    event.flags = flags
    return event
}

private func makeTypedEvent(keyCode: Int, character: Character) -> CGEvent {
    let event = makeKeyboardEvent(keyCode: keyCode)
    var units = Array(String(character).utf16)
    event.keyboardSetUnicodeString(stringLength: units.count, unicodeString: &units)
    return event
}

private func makeSwitchSources() -> [InputSourceInfo] {
    [
        InputSourceInfo(
            id: "com.apple.keylayout.ABC",
            localizedName: "ABC",
            languages: ["en"],
            isSelectCapable: true
        ),
        InputSourceInfo(
            id: "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese",
            localizedName: "Hiragana",
            languages: ["ja"],
            isSelectCapable: true
        ),
        InputSourceInfo(
            id: "com.apple.inputmethod.SCIM.ITABC",
            localizedName: "Pinyin - Simplified",
            languages: ["zh-Hans"],
            isSelectCapable: true
        ),
    ]
}

private final class StubInputSourceService: InputSourceService {
    var sources: [InputSourceInfo]
    private(set) var listCallCount = 0
    private var selectedID: String?
    private(set) var selectedIDs: [String] = []
    /// Per id, how many `currentInputSource()` reads after selecting it still return nil.
    var unconfirmedReads: [String: Int] = [:]
    /// Ids whose selection throws, as TISSelectInputSource does for a source that went away.
    var failingSelectIDs: Set<String> = []
    var log: [String] = []

    init(sources: [InputSourceInfo] = []) {
        self.sources = sources
    }

    func listInputSources() throws -> [InputSourceInfo] {
        listCallCount += 1
        return sources
    }

    func currentInputSource() throws -> InputSourceInfo? {
        if let selectedID, let lag = unconfirmedReads[selectedID], lag > 0 {
            unconfirmedReads[selectedID] = lag - 1
            log.append("current:nil")
            return nil
        }
        let current = sources.first { $0.id == selectedID }
        log.append("current:\(current?.id ?? "nil")")
        return current
    }

    func selectInputSource(id: String) throws {
        if failingSelectIDs.contains(id) {
            throw NSError(domain: "StubInputSourceService", code: -50, userInfo: [NSLocalizedDescriptionKey: "selection refused"])
        }
        selectedID = id
        selectedIDs.append(id)
        log.append("select:\(id)")
    }
}
#endif
