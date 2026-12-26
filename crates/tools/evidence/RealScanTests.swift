#if os(macOS)
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// Evidence only, not part of the package: the real scanner, the real list of this Mac and the real chain up to the
/// switcher. Selects nothing and prints counts and times, no names. SCANNER is the scanner to run.
@MainActor
final class RealScanTests: XCTestCase {
    func testTheRealScannerThroughTheRealChain() async throws {
        let scanner = URL(fileURLWithPath: try XCTUnwrap(ProcessInfo.processInfo.environment["SCANNER"]))
        let service = MacInputSourceService()
        let switcher = InputSourceSwitcher(config: .default, inputSources: service, postKana: nil)
        let scans = InputSourceScans(for: switcher) { try await service.refreshedInputSources(using: scanner) }
        var outcomes: [InputSourceScans.Outcome] = [], notices: [String?] = [], times: [Double] = []
        scans.onScan = { outcomes.append($0) }
        scans.onNotice = { notices.append($0) }

        for _ in 1...30 {
            let start = ContinuousClock.now
            await scans.refresh()
            let took = ContinuousClock.now - start
            times.append(Double(took.components.seconds) * 1000 + Double(took.components.attoseconds) / 1e15)
        }
        let start = ContinuousClock.now
        switcher.listenerDidStart()
        while outcomes.count < 31, ContinuousClock.now - start < .seconds(5) { try await Task.sleep(for: .milliseconds(5)) }
        switcher.listenerDidStop()

        let listed = Set(try service.listInputSources().map(\.id))
        XCTAssertEqual(outcomes.count, 31)
        for outcome in outcomes {
            guard case .taken(let found) = outcome else { XCTFail("\(outcome)"); continue }
            XCTAssertEqual(Set(found.map(\.id)), listed)
        }
        XCTAssertTrue(notices.allSatisfy { $0 == nil }, "\(notices)")
        times.sort()
        print("real-scan n=\(times.count) sources=\(listed.count) min=\(times[0]) p50=\(times[14]) p95=\(times[28]) max=\(times[29]) ms, limit \(MacInputSourceService.freshScanTimeout)")
    }
}
#endif
