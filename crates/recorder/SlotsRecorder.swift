// 槽: which source a slot resolves to, and adding, removing, restoring, moving,
// renaming and recolouring slots, recorded from InputSourceMatcher and the SwitcherConfig slot edits.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

final class RecordSlots: XCTestCase {
    private static let seed: UInt64 = 0x534C_4F54_534D_4154
    /// Symbol cases with their Swift character count, for the 字数 comparison.
    private var symbolCounts: [String] = []

    func testRecord() throws {
        try requireRecording()
        let recording = Recording(className: "槽", file: "slots.jsonl", prefix: "slots",
                                  recorder: "crates/recorder/SlotsRecorder.swift", seed: Self.seed)
        var random = Random(seed: Self.seed)
        recordSymbols(recording)
        recordManual(recording)
        recordRandomMatching(recording, &random)
        recordRandomEdits(recording, &random)
        recordTwoSpellings(recording)
        recordMoreSpellings(recording)
        recordComposedIDs(recording)
        precondition(recording.count(of: "random") >= 500)
        recording.save()
        if let folder = Place.env("CMD_IME_EVIDENCE_DIR") {
            let text = "向量\t符号（码位）\tSwift 字数\tSwift 认可\n" + symbolCounts.joined(separator: "\n") + "\n"
            try Data(text.utf8).write(to: URL(fileURLWithPath: folder).appendingPathComponent("symbol-counts.tsv"))
        }
    }

    // MARK: Answers

    private func error(_ error: SlotError) -> J {
        switch error {
        case .sourceAlreadyUsed: return fail("sourceAlreadyUsed")
        case .lastSlot: return fail("lastSlot")
        case .invalidName: return fail("invalidName")
        case .duplicateName: return fail("duplicateName")
        case let .invalidTintHex(input): return fail("invalidTint", .string(input))
        case let .unknownSlot(id): return fail("unknownSlot", .string(id.rawValue))
        case let .slotAlreadyExists(id): return fail("slotAlreadyExists", .string(id.rawValue))
        case .invalidSource: return fail("invalidSource")
        case let .invalidSymbol(input): return fail("invalidSymbol", .string(input))
        }
    }

    private func attempt(_ body: () throws -> J) -> J {
        do {
            return try body()
        } catch let failure as SlotError {
            return error(failure)
        } catch {
            preconditionFailure("not a slot error: \(error)")
        }
    }

    func edit(_ body: () throws -> SwitcherConfig) -> J {
        attempt { ok(obj(["config": J.encoded(try body())])) }
    }

    private func removedJSON(_ removed: RemovedSlot) -> J {
        obj([
            "slot": J.encoded(removed.slot),
            "index": .int(removed.index),
            "bindings": .array(removed.bindings.map(entryJSON)),
            "preference": removed.preference.map(J.encoded) ?? .null,
            "customIndicatorColorHex": str(removed.customIndicatorColorHex),
            "givenBack": removed.givenBack.map(J.encoded) ?? .null,
        ])
    }

    private func entryJSON(_ entry: RemovedSlot.BindingEntry) -> J {
        obj(["offset": .int(entry.offset), "binding": J.encoded(entry.binding)])
    }

    func ids(_ sources: [InputSourceInfo]) -> J { list(sources.map(\.id)) }

    // MARK: The symbols the lead asked for, each on both sides of the limit of two

    private func recordSymbols(_ recording: Recording) {
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"
        let coder = "\u{1F469}\u{200D}\u{1F4BB}"
        let japan = "\u{1F1EF}\u{1F1F5}"
        let china = "\u{1F1E8}\u{1F1F3}"
        let letterJ = "\u{1F1EF}"
        let heartEmoji = "\u{2764}\u{FE0F}"
        let heartText = "\u{2764}\u{FE0E}"
        let thumb = "\u{1F44D}\u{1F3FD}"
        let acute = "e\u{0301}"
        let ga = "\u{304B}\u{3099}"
        let han = "\u{1112}\u{1161}\u{11AB}"
        let symbols = [
            family, family + coder, family + coder + "A", "A" + coder, coder + coder + coder,
            japan, japan + china, japan + china + japan, letterJ, letterJ + "A", japan + letterJ, japan + china + "A",
            letterJ + letterJ + letterJ,
            heartEmoji, heartText, heartEmoji + heartText, heartEmoji + heartText + "A", "A" + heartEmoji, heartText + heartText + heartText,
            thumb, thumb + thumb, thumb + thumb + thumb, thumb + "A", "\u{1F3FD}",
            acute, acute + acute, acute + acute + acute, "A" + acute, "e\u{0301}\u{0301}", "e\u{0301}\u{0301}e",
            ga, ga + ga, ga + ga + ga, "A" + ga, "\u{3099}",
            han, han + han, han + han + han, "A" + han, "\u{1112}\u{1161}", "\u{1112}\u{1161}\u{11AB}\u{1112}",
        ]
        let config = SwitcherConfig.default
        let (_, input) = MadeUp.trip(config)
        for symbol in symbols {
            let answer = edit { try config.settingSlotSymbol(symbol, for: .english) }
            let id = recording.add("manual", "slots.symbol", obj(["config": input, "slot": "english", "symbol": .string(symbol)]), answer)
            let valid = SlotSymbolResolver.validatedOverride(symbol)
            let validID = recording.add("manual", "slots.validSymbol", obj(["symbol": .string(symbol)]), ok(str(valid)))
            let scalars = symbol.unicodeScalars.map { String(format: "U+%04X", $0.value) }.joined(separator: " ")
            for vector in [id, validID] {
                symbolCounts.append("\(vector)\t\(scalars)\t\(symbol.count)\t\(valid != nil ? "yes" : "no")")
            }
        }
    }

    // MARK: Written by hand

    private func source(_ id: String) -> InputSourceInfo {
        MadeUp.sources.first { $0.id == id }!
    }

    private func recordManual(_ recording: Recording) {
        let config = SwitcherConfig.default
        let (_, input) = MadeUp.trip(config)
        let sources = MadeUp.sources
        let sourcesJSON = J.encoded(sources)
        for query in ["english", "English", "ENGLISH", "japanese", "Japanese ", "", "chinese", "gone", "Chinese", "eNgLiSh"] {
            recording.add("manual", "slots.find", obj(["config": input, "query": .string(query)]), ok(str(config.slot(matching: query)?.id.rawValue)))
        }
        var renamed = config
        renamed.slots[0].name = "Stra\u{00DF}e"
        renamed.slots[1].name = "STRASSE"
        let (renamedBack, renamedInput) = MadeUp.trip(renamed)
        for query in ["strasse", "Straße", "STRASSE", "straße", "\u{0130}", "i"] {
            recording.add("manual", "slots.find", obj(["config": renamedInput, "query": .string(query)]),
                          ok(str(renamedBack.slot(matching: query)?.id.rawValue)))
        }
        for name in ["", " ", "\n", "English", "english", " ENGLISH ", "Japanese", "Work", "\u{00A0}Work\u{3000}", "Caf\u{00E9}"] {
            for slot in ["chinese", "gone"] {
                let answer = edit { try config.renamingSlot(InputRole(rawValue: slot), to: name) }
                recording.add("manual", "slots.rename", obj(["config": input, "slot": .string(slot), "name": .string(name)]), answer)
            }
        }
        for tint in ["#4d8cff", "4D8CFF", " #4D8CFF ", "#4D8CF", "#4D8CFFF", "##4D8CFF", "#GGGGGG", "", "#", "\u{FF03}4D8CFF",
                     "#\u{FF14}D8CFF", "#4D8CFF\n"] {
            let answer = edit { try config.settingSlotTint(tint, for: .japanese) }
            recording.add("manual", "slots.tint", obj(["config": input, "slot": "japanese", "tint": .string(tint)]), answer)
        }
        for symbol in [nil, "", " ", "A", "AB", "ABC", "\n", "A\u{0007}", "\u{200B}A", "A\u{2028}"] as [String?] {
            let answer = edit { try config.settingSlotSymbol(symbol, for: .chinese) }
            recording.add("manual", "slots.symbol", obj(["config": input, "slot": "chinese", "symbol": str(symbol)]), answer)
        }
        for (from, to) in [(0, 2), (2, 0), (1, 1), (-1, 0), (3, 0), (0, 99), (0, -5), (Int.max, 0), (0, Int.min)] {
            recording.add("manual", "slots.moveTo", obj(["config": input, "from": .int(from), "to": .int(to)]),
                          ok(obj(["config": J.encoded(config.movingSlot(from: from, to: to))])))
        }
        for (slot, offset) in [("english", 1), ("english", -1), ("japanese", 1), ("chinese", Int.max), ("chinese", Int.min), ("gone", 1)] {
            recording.add("manual", "slots.moveBy", obj(["config": input, "slot": .string(slot), "offset": .int(offset)]),
                          ok(obj(["config": J.encoded(config.movingSlot(InputRole(rawValue: slot), by: offset))])))
        }
        // Adding: names, languages and where the new slot goes.
        let adds: [(String, String?, Int?)] = [
            ("com.apple.inputmethod.Korean.2SetKorean", nil, nil), ("com.apple.keylayout.Vietnamese", nil, 0),
            ("com.apple.keylayout.British", nil, nil), ("com.apple.keylayout.ABC", nil, nil), ("com.example.mixed", " Mixed ", -3),
            ("com.example.mixed", "", nil), ("com.example.mixed", "  ", 99), ("com.apple.CharacterPaletteIM", nil, nil),
            ("com.apple.inputmethod.SCIM", nil, nil), ("com.tencent.inputmethod.wetype.pinyin", nil, 1),
            ("com.example.upper", nil, nil),
        ]
        for (id, name, index) in adds {
            recordAdd(recording, "manual", config, input, source(id), name: name, index: index)
        }
        let made = [
            InputSourceInfo(id: " ", localizedName: "Blank", languages: ["en"], isSelectCapable: true),
            InputSourceInfo(id: "com.example.dictation", localizedName: "Talk", languages: ["en"], isSelectCapable: true),
            InputSourceInfo(id: "com.example.th", localizedName: "Thai", languages: ["th"], isSelectCapable: true),
            InputSourceInfo(id: "com.example.none", localizedName: "No Language", languages: [], isSelectCapable: true),
            InputSourceInfo(id: "com.example.odd", localizedName: "Ünïcode Näme!", languages: ["xx"], isSelectCapable: true),
            InputSourceInfo(id: "com.example.yue", localizedName: "Cantonese", languages: ["yue-Hant"], isSelectCapable: true),
            InputSourceInfo(id: "com.example.symbols", localizedName: "Math Symbols", languages: ["en"], isSelectCapable: true),
        ]
        for source in made {
            recordAdd(recording, "manual", config, input, source, name: nil, index: nil)
        }
        // Removing the last slot, a slot with a Toggle, and restoring it on a changed board.
        var one = config
        one.slots = [config.slots[0]]
        let (oneBack, oneInput) = MadeUp.trip(one)
        recordRemove(recording, "manual", oneBack, oneInput, "english")
        recordRemove(recording, "manual", config, input, "gone")
        var toggled = config
        toggled.bindings.append(KeyBinding(trigger: try! ShortcutParser.parse("right-option"),
                                           action: .toggleSlots(.chinese, .japanese, takenFrom: .japanese)))
        let (toggledBack, toggledInput) = MadeUp.trip(toggled)
        for slot in ["japanese", "chinese", "english"] {
            recordRemove(recording, "manual", toggledBack, toggledInput, slot)
            if let receipt = try? toggledBack.removingSlotWithReceipt(InputRole(rawValue: slot)) {
                recordRestore(recording, "manual", receipt.config, receipt.removed)
                recordRestore(recording, "manual", toggledBack, receipt.removed)
            }
        }
        recording.add("manual", "match.selectable", obj(["sources": sourcesJSON]), ok(ids(InputSourceMatcher.selectableSources(from: sources))))
        recording.add("manual", "slots.detected", obj(["sources": sourcesJSON]), ok(obj(["config": J.encoded(SwitcherConfig.detected(from: sources))])))
        recording.add("manual", "slots.detected", obj(["sources": .array([])]), ok(obj(["config": J.encoded(SwitcherConfig.detected(from: []))])))
        for source in sources {
            recording.add("manual", "match.primaryLanguage", obj(["source": J.encoded(source)]), ok(str(source.primaryLanguage)))
        }
    }

    /// The same letters stored two ways: é as U+00E9 or e and U+0301, ガ as U+30AC or カ and U+3099. Added after the
    /// first recording, so these go last and no earlier case changes its id.
    private func recordTwoSpellings(_ recording: Recording) {
        let ga = "\u{30AC}", gaApart = "\u{30AB}\u{3099}"
        let cafe = "caf\u{00E9}", cafeApart = "cafe\u{0301}"
        // A slot with no source and no language prefix, found by a part of the source's name only.
        let names: [(String, String, String)] = [(ga, gaApart, "ja"), (gaApart, ga, "ja"), (gaApart + "\u{5165}\u{529B}", "\u{30AB}", "ja"),
                                                 (cafeApart, "cafe", "fr")]
        for (name, fragment, language) in names {
            var config = SwitcherConfig.default
            config.inputSources["chinese"] = RoleInputSourcePreference(nameContains: [fragment])
            let (back, input) = MadeUp.trip(config)
            let sources = [InputSourceInfo(id: "com.example.spelled", localizedName: name, languages: [language], isSelectCapable: true)]
            let match = InputSourceMatcher.match(for: .chinese, sources: sources, config: back)
            recording.add("manual", "match.find", obj(["slot": "chinese", "sources": J.encoded(sources), "config": input]),
                          ok(obj(["source": str(match.source?.id), "tier": .string(match.tier.rawValue), "value": str(match.matchedValue)])))
        }
        // One slot is named café with U+00E9; another is renamed café and CAFÉ with U+0301.
        var named = SwitcherConfig.default
        named.slots[0].name = cafe
        let (namedBack, namedInput) = MadeUp.trip(named)
        for name in [cafeApart, "CAFE\u{0301}"] {
            recording.add("manual", "slots.rename", obj(["config": namedInput, "slot": "chinese", "name": .string(name)]),
                          edit { try namedBack.renamingSlot(.chinese, to: name) })
        }
        recording.add("manual", "slots.find", obj(["config": namedInput, "query": .string(cafeApart)]),
                      ok(str(namedBack.slot(matching: cafeApart)?.id.rawValue)))
    }

    /// Code points as U+ hex, to name a case by what it holds.
    func points(_ text: String) -> String {
        text.unicodeScalars.map { String(format: "U+%04X", $0.value) }.joined(separator: " ")
    }

    /// Letters that combine, join or are stored two ways, where a slot, a source or a pin is looked up. Added after
    /// the second recording, so these go last and no earlier case changes its id.
    private func recordMoreSpellings(_ recording: Recording) {
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"
        let hanApart = "\u{1112}\u{1161}\u{11AB}"
        // A slot with no source and no language prefix, found by a part of the source's name only.
        let names: [(String, String)] = [
            ("x\u{0302}y", "x"), ("x\u{0302}y", "x\u{0302}"), ("x\u{0302}y", "y"),
            (family, "\u{1F468}"), (family, "\u{1F467}"), (family, family),
            ("\u{1F1EF}\u{1F1F5}", "\u{1F1EF}"), (hanApart, "\u{1112}\u{1161}"), (hanApart, "\u{D55C}"),
            ("e\u{0301}", "\u{0301}"),
        ]
        for (name, fragment) in names {
            var config = SwitcherConfig.default
            config.inputSources["chinese"] = RoleInputSourcePreference(nameContains: [fragment])
            let (back, input) = MadeUp.trip(config)
            let sources = [InputSourceInfo(id: "com.example.spelled", localizedName: name, languages: ["xx"], isSelectCapable: true)]
            let match = InputSourceMatcher.match(for: .chinese, sources: sources, config: back)
            recording.add("manual", "match.find", obj(["slot": "chinese", "sources": J.encoded(sources), "config": input]),
                          ok(obj(["source": str(match.source?.id), "tier": .string(match.tier.rawValue), "value": str(match.matchedValue)])),
                          extra: ["case": .string("name \(points(name)), fragment \(points(fragment))")])
        }
        let cafe = "caf\u{00E9}", cafeApart = "cafe\u{0301}"
        // Slot A pins the source and looks for café, slot B looks for "made"; the source is "Made café" the other way.
        for (wanted, named) in [(cafe, cafeApart), (cafeApart, cafe)] {
            var config = SwitcherConfig.default
            config.inputSources["chinese"] = RoleInputSourcePreference(preferredIDs: ["com.example.made"], nameContains: [wanted])
            config.inputSources["japanese"] = RoleInputSourcePreference(nameContains: ["made"])
            let (back, input) = MadeUp.trip(config)
            let sources = [InputSourceInfo(id: "com.example.made", localizedName: "Made " + named, languages: ["fr"], isSelectCapable: true)]
            var sanitized = back
            sanitized.sanitizePreferredIDs(using: sources)
            recording.add("manual", "match.sanitize", obj(["config": input, "sources": J.encoded(sources)]),
                          ok(obj(["config": J.encoded(sanitized)])),
                          extra: ["case": .string("slot A wants \(points(wanted)), the name holds \(points(named))")])
        }
        // A pinned id with é as U+00E9, the source's id with e and U+0301.
        let id = "com.example.caf\u{00E9}", idApart = "com.example.cafe\u{0301}"
        var pinned = SwitcherConfig.default
        pinned.inputSources["chinese"] = RoleInputSourcePreference(preferredIDs: [id])
        let (pinnedBack, pinnedInput) = MadeUp.trip(pinned)
        let apartSources = [InputSourceInfo(id: idApart, localizedName: "Cafe", languages: ["fr"], isSelectCapable: true)]
        let match = InputSourceMatcher.match(for: .chinese, sources: apartSources, config: pinnedBack)
        recording.add("manual", "match.find", obj(["slot": "chinese", "sources": J.encoded(apartSources), "config": pinnedInput]),
                      ok(obj(["source": str(match.source?.id), "tier": .string(match.tier.rawValue), "value": str(match.matchedValue)])),
                      extra: ["case": "pinned id composed, source id decomposed"])
        recording.add("manual", "match.slotOf", obj(["source": .string(id), "sources": J.encoded(apartSources), "config": pinnedInput]),
                      ok(str(InputSourceMatcher.slotID(forSelectedSourceID: id, sources: apartSources, config: pinnedBack)?.rawValue)),
                      extra: ["case": "pinned id composed, source id decomposed, selected composed"])
        var repinned = pinnedBack
        repinned.pinInputSourceID(idApart, for: .chinese)
        recording.add("manual", "match.pin", obj(["config": pinnedInput, "source": .string(idApart), "slot": "chinese"]),
                      ok(obj(["config": J.encoded(repinned)])), extra: ["case": "pinned composed, pinning decomposed"])
        // Is a source named Palette or Emoji with a combining mark after it auxiliary?
        let marked = [InputSourceInfo(id: "com.example.palette", localizedName: "Palette\u{0301}", languages: ["en"], isSelectCapable: true),
                      InputSourceInfo(id: "com.example.emoji", localizedName: "Emoji\u{0301}", languages: ["en"], isSelectCapable: true)]
        for source in marked {
            recording.add("manual", "match.selectable", obj(["sources": J.encoded([source])]),
                          ok(ids(InputSourceMatcher.selectableSources(from: [source]))), extra: ["case": .string(points(source.localizedName))])
        }
    }

    // MARK: Calls shared by the hand-written and random cases

    private func recordAdd(_ recording: Recording, _ kind: String, _ config: SwitcherConfig, _ input: J, _ source: InputSourceInfo,
                           name: String?, index: Int?) {
        let answer = attempt {
            let (result, slot) = try config.addingSlot(for: source, name: name, at: index)
            return ok(obj(["config": J.encoded(result), "slot": J.encoded(slot)]))
        }
        let call = obj(["config": input, "source": J.encoded(source), "name": str(name), "index": index.map(J.int) ?? .null])
        recording.add(kind, "slots.add", call, answer)
    }

    private func recordRemove(_ recording: Recording, _ kind: String, _ config: SwitcherConfig, _ input: J, _ slot: String) {
        let answer = attempt {
            let (result, removed) = try config.removingSlotWithReceipt(InputRole(rawValue: slot))
            return ok(obj(["config": J.encoded(result), "removed": removedJSON(removed)]))
        }
        recording.add(kind, "slots.remove", obj(["config": input, "slot": .string(slot)]), answer)
    }

    func recordRestore(_ recording: Recording, _ kind: String, _ config: SwitcherConfig, _ removed: RemovedSlot,
                       extra: [String: J] = [:]) {
        let (config, input) = MadeUp.trip(config)
        let answer = attempt {
            let (result, skipped) = try config.restoringSlot(removed)
            return ok(obj(["config": J.encoded(result), "skipped": .array(skipped.map(entryJSON))]))
        }
        recording.add(kind, "slots.restore", obj(["config": input, "removed": removedJSON(removed)]), answer, extra: extra)
    }

    // MARK: Random matching

    private func recordRandomMatching(_ recording: Recording, _ random: inout Random) {
        for _ in 0..<300 {
            let (config, input) = MadeUp.trip(MadeUp.config(&random, bindings: 0...3))
            let sources = MadeUp.sourceList(&random)
            let sourcesJSON = J.encoded(sources)
            let slots = config.slots.map(\.id.rawValue)
            let slot = random.chance(92) ? random.pick(slots) : random.pick(MadeUp.slotIDs)
            let role = InputRole(rawValue: slot)
            switch random.below(12) {
            case 0, 1, 2:
                let match = InputSourceMatcher.match(for: role, sources: sources, config: config)
                recording.add("random", "match.find", obj(["slot": .string(slot), "sources": sourcesJSON, "config": input]),
                              ok(obj(["source": str(match.source?.id), "tier": .string(match.tier.rawValue), "value": str(match.matchedValue)])))
            case 3:
                let selected = random.chance(85) ? random.pick(MadeUp.sources.map(\.id)) : nil
                recording.add("random", "match.slotOf", obj(["source": str(selected), "sources": sourcesJSON, "config": input]),
                              ok(str(InputSourceMatcher.slotID(forSelectedSourceID: selected, sources: sources, config: config)?.rawValue)))
            case 4:
                var all: [String: J] = [:]
                for slot in config.slots {
                    if let best = InputSourceMatcher.bestMatch(for: slot.id, sources: sources, config: config) { all[slot.id.rawValue] = .string(best.id) }
                }
                recording.add("random", "match.all", obj(["sources": sourcesJSON, "config": input]), ok(.object(all)))
            case 5, 6:
                let explanation: J
                switch SlotMatchExplanation.resolve(for: role, sources: sources, config: config) {
                case .pinned: explanation = obj(["kind": "pinned"])
                case let .unavailablePreferred(preferred, using):
                    explanation = obj(["kind": "unavailablePreferred", "preferred": .string(preferred), "source": .string(using.id)])
                case let .automatic(source): explanation = obj(["kind": "automatic", "source": .string(source.id)])
                case .unmatched: explanation = obj(["kind": "unmatched"])
                }
                recording.add("random", "match.explain", obj(["slot": .string(slot), "sources": sourcesJSON, "config": input]), ok(explanation))
            case 7:
                recording.add("random", "match.onePerID", obj(["sources": sourcesJSON]), ok(J.encoded(InputSourceMatcher.uniqueByID(sources))))
                let previous = MadeUp.sourceList(&random)
                recording.add("random", "match.added", obj(["previous": J.encoded(previous), "sources": sourcesJSON]),
                              ok(ids(InputSourceMatcher.newSelectableSources(previous: previous, current: sources))))
            case 8:
                // Two selectable sources with one id stop the Swift code (Models.swift sanitizePreferredIDs), so one per id.
                let unique = InputSourceMatcher.uniqueByID(sources)
                var sanitized = config
                sanitized.sanitizePreferredIDs(using: unique)
                recording.add("random", "match.sanitize", obj(["config": input, "sources": J.encoded(unique)]),
                              ok(obj(["config": J.encoded(sanitized)])))
            case 9:
                let id = random.pick(MadeUp.sources.map(\.id) + MadeUp.staleSourceIDs)
                var pinned = config
                pinned.pinInputSourceID(id, for: role)
                recording.add("random", "match.pin", obj(["config": input, "source": .string(id), "slot": .string(slot)]),
                              ok(obj(["config": J.encoded(pinned)])))
            case 10:
                recording.add("random", "slots.unassigned", obj(["config": input, "sources": sourcesJSON]),
                              ok(ids(config.unassignedSources(from: sources))))
                recording.add("random", "slots.duplicates", obj(["config": input, "slot": .string(slot), "sources": sourcesJSON]),
                              ok(list(config.duplicateSlotIDs(for: role, sources: sources).map(\.rawValue))))
            default:
                let status: String
                switch config.sourceStatus(for: role, sources: sources) {
                case .ok: status = "ok"
                case .duplicate: status = "duplicate"
                case .sourceMissing: status = "sourceMissing"
                }
                recording.add("random", "slots.status", obj(["config": input, "slot": .string(slot), "sources": sourcesJSON]),
                              ok(.string(status)))
                recording.add("random", "slots.name", obj(["config": input, "slot": .string(slot)]), ok(.string(config.displayName(for: role))))
            }
        }
    }

    // MARK: Random edits

    func usageJSON(_ usage: SlotSourceUsage) -> J {
        switch usage {
        case .available: return obj(["kind": "available"])
        case let .owned(by): return obj(["kind": "owned", "slot": .string(by.rawValue)])
        case let .resolved(by, tier): return obj(["kind": "resolved", "slot": .string(by.rawValue), "tier": .string(tier.rawValue)])
        }
    }

    func selectionJSON(_ selection: SlotSourceSelection) -> J {
        switch selection {
        case .unchanged: return obj(["kind": "unchanged"])
        case .assign: return obj(["kind": "assign"])
        case let .swap(with): return obj(["kind": "swap", "slot": .string(with.rawValue)])
        case let .usedBy(slot): return obj(["kind": "usedBy", "slot": .string(slot.rawValue)])
        case .unavailable: return obj(["kind": "unavailable"])
        }
    }

    private func recordRandomEdits(_ recording: Recording, _ random: inout Random) {
        for _ in 0..<420 {
            let (config, input) = MadeUp.trip(MadeUp.config(&random, bindings: 0...5))
            let sources = MadeUp.sourceList(&random)
            let sourcesJSON = J.encoded(sources)
            let slots = config.slots.map(\.id.rawValue)
            let slot = random.chance(90) ? random.pick(slots) : random.pick(MadeUp.slotIDs)
            let role = InputRole(rawValue: slot)
            let source = random.chance(85) && !sources.isEmpty ? random.pick(sources) : random.pick(MadeUp.sources)
            let sourceJSON = J.encoded(source)
            switch random.below(16) {
            case 0, 1:
                let name: String? = random.chance(40) ? random.pick(MadeUp.slotNames) : nil
                let index: Int? = random.chance(40) ? random.within(-2...7) : nil
                recordAdd(recording, "random", config, input, source, name: name, index: index)
            case 2:
                recording.add("random", "slots.assign", obj(["config": input, "source": sourceJSON, "slot": .string(slot)]),
                              edit { try config.assigningInputSource(source, to: role) })
            case 3, 4:
                recordRemove(recording, "random", config, input, slot)
            case 5, 6:
                guard let receipt = try? config.removingSlotWithReceipt(role) else {
                    recordRemove(recording, "random", config, input, slot)
                    continue
                }
                let removed = receipt.removed
                var changed = receipt.config
                switch random.below(5) {
                case 0:
                    changed.bindings.append(MadeUp.binding(&random, slots: changed.slots.map(\.id.rawValue)))
                case 1:
                    if let added = try? changed.addingSlot(for: random.pick(MadeUp.sources)) { changed = added.config }
                case 2:
                    changed = changed.movingSlot(from: 0, to: random.within(0...4))
                case 3:
                    if let id = removed.preference?.preferredIDs.first, let other = changed.slots.first {
                        changed.pinInputSourceID(id, for: other.id)
                    }
                default:
                    break
                }
                recordRestore(recording, "random", random.chance(10) ? config : changed, removed)
            case 7:
                let from = random.within(-1...5)
                let to = random.within(-2...6)
                recording.add("random", "slots.moveTo", obj(["config": input, "from": .int(from), "to": .int(to)]),
                              ok(obj(["config": J.encoded(config.movingSlot(from: from, to: to))])))
            case 8:
                let offset = random.pick([-100, -3, -2, -1, 0, 1, 2, 3, 100, Int.max, Int.min])
                recording.add("random", "slots.moveBy", obj(["config": input, "slot": .string(slot), "offset": .int(offset)]),
                              ok(obj(["config": J.encoded(config.movingSlot(role, by: offset))])))
            case 9:
                let name = random.chance(70) ? random.pick(MadeUp.slotNames) : random.pick(config.slots.map(\.name))
                recording.add("random", "slots.rename", obj(["config": input, "slot": .string(slot), "name": .string(name)]),
                              edit { try config.renamingSlot(role, to: name) })
            case 10:
                let tint = random.pick(MadeUp.tints + [" #abcdef", "#AbCdEf\t", "#12345"])
                recording.add("random", "slots.tint", obj(["config": input, "slot": .string(slot), "tint": .string(tint)]),
                              edit { try config.settingSlotTint(tint, for: role) })
            case 11:
                let symbol: String? = random.chance(85) ? random.pick(MadeUp.symbols) : nil
                recording.add("random", "slots.symbol", obj(["config": input, "slot": .string(slot), "symbol": str(symbol)]),
                              edit { try config.settingSlotSymbol(symbol, for: role) })
            case 12:
                recording.add("random", "slots.usage", obj(["config": input, "source": sourceJSON, "sources": sourcesJSON]),
                              ok(usageJSON(config.sourceUsage(of: source, among: sources))))
                recording.add("random", "slots.selection", obj(["config": input, "source": sourceJSON, "slot": .string(slot), "sources": sourcesJSON]),
                              ok(selectionJSON(config.inputSourceSelection(source, for: role, sources: sources))))
            case 13:
                recording.add("random", "slots.select", obj(["config": input, "source": sourceJSON, "slot": .string(slot), "sources": sourcesJSON]),
                              edit { try config.selectingInputSource(source, for: role, sources: sources) })
            case 14:
                let second = InputRole(rawValue: random.chance(90) ? random.pick(slots) : random.pick(MadeUp.slotIDs))
                recording.add("random", "slots.swap", obj(["config": input, "first": .string(slot), "second": .string(second.rawValue),
                                                           "sources": sourcesJSON]),
                              edit { try config.swappingInputSources(between: role, and: second, sources: sources) })
            default:
                recording.add("random", "slots.nextFreeOneShot", obj(["config": input]),
                              ok(config.nextFreeOneShotTrigger().map(J.encoded) ?? .null))
                if random.chance(30) {
                    recording.add("random", "slots.rebuild", obj(["config": input, "sources": sourcesJSON]),
                                  ok(obj(["config": J.encoded(config.rebuildingSlots(from: sources))])))
                }
            }
        }
    }
}
