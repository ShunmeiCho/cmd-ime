// Made-up settings and input sources for the recorders: random, from a fixed seed, never read from a
// real config file or the system's input sources.

import Foundation
@testable import KeyboardSwitcherCore

enum MadeUp {
    static let slotIDs = ["english", "chinese", "japanese", "korean", "work", "slot-2", "vi"]
    static let slotNames = ["English", "Chinese", "Japanese", "Korean", "Work", "english", "ENGLISH", "  Work ", "", " ", "中文",
                            "日本語", "Caf\u{00E9}", "Cafe\u{0301}", "A", "Two  Words"]
    static let tints = SlotPalette.colors + ["#4d8cff", "#000000", "#FFFFFF", "4D8CFF", "#4D8CF", "#GGGGGG", ""]
    static let symbols = ["A", "中", "あ", "AB", "한", "Ж", "1", "abc", "\u{1F1EF}\u{1F1F5}", "e\u{0301}", " ", ""]

    static let sources: [InputSourceInfo] = [
        InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.keylayout.US", localizedName: "U.S.", languages: ["en"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.keylayout.British", localizedName: "British", languages: ["en-GB"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.SCIM.ITABC", localizedName: "Pinyin - Simplified", languages: ["zh-Hans"],
                        isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.SCIM", localizedName: "Chinese, Simplified", languages: ["zh-Hans"],
                        isSelectCapable: false),
        InputSourceInfo(id: "com.apple.inputmethod.TCIM.Zhuyin", localizedName: "Zhuyin - Traditional", languages: ["zh-Hant"],
                        isSelectCapable: true),
        InputSourceInfo(id: "com.tencent.inputmethod.wetype.pinyin", localizedName: "微信输入法", languages: ["zh_Hans"],
                        isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", localizedName: "Hiragana", languages: ["ja"],
                        isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.Kotoeri.RomajiTyping", localizedName: "Japanese - Romaji", languages: ["ja"],
                        isSelectCapable: false),
        InputSourceInfo(id: "com.google.inputmethod.Japanese.base", localizedName: "ひらがな (Google)", languages: ["ja"],
                        isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.Korean.2SetKorean", localizedName: "2-Set Korean", languages: ["ko"],
                        isSelectCapable: true),
        InputSourceInfo(id: "com.apple.keylayout.Vietnamese", localizedName: "Vietnamese", languages: ["vi"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.CharacterPaletteIM", localizedName: "Emoji & Symbols", languages: [], isSelectCapable: false),
        InputSourceInfo(id: "com.example.mixed", localizedName: "Mixed EN JA", languages: ["en", "ja"], isSelectCapable: true),
        InputSourceInfo(id: "com.example.upper", localizedName: "UPPER English", languages: ["EN_us"], isSelectCapable: true),
    ]
    static let staleSourceIDs = ["com.example.gone", "com.apple.keylayout.Dvorak"]
    static let languagePrefixes = ["en", "zh", "ja", "ko", "vi", "zh-Hans", "zh-hant", "EN", "en_", "", "e"]
    static let nameFragments = ["ABC", "U.S.", "Pinyin", "pinyin", "Hiragana", "日本語", "かな", "Korean", "", "s", "Simplified"]

    static let apps = [
        "com.apple.Safari", "com.google.Chrome", "org.mozilla.firefox", "com.raycast.macos", "com.apple.campo",
        "com.apple.Spotlight", "com.runningwithcrayons.Alfred", "com.mitchellh.ghostty", "com.apple.Terminal",
        "com.googlecode.iterm2", "com.microsoft.VSCode", "com.tinyspeck.slackmacgap", "com.example.app",
        "/Applications/Tool.app/Contents/MacOS/tool", "", "COM.APPLE.SAFARI",
    ]
    static let domains = ["example.com", "docs.example.com", "github.com", "mail.google.com", "google.com", "com", "127.0.0.1",
                          "[::1]", "xn--wgv71a.jp", "localhost", "a.b.c.example.com", "Example.com", ""]
    static let programs = ["vim", "nvim", "claude", "htop", "Vim", "codex", "less", "git", "ssh", "emacs"]

    static func pick(_ random: inout Random, _ items: [String]) -> String { random.pick(items) }

    static func slotTarget(_ random: inout Random, slots: [String]) -> AppRuleTarget {
        if random.chance(20) { return .keepAsIs }
        // Now and then a slot that no longer exists.
        let id = random.chance(10) ? random.pick(slotIDs) : random.pick(slots)
        return .slot(InputRole(rawValue: id))
    }

    static func trigger(_ random: inout Random, oneShotPercent: Int = 45) -> KeyTrigger {
        if random.chance(oneShotPercent) {
            let names = ["left-command", "right-command", "left-option", "right-option", "left-control", "right-control",
                         "left-shift", "right-shift"]
            var trigger = try! ShortcutParser.parse(random.pick(names))
            if random.chance(30) { trigger.gesture = .doubleTap }
            return trigger
        }
        let keys = ["a", "j", "k", "space", "tab", "1", "2", "3", "f5", "return", "escape", ";", "["]
        let modifiers = random.some(["cmd", "option", "ctrl", "shift", "fn", "left-option", "right-cmd", "left-shift"], percent: 30)
        let text = (modifiers + [random.pick(keys)]).joined(separator: "+")
        var trigger = (try? ShortcutParser.parse(text)) ?? (try! ShortcutParser.parse(random.pick(keys)))
        if random.chance(10) { trigger.gesture = .doubleTap }
        return trigger
    }

    static func preference(_ random: inout Random) -> RoleInputSourcePreference {
        let ids = sources.map(\.id) + staleSourceIDs
        return RoleInputSourcePreference(
            preferredIDs: random.some(ids, percent: 12),
            languagePrefixes: random.chance(75) ? [random.pick(languagePrefixes)] + random.some(["en", "zh"], percent: 10) : [],
            nameContains: random.some(nameFragments, percent: 12),
            fallbackLanguage: random.chance(40) ? random.pick(["en", "zh", "ja", "ko", "en-US", "en_GB", "EN", ""]) : nil
        )
    }

    /// A slot board of one to five slots, its preferences, bindings and rules.
    static func config(_ random: inout Random, bindings bindingCount: ClosedRange<Int> = 0...6) -> SwitcherConfig {
        var config = SwitcherConfig.default
        let ids = Array(random.shuffled(slotIDs).prefix(random.within(1...5)))
        config.slots = ids.map { id in
            SwitchSlot(id: InputRole(rawValue: id),
                       name: random.chance(70) ? id.prefix(1).uppercased() + id.dropFirst() : random.pick(slotNames),
                       tintHex: random.pick(tints),
                       symbol: random.chance(25) ? random.pick(symbols) : nil)
        }
        var preferences: [String: RoleInputSourcePreference] = [:]
        for id in ids where random.chance(85) {
            preferences[id] = preference(&random)
        }
        if random.chance(15) { preferences[random.pick(slotIDs)] = preference(&random) }
        config.inputSources = preferences
        config.bindings = (0..<random.within(bindingCount)).map { _ in binding(&random, slots: ids) }
        config.rememberInputSourcePerApp = random.chance(40)
        config.appRules = (0..<random.within(0...3)).map { _ in
            AppRule(appID: random.pick(apps), name: random.chance(50) ? "An app" : nil, target: slotTarget(&random, slots: ids),
                    rememberInstead: random.chance(30))
        }
        config.websiteRules = (0..<random.within(0...3)).map { _ in
            WebsiteRule(domain: random.pick(domains), includesSubdomains: random.chance(70), target: slotTarget(&random, slots: ids))
        }
        config.programRules = (0..<random.within(0...3)).map { _ in
            ProgramRule(name: random.pick(programs), target: slotTarget(&random, slots: ids))
        }
        config.programRulesPaused = random.chance(15)
        config.readsHerdrMachinesOverSSH = random.chance(15)
        config.appDefaultSlot = random.chance(40) ? InputRole(rawValue: random.chance(85) ? random.pick(ids) : random.pick(slotIDs)) : nil
        switch random.below(4) {
        case 0: config.launcherDefault = .sameAsOtherApps
        case 1: config.launcherDefault = .slot(InputRole(rawValue: random.pick(slotIDs)))
        default: config.launcherDefault = .english
        }
        config.restoreAfterPasswordField = random.chance(60)
        config.autoSpaceBetweenChineseAndEnglish = random.chance(30)
        config.hasCompletedSetup = true
        return config
    }

    /// A switch, peek or toggle binding; never one that sends a key or disables one.
    static func binding(_ random: inout Random, slots: [String]) -> KeyBinding {
        let trigger = trigger(&random)
        let enabled = random.chance(90)
        switch random.below(10) {
        case 0:
            return KeyBinding(trigger: trigger, action: .showIndicator, enabled: enabled)
        case 1 where slots.count >= 2:
            let pair = Array(random.shuffled(slots).prefix(2))
            let takenFrom = random.chance(40) ? InputRole(rawValue: random.pick(pair + [random.pick(slotIDs)])) : nil
            return KeyBinding(trigger: trigger, action: .toggleSlots(InputRole(rawValue: pair[0]), InputRole(rawValue: pair[1]),
                                                                     takenFrom: takenFrom),
                              enabled: enabled)
        default:
            let id = random.chance(8) ? random.pick(slotIDs) : random.pick(slots)
            return KeyBinding(trigger: trigger, action: .switchInputSource(InputRole(rawValue: id)), enabled: enabled)
        }
    }

    /// Some of the made-up sources, in a random order, maybe with one listed twice.
    static func sourceList(_ random: inout Random) -> [InputSourceInfo] {
        var list = random.some(sources, percent: 55)
        if random.chance(10), let first = list.first {
            list.append(InputSourceInfo(id: first.id, localizedName: first.localizedName + " (copy)", languages: first.languages,
                                        isSelectCapable: first.isSelectCapable))
        }
        return list
    }

    /// The config as the core gets it: through Swift's encoder and decoder, as the settings file does.
    static func trip(_ config: SwitcherConfig) -> (SwitcherConfig, J) {
        roundTrip(config)
    }
}

/// Byte order, the order the core's sorted maps and sets keep.
func byteOrder(_ a: String, _ b: String) -> Bool {
    Array(a.utf8).lexicographicallyPrecedes(Array(b.utf8))
}
