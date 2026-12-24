// 快捷键: shortcut text to trigger and back, recorded from ShortcutParser and KeyTrigger.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

final class RecordShortcut: XCTestCase {
    private static let seed: UInt64 = 0x5348_4F52_5443_5554
    private lazy var source = SourceFile("Sources/KeyboardSwitcherCore/ShortcutParser.swift")

    func testRecord() throws {
        try requireRecording()
        let recording = Recording(className: "快捷键", file: "shortcut.jsonl", prefix: "shortcut",
                                  recorder: "crates/recorder/ShortcutRecorder.swift", seed: Self.seed)
        var random = Random(seed: Self.seed)
        let tables = recordTables(recording)
        recordManual(recording)
        recordRandomParse(recording, &random, tables: tables)
        recordRandomText(recording, &random, tables: tables)
        recordRandomSides(recording, &random, tables: tables)
        recordRandomOneShot(recording, &random)
        precondition(recording.count(of: "constant") == recording.constantRows)
        precondition(recording.count(of: "constant") == keyCodes.count + modifierAliases.count + oneShotModifiers.count)
        precondition(recording.count(of: "random") >= 500)
        recording.save()
    }

    // MARK: Calls into the Swift code

    private func parse(_ text: String) -> J {
        do {
            return ok(J.encoded(try ShortcutParser.parse(text)))
        } catch let error as ShortcutParserError {
            switch error {
            case .empty: return fail("empty")
            case let .unknownKey(key): return fail("unknownKey", .string(key))
            case let .missingKey(text): return fail("missingKey", .string(text))
            case let .duplicateModifier(token): return fail("duplicateModifier", .string(token))
            }
        } catch {
            preconditionFailure("ShortcutParser threw \(error)")
        }
    }

    private func addParse(_ recording: Recording, _ kind: String, _ text: String) {
        recording.add(kind, "shortcut.parse", obj(["text": .string(text)]), parse(text))
    }

    private func addText(_ recording: Recording, _ kind: String, _ trigger: KeyTrigger) {
        let (back, input) = roundTrip(trigger)
        let answer = obj(["text": .string(back.displayName), "modifiers": list(back.modifierKeyNames)])
        recording.add(kind, "shortcut.text", obj(["trigger": input]), ok(answer))
    }

    // MARK: Tables, entry by entry in the order the source lists them

    struct Tables {
        var keys: [String]
        var modifiers: [String]
        var oneShot: [String]
    }

    /// The keys of a table in the order of their lines in the source, checked to be all of them.
    private func ordered<V>(_ table: [String: V], after declaration: String, entry: (String) -> String) -> [(String, String)] {
        let start = source.line(of: declaration)
        let placed = table.keys.map { key in (key, source.place(of: entry(key), from: start)) }
        let sorted = placed.sorted { line(of: $0.1) < line(of: $1.1) }
        precondition(Set(sorted.map(\.1)).count == table.count, "every entry stands on its own line")
        return sorted
    }

    private func line(of place: String) -> Int {
        Int(place.split(separator: ":").last!)!
    }

    private func recordTables(_ recording: Recording) -> Tables {
        let oneShot = ordered(oneShotModifiers, after: "let oneShotModifiers:") { "    \(swiftLiteral($0)): KeyTrigger(kind: .oneShotModifier" }
        var oneShotRows: [J] = []
        for (alias, place) in oneShot {
            let trigger = oneShotModifiers[alias]!
            let value = obj(["alias": .string(alias), "keyCode": .int(trigger.keyCode), "keyName": .string(trigger.keyName)])
            oneShotRows.append(value)
            recording.constant("shortcut.parse", obj(["text": .string(alias)]), parse(alias), table: "别名", place: place,
                               line: source.text(at: place))
        }
        let modifiers = ordered(modifierAliases, after: "let modifierAliases:") { "    \(swiftLiteral($0)): ." }
        var modifierRows: [J] = []
        for (alias, place) in modifiers {
            let value = obj(["alias": .string(alias), "modifier": .string(modifierAliases[alias]!.rawValue)])
            modifierRows.append(value)
            // A modifier alias names a modifier only in front of a key.
            let text = "\(alias)+a"
            recording.constant("shortcut.parse", obj(["text": .string(text)]), parse(text), table: "别名", place: place,
                               line: source.text(at: place))
        }
        let keys = ordered(keyCodes, after: "let keyCodes:") { "    \(swiftLiteral($0)): KeyCodeAlias(" }
        var keyRows: [J] = []
        for (alias, place) in keys {
            let key = keyCodes[alias]!
            let value = obj(["alias": .string(alias), "keyCode": .int(key.code), "keyName": .string(key.name)])
            keyRows.append(value)
            recording.constant("shortcut.parse", obj(["text": .string(alias)]), parse(alias), table: "键名", place: place,
                               line: source.text(at: place))
        }
        recording.add("manual", "shortcut.tables", obj([:]),
                      ok(obj(["oneShot": .array(oneShotRows), "modifiers": .array(modifierRows), "keys": .array(keyRows)])))
        return Tables(keys: keys.map(\.0), modifiers: modifiers.map(\.0), oneShot: oneShot.map(\.0))
    }

    // MARK: Written by hand

    private func recordManual(_ recording: Recording) {
        let texts = [
            "", " ", "\n\t", "+", "++", " + ", "cmd+", "+a", "cmd++a", "cmd+ +a", "cmd+cmd+a", "cmd+command+a",
            "left-cmd+right-cmd+a", "left-fn+a", "right-caps-lock+a", "left-capslock+a", "fn+a", "caps-lock+a",
            "shift", "Shift", "cmd", "left-shift", "LEFT_SHIFT", "Left Shift", "lshift", "double-right-shift",
            "Double_Right_Shift", "double-", "double-a", "double-caps-lock", "double-fn", "double-lcmd",
            "double-left-shift+a", "right-shift+a", "⌘+a", "⌘⇧+k", "⌘⇧k", "⌥+space", "⌃+⌥+delete", "⇪+a", "⇧",
            "cmd + space", "Ctrl+Alt+Delete", "\u{00A0}cmd+a\u{00A0}", "\u{3000}cmd+a", "cmd+\u{2003}a",
            "\u{200B}cmd+a", "cmd+a\u{0085}", "cmd+\u{212A}", "cmd+İ", "cmd+ΑΣ", "cmd+ß", "cmd+F13", "cmd+f12",
            "cmd+ENTER", "cmd+return", "cmd+arrow_left", "cmd+arrow left", "cmd+\\", "cmd+'", "cmd+`", "cmd+-",
            "cmd+_", "cmd+=", "hyper+a", "a+cmd", "a+b", "cmd+a+b", "opt+ctl+meta+a", "control+option+command+shift+fn+a",
            "left-option+right-option+a", "left-option+option+a", "right-command+left-shift+tab", "esc", "backspace",
            "cmd+e\u{0301}", "cmd+\u{00E9}", "Cmd+A", "CMD+SPACE", "cmd\t+\ta", "cmd\n+a",
        ]
        for text in texts {
            addParse(recording, "manual", text)
        }
        // Display text keeps modifiers in the order a file gives them.
        let written = [
            #"{"kind":"keyPress","keyCode":0,"keyName":"a","modifiers":["shift","command"]}"#,
            #"{"kind":"keyPress","keyCode":0,"keyName":"a","modifiers":["shift","command"],"modifierSides":{"shift":"right"}}"#,
            #"{"kind":"keyPress","keyCode":0,"keyName":"a","modifiers":["fn","capsLock"],"modifierSides":{"fn":"left","capsLock":"right"}}"#,
            #"{"kind":"keyPress","keyCode":0,"keyName":"a","modifiers":[],"modifierSides":{"shift":"left"}}"#,
            #"{"kind":"keyPress","keyCode":0,"keyName":"a","modifiers":["option"],"modifierSides":{"option":"middle"}}"#,
            #"{"kind":"keyPress","keyCode":0,"keyName":"a","modifiers":["option"],"modifierSides":"left"}"#,
            #"{"kind":"oneShotModifier","keyCode":60,"keyName":"right-shift","modifiers":["shift"],"modifierSides":{"shift":"right"}}"#,
            #"{"kind":"oneShotModifier","gesture":"doubleTap","keyCode":60,"keyName":"right-shift","modifiers":[]}"#,
            #"{"kind":"keyPress","gesture":"doubleTap","keyCode":49,"keyName":"space","modifiers":["command","command"]}"#,
            #"{"kind":"keyPress","keyCode":49,"keyName":"","modifiers":[]}"#,
        ]
        for text in written {
            addText(recording, "manual", try! JSONDecoder().decode(KeyTrigger.self, from: Data(text.utf8)))
        }
    }

    // MARK: Random

    private static let spaces = [" ", "  ", "\t", "\n", "\u{00A0}", "\u{3000}", "\u{2003}", "\u{200B}", "\u{0085}", "\r\n"]
    private static let symbols = ["⌘", "⌥", "⌃", "⇧", "⇪"]
    private static let strangers = ["hyper", "super", "win", "l", "r", "left", "right", "double", "f13", "f0", "numpad1",
                                    "ü", "İ", "ß", "Σ", "\u{212A}", "e\u{0301}", "\u{00E9}", "a b", "a_b", "", "-", "_", "++",
                                    "left-", "right-", "left-left-cmd", "double-double-rshift", "日本"]

    private func varied(_ word: String, _ random: inout Random) -> String {
        var out = word
        if random.chance(20) { out = out.uppercased() }
        if random.chance(10), let first = out.first { out = String(first).uppercased() + out.dropFirst() }
        if random.chance(15) { out = out.replacingOccurrences(of: "-", with: "_") }
        if random.chance(8) { out = out.replacingOccurrences(of: "-", with: " ") }
        if random.chance(10) { out = random.pick(Self.spaces) + out }
        if random.chance(10) { out += random.pick(Self.spaces) }
        return out
    }

    private func modifierWord(_ random: inout Random, tables: Tables) -> String {
        switch random.below(10) {
        case 0: return random.pick(Self.symbols)
        case 1, 2: return random.pick(["left-", "right-", "l", "r"]) + random.pick(tables.modifiers)
        case 3: return random.pick(tables.oneShot)
        default: return random.pick(tables.modifiers)
        }
    }

    private func keyWord(_ random: inout Random, tables: Tables) -> String {
        switch random.below(10) {
        case 0: return random.pick(Self.strangers)
        case 1: return random.pick(tables.modifiers)
        default: return random.pick(tables.keys)
        }
    }

    private func recordRandomParse(_ recording: Recording, _ random: inout Random, tables: Tables) {
        for _ in 0..<420 {
            let text: String
            switch random.below(10) {
            case 0:
                // A modifier key on its own, maybe tapped twice.
                let word = random.chance(80) ? random.pick(tables.oneShot) : random.pick(Self.strangers)
                text = varied((random.chance(40) ? "double-" : "") + word, &random)
            case 1:
                // Modifiers with no key.
                let count = random.within(1...3)
                text = (0..<count).map { _ in varied(modifierWord(&random, tables: tables), &random) }.joined(separator: "+")
            case 2:
                // Made of the characters shortcuts are made of.
                let pieces = ["+", "-", "_", " ", "⌘", "⇧", "a", "cmd", "shift", "left", "double", "\t", "Z"]
                text = (0..<random.within(0...8)).map { _ in random.pick(pieces) }.joined()
            default:
                let count = random.within(0...4)
                var words = (0..<count).map { _ in varied(modifierWord(&random, tables: tables), &random) }
                words.append(varied(keyWord(&random, tables: tables), &random))
                let separator = random.chance(85) ? "+" : random.pick([" + ", "++", "+ +", "+\t"])
                text = (random.chance(10) ? random.pick(Self.spaces) : "") + words.joined(separator: separator)
            }
            addParse(recording, "random", text)
        }
    }

    private func randomTrigger(_ random: inout Random, tables: Tables) -> KeyTrigger {
        let kind: TriggerKind = random.chance(30) ? .oneShotModifier : .keyPress
        let gesture: TriggerGesture = random.chance(25) ? .doubleTap : .tap
        let name: String
        let code: Int
        if kind == .oneShotModifier {
            let trigger = oneShotModifiers[random.pick(tables.oneShot)]!
            (name, code) = (trigger.keyName, trigger.keyCode)
        } else if random.chance(90) {
            let key = keyCodes[random.pick(tables.keys)]!
            (name, code) = (key.name, key.code)
        } else {
            (name, code) = (random.pick(Self.strangers), random.within(0...130))
        }
        var modifiers = random.some(Modifier.allCases, percent: 35)
        if random.chance(5), let first = modifiers.first { modifiers.append(first) }
        var sides: [String: J] = [:]
        for modifier in Modifier.allCases where random.chance(30) {
            sides[modifier.rawValue] = .string(random.chance(50) ? "left" : "right")
        }
        var fields: [String: J] = [
            "kind": .string(kind.rawValue), "keyCode": .int(code), "keyName": .string(name),
            "modifiers": list(modifiers.map(\.rawValue)),
        ]
        if random.chance(80) { fields["gesture"] = .string(gesture.rawValue) }
        if !sides.isEmpty { fields["modifierSides"] = .object(sides) }
        return try! JSONDecoder().decode(KeyTrigger.self, from: Data(J.object(fields).text.utf8))
    }

    private func recordRandomText(_ recording: Recording, _ random: inout Random, tables: Tables) {
        for _ in 0..<160 {
            addText(recording, "random", randomTrigger(&random, tables: tables))
        }
    }

    private func recordRandomSides(_ recording: Recording, _ random: inout Random, tables: Tables) {
        for _ in 0..<100 {
            let (trigger, input) = roundTrip(randomTrigger(&random, tables: tables))
            var sides: [Modifier: ModifierSide] = [:]
            for modifier in Modifier.allCases where random.chance(40) {
                sides[modifier] = random.chance(50) ? .left : .right
            }
            let written = J.object(Dictionary(uniqueKeysWithValues: sides.map { ($0.key.rawValue, J.string($0.value.rawValue)) }))
            let answer = J.encoded(trigger.requiringSides(sides))
            recording.add("random", "shortcut.requiringSides", obj(["trigger": input, "sides": written]), ok(answer))
        }
    }

    private func recordRandomOneShot(_ recording: Recording, _ random: inout Random) {
        let monitor = madeUpMonitor()
        // Every key code around the modifier keys by hand, then random ones.
        let codes = Array(50...65).map { ("manual", $0) } + (0..<44).map { _ in ("random", random.within(-2...140)) }
        for (kind, code) in codes {
            let answer = monitor.modifierTrigger(forKeyCode: code).map(J.encoded) ?? .null
            recording.add(kind, "shortcut.oneShot", obj(["keyCode": .int(code)]), ok(answer))
        }
    }
}
