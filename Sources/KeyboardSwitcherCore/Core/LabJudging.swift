import CmdimeCore
import Foundation

/// What the core says once about the lab, for as long as the process runs.
private struct LabTables: Decodable {
    let space: Int
    let `return`: Int
    let pinyin: LabExpectation
    let japanese: LabExpectation
    let korean: LabExpectation
    let keyboardLayout: LabExpectation
    let latinModeOfJapanese: LabLatinMode
    let latinModeOfPinyin: LabLatinMode
    let probeKeyCodes: [Int]

    static let shared: LabTables = {
        let nothing = LabExpectation(keyCodes: [], letters: "", commitKeyCode: nil, acceptedScalarRanges: [], isVerified: false)
        let noMode = LabLatinMode(keyCode: 0, isModifier: false)
        return Core.ask("lab.tables", otherwise: LabTables(
            space: 0, return: 0, pinyin: nothing, japanese: nothing, korean: nothing, keyboardLayout: nothing,
            latinModeOfJapanese: noMode, latinModeOfPinyin: noMode, probeKeyCodes: []
        ))
    }()
}

/// What the reliability lab types into a real text client for one input source, and what the committed
/// text has to look like for the switch to count as working.
public struct LabExpectation: Codable, Equatable, Sendable {
    /// Virtual keycodes to send, in order, before the commit key.
    public let keyCodes: [Int]
    /// The letters those keycodes carry on a US ANSI layout, for the report.
    public let letters: String
    /// Sent after the letters so the input method commits; nil for plain keyboard layouts.
    public let commitKeyCode: Int?
    /// The committed text passes when at least one character falls in one of these ranges.
    public let acceptedScalarRanges: [ClosedRange<UInt32>]
    /// A row nobody has run on a real machine yet. Unverified rows are reported as unjudged.
    public let isVerified: Bool

    private enum CodingKeys: String, CodingKey {
        case keyCodes, letters, commitKeyCode, isVerified
        case acceptedScalarRanges = "accepted"
    }

    public init(
        keyCodes: [Int],
        letters: String,
        commitKeyCode: Int?,
        acceptedScalarRanges: [ClosedRange<UInt32>],
        isVerified: Bool
    ) {
        self.keyCodes = keyCodes
        self.letters = letters
        self.commitKeyCode = commitKeyCode
        self.acceptedScalarRanges = acceptedScalarRanges
        self.isVerified = isVerified
    }

    public static let space = LabTables.shared.space
    public static let returnKey = LabTables.shared.return

    public static let pinyin = LabTables.shared.pinyin
    public static let japanese = LabTables.shared.japanese
    public static let korean = LabTables.shared.korean
    public static let keyboardLayout = LabTables.shared.keyboardLayout

    /// Nil for a source nothing is known about: it is reported, never guessed at.
    public static func forSource(id: String) -> LabExpectation? {
        Core.ask("lab.expectation", ["source": id])
    }

    /// True when the text holds at least one character this expectation accepts.
    public func accepts(_ text: String) -> Bool {
        Core.ask("lab.accepts", ["expectation": self, "text": text], otherwise: false)
    }
}

/// How the lab leaves an input method in its own latin mode before switching away from it, so that the
/// switch under test has to get it out again.
public struct LabLatinMode: Codable, Equatable, Sendable {
    /// The key that moves this input method to its latin mode.
    public let keyCode: Int
    /// A modifier is tapped as a flags change; a plain key is pressed.
    public let isModifier: Bool

    public static let japanese = LabTables.shared.latinModeOfJapanese
    public static let pinyin = LabTables.shared.latinModeOfPinyin

    /// The probe typed to check the mode.
    public static let probeKeyCodes = LabTables.shared.probeKeyCodes

    /// nil when the lab knows no way to put this source in a latin mode, including plain layouts.
    public static func forSource(id: String) -> LabLatinMode? {
        Core.ask("lab.latinMode", ["source": id])
    }

    /// True when the probe came out as latin letters only, so the input method is in latin mode.
    public static func holds(probeText text: String) -> Bool {
        Core.ask("lab.isLatinMode", ["probe": text], otherwise: false)
    }
}

/// What is known about a failure whose cause has been isolated on a real machine.
public enum LabKnownIssue {
    public static func note(sourceID: String, failure: LabFailure) -> String? {
        Core.ask("lab.knownIssue", ["source": sourceID, "failure": failure])
    }
}

/// What one attempt of the reliability lab observed in the text client.
public struct LabObservation: Equatable, Sendable {
    /// The text the client held before the attempt typed anything; expected to be empty.
    public let textBefore: String
    /// What a plain letter produced while the baseline latin source was selected.
    public let baselineText: String
    /// The text the client holds after the keys and the commit key.
    public let text: String
    /// What the system reported as the current source after the switch. Context only: it is cached
    /// per process and has been observed to lie while the correct script was being typed.
    public let reportedSourceID: String?

    public init(textBefore: String, baselineText: String, text: String, reportedSourceID: String?) {
        self.textBefore = textBefore
        self.baselineText = baselineText
        self.text = text
        self.reportedSourceID = reportedSourceID
    }
}

/// The result of one attempt. `void` attempts say something about the run, not about the product,
/// and are retried rather than counted.
public enum LabVerdict: Equatable, Sendable {
    case pass
    case fail(LabFailure)
    /// No expectation covers this input source, so nothing is claimed about it.
    case unjudged(reason: String)
    /// The app under test did not make the switch, so the text is no result of the app's.
    case notThroughApp(reason: String)
    /// The attempt could not be trusted and has to be repeated.
    case void(reason: String)

    fileprivate static let notJudgedReason = "the core did not judge it"
    static let notJudged = LabVerdict.void(reason: notJudgedReason)

    fileprivate enum Outcome: String, Codable {
        case pass, fail, unjudged, notThroughApp, void
    }

    fileprivate var outcome: Outcome {
        switch self {
        case .pass: .pass
        case .fail: .fail
        case .unjudged: .unjudged
        case .notThroughApp: .notThroughApp
        case .void: .void
        }
    }
}

extension LabVerdict: Decodable {
    private enum CodingKeys: String, CodingKey {
        case kind, failure, reason
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self = switch try container.decode(Outcome.self, forKey: .kind) {
        case .pass: .pass
        case .fail: .fail(try container.decode(LabFailure.self, forKey: .failure))
        case .unjudged: .unjudged(reason: try container.decode(String.self, forKey: .reason))
        case .notThroughApp: .notThroughApp(reason: try container.decode(String.self, forKey: .reason))
        case .void: .void(reason: try container.decode(String.self, forKey: .reason))
        }
    }
}

public enum LabFailure: String, Equatable, Sendable, Codable {
    /// The keys produced plain latin letters: the switch was reported and the user still types English.
    case producedLatin
    /// Text arrived, but in a script this input source does not produce.
    case producedWrongScript
    /// Nothing reached the client at all.
    case producedNothing
    /// Latin letters, but those an input method shows while it composes: the source before the switch still has
    /// the client.
    case leftComposing

    public var message: String {
        Core.ask("lab.failureMessage", ["failure": self], otherwise: rawValue)
    }
}

public enum LabJudge {
    /// Judges one attempt. The committed text decides; the reported input source id never does.
    public static func judge(_ observation: LabObservation, expectation: LabExpectation?) -> LabVerdict {
        Core.ask("lab.judge", [
            "before": observation.textBefore, "baseline": observation.baselineText, "text": observation.text,
            "expectation": expectation,
        ], otherwise: .notJudged)
    }
}

/// The shape of a run's failures: a pass rate on its own has been measured to mislead.
public struct LabRunShape: Decodable, Equatable, Sendable {
    public let attempts: Int
    public let failures: Int
    public let longestFailureStreak: Int
    public let longestPassStreak: Int
    public let clustering: LabClustering
    public let failureRate: Double
    /// One line for the report, in the terms the reader has to act on.
    public let summary: String

    /// Judged attempts only. `unjudged` and `void` say something about the run, not the slot.
    public init(verdicts: [LabVerdict]) {
        self = Core.ask("lab.runShape", ["outcomes": verdicts.map(\.outcome)], otherwise: LabRunShape(notReadFrom: verdicts.count))
    }

    private init(notReadFrom attempts: Int) {
        self.attempts = attempts
        failures = 0
        longestFailureStreak = 0
        longestPassStreak = 0
        clustering = .tooFewFailures(0)
        failureRate = .nan
        summary = LabVerdict.notJudgedReason
    }
}

/// Whether failures arrive independently or in runs.
public enum LabClustering: Equatable, Sendable {
    /// Not enough failures to say anything either way.
    case tooFewFailures(Int)
    /// Nothing passed, so there is no order to read — and nothing to argue about either.
    case everyAttemptFailed(Int)
    /// Markedly fewer runs than independent results would give: failures arrive in blocks.
    case clustered(runs: Int, expected: Double)
    /// Nothing in the order separates this from independent results.
    case noPattern(runs: Int, expected: Double)

    public var summary: String {
        Core.ask("lab.clusteringSummary", ["clustering": self], otherwise: "")
    }
}

extension LabClustering: Codable {
    private enum Kind: String, Codable {
        case tooFewFailures, everyAttemptFailed, clustered, noPattern
    }

    private enum CodingKeys: String, CodingKey {
        case kind, failures, runs, expected
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        func runs() throws -> (Int, Double) {
            (try container.decode(Int.self, forKey: .runs), try container.decode(Exact.self, forKey: .expected).value)
        }
        switch try container.decode(Kind.self, forKey: .kind) {
        case .tooFewFailures: self = .tooFewFailures(try container.decode(Int.self, forKey: .failures))
        case .everyAttemptFailed: self = .everyAttemptFailed(try container.decode(Int.self, forKey: .failures))
        case .clustered:
            let (runs, expected) = try runs()
            self = .clustered(runs: runs, expected: expected)
        case .noPattern:
            let (runs, expected) = try runs()
            self = .noPattern(runs: runs, expected: expected)
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        func write(_ kind: Kind, runs: Int, expected: Double) throws {
            try container.encode(kind, forKey: .kind)
            try container.encode(runs, forKey: .runs)
            try container.encode(Exact(expected), forKey: .expected)
        }
        func write(_ kind: Kind, failures: Int) throws {
            try container.encode(kind, forKey: .kind)
            try container.encode(failures, forKey: .failures)
        }
        switch self {
        case let .tooFewFailures(failures): try write(.tooFewFailures, failures: failures)
        case let .everyAttemptFailed(failures): try write(.everyAttemptFailed, failures: failures)
        case let .clustered(runs, expected): try write(.clustered, runs: runs, expected: expected)
        case let .noPattern(runs, expected): try write(.noPattern, runs: runs, expected: expected)
        }
    }
}
