#if os(macOS)
import XCTest
@testable import KeyboardSwitcherCore

/// A Toggle while the core crashes for good: core_fault.py links a core that panics in the call that
/// CMDIME_PANIC_IN names. Selecting a source only notes it, and no key is sent.
final class ToggleFaultTests: XCTestCase {
    /// Japanese in front, Chinese used last of the two slots: which sources a tap selects.
    private func selected(whilePanickingIn call: String?) throws -> [String] {
        let sources = RememberingSources()
        let switcher = InputSourceSwitcher(config: .default, inputSources: sources, postKana: nil)
        switcher.updateConfig(try switcher.config.replacingToggleBinding(
            with: ShortcutParser.parse("left-command"), slots: .english, .chinese
        ))
        let listener = EventTapMonitor(switcher: switcher, access: FakeTaps().access, loop: TapLoop(CFRunLoopGetMain()))
        listener.post = { _ in }
        for slot in [InputRole.chinese, .japanese] {
            switcher.requestSwitch(toSlot: slot) { _ in }
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        }
        let before = sources.selectedIDs.count
        XCTAssertEqual(before, 2)

        if let call { setenv("CMDIME_PANIC_IN", call, 1) }
        for flags in [CGEventFlags.maskCommand, []] {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: 55, keyDown: true)!
            event.flags = flags
            _ = listener.handle(.flagsChanged, event)
        }
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        unsetenv("CMDIME_PANIC_IN")
        return Array(sources.selectedIDs.dropFirst(before))
    }

    private func check() throws {
        for call in [nil, "triggers.toggleTarget", "match.slotOf"] {
            let ids = try selected(whilePanickingIn: call)
            print("toggle", call ?? "-", ids)
            XCTAssertEqual(ids, call == nil ? [RememberingSources.pinyin.id] : [], call ?? "-")
        }
    }

    func testToggle() throws {
        #if DEBUG
        // The answers are the core's own. A test that keeps no record of its own stops at the first fault.
        try CoreFaults.$record.withValue(CoreFaults.Record()) { try check() }
        #else
        try check()
        #endif
    }
}
#endif
