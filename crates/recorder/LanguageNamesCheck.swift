// Checks the core's table of English language names (crates/cmdime-core/src/language_names.rs) against
// what the old build asks for, Locale(identifier: "en_US").localizedString(forLanguageCode:)
// (SwitchSlots.swift, the languageName line). Writes language-names.tsv to the evidence folder; it
// records no vectors.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

final class RecordLanguageNames: XCTestCase {
    func testCheck() throws {
        try requireRecording()
        guard let folder = Place.env("CMD_IME_EVIDENCE_DIR") else { throw XCTSkip("no evidence folder") }
        let table = try Self.table()
        precondition(table.count > 900, "the table did not read")
        let english = Locale(identifier: "en_US")
        var rows = ["code\tcore\tswift\tverdict"]
        var differing = 0
        for (code, name) in table {
            let swift = english.localizedString(forLanguageCode: code)
            let isSame = swift == name
            if !isSame { differing += 1 }
            rows.append([code, name, swift ?? "(none)", isSame ? "same" : "differs"].joined(separator: "\t"))
        }
        // Codes the old build names that the table lacks.
        let known = Set(table.map(\.code))
        var missing = 0
        for code in Locale.LanguageCode.isoLanguageCodes.map(\.identifier).sorted(by: byteOrder) where !known.contains(code) {
            guard let swift = english.localizedString(forLanguageCode: code), swift != code else { continue }
            missing += 1
            rows.append([code, "(none)", swift, "missing"].joined(separator: "\t"))
        }
        rows.append("total\t\(table.count)\tdiffering \(differing)\tmissing \(missing)")
        let url = URL(fileURLWithPath: folder).appendingPathComponent("language-names.tsv")
        try Data((rows.joined(separator: "\n") + "\n").utf8).write(to: url)
    }

    private static func table() throws -> [(code: String, name: String)] {
        let url = Place.newTree.appendingPathComponent("crates/cmdime-core/src/language_names.rs")
        let text = try String(contentsOf: url, encoding: .utf8)
        let entry = try NSRegularExpression(pattern: #"^    \("([^"]+)", "([^"]*)"\),$"#, options: [.anchorsMatchLines])
        let whole = NSRange(text.startIndex..., in: text)
        return entry.matches(in: text, range: whole).compactMap { match in
            guard let code = Range(match.range(at: 1), in: text), let name = Range(match.range(at: 2), in: text) else { return nil }
            return (String(text[code]), String(text[name]))
        }
    }
}
