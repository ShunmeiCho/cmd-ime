// 规则: what an app, page or program in front selects, recorded from AppActivationSettings,
// WebsiteRuleMatcher, ProgramName and the app catalogs.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

final class RecordRules: XCTestCase {
    private static let seed: UInt64 = 0x5255_4C45_5350_5249

    func testRecord() throws {
        try requireRecording()
        let recording = Recording(className: "规则", file: "rules.jsonl", prefix: "rules",
                                  recorder: "crates/recorder/RulesRecorder.swift", seed: Self.seed)
        var random = Random(seed: Self.seed)
        recordCatalogs(recording)
        recordManual(recording)
        AddressCases.record(recording)
        recordRandom(recording, &random)
        AddressCases.shellTitles(recording)
        recordTwoSpellings(recording)
        recordMoreSpellings(recording)
        LauncherCases.record(recording)
        let tables = BrowserCatalog.engines.count + LauncherCatalog.bundleIDs.count + TerminalCatalog.bundleIDs.count
        precondition(recording.count(of: "constant") == tables)
        precondition(recording.count(of: "constant") == recording.constantRows + TerminalCatalog.bundleIDs.count)
        precondition(recording.count(of: "random") >= 500)
        recording.save()
    }

    // MARK: Calls into the Swift code

    static func settingsJSON(_ settings: AppActivationSettings) -> J {
        obj([
            "remembersPerApp": .bool(settings.remembersPerApp),
            "rules": .array(settings.rules.keys.sorted(by: byteOrder).map { J.encoded(settings.rules[$0]!) }),
            "defaultSlot": str(settings.defaultSlot?.rawValue),
            "launcherSlot": str(settings.launcherSlot?.rawValue),
            "restoresAfterPasswordField": .bool(settings.restoresAfterPasswordField),
            "slotIDs": list(settings.slotIDs.map(\.rawValue).sorted(by: byteOrder)),
            "websiteRules": J.encoded(settings.websiteRules),
            "programRules": J.encoded(settings.programRules),
            "programRulesPaused": .bool(settings.programRulesPaused),
            "readsHerdrMachinesOverSSH": .bool(settings.readsHerdrMachinesOverSSH),
        ])
    }

    private func targetJSON(_ target: AppActivationTarget) -> J {
        switch target {
        case .none: return obj(["kind": "none"])
        case let .source(source): return obj(["kind": "source", "source": .string(source)])
        case let .slot(slot): return obj(["kind": "slot", "slot": .string(slot.rawValue)])
        }
    }

    private func ofApp(_ recording: Recording, _ kind: String, _ settings: AppActivationSettings, app: String, remembered: String?) {
        let answer = obj([
            "target": targetJSON(settings.target(for: app, rememberedSourceID: remembered)),
            "usesMemory": .bool(settings.usesMemory(for: app)),
            "leavesSourceAlone": .bool(settings.leavesSourceAlone(in: app)),
            "watchesWebsites": .bool(settings.watchesWebsites(in: app)),
            "watchesPrograms": .bool(settings.watchesPrograms(in: app)),
        ])
        let input = obj(["settings": Self.settingsJSON(settings), "app": .string(app), "remembered": str(remembered)])
        recording.add(kind, "rules.ofApp", input, ok(answer))
    }

    private func catalogApp(_ app: String, schemes: [String]) -> J {
        let urlTypes: [[String: Any]] = [["CFBundleURLSchemes": schemes]]
        return ok(obj([
            "isBrowser": .bool(BrowserCatalog.isBrowser(app) || BrowserCatalog.declaresWebSchemes(urlTypes: urlTypes)),
            "isLauncher": .bool(LauncherCatalog.isLauncher(app)),
            "isTerminal": .bool(TerminalCatalog.isTerminal(app)),
            "name": str(LauncherCatalog.displayName(for: app)),
        ]))
    }

    private func forHost(_ recording: Recording, _ kind: String, host: String, rules: [WebsiteRule]) {
        let (rules, input) = roundTrip(rules)
        recording.add(kind, "rules.forHost", obj(["host": .string(host), "rules": input]),
                      ok(str(WebsiteRuleMatcher.match(host: host, in: rules)?.domain)))
    }

    private func programName(_ recording: Recording, _ kind: String, _ text: String) {
        recording.add(kind, "rules.programName", obj(["text": .string(text)]), ok(str(ProgramName.normalized(userInput: text))))
    }

    private func programContext(_ recording: Recording, _ kind: String, program: String?, rules: [ProgramRule]) {
        let (rules, input) = roundTrip(rules)
        let context: J
        switch HerdrSurface.context(program: program, rules: rules) {
        case .unknown: context = obj(["kind": "unknown"])
        case .noRule: context = obj(["kind": "noRule"])
        case let .rule(key): context = obj(["kind": "rule", "key": .string(key)])
        }
        recording.add(kind, "rules.programContext", obj(["program": str(program), "rules": input]), ok(context))
    }

    // MARK: The same letters stored two ways

    /// é as U+00E9 or as e and U+0301, in a rule and in what is looked up. Added after the first recording, so these
    /// go last and no earlier case changes its id.
    private func recordTwoSpellings(_ recording: Recording) {
        let cafe = "caf\u{00E9}", cafeApart = "cafe\u{0301}"
        for (stored, given) in [(cafe, cafeApart), (cafeApart, cafe)] {
            let rules = [ProgramRule(name: stored, target: .slot(.english))]
            var config = SwitcherConfig.default
            config.programRules = rules
            let (back, input) = MadeUp.trip(config)
            let (rule, ruleJSON) = roundTrip(ProgramRule(name: given, target: .keepAsIs))
            recording.add("manual", "rules.setProgram", obj(["config": input, "rule": ruleJSON]),
                          ok(obj(["config": J.encoded(back.setting(rule))])))
            recording.add("manual", "rules.removeProgram", obj(["config": input, "name": .string(given)]),
                          ok(obj(["config": J.encoded(back.removingProgramRule(for: given))])))
            programContext(recording, "manual", program: given, rules: rules)
        }
        for (stored, given) in [(cafe + ".com", cafeApart + ".com"), (cafeApart + ".com", cafe + ".com")] {
            var config = SwitcherConfig.default
            config.websiteRules = [WebsiteRule(domain: stored, target: .slot(.english))]
            let (back, input) = MadeUp.trip(config)
            let (rule, ruleJSON) = roundTrip(WebsiteRule(domain: given, target: .keepAsIs))
            recording.add("manual", "rules.setWebsite", obj(["config": input, "rule": ruleJSON]),
                          ok(obj(["config": J.encoded(back.setting(rule))])))
            recording.add("manual", "rules.removeWebsite", obj(["config": input, "domain": .string(given)]),
                          ok(obj(["config": J.encoded(back.removingWebsiteRule(for: given))])))
        }
        // Two rules for café.com, one of each spelling and of another kind, so the answer tells which won.
        for (first, second) in [(cafeApart + ".com", cafe + ".com"), (cafe + ".com", cafeApart + ".com")] {
            forHost(recording, "manual", host: cafe + ".com",
                    rules: [WebsiteRule(domain: first, target: .keepAsIs), WebsiteRule(domain: second, target: .slot(.english))])
        }
    }

    /// More places where a name is stored two ways: app ids, Herdr machines, a settings file holding both, and the
    /// Kelvin sign. Added after the second recording, so these go last and no earlier case changes its id.
    private func recordMoreSpellings(_ recording: Recording) {
        let app = "com.example.caf\u{00E9}", appApart = "com.example.cafe\u{0301}"
        for (stored, given) in [(app, appApart), (appApart, app)] {
            let rule = AppRule(appID: stored, target: .slot(.english))
            var config = SwitcherConfig.default
            config.appRules = [rule]
            let (back, input) = MadeUp.trip(config)
            let (added, addedJSON) = roundTrip(AppRule(appID: given, target: .keepAsIs))
            recording.add("manual", "rules.setApp", obj(["config": input, "rule": addedJSON]),
                          ok(obj(["config": J.encoded(back.setting(added))])))
            recording.add("manual", "rules.removeApp", obj(["config": input, "app": .string(given)]),
                          ok(obj(["config": J.encoded(back.removingAppRule(for: given))])))
            let settings = AppActivationSettings(remembersPerApp: true, rules: [rule], restoresAfterPasswordField: true,
                                                 slotIDs: [.english, .chinese, .japanese])
            ofApp(recording, "manual", settings, app: given, remembered: nil)
        }
        AddressCases.twoSpellingMachines(recording)
        // A settings file holding one name both ways, with different kinds: reading it keeps how many?
        let cafe = "caf\u{00E9}", cafeApart = "cafe\u{0301}"
        var programs = SwitcherConfig.default
        programs.programRules = [ProgramRule(name: cafe, target: .slot(.english)), ProgramRule(name: cafeApart, target: .keepAsIs)]
        let programsRead = Self.read(programs)
        recording.add("manual", "rules.removeProgram", obj(["config": J.encoded(programs), "name": "htop"]),
                      ok(obj(["config": J.encoded(programsRead.removingProgramRule(for: "htop"))])))
        var websites = SwitcherConfig.default
        websites.websiteRules = [WebsiteRule(domain: cafe + ".com", target: .slot(.english)),
                                 WebsiteRule(domain: cafeApart + ".com", target: .keepAsIs)]
        let websitesRead = Self.read(websites)
        recording.add("manual", "rules.removeWebsite", obj(["config": J.encoded(websites), "domain": "example.org"]),
                      ok(obj(["config": J.encoded(websitesRead.removingWebsiteRule(for: "example.org"))])))
        // K (U+004B) and the Kelvin sign (U+212A), whose canonical form is K.
        for (stored, given) in [("K", "\u{212A}"), ("\u{212A}", "K")] {
            var config = SwitcherConfig.default
            config.programRules = [ProgramRule(name: stored, target: .slot(.english))]
            let (back, input) = MadeUp.trip(config)
            let (rule, ruleJSON) = roundTrip(ProgramRule(name: given, target: .keepAsIs))
            recording.add("manual", "rules.setProgram", obj(["config": input, "rule": ruleJSON]),
                          ok(obj(["config": J.encoded(back.setting(rule))])))
        }
    }

    /// A config as Swift reads it from a settings file written exactly so.
    private static func read(_ config: SwitcherConfig) -> SwitcherConfig {
        try! JSONDecoder().decode(SwitcherConfig.self, from: try! JSONEncoder().encode(config))
    }

    // MARK: Catalogs, entry by entry in the order the source lists them

    private func ordered(_ ids: some Collection<String>, in source: SourceFile, after declaration: String) -> [(String, String)] {
        let start = source.line(of: declaration)
        let placed = ids.map { ($0, source.place(of: "        \(swiftLiteral($0))", from: start)) }
        let sorted = placed.sorted { Int($0.1.split(separator: ":").last!)! < Int($1.1.split(separator: ":").last!)! }
        precondition(Set(sorted.map(\.1)).count == ids.count, "every entry stands on its own line")
        return sorted
    }

    private func recordCatalogs(_ recording: Recording) {
        let browsers = SourceFile("Sources/KeyboardSwitcherCore/BrowserCatalog.swift")
        var browserRows: [J] = []
        for (id, place) in ordered(BrowserCatalog.engines.keys, in: browsers, after: "static let engines:") {
            let value = obj(["id": .string(id), "engine": .string(BrowserCatalog.engines[id]!.rawValue),
                             "isMeasured": .bool(BrowserCatalog.isMeasured(id))])
            browserRows.append(value)
            recording.constant("catalog.app", obj(["app": .string(id), "schemes": .array([])]), catalogApp(id, schemes: []),
                               table: "浏览器", place: place, line: browsers.text(at: place))
        }
        let launcherSource = SourceFile("Sources/KeyboardSwitcherCore/LauncherCatalog.swift")
        let launchers = ordered(LauncherCatalog.bundleIDs, in: launcherSource, after: "static let bundleIDs:")
        for (id, place) in launchers {
            recording.constant("catalog.app", obj(["app": .string(id), "schemes": .array([])]), catalogApp(id, schemes: []),
                               table: "启动器", place: place, line: launcherSource.text(at: place))
        }
        // The terminals are not one of the tables constants.tsv lists; their cases stay.
        let terminals = ordered(TerminalCatalog.bundleIDs, in: SourceFile("Sources/KeyboardSwitcherCore/TerminalSurface.swift"),
                                after: "static let bundleIDs:")
        for (id, _) in terminals {
            recording.add("constant", "catalog.app", obj(["app": .string(id), "schemes": .array([])]), catalogApp(id, schemes: []))
        }
        recording.add("manual", "catalog.tables", obj([:]), ok(obj([
            "browsers": .array(browserRows), "launchers": list(launchers.map(\.0)), "terminals": list(terminals.map(\.0)),
        ])))
    }

    // MARK: Written by hand: which one wins

    private func settings(memory: Bool = false, rules: [AppRule] = [], defaultSlot: String? = nil, launcher: String? = nil,
                          slots: [String] = ["english", "chinese", "japanese"], websites: [WebsiteRule] = [],
                          programs: [ProgramRule] = [], paused: Bool = false) -> AppActivationSettings {
        AppActivationSettings(remembersPerApp: memory, rules: rules, defaultSlot: defaultSlot.map(InputRole.init(rawValue:)),
                              restoresAfterPasswordField: true, slotIDs: Set(slots.map(InputRole.init(rawValue:))),
                              websiteRules: websites, programRules: programs, programRulesPaused: paused,
                              launcherSlot: launcher.map(InputRole.init(rawValue:)))
    }

    private func recordManual(_ recording: Recording) {
        let app = "com.example.app"
        let raycast = "com.raycast.macos"
        let remembered = "com.apple.inputmethod.SCIM.ITABC"
        let slotRule = AppRule(appID: app, target: .slot(.japanese))
        let rememberRule = AppRule(appID: app, target: .slot(.japanese), rememberInstead: true)
        let keepRule = AppRule(appID: app, target: .keepAsIs)
        let goneRule = AppRule(appID: app, target: .slot(InputRole(rawValue: "gone")))
        let site = WebsiteRule(domain: "example.com", target: .slot(.chinese))
        let program = ProgramRule(name: "vim", target: .slot(.english))
        let cases: [(AppActivationSettings, String, String?)] = [
            (settings(), app, nil),
            (settings(), app, remembered),
            (settings(memory: true), app, remembered),
            (settings(memory: true), app, nil),
            (settings(memory: true, defaultSlot: "english"), app, nil),
            (settings(memory: true, defaultSlot: "english"), app, remembered),
            (settings(memory: false, defaultSlot: "english"), app, remembered),
            (settings(memory: true, rules: [slotRule]), app, remembered),
            (settings(memory: false, rules: [rememberRule]), app, remembered),
            (settings(memory: false, rules: [rememberRule]), app, nil),
            (settings(memory: true, rules: [keepRule], defaultSlot: "english"), app, remembered),
            (settings(memory: true, rules: [goneRule], defaultSlot: "english"), app, nil),
            (settings(rules: [slotRule], slots: ["english"]), app, nil),
            (settings(defaultSlot: "gone"), app, nil),
            (settings(defaultSlot: "english", launcher: "chinese"), raycast, nil),
            (settings(defaultSlot: "english", launcher: "gone"), raycast, nil),
            (settings(defaultSlot: "english", launcher: nil), raycast, nil),
            (settings(defaultSlot: "english", launcher: "chinese"), app, nil),
            (settings(memory: true, defaultSlot: "english", launcher: "chinese"), raycast, remembered),
            (settings(rules: [AppRule(appID: raycast, target: .slot(.japanese))], launcher: "chinese"), raycast, nil),
            (settings(rules: [AppRule(appID: raycast, target: .keepAsIs)], launcher: "chinese"), raycast, nil),
            (settings(websites: [site]), "com.apple.Safari", nil),
            (settings(rules: [AppRule(appID: "com.apple.Safari", target: .keepAsIs)], websites: [site]), "com.apple.Safari", nil),
            (settings(programs: [program]), "com.mitchellh.ghostty", nil),
            (settings(programs: [program], paused: true), "com.mitchellh.ghostty", nil),
            (settings(rules: [AppRule(appID: "com.mitchellh.ghostty", target: .keepAsIs)], programs: [program]),
             "com.mitchellh.ghostty", nil),
            (settings(rules: [slotRule, AppRule(appID: app, target: .slot(.chinese))]), app, nil),
            (settings(memory: true), "", remembered),
            (settings(memory: true), app, ""),
        ]
        for (settings, app, remembered) in cases {
            ofApp(recording, "manual", settings, app: app, remembered: remembered)
            recording.add("manual", "rules.isAnythingOn", obj(["settings": Self.settingsJSON(settings)]),
                          ok(.bool(settings.isAnythingOn)))
        }
        let rule = { (domain: String, subdomains: Bool) in WebsiteRule(domain: domain, includesSubdomains: subdomains, target: .keepAsIs) }
        let hostCases: [(String, [WebsiteRule])] = [
            ("example.com", [rule("example.com", true)]),
            ("www.example.com", [rule("example.com", true)]),
            ("www.example.com", [rule("example.com", false)]),
            ("notexample.com", [rule("example.com", true)]),
            ("a.b.example.com", [rule("example.com", true), rule("b.example.com", true)]),
            ("a.b.example.com", [rule("b.example.com", true), rule("example.com", true)]),
            ("a.b.example.com", [rule("abc.com", true), rule("b.example.com", true)]),
            ("x.abc.com", [rule("abc.com", true), rule("x.abc.com", false)]),
            ("1.2.3.4", [rule("2.3.4", true)]),
            ("1.2.3.4", [rule("1.2.3.4", true)]),
            ("[::1]", [rule("[::1]", true)]),
            ("a.[::1]", [rule("[::1]", true)]),
            ("example.com", [rule("", true)]),
            ("", [rule("", true)]),
            ("example.com.", [rule("example.com", true)]),
            ("EXAMPLE.com", [rule("example.com", true)]),
            ("caf\u{00E9}.com", [rule("cafe\u{0301}.com", true)]),
            ("x.caf\u{00E9}.com", [rule("cafe\u{0301}.com", true)]),
            ("a.bb.cc", [rule("bb.cc", true), rule("a.bb.cc", true)]),
            ("a.bb.cc", [rule("a.bb.cc", true), rule("bb.cc", true)]),
            ("b.cc", [rule("b.cc", true), rule("b.cc", false)]),
        ]
        for (host, rules) in hostCases {
            forHost(recording, "manual", host: host, rules: rules)
        }
        let sixtyFour = String(repeating: "a", count: 64)
        let names = ["", " ", "vim", " vim ", "\tvim\n", "\u{00A0}vim", "vim\u{200B}", "\u{200B}", "a/b", "/usr/bin/vim", "two words",
                     "a\u{00A0}b", "a\u{3000}b", sixtyFour, sixtyFour + "a", String(repeating: "e\u{0301}", count: 64),
                     String(repeating: "e\u{0301}", count: 65), String(repeating: "\u{1F1EF}\u{1F1F5}", count: 64), "Vim", "日本語",
                     "a\r\nb", "\r\n"]
        for name in names {
            programName(recording, "manual", name)
        }
        let vim = ProgramRule(name: "vim", target: .keepAsIs)
        for (name, rules) in [(nil, [vim]), ("vim", [vim]), ("Vim", [vim]), ("vim", []), ("", [vim]), (nil, []),
                              ("vim", [ProgramRule(name: "vim", target: .slot(.english)), vim])] as [(String?, [ProgramRule])] {
            programContext(recording, "manual", program: name, rules: rules)
        }
        let schemeCases: [(String, [String])] = [
            ("com.example.browser", ["http"]), ("com.example.browser", ["HTTPS"]), ("com.example.browser", ["mailto"]),
            ("com.example.browser", []), ("com.example.browser", ["Http", "ftp"]), ("com.example.browser", ["http:"]),
            ("com.example.browser", [" http"]), ("com.apple.campo", []), ("com.apple.campo", ["https"]),
            ("COM.APPLE.SAFARI", []), ("", ["http"]),
        ]
        for (app, schemes) in schemeCases {
            recording.add("manual", "catalog.app", obj(["app": .string(app), "schemes": list(schemes)]), catalogApp(app, schemes: schemes))
        }
    }

    // MARK: Random

    private func recordRandom(_ recording: Recording, _ random: inout Random) {
        for _ in 0..<260 {
            let (config, _) = MadeUp.trip(MadeUp.config(&random))
            let settings = AppActivationSettings(config: config)
            let ruleApps = config.appRules.map(\.appID)
            let app = random.chance(50) && !ruleApps.isEmpty ? random.pick(ruleApps) : random.pick(MadeUp.apps)
            let remembered = random.chance(60) ? random.pick(MadeUp.sources.map(\.id) + [""]) : nil
            ofApp(recording, "random", settings, app: app, remembered: remembered)
        }
        for _ in 0..<60 {
            let (config, input) = MadeUp.trip(MadeUp.config(&random))
            let settings = AppActivationSettings(config: config)
            recording.add("random", "rules.settings", obj(["config": input]), ok(Self.settingsJSON(settings)))
            recording.add("random", "rules.isAnythingOn", obj(["settings": Self.settingsJSON(settings)]), ok(.bool(settings.isAnythingOn)))
        }
        for _ in 0..<50 {
            let (config, input) = MadeUp.trip(MadeUp.config(&random))
            recording.add("random", "rules.launcherSlot", obj(["config": input]), ok(str(config.launcherSlot?.rawValue)))
            recording.add("random", "rules.englishSlot", obj(["config": input]), ok(str(config.englishSlot?.rawValue)))
        }
        for _ in 0..<60 {
            let (config, input) = MadeUp.trip(MadeUp.config(&random, bindings: 0...2))
            let slots = config.slots.map(\.id.rawValue)
            switch random.below(6) {
            case 0:
                let rule = AppRule(appID: random.pick(MadeUp.apps + config.appRules.map(\.appID)), name: random.chance(50) ? "Named" : nil,
                                   target: MadeUp.slotTarget(&random, slots: slots), rememberInstead: random.chance(40))
                let (back, ruleJSON) = roundTrip(rule)
                recording.add("random", "rules.setApp", obj(["config": input, "rule": ruleJSON]), ok(obj(["config": J.encoded(config.setting(back))])))
            case 1:
                let app = random.pick(MadeUp.apps + config.appRules.map(\.appID))
                recording.add("random", "rules.removeApp", obj(["config": input, "app": .string(app)]),
                              ok(obj(["config": J.encoded(config.removingAppRule(for: app))])))
            case 2:
                let rule = WebsiteRule(domain: random.pick(MadeUp.domains + config.websiteRules.map(\.domain)),
                                       includesSubdomains: random.chance(50), target: MadeUp.slotTarget(&random, slots: slots))
                let (back, ruleJSON) = roundTrip(rule)
                recording.add("random", "rules.setWebsite", obj(["config": input, "rule": ruleJSON]),
                              ok(obj(["config": J.encoded(config.setting(back))])))
            case 3:
                let domain = random.pick(MadeUp.domains + config.websiteRules.map(\.domain))
                recording.add("random", "rules.removeWebsite", obj(["config": input, "domain": .string(domain)]),
                              ok(obj(["config": J.encoded(config.removingWebsiteRule(for: domain))])))
            case 4:
                let rule = ProgramRule(name: random.pick(MadeUp.programs), target: MadeUp.slotTarget(&random, slots: slots))
                let (back, ruleJSON) = roundTrip(rule)
                recording.add("random", "rules.setProgram", obj(["config": input, "rule": ruleJSON]),
                              ok(obj(["config": J.encoded(config.setting(back))])))
            default:
                let name = random.pick(MadeUp.programs)
                recording.add("random", "rules.removeProgram", obj(["config": input, "name": .string(name)]),
                              ok(obj(["config": J.encoded(config.removingProgramRule(for: name))])))
            }
        }
        let labels = ["a", "b", "www", "docs", "mail", "example", "google", "github", "com", "jp", "1", "127", "0"]
        for _ in 0..<80 {
            let rules = (0..<random.within(0...4)).map { _ in
                WebsiteRule(domain: random.pick(MadeUp.domains), includesSubdomains: random.chance(60), target: .keepAsIs)
            }
            let host: String
            if random.chance(50), let rule = rules.first {
                host = (0..<random.within(0...2)).map { _ in random.pick(labels) }.map { $0 + "." }.joined() + rule.domain
            } else {
                host = (0..<random.within(1...4)).map { _ in random.pick(labels) }.joined(separator: ".")
            }
            forHost(recording, "random", host: host, rules: rules)
        }
        let pieces = ["vim", "n", "/", " ", "\t", "-", "_", ".", "é", "e\u{0301}", "\u{00A0}", "日本", "x", "\u{1F600}"]
        for _ in 0..<40 {
            programName(recording, "random", (0..<random.within(0...6)).map { _ in random.pick(pieces) }.joined())
        }
        for _ in 0..<20 {
            let rules = (0..<random.within(0...3)).map { _ in ProgramRule(name: random.pick(MadeUp.programs), target: .keepAsIs) }
            programContext(recording, "random", program: random.chance(80) ? random.pick(MadeUp.programs) : nil, rules: rules)
        }
        let schemes = ["http", "https", "HTTP", "Https", "ftp", "mailto", "x-http", "", "file"]
        for _ in 0..<30 {
            let app = random.pick(MadeUp.apps + Array(BrowserCatalog.engines.keys).sorted() + ["com.example.reader"])
            let some = random.some(schemes, percent: 25)
            recording.add("random", "catalog.app", obj(["app": .string(app), "schemes": list(some)]), catalogApp(app, schemes: some))
        }
    }
}
