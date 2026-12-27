import Foundation

/// What an attempt needs from the machine besides the focus and the keys, which are LabTypist's.
public protocol LabStage {
    /// Selects from another process and sends no key. Throws `LabStop.notSelected` when that failed: an attempt
    /// made anyway would judge a source nobody selected.
    func select(_ sourceID: String) throws
    func currentSource() -> InputSourceInfo?
    func recipes() -> [ActivationRecipe]
    /// Activates an app and waits for it. False when it did not come to the front.
    func bringToFront(_ bundleID: String) -> Bool
    func reactivateClient()
    func settle(milliseconds: Int)
}

/// How a run of the lab is carried out, from its command line.
public struct LabOptions: Sendable {
    public var attempts = 2
    public var settleMs = 400
    /// Pause between the baseline check and the trigger. Raising it tells a switch that needs
    /// time to settle apart from one that fails however long you wait.
    public var restMs = 0
    /// Ignores the slot's trigger and selects the source directly, which tells a fault in the
    /// event-tap path apart from one in the selection itself.
    public var forcesDirect = false
    /// Skips the baseline keys. Only for diagnosing the lab itself: without them an attempt
    /// cannot tell a previous input method still attached to the client from a real failure.
    public var skipsBaseline = false
    /// Selects the source once more this many milliseconds after the switch, to test whether a
    /// second selection makes an input method that did not attach the first time attach.
    public var reselectMs = 0
    /// Re-activates the client after the switch. macism reports that a selection can stay on the
    /// menu bar without reaching the focused client until something re-activates it.
    public var refocuses = false
    /// Sends one key the input method is expected to ignore before the real keys, the way the
    /// Kana prelude does for Google Japanese Input, to see whether that makes it attach.
    public var warmupKeyCode = 0
    /// Taps a modifier instead of a plain key as the warm-up: a modifier carries no text and no
    /// meaning in a document, so it is the candidate a real recipe could ship.
    public var warmupModifierKeyCode = 0
    /// Leaves the input method under test in its own latin mode before each switch, so the switch
    /// has to bring it back to composing. Measured on a real machine 2026-09-24: azooKey selected
    /// while in alphanumeric mode typed latin, and a lab that never set that state missed it.
    public var leavesLatinMode = false
    public var clientBundleID = ""
    public var clientName = ""
    /// Checks App Memory: after each switch, go to this app, change the source there, and come
    /// back. The running CmdIME has to bring the slot's source back before anything is typed.
    public var awayBundleID: String?

    public init() {}
}

/// One attempt at a slot, as the report gives it.
public struct LabRecord: Equatable, Sendable {
    public let plan: LabPlan
    public let outcome: LabPlan.Outcome
    public let typedText: String
    /// What the system said the source was after the switch. Context for a failure: it separates a trigger that
    /// was never recognised from one that switched and still typed latin.
    public let reportedSourceID: String?
    public let note: String
    /// How often it was carried out: a void attempt is repeated.
    public let tries: Int

    public var verdict: LabVerdict { outcome.verdict }
}

public struct LabSlotResult: Sendable {
    public let slot: SwitchSlot
    /// What every attempt did: the plan is made once for a slot.
    public let plan: LabPlan
    public let records: [LabRecord]

    public var verdicts: [LabVerdict] { records.map(\.verdict) }

    public var passed: Bool { !verdicts.isEmpty && verdicts.allSatisfy { $0 == .pass } }

    /// Whether the slot counts in the report's total: an attempt the app had no part in is no result of the app's.
    public var isJudged: Bool {
        plan.route == .app && verdicts.contains { verdict in
            if case .unjudged = verdict { return false }
            return true
        }
    }
}

/// Carries out the attempts: for every slot, switch the way the user switches, then type into the client and read
/// back what came out. The core plans each attempt and judges its text; everything typed goes through LabTypist.
public struct LabSession {
    private let config: SwitcherConfig
    private let sources: [InputSourceInfo]
    private let options: LabOptions
    private let typist: LabTypist
    private let stage: any LabStage

    public init(config: SwitcherConfig, sources: [InputSourceInfo], options: LabOptions, typist: LabTypist, stage: any LabStage) {
        self.config = config
        self.sources = sources
        self.options = options
        self.typist = typist
        self.stage = stage
    }

    /// Nil when no installed source stands for the slot. `each` hears of every attempt once it is over, counting from 1.
    public func run(_ slot: SwitchSlot, each: (Int, LabRecord) throws -> Void = { _, _ in }) throws -> LabSlotResult? {
        let plan = LabPlan.forSlot(
            slot.id, config: config, sources: sources, selectsItself: options.forcesDirect, selectsAgain: options.reselectMs > 0
        )
        guard let plan else { return nil }
        let records = try (0..<options.attempts).map { index in
            let record = try attempt(plan)
            try each(index + 1, record)
            return record
        }
        return LabSlotResult(slot: slot, plan: plan, records: records)
    }

    private static let maximumTries = 3

    /// A void attempt says something about the run, not about the slot, so it is repeated rather than counted.
    private func attempt(_ plan: LabPlan) throws -> LabRecord {
        var tries = 1
        while true {
            let record = try attemptOnce(plan, tries: tries)
            guard case .void = record.verdict, tries < Self.maximumTries else { return record }
            tries += 1
        }
    }

    private func attemptOnce(_ plan: LabPlan, tries: Int) throws -> LabRecord {
        func void(_ reason: String, note: String = "") -> LabRecord {
            let outcome = LabPlan.Outcome(verdict: .void(reason: reason), matched: false, expectedText: plan.expectedText)
            return LabRecord(plan: plan, outcome: outcome, typedText: "", reportedSourceID: nil, note: note, tries: tries)
        }

        try typist.emptyDraft()
        let textBefore = try typist.draftText()
        if options.leavesLatinMode, let mode = LabLatinMode.forSource(id: plan.target.id),
           let refusal = try enterLatinMode(mode, of: plan.target) {
            return void(refusal, note: refusal)
        }
        // Escape first: a composition left pending by the previous attempt would otherwise
        // take the baseline keystroke, and the input method it belongs to would still be
        // attached when we typed. That looked exactly like the failure this lab hunts.
        try typist.press(Self.escape)
        // The switch away happens either way: without it the next attempt would select a source
        // that is already current and pass without ever switching.
        try enter(plan.start.source)
        stage.settle(milliseconds: longSettleMs)
        // The previous input method can stay attached to the client after a switch; typing in the
        // start first tells that apart from a failure of the slot under test.
        var baseline: String?
        if !options.skipsBaseline {
            try type(plan.start.keyCodes, commit: plan.start.commitKeyCode)
            baseline = try readStableText()
            try typist.emptyDraft()
        }
        // Let the client finish with the keys just sent before switching. Measured 2026-09-20:
        // switching 80 ms after clearing the document made WeType take the replayed letters as
        // latin in 8 of 10 attempts, while 200 ms passed 10 of 10. Without this wait the lab
        // manufactures the failure it is looking for and blames the input method for it.
        stage.settle(milliseconds: Self.quietBeforeSwitchMs)
        if options.restMs > 0 { stage.settle(milliseconds: options.restMs) }

        if plan.strokes.isEmpty {
            try enter(plan.target)
        } else {
            // Unmarked, so CmdIME's event tap treats it as a real key press.
            try typist.play(plan.strokes)
        }
        stage.settle(milliseconds: options.settleMs)

        if let away = options.awayBundleID {
            guard stage.bringToFront(away) else { return void("\(away) did not come to the front") }
            // What the user does in the other app: type in another source. No key is sent there.
            try stage.select(plan.start.source.id)
            stage.settle(milliseconds: longSettleMs)
            guard stage.bringToFront(options.clientBundleID) else {
                return void("\(options.clientName) did not come back to the front")
            }
            // Room for the restore, Kana prelude included.
            stage.settle(milliseconds: longSettleMs)
        }
        if options.warmupModifierKeyCode > 0 {
            try tapModifier(options.warmupModifierKeyCode)
            stage.settle(milliseconds: 200)
        }
        if options.warmupKeyCode > 0 {
            try typist.press(options.warmupKeyCode)
            stage.settle(milliseconds: 200)
        }
        if options.refocuses {
            stage.reactivateClient()
            stage.settle(milliseconds: 200)
        }
        if options.reselectMs > 0 {
            try enter(plan.target)
            stage.settle(milliseconds: options.reselectMs)
        }
        let reported = stage.currentSource()?.id

        var typed = ""
        var note = "reported \(reported ?? "nothing")"
        if plan.expectation != nil {
            try type(plan.keyCodes, commit: plan.commitKeyCode)
            typed = try readStableText()
            try typist.emptyDraft()
            note += ", typed \(typed.trimmingCharacters(in: .whitespacesAndNewlines))"
        }
        return LabRecord(
            plan: plan, outcome: plan.outcome(before: textBefore, baseline: baseline, text: typed),
            typedText: typed, reportedSourceID: reported, note: note, tries: tries
        )
    }

    private static let escape = 53
    /// How long the client is left alone between the last keystroke and the switch.
    private static let quietBeforeSwitchMs = 200
    private var longSettleMs: Int { max(options.settleMs, 400) }

    private func enter(_ source: InputSourceInfo) throws {
        try typist.enter(
            source, current: stage.currentSource(), userRecipes: stage.recipes(), select: { try stage.select(source.id) }
        )
    }

    private func type(_ keyCodes: [Int], commit: Int?) throws {
        for code in keyCodes {
            try typist.press(code)
            stage.settle(milliseconds: 110)
        }
        if let commit {
            stage.settle(milliseconds: 450)
            try typist.press(commit)
        }
    }

    private func tapModifier(_ keyCode: Int) throws {
        try typist.tapModifier(keyCode, flags: LabPlan.modifierFlags(keyCode: keyCode))
    }

    /// Selects the source, sends its latin-mode key and checks with a probe that the mode took.
    /// Returns why not when it did not, which voids the attempt rather than failing the switch.
    private func enterLatinMode(_ mode: LabLatinMode, of source: InputSourceInfo) throws -> String? {
        try typist.press(Self.escape)
        try enter(source)
        stage.settle(milliseconds: longSettleMs)
        if mode.isModifier {
            try tapModifier(mode.keyCode)
        } else {
            try typist.press(mode.keyCode)
        }
        stage.settle(milliseconds: 200)
        try typist.emptyDraft()
        try type(LabLatinMode.probeKeyCodes, commit: nil)
        let probe = try readStableText()
        try typist.emptyDraft()
        guard LabLatinMode.holds(probeText: probe) else {
            return "could not leave \(source.localizedName) in latin mode first (probe typed \"\(probe)\"); "
                + "if its latin-mode key is switched off in its own settings, this case cannot happen to you"
        }
        return nil
    }

    /// Reads until the text stops changing. An input method with inline preedit, Squirrel for one,
    /// shows the pinyin in the client while it composes; reading once, too early, catches that raw
    /// latin and looks exactly like the failure this lab is meant to catch.
    private func readStableText(timeoutMs: Int = 2000) throws -> String {
        var previous = try typist.draftText()
        var stableFor = 0
        var waited = 0
        while waited < timeoutMs {
            stage.settle(milliseconds: 120)
            waited += 120
            let current = try typist.draftText()
            if current == previous {
                stableFor += 120
                if stableFor >= 360, !current.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    return current
                }
            } else {
                stableFor = 0
                previous = current
            }
        }
        return previous
    }
}

/// One run of the lab, and what `lab --json` prints of it: one JSON object a line, given out as soon as what it says
/// is known, so that a run that stops has said what it measured. `kind` says what the line is, and every line of a
/// kind has every key of that kind; what there is none of is null. Each slot gives its attempts and then itself, and
/// the last line is the run, with why it stopped if it did.
public struct LabReport {
    public private(set) var results: [LabSlotResult] = []
    public let attemptsPerSlot: Int
    /// The client is part of the claim: a number without it is not one we could defend.
    public let client: String
    public let macOS: String
    private let print: (String) -> Void

    /// The report of a run that came to its end. One that did not has printed its last line when the error comes out.
    public init(
        attemptsPerSlot: Int, client: String, macOS: String, print: @escaping (String) -> Void = { _ in },
        of run: (inout LabReport) throws -> Void
    ) throws {
        self.attemptsPerSlot = attemptsPerSlot
        self.client = client
        self.macOS = macOS
        self.print = print
        do {
            try run(&self)
            try line(LabRunLine(report: self, stopped: nil))
        } catch {
            // What went wrong after the core failed may have come of that.
            let error = CoreFault.first ?? error
            let why = switch error {
            case let stop as LabStop: stop.message(client: client)
            // The fault's own words are for the app.
            case let fault as CoreFault: "CmdIME ran into an internal error (\(fault.cause))."
            default: error.localizedDescription
            }
            print(Self.text(of: LabRunLine(report: self, stopped: why)))
            throw error
        }
    }

    public var judged: Int { results.filter(\.isJudged).count }
    public var passed: Int { results.filter { $0.isJudged && $0.passed }.count }

    /// Goes through the slots in turn. One that no installed source stands for is left out.
    public mutating func measure(_ slots: [SwitchSlot], in session: LabSession) throws {
        for slot in slots {
            let result = try session.run(slot) { attempt, record in
                try line(LabAttemptLine(slot: slot, record: record, attempt: attempt, client: client, macOS: macOS))
            }
            guard let result else { continue }
            try line(LabSlotLine(result))
            results.append(result)
        }
    }

    /// Prints nothing once the core has failed, be it while the line was worked out: what was measured then does not count.
    private func line(_ value: some Encodable) throws {
        let text = Self.text(of: value)
        if let fault = CoreFault.first { throw fault }
        print(text)
    }

    private static func text(of value: some Encodable) -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        // Only strings, numbers and booleans: there is nothing in it that cannot be written.
        return (try? encoder.encode(value)).map { String(decoding: $0, as: UTF8.self) } ?? ""
    }
}

private struct LabRunLine: Encodable {
    let report: LabReport
    /// Why, if it did.
    let stopped: String?

    private enum CodingKeys: CodingKey {
        case kind, client, macOS, attemptsPerSlot, passed, judged, stopped
    }

    func encode(to encoder: any Encoder) throws {
        var line = encoder.container(keyedBy: CodingKeys.self)
        try line.encode("run", forKey: .kind)
        try line.encode(report.client, forKey: .client)
        try line.encode(report.macOS, forKey: .macOS)
        try line.encode(report.attemptsPerSlot, forKey: .attemptsPerSlot)
        try line.encode(report.passed, forKey: .passed)
        try line.encode(report.judged, forKey: .judged)
        try line.encode(stopped, forKey: .stopped)
    }
}

private struct LabSlotLine: Encodable {
    let kind = "slot"
    let slot: String
    let name: String
    let sourceID: String
    let trigger: String
    let verdicts: [String]
    let run: String
    let attempts: Int
    let failures: Int
    let longestFailureStreak: Int
    let longestPassStreak: Int
    let shape: String
    let notes: [String]

    init(_ result: LabSlotResult) {
        let shape = LabRunShape(verdicts: result.verdicts)
        slot = result.slot.id.rawValue
        name = result.slot.name
        sourceID = result.plan.target.id
        trigger = result.plan.trigger
        verdicts = result.verdicts.map(\.description)
        run = result.marks
        attempts = shape.attempts
        failures = shape.failures
        longestFailureStreak = shape.longestFailureStreak
        longestPassStreak = shape.longestPassStreak
        self.shape = shape.clustering.summary
        notes = result.records.map(\.note)
    }
}

extension LabSlotResult {
    /// The run as a picture, one character per attempt: where the failures sit matters as much as how many there are.
    public var marks: String {
        String(verdicts.map { verdict in
            switch verdict {
            case .pass: "."
            case .fail: "x"
            case .unjudged: "?"
            case .notThroughApp: "~"
            case .void: "-"
            }
        })
    }
}

extension LabVerdict {
    fileprivate var description: String {
        switch self {
        case .pass: "pass"
        case let .fail(failure): "FAIL: \(failure.message)"
        case let .unjudged(reason): "not judged: \(reason)"
        case let .notThroughApp(reason): "not through the app: \(reason)"
        case let .void(reason): "void: \(reason)"
        }
    }
}

private struct LabAttemptLine: Encodable {
    let slot: SwitchSlot
    let record: LabRecord
    /// The attempts of a slot count from 1.
    let attempt: Int
    let client: String
    let macOS: String

    private enum CodingKeys: String, CodingKey {
        case kind, slot, name, source, attempt, tries, route, trigger, gesture, start
        case startIsTarget = "start_is_target"
        case verdict, reason, matched
        case expectedText = "expected_text"
        case typedText = "typed_text"
        case reported, client
        case macOS = "macos"
    }

    func encode(to encoder: any Encoder) throws {
        let (plan, outcome) = (record.plan, record.outcome)
        let (verdict, reason): (String, String?) = switch outcome.verdict {
        case .pass: ("pass", nil)
        case let .fail(failure): ("fail", failure.message)
        case let .unjudged(reason): ("unjudged", reason)
        case let .notThroughApp(reason): ("not_through_app", reason)
        case let .void(reason): ("void", reason)
        }
        var line = encoder.container(keyedBy: CodingKeys.self)
        try line.encode("attempt", forKey: .kind)
        try line.encode(slot.id.rawValue, forKey: .slot)
        try line.encode(slot.name, forKey: .name)
        try line.encode(plan.target.id, forKey: .source)
        try line.encode(attempt, forKey: .attempt)
        try line.encode(record.tries, forKey: .tries)
        try line.encode(plan.route, forKey: .route)
        try line.encode(plan.trigger, forKey: .trigger)
        try line.encode(plan.gesture, forKey: .gesture)
        try line.encode(plan.start.source.id, forKey: .start)
        try line.encode(plan.startsFromTarget, forKey: .startIsTarget)
        try line.encode(verdict, forKey: .verdict)
        try line.encode(reason, forKey: .reason)
        try line.encode(outcome.matched, forKey: .matched)
        try line.encode(outcome.expectedText, forKey: .expectedText)
        try line.encode(record.typedText, forKey: .typedText)
        try line.encode(record.reportedSourceID, forKey: .reported)
        try line.encode(client, forKey: .client)
        try line.encode(macOS, forKey: .macOS)
    }
}
