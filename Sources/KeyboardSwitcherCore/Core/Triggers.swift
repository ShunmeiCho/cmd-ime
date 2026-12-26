import CmdimeCore
import Foundation

/// A presentation category; bindings keep their existing JSON representation.
public enum SlotTriggerCategory: String, CaseIterable, Codable, Sendable {
    case single
    case double
    case shortcut

    public func matches(_ trigger: KeyTrigger) -> Bool {
        Core.ask("triggers.fits", ["category": self, "trigger": trigger], otherwise: false)
    }
}

public enum SlotTriggerCategoryError: Error, Equatable, LocalizedError, Sendable {
    case mismatchedTrigger(SlotTriggerCategory)
    case conflictingBinding(KeyBinding)

    public var errorDescription: String? {
        switch self {
        case let .mismatchedTrigger(category): CoreLocalization.text("Choose a trigger matching the %@ category.", CoreLocalization.displayName(category.rawValue))
        case let .conflictingBinding(binding): CoreLocalization.text("The trigger %@ is already assigned.", String(describing: binding.trigger.displayName))
        }
    }
}

extension SlotTriggerCategoryError: CoreRefusal {
    init?(_ error: CoreError) {
        if error.kind == "mismatched", let category = error.about(as: SlotTriggerCategory.self) {
            self = .mismatchedTrigger(category)
        } else if error.kind == "conflict", let binding = error.about(as: KeyBinding.self) {
            self = .conflictingBinding(binding)
        } else {
            return nil
        }
    }
}

/// Peek (CONTEXT.md): a trigger that shows the bubble for the current input source without
/// switching. It is an ordinary binding whose action is `showIndicator`; at most one exists.
public enum PeekBindingError: Error, Equatable, LocalizedError, Sendable {
    case reservedByMacOS(KeyTrigger)
    case conflictingBinding(KeyBinding)

    public var errorDescription: String? {
        switch self {
        case let .reservedByMacOS(trigger): CoreLocalization.text("%@ is reserved by macOS input source switching", String(describing: trigger.displayName))
        case let .conflictingBinding(binding): CoreLocalization.text("The trigger %@ is already assigned.", String(describing: binding.trigger.displayName))
        }
    }
}

extension PeekBindingError: CoreRefusal {
    init?(_ error: CoreError) {
        if error.kind == "reservedBySystem", let trigger = error.about(as: KeyTrigger.self) {
            self = .reservedByMacOS(trigger)
        } else if error.kind == "conflict", let binding = error.about(as: KeyBinding.self) {
            self = .conflictingBinding(binding)
        } else {
            return nil
        }
    }
}

/// Toggle (CONTEXT.md): one trigger that switches between two slots. It is an ordinary binding whose
/// action is `toggleSlots`; at most one exists.
public enum ToggleBindingError: Error, Equatable, LocalizedError, Sendable {
    case reservedByMacOS(KeyTrigger)
    case conflictingBinding(KeyBinding)
    case sameSlot
    case unknownSlot(InputRole)

    public var errorDescription: String? {
        switch self {
        case let .reservedByMacOS(trigger): CoreLocalization.text("%@ is reserved by macOS input source switching", String(describing: trigger.displayName))
        case let .conflictingBinding(binding): CoreLocalization.text("The trigger %@ is already assigned.", String(describing: binding.trigger.displayName))
        case .sameSlot: CoreLocalization.text("Toggle needs two different slots.")
        case let .unknownSlot(id): CoreLocalization.text("Unknown slot \"%@\".", String(describing: id.rawValue))
        }
    }
}

extension ToggleBindingError: CoreRefusal {
    init?(_ error: CoreError) {
        if error.kind == "reservedBySystem", let trigger = error.about(as: KeyTrigger.self) {
            self = .reservedByMacOS(trigger)
        } else if error.kind == "conflict", let binding = error.about(as: KeyBinding.self) {
            self = .conflictingBinding(binding)
        } else if error.kind == "sameSlot" {
            self = .sameSlot
        } else if error.kind == "unknownSlot", let slot = error.about(as: InputRole.self) {
            self = .unknownSlot(slot)
        } else {
            return nil
        }
    }
}

private struct SlotTrigger: Decodable {
    let slot: InputRole
    let trigger: KeyTrigger
}

private struct Displacing: Decodable {
    let config: Settings
    let displaced: [KeyBinding]
}

// MARK: - A slot's triggers

public extension SwitcherConfig {
    /// Returns the first enabled switch binding in this category, never a remap.
    func binding(for role: InputRole, category: SlotTriggerCategory) -> KeyBinding? {
        ask("triggers.inCategory", ["slot": role, "category": category])
    }

    /// Replaces only this slot/category, or clears it when trigger is nil.
    /// Existing category entries are collapsed at their first position. Explicit
    /// recording enables the replacement, including a previously disabled entry.
    /// Other bindings and all non-binding configuration are unchanged.
    func replacingSwitchBinding(for role: InputRole, category: SlotTriggerCategory, with trigger: KeyTrigger?) throws -> SwitcherConfig {
        struct Refusal: CoreRefusal {
            let error: any Error

            init?(_ error: CoreError) {
                guard let named: any Error = SlotTriggerCategoryError(error) ?? SlotError(error) else { return nil }
                self.error = named
            }
        }
        do {
            return try changed(by: "triggers.replace", ["slot": role, "category": category, "trigger": trigger], orThrow: Refusal.self)
        } catch let refusal as Refusal {
            throw refusal.error
        }
    }

    func conflictingBinding(for trigger: KeyTrigger, excluding role: InputRole) -> KeyBinding? {
        ask("triggers.conflict", ["trigger": trigger, "slot": role])
    }

    func oneShotModifierConflict(for trigger: KeyTrigger, excluding role: InputRole) -> InputRole? {
        ask("triggers.oneShotConflict", ["trigger": trigger, "slot": role])
    }

    mutating func upsertSwitchBinding(trigger: KeyTrigger, role: InputRole) {
        self = changed(by: "triggers.bindSlot", ["trigger": trigger, "slot": role])
    }

    /// The slots that have no trigger left once `trigger` is bound to `role`.
    func slotsLeftWithoutTrigger(byBinding trigger: KeyTrigger, to role: InputRole) -> [InputRole] {
        ask("triggers.leftWithout", ["trigger": trigger, "slot": role])
    }

    /// All of the slot's switch triggers go.
    func removingSwitchBindings(for role: InputRole) -> SwitcherConfig {
        changed(by: "triggers.unbindSlot", ["slot": role])
    }

    mutating func upsertRemapBinding(trigger: KeyTrigger, output: KeyTrigger) {
        self = changed(by: "triggers.remap", ["trigger": trigger, "output": output])
    }

    /// The slot whose enabled one-shot binding (tap or double tap) uses this physical
    /// modifier key, such as "right-shift". Used to draw the live keys strip from the
    /// real bindings instead of assuming the default ones.
    func slotID(forOneShotKeyName keyName: String) -> InputRole? {
        ask("triggers.slotOnKey", ["keyName": keyName])
    }

    /// Every enabled switch trigger bound to an existing slot, in slot order.
    var slotTriggers: [(slot: InputRole, trigger: KeyTrigger)] {
        ask("triggers.ofSlots", as: [SlotTrigger].self).map { ($0.slot, $0.trigger) }
    }

    /// A slot's triggers as `keyboardctl slots` lists them, the Toggle's among them.
    func triggerTexts(of role: InputRole) -> [String] {
        ask("triggers.texts", ["slot": role])
    }

    /// Enabled key-press (chord) triggers bound to existing slots, in slot order.
    var chordTriggers: [(slot: InputRole, trigger: KeyTrigger)] {
        ask("triggers.chords", as: [SlotTrigger].self).map { ($0.slot, $0.trigger) }
    }

    /// `slotTriggers` plus the Toggle's trigger for each of its two slots, in slot order: every
    /// trigger that can take the user to a slot. The setup guide counts and proves slots with it.
    var reachingTriggers: [(slot: InputRole, trigger: KeyTrigger)] {
        ask("triggers.reaching", as: [SlotTrigger].self).map { ($0.slot, $0.trigger) }
    }
}

// MARK: - Peek

extension SwitcherConfig {
    public static let peekDisplayName = CoreLocalization.text("Show Current Input Source")

    public var peekBinding: KeyBinding? {
        ask("triggers.peek")
    }

    /// Replaces the peek trigger, or removes it when `trigger` is nil. Refuses a trigger another
    /// enabled binding already answers to, with the same rule the slot board uses: a single and a
    /// double tap of one modifier key are different triggers, anything else on that key is not.
    public func replacingPeekBinding(
        with trigger: KeyTrigger?, reserved: [SystemChord] = MacInputSourceShortcuts.current()
    ) throws -> SwitcherConfig {
        try changed(by: "triggers.replacePeek", ["trigger": trigger, "reserved": reserved], orThrow: PeekBindingError.self)
    }

    /// The CLI's `bind <trigger> peek`: like `bind` for a slot, it takes the trigger from whatever
    /// had it. Returns the bindings it displaced so the caller can say so.
    public mutating func upsertPeekBinding(trigger: KeyTrigger) -> [KeyBinding] {
        do {
            let answer = try Core.askOrThrow("triggers.bindPeek", ["trigger": trigger, "config": self], as: Displacing.self)
            self = taking(answer.config)
            return answer.displaced
        } catch {
            self = failing(with: error)
            return []
        }
    }

    /// What a conflict message calls the owner of `binding`.
    public func ownerDescription(of binding: KeyBinding) -> String {
        switch binding.action.type {
        case .switchInputSource: binding.action.role.map { displayName(for: $0) } ?? CoreLocalization.text("another binding")
        case .sendKey: CoreLocalization.text("a key remap")
        case .showIndicator: Self.peekDisplayName
        case .toggleSlots: Self.toggleDisplayName
        case .disable: CoreLocalization.text("another binding")
        }
    }
}

// MARK: - Toggle

extension SwitcherConfig {
    public static let toggleDisplayName = CoreLocalization.text("Toggle")

    private struct Toggle: Decodable {
        let binding: KeyBinding?
        let slots: [InputRole]?
    }

    private var toggle: Toggle {
        ask("triggers.toggle", otherwise: Toggle(binding: nil, slots: nil))
    }

    public var toggleBinding: KeyBinding? {
        toggle.binding
    }

    /// The two slots the Toggle switches between, when it names two slots that exist.
    public var toggleSlots: (InputRole, InputRole)? {
        toggle.slots.flatMap { $0.count == 2 ? ($0[0], $0[1]) : nil }
    }

    /// The binding a Toggle on `trigger` takes over: a trigger of one of its own two slots, which the
    /// Toggle reaches anyway. Nil when the trigger is free or another binding owns it.
    public func toggleTakeover(of trigger: KeyTrigger, slots first: InputRole, _ second: InputRole) -> KeyBinding? {
        ask("triggers.toggleTakeover", ["trigger": trigger, "first": first, "second": second])
    }

    /// Replaces the Toggle, or removes it when `trigger` is nil. A trigger one of its two slots has is
    /// taken from that slot (the Toggle reaches it anyway); a trigger anything else answers to is
    /// refused, with the rule Peek uses. A trigger the old Toggle took goes back to its slot once the
    /// Toggle no longer uses it, when that slot still exists and nothing else has taken the key.
    public func replacingToggleBinding(
        with trigger: KeyTrigger?, slots first: InputRole, _ second: InputRole,
        reserved: [SystemChord] = MacInputSourceShortcuts.current()
    ) throws -> SwitcherConfig {
        try changed(by: "triggers.replaceToggle", ["trigger": trigger, "first": first, "second": second, "reserved": reserved],
                    orThrow: ToggleBindingError.self)
    }

    /// The slot and trigger a Toggle would hand back if it let go of its key now, for the status line.
    public func toggleGiveBack(of binding: KeyBinding?) -> (slot: InputRole, trigger: KeyTrigger)? {
        guard let binding else { return nil }
        return ask("triggers.toggleGiveBack", ["toggle": binding], as: SlotTrigger?.self).map { ($0.slot, $0.trigger) }
    }

    /// The CLI's `bind <trigger> toggle <a> <b>`: like `bind` for a slot, it takes the trigger from
    /// whatever had it. Returns the bindings it displaced so the caller can say so.
    public mutating func upsertToggleBinding(trigger: KeyTrigger, slots first: InputRole, _ second: InputRole) throws -> [KeyBinding] {
        let answer = try ask("triggers.bindToggle", ["trigger": trigger, "first": first, "second": second],
                             orThrow: ToggleBindingError.self, as: Displacing.self)
        self = taking(answer.config)
        return answer.displaced
    }
}

/// Which slot a Toggle switches to.
public enum ToggleDecision {
    /// From one of the two slots, the other; from anywhere else (or when the slot in front is not
    /// known), the one of the two switched to last, the first when neither has been yet.
    /// `recentSlots` lists slots most recent first.
    public static func target(first: InputRole, second: InputRole, current: InputRole?, recentSlots: [InputRole]) -> InputRole {
        (try? decided(first: first, second: second, current: current, recentSlots: recentSlots)) ?? first
    }

    /// The same for what goes on to select a source, which does nothing when the core fails.
    static func decided(
        first: InputRole, second: InputRole, current: InputRole?, recentSlots: [InputRole]
    ) throws(CoreFault) -> InputRole {
        try Core.askOrThrow("triggers.toggleTarget", ["first": first, "second": second, "current": current, "recent": recentSlots])
    }
}

extension SystemChord: Encodable {
    private enum CodingKeys: String, CodingKey {
        case keyCode, modifiers
    }

    public func encode(to encoder: any Encoder) throws {
        var chord = encoder.container(keyedBy: CodingKeys.self)
        try chord.encode(keyCode, forKey: .keyCode)
        try chord.encode(modifiers.sorted(), forKey: .modifiers)
    }
}
