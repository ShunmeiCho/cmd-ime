#if os(macOS)
import XCTest
@testable import KeyboardSwitcherCore

/// Every switch takes one path, whoever asks for it, and the newest wins.
final class InputSourceSwitcherTests: XCTestCase {
    private let google = InputSourceInfo(
        id: "com.google.inputmethod.Japanese.base", localizedName: "Hiragana (Google)", languages: ["ja"], isSelectCapable: true
    )

    private func switcher(_ sources: RememberingSources, japanese: InputSourceInfo = RememberingSources.kana, postKana: (() -> Void)? = nil) -> InputSourceSwitcher {
        var config = SwitcherConfig.default
        config.inputSources[InputRole.japanese.rawValue] = RoleInputSourcePreference(preferredIDs: [japanese.id], fallbackLanguage: "ja")
        return InputSourceSwitcher(config: config, inputSources: sources, postKana: postKana)
    }

    private func listener(_ switcher: InputSourceSwitcher) -> EventTapMonitor {
        EventTapMonitor(switcher: switcher, access: FakeTaps().access, loop: TapLoop(CFRunLoopGetMain()))
    }

    private func tapLeftCommand(_ listener: EventTapMonitor) {
        for flags in [CGEventFlags.maskCommand, []] {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: 55, keyDown: true)!
            event.flags = flags
            _ = listener.handle(.flagsChanged, event)
        }
    }

    private func runMainLoop(for seconds: TimeInterval = 0.05) {
        RunLoop.main.run(until: Date(timeIntervalSinceNow: seconds))
    }

    // MARK: - The Switch button (B7)

    func testTheSwitchButtonGivesWayToATriggerPressedAfterIt() {
        // Google Japanese needs a Kana key first, so its selection comes later than the next press.
        let sources = RememberingSources([RememberingSources.abc, google])
        let kana = Recorded<Bool>()
        let switcher = switcher(sources, japanese: google, postKana: { kana.values.append(true) })
        switcher.activationRecipes = [ActivationRecipe(sourceIDPrefix: google.id, strategy: .kanaThenSelect, delayMs: 300)]
        let listener = listener(switcher)
        var outcomes: [SwitchOutcome] = []

        switcher.requestSwitch(toSlot: .japanese) { outcomes.append($0) }
        XCTAssertEqual(sources.selectedIDs, [], "nothing is waited for here")
        XCTAssertTrue(switcher.isSwitchPending)
        runMainLoop(for: 0.01)
        XCTAssertEqual(kana.values, [true])
        tapLeftCommand(listener)
        runMainLoop(for: 0.5)

        XCTAssertEqual(sources.selectedIDs, [RememberingSources.abc.id])
        XCTAssertEqual(outcomes, [], "a switch another took the place of ends without a word")
    }

    func testTheSwitchButtonSaysHowItWent() {
        let sources = RememberingSources()
        let switcher = switcher(sources)
        var outcomes: [SwitchOutcome] = []
        var reported: [InputRole] = []
        var proofs = 0
        switcher.onSwitch = { role, _ in reported.append(role) }
        switcher.onTriggeredSwitch = { _, _, _ in proofs += 1 }

        switcher.requestSwitch(toSlot: .japanese) { outcomes.append($0) }
        XCTAssertFalse(switcher.isSourceSwitchPending, "it is the user's own choice, which nothing puts back")
        XCTAssertNotNil(switcher.pendingTriggerAt)
        runMainLoop()
        switcher.requestSwitch(toSlot: InputRole(rawValue: "gone")) { outcomes.append($0) }
        runMainLoop()

        XCTAssertEqual(sources.selectedIDs, [RememberingSources.kana.id])
        XCTAssertEqual(reported, [.japanese])
        XCTAssertEqual(proofs, 0, "no trigger was pressed")
        XCTAssertEqual(outcomes, [.confirmed, .failed("No input method matched this switch slot.")])
        XCTAssertFalse(switcher.isSwitchPending)
    }

    // MARK: - The Toggle

    #if DEBUG
    /// Without the core's answer there is no telling which of the two slots is meant, so neither is taken.
    func testAToggleTheCoreCannotDecideSelectsNothing() throws {
        for function in ["triggers.toggleTarget", "match.slotOf"] {
            let sources = RememberingSources()
            let switcher = switcher(sources)
            switcher.updateConfig(try switcher.config.replacingToggleBinding(
                with: ShortcutParser.parse("left-command"), slots: .english, .chinese
            ))
            let listener = listener(switcher)
            var outcomes: [SwitchOutcome] = []
            for slot in [InputRole.chinese, .japanese] {
                switcher.requestSwitch(toSlot: slot) { _ in }
                runMainLoop()
            }
            let before = [RememberingSources.pinyin.id, RememberingSources.kana.id]
            XCTAssertEqual(sources.selectedIDs, before)
            switcher.onSwitchOutcome = { outcomes.append($0) }

            whileTheCoreCrashes(on: function) {
                tapLeftCommand(listener)
                runMainLoop()
            }
            XCTAssertEqual(sources.selectedIDs, before, function)
            XCTAssertEqual(outcomes, [.failed(CoreFault(function: function, reason: "crashed").localizedDescription)], function)
            XCTAssertFalse(switcher.isSwitchPending, function)

            tapLeftCommand(listener)
            runMainLoop()
            XCTAssertEqual(sources.selectedIDs, before + [RememberingSources.pinyin.id], "\(function): the one of the two used last")
        }
    }
    #endif

    // MARK: - The list of sources (B6)

    func testANewListenerKeepsTheNewestListOfSources() throws {
        // This process still lists Kotoeri, which the user has removed since, and by now the one added as well.
        let added = InputSourceInfo(id: "added.japanese", localizedName: "Added", languages: ["ja"], isSelectCapable: true)
        let before = [RememberingSources.abc, RememberingSources.kana, RememberingSources.pinyin]
        let sources = RememberingSources(before + [added])
        let switcher = switcher(sources)
        let first = listener(switcher)
        try first.start()
        switcher.updateConfig(switcher.config, scan: InputSourceRefreshResult(
            sources: [RememberingSources.abc, RememberingSources.pinyin, added],
            listedBefore: Set(before.map(\.id)), fallbackReason: nil
        ))
        first.stop()

        let resumed = listener(switcher)
        try resumed.start()
        defer { resumed.stop() }
        let optionJ = CGEvent(keyboardEventSource: nil, virtualKey: 38, keyDown: true)!
        optionJ.flags = .maskAlternate
        XCTAssertNil(resumed.handle(.keyDown, optionJ))
        runMainLoop()

        XCTAssertEqual(sources.selectedIDs, [added.id])
    }
}
#endif
