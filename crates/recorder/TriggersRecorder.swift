// 触发键冲突: which triggers collide, and binding a trigger to a slot, Peek or Toggle, recorded from the
// SwitcherConfig binding edits. No binding here sends a key or disables one.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

final class RecordTriggers: XCTestCase {
    private static let seed: UInt64 = 0x5452_4947_4745_5253

    func testRecord() throws {
        try requireRecording()
        let recording = Recording(className: "触发键冲突", file: "triggers.jsonl", prefix: "triggers",
                                  recorder: "crates/recorder/TriggersRecorder.swift", seed: Self.seed)
        var random = Random(seed: Self.seed)
        recordManual(recording)
        for _ in 0..<640 {
            recordRandom(recording, &random)
        }
        precondition(recording.count(of: "random") >= 500)
        recording.save()
    }

    // MARK: Answers

    private func failure(_ error: Error) -> J {
        switch error {
        case let error as SlotError:
            guard case let .unknownSlot(id) = error else { preconditionFailure("unexpected \(error)") }
            return fail("unknownSlot", .string(id.rawValue))
        case let error as SlotTriggerCategoryError:
            switch error {
            case let .mismatchedTrigger(category): return fail("mismatched", .string(category.rawValue))
            case let .conflictingBinding(binding): return fail("conflict", J.encoded(binding))
            }
        case let error as PeekBindingError:
            switch error {
            case let .reservedByMacOS(trigger): return fail("reservedBySystem", J.encoded(trigger))
            case let .conflictingBinding(binding): return fail("conflict", J.encoded(binding))
            }
        case let error as ToggleBindingError:
            switch error {
            case let .reservedByMacOS(trigger): return fail("reservedBySystem", J.encoded(trigger))
            case let .conflictingBinding(binding): return fail("conflict", J.encoded(binding))
            case .sameSlot: return fail("sameSlot")
            case let .unknownSlot(id): return fail("unknownSlot", .string(id.rawValue))
            }
        default:
            preconditionFailure("unexpected \(error)")
        }
    }

    private func edit(_ body: () throws -> SwitcherConfig) -> J {
        do {
            return ok(obj(["config": J.encoded(try body())]))
        } catch {
            return failure(error)
        }
    }

    private func chordJSON(_ chord: SystemChord) -> J {
        obj(["keyCode": .int(chord.keyCode), "modifiers": list(Modifier.allCases.filter(chord.modifiers.contains).map(\.rawValue))])
    }

    private func pairs(_ pairs: [(slot: InputRole, trigger: KeyTrigger)]) -> J {
        .array(pairs.map { obj(["slot": .string($0.slot.rawValue), "trigger": J.encoded($0.trigger)]) })
    }

    // MARK: Random

    private func randomReserved(_ random: inout Random) -> [SystemChord] {
        var chords = random.some(MacInputSourceShortcuts.defaults, percent: 70)
        if random.chance(30) {
            chords.append(SystemChord(keyCode: random.pick([49, 0, 38, 48]),
                                      modifiers: Set(random.some(Modifier.allCases, percent: 35))))
        }
        return chords
    }

    /// A trigger: new, the trigger of a binding already there, or that one with its modifiers written in another order.
    private func randomTrigger(_ random: inout Random, config: SwitcherConfig) -> KeyTrigger {
        if random.chance(35), !config.bindings.isEmpty {
            var trigger = random.pick(config.bindings).trigger
            switch random.below(5) {
            case 0: trigger.gesture = trigger.gesture == .tap ? .doubleTap : .tap
            case 1: trigger.modifiers = Array(trigger.modifiers.reversed())
            case 2: trigger.modifierSides = [:]
            default: break
            }
            return roundTrip(trigger).0
        }
        if random.chance(10) {
            let reserved = random.pick(MacInputSourceShortcuts.defaults)
            return KeyTrigger(kind: .keyPress, keyCode: reserved.keyCode, keyName: "space",
                              modifiers: Modifier.allCases.filter(reserved.modifiers.contains))
        }
        return MadeUp.trigger(&random)
    }

    private func recordRandom(_ recording: Recording, _ random: inout Random) {
        let (config, input) = MadeUp.trip(MadeUp.config(&random, bindings: 0...7))
        let slots = config.slots.map(\.id.rawValue)
        let slot = random.chance(90) ? random.pick(slots) : random.pick(MadeUp.slotIDs)
        let role = InputRole(rawValue: slot)
        let (trigger, triggerJSON) = roundTrip(randomTrigger(&random, config: config))
        let category = random.pick(SlotTriggerCategory.allCases)
        let second = InputRole(rawValue: random.chance(85) ? random.pick(slots) : random.pick(MadeUp.slotIDs))
        switch random.below(20) {
        case 0:
            let (other, otherJSON) = roundTrip(randomTrigger(&random, config: config))
            recording.add("random", "triggers.collide", obj(["existing": otherJSON, "candidate": triggerJSON]),
                          ok(.bool(SwitcherConfig.triggers(other, collideWith: trigger))))
        case 1:
            recording.add("random", "triggers.fits", obj(["category": .string(category.rawValue), "trigger": triggerJSON]),
                          ok(.bool(category.matches(trigger))))
            let reserved = randomReserved(&random)
            recording.add("random", "triggers.reserved", obj(["trigger": triggerJSON, "reserved": .array(reserved.map(chordJSON))]),
                          ok(.bool(trigger.isReserved(by: reserved))))
        case 2, 3:
            recording.add("random", "triggers.conflict", obj(["config": input, "trigger": triggerJSON, "slot": .string(slot)]),
                          ok(config.conflictingBinding(for: trigger, excluding: role).map(J.encoded) ?? .null))
            recording.add("random", "triggers.oneShotConflict", obj(["config": input, "trigger": triggerJSON, "slot": .string(slot)]),
                          ok(str(config.oneShotModifierConflict(for: trigger, excluding: role)?.rawValue)))
        case 4:
            recording.add("random", "triggers.inCategory", obj(["config": input, "slot": .string(slot), "category": .string(category.rawValue)]),
                          ok(config.binding(for: role, category: category).map(J.encoded) ?? .null))
        case 5, 6, 7:
            let given: KeyTrigger? = random.chance(85) ? trigger : nil
            recording.add("random", "triggers.replace", obj(["config": input, "slot": .string(slot), "category": .string(category.rawValue),
                                                             "trigger": given.map { _ in triggerJSON } ?? .null]),
                          edit { try config.replacingSwitchBinding(for: role, category: category, with: given) })
        case 8:
            var bound = config
            bound.upsertSwitchBinding(trigger: trigger, role: role)
            recording.add("random", "triggers.bindSlot", obj(["config": input, "trigger": triggerJSON, "slot": .string(slot)]),
                          ok(obj(["config": J.encoded(bound)])))
        case 9:
            recording.add("random", "triggers.peek", obj(["config": input]), ok(config.peekBinding.map(J.encoded) ?? .null))
            var toggle: [String: J] = ["binding": config.toggleBinding.map(J.encoded) ?? .null]
            if let pair = config.toggleSlots { toggle["slots"] = list([pair.0.rawValue, pair.1.rawValue]) }
            recording.add("random", "triggers.toggle", obj(["config": input]), ok(.object(toggle)))
        case 10, 11:
            let given: KeyTrigger? = random.chance(85) ? trigger : nil
            let reserved = randomReserved(&random)
            recording.add("random", "triggers.replacePeek", obj(["config": input, "trigger": given.map { _ in triggerJSON } ?? .null,
                                                                 "reserved": .array(reserved.map(chordJSON))]),
                          edit { try config.replacingPeekBinding(with: given, reserved: reserved) })
        case 12:
            var bound = config
            let displaced = bound.upsertPeekBinding(trigger: trigger)
            recording.add("random", "triggers.bindPeek", obj(["config": input, "trigger": triggerJSON]),
                          ok(obj(["config": J.encoded(bound), "displaced": J.encoded(displaced)])))
        case 13:
            recording.add("random", "triggers.toggleTakeover", obj(["config": input, "trigger": triggerJSON, "first": .string(slot),
                                                                    "second": .string(second.rawValue)]),
                          ok(config.toggleTakeover(of: trigger, slots: role, second).map(J.encoded) ?? .null))
        case 14, 15, 16:
            let given: KeyTrigger? = random.chance(85) ? trigger : nil
            let reserved = randomReserved(&random)
            recording.add("random", "triggers.replaceToggle", obj(["config": input, "trigger": given.map { _ in triggerJSON } ?? .null,
                                                                   "first": .string(slot), "second": .string(second.rawValue),
                                                                   "reserved": .array(reserved.map(chordJSON))]),
                          edit { try config.replacingToggleBinding(with: given, slots: role, second, reserved: reserved) })
        case 17:
            var bound = config
            let answer: J
            do {
                let displaced = try bound.upsertToggleBinding(trigger: trigger, slots: role, second)
                answer = ok(obj(["config": J.encoded(bound), "displaced": J.encoded(displaced)]))
            } catch {
                answer = failure(error)
            }
            recording.add("random", "triggers.bindToggle", obj(["config": input, "trigger": triggerJSON, "first": .string(slot),
                                                                "second": .string(second.rawValue)]), answer)
        case 18:
            let toggle = config.toggleBinding ?? (random.chance(50) ? nil : MadeUp.binding(&random, slots: slots))
            let given = toggle.map { roundTrip($0) }
            let answer = config.toggleGiveBack(of: given?.0).map { obj(["slot": .string($0.slot.rawValue), "trigger": J.encoded($0.trigger)]) }
            recording.add("random", "triggers.toggleGiveBack", obj(["config": input, "toggle": given?.1 ?? .null]), ok(answer ?? .null))
            let recent = random.some(MadeUp.slotIDs, percent: 30)
            let current: String? = random.chance(70) ? random.pick(MadeUp.slotIDs) : nil
            let target = ToggleDecision.target(first: role, second: second, current: current.map(InputRole.init(rawValue:)),
                                               recentSlots: recent.map(InputRole.init(rawValue:)))
            recording.add("random", "triggers.toggleTarget", obj(["first": .string(slot), "second": .string(second.rawValue),
                                                                  "current": str(current), "recent": list(recent)]),
                          ok(.string(target.rawValue)))
        default:
            recording.add("random", "triggers.ofSlots", obj(["config": input]), ok(pairs(config.slotTriggers)))
            recording.add("random", "triggers.reaching", obj(["config": input]), ok(pairs(config.reachingTriggers)))
            let name = random.pick(["left-command", "right-command", "left-option", "right-option", "left-control", "right-control",
                                    "left-shift", "right-shift", "a", "space"])
            recording.add("random", "triggers.slotOnKey", obj(["config": input, "keyName": .string(name)]),
                          ok(str(config.slotID(forOneShotKeyName: name)?.rawValue)))
        }
    }

    // MARK: Written by hand

    private func recordManual(_ recording: Recording) {
        let parse = { (text: String) in try! ShortcutParser.parse(text) }
        let pairsToCollide: [(KeyTrigger, KeyTrigger)] = [
            (parse("right-shift"), parse("right-shift")), (parse("right-shift"), parse("double-right-shift")),
            (parse("right-shift"), parse("left-shift")), (parse("right-shift"), parse("shift+'")),
            (parse("cmd+j"), parse("command+j")), (parse("cmd+shift+j"), parse("shift+cmd+j")), (parse("cmd+j"), parse("left-cmd+j")),
            (parse("left-cmd+j"), parse("right-cmd+j")), (parse("cmd+j"), parse("cmd+k")), (parse("ctrl+space"), parse("ctrl+fn+space")),
            (parse("right-cmd"), parse("cmd+space")), (parse("fn+j"), parse("j")),
        ]
        for (existing, candidate) in pairsToCollide {
            recording.add("manual", "triggers.collide", obj(["existing": J.encoded(existing), "candidate": J.encoded(candidate)]),
                          ok(.bool(SwitcherConfig.triggers(existing, collideWith: candidate))))
        }
        for text in ["right-shift", "double-right-shift", "cmd+j", "fn+j", "capslock+j", "fn+capslock+j", "j", "space", "double-left-cmd"] {
            let trigger = parse(text)
            for category in SlotTriggerCategory.allCases {
                recording.add("manual", "triggers.fits", obj(["category": .string(category.rawValue), "trigger": J.encoded(trigger)]),
                              ok(.bool(category.matches(trigger))))
            }
        }
        let defaults = MacInputSourceShortcuts.defaults
        for text in ["ctrl+space", "ctrl+option+space", "ctrl+shift+space", "left-ctrl+space", "ctrl+fn+space", "space", "right-option"] {
            let trigger = parse(text)
            for reserved in [defaults, [], [defaults[1]]] {
                recording.add("manual", "triggers.reserved", obj(["trigger": J.encoded(trigger), "reserved": .array(reserved.map(chordJSON))]),
                              ok(.bool(trigger.isReserved(by: reserved))))
            }
        }
        // The Toggle takes a key from one of its slots and gives it back when it lets go.
        var config = SwitcherConfig.default
        config.bindings = [
            KeyBinding(trigger: parse("right-option"), action: .switchInputSource(.chinese)),
            KeyBinding(trigger: parse("left-cmd"), action: .switchInputSource(.english)),
            KeyBinding(trigger: parse("cmd+j"), action: .switchInputSource(.japanese), enabled: false),
        ]
        let (base, input) = MadeUp.trip(config)
        let toggles: [(String?, InputRole, InputRole)] = [
            ("right-option", .chinese, .japanese), ("right-option", .english, .japanese), ("left-cmd", .english, .chinese),
            ("cmd+j", .chinese, .japanese), ("ctrl+space", .chinese, .japanese), (nil, .chinese, .japanese),
            ("right-shift", .chinese, .chinese), ("right-shift", .chinese, InputRole(rawValue: "gone")),
        ]
        for (text, first, second) in toggles {
            let trigger = text.map(parse)
            recording.add("manual", "triggers.replaceToggle", obj(["config": input, "trigger": trigger.map(J.encoded) ?? .null,
                                                                   "first": .string(first.rawValue), "second": .string(second.rawValue),
                                                                   "reserved": .array(defaults.map(chordJSON))]),
                          edit { try base.replacingToggleBinding(with: trigger, slots: first, second, reserved: defaults) })
            guard let trigger, let toggled = try? base.replacingToggleBinding(with: trigger, slots: first, second, reserved: defaults) else {
                continue
            }
            let (back, toggledInput) = MadeUp.trip(toggled)
            for next in [nil, trigger, parse("right-shift")] as [KeyTrigger?] {
                recording.add("manual", "triggers.replaceToggle", obj(["config": toggledInput, "trigger": next.map(J.encoded) ?? .null,
                                                                       "first": .string(first.rawValue), "second": .string(second.rawValue),
                                                                       "reserved": .array([])]),
                              edit { try back.replacingToggleBinding(with: next, slots: first, second, reserved: []) })
            }
            recording.add("manual", "triggers.toggleGiveBack", obj(["config": toggledInput, "toggle": back.toggleBinding.map(J.encoded) ?? .null]),
                          ok(back.toggleGiveBack(of: back.toggleBinding).map { obj(["slot": .string($0.slot.rawValue), "trigger": J.encoded($0.trigger)]) } ?? .null))
        }
        for (text, category, slot) in [("right-shift", SlotTriggerCategory.single, "english"), ("double-right-option", .double, "chinese"),
                                       ("right-option", .double, "chinese"), ("double-right-option", .single, "japanese"),
                                       ("right-option", .single, "japanese"), ("left-cmd", .single, "chinese"), ("cmd+j", .shortcut, "chinese"),
                                       ("j", .shortcut, "chinese"), ("fn+j", .shortcut, "chinese"), ("cmd+k", .shortcut, "gone")] {
            let trigger = parse(text)
            recording.add("manual", "triggers.replace", obj(["config": input, "slot": .string(slot), "category": .string(category.rawValue),
                                                             "trigger": J.encoded(trigger)]),
                          edit { try base.replacingSwitchBinding(for: InputRole(rawValue: slot), category: category, with: trigger) })
        }
        for (first, second, current, recent) in [("english", "chinese", "english", []), ("english", "chinese", "chinese", []),
                                                 ("english", "chinese", "japanese", ["chinese", "english"]),
                                                 ("english", "chinese", nil, ["japanese"]), ("english", "english", "english", [])]
            as [(String, String, String?, [String])] {
            let target = ToggleDecision.target(first: InputRole(rawValue: first), second: InputRole(rawValue: second),
                                               current: current.map(InputRole.init(rawValue:)), recentSlots: recent.map(InputRole.init(rawValue:)))
            recording.add("manual", "triggers.toggleTarget", obj(["first": .string(first), "second": .string(second), "current": str(current),
                                                                  "recent": list(recent)]), ok(.string(target.rawValue)))
        }
    }
}
