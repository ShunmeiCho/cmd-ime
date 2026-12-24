import XCTest
@testable import KeyboardSwitcherCore

final class SettingsNoticesTests: XCTestCase {
    private let reset = "Config was unreadable; backed it up to config.json.corrupt.1 and reset to defaults."

    private func reload(_ text: String?, applied: SwitcherConfig = .default) -> ConfigReloadDecision {
        ConfigReload.decide(fileData: text.map { Data($0.utf8) }, applied: applied)
    }

    private func encoded(_ config: SwitcherConfig) throws -> String {
        String(decoding: try JSONEncoder().encode(config), as: UTF8.self)
    }

    func testFindingANewInputSourceLeavesTheResetFailureStanding() {
        var notices = SettingsNotices()
        notices.configWasReset(reset)

        notices.board = .found(sourceID: "com.apple.keylayout.French", name: "French")

        XCTAssertEqual(notices.failure, reset)
    }

    func testOnlyTheUserTakesTheResetFailureDown() throws {
        var notices = SettingsNotices()
        notices.configWasReset(reset)

        notices.configReloaded(.apply(.default))
        notices.switchEnded(.confirmed)
        XCTAssertEqual(notices.failure, reset)

        notices.dismissFailure()
        XCTAssertNil(notices.failure)
    }

    func testAConfigThatNoLongerReadsIsShown() throws {
        var notices = SettingsNotices()
        notices.configReloaded(reload("{\"version\": 3, \"bind"))
        XCTAssertTrue(try XCTUnwrap(notices.failure).hasPrefix("config.json changed but could not be read"))
    }

    func testANewValidConfigEndsTheReloadFailure() throws {
        var notices = SettingsNotices()
        notices.configReloaded(reload("{"))
        XCTAssertNotNil(notices.failure)
        var edited = SwitcherConfig.default
        edited.rememberInputSourcePerApp.toggle()

        let decision = reload(try encoded(edited))
        XCTAssertEqual(decision, .apply(edited))
        notices.configReloaded(decision)

        XCTAssertNil(notices.failure)
    }

    func testPuttingTheOldConfigBackEndsTheReloadFailure() throws {
        var notices = SettingsNotices()
        notices.configReloaded(reload("{"))
        XCTAssertNotNil(notices.failure)

        let decision = reload(try encoded(.default))
        XCTAssertEqual(decision, .unchanged)
        notices.configReloaded(decision)

        XCTAssertNil(notices.failure)
    }

    func testDismissingALaterFailureShowsTheEarlierOneAgain() {
        var notices = SettingsNotices()
        notices.configWasReset(reset)
        notices.switchEnded(.failed("No input method matched this switch slot."))
        XCTAssertEqual(notices.failure, "No input method matched this switch slot.")

        notices.dismissFailure()
        XCTAssertEqual(notices.failure, reset)
    }

    func testAFailureLeavesTheRemovedSlotNoticeAndItsUndo() {
        var notices = SettingsNotices()
        notices.board = .removed(slotName: "Japanese")

        notices.switchEnded(.failed("No input method matched this switch slot."))
        notices.dismissFailure()

        XCTAssertEqual(notices.board, .removed(slotName: "Japanese"))
    }
}
