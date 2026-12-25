#if os(macOS)
import CoreGraphics
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// What a listener does with the taps it asked the system for.
final class ListenerTapsTests: XCTestCase {
    private let taps = FakeTaps()
    private let sources = RememberingSources()

    private func startedListener() throws -> EventTapMonitor {
        let switcher = InputSourceSwitcher(config: .default, inputSources: sources, postKana: nil)
        let listener = EventTapMonitor(switcher: switcher, access: taps.access)
        try listener.start()
        return listener
    }

    func testAListenerThatIsLetGoWhileItRunsTakesItsTapsWithIt() throws {
        weak var letGo: EventTapMonitor?
        try autoreleasepool {
            let listener = try startedListener()
            letGo = listener
            XCTAssertEqual(taps.all.map(\.isRemoved), [false, false])
        }

        XCTAssertNil(letGo)
        XCTAssertEqual(taps.all.map(\.isRemoved), [true, true])
    }
}
#endif
