import CmdimeCore
import Foundation

public struct SwitchSlot: Codable, Equatable, Identifiable, Sendable {
    public let id: InputRole
    public var name: String
    public var tintHex: String
    /// One or two characters shown instead of the automatic symbol; nil follows the rule.
    public var symbol: String?

    public init(id: InputRole, name: String, tintHex: String, symbol: String? = nil) {
        self.id = id
        self.name = name
        self.tintHex = tintHex
        self.symbol = symbol
    }

    public static let legacyDefaults: [SwitchSlot] = SwitcherConfig.default.slots
}

public enum SlotPalette {
    public static let colors: [String] = Core.ask("slots.palette")
}

/// An in-memory undo receipt. Offsets refer to the configuration before removal.
/// Receipts are produced by removingSlotWithReceipt, not persisted in config JSON.
public struct RemovedSlot: Codable, Equatable, Sendable {
    public struct BindingEntry: Codable, Equatable, Sendable {
        public let offset: Int
        public let binding: KeyBinding
    }

    public let slot: SwitchSlot
    public let index: Int
    public let bindings: [BindingEntry]
    public let preference: RoleInputSourcePreference?
    public let customIndicatorColorHex: String?
    /// The key a removed Toggle handed back to the slot it came from; undo takes it away again.
    public var givenBack: KeyBinding? = nil
}

/// Validation failures for pure slot edits. Unknown IDs never silently create slots.
public enum SlotError: Error, Equatable, LocalizedError, Sendable {
    case sourceAlreadyUsed
    case lastSlot
    /// A supplied name is empty after trimming whitespace and newlines.
    case invalidName
    case duplicateName
    case invalidTintHex(String)
    case unknownSlot(InputRole)
    case slotAlreadyExists(InputRole)
    /// The source has an empty ID, is not selectable, or is an auxiliary source.
    case invalidSource
    /// A slot symbol override that is not one or two visible characters.
    case invalidSymbol(String)

    public var errorDescription: String? {
        switch self {
        case .sourceAlreadyUsed: CoreLocalization.text("This input source is already preferred by another slot.")
        case .lastSlot: CoreLocalization.text("The last slot cannot be removed.")
        case .invalidName: CoreLocalization.text("A slot name cannot be empty.")
        case .duplicateName: CoreLocalization.text("Another slot already uses this name. Choose a different name.")
        case let .invalidTintHex(input): CoreLocalization.text("Invalid slot color %@. Use six hexadecimal digits, such as #4D8CFF.", String(describing: input.debugDescription))
        case let .unknownSlot(id): CoreLocalization.text("Unknown slot \"%@\".", String(describing: id.rawValue))
        case let .slotAlreadyExists(id): CoreLocalization.text("Slot \"%@\" already exists.", String(describing: id.rawValue))
        case .invalidSource: CoreLocalization.text("Choose a selectable input source.")
        case let .invalidSymbol(input): CoreLocalization.text("Invalid slot symbol %@. Use one or two characters.", String(describing: input.debugDescription))
        }
    }
}

extension SlotError: CoreRefusal {
    init?(_ error: CoreError) {
        let text = error.about(as: String.self) ?? ""
        switch error.kind {
        case "sourceAlreadyUsed": self = .sourceAlreadyUsed
        case "lastSlot": self = .lastSlot
        case "invalidName": self = .invalidName
        case "duplicateName": self = .duplicateName
        case "invalidTint": self = .invalidTintHex(text)
        case "unknownSlot": self = .unknownSlot(InputRole(rawValue: text))
        case "slotAlreadyExists": self = .slotAlreadyExists(InputRole(rawValue: text))
        case "invalidSource": self = .invalidSource
        case "invalidSymbol": self = .invalidSymbol(text)
        default: return nil
        }
    }
}

extension InputSourceInfo {
    public var primaryLanguage: String? {
        Core.ask("match.primaryLanguage", ["source": self])
    }

    public var badgeSymbol: String {
        switch primaryLanguage {
        case "en": "A"
        case "zh": "中"
        case "ja": "あ"
        case "ko": "한"
        case let language?: String(language.prefix(2)).uppercased()
        case nil: String(localizedName.prefix(1)).uppercased()
        }
    }
}

extension SwitcherConfig {
    public static let `default` = askedDefault()

    private static func askedDefault() -> SwitcherConfig {
        do {
            return try Core.askOrThrow("config.default", as: Settings.self).config
        } catch {
            return SwitcherConfig(slots: [], bindings: [], inputSources: [:]).failing(with: error)
        }
    }

    /// Builds one slot per primary language, keeping the first eligible source in system order.
    /// If no slots can be detected, retains the legacy default configuration.
    public static func detected(from sources: [InputSourceInfo]) -> SwitcherConfig {
        do {
            return try Core.askOrThrow("slots.detected", ["sources": sources], as: ChangedSettings.self).config.config
        } catch {
            return SwitcherConfig.default.failing(with: error)
        }
    }

    /// Replaces all slot-owned data, including remaps and custom slot colors,
    /// while retaining global settings. The original configuration is unchanged.
    public func rebuildingSlots(from sources: [InputSourceInfo]) -> SwitcherConfig {
        changed(by: "slots.rebuild", ["sources": sources])
    }

    public func slot(_ id: InputRole) -> SwitchSlot? {
        slots.first { $0.id == id }
    }

    public func slot(matching query: String) -> SwitchSlot? {
        ask("slots.find", ["query": query], as: InputRole?.self).flatMap { slot($0) }
    }

    public func displayName(for role: InputRole) -> String {
        slot(role)?.name ?? role.rawValue
    }

    public func migrated() -> SwitcherConfig {
        changed(by: "config.migrated")
    }

    public func unassignedSources(from sources: [InputSourceInfo]) -> [InputSourceInfo] {
        sources.named(ask("slots.unassigned", ["sources": sources]))
    }

    public func duplicateSlotIDs(for role: InputRole, sources: [InputSourceInfo]) -> [InputRole] {
        ask("slots.duplicates", ["slot": role, "sources": sources])
    }

    /// What a slot's card should say about its source.
    public enum SourceStatus: String, Decodable, Equatable, Sendable {
        case ok
        /// Another slot names the same source on purpose.
        case duplicate
        /// The source this slot names is not installed, so it fell back to another one.
        case sourceMissing
    }

    /// A slot that fell back onto another slot's source is the one with the problem: it is
    /// reported as missing its source, and the slot it landed on is not blamed as a duplicate.
    public func sourceStatus(for role: InputRole, sources: [InputSourceInfo]) -> SourceStatus {
        ask("slots.status", ["slot": role, "sources": sources], otherwise: .ok)
    }

    public func nextFreeOneShotTrigger() -> KeyTrigger? {
        ask("slots.nextFreeOneShot")
    }

    public func addingSlot(for source: InputSourceInfo, name: String? = nil, at index: Int? = nil) throws -> (config: SwitcherConfig, slot: SwitchSlot) {
        struct Added: Decodable {
            let config: Settings
            let slot: SwitchSlot
        }
        let added = try ask("slots.add", ["source": source, "name": name, "index": index], orThrow: SlotError.self, as: Added.self)
        return (taking(added.config), added.slot)
    }

    public func assigningInputSource(_ source: InputSourceInfo, to role: InputRole) throws -> SwitcherConfig {
        try changed(by: "slots.assign", ["source": source, "slot": role], orThrow: SlotError.self)
    }

    public func removingSlot(_ id: InputRole) throws -> SwitcherConfig {
        try removingSlotWithReceipt(id).config
    }

    /// Removes the slot; a Toggle naming it goes too, and hands its key back to the slot it came from.
    public func removingSlotWithReceipt(_ id: InputRole) throws -> (config: SwitcherConfig, removed: RemovedSlot) {
        struct Answer: Decodable {
            let config: Settings
            let removed: RemovedSlot
        }
        let answer = try ask("slots.remove", ["slot": id], orThrow: SlotError.self, as: Answer.self)
        return (taking(answer.config), answer.removed)
    }

    /// Restores slot-owned data at its saved positions, clamping after intervening edits.
    /// ID/source ownership conflicts reject the whole operation. Enabled bindings
    /// whose triggers are now occupied are skipped and returned for a visible notice;
    /// disabled bindings are preserved because they do not reserve a trigger.
    public func restoringSlot(_ removed: RemovedSlot) throws -> (config: SwitcherConfig, skippedBindings: [RemovedSlot.BindingEntry]) {
        struct Restored: Decodable {
            let config: Settings
            let skipped: [RemovedSlot.BindingEntry]
        }
        let restored = try ask("slots.restore", ["removed": removed], orThrow: SlotError.self, as: Restored.self)
        return (taking(restored.config), restored.skipped)
    }

    /// Destination is the final index, not an insertion index before removal.
    public func movingSlot(from source: Int, to destination: Int) -> SwitcherConfig {
        changed(by: "slots.moveTo", ["from": source, "to": destination])
    }

    /// Whether the slot is where a move to this place leaves it: past the end is the last place.
    public func hasSlot(_ id: InputRole, at destination: Int) -> Bool {
        slots.firstIndex { $0.id == id } == min(destination, slots.count - 1)
    }

    public func movingSlot(_ id: InputRole, by offset: Int) -> SwitcherConfig {
        changed(by: "slots.moveBy", ["slot": id, "offset": offset])
    }

    public func renamingSlot(_ id: InputRole, to name: String) throws -> SwitcherConfig {
        try changed(by: "slots.rename", ["slot": id, "name": name], orThrow: SlotError.self)
    }

    /// Sets only the slot's tint, normalized to uppercase #RRGGBB.
    public func settingSlotTint(_ hex: String, for id: InputRole) throws -> SwitcherConfig {
        try changed(by: "slots.tint", ["slot": id, "tint": hex], orThrow: SlotError.self)
    }
}
