// 槽: ids, languages and words that compare as text, with é written as U+00E9 on one side and as e with
// U+0301 on the other. Added after the fourth recording, so these go last and no earlier case changes its id.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

extension RecordSlots {
    private static let composedID = "com.example.caf\u{00E9}"
    private static let decomposedID = "com.example.cafe\u{0301}"

    private static func cafe(_ id: String, name: String = "Cafe") -> InputSourceInfo {
        InputSourceInfo(id: id, localizedName: name, languages: ["fr"], isSelectCapable: true)
    }

    func recordComposedIDs(_ recording: Recording) {
        recordOnePerID(recording)
        recordSanitize(recording)
        recordAuxiliaryWords(recording)
        recordLanguages(recording)
        recordAssigned(recording)
    }

    private func recordOnePerID(_ recording: Recording) {
        let sources = [Self.cafe(Self.composedID, name: "Cafe composed"), Self.cafe(Self.decomposedID, name: "Cafe decomposed")]
        recording.add("manual", "match.onePerID", obj(["sources": J.encoded(sources)]), ok(J.encoded(InputSourceMatcher.uniqueByID(sources))),
                      extra: ["case": "two sources whose ids differ only in how é is written"])
        let previous = [Self.cafe(Self.composedID)]
        let current = [Self.cafe(Self.decomposedID)]
        recording.add("manual", "match.added", obj(["previous": J.encoded(previous), "sources": J.encoded(current)]),
                      ok(ids(InputSourceMatcher.newSelectableSources(previous: previous, current: current))),
                      extra: ["case": "previous id composed, current id decomposed"])
    }

    private func recordSanitize(_ recording: Recording) {
        for (preferred, present, label) in [(Self.composedID, Self.decomposedID, "preferred id composed, source id decomposed"),
                                            (Self.decomposedID, Self.composedID, "preferred id decomposed, source id composed")] {
            var config = SwitcherConfig.default
            config.inputSources["chinese"] = RoleInputSourcePreference(preferredIDs: [preferred])
            let (back, input) = MadeUp.trip(config)
            let sources = [Self.cafe(present)]
            var sanitized = back
            sanitized.sanitizePreferredIDs(using: sources)
            recording.add("manual", "match.sanitize", obj(["config": input, "sources": J.encoded(sources)]),
                          ok(obj(["config": J.encoded(sanitized)])), extra: ["case": .string(label)])
        }
    }

    /// The words InputSourceMatcher.isAuxiliaryInputSource looks for in an id, each with U+0301 after its
    /// last letter, in sources whose names hold none of its words; and Dictation's whole id, which it
    /// compares as a whole, so.
    private func recordAuxiliaryWords(_ recording: Recording) {
        let entries = ["palette", "pressandhold", "dictation"].map { ("com.example.\($0)\u{0301}", "id fragment \($0) followed by U+0301") }
            + [("com.apple.inputmethod.ironwood\u{0301}", "the whole id com.apple.inputmethod.ironwood followed by U+0301")]
        for (id, label) in entries {
            let source = InputSourceInfo(id: id, localizedName: "Plain", languages: ["en"], isSelectCapable: true)
            recording.add("manual", "match.selectable", obj(["sources": J.encoded([source])]),
                          ok(ids(InputSourceMatcher.selectableSources(from: [source]))), extra: ["case": .string(label)])
        }
    }

    /// A slot found by language: the source's language code with U+0301 after its last letter, then the
    /// slot's language prefix so.
    private func recordLanguages(_ recording: Recording) {
        for (prefix, language, label) in [("zh", "zh\u{0301}", "source language zh followed by U+0301, slot prefix zh"),
                                          ("zh\u{0301}", "zh", "slot prefix zh followed by U+0301, source language zh")] {
            var config = SwitcherConfig.default
            config.inputSources["chinese"] = RoleInputSourcePreference(languagePrefixes: [prefix])
            let (back, input) = MadeUp.trip(config)
            let sources = [InputSourceInfo(id: "com.example.spoken", localizedName: "Spoken", languages: [language], isSelectCapable: true)]
            let match = InputSourceMatcher.match(for: .chinese, sources: sources, config: back)
            recording.add("manual", "match.find", obj(["slot": "chinese", "sources": J.encoded(sources), "config": input]),
                          ok(obj(["source": str(match.source?.id), "tier": .string(match.tier.rawValue), "value": str(match.matchedValue)])),
                          extra: ["case": .string(label)])
        }
    }

    /// The Chinese slot has the café source assigned with é composed; the source passed in, and the one the
    /// system lists, has it decomposed.
    private func recordAssigned(_ recording: Recording) {
        var config = SwitcherConfig.default
        config.inputSources["chinese"] = RoleInputSourcePreference(preferredIDs: [Self.composedID])
        let (back, input) = MadeUp.trip(config)
        let source = Self.cafe(Self.decomposedID)
        let sourceJSON = J.encoded(source)
        let abc = InputSourceInfo(id: GestureWorld.abc, localizedName: "ABC", languages: ["en"], isSelectCapable: true)
        let sources = [abc, source]
        let sourcesJSON = J.encoded(sources)
        let text = "assigned id composed, the id passed in decomposed"
        let label = J.string(text)
        recording.add("manual", "slots.assign", obj(["config": input, "source": sourceJSON, "slot": "japanese"]),
                      edit { try back.assigningInputSource(source, to: .japanese) }, extra: ["case": label])
        recording.add("manual", "slots.select", obj(["config": input, "source": sourceJSON, "slot": "japanese", "sources": sourcesJSON]),
                      edit { try back.selectingInputSource(source, for: .japanese, sources: sources) }, extra: ["case": label])
        recording.add("manual", "slots.swap", obj(["config": input, "first": "chinese", "second": "japanese", "sources": sourcesJSON]),
                      edit { try back.swappingInputSources(between: .chinese, and: .japanese, sources: sources) }, extra: ["case": label])
        recording.add("manual", "slots.usage", obj(["config": input, "source": sourceJSON, "sources": sourcesJSON]),
                      ok(usageJSON(back.sourceUsage(of: source, among: sources))), extra: ["case": label])
        recording.add("manual", "slots.selection", obj(["config": input, "source": sourceJSON, "slot": "japanese", "sources": sourcesJSON]),
                      ok(selectionJSON(back.inputSourceSelection(source, for: .japanese, sources: sources))), extra: ["case": label])
        // The Japanese slot claims the same source by its name, so it is a duplicate exactly when the Chinese
        // slot's composed id finds the decomposed source.
        var claimed = back
        claimed.inputSources["japanese"] = RoleInputSourcePreference(nameContains: ["Cafe"])
        let (claimedBack, claimedInput) = MadeUp.trip(claimed)
        recording.add("manual", "slots.duplicates", obj(["config": claimedInput, "slot": "chinese", "sources": sourcesJSON]),
                      ok(list(claimedBack.duplicateSlotIDs(for: .chinese, sources: sources).map(\.rawValue))),
                      extra: ["case": .string(text + "; the Japanese slot claims the source by its name")])
        let status: String
        switch back.sourceStatus(for: .chinese, sources: sources) {
        case .ok: status = "ok"
        case .duplicate: status = "duplicate"
        case .sourceMissing: status = "sourceMissing"
        }
        recording.add("manual", "slots.status", obj(["config": input, "slot": "chinese", "sources": sourcesJSON]), ok(.string(status)),
                      extra: ["case": label])
    }
}
