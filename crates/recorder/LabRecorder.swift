// Lab: what the reliability lab types, how it judges and what it says about a run, recorded from LabExpectation,
// LabLatinMode, LabKnownIssue, LabVerdict and LabRunShape, and what keyboardctl source decides, from
// SourceCommandPolicy.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

final class RecordLab: XCTestCase {
    private static let seed: UInt64 = 0x4C41_4252_4543_4F52
    private lazy var expectations = SourceFile("Sources/KeyboardSwitcherCore/LabExpectation.swift")
    private lazy var knownIssues = SourceFile("Sources/KeyboardSwitcherCore/LabKnownIssue.swift")

    func testRecord() throws {
        try requireRecording()
        let recording = Recording(className: "Lab", file: "lab.jsonl", prefix: "lab",
                                  recorder: "crates/recorder/LabRecorder.swift", seed: Self.seed)
        var random = Random(seed: Self.seed)
        recordTables(recording)
        recordManualSources(recording)
        recordManualJudging(recording)
        recordManualRuns(recording)
        recordManualCommands(recording)
        for _ in 0..<250 { recordRandomSource(recording, &random) }
        for _ in 0..<400 { recordRandomJudging(recording, &random) }
        for _ in 0..<250 { recordRandomRun(recording, &random) }
        for _ in 0..<500 { recordRandomCommand(recording, &random) }
        precondition(recording.count(of: "constant") == recording.constantRows)
        precondition(recording.count(of: "constant")
            == LabExpectation.table.count * 2 + LabExpectation.latinLayouts.count + LabKnownIssue.all.count)
        precondition(recording.count(of: "random") >= 500)
        recording.save()
    }

    // MARK: Values as the core writes them

    private func json(_ expectation: LabExpectation?) -> J {
        guard let expectation else { return .null }
        return obj([
            "keyCodes": .array(expectation.keyCodes.map(J.int)),
            "letters": .string(expectation.letters),
            "commitKeyCode": expectation.commitKeyCode.map(J.int) ?? .null,
            "accepted": .array(expectation.acceptedScalarRanges.map { .array([.int(Int($0.lowerBound)), .int(Int($0.upperBound))]) }),
            "isVerified": .bool(expectation.isVerified),
        ])
    }

    private func json(_ mode: LabLatinMode?) -> J {
        guard let mode else { return .null }
        return obj(["keyCode": .int(mode.keyCode), "isModifier": .bool(mode.isModifier)])
    }

    private func json(_ verdict: LabVerdict) -> J {
        switch verdict {
        case .pass: obj(["kind": "pass"])
        case let .fail(failure): obj(["kind": "fail", "failure": .string(failure.rawValue)])
        case let .unjudged(reason): obj(["kind": "unjudged", "reason": .string(reason)])
        case let .void(reason): obj(["kind": "void", "reason": .string(reason)])
        }
    }

    private func json(_ clustering: LabClustering) -> J {
        switch clustering {
        case let .tooFewFailures(count): obj(["kind": "tooFewFailures", "failures": .int(count)])
        case let .everyAttemptFailed(count): obj(["kind": "everyAttemptFailed", "failures": .int(count)])
        case let .clustered(runs, expected): obj(["kind": "clustered", "runs": .int(runs), "expected": .double(expected)])
        case let .noPattern(runs, expected): obj(["kind": "noPattern", "runs": .int(runs), "expected": .double(expected)])
        }
    }

    // MARK: Tables

    private func recordTables(_ recording: Recording) {
        let start = expectations.line(of: "static let table:")
        for (prefix, expectation) in LabExpectation.table {
            precondition(LabExpectation.forSource(id: prefix) == expectation)
            let place = expectations.place(of: "(\"\(prefix)\",", from: start)
            recording.constant("lab.expectation", obj(["source": .string(prefix)]), ok(json(expectation)),
                               table: "Lab 预期", place: place, line: expectations.text(at: place))
            recording.constant("lab.latinMode", obj(["source": .string(prefix)]), ok(json(LabLatinMode.forSource(id: prefix))),
                               table: "Lab 拉丁模式", place: place, line: expectations.text(at: place))
        }
        let layouts = expectations.line(of: "static let latinLayouts:")
        for layout in LabExpectation.latinLayouts.sorted() {
            let id = LabExpectation.keyboardLayoutPrefix + layout
            let place = expectations.place(of: swiftLiteral(layout), from: layouts)
            recording.constant("lab.expectation", obj(["source": .string(id)]), ok(json(LabExpectation.forSource(id: id))),
                               table: "Lab 拉丁布局", place: place, line: expectations.text(at: place))
        }
        for issue in LabKnownIssue.all {
            let place = knownIssues.place(of: "sourceIDPrefix: \(swiftLiteral(issue.sourceIDPrefix))")
            recording.constant("lab.knownIssue", knownIssueInput(issue.sourceIDPrefix, issue.failure), ok(.string(issue.note)),
                               table: "Lab 已知问题", place: place, line: knownIssues.text(at: place))
        }
        let failures: [LabFailure] = [.producedLatin, .producedWrongScript, .producedNothing]
        recording.add("manual", "lab.tables", obj([:]), ok(obj([
            "space": .int(LabExpectation.space),
            "return": .int(LabExpectation.returnKey),
            "pinyin": json(LabExpectation.pinyin),
            "japanese": json(LabExpectation.japanese),
            "korean": json(LabExpectation.korean),
            "keyboardLayout": json(LabExpectation.keyboardLayout),
            "latinModeOfJapanese": json(LabLatinMode.japanese),
            "latinModeOfPinyin": json(LabLatinMode.pinyin),
            "probeKeyCodes": .array(LabLatinMode.probeKeyCodes.map(J.int)),
            "failures": .object(Dictionary(uniqueKeysWithValues: failures.map { ($0.rawValue, J.string($0.message)) })),
        ])))
        recording.add("manual", "source.tables", obj([:]), ok(obj([
            "verbs": list(SourceCommandPolicy.verbs.sorted()),
            "flags": list(SourceCommandPolicy.flags.sorted()),
            "selectOnly": .string(SourceCommandPolicy.selectOnlyFlag),
        ])))
    }

    // MARK: Sources

    private func recordSource(_ recording: Recording, _ kind: String, _ id: String) {
        recording.add(kind, "lab.expectation", obj(["source": .string(id)]), ok(json(LabExpectation.forSource(id: id))))
        recording.add(kind, "lab.latinMode", obj(["source": .string(id)]), ok(json(LabLatinMode.forSource(id: id))))
    }

    private func knownIssueInput(_ id: String, _ failure: LabFailure) -> J {
        obj(["source": .string(id), "failure": .string(failure.rawValue)])
    }

    private func recordKnownIssue(_ recording: Recording, _ kind: String, _ id: String, _ failure: LabFailure) {
        recording.add(kind, "lab.knownIssue", knownIssueInput(id, failure), ok(str(LabKnownIssue.note(sourceID: id, failure: failure))))
    }

    private static let ids = LabExpectation.table.map(\.prefix) + [
        "com.apple.keylayout.ABC", "com.apple.keylayout.Russian", "com.apple.keylayout.", "com.apple.keylayout",
        "com.apple.inputmethod.SCIM", "com.apple.inputmethod.TCIM.Zhuyin", "com.google.inputmethod.Japanese",
        "com.google.inputmethod.Japanese.Roman", "im.rime.inputmethod.Squirrel", "com.bytedance.inputmethod.doubaoime", "",
    ]
    private static let failures: [LabFailure] = [.producedLatin, .producedWrongScript, .producedNothing]

    private func recordManualSources(_ recording: Recording) {
        let layouts = ["abc", "ABC ", "ABC\u{0301}", "U\u{0053}", "Greek", "Hebrew", "French-", "\u{200D}ABC"]
        let ids = Self.ids + layouts.map { "com.apple.keylayout.\($0)" } + [
            "com.apple.keylayout.\u{0301}ABC", "com.apple.inputmethod.SCIM.ITABC\u{0301}", "com.apple.inputmethod.SCIM.ITABC.x",
            "im.rime.inputmethod.Squirrel.Hansx", "COM.APPLE.KEYLAYOUT.ABC", " com.apple.keylayout.ABC",
        ]
        for id in ids {
            recordSource(recording, "manual", id)
            for failure in Self.failures { recordKnownIssue(recording, "manual", id, failure) }
        }
    }

    private func randomID(_ random: inout Random) -> String {
        let suffixes = ["", "", "", ".Japanese", ".x", "x", "\u{0301}", " "]
        if random.chance(35) {
            let layout = random.pick(LabExpectation.latinLayouts.sorted() + ["Russian", "Greek", "Arabic", "Ukrainian-PC"])
            return "com.apple.keylayout." + layout + random.pick(suffixes)
        }
        let id = random.pick(Self.ids)
        let kept = random.chance(25) ? String(id.prefix(random.within(0...id.count))) : id
        return kept + random.pick(suffixes)
    }

    private func recordRandomSource(_ recording: Recording, _ random: inout Random) {
        let id = randomID(&random)
        recordSource(recording, "random", id)
        recordKnownIssue(recording, "random", id, random.pick(Self.failures))
    }

    // MARK: Judging

    private static let texts = [
        "", " ", "\n", "\u{200B}", "n", "nihao", "nihao ", "ni hao", "你好", " 你好\n", "nihao你好", "にほ", "あいう", "ニ", "한", "안녕",
        "привет", "\u{4DFF}", "\u{4E00}", "\u{9FFF}", "\u{A000}", "\u{3400}", "\u{4DBF}", "\u{4DC0}", "\u{3040}", "\u{303F}", "\u{30FF}",
        "\u{3100}", "\u{AC00}", "\u{D7A3}", "\u{D7A4}", "~", "\u{7F}", "\u{80}", "a\u{0301}", "\u{E9}", "\r\n", "a\r\nb", "\u{20000}", "😀", "a", "a ",
        "aあ", "b a", "\u{FEFF}a",
    ]

    private func recordJudging(_ recording: Recording, _ kind: String, before: String, baseline: String, text: String, _ expectation: LabExpectation?) {
        let observation = LabObservation(textBefore: before, baselineText: baseline, text: text, reportedSourceID: nil)
        let input = obj([
            "before": .string(before), "baseline": .string(baseline), "text": .string(text), "expectation": json(expectation),
        ])
        recording.add(kind, "lab.judge", input, ok(json(LabJudge.judge(observation, expectation: expectation))))
    }

    private func recordAccepting(_ recording: Recording, _ kind: String, _ expectation: LabExpectation, _ text: String) {
        recording.add(kind, "lab.accepts", obj(["expectation": json(expectation), "text": .string(text)]), ok(.bool(expectation.accepts(text))))
    }

    private func recordProbe(_ recording: Recording, _ kind: String, _ text: String) {
        recording.add(kind, "lab.isLatinMode", obj(["probe": .string(text)]), ok(.bool(LabLatinMode.holds(probeText: text))))
    }

    private static let expectationsUsed: [LabExpectation?] = [.pinyin, .japanese, .korean, .keyboardLayout, nil]

    private func recordManualJudging(_ recording: Recording) {
        for text in Self.texts {
            recordProbe(recording, "manual", text)
            for expectation in Self.expectationsUsed {
                recordJudging(recording, "manual", before: "", baseline: "n", text: text, expectation)
                if let expectation { recordAccepting(recording, "manual", expectation, text) }
            }
            recordJudging(recording, "manual", before: "", baseline: text, text: "你好", .pinyin)
            recordJudging(recording, "manual", before: text, baseline: "n", text: "你好", .pinyin)
        }
    }

    private func randomText(_ random: inout Random) -> String {
        (0..<random.within(0...4)).map { _ in random.pick(Self.texts) }.joined()
    }

    private func recordRandomJudging(_ recording: Recording, _ random: inout Random) {
        let text = randomText(&random)
        if random.chance(15) { return recordProbe(recording, "random", text) }
        let first = UInt32(random.within(0...0x9FFF))
        let made = LabExpectation(
            keyCodes: (0..<random.within(0...5)).map { _ in random.within(0...127) }, letters: random.pick(["", "nihao", "ab"]),
            commitKeyCode: random.pick([nil, 49, 36]), acceptedScalarRanges: random.chance(10) ? [] : [first...(first + UInt32(random.within(0...0x2000)))],
            isVerified: random.chance(80)
        )
        if random.chance(20) { return recordAccepting(recording, "random", made, text) }
        let expectation = random.chance(30) ? made : random.pick(Self.expectationsUsed)
        recordJudging(recording, "random", before: random.chance(90) ? "" : randomText(&random),
                      baseline: random.chance(80) ? "n" : randomText(&random), text: text, expectation)
    }

    // MARK: Runs

    private func recordRun(_ recording: Recording, _ kind: String, _ verdicts: [LabVerdict]) {
        let shape = LabRunShape(verdicts: verdicts)
        let outcomes: [J] = verdicts.map { json($0)["kind"] }
        recording.add(kind, "lab.runShape", obj(["outcomes": .array(outcomes)]), ok(obj([
            "attempts": .int(shape.attempts),
            "failures": .int(shape.failures),
            "longestFailureStreak": .int(shape.longestFailureStreak),
            "longestPassStreak": .int(shape.longestPassStreak),
            "clustering": json(shape.clustering),
            "failureRate": .double(shape.failureRate),
            "summary": .string(shape.summary),
        ])))
    }

    private func recordClustering(_ recording: Recording, _ kind: String, _ clustering: LabClustering) {
        recording.add(kind, "lab.clusteringSummary", obj(["clustering": json(clustering)]), ok(.string(clustering.summary)))
    }

    private func recordManualRuns(_ recording: Recording) {
        let pass = LabVerdict.pass, fail = LabVerdict.fail(.producedLatin)
        func times(_ count: Int, _ verdict: LabVerdict) -> [LabVerdict] { Array(repeating: verdict, count: count) }
        let runs: [[LabVerdict]] = [
            [], [pass], [fail], times(4, fail), times(5, fail), times(20, pass), times(9, fail) + times(16, pass),
            times(5, fail) + times(1, pass), times(1, pass) + times(5, fail), times(4, fail) + times(4, pass),
            times(5, fail) + times(5, pass), (0..<20).map { $0 % 2 == 0 ? pass : fail }, (0..<21).map { $0 % 3 == 0 ? fail : pass },
            [.void(reason: "x"), pass, .unjudged(reason: "y"), fail, .fail(.producedNothing), .fail(.producedWrongScript)],
            [.void(reason: ""), .void(reason: "")],
        ]
        for run in runs { recordRun(recording, "manual", run) }
        for expected in [0, 1, 2.5, 6.25, 6.75, 12.05, 12.15, 0.05, 0.25, 0.35, 99.95, 1e6] {
            recordClustering(recording, "manual", .clustered(runs: 3, expected: expected))
            recordClustering(recording, "manual", .noPattern(runs: 0, expected: expected))
        }
        for count in [0, 1, 4, 100] {
            recordClustering(recording, "manual", .tooFewFailures(count))
            recordClustering(recording, "manual", .everyAttemptFailed(count))
        }
    }

    private func recordRandomRun(_ recording: Recording, _ random: inout Random) {
        if random.chance(20) {
            let expected = Double(random.within(0...4000)) / Double(random.pick([1, 3, 7, 8, 20, 40]))
            return recordClustering(recording, "random", random.chance(50)
                ? .clustered(runs: random.within(0...60), expected: expected) : .noPattern(runs: random.within(0...60), expected: expected))
        }
        // A result mostly repeats the one before it in some runs and stands alone in others.
        let (rate, sticking) = (random.within(5...95), random.pick([0, 0, 40, 80, 95]))
        var fails = random.chance(rate)
        let verdicts: [LabVerdict] = (0..<random.within(0...60)).map { _ in
            if !random.chance(sticking) { fails = random.chance(rate) }
            if random.chance(5) { return random.chance(50) ? .void(reason: "v") : .unjudged(reason: "u") }
            return fails ? .fail(random.pick(Self.failures)) : .pass
        }
        recordRun(recording, "random", verdicts)
    }

    // MARK: keyboardctl source

    private func recordParse(_ recording: Recording, _ kind: String, _ arguments: [String]) {
        let expected: J = switch SourceCommandPolicy.parse(arguments) {
        case .read: obj(["kind": "read"])
        case let .select(id, wait): obj(["kind": "select", "source": .string(id), "waitMs": wait.map(J.int) ?? .null])
        }
        recording.add(kind, "source.parse", obj(["arguments": list(arguments)]), ok(expected))
    }

    private func recordLooks(_ recording: Recording, _ kind: String, _ word: String, _ commands: [String]) {
        recording.add(kind, "source.looksLikeID", obj(["word": .string(word), "commands": list(commands)]),
                      ok(.bool(SourceCommandPolicy.looksLikeInputSourceID(word, knownCommands: Set(commands)))))
    }

    private func recordRejection(_ recording: Recording, _ kind: String, _ id: String, _ selectable: [String], _ keyboard: [String], _ isInstalled: Bool) {
        let rejection = SourceCommandPolicy.rejection(for: id, selectable: selectable, keyboardSources: Set(keyboard), isInstalled: isInstalled)
        let name: String? = switch rejection {
        case .unknown: "unknown"
        case .installedButNotEnabled: "installedButNotEnabled"
        case .notAKeyboardSource: "notAKeyboardSource"
        case nil: nil
        }
        recording.add(kind, "source.rejection", obj([
            "source": .string(id), "selectable": list(selectable), "keyboardSources": list(keyboard), "isInstalled": .bool(isInstalled),
        ]), ok(str(name)))
        if let rejection {
            recording.add(kind, "source.rejectionMessage", obj(["rejection": str(name), "source": .string(id)]), ok(.string(rejection.message)))
        }
    }

    private func json(_ source: InputSourceInfo) -> J {
        obj([
            "id": .string(source.id), "localizedName": .string(source.localizedName),
            "languages": list(source.languages), "isSelectCapable": .bool(source.isSelectCapable),
        ])
    }

    private func recordStep(_ recording: Recording, _ kind: String, target: InputSourceInfo, current: InputSourceInfo?,
                            recipes: [ActivationRecipe], canPostKeys: Bool, arguments: [String]) {
        let step = SourceCommandPolicy.selectionStep(target: target, current: current, userRecipes: recipes,
                                                     canPostKeys: canPostKeys, arguments: arguments)
        let expected: J = switch step {
        case .alreadyCurrent: obj(["kind": "alreadyCurrent"])
        case .needsAccessibility: obj(["kind": "needsAccessibility"])
        case let .select(postsKana): obj(["kind": "select", "postsKana": .bool(postsKana)])
        }
        let written = recipes.map { recipe in
            obj(["sourceIDPrefix": .string(recipe.sourceIDPrefix), "strategy": .string(recipe.strategy.rawValue),
                 "delayMs": recipe.delayMs.map(J.int) ?? .null])
        }
        recording.add(kind, "source.step", obj([
            "target": json(target), "current": current.map(json) ?? .null, "recipes": .array(written),
            "canPostKeys": .bool(canPostKeys), "arguments": list(arguments),
        ]), ok(expected))
    }

    private func recordRetry(_ recording: Recording, _ kind: String, current: String?, target: String, previous: String?) {
        recording.add(kind, "source.shouldRetry", obj(["current": str(current), "target": .string(target), "previous": str(previous)]),
                      ok(.bool(SourceCommandPolicy.shouldRetrySelection(current: current, target: target, previous: previous))))
    }

    private func recordArguments(_ recording: Recording, _ kind: String, _ id: String) {
        recording.add(kind, "source.selectOnlyArguments", obj(["source": .string(id)]), ok(list(SourceCommandPolicy.selectOnlyArguments(id: id))))
    }

    private static let words = [
        "current", "select", "--json", "--quiet", "--select-only", "--", "-", "-x", "Current", "com.apple.keylayout.ABC", "a.b",
        "caf\u{E9}.im", "cafe\u{301}.im", "0", "150", "-5", "+7", " 3", "3 ", "1.5", "0x10", "99999999999999999999", "9223372036854775807",
        "-9223372036854775808", "9223372036854775808", "\u{0663}", "", ".", "a.\u{301}b", "--\u{301}x", "scan", "app.rule",
    ]

    private static let google = InputSourceInfo(id: "com.google.inputmethod.Japanese.base", localizedName: "Hiragana (Google)", languages: ["ja"], isSelectCapable: true)
    private static let sources = [
        google,
        InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", localizedName: "Hiragana", languages: ["ja"], isSelectCapable: true),
        InputSourceInfo(id: "caf\u{E9}.im", localizedName: "", languages: ["ja"], isSelectCapable: true),
        InputSourceInfo(id: "cafe\u{301}.im", localizedName: "", languages: [], isSelectCapable: true),
    ]
    private static let recipes: [[ActivationRecipe]] = [
        [], [ActivationRecipe(sourceIDPrefix: "com.google", strategy: .select)],
        [ActivationRecipe(sourceIDPrefix: "caf\u{E9}", strategy: .kanaThenSelect, delayMs: 60)],
    ]

    private func recordManualCommands(_ recording: Recording) {
        let lines: [[String]] = [
            [], ["--json"], ["current", "a.b"], ["select"], ["select", "a.b"], ["a.b", "150"], ["a.b", "--quiet", "150", "7"],
            ["select", "current"], ["select", "select", "a.b"], ["current", "current"], ["--select-only", "a.b", "-1"],
        ]
        for line in lines + Self.words.map({ [$0] }) + Self.words.map({ ["a.b", $0] }) { recordParse(recording, "manual", line) }
        for word in Self.words {
            recordLooks(recording, "manual", word, ["scan", "app.rule", "cafe\u{301}.im"])
            recordArguments(recording, "manual", word)
        }
        for id in ["a.b", "c.d", "caf\u{E9}.im", "x\"y"] {
            for isInstalled in [true, false] {
                recordRejection(recording, "manual", id, ["a.b", "c.d", "cafe\u{301}.im"], ["a.b", "cafe\u{301}.im"], isInstalled)
            }
        }
        for target in Self.sources {
            for current in [nil] + Self.sources.map(Optional.some) {
                for canPostKeys in [true, false] {
                    recordStep(recording, "manual", target: target, current: current, recipes: [], canPostKeys: canPostKeys, arguments: [])
                }
                recordRetry(recording, "manual", current: current?.id, target: target.id, previous: "com.apple.keylayout.ABC")
                recordRetry(recording, "manual", current: current?.id, target: target.id, previous: nil)
            }
            recordStep(recording, "manual", target: target, current: nil, recipes: [], canPostKeys: false, arguments: ["--select-only"])
        }
    }

    private func recordRandomCommand(_ recording: Recording, _ random: inout Random) {
        let ids = Self.sources.map(\.id) + ["a.b"]
        switch random.below(5) {
        case 0: recordParse(recording, "random", (0..<random.within(0...5)).map { _ in random.pick(Self.words) })
        case 1: recordLooks(recording, "random", random.pick(Self.words + ids), random.some(Self.words + ids, percent: 30))
        case 2: recordRejection(recording, "random", random.pick(ids), random.some(ids, percent: 50), random.some(ids, percent: 60), random.chance(50))
        case 3:
            recordStep(recording, "random", target: random.pick(Self.sources), current: random.chance(20) ? nil : random.pick(Self.sources),
                       recipes: random.pick(Self.recipes), canPostKeys: random.chance(50),
                       arguments: random.some(["a.b", "--quiet", "--select-only", "--select-onl\u{0079}"], percent: 30))
        default:
            recordRetry(recording, "random", current: random.chance(15) ? nil : random.pick(ids), target: random.pick(ids),
                        previous: random.chance(15) ? nil : random.pick(ids))
        }
    }
}
