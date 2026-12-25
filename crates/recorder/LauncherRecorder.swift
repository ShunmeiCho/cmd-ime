// 规则, launcher.replay: whether a launcher panel shows, recorded from LauncherPresence read by read. Each
// step is a timed read or a look made for a trigger; each answer says whether the panel changed, which
// launcher shows, and after which read the last change came. Added after the first recordings, so these
// cases go last in the file.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

enum LauncherCases {
    private static let seed: UInt64 = 0x4C41_554E_4348_4552
    private static let randomCases = 200

    private enum Step {
        case read(LauncherPresence.Read, at: TimeInterval, endedAt: TimeInterval?)
        case look(LauncherPresence.Read, pressedAt: TimeInterval, begunAt: TimeInterval, endedAt: TimeInterval)
    }

    static func record(_ recording: Recording) {
        recordTests(recording)
        recordEdges(recording)
        var random = Random(seed: seed)
        for _ in 0..<randomCases {
            add(recording, "random", steps: randomSteps(&random))
        }
    }

    private static func add(_ recording: Recording, _ kind: String, steps: [Step], name: String? = nil, note: String? = nil) {
        var presence = LauncherPresence()
        var inputs: [J] = []
        var answers: [J] = []
        for step in steps {
            let changed: Bool
            switch step {
            case let .read(read, at, endedAt):
                changed = presence.record(read, at: at, endedAt: endedAt)
                inputs.append(obj(["step": "read", "read": readJSON(read), "at": .double(at), "endedAt": endedAt.map(J.double) ?? .null]))
            case let .look(read, pressedAt, begunAt, endedAt):
                changed = presence.recordLook(read, pressedAt: pressedAt, begunAt: begunAt, endedAt: endedAt)
                inputs.append(obj(["step": "look", "read": readJSON(read), "pressedAt": .double(pressedAt), "begunAt": .double(begunAt),
                                   "endedAt": .double(endedAt)]))
            }
            answers.append(obj(["changed": .bool(changed), "launcher": presence.launcherPID.map { .int(Int($0)) } ?? .null,
                                "changedAfter": presence.changedAfter.map(J.double) ?? .null]))
        }
        var extra: [String: J] = [:]
        if let name { extra["case"] = .string(name) }
        if let note { extra["note"] = .string(note) }
        recording.add(kind, "launcher.replay", obj(["steps": .array(inputs)]), ok(.array(answers)), extra: extra)
    }

    private static func readJSON(_ read: LauncherPresence.Read) -> J {
        switch read {
        case let .launcher(pid): obj(["kind": "launcher", "pid": .int(Int(pid))])
        case .other: obj(["kind": "other"])
        case .failed: obj(["kind": "failed"])
        }
    }

    // MARK: The tests of LauncherPresence in LauncherCatalogTests, step for step

    private static func recordTests(_ recording: Recording) {
        let tests = "LauncherPresenceTests."
        add(recording, "manual", steps: [.read(.launcher(29), at: 0, endedAt: nil), .read(.launcher(29), at: 0, endedAt: nil),
                                         .read(.other, at: 0, endedAt: nil)],
            name: tests + "showsAndHides")
        add(recording, "manual", steps: [.read(.launcher(29), at: 0, endedAt: nil), .read(.failed, at: 0, endedAt: nil),
                                         .read(.failed, at: 0, endedAt: nil)],
            name: tests + "oneFailureDoesNotFlap")
        add(recording, "manual", steps: [.read(.launcher(29), at: 0, endedAt: nil), .read(.failed, at: 0, endedAt: nil),
                                         .read(.launcher(29), at: 0, endedAt: nil), .read(.failed, at: 0, endedAt: nil)],
            name: tests + "goodReadResetsFailures")
        add(recording, "manual", steps: [1.0, 2.0].map { Step.read(.other, at: $0, endedAt: nil) } + [
            .read(.failed, at: 3, endedAt: nil), .read(.launcher(29), at: 4, endedAt: nil), .read(.launcher(29), at: 5, endedAt: nil),
            .read(.failed, at: 6, endedAt: nil), .read(.failed, at: 7, endedAt: nil),
        ], name: tests + "datesAChange")
        let looks: [(LauncherPresence.Read, TimeInterval)] = [(.other, 1.055), (.failed, 1.055), (.other, 1.075)]
        for (read, endedAt) in looks {
            add(recording, "manual", steps: [.read(.other, at: 1, endedAt: nil),
                                             .look(read, pressedAt: 1.05, begunAt: 1.051, endedAt: endedAt),
                                             .read(.launcher(29), at: 1.1, endedAt: nil)],
                name: tests + "looksAtAPress", note: "a look that reads \(name(of: read)) and ends at \(endedAt)")
        }
        for endedAt in [1.055, 1.075] {
            add(recording, "manual", steps: [.read(.other, at: 1, endedAt: nil),
                                             .look(.launcher(29), pressedAt: 1.05, begunAt: 1.051, endedAt: endedAt)],
                name: tests + "looksAtAPress", note: "a look that finds the launcher itself and ends at \(endedAt)")
        }
        add(recording, "manual", steps: [.read(.other, at: 1, endedAt: 1.001), .read(.launcher(29), at: 1.1, endedAt: 1.19),
                                         .read(.other, at: 1.2, endedAt: 1.201)],
            name: tests + "slowReads")
        add(recording, "manual", steps: [.read(.launcher(29), at: 1, endedAt: nil)] + [1.01, 1.02, 1.03].map { (time: TimeInterval) -> Step in
            .look(.failed, pressedAt: time, begunAt: time, endedAt: time)
        }, name: tests + "failedLooksHideNothing")
        add(recording, "manual", steps: [.read(.launcher(29), at: 1, endedAt: nil)], name: tests + "firstReadHasNoEarlierOne")
        add(recording, "manual", steps: [.read(.launcher(29), at: 0, endedAt: nil), .read(.launcher(719), at: 0, endedAt: nil)],
            name: tests + "switchesLaunchers")
    }

    private static func name(of read: LauncherPresence.Read) -> String {
        switch read {
        case .launcher: "a launcher"
        case .other: "another app"
        case .failed: "nothing (failed)"
        }
    }

    /// The edges of maximumLookDelay. 0.02 - 0 is exactly 0.02 in binary as well, which 1.02 - 1 is not.
    private static func recordEdges(_ recording: Recording) {
        precondition(LauncherPresence.maximumLookDelay == 0.02, "the look delay is not the one these cases are made for")
        add(recording, "manual", steps: [.read(.other, at: 0, endedAt: nil),
                                         .look(.launcher(29), pressedAt: 0, begunAt: 0.001, endedAt: 0.02)],
            name: "a look that takes exactly 0.02 s", note: "it ends 0.02 s after the press: still in time, the change is dated")
        add(recording, "manual", steps: [.read(.other, at: 0, endedAt: nil),
                                         .look(.launcher(29), pressedAt: 0, begunAt: 0.001, endedAt: 0.0201)],
            name: "a look that takes longer than 0.02 s", note: "it ends 0.0201 s after the press: late, the change it finds has no date")
        add(recording, "manual", steps: [.read(.launcher(29), at: 0, endedAt: nil), .read(.failed, at: 0.1, endedAt: nil),
                                         .look(.failed, pressedAt: 0.2, begunAt: 0.201, endedAt: 0.205),
                                         .read(.failed, at: 0.3, endedAt: nil)],
            name: "a failed look", note: "between two failed reads: it does not count towards hiding, but the change after it has no date")
        add(recording, "manual", steps: [.read(.other, at: 0, endedAt: 0.001), .read(.launcher(29), at: 0.5, endedAt: 0.53),
                                         .read(.other, at: 0.6, endedAt: 0.601)],
            name: "a read that takes longer than 0.02 s", note: "0.03 s: the change it finds has no date, the next change is dated by it")
    }

    // MARK: Random reads and looks

    /// Times in whole milliseconds; every duration stays at least 5 ms away from maximumLookDelay, whose
    /// edges the hand-written cases cover.
    private static func randomSteps(_ random: inout Random) -> [Step] {
        var steps: [Step] = []
        var now = random.within(0...2000)
        for _ in 0..<random.within(2...12) {
            now += random.chance(30) ? random.within(1...40) : random.within(41...1500)
            let read = randomRead(&random)
            if random.chance(65) {
                let endedAt: Int? = random.chance(30) ? nil : now + duration(&random)
                steps.append(.read(read, at: seconds(now), endedAt: endedAt.map(seconds)))
            } else {
                let begun = now + random.within(0...4)
                let ended = max(begun, now + duration(&random))
                steps.append(.look(read, pressedAt: seconds(now), begunAt: seconds(begun), endedAt: seconds(ended)))
                now = ended
            }
        }
        return steps
    }

    private static func randomRead(_ random: inout Random) -> LauncherPresence.Read {
        switch random.below(100) {
        case 0..<40: .launcher(random.pick([29, 29, 719]))
        case 40..<75: .other
        default: .failed
        }
    }

    private static func duration(_ random: inout Random) -> Int {
        random.chance(60) ? random.within(0...15) : random.within(25...90)
    }

    private static func seconds(_ milliseconds: Int) -> TimeInterval {
        Double(milliseconds) / 1000
    }
}
