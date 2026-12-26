#if os(macOS)
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// The same presses while the scan of a Resume is on its way: only then is a fallback looked into once more.
@MainActor
final class PressInDoubtTests: XCTestCase {
    func testWhatAPressTakesWhileAScanIsOnItsWay() throws {
        try PressTimeTests.measure("press-in-doubt") { switcher in
            MainActor.assumeIsolated { () -> InputSourceScans in
                let scans = InputSourceScans(for: switcher) {
                    try await Task.sleep(for: .seconds(600))
                    throw CancellationError()
                }
                switcher.listenerDidStart()
                XCTAssertNotNil(switcher.onLeftOut)
                return scans
            }
        }
    }
}
#endif
