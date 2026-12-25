import CoreGraphics
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// What the listener of before the core does when the release of Command goes by unseen while a letter is down.
private final class OneSource: InputSourceService {
    let abc = InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true)
    var selections = 0
    func listInputSources() throws -> [InputSourceInfo] { [abc] }
    func currentInputSource() throws -> InputSourceInfo? { abc }
    func selectInputSource(id: String) throws { selections += 1 }
}

final class OldReleaseTests: XCTestCase {
    func testALetterHeldAcrossAnUnseenRelease() {
        let sources = OneSource()
        let listener = EventTapMonitor(config: .default, inputSources: sources)
        let command = CGEventFlags(rawValue: CGEventFlags.maskCommand.rawValue | 0x8)
        var counts: [Int] = []
        func step(_ type: CGEventType, _ key: CGKeyCode, _ flags: CGEventFlags) {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: key, keyDown: type != .keyUp)!
            event.type = type
            event.flags = flags
            let before = sources.selections
            switch type {
            case .flagsChanged: listener.handleFlagsChangedForTesting(event)
            case .keyDown: listener.handleKeyDownForTesting(event)
            default: listener.handleKeyUpForTesting(event)
            }
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
            counts.append(sources.selections - before)
        }
        step(.keyDown, 0, [])
        step(.flagsChanged, 55, command)
        step(.keyUp, 0, [])
        step(.flagsChanged, 55, command)
        step(.flagsChanged, 55, [])
        print("old-release", counts)
        XCTAssertEqual(counts, [0, 0, 0, 1, 0])
    }
}
