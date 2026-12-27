import CmdimeCore
import XCTest
@testable import KeyboardSwitcherCore

/// Attempts of the reliability lab against a made-up Mac: no real key is sent and no source is switched. They go in
/// where keyboardctl lab does, through LabSession.
final class LabAttemptTests: XCTestCase {
    private enum Source {
        static let abc = "com.apple.keylayout.ABC"
        static let pinyin = "com.apple.inputmethod.SCIM.ITABC"
        static let japanese = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"
    }

    private final class Field {
        var text = ""
    }

    /// The focus, the keyboard, the input methods and a running CmdIME, in one.
    private final class FakeMac: LabDesktop, LabStage {
        /// The app hears a slot's trigger and selects its source. Off, it does nothing, as one whose event tap died.
        var appSwitches = true
        /// From the trigger on, the pinyin input method leaves its letters in the draft instead of a word.
        var leavesPinyinAfterTrigger = false
        private var leavesPinyin = false
        var bindings: [KeyBinding] = []
        var sourceOfSlot: [InputRole: String] = [:]

        private(set) var events: [LabKeyEvent] = []
        /// What was selected other than by the app.
        private(set) var selections: [String] = []
        var source = Source.abc
        /// Selecting changes nothing, as when the client does not follow the menu bar.
        var ignoresSelections = false
        /// The process that selects fails once this many selections went well.
        var selectionsBeforeFailure = Int.max
        private let field = Field()
        private let document: URL
        private var composing = ""

        init(document: URL) {
            self.document = document
        }

        private static let letters = [45: "n", 34: "i", 4: "h", 0: "a", 31: "o", 32: "u", 38: "j", 18: "1", 49: " ", 36: "\n"]

        func focus() -> LabFocus? {
            LabFocus(processID: 1, document: document, isTextArea: true, element: field)
        }
        func text(of element: AnyObject) -> String? { field.text }
        func setText(_ text: String, of element: AnyObject) -> Bool {
            field.text = text
            composing = ""
            return true
        }
        func wait(milliseconds: Int) {}

        func post(_ event: LabKeyEvent) {
            events.append(event)
            if event.kind == .modifier { leavesPinyin = leavesPinyinAfterTrigger }
            if appSwitches, let slot = slotSwitched(by: event), let id = sourceOfSlot[slot] {
                source = id
                return
            }
            guard event.kind == .key, event.isDown, event.flags == 0 else { return }
            press(event.keyCode)
        }

        private func slotSwitched(by event: LabKeyEvent) -> InputRole? {
            let before = events.dropLast().last
            return bindings.first { binding in
                let trigger = binding.trigger
                if trigger.kind == .oneShotModifier {
                    return !event.isDown && event.keyCode == trigger.keyCode && before?.keyCode == trigger.keyCode
                }
                // Option alone, on either side, is all these tests bind.
                return event.isDown && event.keyCode == trigger.keyCode && event.flags & 0x8_0000 != 0
            }?.action.role
        }

        private func press(_ keyCode: Int) {
            guard let letter = Self.letters[keyCode] else {
                composing = ""
                return
            }
            guard source != Source.abc else {
                field.text += letter
                return
            }
            let picks = source == Source.pinyin ? [" ", "1"] : [" ", "\n"]
            guard picks.contains(letter) else {
                composing += letter
                if leavesPinyin, source == Source.pinyin { field.text += letter }
                return
            }
            if leavesPinyin, source == Source.pinyin { return }
            field.text += composing.isEmpty ? "" : source == Source.pinyin ? "你好" : "あいう"
            composing = ""
        }

        func select(_ sourceID: String) throws {
            guard selections.count < selectionsBeforeFailure else {
                throw LabStop.notSelected(source: sourceID, reason: "it ended with code 3.")
            }
            selections.append(sourceID)
            if !ignoresSelections { source = sourceID }
        }
        func currentSource() -> InputSourceInfo? {
            InputSourceInfo(id: source, localizedName: source, languages: [], isSelectCapable: true)
        }
        func recipes() -> [ActivationRecipe] { [] }
        func bringToFront(_ bundleID: String) -> Bool { true }
        func reactivateClient() {}
        func settle(milliseconds: Int) {}
    }

    private let draft = URL(fileURLWithPath: "/tmp/cmd-ime-lab-test/cmd-ime-lab.txt")
    private let sources = [(Source.abc, "en"), (Source.pinyin, "zh-Hans"), (Source.japanese, "ja")].map {
        InputSourceInfo(id: $0.0, localizedName: $0.0, languages: [$0.1], isSelectCapable: true)
    }

    private func mac(_ config: SwitcherConfig) -> FakeMac {
        let mac = FakeMac(document: draft)
        mac.bindings = config.bindings
        mac.sourceOfSlot = InputSourceMatcher.bestMatches(sources: sources, config: config).mapValues(\.id)
        return mac
    }

    private func session(
        on mac: FakeMac, config: SwitcherConfig = .default, _ change: (inout LabOptions) -> Void = { _ in }
    ) throws -> LabSession {
        var options = LabOptions()
        options.attempts = 1
        change(&options)
        return LabSession(
            config: config, sources: sources, options: options, typist: try LabTypist(confirming: draft, on: mac), stage: mac
        )
    }

    /// One attempt at a slot.
    private func attempt(
        _ role: InputRole, on mac: FakeMac, config: SwitcherConfig = .default, _ change: (inout LabOptions) -> Void = { _ in }
    ) throws -> LabSlotResult {
        try XCTUnwrap(try session(on: mac, config: config, change).run(try XCTUnwrap(config.slot(role))))
    }

    private func record(
        _ role: InputRole, on mac: FakeMac, config: SwitcherConfig = .default, _ change: (inout LabOptions) -> Void = { _ in }
    ) throws -> LabRecord {
        try XCTUnwrap(try attempt(role, on: mac, config: config, change).records.first)
    }

    // MARK: - What makes a pass

    func testASlotWithAChordIsSwitchedWithThatChord() throws {
        let mac = mac(.default)
        let record = try record(.japanese, on: mac)

        XCTAssertEqual(record.plan.route, .app)
        XCTAssertEqual(record.plan.gesture, "left-option+j")
        XCTAssertEqual(record.verdict, .pass)
        XCTAssertFalse(mac.selections.contains(Source.japanese), "the lab leaves the switch to the app")
        let held: UInt64 = 0x8_0020
        XCTAssertEqual(mac.events.filter { $0.keyCode == 58 || $0.keyCode == 38 }, [
            LabKeyEvent(keyCode: 58, isDown: true, flags: held, kind: .modifier),
            LabKeyEvent(keyCode: 38, isDown: true, flags: held),
            LabKeyEvent(keyCode: 38, isDown: false, flags: held),
            LabKeyEvent(keyCode: 58, isDown: false, flags: 0, kind: .modifier),
        ])

        var rightHand = SwitcherConfig.default
        rightHand.bindings = [KeyBinding(
            trigger: KeyTrigger(kind: .keyPress, keyCode: 38, keyName: "j", modifiers: [.option]).requiringSides([.option: .right]),
            action: .switchInputSource(.japanese)
        )]
        let right = self.mac(rightHand)
        XCTAssertEqual(try self.record(.japanese, on: right, config: rightHand).plan.gesture, "right-option+j")
        XCTAssertTrue(right.events.contains(LabKeyEvent(keyCode: 61, isDown: true, flags: 0x8_0040, kind: .modifier)))

        mac.appSwitches = false
        XCTAssertNotEqual(try self.record(.japanese, on: mac).verdict, .pass, "the chord did nothing")
    }

    func testASlotOnABCStartsFromAnotherSource() throws {
        let mac = mac(.default)
        let record = try record(.english, on: mac)

        XCTAssertEqual(record.plan.start.source.id, Source.pinyin)
        XCTAssertFalse(record.plan.startsFromTarget)
        XCTAssertEqual(record.verdict, .pass)
        XCTAssertEqual(record.typedText, "nihao1")

        mac.appSwitches = false
        let failed = try self.record(.english, on: mac)
        XCTAssertEqual(failed.verdict, .fail(.producedWrongScript))
        XCTAssertFalse(failed.outcome.matched)
    }

    func testPinyinLeftAsItIsDoesNotCountAsABC() throws {
        let mac = mac(.default)
        mac.appSwitches = false
        mac.leavesPinyinAfterTrigger = true
        let record = try record(.english, on: mac)

        XCTAssertEqual(record.typedText, "nihao")
        XCTAssertEqual(record.verdict, .fail(.leftComposing))
        XCTAssertFalse(record.outcome.matched)
        XCTAssertEqual(record.outcome.expectedText, "nihao1")
    }

    func testASlotWithoutATriggerDoesNotCountAsThroughTheApp() throws {
        var config = SwitcherConfig.default
        config.bindings = []
        let mac = mac(config)
        let result = try attempt(.chinese, on: mac, config: config)
        let record = try XCTUnwrap(result.records.first)

        XCTAssertEqual(record.plan.route, .direct)
        XCTAssertNil(record.plan.gesture)
        XCTAssertEqual(record.typedText, "你好")
        XCTAssertTrue(record.outcome.matched)
        XCTAssertEqual(record.verdict, .notThroughApp(reason: "the lab selected the source itself"))
        XCTAssertFalse(result.passed)
        XCTAssertFalse(result.isJudged)
        XCTAssertEqual(LabRunShape(verdicts: result.verdicts).attempts, 0)
    }

    // MARK: - How an attempt is carried out

    func testAVoidAttemptIsRepeatedAndCountedOnce() throws {
        let mac = mac(.default)
        // The client keeps the source it had, so the plain layout the attempt starts in gives no letter.
        mac.ignoresSelections = true
        mac.source = Source.pinyin
        let record = try record(.chinese, on: mac)

        guard case .void = record.verdict else { return XCTFail("\(record.verdict)") }
        XCTAssertEqual(record.tries, 3)
    }

    func testASlotTheAppHasNoPartInIsNotCountedEvenWhenItsAttemptsAreVoid() throws {
        var config = SwitcherConfig.default
        config.bindings = []
        let mac = mac(config)
        mac.ignoresSelections = true
        mac.source = Source.pinyin
        let result = try attempt(.chinese, on: mac, config: config)

        guard case .void? = result.verdicts.first else { return XCTFail("\(result.verdicts)") }
        XCTAssertFalse(result.isJudged)
    }

    func testASelectionThatFailedStopsTheRun() throws {
        let slot = try XCTUnwrap(SwitcherConfig.default.slot(.chinese))
        let atTheStart = mac(.default)
        atTheStart.selectionsBeforeFailure = 0
        let stop = LabStop.notSelected(source: Source.abc, reason: "it ended with code 3.")
        XCTAssertThrowsError(try session(on: atTheStart).run(slot)) { XCTAssertEqual($0 as? LabStop, stop) }
        XCTAssertFalse(atTheStart.events.contains { $0.kind == .modifier }, "no trigger after a failed selection")

        let inTheOtherApp = mac(.default)
        inTheOtherApp.selectionsBeforeFailure = 1
        XCTAssertThrowsError(try session(on: inTheOtherApp) { $0.awayBundleID = "com.example.other" }.run(slot)) {
            XCTAssertEqual($0 as? LabStop, stop)
        }
        XCTAssertTrue(inTheOtherApp.events.contains { $0.kind == .modifier })
    }

    // MARK: - The report as JSON

    private var printed: [String] = []

    /// Runs the lab and keeps what it prints in `printed`.
    @discardableResult
    private func report(attemptsPerSlot: Int = 1, _ run: (inout LabReport) throws -> Void) throws -> LabReport {
        printed = []
        return try LabReport(
            attemptsPerSlot: attemptsPerSlot, client: "TextEdit", macOS: "15", print: { self.printed.append($0) }, of: run
        )
    }

    private func printedLines() throws -> [[String: Any]] {
        try printed.map { text in
            XCTAssertFalse(text.contains("\n"))
            return try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any])
        }
    }

    private func slot(_ role: InputRole) throws -> SwitchSlot {
        try XCTUnwrap(SwitcherConfig.default.slot(role))
    }

    func testAnAttemptIsOneLineOfJSONWithEveryKey() throws {
        try report { try $0.measure([slot(.chinese)], in: session(on: mac(.default))) }
        let passed = try XCTUnwrap(try printedLines().first)
        XCTAssertEqual(Set(passed.keys), [
            "kind", "slot", "name", "source", "attempt", "tries", "route", "trigger", "gesture", "start", "start_is_target",
            "verdict", "reason", "matched", "expected_text", "typed_text", "reported", "client", "macos",
        ])
        XCTAssertEqual(passed["kind"] as? String, "attempt")
        XCTAssertEqual(passed["route"] as? String, "app")
        XCTAssertEqual(passed["start_is_target"] as? Bool, false)
        XCTAssertEqual(passed["matched"] as? Bool, true)
        XCTAssertEqual(passed["typed_text"] as? String, "你好")
        XCTAssertEqual(passed["expected_text"] as? String, "你好")
        XCTAssertEqual(passed["verdict"] as? String, "pass")
        XCTAssertTrue(passed["reason"] is NSNull)

        let broken = mac(.default)
        broken.appSwitches = false
        try report { try $0.measure([slot(.chinese)], in: session(on: broken)) }
        let failed = try XCTUnwrap(try printedLines().first)
        XCTAssertEqual(failed["verdict"] as? String, "fail")
        XCTAssertEqual(failed["matched"] as? Bool, false)
        XCTAssertEqual(failed["typed_text"] as? String, "nihao ")
        XCTAssertEqual(failed["expected_text"] as? String, "你好")
    }

    /// What 0.18.4 gave as one object: the slots under the names they had there, and the run after them.
    func testEachSlotFollowsItsAttemptsAndTheRunIsLast() throws {
        let broken = mac(.default)
        broken.appSwitches = false
        var withoutTriggers = SwitcherConfig.default
        withoutTriggers.bindings = []
        let results = try report(attemptsPerSlot: 2) { report in
            try report.measure([slot(.chinese)], in: session(on: mac(.default)) { $0.attempts = 2 })
            try report.measure([slot(.japanese)], in: session(on: broken) { $0.attempts = 2 })
            try report.measure(
                [slot(.chinese)], in: session(on: mac(withoutTriggers), config: withoutTriggers) { $0.attempts = 2 }
            )
        }.results
        let lines = try printedLines()

        XCTAssertEqual(lines.map { $0["kind"] as? String }, [
            "attempt", "attempt", "slot", "attempt", "attempt", "slot", "attempt", "attempt", "slot", "run",
        ])
        XCTAssertEqual(lines.prefix(2).map { $0["attempt"] as? Int }, [1, 2])

        let slots = lines.filter { $0["kind"] as? String == "slot" }
        for (slot, result) in zip(slots, results) {
            XCTAssertEqual(Set(slot.keys), [
                "kind", "slot", "name", "sourceID", "trigger", "verdicts", "run", "attempts", "failures",
                "longestFailureStreak", "longestPassStreak", "shape", "notes",
            ])
            XCTAssertEqual(slot["slot"] as? String, result.slot.id.rawValue)
            XCTAssertEqual(slot["name"] as? String, result.slot.name)
            XCTAssertEqual(slot["sourceID"] as? String, result.plan.target.id)
            XCTAssertEqual(slot["trigger"] as? String, result.plan.trigger)
            XCTAssertEqual(slot["notes"] as? [String], result.records.map(\.note))
            XCTAssertEqual(slot["shape"] as? String, LabRunShape(verdicts: result.verdicts).clustering.summary)
        }
        XCTAssertEqual(slots.map { $0["run"] as? String }, ["..", "xx", "~~"])
        XCTAssertEqual(slots.map { $0["attempts"] as? Int }, [2, 2, 0])
        XCTAssertEqual(slots.map { $0["failures"] as? Int }, [0, 2, 0])
        XCTAssertEqual(slots.map { $0["longestFailureStreak"] as? Int }, [0, 2, 0])
        XCTAssertEqual(slots.map { $0["longestPassStreak"] as? Int }, [2, 0, 0])
        let failure = try XCTUnwrap(lines.compactMap { $0["reason"] as? String }.first)
        let reason = "not through the app: the lab selected the source itself"
        XCTAssertEqual(slots.map { $0["verdicts"] as? [String] }, [
            ["pass", "pass"], ["FAIL: \(failure)", "FAIL: \(failure)"], [reason, reason],
        ])

        let run = try XCTUnwrap(lines.last)
        XCTAssertEqual(Set(run.keys), ["kind", "client", "macOS", "attemptsPerSlot", "passed", "judged", "stopped"])
        XCTAssertTrue(run["stopped"] is NSNull)
        XCTAssertEqual(run["client"] as? String, "TextEdit")
        XCTAssertEqual(run["macOS"] as? String, "15")
        XCTAssertEqual(run["attemptsPerSlot"] as? Int, 2)
        XCTAssertEqual(run["passed"] as? Int, 1)
        XCTAssertEqual(run["judged"] as? Int, 2)
    }

    func testAnAttemptIsPrintedBeforeTheNextOneBegins() throws {
        let mac = mac(.default)
        var typedByThen: [Int] = []
        _ = try LabReport(
            attemptsPerSlot: 2, client: "TextEdit", macOS: "15", print: { _ in typedByThen.append(mac.events.count) }
        ) { try $0.measure([slot(.chinese)], in: session(on: mac) { $0.attempts = 2 }) }

        guard typedByThen.count == 4 else {
            return XCTFail("two attempts, their slot and the run, not \(typedByThen.count) lines")
        }
        XCTAssertGreaterThan(typedByThen[0], 0)
        XCTAssertGreaterThan(typedByThen[1], typedByThen[0])
        XCTAssertEqual(typedByThen[2], typedByThen[1])
    }

    func testARunThatStopsHasPrintedWhatItMeasuredAndSaysWhy() throws {
        let mac = mac(.default)
        // One selection an attempt: the first slot goes well, and so does the first attempt at the second.
        mac.selectionsBeforeFailure = 3
        let stop = LabStop.notSelected(source: Source.abc, reason: "it ended with code 3.")
        XCTAssertThrowsError(try report(attemptsPerSlot: 2) {
            try $0.measure([slot(.chinese), slot(.japanese), slot(.english)], in: session(on: mac) { $0.attempts = 2 })
        }) { XCTAssertEqual($0 as? LabStop, stop) }

        let lines = try printedLines()
        XCTAssertEqual(lines.map { $0["kind"] as? String }, ["attempt", "attempt", "slot", "attempt", "run"])
        let second = try XCTUnwrap(lines.last { $0["kind"] as? String == "attempt" })
        XCTAssertEqual(second["slot"] as? String, "japanese")
        XCTAssertEqual(second["verdict"] as? String, "pass")
        let run = try XCTUnwrap(lines.last)
        XCTAssertEqual(run["stopped"] as? String, stop.message(client: "TextEdit"))
        XCTAssertEqual(run["judged"] as? Int, 1, "a slot counts once all its attempts are done")
        XCTAssertEqual(run["passed"] as? Int, 1)
    }

    func testARunThatNeverBeganSaysWhyToo() throws {
        XCTAssertThrowsError(try report { _ in throw LabStop.draftNotConfirmed })
        XCTAssertEqual(try printedLines().map { $0["stopped"] as? String }, [LabStop.draftNotConfirmed.message(client: "TextEdit")])

        let other = CocoaError(.fileWriteOutOfSpace)
        XCTAssertThrowsError(try report { _ in throw other })
        XCTAssertEqual(try printedLines().map { $0["stopped"] as? String }, [other.localizedDescription])
        XCTAssertEqual(try printedLines().first?["kind"] as? String, "run")
    }

    #if DEBUG
    /// A question the lab has for the core, and how a run comes to ask it.
    private struct Question {
        let name: String
        /// Runs do not ask it, or only the first one of a process does: the test asks it where its slot begins.
        var isAskedByTheTest = false
        /// Nothing is left to type in its slot once it is asked, or cannot be answered.
        var endsItsSlot = false
        var appSwitches = true
        var options: (inout LabOptions) -> Void = { _ in }
    }

    private let questions = [
        Question(name: "lab.plan", endsItsSlot: true),
        Question(name: "lab.outcome"),
        Question(name: "lab.modifierFlags") { $0.warmupModifierKeyCode = 56 },
        Question(name: "lab.latinMode") { $0.leavesLatinMode = true },
        Question(name: "lab.isLatinMode") { $0.leavesLatinMode = true },
        Question(name: "lab.failureMessage", appSwitches: false),
        Question(name: "lab.runShape", endsItsSlot: true),
        Question(name: "lab.clusteringSummary", endsItsSlot: true),
        Question(name: "lab.tables", isAskedByTheTest: true),
        Question(name: "lab.expectation", isAskedByTheTest: true),
        Question(name: "lab.accepts", isAskedByTheTest: true),
        Question(name: "lab.judge", isAskedByTheTest: true),
        Question(name: "lab.knownIssue", isAskedByTheTest: true),
    ]

    /// Has the core crash once, at the next question of that name, and answer every one after it.
    private final class OneCrash: @unchecked Sendable {
        var name: String?
        var onCrash: () -> Void = {}

        func answer(to question: String) -> Data? {
            guard question == name else { return nil }
            name = nil
            onCrash()
            return CoreFaults.crash
        }
    }

    /// Two attempts at each of two slots. The question fails in the one after `slotsBefore`, or not at all.
    private func run(_ question: Question, failingAfter slotsBefore: Int?) throws -> (all: Int, atTheCrash: (keys: Int, lines: Int)?) {
        let mac = mac(.default)
        mac.appSwitches = question.appSwitches
        let crash = OneCrash()
        var atTheCrash: (Int, Int)?
        crash.onCrash = { atTheCrash = (mac.events.count, self.printed.count) }
        var slotsOver = 0
        func slotBegins() {
            guard slotsOver == slotsBefore else { return }
            crash.name = question.name
            if question.isAskedByTheTest { _ = try? Core.askOrThrow(question.name, as: Bool.self) }
        }

        printed = []
        try inAProcessOfItsOwn {
            try CoreFaults.$standIn.withValue({ crash.answer(to: $0) }) {
                let run = {
                    try LabReport(attemptsPerSlot: 2, client: "TextEdit", macOS: "15", print: {
                        self.printed.append($0)
                        guard $0.contains(#""kind":"slot""#) else { return }
                        slotsOver += 1
                        slotBegins()
                    }) {
                        slotBegins()
                        try $0.measure([self.slot(.chinese), self.slot(.japanese)], in: self.session(on: mac) {
                            $0.attempts = 2
                            question.options(&$0)
                        })
                    }
                }
                guard slotsBefore != nil else { return _ = try run() }
                XCTAssertThrowsError(try run(), question.name) {
                    XCTAssertEqual($0 as? CoreFault, CoreFault(function: question.name, reason: "crashed"))
                }
            }
        }
        let down = mac.events.reduce(into: Set<Int>()) { down, key in
            if key.isDown { down.insert(key.keyCode) } else { down.remove(key.keyCode) }
        }
        XCTAssertEqual(down, [], "\(question.name): a key is still down")
        return (mac.events.count, atTheCrash)
    }

    func testARunOnACoreThatFailsStopsAndSaysWhy() throws {
        XCTAssertEqual(try questionsInTheSource(), Set(questions.map(\.name)), "every question the lab has is in the table")
        for question in questions {
            let keysOfAWholeRun = try run(question, failingAfter: nil).all
            for slotsBefore in [0, 1] {
                let what = "\(question.name) in slot \(slotsBefore + 1)"
                let (keys, crash) = try run(question, failingAfter: slotsBefore)
                let atTheCrash = try XCTUnwrap(crash, what)
                XCTAssertEqual(keys, atTheCrash.keys, "\(what): no key after it")
                if slotsBefore == 0 || !question.endsItsSlot {
                    XCTAssertLessThan(atTheCrash.keys, keysOfAWholeRun, "\(what): there were keys left to send")
                }

                let lines = try printedLines()
                XCTAssertEqual(lines.count, atTheCrash.lines + 1, "\(what): only the last line comes after it")
                XCTAssertEqual(lines.last?["kind"] as? String, "run", what)
                XCTAssertEqual(lines.last?["stopped"] as? String, "CmdIME ran into an internal error (\(question.name): crashed).", what)
                XCTAssertEqual(lines.last?["judged"] as? Int, slotsBefore, "\(what): the slot it failed in does not count")
            }
        }
    }

    func testWhatTheCoreFailedAtIsWhyARunStoppedWhateverCameAfterIt() throws {
        let mac = mac(.default)
        mac.selectionsBeforeFailure = 0
        let fault = CoreFault(function: "recipe.plan", reason: "crashed")
        try whileTheCoreCrashes(on: fault.function) {
            XCTAssertThrowsError(try report { try $0.measure([slot(.chinese)], in: session(on: mac)) }) {
                XCTAssertEqual($0 as? CoreFault, fault)
            }
        }
        XCTAssertEqual(try printedLines().map { $0["stopped"] as? String }, ["CmdIME ran into an internal error (\(fault.cause))."])
    }

    /// Every name of a question about the lab in the source, so that a new one is missed in the table above.
    private func questionsInTheSource() throws -> Set<String> {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let files = try XCTUnwrap(FileManager.default.enumerator(at: root.appendingPathComponent("Sources"), includingPropertiesForKeys: nil))
        return try files.compactMap { $0 as? URL }.filter { $0.pathExtension == "swift" }.reduce(into: []) { names, file in
            names.formUnion(try String(contentsOf: file, encoding: .utf8).split(separator: "\"").filter { $0.hasPrefix("lab.") }.map(String.init))
        }
    }
    #endif

    func testASlotThatNoInstalledSourceStandsForIsLeftOutOfARunThatEndsWell() throws {
        let mac = mac(.default)
        let options = LabOptions()
        let session = LabSession(
            config: .default, sources: sources.filter { $0.id != Source.japanese }, options: options,
            typist: try LabTypist(confirming: draft, on: mac), stage: mac
        )
        try report { try $0.measure([slot(.japanese), slot(.chinese)], in: session) }

        let lines = try printedLines()
        XCTAssertEqual(Set(lines.compactMap { $0["slot"] as? String }), ["chinese"])
        XCTAssertEqual(lines.last?["judged"] as? Int, 1)
        XCTAssertTrue(lines.last?["stopped"] is NSNull)
    }
}
