// The made-up world of the 手势 recorder: settings whose every binding leads to slots of its own,
// synthetic key and pointer events, plans of timed steps, and the run that plays a plan into the old
// EventTapMonitor. The monitor is never started: no event tap exists, auto space and the Kana key post
// to stand-ins, and selecting a source only tells a stand-in which one it is.

import AppKit
import XCTest
@testable import KeyboardSwitcherCore

struct Slot {
    let id: String
    let source: String
}

/// Slots and bindings. Each switch binding has a slot of its own and each toggle two, so the slot a
/// switch reports names the binding; at most one binding peeks.
struct Board {
    var slots: [Slot]
    var bindings: [KeyBinding]
    /// Bumped to change the slots' preferences and nothing else.
    var tweak = 0
}

enum Edge {
    case press, release, other
}

enum Act {
    case flags(key: Int, flags: UInt64, edge: Edge, own: Bool)
    case down(key: Int, flags: UInt64, typed: String, isRepeat: Bool, own: Bool)
    case up(key: Int, flags: UInt64, own: Bool)
    case click(local: Bool)
    case scroll(local: Bool)
    case capture(Bool)
    case stop
    case tapReenabled(byUser: Bool)
    case update(Board)
    /// Lets a caret read that was held back finish; nothing reaches the core.
    case releaseRead
    /// A launcher panel closed: drops a tap that waits for a second one when it was made at or after
    /// madeSince and before before (milliseconds on the plan's clock).
    case dropWaitingTap(madeSince: Int, before: Int)
}

struct Step {
    let at: Int
    let act: Act
    /// The main queue does not run after this step, so its switch is still on its way at the next one.
    var holdsDrain = false
}

struct Plan {
    var board: Board
    var autoSpace = false
    var reader: String?
    var holdsRead = false
    var current: String?
    var steps: [Step] = []
}

enum GestureWorld {
    static let caps = CGEventFlags.maskAlphaShift.rawValue
    static let shift = CGEventFlags.maskShift.rawValue
    static let control = CGEventFlags.maskControl.rawValue
    static let option = CGEventFlags.maskAlternate.rawValue
    static let command = CGEventFlags.maskCommand.rawValue
    static let fn = CGEventFlags.maskSecondaryFn.rawValue

    /// The modifier flag of each modifier key and its device bit (IOLLEvent.h).
    static let bits: [Int: (flag: UInt64, device: UInt64)] = [
        55: (command, 0x8), 54: (command, 0x10), 58: (option, 0x20), 61: (option, 0x40),
        59: (control, 0x1), 62: (control, 0x2000), 56: (shift, 0x2), 60: (shift, 0x4),
    ]
    static let modifierKeys = [55, 54, 58, 61, 59, 62, 56, 60]
    static let typingKeys = [0, 38, 40, 49, 18, 4, 45, 43, 12, 11, 96, 36]
    static let oneShotNames = ["left-command", "right-command", "left-option", "right-option", "left-control", "right-control",
                               "left-shift", "right-shift"]
    static let chordModifiers = ["", "cmd+", "left-cmd+", "right-cmd+", "shift+", "left-shift+", "ctrl+", "right-ctrl+", "option+",
                                 "left-option+", "cmd+shift+", "left-cmd+right-shift+", "fn+", "ctrl+option+", "capslock+"]
    static let chordKeys = ["j", "a", "space", "1", "k"]

    static let abc = "com.apple.keylayout.ABC"
    static let us = "com.apple.keylayout.US"
    static let pinyin = "com.apple.inputmethod.SCIM.ITABC"
    static let hiragana = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"
    /// Apple's own sources only: none of them takes the Kana prelude, which waits on the real clock.
    static let sources: [InputSourceInfo] = [
        InputSourceInfo(id: abc, localizedName: "ABC", languages: ["en"], isSelectCapable: true),
        InputSourceInfo(id: us, localizedName: "U.S.", languages: ["en"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.keylayout.British", localizedName: "British", languages: ["en-GB"], isSelectCapable: true),
        InputSourceInfo(id: pinyin, localizedName: "Pinyin - Simplified", languages: ["zh-Hans"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.TCIM.Zhuyin", localizedName: "Zhuyin - Traditional", languages: ["zh-Hant"],
                        isSelectCapable: true),
        InputSourceInfo(id: hiragana, localizedName: "Hiragana", languages: ["ja"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.Korean.2SetKorean", localizedName: "2-Set Korean", languages: ["ko"],
                        isSelectCapable: true),
        InputSourceInfo(id: "com.apple.keylayout.Vietnamese", localizedName: "Vietnamese", languages: ["vi"], isSelectCapable: true),
    ]

    /// The settings as a settings file gives them: through Swift's encoder and decoder.
    static func config(_ board: Board, autoSpace: Bool) -> SwitcherConfig {
        var config = SwitcherConfig.default
        config.slots = board.slots.map {
            SwitchSlot(id: InputRole(rawValue: $0.id), name: $0.id.uppercased(), tintHex: SlotPalette.colors[0])
        }
        var preferences: [String: RoleInputSourcePreference] = [:]
        for slot in board.slots {
            let extra = board.tweak > 0 ? ["com.example.gone.\(board.tweak)"] : []
            preferences[slot.id] = RoleInputSourcePreference(preferredIDs: [slot.source] + extra)
        }
        config.inputSources = preferences
        config.bindings = board.bindings
        config.autoSpaceBetweenChineseAndEnglish = autoSpace
        return roundTrip(config).0
    }

    static func parse(_ text: String) -> KeyTrigger {
        guard let trigger = try? ShortcutParser.parse(text) else { preconditionFailure("the old parser refuses \(text)") }
        return trigger
    }

    static func doubleTap(_ text: String) -> KeyTrigger {
        var trigger = parse(text)
        trigger.gesture = .doubleTap
        return trigger
    }

    static func trigger(_ random: inout Random) -> KeyTrigger {
        let roll = random.below(100)
        if roll < 58 {
            var trigger = parse(random.pick(oneShotNames))
            if random.chance(35) { trigger.gesture = .doubleTap }
            return trigger
        }
        if roll < 96 {
            var trigger = parse(random.pick(chordModifiers) + random.pick(chordKeys))
            if random.chance(5) { trigger.gesture = .doubleTap }
            return trigger
        }
        return odd(&random)
    }

    /// A one-shot trigger the parser never makes, as a hand-edited settings file can hold it.
    static func odd(_ random: inout Random) -> KeyTrigger {
        var trigger = parse(random.pick(oneShotNames))
        switch random.below(3) {
        case 0: trigger.keyName = random.pick(oneShotNames.filter { $0 != trigger.keyName })
        case 1: trigger.modifiers = [random.pick([Modifier.command, .shift, .option])]
        default: trigger.modifierSides = [.command: .left]
        }
        return roundTrip(trigger).0
    }

    static func flag(of modifier: Modifier) -> UInt64 {
        switch modifier {
        case .command: command
        case .option: option
        case .control: control
        case .shift: shift
        case .fn: fn
        case .capsLock: caps
        }
    }

    /// The left and the right key of a modifier that has two.
    static func keys(of modifier: Modifier) -> [Int] {
        switch modifier {
        case .command: [55, 54]
        case .option: [58, 61]
        case .control: [59, 62]
        case .shift: [56, 60]
        case .fn, .capsLock: []
        }
    }

    /// The modifier keys a trigger can be pressed with.
    static func modifierKeys(of trigger: KeyTrigger) -> [Int] {
        if trigger.kind == .oneShotModifier { return bits[trigger.keyCode] == nil ? [] : [trigger.keyCode] }
        return trigger.modifiers.flatMap { modifier -> [Int] in
            let both = keys(of: modifier)
            guard let side = trigger.modifierSides[modifier], both.count == 2 else { return both }
            return [side == .left ? both[0] : both[1]]
        }
    }

    /// A key event with every field the old build reads set here, so nothing comes from the live
    /// keyboard layout.
    static func event(_ key: Int, down: Bool, flags: UInt64, typed: String, isRepeat: Bool, own: Bool,
                      type: CGEventType? = nil) -> CGEvent {
        guard let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(key), keyDown: down) else {
            preconditionFailure("no key event")
        }
        if let type { event.type = type }
        event.flags = CGEventFlags(rawValue: flags)
        var units = Array(typed.utf16)
        precondition(units.count <= 4, "the old build reads at most four UTF-16 units")
        event.keyboardSetUnicodeString(stringLength: units.count, unicodeString: &units)
        event.setIntegerValueField(.keyboardEventAutorepeat, value: isRepeat ? 1 : 0)
        // Written only when set: a copy of an event whose field was ever written keeps the old value,
        // and auto space marks a copy.
        if own { event.setIntegerValueField(.eventSourceUserData, value: EventTapMonitor.syntheticEventMarker) }
        precondition(EventTapMonitor.isOwnSyntheticEvent(event) == own, "the event is marked otherwise than was set")
        precondition(event.flags.rawValue == flags, "the event carries other flags than were set")
        precondition(characters(of: event) == typed, "the event types something else than was set")
        return event
    }

    static func characters(of event: CGEvent) -> String {
        var length = 0
        var buffer = [UniChar](repeating: 0, count: 4)
        event.keyboardGetUnicodeString(maxStringLength: 4, actualStringLength: &length, unicodeString: &buffer)
        return String(utf16CodeUnits: buffer, count: length)
    }

    static func click() -> NSEvent {
        guard let event = NSEvent.mouseEvent(with: .leftMouseDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0,
                                             context: nil, eventNumber: 0, clickCount: 1, pressure: 0) else {
            preconditionFailure("no click")
        }
        return event
    }

    /// A scroll the user is making: some distance and no momentum, which is what cancels a tap.
    static func scroll() -> NSEvent {
        guard let cgEvent = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: 5, wheel2: 0, wheel3: 0),
              let event = NSEvent(cgEvent: cgEvent) else {
            preconditionFailure("no scroll")
        }
        precondition(EventTapMonitor.cancelsOneShot(event), "the scroll would not count")
        return event
    }
}

/// Builds the timed steps of a plan. Every gap, every hold and every time since the last modifier
/// release stays at least 40 ms away from the three windows, so no clock jitter can flip a result.
struct Script {
    static let windows = [220, 350, 800]

    private(set) var steps: [Step] = []
    private(set) var gaps: [Int] = []
    private(set) var t = 0
    private(set) var held: [Int] = []
    private(set) var capsOn = false
    private(set) var fnHeld = false
    private var pressedAt: [Int: Int] = [:]
    private var lastRelease: Int?
    private let isStrict: Bool

    init(strict: Bool) {
        isStrict = strict
    }

    static func isNear(_ duration: Int) -> Bool {
        windows.contains { abs(duration - $0) < 40 }
    }

    func flags(dropping: Bool = false) -> UInt64 {
        var result: UInt64 = 0
        for key in held {
            guard let bits = GestureWorld.bits[key] else { continue }
            result |= bits.flag | (dropping ? 0 : bits.device)
        }
        if capsOn { result |= GestureWorld.caps }
        if fnHeld { result |= GestureWorld.fn }
        return result
    }

    private func isClear(_ gap: Int, edge: Edge, key: Int?) -> Bool {
        let time = t + gap
        if Self.isNear(gap) { return false }
        // A rough guard against the window of the last release; the run checks the real one.
        if !isStrict, let lastRelease, Self.isNear(time - lastRelease) { return false }
        // A hold is only ever compared with the longest tap.
        if edge == .release, let key, let press = pressedAt[key], abs(time - press - 800) < 40 { return false }
        return true
    }

    mutating func add(_ act: Act, after wanted: Int, edge: Edge = .other, key: Int? = nil, holdsDrain: Bool = false) {
        var gap = wanted
        while !isClear(gap, edge: edge, key: key) { gap += 41 }
        precondition(!isStrict || gap == wanted, "the hand-written gap of \(wanted) ms at \(t) ms is too near a window")
        t += gap
        gaps.append(gap)
        steps.append(Step(at: t, act: act, holdsDrain: holdsDrain))
        if edge == .release { lastRelease = t }
        if edge == .press, let key { pressedAt[key] = t }
    }

    mutating func press(_ key: Int, after gap: Int, dropping: Bool = false, own: Bool = false) {
        held.append(key)
        add(.flags(key: key, flags: flags(dropping: dropping), edge: .press, own: own), after: gap, edge: .press, key: key)
    }

    /// wholeFamily: the event says every key of the modifier is up, though the other one still is down.
    mutating func release(_ key: Int, after gap: Int, dropping: Bool = false, wholeFamily: Bool = false, own: Bool = false,
                          holdsDrain: Bool = false) {
        held.removeAll { $0 == key }
        if wholeFamily, let flag = GestureWorld.bits[key]?.flag {
            held.removeAll { GestureWorld.bits[$0]?.flag == flag }
        }
        add(.flags(key: key, flags: flags(dropping: dropping), edge: .release, own: own), after: gap, edge: .release, key: key,
            holdsDrain: holdsDrain)
    }

    /// The key goes up, but its flags event never comes: no step, and the next event shows the key up.
    mutating func lose(_ key: Int) {
        held.removeAll { $0 == key }
    }

    mutating func tap(_ key: Int, after gap: Int = 0, hold: Int = 60) {
        press(key, after: gap)
        release(key, after: hold)
    }

    mutating func down(_ key: Int, after gap: Int, typed: String? = nil, extra: UInt64 = 0, isRepeat: Bool = false, own: Bool = false) {
        let bits = flags() | extra
        add(.down(key: key, flags: bits, typed: typed ?? Self.typed(key, bits), isRepeat: isRepeat, own: own), after: gap)
    }

    mutating func up(_ key: Int, after gap: Int, extra: UInt64 = 0, own: Bool = false) {
        add(.up(key: key, flags: flags() | extra, own: own), after: gap)
    }

    mutating func caps(_ isOn: Bool, after gap: Int) {
        capsOn = isOn
        add(.flags(key: 57, flags: flags(), edge: .other, own: false), after: gap)
    }

    mutating func fn(_ isDown: Bool, after gap: Int) {
        fnHeld = isDown
        add(.flags(key: 63, flags: flags(), edge: .other, own: false), after: gap)
    }

    mutating func act(_ act: Act, after gap: Int) {
        add(act, after: gap)
    }

    static let typedOf: [Int: String] = [0: "a", 38: "j", 40: "k", 49: " ", 18: "1", 4: "h", 45: "n", 43: ",", 12: "q", 11: "b",
                                         96: "", 36: "\r"]

    static func typed(_ key: Int, _ flags: UInt64) -> String {
        let base = typedOf[key] ?? ""
        guard flags & GestureWorld.shift != 0 else { return base }
        return base == "1" ? "!" : base.uppercased()
    }
}
