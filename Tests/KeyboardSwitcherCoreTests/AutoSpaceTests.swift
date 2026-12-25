import CmdimeCore
import Foundation
import Testing
@testable import KeyboardSwitcherCore

struct AutoSpaceTests {
    @Test("the character before the caret is Han, an ASCII letter or digit, or something that needs no space", arguments: [
        ("中", Arbiter.BeforeCaret.han), ("文字", .han), ("𠀀", .han),
        ("a", .asciiLetterOrDigit), ("Z", .asciiLetterOrDigit), ("7", .asciiLetterOrDigit),
        (" ", .noSpaceNeeded), ("，", .noSpaceNeeded), ("。", .noSpaceNeeded), (".", .noSpaceNeeded),
        ("あ", .noSpaceNeeded), ("é", .noSpaceNeeded), ("\n", .noSpaceNeeded),
    ])
    func classify(text: String, expected: Arbiter.BeforeCaret) {
        #expect(AutoSpace.classify(text) == expected)
    }

    @Test("nothing read is unknown")
    func unknown() {
        #expect(AutoSpace.classify(nil) == .unknown)
        #expect(AutoSpace.classify("") == .unknown)
    }

    @Test("the setting is off by default, written only when on, and survives a round trip")
    func configKey() throws {
        #expect(!SwitcherConfig.default.autoSpaceBetweenChineseAndEnglish)
        #expect(!String(decoding: try JSONEncoder().encode(SwitcherConfig.default), as: UTF8.self).contains("autoSpace"))

        var config = SwitcherConfig.default
        config.autoSpaceBetweenChineseAndEnglish = true
        let decoded = try JSONDecoder().decode(SwitcherConfig.self, from: JSONEncoder().encode(config))
        #expect(decoded.autoSpaceBetweenChineseAndEnglish)
    }

    @Test("only a switch that leaves another kind of source crosses a boundary")
    func crossing() {
        func source(_ id: String, _ language: String) -> InputSourceInfo {
            InputSourceInfo(id: id, localizedName: id, languages: [language], isSelectCapable: true)
        }
        let abc = source("abc", "en"), pinyin = source("pinyin", "zh-Hans"), doubao = source("doubao", "zh-Hans"), kana = source("kana", "ja")
        #expect(AutoSpace.crossing(from: pinyin, to: abc) == false)
        #expect(AutoSpace.crossing(from: abc, to: pinyin) == true)
        #expect(AutoSpace.crossing(from: kana, to: pinyin) == true)
        #expect(AutoSpace.crossing(from: pinyin, to: pinyin) == nil)
        #expect(AutoSpace.crossing(from: doubao, to: pinyin) == nil)
        #expect(AutoSpace.crossing(from: nil, to: abc) == nil)
        #expect(AutoSpace.crossing(from: abc, to: kana) == nil)
    }
}
