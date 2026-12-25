#if DEBUG
import Foundation
import Testing
@testable import KeyboardSwitcherCore

/// The core answers with a crash, as it does when it panics: what was asked for does not happen, whoever
/// waits for it hears, and nothing is lost.
struct CoreFaultTests {
    private let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)

    private var store: ConfigStore { ConfigStore(url: root.appendingPathComponent("config.json")) }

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

    @Test("a launch that the core fails says so, and what the app goes on with is not saved over the file")
    func launch() throws {
        let before = try writtenSettings()

        try inAProcessOfItsOwn {
            #expect(throws: crash(on: "config.open")) {
                try whileTheCoreCrashes(on: "config.open") { try store.loadOrRecover() }
            }
            // The user turns something on in the defaults, and everything the core is asked from here on works.
            let standIn = SwitcherConfig.default.completingSetup().settingProgramRulesPaused(true)
            #expect(throws: crash(on: "config.open")) { try store.save(standIn) }
        }

        #expect(try Data(contentsOf: store.url) == before)
        #expect(try FileManager.default.contentsOfDirectory(atPath: root.path) == ["config.json"])
        // Opened again, the app has the user's settings and saves them.
        var config = try store.loadOrRecover().config
        #expect(config.rememberInputSourcePerApp)
        config.rememberInputSourcePerApp = false
        try store.save(config)
        #expect(try store.load() == config)
    }

    @Test("a trigger is not saved when the core did not say whether it is free")
    func triggerQuestions() throws {
        let before = try writtenSettings()
        let config = try store.load()
        let key = try ShortcutParser.parse("option+p")
        let taken = SystemChord(keyCode: key.keyCode, modifiers: Set(key.modifiers))
        // Each would say no if it were asked: the slot in front has the key, or macOS does.
        var bound = config
        bound.upsertSwitchBinding(trigger: key, role: .chinese)
        let oneShot = try #require(config.bindings.first { $0.action.role == .chinese }?.trigger)
        let questions: [(function: String, trigger: KeyTrigger, isFree: () -> Bool)] = [
            ("triggers.reserved", key, { !key.isReserved(by: [taken]) }),
            ("triggers.oneShotConflict", oneShot, { config.oneShotModifierConflict(for: oneShot, excluding: .english) == nil }),
            ("triggers.conflict", key, { bound.conflictingBinding(for: key, excluding: .english) == nil }),
        ]
        for (function, trigger, isFree) in questions {
            #expect(!isFree(), "\(function)")
            try inAProcessOfItsOwn {
                #expect(whileTheCoreCrashes(on: function, isFree), "\(function): nothing says it is taken")
                var next = config
                next.upsertSwitchBinding(trigger: trigger, role: .english)
                #expect(throws: crash(on: function), "\(function)") { try store.save(next) }
            }
            #expect(try Data(contentsOf: store.url) == before, "\(function)")
        }
    }

    @Test("nothing that writes settings does once the core has failed at anything")
    func everyWriter() throws {
        let before = try writtenSettings()
        let sources = [InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true)]
        let transfer = SettingsTransfer(store: store, recipesURL: root.appendingPathComponent("activation-recipes.json"))
        let export = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        _ = try transfer.export(to: export)
        let broken = ConfigStore(url: root.appendingPathComponent("broken/config.json"))
        try FileManager.default.createDirectory(at: broken.url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("not settings".utf8).write(to: broken.url)

        try inAProcessOfItsOwn {
            // It marks no settings: the list just stays as it was.
            _ = whileTheCoreCrashes(on: "match.onePerID") { InputSourceMatcher.uniqueByID(sources) }
            let fault = crash(on: "match.onePerID")
            #expect(throws: fault) { try store.save(.default) }
            #expect(throws: fault) { try store.resettingSlots(in: .default, from: sources) }
            #expect(throws: fault) { try transfer.importSettings(from: export) }
            #expect(throws: fault) { try broken.loadOrRecover() }
        }

        #expect(try Data(contentsOf: store.url) == before)
        #expect(try FileManager.default.contentsOfDirectory(atPath: root.path).sorted() == ["broken", "config.json"])
        #expect(try FileManager.default.contentsOfDirectory(atPath: broken.url.deletingLastPathComponent().path) == ["config.json"])
        #expect(try Data(contentsOf: broken.url) == Data("not settings".utf8))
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
            try inAProcessOfItsOwn {
                var result = whileTheCoreCrashes(on: function, change)
                #expect(result.coreFault == crash(on: function), "\(function)")
                #expect(result != config, "\(function): whoever asks goes on to save it, and hears")
                result.coreFault = nil
                #expect(result == config, "\(function)")
                // One that comes after it and works does not make up for it.
                result = result.settingProgramRulesPaused(true).movingSlot(from: 0, to: 1)
                #expect(throws: crash(on: function), "\(function)") { try store.save(result) }
            }
            #expect(try Data(contentsOf: store.url) == before, "\(function)")
            #expect(change().coreFault == nil, "\(function): the core does answer it")
        }

        try inAProcessOfItsOwn {
            let detected = whileTheCoreCrashes(on: "slots.detected") { SwitcherConfig.detected(from: [abc]) }
            #expect(throws: crash(on: "slots.detected")) { try store.save(detected) }
        }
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
        // They may then hold one name twice.
        let twice = AppActivationSettings(programRules: programs + [ProgramRule(name: "vim", target: .slot(.chinese))])
        #expect(whileTheCoreCrashes(on: "rules.onePerName") { twice.programTargets } == ["vim": .slot(.chinese)])
    }

    @Test("settings that the core fails to decode are a fault, and what holds no settings is none")
    func decoding() throws {
        let file = try writtenSettings()

        try inAProcessOfItsOwn {
            #expect(throws: DecodingError.self) {
                try JSONDecoder().decode(SwitcherConfig.self, from: Data(#"{"slots": 1}"#.utf8))
            }
            #expect(CoreFault.first == nil)
            #expect(throws: crash(on: "config.read")) {
                try whileTheCoreCrashes(on: "config.read") { try JSONDecoder().decode(SwitcherConfig.self, from: file) }
            }
            #expect(throws: crash(on: "config.read")) { try store.save(.default) }
        }
    }

    @Test("a theme is not written when the settings that select it would not be")
    func themes() throws {
        let themes = IndicatorThemeStore(configStore: store)
        let copy = themes.duplicate(of: BuiltInIndicatorThemes.all[0], existing: [])
        let exported = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).json")
        try themes.exporting(copy, to: exported)

        try inAProcessOfItsOwn {
            _ = whileTheCoreCrashes(on: "config.migrated") { SwitcherConfig.default.migrated() }
            let fault = crash(on: "config.migrated")
            #expect(throws: fault) { try themes.savingToSelect(copy) }
            #expect(throws: fault) { try themes.importing(from: exported, existing: []) }
        }

        #expect(!FileManager.default.fileExists(atPath: themes.directory.path))
        try themes.savingToSelect(copy)
        #expect(themes.listing().themes.last == copy)
    }

    @Test("a slot that the core did not move is not where it was to go")
    func movedSlot() throws {
        let config = SwitcherConfig.default
        let last = config.slots.count - 1
        let moved = whileTheCoreCrashes(on: "slots.moveTo") { config.movingSlot(from: 0, to: last) }

        #expect(!moved.hasSlot(config.slots[0].id, at: last))
        #expect(moved.hasSlot(config.slots[0].id, at: 0))
        // A drop below the last slot is a move to the last place.
        for destination in [last, last + 1] {
            #expect(config.movingSlot(from: 0, to: destination).hasSlot(config.slots[0].id, at: destination))
        }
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

    @Test("a fault names the function and says what the user has to do")
    func wording() {
        #expect(crash(on: "config.save").errorDescription == """
            CmdIME ran into an internal error (config.save: crashed). Nothing was changed, and no settings are saved \
            until you quit CmdIME and open it again.
            """)
    }
}
#endif
