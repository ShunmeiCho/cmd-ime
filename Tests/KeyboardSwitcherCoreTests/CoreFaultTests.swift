#if DEBUG
import Foundation
import Testing
@testable import KeyboardSwitcherCore

/// The core answers with a crash, as it does when it panics: what was asked for does not happen, whoever
/// waits for it hears, and nothing is lost.
struct CoreFaultTests {
    private let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)

    private var store: ConfigStore { ConfigStore(url: root.appendingPathComponent("config.json")) }

    /// Other calls, those of a test that runs at the same time included, get their real answers.
    private func whileTheCoreCrashes<Result>(on function: String, _ body: () throws -> Result) rethrows -> Result {
        try CoreFaults.$standIn.withValue({ name in
            name == function ? CoreFaults.crash : nil
        }, operation: body)
    }

    private func crash(on function: String) -> CoreFault {
        CoreFault(function: function, reason: "crashed")
    }

    private func writtenSettings() throws -> Data {
        var config = SwitcherConfig.default
        config.rememberInputSourcePerApp = true
        try store.save(config)
        return try Data(contentsOf: store.url)
    }

    @Test("a save that the core fails says so and leaves the file")
    func save() throws {
        let before = try writtenSettings()

        #expect(throws: crash(on: "config.save")) {
            try whileTheCoreCrashes(on: "config.save") { try store.save(.default) }
        }

        #expect(try Data(contentsOf: store.url) == before)
        #expect(try FileManager.default.contentsOfDirectory(atPath: root.path) == ["config.json"])
    }

    @Test("a launch that the core fails says so, and the file and a copy of it stay")
    func launch() throws {
        let before = try writtenSettings()

        #expect(throws: crash(on: "config.open")) {
            try whileTheCoreCrashes(on: "config.open") { try store.loadOrRecover() }
        }

        // The app goes on with other settings, and its next save writes those over the file.
        #expect(try Data(contentsOf: store.url) == before)
        #expect(try FileManager.default.contentsOfDirectory(atPath: root.path).sorted() == ["config.json", "config.json.before-reset.bak"])
        #expect(try Data(contentsOf: store.url.appendingPathExtension("before-reset.bak")) == before)
    }

    @Test("a command that the core fails says so and writes nothing")
    func command() throws {
        let before = try writtenSettings()

        #expect(throws: crash(on: "config.open")) {
            try whileTheCoreCrashes(on: "config.open") { try store.loadWithoutRecovering() }
        }

        #expect(try Data(contentsOf: store.url) == before)
        #expect(try FileManager.default.contentsOfDirectory(atPath: root.path) == ["config.json"])
    }

    @Test("a changed file that the core fails to read changes no settings")
    func reload() throws {
        let file = try writtenSettings()

        let decision = whileTheCoreCrashes(on: "config.reload") { ConfigReload.decide(fileData: file, applied: .default) }

        #expect(decision == .unreadable(crash(on: "config.reload").localizedDescription))
    }

    @Test("an import that the core fails changes nothing")
    func importing() throws {
        let before = try writtenSettings()
        let folder = root.appendingPathComponent("export")
        let transfer = SettingsTransfer(store: store, recipesURL: root.appendingPathComponent("activation-recipes.json"))
        _ = try transfer.export(to: folder)

        for function in ["config.import", "config.save"] {
            #expect(throws: (any Error).self) {
                try whileTheCoreCrashes(on: function) { try transfer.importSettings(from: folder) }
            }
            #expect(try Data(contentsOf: store.url) == before, "\(function)")
        }
    }

    @Test("a change that the core fails leaves the settings as they are, and no save takes them")
    func change() throws {
        let before = try writtenSettings()
        let config = try store.load()
        let abc = InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true)
        let key = try ShortcutParser.parse("option+p")
        func edited(_ edit: (inout SwitcherConfig) -> Void) -> SwitcherConfig {
            var copy = config
            edit(&copy)
            return copy
        }
        let changes: [(function: String, change: () -> SwitcherConfig)] = [
            ("slots.moveTo", { config.movingSlot(from: 0, to: 2) }),
            ("slots.moveBy", { config.movingSlot(.english, by: 1) }),
            ("slots.rebuild", { config.rebuildingSlots(from: [abc]) }),
            ("config.migrated", { config.migrated() }),
            ("rules.setApp", { config.setting(AppRule(appID: "com.example.app", target: .slot(.english))) }),
            ("rules.removeApp", { config.removingAppRule(for: "com.example.app") }),
            ("rules.setWebsite", { config.setting(WebsiteRule(domain: "example.com", target: .slot(.english))) }),
            ("rules.removeWebsite", { config.removingWebsiteRule(for: "example.com") }),
            ("rules.setProgram", { config.setting(ProgramRule(name: "vim", target: .slot(.english))) }),
            ("rules.removeProgram", { config.removingProgramRule(for: "vim") }),
            ("match.pin", { edited { $0.pinInputSourceID(abc.id, for: .english) } }),
            ("match.sanitize", { edited { $0.sanitizePreferredIDs(using: [abc]) } }),
            ("triggers.bindSlot", { edited { $0.upsertSwitchBinding(trigger: key, role: .english) } }),
            ("triggers.unbindSlot", { config.removingSwitchBindings(for: .english) }),
            ("triggers.remap", { edited { $0.upsertRemapBinding(trigger: key, output: key) } }),
            ("triggers.bindPeek", { edited { _ = $0.upsertPeekBinding(trigger: key) } }),
        ]
        for (function, change) in changes {
            var result = whileTheCoreCrashes(on: function, change)
            #expect(result.coreFault == crash(on: function), "\(function)")
            // One that comes after it and works does not make up for it.
            result = result.settingProgramRulesPaused(true).movingSlot(from: 0, to: 1)
            #expect(throws: crash(on: function), "\(function)") { try store.save(result) }
            #expect(try Data(contentsOf: store.url) == before, "\(function)")
            result = whileTheCoreCrashes(on: function, change)
            result.coreFault = nil
            #expect(result == config, "\(function)")
            #expect(change().coreFault == nil, "\(function): the core does answer it")
        }

        let detected = whileTheCoreCrashes(on: "slots.detected") { SwitcherConfig.detected(from: [abc]) }
        #expect(throws: crash(on: "slots.detected")) { try store.save(detected) }
        #expect(try Data(contentsOf: store.url) == before)
        #expect(try FileManager.default.contentsOfDirectory(atPath: root.path) == ["config.json"])
    }

    @Test("lists that the core fails to go through are not taken for empty")
    func lists() {
        let sources = [InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true)]
        let websites = [WebsiteRule(domain: "example.com", target: .slot(.english))]
        let programs = [ProgramRule(name: "vim", target: .slot(.english))]
        #expect(whileTheCoreCrashes(on: "match.onePerID") { InputSourceMatcher.uniqueByID(sources) } == sources)
        #expect(whileTheCoreCrashes(on: "rules.onePerDomain") { websites.uniquedByDomain() } == websites)
        #expect(whileTheCoreCrashes(on: "rules.onePerName") { programs.uniquedByName() } == programs)
    }

    @Test("a change that can be refused throws the fault, not a refusal")
    func refusableChange() throws {
        let trigger = try ShortcutParser.parse("option+p")
        #expect(throws: crash(on: "triggers.replacePeek")) {
            try whileTheCoreCrashes(on: "triggers.replacePeek") { try SwitcherConfig.default.replacingPeekBinding(with: trigger) }
        }
    }

    @Test("an app that comes to the front while the core fails gets no switch")
    func appMemory() {
        let pinyin = "com.apple.inputmethod.SCIM.ITABC"
        let abc = "com.apple.keylayout.ABC"
        var tracker = AppMemoryTracker(ownAppID: "own", frontmostAppID: "chat")
        tracker.sourceChanged(to: pinyin, context: AppMemoryContext())
        _ = tracker.appActivated("terminal", currentSourceID: pinyin, context: AppMemoryContext())
        tracker.sourceChanged(to: abc, context: AppMemoryContext())
        func comeBack() -> AppMemoryTracker.Restore {
            tracker.appActivated("chat", currentSourceID: abc, context: AppMemoryContext())
        }

        #expect(whileTheCoreCrashes(on: "memory.step", comeBack) == .none)
        #expect(tracker.rememberedSourceID(for: "chat") == pinyin, "what it knew is kept")
        #expect(comeBack() == .select(sourceID: pinyin))
    }

    @Test("a slot that the core finds no source for has none")
    func matching() {
        let sources = [InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true)]
        #expect(InputSourceMatcher.bestMatch(for: .english, sources: sources, config: .default) != nil)
        let match = whileTheCoreCrashes(on: "match.find") {
            InputSourceMatcher.bestMatch(for: .english, sources: sources, config: .default)
        }
        #expect(match == nil)
    }

    @Test("a fault names the function and says that nothing was changed")
    func wording() {
        #expect(crash(on: "config.save").errorDescription?.contains("config.save: crashed") == true)
    }
}
#endif
