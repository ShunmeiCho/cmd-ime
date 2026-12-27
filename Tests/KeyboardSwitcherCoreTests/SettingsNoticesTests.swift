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

        XCTAssertEqual(notices.failure(.configReset), reset)
    }

    func testOnlyTheUserTakesTheResetFailureDown() throws {
        var notices = SettingsNotices()
        notices.configWasReset(reset)

        notices.configReloaded(.apply(.default))
        notices.switchEnded(.confirmed)
        XCTAssertEqual(notices.failure(.configReset), reset)

        notices.dismissFailure(.configReset)
        XCTAssertEqual(notices.failures, [])
    }

    func testAConfigThatNoLongerReadsIsShown() throws {
        var notices = SettingsNotices()
        notices.configReloaded(reload("{\"version\": 3, \"bind"))
        XCTAssertTrue(try XCTUnwrap(notices.failure(.configReload)).hasPrefix("config.json changed but could not be read"))
    }

    func testANewValidConfigEndsTheReloadFailure() throws {
        var notices = SettingsNotices()
        notices.configReloaded(reload("{"))
        XCTAssertNotNil(notices.failure(.configReload))
        var edited = SwitcherConfig.default
        edited.rememberInputSourcePerApp.toggle()

        let decision = reload(try encoded(edited))
        XCTAssertEqual(decision, .apply(edited))
        notices.configReloaded(decision)

        XCTAssertNil(notices.failure(.configReload))
    }

    func testPuttingTheOldConfigBackEndsTheReloadFailure() throws {
        var notices = SettingsNotices()
        notices.configReloaded(reload("{"))
        XCTAssertNotNil(notices.failure(.configReload))

        let decision = reload(try encoded(.default))
        XCTAssertEqual(decision, .unchanged)
        notices.configReloaded(decision)

        XCTAssertNil(notices.failure(.configReload))
    }

    func testALaterFailureHidesNoneThatStillStands() {
        let noMatch = "No input method matched this switch slot."
        var notices = SettingsNotices()
        notices.configWasReset(reset)
        notices.configReloaded(reload("{"))
        notices.switchEnded(.failed("an earlier switch"))
        notices.switchEnded(.failed(noMatch))
        XCTAssertEqual(notices.failures.map(\.kind), [.configReset, .configReload, .switching])
        XCTAssertEqual(notices.failure(.configReset), reset)
        XCTAssertEqual(notices.failure(.switching), noMatch)

        notices.dismissFailure(.configReload)
        XCTAssertEqual(notices.failures.map(\.text), [reset, noMatch])
    }

    func testAListThatIsRightAgainEndsWhatWasSaidOfItAndNothingElse() {
        var notices = SettingsNotices()
        notices.switchEnded(.failed("an earlier switch"))
        notices.sourcesScanned("Input source refresh failed")
        notices.switchEnded(.confirmed)
        XCTAssertEqual(notices.failure(.sourceScan), "Input source refresh failed")

        notices.switchEnded(.failed("a later switch"))
        notices.sourcesScanned(nil)
        XCTAssertEqual(notices.failures.map(\.text), ["a later switch"])
    }

    func testAFailureLeavesTheRemovedSlotNoticeAndItsUndo() {
        var notices = SettingsNotices()
        notices.board = .removed(slotName: "Japanese")

        notices.switchEnded(.failed("No input method matched this switch slot."))
        notices.dismissFailure(.switching)

        XCTAssertEqual(notices.board, .removed(slotName: "Japanese"))
    }
}
