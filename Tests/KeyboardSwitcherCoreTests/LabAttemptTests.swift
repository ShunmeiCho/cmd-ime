import XCTest
@testable import KeyboardSwitcherCore

/// Attempts of the reliability lab against a made-up Mac: no real key is sent and no source is switched. They go in
/// where keyboardctl lab does, through LabSession.
final class LabAttemptTests: XCTestCase {
    private enum Source {
        static let abc = "com.apple.keylayout.ABC"
        static let pinyin = "com.apple.inputmethod.SCIM.ITABC"
        static let japanese = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"
    }

    private final class Field {
        var text = ""
    }

    /// The focus, the keyboard, the input methods and a running CmdIME, in one.
    private final class FakeMac: LabDesktop, LabStage {
        /// The app hears a slot's trigger and selects its source. Off, it does nothing, as one whose event tap died.
        var appSwitches = true
        /// From the trigger on, the pinyin input method leaves its letters in the draft instead of a word.
        var leavesPinyinAfterTrigger = false
        private var leavesPinyin = false
        var bindings: [KeyBinding] = []
        var sourceOfSlot: [InputRole: String] = [:]

        private(set) var events: [LabKeyEvent] = []
        /// What was selected other than by the app.
        private(set) var selections: [String] = []
        var source = Source.abc
        /// Selecting changes nothing, as when the client does not follow the menu bar.
        var ignoresSelections = false
        private let field = Field()
        private let document: URL
        private var composing = ""

        init(document: URL) {
            self.document = document
        }

        private static let letters = [45: "n", 34: "i", 4: "h", 0: "a", 31: "o", 32: "u", 38: "j", 18: "1", 49: " ", 36: "\n"]

        func focus() -> LabFocus? {
            LabFocus(processID: 1, document: document, isTextArea: true, element: field)
        }
        func text(of element: AnyObject) -> String? { field.text }
        func setText(_ text: String, of element: AnyObject) -> Bool {
            field.text = text
            composing = ""
            return true
        }
        func wait(milliseconds: Int) {}

        func post(_ event: LabKeyEvent) {
            events.append(event)
            if event.kind == .modifier { leavesPinyin = leavesPinyinAfterTrigger }
            if appSwitches, let slot = slotSwitched(by: event), let id = sourceOfSlot[slot] {
                source = id
                return
            }
            guard event.kind == .key, event.isDown, event.flags == 0 else { return }
            press(event.keyCode)
        }

        private func slotSwitched(by event: LabKeyEvent) -> InputRole? {
            let before = events.dropLast().last
            return bindings.first { binding in
                let trigger = binding.trigger
                if trigger.kind == .oneShotModifier {
                    return !event.isDown && event.keyCode == trigger.keyCode && before?.keyCode == trigger.keyCode
                }
                // Option alone, on either side, is all these tests bind.
                return event.isDown && event.keyCode == trigger.keyCode && event.flags & 0x8_0000 != 0
            }?.action.role
        }

        private func press(_ keyCode: Int) {
            guard let letter = Self.letters[keyCode] else {
                composing = ""
                return
            }
            guard source != Source.abc else {
                field.text += letter
                return
            }
            let picks = source == Source.pinyin ? [" ", "1"] : [" ", "\n"]
            guard picks.contains(letter) else {
                composing += letter
                if leavesPinyin, source == Source.pinyin { field.text += letter }
                return
            }
            if leavesPinyin, source == Source.pinyin { return }
            field.text += composing.isEmpty ? "" : source == Source.pinyin ? "你好" : "あいう"
            composing = ""
        }

        func select(_ sourceID: String) {
            selections.append(sourceID)
            if !ignoresSelections { source = sourceID }
        }
        func currentSource() -> InputSourceInfo? {
            InputSourceInfo(id: source, localizedName: source, languages: [], isSelectCapable: true)
        }
        func recipes() -> [ActivationRecipe] { [] }
        func bringToFront(_ bundleID: String) -> Bool { true }
        func reactivateClient() {}
        func settle(milliseconds: Int) {}
    }

    private let draft = URL(fileURLWithPath: "/tmp/cmd-ime-lab-test/cmd-ime-lab.txt")
    private let sources = [(Source.abc, "en"), (Source.pinyin, "zh-Hans"), (Source.japanese, "ja")].map {
        InputSourceInfo(id: $0.0, localizedName: $0.0, languages: [$0.1], isSelectCapable: true)
    }

    private func mac(_ config: SwitcherConfig) -> FakeMac {
        let mac = FakeMac(document: draft)
        mac.bindings = config.bindings
        mac.sourceOfSlot = InputSourceMatcher.bestMatches(sources: sources, config: config).mapValues(\.id)
        return mac
    }

    /// One attempt at a slot.
    private func attempt(
        _ role: InputRole, on mac: FakeMac, config: SwitcherConfig = .default, _ change: (inout LabOptions) -> Void = { _ in }
    ) throws -> LabSlotResult {
        var options = LabOptions()
        options.attempts = 1
        change(&options)
        let session = LabSession(
            config: config, sources: sources, options: options, typist: try LabTypist(confirming: draft, on: mac), stage: mac
        )
        return try XCTUnwrap(try session.run(try XCTUnwrap(config.slot(role))))
    }

    private func record(
        _ role: InputRole, on mac: FakeMac, config: SwitcherConfig = .default, _ change: (inout LabOptions) -> Void = { _ in }
    ) throws -> LabRecord {
        try XCTUnwrap(try attempt(role, on: mac, config: config, change).records.first)
    }

    // MARK: - How an attempt is carried out

    func testAVoidAttemptIsRepeatedAndCountedOnce() throws {
        let mac = mac(.default)
        // The client keeps the source it had, so the plain layout the attempt starts in gives no letter.
        mac.ignoresSelections = true
        mac.source = Source.pinyin
        let record = try record(.chinese, on: mac)

        guard case .void = record.verdict else { return XCTFail("\(record.verdict)") }
        XCTAssertEqual(record.tries, 3)
    }

    func testAnAttemptIsOneLineOfJSONWithEveryKey() throws {
        let config = SwitcherConfig.default
        let slot = try XCTUnwrap(config.slot(.chinese))
        func line(_ mac: FakeMac) throws -> [String: Any] {
            let text = LabLine(try record(.chinese, on: mac), of: slot, attempt: 1, client: "TextEdit", macOS: "15").text
            XCTAssertFalse(text.contains("\n"))
            return try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any])
        }

        let passed = try line(mac(config))
        XCTAssertEqual(Set(passed.keys), [
            "slot", "name", "source", "attempt", "tries", "route", "trigger", "gesture", "start", "start_is_target",
            "verdict", "reason", "matched", "expected_text", "typed_text", "reported", "client", "macos",
        ])
        XCTAssertEqual(passed["route"] as? String, "app")
        XCTAssertEqual(passed["start_is_target"] as? Bool, false)
        XCTAssertEqual(passed["matched"] as? Bool, true)
        XCTAssertEqual(passed["typed_text"] as? String, "你好")
        XCTAssertEqual(passed["expected_text"] as? String, "你好")
        XCTAssertEqual(passed["verdict"] as? String, "pass")
        XCTAssertTrue(passed["reason"] is NSNull)

        let broken = mac(config)
        broken.appSwitches = false
        let failed = try line(broken)
        XCTAssertEqual(failed["verdict"] as? String, "fail")
        XCTAssertEqual(failed["matched"] as? Bool, false)
        XCTAssertEqual(failed["typed_text"] as? String, "nihao ")
        XCTAssertEqual(failed["expected_text"] as? String, "你好")
    }
}
