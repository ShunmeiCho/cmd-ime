import Foundation
import KeyboardSwitcherCore

#if os(macOS)
import AppKit
import Carbon
#endif

enum CLIError: Error, LocalizedError {
    case missingCommand
    case unknownCommand(String)
    case missingArgument(String)
    case unknownSlot(String, available: [String])
    case invalidArgument(String)
    case unsupportedPlatform
    case ownFileUnknown

    var errorDescription: String? {
        switch self {
        case .missingCommand:
            "Missing command."
        case let .unknownCommand(command):
            "Unknown command: \(command)."
        case let .missingArgument(argument):
            "Missing argument: \(argument)."
        case let .unknownSlot(query, available):
            "unknown slot \"\(query)\". Slots: \(available.joined(separator: ", ")). Run \"keyboardctl slots\"."
        case let .invalidArgument(message):
            message
        case .unsupportedPlatform:
            "keyboardctl currently supports macOS only."
        case .ownFileUnknown:
            "keyboardctl did not find its own file, which the shell hook has to name. Nothing was changed."
        }
    }
}

/// What a command has done by now. An internal error can come after that, and the line about it must not say otherwise.
final class CommandEffect {
    var sentence = "Nothing was changed."
}

struct CLI {
    var args: [String]
    var configURL: URL
    let effect = CommandEffect()

    init(args: [String]) {
        var remaining = args
        var configURL = ConfigStore.defaultURL
        if remaining.first == "--config" {
            remaining.removeFirst()
            if let path = remaining.first {
                configURL = URL(fileURLWithPath: path)
                remaining.removeFirst()
            }
        }
        self.args = remaining
        self.configURL = configURL
    }

    func run() throws {
        guard let command = args.first else {
            printUsage()
            return
        }

        switch command {
        case "help", "--help", "-h":
            printUsage()
        case "path":
            print(configURL.path)
        case "scan":
            try scan(json: args.contains("--json"))
        case "init":
            try initialize(force: args.contains("--force"))
        case "show":
            try show()
        case "switch":
            try switchRole()
        case "source":
            try sourceCommand(Array(args.dropFirst()))
        case "diagnose":
            try diagnose(json: args.contains("--json"))
        case "lab":
            try runLab()
        #if DEBUG && os(macOS)
        // What the lab does to select a source, for a test: without a draft, a key or Accessibility.
        case "lab-child":
            let source = try argument(at: 1, name: "input source id")
            do {
                try MacLabStage(clientBundleID: "").select(source)
            } catch let stop as LabStop {
                LabRunner.end(on: stop, client: "")
            }
        #endif
        case "listen":
            try listen()
        case "slots":
            try listSlots()
        case "slot":
            try manageSlot()
        case "bind":
            try bind()
        case "remap":
            try remap()
        case "quit":
            try quitApp()
        case "app-rule":
            try manageAppRule()
        case "website-rule":
            try manageWebsiteRule()
        case "program-rule":
            try manageProgramRule()
        case "program-switch":
            try switchForProgram()
        case "shell-init":
            try printShellHook()
        case "shell-integration":
            try manageShellIntegration()
        case "export":
            try exportSettings()
        case "import":
            try importSettings()
        default:
            guard SourceCommandPolicy.looksLikeInputSourceID(command, knownCommands: Self.knownCommands) else {
                throw CLIError.unknownCommand(command)
            }
            try sourceCommand(args)
        }
    }

    private func scan(json: Bool) throws {
        #if os(macOS)
        let service = MacInputSourceService()
        let sources = try service.listInputSources()
        if json {
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            print(String(decoding: try encoder.encode(sources), as: UTF8.self))
            return
        }

        for source in sources {
            let selectable = source.isSelectCapable ? "yes" : "no"
            let languages = source.languages.joined(separator: ",")
            print("\(source.id)\t\(source.localizedName)\t\(languages)\tselectable=\(selectable)")
        }
        #else
        throw CLIError.unsupportedPlatform
        #endif
    }

    private func initialize(force: Bool) throws {
        #if os(macOS)
        let service = MacInputSourceService()
        let store = ConfigStore(url: configURL)
        if FileManager.default.fileExists(atPath: configURL.path), !force {
            print("Config already exists: \(configURL.path)")
            print("Use --force to overwrite it.")
            return
        }

        let sources = try service.listInputSources()
        // A config written by the CLI is not a GUI first run: keep the setup guide hidden.
        let config = SwitcherConfig.detected(from: sources).completingSetup()
        try save(config, to: store)
        print("Wrote \(configURL.path)")
        #else
        throw CLIError.unsupportedPlatform
        #endif
    }

    private func show() throws {
        let config = try loadConfig()
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        print(String(decoding: try encoder.encode(config), as: UTF8.self))
    }

    private func switchRole() throws {
        #if os(macOS)
        let service = MacInputSourceService()
        let config = try loadConfig()
        let role = try requireSlot(argument(at: 1, name: "slot"), in: config).id
        try select(role, in: config, service: service)
        #else
        throw CLIError.unsupportedPlatform
        #endif
    }

    #if os(macOS)
    /// Selects the source of `role` with the Kana prelude the event tap uses, and confirms it.
    func select(_ role: InputRole, in config: SwitcherConfig, service: MacInputSourceService) throws {
        let sources = try service.listInputSources()
        guard let source = InputSourceMatcher.bestMatch(for: role, sources: sources, config: config) else {
            throw InputSourceServiceError.notFound(role.rawValue)
        }
        // Same Kana prelude as the event tap. Without Accessibility trust the post does nothing
        // and the select below proceeds as a plain select.
        SwitchActivationPolicy.selectWithKanaPrelude(
            target: source,
            current: { try? service.currentInputSource() },
            userRecipes: ActivationRecipeStore().load().recipes,
            postKana: EventTapMonitor.postKanaKeyEvent,
            wait: { delay, then in
                // Run the loop rather than sleep: a blocked loop keeps TIS's cached current source stale,
                // so the confirmation below would still read the source from before the Kana switch.
                RunLoop.current.run(until: Date(timeIntervalSinceNow: delay))
                then()
            },
            select: {}
        )
        let current = try service.selectInputSourceAndConfirm(id: source.id)
        guard let current, current.id == source.id else {
            fputs(InputSourceInfo.verificationMessage(requested: source, current: current) + "\n", stderr)
            exit(1)
        }
        effect.sentence = Self.sourceWasSelected
        print("Selected \(source.localizedName) for \(role.rawValue)")
    }
    #endif

    private static let sourceWasSelected = "The input source was selected before that."

    private func diagnose(json: Bool) throws {
        #if os(macOS)
        let service = MacInputSourceService()
        let config = try loadConfig()
        let sources = try service.listInputSources()
        let report = DiagnosisReport(
            current: try service.currentInputSource(),
            config: config,
            sources: sources,
            systemPerDocumentSwitching: SystemInputSourceSettings.isPerDocumentSwitchingOn()
        )
        print(json ? report.json : report.text)
        #else
        throw CLIError.unsupportedPlatform
        #endif
    }

    private func listen() throws {
        #if os(macOS)
        let config = try loadConfig()
        let switcher = InputSourceSwitcher(config: config, postKana: EventTapMonitor.postKanaKeyEvent)
        switcher.onMessage = { print($0) }
        let monitor = EventTapMonitor(switcher: switcher)
        monitor.onMessage = { print($0) }
        try monitor.start()
        withExtendedLifetime(monitor) { RunLoop.main.run() }
        #else
        throw CLIError.unsupportedPlatform
        #endif
    }

    private func bind() throws {
        let trigger = try ShortcutParser.parse(argument(at: 1, name: "trigger"))
        let store = ConfigStore(url: configURL)
        var config = try loadConfig(from: store)
        let target = try argument(at: 2, name: "slot")
        // The keyword wins over a slot that happens to be called "peek".
        if target.lowercased() == Self.peekKeyword {
            try bindPeek(trigger, config: &config, store: store)
            return
        }
        if target.lowercased() == Self.toggleKeyword {
            try bindToggle(trigger, config: &config, store: store)
            return
        }
        let role = try requireSlot(target, in: config).id
        let displaced = config.slotsLeftWithoutTrigger(byBinding: trigger, to: role)
        config.upsertSwitchBinding(trigger: trigger, role: role)
        try save(config, to: store)
        for previous in displaced {
            fputs("note: \(trigger.displayName) was bound to \(previous.rawValue); it now has no trigger\n", stderr)
        }
        print("Bound \(trigger.displayName) to \(role.rawValue)")
    }

    private static let peekKeyword = "peek"

    private func bindPeek(_ trigger: KeyTrigger, config: inout SwitcherConfig, store: ConfigStore) throws {
        if trigger.isReservedMacInputSourceShortcut {
            throw PeekBindingError.reservedByMacOS(trigger)
        }
        let displaced = config.upsertPeekBinding(trigger: trigger)
        try save(config, to: store)
        for binding in displaced {
            fputs("note: \(trigger.displayName) was used by \(config.ownerDescription(of: binding)); it is now the peek trigger\n", stderr)
        }
        print("Bound \(trigger.displayName) to peek (show the current input source)")
    }

    private static let toggleKeyword = "toggle"

    private func bindToggle(_ trigger: KeyTrigger, config: inout SwitcherConfig, store: ConfigStore) throws {
        if trigger.isReservedMacInputSourceShortcut {
            throw ToggleBindingError.reservedByMacOS(trigger)
        }
        let first = try requireSlot(argument(at: 3, name: "first slot"), in: config).id
        let second = try requireSlot(argument(at: 4, name: "second slot"), in: config).id
        let displaced = try config.upsertToggleBinding(trigger: trigger, slots: first, second)
        try save(config, to: store)
        for binding in displaced {
            fputs("note: \(trigger.displayName) was used by \(config.ownerDescription(of: binding)); it is now the toggle trigger\n", stderr)
        }
        print("Bound \(trigger.displayName) to toggle between \(first.rawValue) and \(second.rawValue)")
    }

    private func remap() throws {
        let trigger = try ShortcutParser.parse(argument(at: 1, name: "trigger"))
        let output = try ShortcutParser.parse(argument(at: 2, name: "output"))
        let store = ConfigStore(url: configURL)
        var config = try loadConfig(from: store)
        config.upsertRemapBinding(trigger: trigger, output: output)
        try save(config, to: store)
        print("Remapped \(trigger.displayName) to \(output.displayName)")
    }

    // MARK: - export / import

    /// Recipes travel with the config folder here, so `--config <scratch>` never reads or
    /// writes the live activation-recipes.json. For the default config it is the same file.
    private var settingsTransfer: SettingsTransfer {
        SettingsTransfer(
            store: ConfigStore(url: configURL),
            recipesURL: configURL.deletingLastPathComponent().appendingPathComponent(SettingsTransfer.recipesFileName)
        )
    }

    private func exportSettings() throws {
        let destination = URL(fileURLWithPath: try argument(at: 1, name: "new-folder"))
        effect.sentence = "The export may not be complete."
        let plan = try settingsTransfer.export(to: destination)
        print("Exported settings to \(destination.path)")
        print(Self.contentsLine(plan))
    }

    private func importSettings() throws {
        let folder = URL(fileURLWithPath: try argument(at: 1, name: "folder"))
        let transfer = settingsTransfer
        let plan = try transfer.inspect(folder)
        let configBefore = try? Data(contentsOf: transfer.store.url)
        let resourcesBefore = Self.resourceSnapshot(for: plan, in: transfer)
        let result = try transfer.importSettings(from: folder)
        effect.sentence = "The settings were imported before that."
        print("Imported settings from \(folder.path)")
        print(Self.contentsLine(result.plan))
        if let backup = result.backupURL {
            print("Previous settings: \(backup.path)")
        }
        if result.plan.config.unreadableBindingCount > 0 {
            fputs("warning: \(result.plan.config.unreadableBindingCount) binding(s) use an action this version "
                + "does not have and were left out.\n", stderr)
        }
        // A running CmdIME picks up a changed config.json by itself and then reads themes,
        // fonts and recipes again; an identical config.json, the same test it applies, is ignored.
        let appliedBefore = configBefore.flatMap { try? JSONDecoder().decode(SwitcherConfig.self, from: $0).migrated() }
        if let appliedBefore,
           ConfigReload.decide(fileData: try? Data(contentsOf: transfer.store.url), applied: appliedBefore) == .unchanged,
           Self.resourceSnapshot(for: plan, in: transfer) != resourcesBefore {
            print("config.json did not change, so a running CmdIME keeps its loaded themes, fonts and "
                + "activation recipes until it is relaunched.")
        }
    }

    /// Size and SHA-256 of each theme, font and recipes file the import writes, keyed by path;
    /// fingerprints, not contents, so a large font collection is never held in memory.
    private static func resourceSnapshot(for plan: SettingsImportPlan, in transfer: SettingsTransfer) -> [String: FileFingerprint] {
        let urls = plan.themeFileNames.map { transfer.store.themesDirectoryURL.appendingPathComponent($0) }
            + plan.fontFileNames.map { transfer.store.fontsDirectoryURL.appendingPathComponent($0) }
            + (plan.includesActivationRecipes ? [transfer.recipesURL] : [])
        var snapshot: [String: FileFingerprint] = [:]
        for url in urls {
            snapshot[url.path] = FileFingerprint.of(url)
        }
        return snapshot
    }

    private static func contentsLine(_ plan: SettingsImportPlan) -> String {
        let recipes = plan.includesActivationRecipes ? ", activation recipes" : ""
        return "  config.json, \(plan.themeFileNames.count) theme(s), \(plan.fontFileNames.count) font(s)\(recipes)"
    }

    func requireSlot(_ query: String, in config: SwitcherConfig) throws -> SwitchSlot {
        guard let slot = config.slot(matching: query) else {
            throw CLIError.unknownSlot(query, available: config.slots.map { $0.id.rawValue })
        }
        return slot
    }

    func save(_ config: SwitcherConfig, to store: ConfigStore) throws {
        let backupURL = try store.save(config)
        effect.sentence = "The settings were saved before that."
        if let backupURL {
            fputs("note: config upgraded to version \(config.version) (customizable slots); backup: \(backupURL.path); slot ids english/chinese/japanese unchanged. Run \"keyboardctl slots\".\n", stderr)
        }
    }

    private func triggerDescription(for slot: SwitchSlot, in config: SwitcherConfig) -> String {
        let triggers = config.triggerTexts(of: slot.id)
        return triggers.isEmpty ? "No trigger" : triggers.joined(separator: ", ")
    }

    private func listSlots() throws {
        #if os(macOS)
        let config = try loadConfig()
        let sources = try MacInputSourceService().listInputSources()
        print("id\tname\ttrigger\tmatched-source")
        for slot in config.slots {
            let result = InputSourceMatcher.match(for: slot.id, sources: sources, config: config)
            var match = result.source.map { "\($0.localizedName) (\($0.id))" } ?? "Not matched"
            if result.source != nil && result.tier != .preferredID {
                match += " [fallback: \(result.tier.rawValue)]"
            }
            print("\(slot.id.rawValue)\t\(slot.name)\t\(triggerDescription(for: slot, in: config))\t\(match)")
        }
        #else
        throw CLIError.unsupportedPlatform
        #endif
    }

    private func manageSlot() throws {
        let operation = try argument(at: 1, name: "add or remove")
        let store = ConfigStore(url: configURL)
        switch operation {
        case "remove":
            let query = try argument(at: 2, name: "slot")
            guard args.count == 3 else { throw CLIError.invalidArgument("Usage: keyboardctl slot remove <slot>") }
            let config = try loadConfig(from: store)
            let slot = try requireSlot(query, in: config)
            try save(config.removingSlot(slot.id), to: store)
            print("Removed \(slot.id.rawValue)")
        case "add":
            #if os(macOS)
            var sourceQuery: String?
            var name: String?
            var index = 2
            while index < args.count {
                if args[index] == "--name" {
                    guard name == nil else { throw CLIError.invalidArgument("Specify --name only once.") }
                    name = try argument(at: index + 1, name: "name after --name")
                    index += 2
                } else {
                    guard sourceQuery == nil, !args[index].hasPrefix("--") else {
                        throw CLIError.invalidArgument("Usage: keyboardctl slot add [<number|source-id>] [--name N]")
                    }
                    sourceQuery = args[index]
                    index += 1
                }
            }
            let config = try loadConfig(from: store)
            let sources = try MacInputSourceService().listInputSources()
            let choices = config.unassignedSources(from: sources)
            guard let sourceQuery else {
                for (index, source) in choices.enumerated() {
                    print("\(index + 1)\t\(source.localizedName)\t\(source.id)")
                }
                if choices.isEmpty { print("No unassigned input sources. Add one in System Settings > Keyboard > Input Sources.") }
                else { print("Run keyboardctl slot add <number|source-id> [--name N].") }
                return
            }
            let source: InputSourceInfo
            if let exact = sources.first(where: { $0.id == sourceQuery }) {
                source = exact
            } else if let number = Int(sourceQuery), number > 0, number <= choices.count {
                source = choices[number - 1]
            } else {
                throw CLIError.invalidArgument("Unknown input source or choice \"\(sourceQuery)\". Run \"keyboardctl slot add\" to list choices.")
            }
            let added = try config.addingSlot(for: source, name: name)
            try save(added.config, to: store)
            print("Added \(added.slot.id.rawValue) (\(added.slot.name)); trigger: \(triggerDescription(for: added.slot, in: added.config))")
            #else
            throw CLIError.unsupportedPlatform
            #endif
        default:
            throw CLIError.unknownCommand("slot \(operation)")
        }
    }

    private func quitApp() throws {
        #if os(macOS)
        let runningApps = NSRunningApplication.runningApplications(
            withBundleIdentifier: "com.shunmei.cmd-ime"
        )

        for app in runningApps {
            app.terminate()
        }

        Thread.sleep(forTimeInterval: 0.4)

        let stillRunning = NSRunningApplication.runningApplications(
            withBundleIdentifier: "com.shunmei.cmd-ime"
        )
        if !stillRunning.isEmpty {
            for app in stillRunning {
                app.forceTerminate()
            }
        }

        let terminatedByProcessName = terminateByProcessName()
        if runningApps.isEmpty && !terminatedByProcessName {
            print("CmdIME is not running")
        } else {
            print("Quit CmdIME")
        }
        #else
        throw CLIError.unsupportedPlatform
        #endif
    }

    #if os(macOS)
    private func terminateByProcessName() -> Bool {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/pkill")
        process.arguments = ["-x", "CmdIME"]

        do {
            try process.run()
            process.waitUntilExit()
            return process.terminationStatus == 0
        } catch {
            return false
        }
    }
    #endif


    /// Types into TextEdit through each slot's own trigger and reads the text back.
    private func runLab() throws {
        #if os(macOS)
        func number(after flag: String) -> Int? { value(after: flag).flatMap(Int.init) }
        var options = LabOptions()
        options.attempts = max(1, number(after: "--attempts") ?? 2)
        options.settleMs = max(100, number(after: "--settle") ?? 400)
        options.restMs = number(after: "--rest") ?? 0
        options.forcesDirect = args.contains("--direct")
        options.skipsBaseline = args.contains("--no-baseline")
        options.reselectMs = number(after: "--reselect") ?? 0
        options.refocuses = args.contains("--refocus")
        options.warmupKeyCode = number(after: "--warmup") ?? 0
        options.warmupModifierKeyCode = number(after: "--warmup-mod") ?? 0
        options.leavesLatinMode = args.contains("--latin-first")
        if let client = value(after: "--client") { options.clientBundleID = client }
        options.awayBundleID = value(after: "--away")
        let slots = value(after: "--slots").map { Set($0.split(separator: ",").map(String.init)) } ?? []
        let runner = LabRunner(config: try loadConfig(), onlySlots: slots, options: options)
        effect.sentence = "What the lab measured does not count."
        try runner.run(json: args.contains("--json"))
        #else
        throw CLIError.unsupportedPlatform
        #endif
    }

    private func value(after flag: String) -> String? {
        guard let index = args.firstIndex(of: flag), args.index(after: index) < args.endIndex else { return nil }
        return args[args.index(after: index)]
    }

    // MARK: - source

    /// Every word `run()` dispatches on. A first argument that is not one of these and looks
    /// like an input source id is read as one, so `keyboardctl <id>` works like `im-select <id>`.
    private static let knownCommands: Set<String> = [
        "help", "--help", "-h", "path", "scan", "init", "show", "switch", "source",
        "diagnose", "listen", "slots", "slot", "bind", "remap", "quit", "app-rule", "website-rule", "program-rule", "program-switch", "shell-init", "shell-integration", "export", "import",
    ]

    /// Reads or sets the input source by id. Editor plugins call this on every mode change,
    /// so the read path prints the id and nothing else: Neovim merges a child's stderr into
    /// stdout, and one stray line there would be stored as the "current input source".
    private func sourceCommand(_ arguments: [String]) throws {
        #if os(macOS)
        let json = arguments.contains("--json")
        let quiet = arguments.contains("--quiet")
        let service = MacInputSourceService()

        switch SourceCommandPolicy.parse(arguments) {
        case .read:
            guard let current = try service.currentInputSource() else {
                exit(4)
            }
            if json {
                let encoder = JSONEncoder()
                encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
                print(String(decoding: try encoder.encode(current), as: UTF8.self))
            } else {
                print(current.id)
            }
        case let .select(id, waitMilliseconds):
            try selectSource(
                id: id, waitMilliseconds: waitMilliseconds, json: json, quiet: quiet,
                arguments: arguments, service: service
            )
        }
        #else
        throw CLIError.unsupportedPlatform
        #endif
    }

    #if os(macOS)
    private func selectSource(
        id: String,
        waitMilliseconds: Int?,
        json: Bool,
        quiet: Bool,
        arguments: [String],
        service: MacInputSourceService
    ) throws {
        func fail(_ message: String, code: Int32) -> Never {
            if !quiet { fputs("error: \(message)\n", stderr) }
            exit(code)
        }

        let previous = try? service.currentInputSource()
        let sources = try service.listInputSources()
        if let rejection = SourceCommandPolicy.rejection(
            for: id,
            selectable: sources.map(\.id),
            keyboardSources: try service.keyboardInputSourceIDs(),
            isInstalled: service.isInstalled(id: id)
        ) {
            fail(rejection.message, code: 1)
        }
        guard let target = sources.first(where: { $0.id == id }) else {
            fail(SourceCommandPolicy.Rejection.unknown(id: id).message, code: 1)
        }

        let recipes = ActivationRecipeStore().load().recipes
        let strategy = SwitchActivationPolicy.strategy(for: target, userRecipes: recipes)
        switch SourceCommandPolicy.selectionStep(
            target: target,
            current: previous,
            userRecipes: recipes,
            canPostKeys: AXIsProcessTrusted(),
            arguments: arguments
        ) {
        case .alreadyCurrent:
            report(target: target, previous: previous, changed: false, confirmed: true, strategy: strategy, json: json)
            return
        case .needsAccessibility:
            // The Kana key is posted as a keyboard event, which a process without Accessibility
            // trust cannot do. Selecting anyway looks like success and types Latin letters.
            fail(
                "\"\(target.localizedName)\" needs a Kana key press before it activates, and this "
                    + "process may not post keyboard events. Grant Accessibility to the program that "
                    + "runs keyboardctl, or switch from CmdIME itself.",
                code: 5
            )
        case .select(postsKana: true):
            EventTapMonitor.postKanaKeyEvent()
            // Running the loop, not sleeping: a blocked loop keeps TIS's cached current
            // source stale, so the confirmation below would read the value from before.
            let delay = SwitchActivationPolicy.kanaToSelectDelay(for: target, userRecipes: recipes)
            RunLoop.current.run(until: Date(timeIntervalSinceNow: delay))
        case .select(postsKana: false):
            break
        }

        do {
            try service.selectInputSource(id: id)
        } catch {
            fail("macOS refused to select \"\(id)\": \(error.localizedDescription)", code: 2)
        }
        effect.sentence = Self.sourceWasSelected

        guard waitMilliseconds != 0 else {
            report(target: target, previous: previous, changed: true, confirmed: false, strategy: strategy, json: json)
            return
        }

        let budget = Double(waitMilliseconds ?? 60) / 1000
        let deadline = Date(timeIntervalSinceNow: budget)
        var reselected = false
        while Date() < deadline {
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.005))
            let current = try? service.currentInputSource()
            if current?.id == id {
                report(target: target, previous: previous, changed: true, confirmed: true, strategy: strategy, json: json)
                return
            }
            // Someone else switched while we were confirming: an editor firing on Esc and i can
            // do that inside this window. Pushing our target back would fight the newer request.
            guard SourceCommandPolicy.shouldRetrySelection(
                current: current?.id,
                target: id,
                previous: previous?.id
            ) else {
                report(target: target, previous: previous, changed: true, confirmed: false, strategy: strategy, json: json)
                return
            }
            if !reselected {
                reselected = true
                try? service.selectInputSource(id: id)
            }
        }
        let current = try? service.currentInputSource()
        fail(InputSourceInfo.verificationMessage(requested: target, current: current ?? nil), code: 3)
    }

    private func report(
        target: InputSourceInfo,
        previous: InputSourceInfo?,
        changed: Bool,
        confirmed: Bool,
        strategy: SwitchActivationStrategy,
        json: Bool
    ) {
        guard json else { return }
        let payload: [String: Any] = [
            "id": target.id,
            "localizedName": target.localizedName,
            "previousID": previous?.id as Any,
            "changed": changed,
            "confirmed": confirmed,
            "strategy": strategy == .kanaThenSelect ? "kanaThenSelect" : "select",
        ]
        if let data = try? JSONSerialization.data(withJSONObject: payload, options: [.prettyPrinted, .sortedKeys]) {
            print(String(decoding: data, as: UTF8.self))
        }
    }
    #endif

    func argument(at index: Int, name: String) throws -> String {
        guard args.indices.contains(index) else {
            throw CLIError.missingArgument(name)
        }
        return args[index]
    }

    private func loadConfig() throws -> SwitcherConfig {
        try loadConfig(from: ConfigStore(url: configURL))
    }

    func loadConfig(from store: ConfigStore) throws -> SwitcherConfig {
        let result = try store.loadWithoutRecovering()
        if result.config.unreadableBindingCount > 0 {
            fputs(
                "warning: \(result.config.unreadableBindingCount) binding(s) in the config were "
                    + "use an action this version does not have (from a newer CmdIME, or since removed) "
                    + "and are not active. Everything else was kept.\n",
                stderr
            )
        }
        return result.configForCLI
    }

    private func printUsage() {
        print(
            """
            keyboardctl

            Usage:
              keyboardctl scan [--json]
              keyboardctl init [--force]
              keyboardctl slots
              keyboardctl slot add [<number|source-id>] [--name N]
              keyboardctl slot remove <slot>
              keyboardctl show
              keyboardctl switch <slot>
              keyboardctl lab [--slots a,b] [--attempts N] [--settle MS] [--rest MS] [--latin-first] [--client BUNDLE-ID] [--away BUNDLE-ID] [--json]
              keyboardctl source [--json]
              keyboardctl source <input-source-id> [<wait-ms>] [--quiet] [--json]
              keyboardctl diagnose [--json]
              keyboardctl listen
              keyboardctl bind <trigger> <slot|peek>
              keyboardctl bind <trigger> toggle <slot> <slot>
              keyboardctl remap <trigger> <output>
              keyboardctl app-rule list
              keyboardctl app-rule set <bundle-id|--frontmost> <slot|keep> [--remember]
              keyboardctl app-rule remove <bundle-id>
              keyboardctl app-rule launcher-default [english|apps|<slot>]
              keyboardctl website-rule list
              keyboardctl website-rule set <domain> <slot|keep> [--exact]
              keyboardctl website-rule remove <domain>
              keyboardctl website-rule test <url>
              keyboardctl program-rule list
              keyboardctl program-rule set <name> <slot|keep>
              keyboardctl program-rule remove <name>
              keyboardctl shell-init zsh
              keyboardctl shell-integration install | uninstall [--file <rc file>]
              keyboardctl quit
              keyboardctl path
              keyboardctl export <new-folder>
              keyboardctl import <folder>

            keyboardctl lab --json prints one JSON object a line. Its kind says what the line is, and all lines of a kind
            have the same keys (null for what there is none of). Each slot gives its attempts, then itself; the run is last.
            kind "attempt":
              slot, name, source     the slot and the input source it stands for
              attempt, tries         counted from 1; how often it was carried out, a void one being repeated
              route                  app: the running CmdIME made the switch; direct: the lab selected the source
              trigger, gesture       the trigger in the settings; the physical keys sent, such as left-option+j
              start                  the input source the attempt started from
              start_is_target        true when that is the slot's own source
              verdict, reason        pass, fail, unjudged, not_through_app or void; why it is not a pass
              matched                whether the text is right for the slot, whoever made the switch
              expected_text          the text itself when it matched, else an example of what is right
              typed_text             what the client held at the end
              reported, client, macos
            kind "slot":
              slot, name, sourceID, trigger
              verdicts, notes        one of each per attempt
              run                    the attempts as one word: . pass, x fail, ? unjudged, ~ not through the app, - void
              attempts, failures     judged attempts only, as are the next two
              longestFailureStreak, longestPassStreak, shape
            kind "run":
              client, macOS, attemptsPerSlot
              passed, judged         slots that passed, of the slots that count

            Examples (slot IDs depend on detected sources; run keyboardctl slots):
              keyboardctl init
              keyboardctl bind left-command english
              keyboardctl bind right-command chinese
              keyboardctl bind option+j japanese
              keyboardctl bind double-right-option peek    # show the current input source
              keyboardctl bind left-command toggle english chinese    # one key between two slots
              keyboardctl remap right-control escape
              keyboardctl source                          # print the current input source id
              keyboardctl source com.apple.keylayout.ABC  # select it by id, prints nothing
              keyboardctl quit
            """
        )
    }
}

let command = CLI(args: Array(CommandLine.arguments.dropFirst()))
do {
    try command.run()
    if let fault = CoreFault.first { throw fault }
} catch {
    // After a fault of the core whatever else went wrong may come from that. The fault's own words are for the app.
    let internalError = CoreFault.first.map { "CmdIME ran into an internal error (\($0.cause)). \(command.effect.sentence)" }
    fputs("error: \(internalError ?? error.localizedDescription)\n", stderr)
    exit(1)
}
