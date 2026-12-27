// 应用记忆: the tests of 95edfae's LauncherPanelReturnTests and LauncherPanelOrderTests that drive
// AppMemoryTracker, step for step, each with the test's name in "case". A test that makes several trackers
// (a loop, a second tracker) gives one case each, told apart in "note". CmdIME's own app id is the
// recorder's, not the tests'; no test activates it.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

extension RecordMemory {
    static let spotlight = "com.apple.campo"
    static let wechat = "com.tencent.xinWeChat"
    static let notes = "com.apple.Notes"
    static let testChromePID: Int32 = 802

    /// A run as the panel tests start one: a tracker with the app in front and its browser, nothing else;
    /// every time the tests leave out is 0.
    func beginPanel(_ settings: AppActivationSettings, ownApp: String = RecordMemory.ownApp, front: String,
                    browserPID: Int32? = nil) -> (Run, [String: J]) {
        let tracker = AppMemoryTracker(ownAppID: ownApp, frontmostAppID: front, frontBrowserPID: browserPID, settings: settings)
        let start: [String: J] = ["ownApp": .string(ownApp), "front": .string(front),
                                  "surface": browserPID.map { obj(["kind": "browser", "pid": .int(Int($0))]) } ?? .null,
                                  "generation": 0, "settings": RecordRules.settingsJSON(settings)]
        precondition(tracker.activationGeneration == 0, "the start writes generation 0")
        let run = Run(tracker: tracker, current: nil)
        run.at = 0
        return (run, start)
    }

    // MARK: LauncherPanelReturnTests

    /// The test's own assertion on the step just recorded, so a port that strays from the test stops here.
    private func expect(_ run: Run, _ expected: AppMemoryTracker.Restore, _ what: String) {
        guard case let .object(fields) = run.answers.last, fields["restore"] == restoreJSON(expected) else {
            preconditionFailure("the port of a launcher panel test no longer does what the test asserts: \(what)")
        }
    }

    private var slotIDs: Set<InputRole> { [.english, .chinese, .japanese] }
    private var quiet: AppMemoryContext { AppMemoryContext() }
    private var ownRestore: AppMemoryContext { AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true) }

    private func panelSettings(_ rules: [AppRule]) -> AppActivationSettings {
        AppActivationSettings(rules: rules, slotIDs: slotIDs, launcherSlot: .english)
    }

    private func pageSettings(slots: Set<InputRole>) -> AppActivationSettings {
        AppActivationSettings(slotIDs: slots, websiteRules: [WebsiteRule(domain: "example.jp", target: .slot(.english))],
                              launcherSlot: .english)
    }

    private func trigger(pressedAt time: TimeInterval) -> AppMemoryContext {
        AppMemoryContext(isOwnSwitchPending: true, triggerPressedAt: time)
    }

    private func activated(_ run: Run, _ app: String, from source: String, _ context: AppMemoryContext, browserPID: Int32? = nil,
                           panelChangedAfter: TimeInterval? = nil, expecting expected: AppMemoryTracker.Restore? = nil) {
        run.current = source
        activate(run, app: app, seen: nil, isRegular: true, browserPID: browserPID, terminalPID: nil, moment: context,
                 panelChangedAfter: panelChangedAfter)
        if let expected { expect(run, expected, "\(app) activated") }
    }

    /// A panel opens over the app in front and CmdIME's switch to the launcher's slot lands.
    private func openPanel(_ run: Run, from source: String) {
        activated(run, Self.raycast, from: source, quiet, panelChangedAfter: 1)
        expect(run, source == Self.abc ? .none : .selectSlot(.english), "opening the panel")
        switchConfirmed(run, Self.abc, moment: ownRestore)
    }

    private func close(_ run: Run, to app: String, from source: String, context: AppMemoryContext? = nil, browserPID: Int32? = nil,
                       lastSeenOpenAt: TimeInterval? = nil, expecting expected: AppMemoryTracker.Restore) {
        activated(run, app, from: source, context ?? quiet, browserPID: browserPID, panelChangedAfter: lastSeenOpenAt, expecting: expected)
    }

    private func pageRead(_ run: Run, from source: String, context: WebsiteContext, _ moment: AppMemoryContext,
                          expecting expected: AppMemoryTracker.Restore) {
        run.current = source
        let reading = WebsiteReading(pid: Self.testChromePID, generation: run.tracker.activationGeneration, sequence: 1, context: context)
        pageRead(run, browser: true, reading: reading, seen: nil, seenPID: nil, moment: moment)
        expect(run, expected, "the page read")
    }

    /// Looks as the app makes them, read by LauncherPresence: when the last change came after.
    private func changedAfter(_ looks: [(TimeInterval, LauncherPresence.Read)]) -> TimeInterval? {
        var presence = LauncherPresence()
        for (time, found) in looks { _ = presence.record(found, at: time) }
        return presence.changedAfter
    }

    private func returnCase(_ recording: Recording, _ test: String, note: String? = nil, settings: AppActivationSettings? = nil,
                            front: String = RecordMemory.wechat, browserPID: Int32? = nil, _ body: (Run) -> Void) {
        let (run, start) = beginPanel(settings ?? AppActivationSettings(config: .default), front: front, browserPID: browserPID)
        body(run)
        var extra: [String: J] = ["case": .string("LauncherPanelReturnTests." + test)]
        if let note { extra["note"] = .string(note) }
        save(recording, "manual", run, start: start, extra: extra)
    }

    /// The 21 tests that drive a tracker; testALauncherSlotAloneIsEnoughToFollowApps and
    /// testWithoutAUsableLauncherSlotNothingIsFollowed ask isAnythingOn only and make no tracker.
    func recordPanelReturnTests(_ recording: Recording) {
        let (wechat, raycast, abc, pinyin, kana) = (Self.wechat, Self.raycast, Self.abc, Self.pinyin, Self.hiragana)
        returnCase(recording, "testClosingThePanelGivesTheAppBackTheSourceItHad") { run in
            openPanel(run, from: pinyin)
            close(run, to: wechat, from: abc, expecting: .select(sourceID: pinyin))
        }
        returnCase(recording, "testATriggerPressedInThePanelStaysInThePanel") { run in
            openPanel(run, from: pinyin)
            triggerConfirmed(run, kana, seen: raycast, isRegular: true, moment: AppMemoryContext(isOwnSwitchPending: true))
            close(run, to: wechat, from: kana, expecting: .select(sourceID: pinyin))
        }
        returnCase(recording, "testATriggerThatOutrunsThePanelsNoticeStaysInThePanel") { run in
            sourceChanged(run, pinyin, moment: quiet)
            triggerConfirmed(run, kana, seen: wechat, isRegular: true, moment: trigger(pressedAt: 10))
            activated(run, raycast, from: kana, quiet, panelChangedAfter: 9.9, expecting: AppMemoryTracker.Restore.none)
            close(run, to: wechat, from: kana, expecting: .select(sourceID: pinyin))
        }
        returnCase(recording, "testATriggerThatOutrunsThePanelsNoticeIsNotRememberedForTheAppUnderneath",
                   settings: AppActivationSettings(remembersPerApp: true, slotIDs: slotIDs, launcherSlot: .english)) { run in
            sourceChanged(run, pinyin, moment: quiet)
            triggerConfirmed(run, kana, seen: wechat, isRegular: true, moment: trigger(pressedAt: 10))
            activated(run, raycast, from: kana, quiet, panelChangedAfter: 9.9)
            precondition(run.tracker.rememberedSourceID(for: wechat) == pinyin, "the port no longer remembers what the test asserts")
            close(run, to: wechat, from: kana, expecting: .select(sourceID: pinyin))
        }
        returnCase(recording, "testATriggerStillOnItsWayWhenThePanelIsNoticedStaysInThePanel") { run in
            sourceChanged(run, pinyin, moment: quiet)
            activated(run, raycast, from: pinyin, trigger(pressedAt: 10), panelChangedAfter: 9.9, expecting: AppMemoryTracker.Restore.none)
            triggerConfirmed(run, kana, seen: raycast, isRegular: true, moment: trigger(pressedAt: 10))
            close(run, to: wechat, from: kana, lastSeenOpenAt: 11, expecting: .select(sourceID: pinyin))
        }
        returnCase(recording, "testATriggerPressedBeforeThePanelOpenedIsTheChoiceForTheAppUnderneath") { run in
            sourceChanged(run, pinyin, moment: quiet)
            triggerConfirmed(run, kana, seen: wechat, isRegular: true, moment: trigger(pressedAt: 9.8))
            activated(run, raycast, from: kana, quiet, panelChangedAfter: 9.9, expecting: .selectSlot(.english))
            switchConfirmed(run, abc, moment: ownRestore)
            close(run, to: wechat, from: abc, expecting: .select(sourceID: kana))
        }
        for pressedAt in [20.0, 19.8] {
            returnCase(recording, "testATriggerPressedRightAfterThePanelClosedStands", note: "pressed at \(pressedAt)") { run in
                openPanel(run, from: pinyin)
                triggerConfirmed(run, kana, seen: raycast, isRegular: true, moment: trigger(pressedAt: pressedAt))
                close(run, to: wechat, from: kana, lastSeenOpenAt: 19.9, expecting: pressedAt == 20 ? .none : .select(sourceID: pinyin))
            }
        }
        returnCase(recording, "testATriggerPressedInThePanelJustBeforeItClosesStaysInThePanel") { run in
            openPanel(run, from: pinyin)
            triggerConfirmed(run, kana, seen: raycast, isRegular: true, moment: trigger(pressedAt: 10.02))
            let seen = changedAfter([(10, .launcher(29)), (10.021, .launcher(29)), (10.1, .other)])
            close(run, to: wechat, from: kana, lastSeenOpenAt: seen, expecting: .select(sourceID: pinyin))
        }
        returnCase(recording, "testATriggerPressedJustBeforeThePanelOpensIsForTheAppUnderneath") { run in
            sourceChanged(run, pinyin, moment: quiet)
            triggerConfirmed(run, kana, seen: wechat, isRegular: true, moment: trigger(pressedAt: 20.015))
            let seen = changedAfter([(20, .other), (20.016, .other), (20.1, .launcher(29))])
            activated(run, raycast, from: kana, quiet, panelChangedAfter: seen, expecting: .selectSlot(.english))
            switchConfirmed(run, abc, moment: ownRestore)
            close(run, to: wechat, from: abc, expecting: .select(sourceID: kana))
        }
        recordRetiredTriggers(recording)
        recordPanelLeftAlone(recording)
    }

    private func recordRetiredTriggers(_ recording: Recording) {
        let (wechat, raycast, abc, pinyin, kana) = (Self.wechat, Self.raycast, Self.abc, Self.pinyin, Self.hiragana)
        let chrome = Self.chrome, chromePID = Self.testChromePID
        let inFlight = trigger(pressedAt: 10.02)
        let retired = "testATriggerStillOnItsWayWhenThePanelClosesIsRetired"
        returnCase(recording, retired, note: "changed: the panel opened over Pinyin") { run in
            openPanel(run, from: pinyin)
            close(run, to: wechat, from: abc, context: inFlight, lastSeenOpenAt: 10.021, expecting: .select(sourceID: pinyin))
        }
        returnCase(recording, retired, note: "unchanged: the panel opened over ABC") { run in
            openPanel(run, from: abc)
            close(run, to: wechat, from: abc, context: inFlight, lastSeenOpenAt: 10.021, expecting: .putBack(sourceID: abc))
        }
        returnCase(recording, retired, note: "ruled: WeChat has the Japanese slot",
                   settings: panelSettings([AppRule(appID: wechat, target: .slot(.japanese))])) { run in
            openPanel(run, from: pinyin)
            close(run, to: wechat, from: abc, context: inFlight, lastSeenOpenAt: 10.021, expecting: .selectSlot(.japanese))
        }
        returnCase(recording, "testATriggerStillOnItsWayWhenThePanelClosesIsRetiredBeforeThePageIsRead",
                   settings: pageSettings(slots: slotIDs), front: chrome, browserPID: chromePID) { run in
            openPanel(run, from: pinyin)
            close(run, to: chrome, from: abc, context: inFlight, browserPID: chromePID, lastSeenOpenAt: 10.021,
                  expecting: .putBack(sourceID: abc))
            pageRead(run, from: abc, context: .noRule, ownRestore, expecting: .select(sourceID: pinyin))
        }
        let runsOn = "testATriggerStillOnItsWayRunsOnWhereNothingMaySwitch"
        returnCase(recording, runsOn, note: "kept: WeChat is Keep as is",
                   settings: panelSettings([AppRule(appID: wechat, target: .keepAsIs)])) { run in
            openPanel(run, from: pinyin)
            close(run, to: wechat, from: abc, context: inFlight, lastSeenOpenAt: 10.021, expecting: .none)
        }
        returnCase(recording, runsOn, note: "secure: a password field in WeChat") { run in
            openPanel(run, from: pinyin)
            let password = AppMemoryContext(isOwnSwitchPending: true, isSecureInputInFrontmostApp: true, triggerPressedAt: 10.02)
            close(run, to: wechat, from: abc, context: password, lastSeenOpenAt: 10.021, expecting: .none)
        }
        for pressedAt in [9.9, 10.5] {
            returnCase(recording, "testATapMadeBeforeThePanelOpenedIsForTheAppUnderneath", note: "pressed at \(pressedAt)") { run in
                activated(run, raycast, from: pinyin, quiet, panelChangedAfter: 10, expecting: .selectSlot(.english))
                triggerConfirmed(run, kana, seen: raycast, isRegular: true, moment: trigger(pressedAt: pressedAt))
                close(run, to: wechat, from: kana, lastSeenOpenAt: 11, expecting: pressedAt == 9.9 ? .none : .select(sourceID: pinyin))
            }
        }
        returnCase(recording, "testATriggerPressedRightAfterThePanelClosedStandsOnAPageWithARule",
                   settings: pageSettings(slots: slotIDs), front: chrome, browserPID: chromePID) { run in
            openPanel(run, from: pinyin)
            triggerConfirmed(run, kana, seen: raycast, isRegular: true, moment: trigger(pressedAt: 20))
            close(run, to: chrome, from: kana, browserPID: chromePID, lastSeenOpenAt: 19.9, expecting: .none)
            pageRead(run, from: kana, context: .rule("example.jp"), quiet, expecting: .none)
        }
    }

    private func recordPanelLeftAlone(_ recording: Recording) {
        let (wechat, abc, pinyin) = (Self.wechat, Self.abc, Self.pinyin)
        returnCase(recording, "testAPanelThatChangedNothingCausesNoSwitch") { run in
            openPanel(run, from: abc)
            close(run, to: wechat, from: abc, expecting: .none)
        }
        returnCase(recording, "testAPasswordFieldUnderThePanelIsLeftAlone") { run in
            openPanel(run, from: pinyin)
            close(run, to: wechat, from: abc, context: AppMemoryContext(isSecureInputInFrontmostApp: true), expecting: .none)
        }
        returnCase(recording, "testAKeepAsIsAppUnderThePanelIsLeftAlone",
                   settings: panelSettings([AppRule(appID: wechat, target: .keepAsIs)])) { run in
            openPanel(run, from: pinyin)
            close(run, to: wechat, from: abc, expecting: .none)
        }
        let ownTarget = "testAnAppWithATargetOfItsOwnStillGetsThatTarget"
        returnCase(recording, ownTarget, note: "ruled: WeChat has the Japanese slot",
                   settings: panelSettings([AppRule(appID: wechat, target: .slot(.japanese))])) { run in
            openPanel(run, from: pinyin)
            close(run, to: wechat, from: abc, expecting: .selectSlot(.japanese))
        }
        returnCase(recording, ownTarget, note: "defaulted: the default slot is Japanese",
                   settings: AppActivationSettings(defaultSlot: .japanese, slotIDs: slotIDs, launcherSlot: .english)) { run in
            openPanel(run, from: pinyin)
            close(run, to: wechat, from: abc, expecting: .selectSlot(.japanese))
        }
        returnCase(recording, "testAnotherAppOpenedFromThePanelDoesNotGetTheSource") { run in
            openPanel(run, from: pinyin)
            close(run, to: Self.notes, from: abc, expecting: .none)
            close(run, to: wechat, from: abc, expecting: .none)
        }
        returnCase(recording, "testOneLauncherOverAnotherStillCoversTheSameApp") { run in
            openPanel(run, from: pinyin)
            activated(run, Self.spotlight, from: abc, quiet)
            close(run, to: wechat, from: abc, expecting: .select(sourceID: pinyin))
        }
        returnCase(recording, "testABrowserPageWithoutARuleGetsTheSourceBackOnceItIsRead",
                   settings: pageSettings(slots: [.english, .chinese]), front: Self.chrome, browserPID: Self.testChromePID) { run in
            openPanel(run, from: pinyin)
            close(run, to: Self.chrome, from: abc, browserPID: Self.testChromePID, expecting: .none)
            pageRead(run, from: abc, context: .noRule, quiet, expecting: .select(sourceID: pinyin))
        }
    }
}
