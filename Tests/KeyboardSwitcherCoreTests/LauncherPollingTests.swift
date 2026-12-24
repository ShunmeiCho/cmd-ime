import XCTest
@testable import KeyboardSwitcherCore

final class LauncherPollingTests: XCTestCase {
    private typealias Screen = LauncherPolling.Screen
    private let slots: Set<InputRole> = [.english, .chinese]

    private var launcherOnly: AppActivationSettings { AppActivationSettings(slotIDs: slots, launcherSlot: .english) }

    func testPollingComesBackWithTheScreen() {
        let screens = [Screen(), Screen(isLocked: true), Screen(), Screen(isDisplayAsleep: true), Screen()]
        XCTAssertEqual(
            screens.map { LauncherPolling.isNeeded(settings: launcherOnly, screen: $0) },
            [true, false, true, false, true]
        )
        XCTAssertNil(LauncherPolling.recheckDelay(settings: launcherOnly, screen: Screen()))
    }

    func testASleepingDisplayStopsPolling() {
        XCTAssertFalse(LauncherPolling.isNeeded(settings: launcherOnly, screen: Screen(isDisplayAsleep: true)))
    }

    func testALockedScreenStopsPolling() {
        XCTAssertFalse(LauncherPolling.isNeeded(settings: launcherOnly, screen: Screen(isLocked: true)))
    }

    /// Without this look, one lost unlock notice would leave launchers unnoticed until a relaunch.
    func testAPauseLooksAtTheScreenAgainOnItsOwn() throws {
        for screen in [Screen(isDisplayAsleep: true), Screen(isLocked: true)] {
            let delay = try XCTUnwrap(LauncherPolling.recheckDelay(settings: launcherOnly, screen: screen))
            XCTAssertLessThanOrEqual(delay, 15)
        }
    }

    func testNoSettingAboutAppsStopsPollingForGood() {
        let passwordOnly = AppActivationSettings(restoresAfterPasswordField: true, slotIDs: slots)
        XCTAssertTrue(passwordOnly.isAnythingOn)
        XCTAssertFalse(LauncherPolling.isNeeded(settings: passwordOnly, screen: Screen()))
        XCTAssertNil(LauncherPolling.recheckDelay(settings: passwordOnly, screen: Screen(isLocked: true)))
    }

    func testEverySettingAPanelCanSetOffKeepsPolling() {
        let settings = [
            AppActivationSettings(remembersPerApp: true, slotIDs: slots),
            AppActivationSettings(rules: [AppRule(appID: "com.apple.Notes", target: .slot(.chinese))], slotIDs: slots),
            AppActivationSettings(defaultSlot: .chinese, slotIDs: slots),
            AppActivationSettings(slotIDs: slots, websiteRules: [WebsiteRule(domain: "example.jp", target: .slot(.english))]),
            launcherOnly,
        ]
        for setting in settings { XCTAssertTrue(LauncherPolling.isNeeded(settings: setting, screen: Screen())) }
    }
}
