// 手势, written by hand: the auto space decisions on their own (AutoSpace, AutoSpaceState). The gesture
// replays hand the core the class Swift read before the caret; these check how that class, the
// boundary and the next key are worked out.

import Foundation
@testable import KeyboardSwitcherCore

enum AutoSpaceCases {
    static func record(_ recording: Recording) {
        before(recording)
        crossing(recording)
        needsSpace(recording)
    }

    private static func text(of before: AutoSpace.Before) -> String {
        switch before {
        case .han: "han"
        case .asciiLetterOrDigit: "asciiLetterOrDigit"
        case .noSpaceNeeded: "noSpaceNeeded"
        case .unknown: "unknown"
        }
    }

    private static func text(of direction: AutoSpace.Direction) -> String {
        switch direction {
        case .intoLatin: "intoLatin"
        case .intoChinese: "intoChinese"
        }
    }

    private static func before(_ recording: Recording) {
        let texts: [String?] = [
            nil, "", "中", "文字", "\u{20000}", "\u{3400}", "\u{4DBF}", "\u{4DC0}", "\u{9FFF}", "\u{A000}", "\u{F900}",
            "\u{FAFF}", "\u{FB00}", "\u{2F800}", "\u{2FA1F}", "\u{2FA20}", "\u{2EBEF}", "\u{2EBF0}", "\u{30000}",
            "あ", "ア", "한", "a", "Z", "0", "9", "\u{00E9}", "e\u{0301}", "中\u{0301}", " ", "。", "，", ",", "\n", "中\n",
            "a ", "\u{FF41}", "\u{FF11}", "\u{0663}", "\u{1F600}", "中\u{1F600}", "\u{1F1EF}\u{1F1F5}", "\u{00DF}",
            "\u{0000}", "a\u{200D}", "中a", "a中", "\u{3007}", "\u{2E80}", "\u{31C0}",
        ]
        for text in texts {
            recording.add("manual", "autoSpace.before", obj(["text": str(text)]), ok(.string(Self.text(of: AutoSpace.classify(text)))),
                          extra: ["case": .string("补空格：光标前 \(text.map { $0.unicodeScalars.map { String(format: "U+%04X", $0.value) }.joined(separator: " ") } ?? "nil")")])
        }
    }

    private static let sources: [InputSourceInfo] = [
        InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.keylayout.British", localizedName: "British", languages: ["en-GB"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.SCIM.ITABC", localizedName: "Pinyin - Simplified", languages: ["zh-Hans"],
                        isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.TCIM.Cangjie", localizedName: "Cangjie", languages: ["zh-Hant"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.TCIM.Jyutping", localizedName: "Jyutping", languages: ["yue-Hant"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", localizedName: "Hiragana", languages: ["ja"],
                        isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.Korean.2SetKorean", localizedName: "2-Set Korean", languages: ["ko"], isSelectCapable: true),
        InputSourceInfo(id: "made.up.none", localizedName: "No language", languages: [], isSelectCapable: true),
        InputSourceInfo(id: "made.up.zhx", localizedName: "zhx", languages: ["zhx"], isSelectCapable: true),
        InputSourceInfo(id: "made.up.underscore", localizedName: "zh_Hans", languages: ["zh_Hans"], isSelectCapable: true),
        InputSourceInfo(id: "made.up.upper", localizedName: "ZH-Hans", languages: ["ZH-Hans"], isSelectCapable: true),
        InputSourceInfo(id: "made.up.mixed", localizedName: "en then zh", languages: ["en", "zh-Hans"], isSelectCapable: true),
        InputSourceInfo(id: "made.up.jazh", localizedName: "ja then zh", languages: ["ja", "zh"], isSelectCapable: true),
        InputSourceInfo(id: "made.up.koen", localizedName: "ko then en", languages: ["ko", "en"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC as Chinese", languages: ["zh-Hans"], isSelectCapable: true),
    ]

    private static func crossing(_ recording: Recording) {
        let previous: [InputSourceInfo?] = [nil] + sources
        for from in previous {
            for to in sources {
                var input: [String: J] = ["target": J.encoded(to)]
                if let from { input["previous"] = J.encoded(from) }
                let answer = AutoSpace.crossing(from: from, to: to).map { J.string(text(of: $0)) } ?? .null
                recording.add("manual", "autoSpace.crossing", .object(input), ok(answer),
                              extra: ["case": .string("补空格：\(from?.localizedName ?? "nil") -> \(to.localizedName)")])
            }
        }
    }

    /// Armed, read, then one key, as the monitor drives AutoSpaceState.
    private static func needsSpace(_ recording: Recording) {
        let befores: [AutoSpace.Before] = [.han, .asciiLetterOrDigit, .noSpaceNeeded, .unknown]
        let typed = ["a", "Z", "0", "中", "", "ab", " ", "\u{00E9}", "e\u{0301}", "\u{FF41}", "\u{1F600}", "-", "\r"]
        for direction in [AutoSpace.Direction.intoLatin, .intoChinese] {
            for before in befores {
                for characters in typed {
                    for chord in [false, true] {
                        var state = AutoSpaceState()
                        let generation = state.armed(direction)
                        state.read(before, generation: generation)
                        let answer = state.keyDown(characters: characters, commandControlOrOption: chord)
                        let input = obj(["direction": .string(text(of: direction)), "before": .string(text(of: before)),
                                         "typed": .string(characters), "chord": .bool(chord)])
                        recording.add("manual", "autoSpace.needsSpace", input, ok(.bool(answer)),
                                      extra: ["case": .string("补空格：\(text(of: direction)) \(text(of: before)) \(chord ? "chord" : "plain")")])
                    }
                }
            }
        }
    }
}
