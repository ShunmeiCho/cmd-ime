#if os(macOS) || CMDIME_COUNT_ONLY
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

#if CORE_IN_RUST
/// What the app hands new settings to.
private typealias Taker = InputSourceSwitcher
#else
private typealias Taker = EventTapMonitor
#endif

/// How long the rules take for one thing the user does: the calls the app makes for it, in its order, with nothing
/// drawn, no key sent and no source selected. Copied into the tests of the tree to measure; the same file compiles
/// before and after the rules moved to Rust. What each step stands for is named beside it.
final class ActionCostTests: XCTestCase {
    private static let abc = "com.apple.keylayout.ABC"
    private static let pinyin = "com.apple.inputmethod.SCIM.ITABC"
    private static let kana = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"
    private let sources = [
        InputSourceInfo(id: abc, localizedName: "ABC", languages: ["en"], isSelectCapable: true),
        InputSourceInfo(id: pinyin, localizedName: "Pinyin - Simplified", languages: ["zh-Hans"], isSelectCapable: true),
        InputSourceInfo(id: kana, localizedName: "Hiragana", languages: ["ja"], isSelectCapable: true),
    ]
    private let context = IndicatorRenderContext(isDarkAppearance: false, accentHex: "#0A84FF")
    private let modifiers = ["left-command", "right-command", "left-option", "right-option", "left-control", "right-control", "left-shift", "right-shift"]

    #if os(macOS)
    private final class Sources: InputSourceService, @unchecked Sendable {
        let list: [InputSourceInfo]
        init(_ list: [InputSourceInfo]) { self.list = list }
        func listInputSources() throws -> [InputSourceInfo] { list }
        func currentInputSource() throws -> InputSourceInfo? { list.first }
        func selectInputSource(id: String) throws {}
    }
    #endif

    /// One slot for each source, app memory and the bubble on, and so many rules of each kind.
    private func settings(rules: Int) -> SwitcherConfig {
        var config = SwitcherConfig.detected(from: sources)
        config.hasCompletedSetup = true
        config.rememberInputSourcePerApp = true
        config.appRules = (0 ..< rules).map { AppRule(appID: "com.example.app\($0)", target: .slot(config.slots[$0 % 3].id)) }
        config.websiteRules = (0 ..< rules).map { WebsiteRule(domain: "site\($0).example", target: .slot(config.slots[$0 % 3].id)) }
        return config
    }

    // MARK: - What the app does

    private func slot(of id: String, _ config: SwitcherConfig) -> InputRole? {
        InputSourceMatcher.slotID(forSelectedSourceID: id, sources: sources, config: config)
    }

    /// AppMemoryController.appDidActivate, and what follows when the app has a rule for another source.
    private func appSwitch(_ tracker: inout AppMemoryTracker, to app: String, from source: String, _ config: SwitcherConfig) {
        guard LauncherCatalog.countsAsApp(bundleID: app, isRegularApp: true) else { return }
        let restore = tracker.appActivated(app, currentSourceID: source, context: AppMemoryContext(), slotOfSource: { self.slot(of: $0, config) })
        guard case let .selectSlot(role) = restore else { return }
        guard let target = InputSourceMatcher.bestMatch(for: role, sources: sources, config: config) else { return }
        _ = SwitchActivationPolicy.strategy(for: target)
        // InputSourceSwitcher.onSwitch, then the notification that the source changed.
        let pending = AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true)
        if !pending.isTriggerPending { tracker.switchConfirmed(sourceID: target.id, context: pending) }
        bubble(for: role, target, config)
        _ = slot(of: target.id, config)
        tracker.sourceChanged(to: target.id, context: AppMemoryContext(), at: 2)
    }

    private func bubble(for role: InputRole, _ source: InputSourceInfo, _ config: SwitcherConfig) {
        XCTAssertNotNil(IndicatorBubbleResolver.model(config: config, themes: BuiltInIndicatorThemes.all, sources: sources, slotID: role,
                                                      previousSlotID: config.slots[0].id, source: source, context: context))
    }

    /// EventTapMonitor.onTriggerPress, InputSourceSwitcher.beginSwitch, then onSwitch and the notification.
    private func triggerPress(_ tracker: inout AppMemoryTracker, _ launchers: inout LauncherPresence, to role: InputRole, _ config: SwitcherConfig) {
        _ = launchers.record(.other)
        guard let target = sources.first(where: { $0.id == config.preference(for: role).preferredIDs.first }) else { return XCTFail("no source") }
        _ = SwitchActivationPolicy.strategy(for: target)
        let pending = AppMemoryContext(isOwnSwitchPending: true)
        if pending.isTriggerPending {
            let regular = LauncherCatalog.countsAsApp(bundleID: "com.example.app1", isRegularApp: true)
            tracker.triggerConfirmed(sourceID: target.id, actualFrontmostAppID: "com.example.app1", isRegularApp: regular, context: pending, at: 1)
        }
        bubble(for: role, target, config)
        _ = slot(of: target.id, config)
        tracker.sourceChanged(to: target.id, context: AppMemoryContext(), at: 2)
    }

    /// AppModel.commitRecordedTrigger: the check, the change, AppModel.commit and the read back of the file it wrote.
    private func changeTrigger(_ config: inout SwitcherConfig, _ store: ConfigStore, _ taker: Taker, _ tracker: inout AppMemoryTracker, edits: inout Int) throws {
        edits += 1
        let role = config.slots[2].id
        // Two keys no slot is given on its own.
        let trigger = try ShortcutParser.parse(edits % 2 == 0 ? "right-shift" : "left-control")
        if trigger.isReservedMacInputSourceShortcut { return XCTFail("reserved") }
        _ = try config.replacingSwitchBinding(for: role, category: .single, with: trigger)
        let next = try config.replacingSwitchBinding(for: role, category: .single, with: trigger)
        guard next != config else { return XCTFail("no change to save") }
        try store.save(next)
        config = next
        _ = InputSourceMatcher.selectableSources(from: sources).filter { next.sourceUsage(of: $0, among: sources) == .available }
        taker.updateConfig(next)
        _ = slot(of: Self.abc, next)
        let settings = AppActivationSettings(config: next)
        if settings.isAnythingOn { _ = tracker.update(settings: settings) }
        for slot in next.slots { _ = self.trigger(for: slot.id, next) }
        guard case .unchanged = ConfigReload.decide(fileData: try Data(contentsOf: store.url), applied: next) else { return XCTFail("read back as another") }
    }

    private func trigger(for role: InputRole, _ config: SwitcherConfig) -> KeyTrigger? {
        config.slotTriggers.first { $0.slot == role }?.trigger
    }

    /// SetupGuideCard: worked out twice for one drawing, also after the guide is done.
    private func guideStep(_ config: SwitcherConfig) {
        _ = SetupGuideState(SetupGuideInput(config: config, sources: sources, accessibilityGranted: true, inputMonitoringGranted: true,
                                            listenerRunning: true, hasConfirmedSlots: true)).currentStep
    }

    /// The Slots page drawn once: SlotBoardSection and what it holds, then the keys along its foot.
    private func slotsPage(_ config: SwitcherConfig) {
        guideStep(config)
        guideStep(config)
        // SourceListColumn
        _ = InputSourceMatcher.selectableSources(from: sources).isEmpty
        for source in InputSourceMatcher.selectableSources(from: sources) {
            _ = InputSourceMatcher.selectableSources(from: sources).first?.id
            _ = config.sourceUsage(of: source, among: sources)
        }
        _ = config.unassignedSources(from: sources)
        // AddSlotMenu
        _ = config.unassignedSources(from: sources)
        for slot in config.slots { card(slot, config) }
        // SlotToggleRow
        for _ in 0 ..< 7 { _ = config.toggleBinding }
        // ContentView's keys: the chords, then the Toggle and the bindings of each modifier.
        _ = config.chordTriggers
        _ = config.toggleBinding
        for key in modifiers {
            _ = config.slotTriggers.filter { $0.trigger.kind == .oneShotModifier && $0.trigger.keyName == key }
            _ = config.toggleBinding
        }
    }

    private func card(_ slot: SwitchSlot, _ config: SwitcherConfig) {
        let source = InputSourceMatcher.bestMatch(for: slot.id, sources: sources, config: config)
        _ = config.sourceStatus(for: slot.id, sources: sources)
        _ = trigger(for: slot.id, config)?.displayName
        _ = trigger(for: slot.id, config) != nil
        if let own = trigger(for: slot.id, config) { _ = config.oneShotModifierConflict(for: own, excluding: slot.id) }
        // The badge, the menu of sources, the notice of how it matched.
        _ = source?.primaryLanguage
        _ = InputSourceMatcher.selectableSources(from: sources)
        _ = SlotMatchExplanation.resolve(for: slot.id, sources: sources, config: config)
        if let matched = InputSourceMatcher.bestMatch(for: slot.id, sources: sources, config: config) { _ = config.sourceUsage(of: matched, among: sources) }
        // Two menus of modifiers and the recorder.
        for category in [SlotTriggerCategory.single, .double] {
            for _ in 0 ..< 4 { _ = config.binding(for: slot.id, category: category)?.trigger }
        }
        for _ in 0 ..< 5 { _ = config.binding(for: slot.id, category: .shortcut)?.trigger }
    }

    /// The settings window coming up: drawn twice, the drafts of the triggers, and AppModel.refreshSources.
    private func openSettings(_ config: SwitcherConfig, _ taker: Taker) {
        slotsPage(config)
        for slot in config.slots { _ = trigger(for: slot.id, config) }
        guideStep(config)
        let found = InputSourceMatcher.uniqueByID(sources)
        _ = InputSourceMatcher.newSelectableSources(previous: sources, current: found)
        _ = InputSourceMatcher.selectableSources(from: found).filter { config.sourceUsage(of: $0, among: found) == .available }
        #if CORE_IN_RUST && !CMDIME_COUNT_ONLY
        taker.updateConfig(config, scan: InputSourceRefreshResult(sources: found, listedBefore: Set(found.map(\.id)), fallbackReason: nil))
        #else
        taker.updateConfig(config, sources: found)
        #endif
        _ = slot(of: Self.abc, config)
        slotsPage(config)
    }

    // MARK: - The clock

    private func report(_ name: String, rules: Int, times count: Int = 100, _ body: (Int) throws -> Void) rethrows {
        for turn in 0 ..< 10 { try body(turn) }
        #if CMDIME_COUNT_ONLY
        CoreCount.start()
        try body(10)
        print("action-count rules=\(rules) \(name) \(CoreCount.line())")
        #endif
        var times: [Double] = []
        for turn in 0 ..< count {
            let start = DispatchTime.now().uptimeNanoseconds
            try body(turn)
            times.append(Double(DispatchTime.now().uptimeNanoseconds - start) / 1e6)
        }
        times.sort()
        print(String(format: "action-cost rules=%d ", rules) + name
            + String(format: " p50_ms=%.3f p95_ms=%.3f max_ms=%.3f", times[count / 2], times[count * 95 / 100], times[count - 1]))
    }

    func testActionCost() throws {
        for rules in [5, 100] {
            let config = settings(rules: rules)
            XCTAssertEqual(config.slots.count, 3)
            let japanese = config.slots[2].id
            func tracker() -> AppMemoryTracker {
                AppMemoryTracker(ownAppID: "com.example.own", frontmostAppID: "com.example.app0", settings: AppActivationSettings(config: config))
            }
            let ids = Dictionary(uniqueKeysWithValues: config.slots.map { ($0.id, InputSourceMatcher.bestMatch(for: $0.id, sources: sources, config: config)?.id) })
            var memory = tracker()
            report("app-switch", rules: rules) { turn in
                // The source its rule asks for is the one in use: nothing to switch.
                let next = turn % 3
                appSwitch(&memory, to: "com.example.app\(next)", from: ids[config.slots[next].id]!!, config)
            }
            memory = tracker()
            report("app-switch-and-source", rules: rules) { turn in
                let next = turn % 3
                appSwitch(&memory, to: "com.example.app\(next)", from: ids[config.slots[(next + 2) % 3].id]!!, config)
            }
            memory = tracker()
            var launchers = LauncherPresence()
            report("trigger-press", rules: rules) { turn in
                triggerPress(&memory, &launchers, to: config.slots[turn % 2 == 0 ? 1 : 2].id, config)
            }

            let folder = FileManager.default.temporaryDirectory.appendingPathComponent("cmdime-action-\(UUID().uuidString)", isDirectory: true)
            defer { try? FileManager.default.removeItem(at: folder) }
            let store = ConfigStore(url: folder.appendingPathComponent("config.json"))
            _ = try store.loadOrDefault()
            try store.save(config)
            // The listener is never started: it has no tap and only takes the bindings, as the app's does.
            #if CMDIME_COUNT_ONLY
            let taker = InputSourceSwitcher(config, sources)
            #elseif CORE_IN_RUST
            let taker = InputSourceSwitcher(config: config, inputSources: Sources(sources), postKana: nil)
            let monitor = EventTapMonitor(switcher: taker)
            defer { withExtendedLifetime(monitor) {} }
            #else
            let taker = EventTapMonitor(config: config, inputSources: Sources(sources))
            #endif
            var edited = config
            var edits = 0
            memory = tracker()
            try report("change-trigger", rules: rules) { _ in
                try changeTrigger(&edited, store, taker, &memory, edits: &edits)
            }
            report("slots-page-drawn", rules: rules) { _ in slotsPage(config) }
            report("settings-opened", rules: rules) { _ in openSettings(config, taker) }
            XCTAssertNotNil(config.slot(japanese))
        }
    }
}
#endif
