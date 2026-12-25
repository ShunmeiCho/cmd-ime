// 激活配方: how a switch has to be made, recorded from SwitchActivationPolicy and ActivationRecipeStore.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

final class RecordRecipe: XCTestCase {
    private static let seed: UInt64 = 0x5245_4349_5045_5331

    func testRecord() throws {
        try requireRecording()
        let recording = Recording(className: "激活配方", file: "recipe.jsonl", prefix: "recipe",
                                  recorder: "crates/recorder/RecipeRecorder.swift", seed: Self.seed)
        var random = Random(seed: Self.seed)
        recordBuiltIn(recording)
        recordManualPlans(recording)
        recordManualFiles(recording)
        for _ in 0..<420 {
            recordPlan(recording, "random", target: randomSource(&random), current: random.chance(60) ? randomSource(&random) : nil,
                       recipes: randomRecipes(&random))
        }
        for _ in 0..<160 {
            recordFile(recording, "random", randomFile(&random))
        }
        precondition(recording.count(of: "constant") == SwitchActivationPolicy.builtInRecipes.count)
        precondition(recording.count(of: "constant") == recording.constantRows)
        precondition(recording.count(of: "random") >= 500)
        recording.save()
    }

    // MARK: Calls into the Swift code

    private func recordPlan(_ recording: Recording, _ kind: String, target: InputSourceInfo, current: InputSourceInfo?,
                            recipes: [ActivationRecipe], place: String? = nil, line: String? = nil) {
        let (target, targetJSON) = roundTrip(target)
        let currentTrip = current.map(roundTrip)
        let (recipes, recipesJSON) = roundTrip(recipes)
        let strategy = SwitchActivationPolicy.strategy(for: target, userRecipes: recipes)
        // The Swift code keeps the delay in seconds; the core in whole milliseconds.
        let seconds = SwitchActivationPolicy.kanaToSelectDelay(for: target, userRecipes: recipes)
        let needsKana = SwitchActivationPolicy.needsKanaPrelude(target: target, current: currentTrip?.0, userRecipes: recipes)
        let input = obj(["target": targetJSON, "current": currentTrip?.1 ?? .null, "recipes": recipesJSON])
        let answer = ok(obj(["strategy": .string(strategy.rawValue), "delayMs": .int(Int((seconds * 1000).rounded())),
                             "needsKana": .bool(needsKana)]))
        if let place, let line {
            recording.constant("recipe.plan", input, answer, table: "内置配方", place: place, line: line)
        } else {
            recording.add(kind, "recipe.plan", input, answer)
        }
    }

    private lazy var folder: URL = {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("cmd-ime-recorder-recipes")
        try! FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }()

    private func recordFile(_ recording: Recording, _ kind: String, _ text: String) {
        let url = folder.appendingPathComponent("activation-recipes.json")
        try! Data(text.utf8).write(to: url)
        let result = ActivationRecipeStore(url: url).load()
        try? FileManager.default.removeItem(at: url)
        let problems = result.problems.map { problem(of: $0, file: url.lastPathComponent) }
        let answer = ok(obj(["recipes": J.encoded(result.recipes), "problems": .array(problems)]))
        recording.add(kind, "recipe.readFile", obj(["text": .string(text)]), answer)
    }

    /// Which problem a worded problem is, found by wording each one the way ActivationRecipeStore does.
    private func problem(of words: String, file: String) -> J {
        if words == CoreLocalization.text("%@ is not valid: expected {\"recipes\": [...]}", file) {
            return obj(["kind": "invalidFile"])
        }
        for entry in 1...10_000 {
            if words == CoreLocalization.text("Recipe %@ was skipped: it needs \"sourceIDPrefix\" and a known \"strategy\".", String(entry)) {
                return obj(["kind": "unknownShape", "entry": .int(entry)])
            }
            if words == CoreLocalization.text("Recipe %@ was skipped: \"sourceIDPrefix\" is empty.", String(entry)) {
                return obj(["kind": "emptyPrefix", "entry": .int(entry)])
            }
        }
        preconditionFailure("a problem worded in an unknown way: \(words)")
    }

    // MARK: Built-in recipes, entry by entry

    private func recordBuiltIn(_ recording: Recording) {
        let source = SourceFile("Sources/KeyboardSwitcherCore/SwitchActivationPolicy.swift")
        let start = source.line(of: "public static let builtInRecipes")
        for recipe in SwitchActivationPolicy.builtInRecipes {
            let place = source.place(of: "ActivationRecipe(sourceIDPrefix: \(swiftLiteral(recipe.sourceIDPrefix))", from: start)
            let target = InputSourceInfo(id: recipe.sourceIDPrefix, localizedName: "Built in", languages: ["ja"], isSelectCapable: true)
            recordPlan(recording, "constant", target: target, current: nil, recipes: [], place: place, line: source.text(at: place))
        }
        recording.add("manual", "recipe.builtIn", obj([:]), ok(J.encoded(SwitchActivationPolicy.builtInRecipes)))
    }

    // MARK: Written by hand

    private func source(_ id: String, _ languages: [String] = ["ja"]) -> InputSourceInfo {
        InputSourceInfo(id: id, localizedName: "Made up", languages: languages, isSelectCapable: true)
    }

    private func recordManualPlans(_ recording: Recording) {
        let google = "com.google.inputmethod.Japanese.base"
        let english = source("com.apple.keylayout.ABC", ["en"])
        let cases: [(InputSourceInfo, InputSourceInfo?, [ActivationRecipe])] = [
            (source(google), nil, []),
            (source(google), english, []),
            (source(google), source("com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"), []),
            (source(google, ["en"]), english, []),
            (source(google, []), english, []),
            (source(google, ["JA_jp"]), english, []),
            (source(google, [" ja-JP "]), english, []),
            (source(google, ["\u{00A0}ja"]), english, []),
            (source(google, ["-ja"]), english, []),
            (source(google, ["en", "ja"]), english, []),
            (source(google), english, [ActivationRecipe(sourceIDPrefix: "com.google", strategy: .select)]),
            (source(google), english, [ActivationRecipe(sourceIDPrefix: "com.google", strategy: .kanaThenSelect, delayMs: 0)]),
            (source(google), english, [ActivationRecipe(sourceIDPrefix: "com.google", strategy: .kanaThenSelect, delayMs: -5)]),
            (source(google), english, [ActivationRecipe(sourceIDPrefix: "com.google", strategy: .kanaThenSelect, delayMs: 500)]),
            (source(google), english, [ActivationRecipe(sourceIDPrefix: "com.google", strategy: .kanaThenSelect, delayMs: 501)]),
            (source(google), english, [ActivationRecipe(sourceIDPrefix: "com.google", strategy: .kanaThenSelect, delayMs: Int.max)]),
            (source(google), english, [ActivationRecipe(sourceIDPrefix: "com.google", strategy: .kanaThenSelect, delayMs: Int.min)]),
            (source(google), english, [ActivationRecipe(sourceIDPrefix: "", strategy: .select)]),
            (source(google), english, [ActivationRecipe(sourceIDPrefix: "COM.GOOGLE", strategy: .select)]),
            (source("com.example.im"), english, [ActivationRecipe(sourceIDPrefix: "com.example", strategy: .kanaThenSelect, delayMs: 120)]),
            (source("com.example.im", ["zh-Hans"]), english, [ActivationRecipe(sourceIDPrefix: "com.example", strategy: .kanaThenSelect)]),
            (source("com.example.im"), english, [
                ActivationRecipe(sourceIDPrefix: "com.example", strategy: .kanaThenSelect, delayMs: 10),
                ActivationRecipe(sourceIDPrefix: "com.example.im", strategy: .select),
            ]),
            (source("caf\u{00E9}.im"), english, [ActivationRecipe(sourceIDPrefix: "cafe\u{0301}", strategy: .kanaThenSelect, delayMs: 30)]),
            (source("cafe\u{0301}.im"), english, [ActivationRecipe(sourceIDPrefix: "caf\u{00E9}", strategy: .kanaThenSelect, delayMs: 30)]),
            (source("cafe\u{0301}.im"), english, [ActivationRecipe(sourceIDPrefix: "cafe", strategy: .kanaThenSelect, delayMs: 30)]),
            (source("dev.ensan.inputmethod.azooKeyMac"), nil, []),
            (source("dev.ensan.inputmethod.azooKeyMac.Japanese"), english, []),
            (source("dev.ensan.inputmethod.azooKeyMacX"), english, []),
            (source("dev.ensan.inputmethod.azookeymac"), english, []),
        ]
        for (target, current, recipes) in cases {
            recordPlan(recording, "manual", target: target, current: current, recipes: recipes)
        }
    }

    private func recordManualFiles(_ recording: Recording) {
        let texts = [
            "", " ", "{}", "[]", "null", "\"recipes\"", #"{"recipes": {}}"#, #"{"recipes": null}"#, #"{"recipes": []}"#,
            #"{"recipes": [1, "a", null, [], {}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "kanaThenSelect", "delayMs": 60}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "kanaThenSelect", "delayMs": 60.0}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "kanaThenSelect", "delayMs": 60.5}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "kanaThenSelect", "delayMs": 6e1}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "kanaThenSelect", "delayMs": "60"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "kanaThenSelect", "delayMs": true}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "kanaThenSelect", "delayMs": null}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "kanaThenSelect", "delayMs": 99999999999999999999}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "kanaThenSelect", "delayMs": -1}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example", "strategy": "KanaThenSelect"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "com.example"}]}"#,
            #"{"recipes": [{"strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": 5, "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "   ", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "\t", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "\n", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "\u00a0", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "\u3000", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "\u200b", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "\u2028", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "\u0085", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": " a ", "strategy": "select", "extra": 1}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select"}, {"sourceIDPrefix": "", "strategy": "select"}, 3]}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "sourceIDPrefix": "b", "strategy": "select"}]}"#,
            #"{"recipes": [], "recipes": [{"sourceIDPrefix": "b", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select"},]}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select"}]} trailing"#,
            "\u{FEFF}{\"recipes\": [{\"sourceIDPrefix\": \"a\", \"strategy\": \"select\"}]}",
            "// a comment\n{\"recipes\": []}",
            #"{"recipes": [{"sourceIDPrefix": "\ud800", "strategy": "select"}]}"#,
            #"{"other": 1, "recipes": [{"sourceIDPrefix": "x", "strategy": "select", "delayMs": 0}]}"#,
            // Where JSONSerialization is looser or stricter than a plain JSON reader.
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select",}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select"}],}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select"},,]}"#,
            #"{"recipes": [,]}"#,
            #"{,"recipes": []}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select"}] , }"#,
            "{\"recipes\": [{\"sourceIDPrefix\": \"a\", \"strategy\": \"select\"}\n,\n]}",
            #"{"recipes": [{"sourceIDPrefix": "a,]", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "a\",}", "strategy": "select"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select", "strategy": "kanaThenSelect"}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select"}, {"sourceIDPrefix": "b", "sourceIDPrefix": "", "strategy": "select"}]}"#,
            #"{"recipes": [], "recipes": "x"}"#,
            #"{"recipes": "x", "recipes": []}"#,
            #"{"recipes": [], "recipe\u0073": [{"sourceIDPrefix": "b", "strategy": "select"}]}"#,
            "\u{FEFF}\u{FEFF}{\"recipes\": []}",
            " \u{FEFF}{\"recipes\": []}",
            "{\"recipes\": []}\u{FEFF}",
            #"{"recipes": [], "x": 1e400}"#,
            #"{"recipes": [], "x": -1e400}"#,
            #"{"recipes": [], "x": 1e-400}"#,
            #"{"recipes": [], "x": -0}"#,
            #"{"recipes": [], "x": 1E2}"#,
            #"{"recipes": [], "x": 01}"#,
            #"{"recipes": [], "x": NaN}"#,
            #"{"recipes": [], "x": "\u0000"}"#,
            " {\"recipes\": []} ",
            "\n\t{\"recipes\": []}\r\n",
            "{\"recipes\": []}\u{00A0}",
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select"}]}{"recipes": []}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "kanaThenSelect", "delayMs": -1e400}]}"#,
            #"{"recipes": [{"sourceIDPrefix": "a", "strategy": "select", "extra": -1e400}, {"sourceIDPrefix": "b", "strategy": "select"}]}"#,
        ]
        for text in texts {
            recordFile(recording, "manual", text)
        }
    }

    // MARK: Random

    private static let ids = [
        "com.google.inputmethod.Japanese", "com.google.inputmethod.Japanese.Roman", "com.google.inputmethod.Japanese.base",
        "com.google.inputmethod.Japanese.FullWidthRoman", "com.google.inputmethod.japanese", "dev.ensan.inputmethod.azooKeyMac",
        "dev.ensan.inputmethod.azooKeyMac.Japanese", "dev.ensan.inputmethod.azooKeyMac.Roman", "com.apple.keylayout.ABC",
        "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", "com.apple.inputmethod.SCIM.ITABC",
        "com.tencent.inputmethod.wetype.pinyin", "com.example.im", "com.example.im.ja", "caf\u{00E9}.im", "cafe\u{0301}.im", "",
    ]
    private static let languages: [[String]] = [
        ["ja"], ["ja"], ["ja-JP"], ["ja_JP"], ["JA"], [" ja "], ["\u{3000}ja"], ["en"], ["en", "ja"], ["ja", "en"], ["zh-Hans"],
        ["zh-Hant"], [], [""], ["-"], ["_ja"], ["jA-Latn"], ["ko"], ["\u{0130}"],
    ]

    private func randomSource(_ random: inout Random) -> InputSourceInfo {
        InputSourceInfo(id: random.pick(Self.ids), localizedName: random.pick(["A", "あ", ""]),
                        languages: random.pick(Self.languages), isSelectCapable: random.chance(85))
    }

    private func randomPrefix(_ random: inout Random) -> String {
        let id = random.pick(Self.ids)
        let scalars = Array(id.unicodeScalars)
        var out = String(String.UnicodeScalarView(scalars.prefix(random.within(0...scalars.count))))
        if random.chance(10) { out = out.uppercased() }
        if random.chance(5) { out += "x" }
        return out
    }

    private func randomDelay(_ random: inout Random) -> Int? {
        random.pick([nil, nil, 0, 1, 20, 60, 120, 499, 500, 501, 10_000, -1, -500, random.within(-100...700)])
    }

    private func randomRecipes(_ random: inout Random) -> [ActivationRecipe] {
        (0..<random.within(0...3)).map { _ in
            ActivationRecipe(sourceIDPrefix: randomPrefix(&random), strategy: random.chance(60) ? .kanaThenSelect : .select,
                             delayMs: randomDelay(&random))
        }
    }

    private func randomEntry(_ random: inout Random) -> String {
        var fields: [String] = []
        if random.chance(85) {
            let prefix = random.chance(15) ? random.pick(["", " ", "\\t", "\\n", "\\u00a0", "\\u3000", "\\u200b"]) : randomPrefix(&random)
            fields.append("\"sourceIDPrefix\": \(random.chance(5) ? "7" : J.string(prefix).text.replacingOccurrences(of: "\\\\", with: "\\"))")
        }
        if random.chance(85) {
            fields.append("\"strategy\": \(random.pick(["\"select\"", "\"kanaThenSelect\"", "\"kana\"", "null", "1"]))")
        }
        if random.chance(50) {
            let delay = random.pick(["60", "0", "-3", "500", "900", "60.0", "60.5", "\"60\"", "null", "1e2", "true"])
            fields.append("\"delayMs\": \(delay)")
        }
        if random.chance(10) { fields.append("\"note\": \"x\"") }
        let entry = "{" + random.shuffled(fields).joined(separator: ", ") + "}"
        return random.chance(8) ? random.pick(["1", "\"x\"", "null", "[]", "true"]) : entry
    }

    private func randomFile(_ random: inout Random) -> String {
        let entries = (0..<random.within(0...5)).map { _ in randomEntry(&random) }
        let list = "[" + entries.joined(separator: random.pick([", ", ",\n  "])) + "]"
        switch random.below(20) {
        case 0: return list
        case 1: return "{\"recipe\": \(list)}"
        case 2: return "{\"recipes\": \(list)"
        default: return random.chance(20) ? "{\"version\": 1, \"recipes\": \(list)}" : "{\"recipes\": \(list)}"
        }
    }
}
