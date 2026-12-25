// 手势: what the old event tap does with made-up key, modifier and pointer events, step by step,
// recorded from EventTapMonitor through its test entry points (GestureRun, GestureWorld). Random cases
// come from a fixed seed; the hand-written ones carry their name in "case".

import AppKit
import XCTest
@testable import KeyboardSwitcherCore

final class RecordGesture: XCTestCase {
    private static let seed: UInt64 = 0x4745_5354_5552_4553
    private static let randomCases = 2100
    /// The second random set, whose plans also drop waiting taps.
    private static let dropSeed: UInt64 = 0x4452_4F50_5741_4954
    private static let dropCases = 200
    /// Cuts in the second set, by the same numbering and with the same check as `cuts`.
    private static let dropCuts: [Int: (kept: Int, of: Int)] = [2186: (10, 17)]
    /// Random cases that would run into two of the core's intended changes, by number: how many steps
    /// are kept, and of how many. Each stops before the second change shows, so that a case that comes
    /// out differently does so for one reason.
    private static let cuts: [Int: (kept: Int, of: Int)] = [
        102: (11, 17), 426: (27, 30), 427: (15, 23), 449: (15, 16), 483: (10, 13),
        596: (14, 20), 632: (24, 26), 702: (10, 25), 797: (18, 29), 818: (11, 14),
        949: (12, 25), 959: (8, 30), 966: (11, 12), 1071: (13, 18), 1091: (17, 18),
        1256: (18, 20), 1328: (18, 19),
        1427: (22, 24), 1578: (12, 13), 1634: (28, 37),
        1704: (23, 24), 1987: (17, 26), 2082: (7, 17),
    ]

    func testRecord() throws {
        try requireRecording()
        let recording = Recording(className: "手势", file: "gesture.jsonl", prefix: "gesture",
                                  recorder: "crates/recorder/GestureRecorder.swift", seed: Self.seed)
        let names = GestureCases.record(recording)
        precondition(Set(GestureCases.required).isSubset(of: Set(names)), "a required hand-written case is missing")
        AutoSpaceCases.record(recording)
        var random = Random(seed: Self.seed)
        let wanted = Place.env("CMD_IME_GESTURE_CASES").flatMap(Int.init) ?? Self.randomCases
        var tally: [String: Int] = [:]
        var refused = 0
        while recording.count(of: "random") < wanted {
            var planner = Planner(random: random)
            var (plan, gaps) = planner.plan()
            random = planner.random
            guard var outcome = GestureRun.outcome(of: plan) else {
                refused += 1
                continue
            }
            if let cut = Self.cuts[recording.count(of: "random") + 1] {
                precondition(plan.steps.count == cut.of, "the plans have changed, so the cuts no longer fit")
                plan.steps.removeLast(cut.of - cut.kept)
                gaps.removeLast(cut.of - cut.kept)
                guard let short = GestureRun.outcome(of: plan) else { preconditionFailure("a shortened plan was refused") }
                outcome = short
            }
            outcome.counts.forEach { tally[$0.key, default: 0] += $0.value }
            recording.add("random", "gesture.replay", outcome.input, ok(outcome.answers),
                          extra: ["intervals_ms": .array(gaps.map(J.int))])
        }
        if wanted == Self.randomCases {
            precondition(recording.count(of: "random") >= 2000)
            for key in GestureRun.outcomes {
                precondition(tally[key, default: 0] >= 10, "too few random cases with \(key)")
            }
        }
        GestureCases.recordLostReleases(recording)
        GestureCases.recordDrops(recording)
        let drops = recordDropPlans(recording, wanted: wanted == Self.randomCases ? Self.dropCases : 0)
        recording.save()
        writeTally(tally, refused: refused, drops: drops)
    }

    /// The second random set: plans that also drop waiting taps, from a seed of their own so that the first
    /// set keeps its plans. Cut like the first set, from `dropCuts`.
    private func recordDropPlans(_ recording: Recording, wanted: Int) -> (tally: [String: Int], refused: Int) {
        var random = Random(seed: Self.dropSeed)
        var tally: [String: Int] = [:]
        var refused = 0
        var made = 0
        while made < wanted {
            var planner = Planner(random: random, drops: true)
            var (plan, gaps) = planner.plan()
            random = planner.random
            guard var outcome = GestureRun.outcome(of: plan) else {
                refused += 1
                continue
            }
            if let cut = Self.dropCuts[recording.count(of: "random") + 1] {
                precondition(plan.steps.count == cut.of, "the plans have changed, so the cuts no longer fit")
                plan.steps.removeLast(cut.of - cut.kept)
                gaps.removeLast(cut.of - cut.kept)
                guard let short = GestureRun.outcome(of: plan) else { preconditionFailure("a shortened plan was refused") }
                outcome = short
            }
            outcome.counts.forEach { tally[$0.key, default: 0] += $0.value }
            recording.add("random", "gesture.replay", outcome.input, ok(outcome.answers),
                          extra: ["intervals_ms": .array(gaps.map(J.int))])
            made += 1
        }
        if wanted > 0 {
            for key in ["drop.dropped", "drop.kept"] {
                precondition(tally[key, default: 0] >= 40, "too few dropWaitingTap steps with \(key)")
            }
        }
        return (tally, refused)
    }

    private func writeTally(_ tally: [String: Int], refused: Int, drops: (tally: [String: Int], refused: Int)) {
        guard let folder = Place.env("CMD_IME_EVIDENCE_DIR") else { return }
        var rows = ["outcome\trandom cases"]
        rows += GestureRun.outcomes.map { "\($0)\t\(tally[$0, default: 0])" }
        rows.append("plans refused (a time too near a window)\t\(refused)")
        rows.append("second set (dropWaitingTap), steps by outcome\t")
        rows += (GestureRun.outcomes + GestureRun.dropOutcomes).map { "second set \($0)\t\(drops.tally[$0, default: 0])" }
        rows.append("second set plans refused\t\(drops.refused)")
        rows += GestureRun.stallReasons.map { "plays tried again, all cases: \($0)\t\(GestureRun.stalls[$0, default: 0])" }
        let url = URL(fileURLWithPath: folder).appendingPathComponent("gesture-outcomes.tsv")
        try? Data((rows.joined(separator: "\n") + "\n").utf8).write(to: url)
    }
}

/// Random plans: a few bindings, then phrases a person makes with a keyboard and a mouse.
struct Planner {
    var random: Random
    private var script = Script(strict: false)
    private var board = Board(slots: [], bindings: [])
    private var nextSlot = 0
    private var isCapturing = false
    private var isSpacing = false
    private var idle = 0
    /// Plans of the second set also drop waiting taps. The first set never reads this, so its random
    /// stream, and with it every plan, is the one it always was.
    private let drops: Bool

    init(random: Random, drops: Bool = false) {
        self.random = random
        self.drops = drops
    }

    mutating func plan() -> (Plan, [Int]) {
        board = bindings(count: random.within(1...5), into: Board(slots: [], bindings: []))
        let initial = board
        let autoSpace = random.chance(35)
        isSpacing = autoSpace
        let reader: String? = random.chance(85) ? random.pick(["中", "中", "語", "a", "s", "7", "，", ""]) : nil
        let current: String? = random.chance(90) ? random.pick(GestureWorld.sources).id : nil
        for _ in 0..<random.within(3...9) { phrase() }
        let plan = Plan(board: initial, autoSpace: autoSpace, reader: reader, current: current, steps: script.steps)
        return (plan, script.gaps)
    }

    private mutating func bindings(count: Int, into start: Board) -> Board {
        var next = start
        next.bindings = []
        var hasPeek = false
        var triggers: [KeyTrigger] = []
        while triggers.count < count {
            let trigger = !triggers.isEmpty && random.chance(20) ? random.pick(triggers) : GestureWorld.trigger(&random)
            triggers.append(trigger)
            // The same key's other gesture, so single taps wait for a second one.
            if trigger.kind == .oneShotModifier, random.chance(45) {
                var other = trigger
                other.gesture = trigger.gesture == .tap ? .doubleTap : .tap
                triggers.append(other)
            }
        }
        for trigger in triggers {
            let isEnabled = random.chance(90)
            let roll = random.below(100)
            if roll < 15, !hasPeek {
                hasPeek = true
                next.bindings.append(KeyBinding(trigger: trigger, action: .showIndicator, enabled: isEnabled))
            } else if roll < 35 {
                let first = slot(&next)
                let second = slot(&next)
                next.bindings.append(KeyBinding(trigger: trigger, action: .toggleSlots(first, second), enabled: isEnabled))
            } else {
                next.bindings.append(KeyBinding(trigger: trigger, action: .switchInputSource(slot(&next)), enabled: isEnabled))
            }
        }
        return next
    }

    private mutating func slot(_ board: inout Board) -> InputRole {
        nextSlot += 1
        let id = "s\(nextSlot)"
        board.slots.append(Slot(id: id, source: random.pick(GestureWorld.sources).id))
        return InputRole(rawValue: id)
    }

    private mutating func phrase() {
        if drops, random.chance(35) {
            dropWaiting()
            return
        }
        switch random.below(100) {
        case 0..<24: tap(modifier())
        case 24..<36: doubleTap(doubleTapKey())
        case 36..<48: chord(repeats: 0)
        case 48..<52: chord(repeats: random.within(1...3))
        case 52..<57: twoModifiers()
        case 57..<66: type()
        case 66..<69:
            // The first reading only seeds what Caps Lock is, so press it twice.
            script.caps(random.chance(80) ? !script.capsOn : script.capsOn, after: gap())
            script.caps(random.chance(80) ? !script.capsOn : script.capsOn, after: gap())
        case 69..<71: script.fn(!script.fnHeld, after: gap())
        case 71..<75: script.act(pointer(), after: gap())
        case 75..<79: capture(after: gap())
        case 79..<83: update(after: gap())
        case 83..<85: script.act(.stop, after: gap())
        case 85..<87: script.act(.tapReenabled(byUser: random.chance(50)), after: gap())
        case 87..<90: own()
        case 90..<94: interrupted()
        case 94..<97: doubleTapAcrossUpdate()
        default: idle += random.within(392...1400)
        }
    }

    private mutating func gap() -> Int {
        let wait = idle
        idle = 0
        switch random.below(100) {
        case 0..<8: return wait
        case 8..<60: return wait + random.within(5...160)
        case 60..<72: return wait + random.within(262...308)
        case 72..<90: return wait + random.within(392...755)
        default: return wait + random.within(842...1400)
        }
    }

    private mutating func short() -> Int {
        random.within(5...170)
    }

    private mutating func hold() -> Int {
        switch random.below(100) {
        case 0..<72: return random.within(20...170)
        case 72..<88: return random.within(262...755)
        default: return random.within(842...1300)
        }
    }

    /// A modifier key not held now, most often one the bindings use.
    private mutating func modifier() -> Int {
        let inUse = Set(board.bindings.flatMap { GestureWorld.modifierKeys(of: $0.trigger) }).sorted()
        let free = GestureWorld.modifierKeys.filter { !script.held.contains($0) }
        let preferred = inUse.filter { !script.held.contains($0) }
        if random.chance(75), !preferred.isEmpty { return random.pick(preferred) }
        return free.isEmpty ? 55 : random.pick(free)
    }

    private mutating func someKey() -> Int {
        let chords = board.bindings.map(\.trigger).filter { $0.kind == .keyPress }.map(\.keyCode)
        return random.chance(60) && !chords.isEmpty ? random.pick(chords) : random.pick(GestureWorld.typingKeys)
    }

    private mutating func tap(_ key: Int) {
        script.press(key, after: gap(), dropping: random.chance(12))
        script.release(key, after: hold(), dropping: random.chance(12))
        // With auto space on, the next thing typed is often a letter or a digit.
        if isSpacing, random.chance(50) {
            let letter = random.pick([0, 45, 4, 18, 11])
            script.down(letter, after: random.chance(70) ? short() : gap())
            script.up(letter, after: short())
        }
    }

    /// The settings change between the two taps of a double tap.
    private mutating func doubleTapAcrossUpdate() {
        let key = doubleTapKey()
        tap(key)
        board.tweak += 1
        script.act(.update(board), after: short())
        script.press(key, after: short())
        script.release(key, after: random.within(20...170))
    }

    /// A modifier key not held now, most often one with a double tap bound.
    private mutating func doubleTapKey() -> Int {
        let bound = board.bindings.map(\.trigger).filter { $0.kind == .oneShotModifier && $0.gesture == .doubleTap }.map(\.keyCode)
        let free = Set(bound).sorted().filter { !script.held.contains($0) && GestureWorld.bits[$0] != nil }
        return random.chance(70) && !free.isEmpty ? random.pick(free) : modifier()
    }

    private mutating func doubleTap(_ key: Int) {
        tap(key)
        script.press(key, after: random.chance(75) ? short() : random.within(262...308))
        script.release(key, after: random.within(20...170))
    }

    /// The modifier keys and the key of a chord, and the flags that come without a key of their own.
    private mutating func someChord() -> (keys: [Int], key: Int, extra: UInt64) {
        let chords = board.bindings.map(\.trigger).filter { $0.kind == .keyPress }
        guard random.chance(75), !chords.isEmpty else {
            let keys = Array(random.some([55, 54, 56, 59, 58, 61], percent: 20).prefix(2))
            return (keys, random.pick(GestureWorld.typingKeys), 0)
        }
        let trigger = random.pick(chords)
        var keys: [Int] = []
        var extra: UInt64 = 0
        for modifier in trigger.modifiers {
            let both = GestureWorld.keys(of: modifier)
            if both.isEmpty || random.chance(15) {
                // Fn and Caps Lock, or a remapper that posts the flag alone.
                extra |= GestureWorld.flag(of: modifier)
            } else if let side = trigger.modifierSides[modifier] {
                keys.append(side == .left ? both[0] : both[1])
            } else {
                keys.append(random.pick(both))
            }
        }
        return (keys, trigger.keyCode, extra)
    }

    private mutating func chord(repeats: Int) {
        let (keys, key, extra) = someChord()
        for (number, modifier) in keys.enumerated() {
            script.press(modifier, after: number == 0 ? gap() : short(), dropping: random.chance(10))
        }
        script.down(key, after: keys.isEmpty ? gap() : short(), extra: extra)
        var isLifted = false
        for _ in 0..<repeats {
            if !isLifted, !keys.isEmpty, random.chance(30) {
                for modifier in keys.reversed() { script.release(modifier, after: short()) }
                isLifted = true
            }
            script.down(key, after: random.within(30...90), extra: isLifted ? 0 : extra, isRepeat: true)
        }
        script.up(key, after: short(), extra: isLifted ? 0 : extra)
        if !isLifted {
            for modifier in random.chance(50) ? keys : keys.reversed() { script.release(modifier, after: short()) }
        }
    }

    private mutating func twoModifiers() {
        let first = modifier()
        script.press(first, after: gap())
        let second = modifier()
        script.press(second, after: short())
        if random.chance(50) {
            script.release(second, after: short())
            script.release(first, after: short())
        } else {
            script.release(first, after: short(), wholeFamily: random.chance(15))
            if script.held.contains(second) { script.release(second, after: short()) }
        }
    }

    private mutating func type() {
        let key = someKey()
        let extra: UInt64 = random.chance(15)
            ? random.pick([GestureWorld.command, GestureWorld.shift, GestureWorld.control | GestureWorld.option, GestureWorld.fn]) : 0
        let typed: String? = random.chance(6) ? random.pick(["ab", "中", "\u{1F600}", "é", ""]) : nil
        script.down(key, after: gap(), typed: typed, extra: extra)
        script.up(key, after: short(), extra: extra)
    }

    private mutating func pointer() -> Act {
        random.chance(60) ? .click(local: random.chance(30)) : .scroll(local: random.chance(30))
    }

    private mutating func capture(after gap: Int) {
        if random.chance(90) { isCapturing.toggle() }
        script.act(.capture(isCapturing), after: gap)
    }

    private mutating func update(after gap: Int) {
        var next = board
        switch random.below(100) {
        case 0..<35: next = bindings(count: random.within(1...4), into: next)
        case 35..<50: break
        case 50..<70: next.tweak += 1
        case 70..<90:
            if !next.bindings.isEmpty { next.bindings[random.below(next.bindings.count)].enabled.toggle() }
        default: _ = slot(&next)
        }
        board = next
        script.act(.update(next), after: gap)
    }

    private mutating func own() {
        if random.chance(70) {
            let key = someKey()
            let extra = random.chance(30) ? GestureWorld.command : 0
            script.down(key, after: gap(), extra: extra, own: true)
            script.up(key, after: short(), extra: extra, own: true)
        } else {
            let key = modifier()
            script.press(key, after: gap(), own: true)
            script.release(key, after: hold(), own: true)
        }
    }

    /// Most often a tap that waits for a second one, then a launcher panel closing, with another modifier
    /// down now and then, and the same key tapped again after it now and then.
    private mutating func dropWaiting() {
        let key = doubleTapKey()
        if random.chance(75) {
            script.press(key, after: gap())
            script.release(key, after: random.within(20...170))
        }
        let others = GestureWorld.modifierKeys.filter { $0 != key && !script.held.contains($0) }
        let other: Int? = random.chance(20) && !others.isEmpty ? random.pick(others) : nil
        if let other { script.press(other, after: short()) }
        let (madeSince, before) = dropWindow()
        script.act(.dropWaitingTap(madeSince: madeSince, before: before), after: short())
        if let other { script.release(other, after: random.within(20...170)) }
        if random.chance(40), !script.held.contains(key) {
            script.press(key, after: short())
            script.release(key, after: random.within(20...170))
        }
    }

    /// A window cut from around the times of the last three steps, on them, a millisecond off them, or
    /// further off, so that a waiting tap falls inside it, on either edge and outside it.
    private mutating func dropWindow() -> (Int, Int) {
        let recent = script.steps.suffix(3).map(\.at)
        if recent.isEmpty || random.chance(12) { return (0, script.t + random.within(1...1000)) }
        let edges = recent.flatMap { [max(0, $0 - 60), max(0, $0 - 1), $0, $0 + 1, $0 + 60] }
        let first = random.pick(edges)
        let second = random.pick(edges)
        return (min(first, second), max(first, second))
    }

    /// Something happens while a modifier is held.
    private mutating func interrupted() {
        let key = modifier()
        script.press(key, after: gap())
        switch random.below(7) {
        case 0: script.act(pointer(), after: short())
        case 1: capture(after: short())
        case 2: script.act(.tapReenabled(byUser: random.chance(50)), after: short())
        case 3: update(after: short())
        case 4: script.act(.stop, after: short())
        case 5:
            let other = random.pick(GestureWorld.typingKeys)
            script.down(other, after: short())
            script.up(other, after: short())
        default:
            // The settings change between the two taps of a double tap.
            script.release(key, after: short())
            update(after: short())
            script.press(key, after: short())
        }
        if script.held.contains(key) { script.release(key, after: hold()) }
    }
}
