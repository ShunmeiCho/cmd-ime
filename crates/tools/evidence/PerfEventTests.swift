#if os(macOS)
import CoreGraphics
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// How long the listener takes over one keyboard event. Plays the key steps of the recorded gesture cases
/// (crates/cmdime-core/tests/vectors/gesture.jsonl, named by CMDIME_VECTORS) into the handler the event tap calls, on the
/// thread the tap is on. Nothing is started: no event tap exists, and choosing a source only sets a variable.
/// perf.py copies this file into the tree to measure, as the only one of its test target.
private enum Listener {
    #if false // the listener before it had a thread of its own; perf.py turns this on for such a tree
    static func make(_ config: SwitcherConfig, _ sources: InputSourceService) -> EventTapMonitor {
        EventTapMonitor(config: config, inputSources: sources)
    }

    @inline(__always)
    static func deliver(_ event: CGEvent, _ type: CGEventType, to listener: EventTapMonitor) {
        switch type {
        case .flagsChanged: _ = listener.handleFlagsChangedForTesting(event)
        case .keyDown: _ = listener.handleKeyDownForTesting(event)
        default: _ = listener.handleKeyUpForTesting(event)
        }
    }

    /// The tap was on the main run loop.
    static func onItsThread(_ work: @escaping () -> Void) { work() }

    /// Lets the switches asked for so far happen.
    static func drain() { RunLoop.main.run(until: Date()) }
    #else
    static func make(_ config: SwitcherConfig, _ sources: InputSourceService) -> EventTapMonitor {
        EventTapMonitor(switcher: InputSourceSwitcher(config: config, inputSources: sources, postKana: nil))
    }

    @inline(__always)
    static func deliver(_ event: CGEvent, _ type: CGEventType, to listener: EventTapMonitor) {
        _ = listener.handle(type, event)
    }

    private final class Work: @unchecked Sendable {
        let run: () -> Void
        init(_ run: @escaping () -> Void) { self.run = run }
    }

    /// The main thread is free meanwhile, as it is in the app.
    static func onItsThread(_ work: @escaping () -> Void) {
        let isDone = DispatchSemaphore(value: 0)
        let handedOver = Work(work)
        let thread = Thread {
            handedOver.run()
            isDone.signal()
        }
        thread.qualityOfService = .userInteractive
        thread.start()
        while isDone.wait(timeout: .now()) == .timedOut { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01)) }
    }

    static func drain() { DispatchQueue.main.sync {} }
    #endif
}

private final class MadeUpSources: InputSourceService, @unchecked Sendable {
    static let all = [
        InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.SCIM.ITABC", localizedName: "Pinyin - Simplified", languages: ["zh-Hans"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", localizedName: "Hiragana", languages: ["ja"], isSelectCapable: true),
    ]
    private let lock = NSLock()
    private var selected = all[0].id
    private(set) var selections = 0

    func listInputSources() throws -> [InputSourceInfo] { Self.all }
    func currentInputSource() throws -> InputSourceInfo? { lock.withLock { Self.all.first { $0.id == selected } } }
    func selectInputSource(id: String) throws {
        lock.withLock {
            selected = id
            selections += 1
        }
    }
}

final class PerfEventTests: XCTestCase {
    private struct Case {
        let config: SwitcherConfig
        let events: [(type: CGEventType, event: CGEvent, at: Double)]
    }

    func testPerfEvent() throws {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["CMDIME_VECTORS"])
        let cases = try String(contentsOfFile: path, encoding: .utf8).split(separator: "\n").dropFirst().compactMap { try Self.read($0) }
        let sources = MadeUpSources()
        var times: [UInt64] = []
        times.reserveCapacity(200_000)

        // The first pass is a warm-up.
        for pass in 0 ..< 3 {
            Listener.onItsThread {
                for one in cases {
                    let listener = Listener.make(one.config, sources)
                    let start = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
                    for (type, event, at) in one.events {
                        event.timestamp = start + UInt64(at * 1e9)
                        let before = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
                        Listener.deliver(event, type, to: listener)
                        let after = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
                        if pass > 0 { times.append(after - before) }
                    }
                    Listener.drain()
                }
            }
        }

        XCTAssertGreaterThan(sources.selections, cases.count / 2, "the triggers were not heard")
        times.sort()
        func rank(_ share: Double) -> Double { Double(times[Int((share * Double(times.count)).rounded(.up)) - 1]) / 1000 }
        print("perf-event {\"p50_us\":\(rank(0.5)),\"p95_us\":\(rank(0.95)),\"max_us\":\(rank(1)),\"events\":\(times.count),"
            + "\"cases\":\(cases.count),\"selections\":\(sources.selections)}")
    }

    /// Nil for a case about something else than keys. Every slot named by a binding gets a source of its own turn.
    private static func read(_ line: Substring) throws -> Case? {
        let whole = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any])
        let input = try XCTUnwrap(whole["input"] as? [String: Any])
        guard input["fn"] as? String == "gesture.replay" else { return nil }
        let given = try XCTUnwrap(input["in"] as? [String: Any])
        let bindings = try XCTUnwrap(given["bindings"] as? [[String: Any]])
        let actions = try bindings.map { try XCTUnwrap($0["action"] as? [String: Any]) }
        // Only these three are in the cases. An action that sends a key must never run here.
        guard actions.allSatisfy({ ["switchInputSource", "toggleSlots", "showIndicator"].contains($0["type"] as? String) }) else { return nil }
        let roles = actions.flatMap { ($0["roles"] as? [String] ?? []) + [$0["role"] as? String].compactMap { $0 } }

        var config = try XCTUnwrap(try JSONSerialization.jsonObject(with: JSONEncoder().encode(SwitcherConfig.default)) as? [String: Any])
        let slots = NSOrderedSet(array: roles).array.compactMap { $0 as? String }
        config["bindings"] = bindings
        config["slots"] = slots.map { ["id": $0, "name": $0, "tintHex": "#4D8CFF"] }
        config["inputSources"] = Dictionary(uniqueKeysWithValues: slots.enumerated().map {
            ($1, ["preferredIDs": [MadeUpSources.all[$0 % 3].id], "languagePrefixes": [], "nameContains": []] as [String: Any])
        })

        let steps = try XCTUnwrap(given["steps"] as? [[String: Any]])
        let events = try steps.compactMap { step -> (CGEventType, CGEvent, Double)? in
            let types: [String: CGEventType] = ["flags": .flagsChanged, "down": .keyDown, "up": .keyUp]
            guard let name = step["step"] as? String, let type = types[name], step["own"] == nil else { return nil }
            let key = try XCTUnwrap(step["key"] as? Int), flags = try XCTUnwrap(step["flags"] as? UInt64)
            let event = try XCTUnwrap(CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(key), keyDown: type != .keyUp))
            event.type = type
            event.flags = CGEventFlags(rawValue: flags)
            if step["repeat"] as? Bool == true { event.setIntegerValueField(.keyboardEventAutorepeat, value: 1) }
            return (type, event, try XCTUnwrap(step["at"] as? Double))
        }
        let written = try JSONSerialization.data(withJSONObject: config)
        return Case(config: try JSONDecoder().decode(SwitcherConfig.self, from: written), events: events)
    }
}
#endif
