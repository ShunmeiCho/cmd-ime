#if os(macOS)
import CoreGraphics
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

extension CGEventFlags {
    /// Left Command as a keyboard reports it: the modifier, and the bit of the key that holds it.
    static let leftCommand = CGEventFlags(rawValue: CGEventFlags.maskCommand.rawValue | 0x8)
}

/// Stands in for the system's taps: no permission is needed, and keys come only from the test.
final class FakeTaps: @unchecked Sendable {
    private let lock = NSLock()
    private var made: [FakeTap] = []
    /// Where the test says that keys may have gone by unseen.
    let notices = NotificationCenter()
    static let woke = Notification.Name("woke")

    var all: [FakeTap] { lock.withLock { made } }
    var keys: FakeTap { all.last { !$0.isListenOnly }! }
    var pointer: FakeTap { all.last { $0.isListenOnly }! }

    var access: EventTapAccess {
        EventTapAccess(
            isPermitted: { true },
            isCapsLockOn: { false },
            makeTap: { events, isListenOnly, handler in
                let tap = FakeTap(events: events, isListenOnly: isListenOnly, handler: handler)
                self.lock.withLock { self.made.append(tap) }
                return tap
            },
            gapSignals: { [(self.notices, Self.woke)] },
            // A test that expects a key of ours puts its own `post` in the listener.
            post: { XCTFail("key \($0.getIntegerValueField(.keyboardEventKeycode)) was about to be posted for real") }
        )
    }
}

final class FakeTap: EventTap, @unchecked Sendable {
    let events: [CGEventType]
    let isListenOnly: Bool
    private let handler: EventTapAccess.Handler
    private let lock = NSLock()
    private var state = (runLoop: CFRunLoop?.none, isOn: true, isRemoved: false)

    init(events: [CGEventType], isListenOnly: Bool, handler: @escaping EventTapAccess.Handler) {
        self.events = events
        self.isListenOnly = isListenOnly
        self.handler = handler
    }

    var runLoop: CFRunLoop? { lock.withLock { state.runLoop } }
    var isOn: Bool { lock.withLock { state.isOn } }
    var isRemoved: Bool { lock.withLock { state.isRemoved } }

    func add(to runLoop: CFRunLoop) { lock.withLock { state.runLoop = runLoop } }
    func enable(_ isOn: Bool) { lock.withLock { state.isOn = isOn } }
    func remove() { lock.withLock { state.isRemoved = true } }

    /// What became of an event: known once the handler has returned.
    final class Reply: @unchecked Sendable {
        private let isIn = DispatchSemaphore(value: 0)
        private var returned: CGEvent?

        func came(_ returned: CGEvent?) {
            self.returned = returned
            isIn.signal()
        }

        /// Whether the event was let through, nil when nothing came back in time.
        func wait(_ seconds: TimeInterval = 5) -> Bool? {
            isIn.wait(timeout: .now() + seconds) == .success ? returned != nil : nil
        }

        /// What goes on to the app: nil when it is nothing, or when nothing came back in time.
        func event() -> CGEvent? {
            wait() == true ? returned : nil
        }
    }

    /// Hands an event to the handler as the system does: on the tap's run loop, after those sent before.
    @discardableResult
    func send(_ type: CGEventType, _ event: CGEvent) -> Reply {
        let reply = Reply()
        nonisolated(unsafe) let event = event
        let handler = handler
        let runLoop = runLoop!
        CFRunLoopPerformBlock(runLoop, CFRunLoopMode.commonModes.rawValue) {
            reply.came(handler(type, event)?.takeUnretainedValue())
        }
        CFRunLoopWakeUp(runLoop)
        return reply
    }

    @discardableResult
    func press(_ keyCode: Int, flags: CGEventFlags = []) -> Reply {
        send(.keyDown, Self.key(keyCode, flags))
    }

    @discardableResult
    func release(_ keyCode: Int, flags: CGEventFlags = []) -> Reply {
        send(.keyUp, Self.key(keyCode, flags))
    }

    @discardableResult
    func modifier(_ keyCode: Int, flags: CGEventFlags = []) -> Reply {
        send(.flagsChanged, Self.key(keyCode, flags))
    }

    func tapLeftCommand() {
        modifier(55, flags: .leftCommand)
        modifier(55)
    }

    private static func key(_ keyCode: Int, _ flags: CGEventFlags) -> CGEvent {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(keyCode), keyDown: true)!
        event.flags = flags
        return event
    }
}

/// Selecting only remembers the source. Safe from any thread.
final class RememberingSources: InputSourceService, @unchecked Sendable {
    static let abc = InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true)
    static let kana = InputSourceInfo(id: "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", localizedName: "Hiragana", languages: ["ja"], isSelectCapable: true)
    static let pinyin = InputSourceInfo(id: "com.apple.inputmethod.SCIM.ITABC", localizedName: "Pinyin - Simplified", languages: ["zh-Hans"], isSelectCapable: true)

    private let lock = NSLock()
    private let sources: [InputSourceInfo]
    private var selected: [String] = []

    init(_ sources: [InputSourceInfo] = [abc, kana, pinyin]) {
        self.sources = sources
    }

    var selectedIDs: [String] { lock.withLock { selected } }

    func listInputSources() throws -> [InputSourceInfo] { sources }
    /// The system can select a source that this process does not list, and says so.
    func currentInputSource() throws -> InputSourceInfo? {
        selectedIDs.last.map { id in
            sources.first { $0.id == id } ?? InputSourceInfo(id: id, localizedName: id, languages: [], isSelectCapable: true)
        }
    }

    func selectInputSource(id: String) throws { lock.withLock { selected.append(id) } }
}
#endif
