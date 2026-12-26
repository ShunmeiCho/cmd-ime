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

    /// Command is held, a scroll comes in as macOS would hand it over, and Command goes up.
    func testAScrollGoesOnToTheAppAndMakesTheHeldCommandNoTap() throws {
        let listener = try startedListener()
        defer { listener.stop() }
        XCTAssertTrue(taps.pointer.events.contains(.scrollWheel))

        // How far the wheel turned, nil for no scroll at all.
        for (turned, selected) in [(Int32?.none, 1), (0, 2), (4, 2), (-4, 2)] {
            XCTAssertEqual(taps.keys.modifier(55, flags: .leftCommand).wait(), true)
            if let turned {
                XCTAssertTrue(taps.pointer.isOn)
                let scroll = CGEvent(
                    scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: turned, wheel2: 0, wheel3: 0
                )!
                XCTAssertEqual(taps.pointer.send(.scrollWheel, scroll).wait(), true, "a scroll of \(turned) is let through")
            }
            XCTAssertEqual(taps.keys.modifier(55).wait(), true)
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
            XCTAssertEqual(sources.selectedIDs.count, selected, "after a scroll of \(turned.map(String.init) ?? "nothing")")
        }
    }
}
#endif
