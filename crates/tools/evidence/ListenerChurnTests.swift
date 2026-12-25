#if os(macOS)
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// Listeners made and let go of, many times over. Each has a thread and a run loop that end with it. Evidence only.
private final class NoSources: InputSourceService, @unchecked Sendable {
    func listInputSources() throws -> [InputSourceInfo] { [] }
    func currentInputSource() throws -> InputSourceInfo? { nil }
    func selectInputSource(id: String) throws {}
}

final class ListenerChurnTests: XCTestCase {
    private let times = Int(ProcessInfo.processInfo.environment["CMDIME_CHURN"] ?? "") ?? 20_000

    func testNeverStarted() {
        for _ in 0 ..< times {
            _ = EventTapMonitor(switcher: InputSourceSwitcher(config: .default, inputSources: NoSources(), postKana: nil), access: FakeTaps().access)
        }
        print("churn: never started, \(times) listeners")
    }

    /// As the app does it when the listening is paused and taken up again: one switcher, a new listener each time.
    func testStartedAndStopped() throws {
        let switcher = InputSourceSwitcher(config: .default, inputSources: NoSources(), postKana: nil)
        for _ in 0 ..< times {
            let listener = EventTapMonitor(switcher: switcher, access: FakeTaps().access)
            try listener.start()
            listener.stop()
        }
        print("churn: started and stopped, \(times) listeners")
    }
}
#endif
