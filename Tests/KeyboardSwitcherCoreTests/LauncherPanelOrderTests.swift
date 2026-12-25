import XCTest
@testable import KeyboardSwitcherCore

/// One trigger pressed around one opening and closing of a launcher panel, in every order the
/// events can come in: the press, the look made for it, the timed looks, the panel opening and
/// closing, the end of the wait for a second tap, and the switch landing.
final class LauncherPanelOrderTests: XCTestCase {
    private static let raycast = "com.raycast.macos"
    private static let wechat = "com.tencent.xinWeChat"
    private static let abc = "com.apple.keylayout.ABC"
    private static let pinyin = "com.apple.inputmethod.SCIM.ITABC"
    private static let kana = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"

    private enum Event: String, CaseIterable {
        case opens, closes, press, look, tapWaitEnds, lands
    }

    private enum Look: String, CaseIterable {
        case works, fails
        /// It comes back after the longest delay that still counts as the moment of the press.
        case isLate
    }

    private struct Variant {
        var look = Look.works
        /// The trigger's key has a double tap too, so its switch is asked for only once that is ruled out.
        var tapWaits = false
        /// CmdIME's own switches land only once everything else has happened.
        var restoresAreSlow = false
        /// Main hears of a change of the panel one event later.
        var noticesAreLate = false
    }

    /// The app around the tracker: what `LauncherWatcher`, `EventTapMonitor` and
    /// `AppMemoryController` do, in the order they do it.
    private struct Stage {
        enum Pending { case trigger(pressedAt: TimeInterval), restore(String) }

        let variant: Variant
        var tracker: AppMemoryTracker
        var presence = LauncherPresence()
        var clock: TimeInterval = 100
        var isPanelUp = false
        var isPanelInFront = false
        var source = LauncherPanelOrderTests.pinyin
        var pending: Pending?
        var pressedAt: TimeInterval?
        var waitingTapAt: TimeInterval?
        var notices: [(isUp: Bool, changedAfter: TimeInterval?)] = []

        init(variant: Variant, settings: AppActivationSettings) {
            self.variant = variant
            tracker = AppMemoryTracker(ownAppID: "com.shunmei.cmd-ime", frontmostAppID: wechat, settings: settings)
            tracker.sourceChanged(to: pinyin, context: AppMemoryContext())
            timedLook()
        }

        var front: String { isPanelInFront ? raycast : wechat }

        var context: AppMemoryContext {
            switch pending {
            case nil: AppMemoryContext()
            case .restore: AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true)
            case .trigger(let time): AppMemoryContext(isOwnSwitchPending: true, triggerPressedAt: time)
            }
        }

        mutating func handle(_ event: Event) {
            let earlier = notices
            notices = []
            clock += 0.001
            switch event {
            case .opens: isPanelUp = true
            case .closes: isPanelUp = false
            case .press:
                pressedAt = clock
                if variant.tapWaits { waitingTapAt = clock } else { pending = .trigger(pressedAt: clock) }
            case .look: extraLook()
            case .tapWaitEnds:
                if let time = waitingTapAt { pending = .trigger(pressedAt: time) }
                waitingTapAt = nil
            case .lands:
                if case .trigger = pending { land() }
            }
            settle(earlier)
        }

        mutating func timedLook() {
            let earlier = notices
            notices = []
            clock += 0.001
            note(presence.record(found, at: clock))
            settle(earlier)
        }

        mutating func finish() {
            timedLook()
            timedLook()
            while pending != nil { land() }
        }

        private var found: LauncherPresence.Read { isPanelUp ? .launcher(29) : .other }

        private mutating func extraLook() {
            let pressedAt = pressedAt ?? clock
            note(presence.recordLook(
                variant.look == .fails ? .failed : found, pressedAt: pressedAt, begunAt: clock,
                endedAt: variant.look == .isLate ? pressedAt + LauncherPresence.maximumLookDelay + 0.001 : clock
            ))
        }

        private mutating func note(_ hasChanged: Bool) {
            if hasChanged { notices.append((presence.launcherPID != nil, presence.changedAfter)) }
        }

        private mutating func settle(_ earlier: [(isUp: Bool, changedAfter: TimeInterval?)]) {
            for notice in earlier { deliver(notice) }
            if !variant.noticesAreLate {
                let now = notices
                notices = []
                for notice in now { deliver(notice) }
            }
            if !variant.restoresAreSlow, case .restore = pending { land() }
        }

        private mutating func deliver(_ notice: (isUp: Bool, changedAfter: TimeInterval?)) {
            if !notice.isUp, let changedAfter = notice.changedAfter, let openedAfter = tracker.panelOpenedAfter,
               let tap = waitingTapAt, tap >= openedAfter, tap < changedAfter {
                waitingTapAt = nil
            }
            isPanelInFront = notice.isUp
            let restore = tracker.appActivated(
                front, currentSourceID: source, context: context, panelChangedAfter: notice.changedAfter,
                slotOfSource: { [abc: InputRole.english, pinyin: .chinese, kana: .japanese][$0] }
            )
            switch restore {
            case .none: break
            case .select(let id), .putBack(let id): pending = .restore(id)
            case .selectSlot(let slot): pending = .restore(slot == .english ? abc : slot == .chinese ? pinyin : kana)
            }
        }

        private mutating func land() {
            switch pending {
            case nil: return
            case .trigger:
                source = kana
                tracker.triggerConfirmed(sourceID: source, actualFrontmostAppID: front, context: context)
            case .restore(let id):
                source = id
                tracker.switchConfirmed(sourceID: source, context: context)
            }
            pending = nil
        }
    }

    /// Every order of the events that can happen, with the panel opening before it closes and the
    /// look and the switch after the press.
    private func orders(tapWaits: Bool) -> [[Event]] {
        func extend(_ order: [Event], _ rest: [Event]) -> [[Event]] {
            if rest.isEmpty { return [order] }
            return rest.flatMap { next -> [[Event]] in
                let needed: [Event] = switch next {
                case .closes: [.opens]
                case .look, .tapWaitEnds: [.press]
                case .lands: tapWaits ? [.tapWaitEnds] : [.press]
                case .opens, .press: []
                }
                return needed.allSatisfy(order.contains) ? extend(order + [next], rest.filter { $0 != next }) : []
            }
        }
        return extend([], Event.allCases.filter { tapWaits || $0 != .tapWaitEnds })
    }

    private struct Run {
        let order: [Event]
        let variant: Variant
        /// After which events a timed look comes, by their place in `order`.
        let timedLooks: [Bool]
        let end: Stage

        /// The order in words, a dot after an event for a timed look.
        var name: String {
            let events = zip(order, timedLooks).map { $0.rawValue + ($1 ? "." : "") }.joined(separator: " ")
            return "\(events) | look \(variant.look.rawValue), slow \(variant.restoresAreSlow), late \(variant.noticesAreLate)"
        }

        func isBefore(_ first: Event, _ second: Event) -> Bool {
            order.firstIndex(of: first)! < order.firstIndex(of: second)!
        }

        func hasTimedLook(from first: Event, to second: Event) -> Bool {
            timedLooks[order.firstIndex(of: first)!..<order.firstIndex(of: second)!].contains(true)
        }

        /// The panel opened or closed between the press and the look for it: nobody can tell.
        var isPressUnclear: Bool {
            [Event.opens, .closes].contains { isBefore(.press, $0) && isBefore($0, .look) }
        }

        var isPressedInPanel: Bool { isBefore(.opens, .press) && isBefore(.press, .closes) }
    }

    /// Runs every order and variant; `expected` names the source a run should end with, or nil when it
    /// says nothing about that run.
    private func check(
        _ settings: AppActivationSettings, _ ending: (Stage) -> String? = { $0.source }, line: UInt = #line, expected: (Run) -> String?
    ) {
        var checked = 0
        var wrong: [String] = []
        everyRun(settings: settings) { run in
            guard let source = expected(run) else { return }
            checked += 1
            if ending(run.end) != source { wrong.append("\(run.name): \(ending(run.end) ?? "nothing")") }
        }
        XCTAssertGreaterThan(checked, 1000, line: line)
        XCTAssertTrue(wrong.isEmpty, "\(wrong.count) of \(checked), such as \(wrong.prefix(3).joined(separator: "; "))", line: line)
    }

    private func everyRun(settings: AppActivationSettings, _ check: (Run) -> Void) {
        for tapWaits in [false, true] {
            for order in orders(tapWaits: tapWaits) {
                for looks in 0..<(1 << order.count) {
                    let timedLooks = order.indices.map { looks & (1 << $0) != 0 }
                    for look in Look.allCases {
                        for flags in 0..<4 {
                            let variant = Variant(
                                look: look, tapWaits: tapWaits, restoresAreSlow: flags & 1 != 0, noticesAreLate: flags & 2 != 0
                            )
                            var stage = Stage(variant: variant, settings: settings)
                            for (event, hasTimedLook) in zip(order, timedLooks) {
                                stage.handle(event)
                                if hasTimedLook { stage.timedLook() }
                            }
                            stage.finish()
                            check(Run(order: order, variant: variant, timedLooks: timedLooks, end: stage))
                        }
                    }
                }
            }
        }
    }

    private let slots: Set<InputRole> = [.english, .chinese, .japanese]

    /// An app without a target of its own keeps what was chosen in it, and gets back what it had
    /// after a choice made in the panel.
    func testEveryOrderLeavesTheAppUnderneathWithItsOwnSource() {
        check(AppActivationSettings(slotIDs: slots, launcherSlot: .english)) { run in
            guard run.variant.look == .works, !run.isPressUnclear else { return nil }
            return run.isPressedInPanel ? Self.pinyin : Self.kana
        }
    }

    /// A look that failed or came late leaves the timed looks to tell. Where they cannot, a choice
    /// made in the app is still never undone; one made in the panel may stay.
    func testWithoutALookAtThePressAChoiceMadeInTheAppIsNeverUndone() {
        check(AppActivationSettings(slotIDs: slots, launcherSlot: .english)) { run in
            guard run.variant.look != .works, !run.isPressUnclear else { return nil }
            guard run.isPressedInPanel else { return Self.kana }
            let isDated = run.hasTimedLook(from: .opens, to: .press) && run.hasTimedLook(from: .look, to: .closes)
            return isDated ? Self.pinyin : nil
        }
    }

    /// What was remembered for the app underneath is never replaced by what it had before a choice
    /// made in it. Only a panel that opens after the press, and is seen before or by the look for it,
    /// can do that.
    func testAChoiceMadeInTheAppUnderneathStaysRemembered() {
        let settings = AppActivationSettings(remembersPerApp: true, slotIDs: slots, launcherSlot: .english)
        check(settings, { $0.tracker.rememberedSourceID(for: Self.wechat) }) { run in
            let isMistakable = run.isPressUnclear
                && (run.variant.look == .works || run.hasTimedLook(from: .opens, to: .look))
            return run.isBefore(.lands, .opens) && !isMistakable ? Self.kana : nil
        }
    }

    /// A rule of the app underneath applies when the panel closes, unless a trigger was pressed since.
    func testARuleOfTheAppUnderneathIsNotSkippedForAChoiceMadeInThePanel() {
        let rules = [AppRule(appID: Self.wechat, target: .slot(.chinese))]
        check(AppActivationSettings(rules: rules, slotIDs: slots, launcherSlot: .english)) { run in
            guard run.variant.look == .works, !run.isPressUnclear else { return nil }
            if run.isPressedInPanel { return Self.pinyin }
            return run.isBefore(.closes, .press) ? Self.kana : nil
        }
    }
}
