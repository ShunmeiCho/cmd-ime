#if os(macOS)
import Carbon
import XCTest
@testable import KeyboardSwitcherCore

/// How long this Mac takes to list its input sources: each scan has this process do that once more, on the main thread.
final class ListTimeTests: XCTestCase {
    @MainActor
    func testHowLongAListTakes() throws {
        let service = MacInputSourceService()
        let clock = ContinuousClock()
        var enabled = 0
        var times = try (0..<201).map { _ in
            let took = try clock.measure { enabled = try service.listInputSources().count }.components
            return Double(took.seconds) * 1000 + Double(took.attoseconds) / 1e15
        }
        let first = times.removeFirst()
        times.sort()
        let known = (TISCreateInputSourceList(nil, true).takeRetainedValue() as NSArray).count
        print(String(
            format: "list-time enabled %d known %d first %.3f ms, of 200 more p50 %.3f p95 %.3f max %.3f",
            enabled, known, first, times[99], times[189], times[199]
        ))
        XCTAssertGreaterThan(enabled, 0)
    }
}
#endif
