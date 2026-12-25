// 应用记忆: 95edfae's LauncherPanelOrderTests as vectors. The test plays one trigger around one opening and
// closing of a launcher panel in every order, with every set of timed looks and every variant, and checks
// the runs its expectation speaks about. Here each of its four test functions gives 60 of those checked
// runs, drawn with a fixed seed from all of them in the test's own order (tap waits, order, timed looks,
// look, flags), and recorded in that order. The stage is the test's, line for line; only the tracker's
// calls become steps.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

extension RecordMemory {
    private static let orderSeed: UInt64 = 0x4F52_4445_5253_4554
    private static let orderSamples = 60

    enum PanelEvent: String, CaseIterable {
        case opens, closes, press, look, tapWaitEnds, lands
    }

    enum PanelLook: String, CaseIterable {
        case works, fails, isLate
    }

    struct PanelVariant {
        var look = PanelLook.works
        var tapWaits = false
        var restoresAreSlow = false
        var noticesAreLate = false
    }

    struct PanelRun {
        let order: [PanelEvent]
        let variant: PanelVariant
        let timedLooks: [Bool]

        var name: String {
            let events = zip(order, timedLooks).map { $0.rawValue + ($1 ? "." : "") }.joined(separator: " ")
            return "\(events) | look \(variant.look.rawValue), slow \(variant.restoresAreSlow), late \(variant.noticesAreLate)"
        }

        func isBefore(_ first: PanelEvent, _ second: PanelEvent) -> Bool {
            order.firstIndex(of: first)! < order.firstIndex(of: second)!
        }

        func hasTimedLook(from first: PanelEvent, to second: PanelEvent) -> Bool {
            timedLooks[order.firstIndex(of: first)!..<order.firstIndex(of: second)!].contains(true)
        }

        var isPressUnclear: Bool {
            [PanelEvent.opens, .closes].contains { isBefore(.press, $0) && isBefore($0, .look) }
        }

        var isPressedInPanel: Bool { isBefore(.opens, .press) && isBefore(.press, .closes) }
    }

    /// The test's Stage, with the tracker's calls made through the recorder.
    final class PanelStage {
        enum Pending { case trigger(pressedAt: TimeInterval), restore(String) }

        let recorder: RecordMemory
        let variant: PanelVariant
        let run: Run
        let start: [String: J]
        var presence = LauncherPresence()
        var clock: TimeInterval = 100
        var isPanelUp = false
        var isPanelInFront = false
        var source = RecordMemory.pinyin
        var pending: Pending?
        var pressedAt: TimeInterval?
        var waitingTapAt: TimeInterval?
        var notices: [(isUp: Bool, changedAfter: TimeInterval?)] = []

        init(recorder: RecordMemory, variant: PanelVariant, settings: AppActivationSettings) {
            self.recorder = recorder
            self.variant = variant
            let (run, start) = recorder.beginPanel(settings, front: RecordMemory.wechat)
            self.run = run
            self.start = start
            recorder.sourceChanged(run, RecordMemory.pinyin, moment: AppMemoryContext())
            timedLook()
        }

        var front: String { isPanelInFront ? RecordMemory.raycast : RecordMemory.wechat }

        var context: AppMemoryContext {
            switch pending {
            case nil: AppMemoryContext()
            case .restore: AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true)
            case .trigger(let time): AppMemoryContext(isOwnSwitchPending: true, triggerPressedAt: time)
            }
        }

        func handle(_ event: PanelEvent) {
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

        func timedLook() {
            let earlier = notices
            notices = []
            clock += 0.001
            note(presence.record(found, at: clock))
            settle(earlier)
        }

        func finish() {
            timedLook()
            timedLook()
            while pending != nil { land() }
        }

        private var found: LauncherPresence.Read { isPanelUp ? .launcher(29) : .other }

        private func extraLook() {
            let pressedAt = pressedAt ?? clock
            note(presence.recordLook(
                variant.look == .fails ? .failed : found, pressedAt: pressedAt, begunAt: clock,
                endedAt: variant.look == .isLate ? pressedAt + LauncherPresence.maximumLookDelay + 0.001 : clock
            ))
        }

        private func note(_ hasChanged: Bool) {
            if hasChanged { notices.append((presence.launcherPID != nil, presence.changedAfter)) }
        }

        private func settle(_ earlier: [(isUp: Bool, changedAfter: TimeInterval?)]) {
            for notice in earlier { deliver(notice) }
            if !variant.noticesAreLate {
                let now = notices
                notices = []
                for notice in now { deliver(notice) }
            }
            if !variant.restoresAreSlow, case .restore = pending { land() }
        }

        private func deliver(_ notice: (isUp: Bool, changedAfter: TimeInterval?)) {
            if !notice.isUp, let changedAfter = notice.changedAfter, let openedAfter = run.tracker.panelOpenedAfter,
               let tap = waitingTapAt, tap >= openedAfter, tap < changedAfter {
                waitingTapAt = nil
            }
            isPanelInFront = notice.isUp
            run.current = source
            let restore = recorder.activate(run, app: front, seen: nil, isRegular: true, browserPID: nil, terminalPID: nil,
                                            moment: context, panelChangedAfter: notice.changedAfter)
            switch restore {
            case .none: break
            case .select(let id), .putBack(let id): pending = .restore(id)
            case .selectSlot(let slot):
                pending = .restore(slot == .english ? RecordMemory.abc : slot == .chinese ? RecordMemory.pinyin : RecordMemory.hiragana)
            }
        }

        private func land() {
            switch pending {
            case nil: return
            case .trigger:
                source = RecordMemory.hiragana
                recorder.triggerConfirmed(run, source, seen: front, isRegular: true, moment: context)
            case .restore(let id):
                source = id
                recorder.switchConfirmed(run, source, moment: context)
            }
            pending = nil
        }
    }

    private func panelOrders(tapWaits: Bool) -> [[PanelEvent]] {
        func extend(_ order: [PanelEvent], _ rest: [PanelEvent]) -> [[PanelEvent]] {
            if rest.isEmpty { return [order] }
            return rest.flatMap { next -> [[PanelEvent]] in
                let needed: [PanelEvent] = switch next {
                case .closes: [.opens]
                case .look, .tapWaitEnds: [.press]
                case .lands: tapWaits ? [.tapWaitEnds] : [.press]
                case .opens, .press: []
                }
                return needed.allSatisfy(order.contains) ? extend(order + [next], rest.filter { $0 != next }) : []
            }
        }
        return extend([], PanelEvent.allCases.filter { tapWaits || $0 != .tapWaitEnds })
    }

    /// Every run of the test, in its order.
    private func everyPanelRun() -> [PanelRun] {
        var runs: [PanelRun] = []
        for tapWaits in [false, true] {
            for order in panelOrders(tapWaits: tapWaits) {
                for looks in 0..<(1 << order.count) {
                    let timedLooks = order.indices.map { looks & (1 << $0) != 0 }
                    for look in PanelLook.allCases {
                        for flags in 0..<4 {
                            let variant = PanelVariant(look: look, tapWaits: tapWaits, restoresAreSlow: flags & 1 != 0,
                                                       noticesAreLate: flags & 2 != 0)
                            runs.append(PanelRun(order: order, variant: variant, timedLooks: timedLooks))
                        }
                    }
                }
            }
        }
        return runs
    }

    private struct OrderTest {
        let name: String
        let settings: AppActivationSettings
        /// What the test reads at the end of a run: the source, or what is remembered for WeChat.
        var ending: (PanelStage) -> String? = { $0.source }
        /// The test's expectation: the value a run ends with, or nil when it says nothing about the run.
        let expected: (PanelRun) -> String?
    }

    private var orderTests: [OrderTest] {
        let slots: Set<InputRole> = [.english, .chinese, .japanese]
        let plain = AppActivationSettings(slotIDs: slots, launcherSlot: .english)
        return [
            OrderTest(name: "testEveryOrderLeavesTheAppUnderneathWithItsOwnSource", settings: plain) { run in
                guard run.variant.look == .works, !run.isPressUnclear else { return nil }
                return run.isPressedInPanel ? Self.pinyin : Self.hiragana
            },
            OrderTest(name: "testWithoutALookAtThePressAChoiceMadeInTheAppIsNeverUndone", settings: plain) { run in
                guard run.variant.look != .works, !run.isPressUnclear else { return nil }
                guard run.isPressedInPanel else { return Self.hiragana }
                let isDated = run.hasTimedLook(from: .opens, to: .press) && run.hasTimedLook(from: .look, to: .closes)
                return isDated ? Self.pinyin : nil
            },
            OrderTest(name: "testAChoiceMadeInTheAppUnderneathStaysRemembered",
                      settings: AppActivationSettings(remembersPerApp: true, slotIDs: slots, launcherSlot: .english),
                      ending: { $0.run.tracker.rememberedSourceID(for: Self.wechat) }) { run in
                let isMistakable = run.isPressUnclear && (run.variant.look == .works || run.hasTimedLook(from: .opens, to: .look))
                return run.isBefore(.lands, .opens) && !isMistakable ? Self.hiragana : nil
            },
            OrderTest(name: "testARuleOfTheAppUnderneathIsNotSkippedForAChoiceMadeInThePanel",
                      settings: AppActivationSettings(rules: [AppRule(appID: Self.wechat, target: .slot(.chinese))], slotIDs: slots,
                                                      launcherSlot: .english)) { run in
                guard run.variant.look == .works, !run.isPressUnclear else { return nil }
                if run.isPressedInPanel { return Self.pinyin }
                return run.isBefore(.closes, .press) ? Self.hiragana : nil
            },
        ]
    }

    /// Returns, per test function, how many runs it checks: the population the 60 are drawn from.
    @discardableResult
    func recordPanelOrderTests(_ recording: Recording) -> [(String, Int)] {
        let runs = everyPanelRun()
        var random = Random(seed: Self.orderSeed)
        var populations: [(String, Int)] = []
        for test in orderTests {
            let checked = runs.filter { test.expected($0) != nil }
            precondition(checked.count > 1000, "the test checks fewer runs than it asks for")
            var picked = Set<Int>()
            while picked.count < Self.orderSamples { picked.insert(random.below(checked.count)) }
            for index in picked.sorted() {
                let run = checked[index]
                let stage = PanelStage(recorder: self, variant: run.variant, settings: test.settings)
                for (event, hasTimedLook) in zip(run.order, run.timedLooks) {
                    stage.handle(event)
                    if hasTimedLook { stage.timedLook() }
                }
                stage.finish()
                precondition(test.ending(stage) == test.expected(run),
                             "the port of \(test.name) ends otherwise than the test asserts: \(run.name)")
                save(recording, "manual", stage.run, start: stage.start,
                     extra: ["case": .string("LauncherPanelOrderTests." + test.name),
                             "note": .string("\(run.name), tap waits \(run.variant.tapWaits); checked run \(index + 1) of \(checked.count)")])
            }
            populations.append((test.name, checked.count))
        }
        return populations
    }

    /// The number of checked runs of each test function, the population its 60 cases are drawn from.
    func writePopulations(_ populations: [(String, Int)]) {
        guard let folder = Place.env("CMD_IME_EVIDENCE_DIR") else { return }
        let rows = ["test\tchecked runs\tsampled"] + populations.map { "\($0.0)\t\($0.1)\t\(Self.orderSamples)" }
        try? Data((rows.joined(separator: "\n") + "\n").utf8)
            .write(to: URL(fileURLWithPath: folder).appendingPathComponent("memory-order-samples.tsv"))
    }
}
