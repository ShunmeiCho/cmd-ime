import XCTest
@testable import KeyboardSwitcherCore

/// What the app under a launcher panel gets back when the panel closes.
final class LauncherPanelReturnTests: XCTestCase {
    private let raycast = "com.raycast.macos"
    private let spotlight = "com.apple.campo"
    private let wechat = "com.tencent.xinWeChat"
    private let notes = "com.apple.Notes"
    private let chrome = "com.google.Chrome"
    private let chromePID: Int32 = 802
    private let abc = "com.apple.keylayout.ABC"
    private let pinyin = "com.apple.inputmethod.SCIM.ITABC"
    private let kana = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"
    private let quiet = AppMemoryContext()

    private func slotOf(_ sourceID: String) -> InputRole? {
        [abc: InputRole.english, pinyin: .chinese, kana: .japanese][sourceID]
    }

    private func tracker(
        front: String? = nil, browserPID: Int32? = nil, settings: AppActivationSettings = AppActivationSettings(config: .default)
    ) -> AppMemoryTracker {
        AppMemoryTracker(
            ownAppID: "com.shunmei.cmd-ime", frontmostAppID: front ?? wechat, frontBrowserPID: browserPID, settings: settings
        )
    }

    private func settings(_ rules: [AppRule]) -> AppActivationSettings {
        AppActivationSettings(rules: rules, slotIDs: [.english, .chinese, .japanese], launcherSlot: .english)
    }

    /// A panel opens over the app in front and CmdIME's switch to the launcher's slot lands.
    private func openPanel(_ tracker: inout AppMemoryTracker, from source: String) {
        XCTAssertEqual(
            tracker.appActivated(raycast, currentSourceID: source, context: quiet, panelChangedAfter: 1, slotOfSource: slotOf),
            source == abc ? .none : .selectSlot(.english)
        )
        tracker.switchConfirmed(sourceID: abc, context: AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true))
    }

    private func close(
        _ tracker: inout AppMemoryTracker, to app: String, from source: String, context: AppMemoryContext? = nil,
        browserPID: Int32? = nil, lastSeenOpenAt: TimeInterval? = nil
    ) -> AppMemoryTracker.Restore {
        tracker.appActivated(
            app, currentSourceID: source, context: context ?? quiet, browserPID: browserPID,
            panelChangedAfter: lastSeenOpenAt, slotOfSource: slotOf
        )
    }

    private func trigger(pressedAt time: TimeInterval) -> AppMemoryContext {
        AppMemoryContext(isOwnSwitchPending: true, triggerPressedAt: time)
    }

    func testClosingThePanelGivesTheAppBackTheSourceItHad() {
        var tracker = tracker()
        openPanel(&tracker, from: pinyin)

        XCTAssertEqual(close(&tracker, to: wechat, from: abc), .select(sourceID: pinyin))
    }

    func testATriggerPressedInThePanelStaysInThePanel() {
        var tracker = tracker()
        openPanel(&tracker, from: pinyin)
        tracker.triggerConfirmed(
            sourceID: kana, actualFrontmostAppID: raycast, context: AppMemoryContext(isOwnSwitchPending: true)
        )

        XCTAssertEqual(close(&tracker, to: wechat, from: kana), .select(sourceID: pinyin))
    }

    /// The panel was so new that the trigger was confirmed while the app underneath still counted
    /// as the one in front.
    func testATriggerThatOutrunsThePanelsNoticeStaysInThePanel() {
        var tracker = tracker()
        tracker.sourceChanged(to: pinyin, context: quiet)
        tracker.triggerConfirmed(sourceID: kana, actualFrontmostAppID: wechat, context: trigger(pressedAt: 10))

        XCTAssertEqual(
            tracker.appActivated(raycast, currentSourceID: kana, context: quiet, panelChangedAfter: 9.9, slotOfSource: slotOf),
            .none, "the launcher's own slot does not undo the choice made in it"
        )
        XCTAssertEqual(close(&tracker, to: wechat, from: kana), .select(sourceID: pinyin))
    }

    func testATriggerThatOutrunsThePanelsNoticeIsNotRememberedForTheAppUnderneath() {
        var tracker = tracker(settings: AppActivationSettings(
            remembersPerApp: true, slotIDs: [.english, .chinese, .japanese], launcherSlot: .english
        ))
        tracker.sourceChanged(to: pinyin, context: quiet)
        tracker.triggerConfirmed(sourceID: kana, actualFrontmostAppID: wechat, context: trigger(pressedAt: 10))
        _ = tracker.appActivated(raycast, currentSourceID: kana, context: quiet, panelChangedAfter: 9.9, slotOfSource: slotOf)

        XCTAssertEqual(tracker.rememberedSourceID(for: wechat), pinyin)
        XCTAssertEqual(close(&tracker, to: wechat, from: kana), .select(sourceID: pinyin))
    }

    func testATriggerStillOnItsWayWhenThePanelIsNoticedStaysInThePanel() {
        var tracker = tracker()
        tracker.sourceChanged(to: pinyin, context: quiet)

        XCTAssertEqual(
            tracker.appActivated(
                raycast, currentSourceID: pinyin, context: trigger(pressedAt: 10), panelChangedAfter: 9.9, slotOfSource: slotOf
            ),
            .none
        )
        tracker.triggerConfirmed(sourceID: kana, actualFrontmostAppID: raycast, context: trigger(pressedAt: 10))

        XCTAssertEqual(close(&tracker, to: wechat, from: kana, lastSeenOpenAt: 11), .select(sourceID: pinyin))
    }

    func testATriggerPressedBeforeThePanelOpenedIsTheChoiceForTheAppUnderneath() {
        var tracker = tracker()
        tracker.sourceChanged(to: pinyin, context: quiet)
        tracker.triggerConfirmed(sourceID: kana, actualFrontmostAppID: wechat, context: trigger(pressedAt: 9.8))

        XCTAssertEqual(
            tracker.appActivated(raycast, currentSourceID: kana, context: quiet, panelChangedAfter: 9.9, slotOfSource: slotOf),
            .selectSlot(.english)
        )
        tracker.switchConfirmed(sourceID: abc, context: AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true))

        XCTAssertEqual(close(&tracker, to: wechat, from: abc), .select(sourceID: kana))
    }

    /// The panel is noticed gone a moment late too: a trigger pressed since is not undone.
    func testATriggerPressedRightAfterThePanelClosedStands() {
        for (pressedAt, expected) in [(20.0, AppMemoryTracker.Restore.none), (19.8, .select(sourceID: pinyin))] {
            var tracker = tracker()
            openPanel(&tracker, from: pinyin)
            tracker.triggerConfirmed(sourceID: kana, actualFrontmostAppID: raycast, context: trigger(pressedAt: pressedAt))

            XCTAssertEqual(close(&tracker, to: wechat, from: kana, lastSeenOpenAt: 19.9), expected, "pressed at \(pressedAt)")
        }
    }

    /// Looks as the app makes them: every 0.1 s, and once more right after a trigger is pressed.
    private func changedAfter(_ looks: [(TimeInterval, LauncherPresence.Read)]) -> TimeInterval? {
        var presence = LauncherPresence()
        for (time, found) in looks { _ = presence.record(found, at: time) }
        return presence.changedAfter
    }

    func testATriggerPressedInThePanelJustBeforeItClosesStaysInThePanel() {
        var tracker = tracker()
        openPanel(&tracker, from: pinyin)
        tracker.triggerConfirmed(sourceID: kana, actualFrontmostAppID: raycast, context: trigger(pressedAt: 10.02))
        let seen = changedAfter([(10, .launcher(29)), (10.021, .launcher(29)), (10.1, .other)])

        XCTAssertEqual(close(&tracker, to: wechat, from: kana, lastSeenOpenAt: seen), .select(sourceID: pinyin))
    }

    func testATriggerPressedJustBeforeThePanelOpensIsForTheAppUnderneath() {
        var tracker = tracker()
        tracker.sourceChanged(to: pinyin, context: quiet)
        tracker.triggerConfirmed(sourceID: kana, actualFrontmostAppID: wechat, context: trigger(pressedAt: 20.015))
        let seen = changedAfter([(20, .other), (20.016, .other), (20.1, .launcher(29))])

        XCTAssertEqual(
            tracker.appActivated(raycast, currentSourceID: kana, context: quiet, panelChangedAfter: seen, slotOfSource: slotOf),
            .selectSlot(.english)
        )
        tracker.switchConfirmed(sourceID: abc, context: AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true))
        XCTAssertEqual(close(&tracker, to: wechat, from: abc), .select(sourceID: kana))
    }

    /// The panel closes before the switch asked for in it has landed.
    func testATriggerStillOnItsWayWhenThePanelClosesIsRetired() {
        let inFlight = trigger(pressedAt: 10.02)
        let seen = 10.021

        var changed = tracker()
        openPanel(&changed, from: pinyin)
        XCTAssertEqual(
            close(&changed, to: wechat, from: abc, context: inFlight, lastSeenOpenAt: seen), .select(sourceID: pinyin)
        )

        var unchanged = tracker()
        openPanel(&unchanged, from: abc)
        XCTAssertEqual(
            close(&unchanged, to: wechat, from: abc, context: inFlight, lastSeenOpenAt: seen), .putBack(sourceID: abc),
            "the source is right already, but the trigger must not land"
        )

        var ruled = tracker(settings: settings([AppRule(appID: wechat, target: .slot(.japanese))]))
        openPanel(&ruled, from: pinyin)
        XCTAssertEqual(
            close(&ruled, to: wechat, from: abc, context: inFlight, lastSeenOpenAt: seen), .selectSlot(.japanese)
        )
    }

    func testATriggerStillOnItsWayWhenThePanelClosesIsRetiredBeforeThePageIsRead() {
        let settings = AppActivationSettings(
            slotIDs: [.english, .chinese, .japanese], websiteRules: [WebsiteRule(domain: "example.jp", target: .slot(.english))],
            launcherSlot: .english
        )
        var tracker = tracker(front: chrome, browserPID: chromePID, settings: settings)
        openPanel(&tracker, from: pinyin)

        XCTAssertEqual(
            close(&tracker, to: chrome, from: abc, context: trigger(pressedAt: 10.02), browserPID: chromePID, lastSeenOpenAt: 10.021),
            .putBack(sourceID: abc)
        )
        let reading = WebsiteReading(
            pid: chromePID, generation: tracker.activationGeneration, sequence: 1, context: .noRule
        )
        let retiring = AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true)
        XCTAssertEqual(
            tracker.websiteRead(reading, currentSourceID: abc, context: retiring, slotOfSource: slotOf), .select(sourceID: pinyin)
        )
    }

    func testATriggerStillOnItsWayRunsOnWhereNothingMaySwitch() {
        var kept = tracker(settings: settings([AppRule(appID: wechat, target: .keepAsIs)]))
        openPanel(&kept, from: pinyin)
        XCTAssertEqual(close(&kept, to: wechat, from: abc, context: trigger(pressedAt: 10.02), lastSeenOpenAt: 10.021), .none)

        var secure = tracker()
        openPanel(&secure, from: pinyin)
        let password = AppMemoryContext(isOwnSwitchPending: true, isSecureInputInFrontmostApp: true, triggerPressedAt: 10.02)
        XCTAssertEqual(close(&secure, to: wechat, from: abc, context: password, lastSeenOpenAt: 10.021), .none)
    }

    /// A tap that waited to see whether a second one came is confirmed only after the panel opened.
    func testATapMadeBeforeThePanelOpenedIsForTheAppUnderneath() {
        for (pressedAt, expected) in [(9.9, AppMemoryTracker.Restore.none), (10.5, .select(sourceID: pinyin))] {
            var tracker = tracker()
            XCTAssertEqual(
                tracker.appActivated(raycast, currentSourceID: pinyin, context: quiet, panelChangedAfter: 10, slotOfSource: slotOf),
                .selectSlot(.english)
            )
            tracker.triggerConfirmed(sourceID: kana, actualFrontmostAppID: raycast, context: trigger(pressedAt: pressedAt))

            XCTAssertEqual(
                close(&tracker, to: wechat, from: kana, lastSeenOpenAt: 11), expected, "pressed at \(pressedAt)"
            )
        }
    }

    func testATriggerPressedRightAfterThePanelClosedStandsOnAPageWithARule() {
        let settings = AppActivationSettings(
            slotIDs: [.english, .chinese, .japanese], websiteRules: [WebsiteRule(domain: "example.jp", target: .slot(.english))],
            launcherSlot: .english
        )
        var tracker = tracker(front: chrome, browserPID: chromePID, settings: settings)
        openPanel(&tracker, from: pinyin)
        tracker.triggerConfirmed(sourceID: kana, actualFrontmostAppID: raycast, context: trigger(pressedAt: 20))

        XCTAssertEqual(close(&tracker, to: chrome, from: kana, browserPID: chromePID, lastSeenOpenAt: 19.9), .none)
        let reading = WebsiteReading(
            pid: chromePID, generation: tracker.activationGeneration, sequence: 1, context: .rule("example.jp")
        )
        XCTAssertEqual(
            tracker.websiteRead(reading, currentSourceID: kana, context: quiet, slotOfSource: slotOf), .none
        )
    }

    func testAPanelThatChangedNothingCausesNoSwitch() {
        var tracker = tracker()
        openPanel(&tracker, from: abc)

        XCTAssertEqual(close(&tracker, to: wechat, from: abc), .none)
    }

    func testAPasswordFieldUnderThePanelIsLeftAlone() {
        var tracker = tracker()
        openPanel(&tracker, from: pinyin)

        let secure = AppMemoryContext(isSecureInputInFrontmostApp: true)
        XCTAssertEqual(close(&tracker, to: wechat, from: abc, context: secure), .none)
    }

    func testAKeepAsIsAppUnderThePanelIsLeftAlone() {
        var tracker = tracker(settings: settings([AppRule(appID: wechat, target: .keepAsIs)]))
        openPanel(&tracker, from: pinyin)

        XCTAssertEqual(close(&tracker, to: wechat, from: abc), .none)
    }

    func testAnAppWithATargetOfItsOwnStillGetsThatTarget() {
        var ruled = tracker(settings: settings([AppRule(appID: wechat, target: .slot(.japanese))]))
        openPanel(&ruled, from: pinyin)
        XCTAssertEqual(close(&ruled, to: wechat, from: abc), .selectSlot(.japanese))

        var defaulted = tracker(settings: AppActivationSettings(
            defaultSlot: .japanese, slotIDs: [.english, .chinese, .japanese], launcherSlot: .english
        ))
        openPanel(&defaulted, from: pinyin)
        XCTAssertEqual(close(&defaulted, to: wechat, from: abc), .selectSlot(.japanese))
    }

    func testAnotherAppOpenedFromThePanelDoesNotGetTheSource() {
        var tracker = tracker()
        openPanel(&tracker, from: pinyin)

        XCTAssertEqual(close(&tracker, to: notes, from: abc), .none)
        XCTAssertEqual(close(&tracker, to: wechat, from: abc), .none, "coming back later is not the panel closing")
    }

    func testOneLauncherOverAnotherStillCoversTheSameApp() {
        var tracker = tracker()
        openPanel(&tracker, from: pinyin)
        _ = tracker.appActivated(spotlight, currentSourceID: abc, context: quiet, slotOfSource: slotOf)

        XCTAssertEqual(close(&tracker, to: wechat, from: abc), .select(sourceID: pinyin))
    }

    func testABrowserPageWithoutARuleGetsTheSourceBackOnceItIsRead() {
        let settings = AppActivationSettings(
            slotIDs: [.english, .chinese], websiteRules: [WebsiteRule(domain: "example.jp", target: .slot(.english))],
            launcherSlot: .english
        )
        var tracker = tracker(front: chrome, browserPID: chromePID, settings: settings)
        openPanel(&tracker, from: pinyin)

        XCTAssertEqual(close(&tracker, to: chrome, from: abc, browserPID: chromePID), .none, "the page decides first")
        let reading = WebsiteReading(
            pid: chromePID, generation: tracker.activationGeneration, sequence: 1, context: .noRule
        )
        XCTAssertEqual(
            tracker.websiteRead(reading, currentSourceID: abc, context: quiet, slotOfSource: slotOf), .select(sourceID: pinyin)
        )
    }

    // MARK: - Whether apps are followed at all

    func testALauncherSlotAloneIsEnoughToFollowApps() {
        XCTAssertTrue(AppActivationSettings(slotIDs: [.english], launcherSlot: .english).isAnythingOn)
    }

    func testWithoutAUsableLauncherSlotNothingIsFollowed() {
        XCTAssertFalse(AppActivationSettings(slotIDs: [.english], launcherSlot: nil).isAnythingOn)
        XCTAssertFalse(AppActivationSettings(slotIDs: [.chinese], launcherSlot: .english).isAnythingOn, "a deleted slot")
    }
}
