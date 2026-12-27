#if os(macOS)
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// What a press selects after events around a scan, in every order (B6). One source, Kotoeri, comes and goes. The
/// Japanese slot names it first, and falls back on another one that is always there.
final class SourceListOrderTests: XCTestCase {
    /// Whether Kotoeri is in the list a press goes by. Written out here, and not worked out as the switcher does it.
    private static let table: [(listedWhenTheScanBegan: Bool, found: Bool, listedNow: Bool, isIn: Bool)] = [
        (false, false, false, false),
        (false, false, true, true),
        (false, true, false, false),
        (false, true, true, true),
        (true, false, false, false),
        (true, false, true, false),
        (true, true, false, false),
        (true, true, true, true),
    ]

    private enum Event: String, CaseIterable {
        case install, remove, processCatchesUp, scanBegins, scanReads, scanComesBack, scanFails, listenerStarts
    }

    /// Where Kotoeri is, and who has seen what of it.
    private struct World {
        var isInstalled: Bool
        /// By this process, which sees a change only when it catches up.
        var isListed: Bool
        /// The scan under way: what this process listed when it began, and what it has read once it has.
        var scan: (began: Bool, found: Bool?)?
        var lastScan: (began: Bool, found: Bool)?

        /// Nil when the event cannot come now.
        func after(_ event: Event) -> World? {
            var next = self
            switch event {
            case .install where !isInstalled: next.isInstalled = true
            case .remove where isInstalled: next.isInstalled = false
            case .processCatchesUp where isListed != isInstalled: next.isListed = isInstalled
            case .scanBegins where scan == nil: next.scan = (isListed, nil)
            case .scanReads where scan != nil && scan?.found == nil: next.scan?.found = isInstalled
            case .scanComesBack where scan?.found != nil:
                next.lastScan = scan.map { ($0.began, $0.found!) }
                next.scan = nil
            case .scanFails where scan != nil: next.scan = nil
            case .listenerStarts: break
            default: return nil
            }
            return next
        }
    }

    private static let kana = RememberingSources.kana
    private static let other = InputSourceInfo(id: "other.japanese", localizedName: "Other", languages: ["ja"], isSelectCapable: true)

    private static func list(withKotoeri isThere: Bool) -> [InputSourceInfo] {
        [RememberingSources.abc] + (isThere ? [kana] : []) + [other]
    }

    private final class Sources: InputSourceService {
        var world: World
        private(set) var selected: InputSourceInfo?

        init(_ world: World) { self.world = world }

        func listInputSources() throws -> [InputSourceInfo] { SourceListOrderTests.list(withKotoeri: world.isListed) }
        func currentInputSource() throws -> InputSourceInfo? { selected }
        /// Only what this process lists has a handle, and that of a source that was removed selects nothing.
        func selectInputSource(id: String) throws {
            guard let source = try listInputSources().first(where: { $0.id == id }), source != kana || world.isInstalled else {
                throw InputSourceServiceError.notFound(id)
            }
            selected = source
        }
    }

    private let config = SwitcherConfig.default

    private func started(in world: World) -> (InputSourceSwitcher, Sources) {
        let sources = Sources(world)
        let switcher = InputSourceSwitcher(config: config, inputSources: sources, postKana: nil)
        switcher.listenerWillStart()
        return (switcher, sources)
    }

    private func bring(_ scan: (began: Bool, found: Bool), to switcher: InputSourceSwitcher) {
        switcher.updateConfig(config, scan: InputSourceRefreshResult(
            sources: Self.list(withKotoeri: scan.found), listedBefore: Set(Self.list(withKotoeri: scan.began).map(\.id)), fallbackReason: nil
        ))
    }

    private func restart(_ switcher: InputSourceSwitcher) {
        switcher.listenerDidStop()
        switcher.listenerWillStart()
    }

    /// What the Japanese slot's trigger selects, nil when it says that it could not.
    private func press(_ switcher: InputSourceSwitcher, _ sources: Sources) -> String? {
        var outcome: SwitchOutcome?
        switcher.requestSwitch(toSlot: .japanese) { outcome = $0 }
        let end = Date(timeIntervalSinceNow: 2)
        while outcome == nil, Date() < end {
            RunLoop.main.run(mode: .default, before: end)
        }
        XCTAssertNotNil(outcome, "nothing came of it")
        return outcome == .confirmed ? sources.selected?.id : nil
    }

    func testEveryRowOfTheTableHoldsWheneverTheListIsUsed() {
        for row in Self.table {
            let expected = row.isIn ? Self.kana.id : Self.other.id
            for moment in ["the scan comes back", "a listener starts", "only this process has seen it"] {
                let (switcher, sources) = started(in: World(isInstalled: true, isListed: row.listedWhenTheScanBegan))
                if moment == "the scan comes back" { sources.world.isListed = row.listedNow }
                bring((row.listedWhenTheScanBegan, row.found), to: switcher)
                sources.world.isListed = row.listedNow
                if moment == "a listener starts" { restart(switcher) }
                XCTAssertEqual(press(switcher, sources), expected, "\(row) when \(moment)")
            }
        }
    }

    func testEveryOrderOfEventsEndsAsTheTableSays() {
        var orders = 0
        var wrong: [String] = []

        func expected(in world: World) -> String? {
            let isIn = world.lastScan.map { scan in
                Self.table.first { ($0.listedWhenTheScanBegan, $0.found, $0.listedNow) == (scan.began, scan.found, world.isListed) }!.isIn
            } ?? world.isListed
            guard isIn else { return Self.other.id }
            // Removed, and nobody has seen it yet.
            return world.isInstalled ? Self.kana.id : nil
        }

        func check(_ events: [Event], from start: World, to end: World, most: Int) {
            orders += 1
            // A press leaves something behind too: with none before the last event, and with one after each.
            for pressesInBetween in [false, true] {
                let (switcher, sources) = started(in: start)
                if let scan = start.lastScan { bring(scan, to: switcher) }
                for event in events {
                    if pressesInBetween { _ = press(switcher, sources) }
                    let scan = sources.world.scan
                    sources.world = sources.world.after(event)!
                    switch event {
                    case .scanComesBack: bring((scan!.began, scan!.found!), to: switcher)
                    case .scanFails:
                        switcher.updateConfig(config, scan: InputSourceRefreshResult(
                            sources: Self.list(withKotoeri: sources.world.isListed), listedBefore: nil, fallbackReason: "timed out"
                        ))
                    case .listenerStarts: restart(switcher)
                    default: break
                    }
                }
                let selected = press(switcher, sources)
                if selected != expected(in: end) {
                    wrong.append("\(start.isInstalled ? "" : "not ")there, \(start.lastScan == nil ? "" : "scanned, ")\(events.map(\.rawValue).joined(separator: ", ")): \(selected ?? "nothing")")
                }
            }
            guard events.count < most else { return }
            for event in Event.allCases {
                if let next = end.after(event) { check(events + [event], from: start, to: next, most: most) }
            }
        }

        for isThere in [false, true] {
            var start = World(isInstalled: isThere, isListed: isThere)
            check([], from: start, to: start, most: 6)
            // Room for a second scan to take the place of one.
            start.lastScan = (isThere, isThere)
            check([], from: start, to: start, most: 5)
        }
        XCTAssertEqual(orders, 8_642)
        XCTAssertEqual(wrong.count, 0, wrong.sorted { $0.count < $1.count }.prefix(5).joined(separator: "\n"))
    }
}
#endif
