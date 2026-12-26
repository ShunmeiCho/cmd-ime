#if os(macOS)
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// How long a press takes once a scan has come back: of a slot that has its first choice, of one that has not, and of a
/// Toggle. The sources are those this Mac lists. Nothing is selected and no key is sent.
final class PressTimeTests: XCTestCase {
    private final class ListedSources: InputSourceService {
        private let system = MacInputSourceService()
        private var last: [InputSourceInfo] = []
        private var selected: InputSourceInfo?
        private var hasHandles = false
        private(set) var timesListed = 0

        func listInputSources() throws -> [InputSourceInfo] {
            timesListed += 1
            hasHandles = false
            last = try system.listInputSources()
            return last
        }
        func currentInputSource() throws -> InputSourceInfo? { selected }
        /// The system's service drops its handles at every list, and lists once more for new ones when it selects.
        func selectInputSource(id: String) throws {
            if !hasHandles { _ = try system.listInputSources() }
            hasHandles = true
            selected = last.first { $0.id == id }
        }
    }

    func testWhatAPressTakesAfterAScan() throws {
        try Self.measure("press-time") { _ in nil }
    }

    /// `prepare` gets the switcher once it has a scan. What it returns is kept until the end.
    static func measure(_ title: String, prepare: (InputSourceSwitcher) -> Any?) throws {
        let sources = ListedSources()
        let listed = try sources.listInputSources()
        let first = try XCTUnwrap(listed.first { $0.languages.first?.hasPrefix("en") == true } ?? listed.first)
        let language = try XCTUnwrap(first.languages.first)
        var config = SwitcherConfig.default
        config.inputSources[InputRole.english.rawValue] = RoleInputSourcePreference(preferredIDs: [first.id], fallbackLanguage: language)
        config.inputSources[InputRole.japanese.rawValue] = RoleInputSourcePreference(preferredIDs: ["not.there"], fallbackLanguage: language)
        let switcher = InputSourceSwitcher(config: config, inputSources: sources, postKana: nil)
        switcher.updateConfig(config, scan: InputSourceRefreshResult(sources: listed, listedBefore: Set(listed.map(\.id)), fallbackReason: nil))
        switcher.listenerWillStart()
        let kept = prepare(switcher)
        defer { withExtendedLifetime(kept) {} }

        var outcome: SwitchOutcome?
        switcher.onSwitchOutcome = { outcome = $0 }
        let trigger = try XCTUnwrap(config.bindings.first?.trigger)
        let clock = ContinuousClock()
        for (name, target) in [("first", InputSourceSwitcher.Target.slot(.english)), ("fallback", .slot(.japanese)), ("toggle", .toggle(.english, .japanese))] {
            var times: [Double] = []
            var lists = 0
            for round in 0...200 {
                outcome = nil
                let before = sources.timesListed
                let took = clock.measure {
                    switcher.requestSwitch(to: target, press: .init(trigger: trigger, pressedAt: 0, provesTrigger: { false }))
                    let end = Date(timeIntervalSinceNow: 2)
                    while outcome == nil, Date() < end { RunLoop.main.run(mode: .default, before: end) }
                }.components
                XCTAssertEqual(outcome, .confirmed, name)
                guard round > 0 else { continue }
                lists += sources.timesListed - before
                times.append(Double(took.seconds) * 1000 + Double(took.attoseconds) / 1e15)
            }
            times.sort()
            print(String(
                format: "%@ %@ of 200 p50 %.3f p95 %.3f max %.3f ms, listed %d times, %d enabled",
                title, name, times[99], times[189], times[199], lists, listed.count
            ))
        }
    }
}
#endif
