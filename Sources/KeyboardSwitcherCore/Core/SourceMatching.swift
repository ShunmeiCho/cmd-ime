import CmdimeCore
import Foundation

/// Which rule of a slot's preference produced a match.
public enum InputSourceMatchTier: String, Decodable, Equatable, Sendable {
    case fallbackLanguage
    case preferredID
    case languagePrefix
    case nameContains
    case none
}

/// The outcome of matching a role's preference against a set of input
/// sources: the source that matched (if any), which tier matched, and the
/// specific configured value responsible for the match.
public struct InputSourceMatchResult: Equatable, Sendable {
    public var source: InputSourceInfo?
    public var tier: InputSourceMatchTier
    public var matchedValue: String?

    public init(source: InputSourceInfo?, tier: InputSourceMatchTier, matchedValue: String?) {
        self.source = source
        self.tier = tier
        self.matchedValue = matchedValue
    }
}

extension [InputSourceInfo] {
    func named(_ id: String?) -> InputSourceInfo? {
        guard let id else { return nil }
        return first { $0.id == id }
    }

    func named(_ ids: [String]) -> [InputSourceInfo] {
        let byID = Dictionary(map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        return ids.compactMap { byID[$0] }
    }
}

public enum InputSourceMatcher {
    /// TIS select capability is static; availability also requires current enablement.
    static func isEnabledAndSelectCapable(isEnabled: Bool?, isSelectCapable: Bool?) -> Bool {
        isEnabled == true && isSelectCapable == true
    }

    /// Decodes the existing keyboardctl scan --json array without changing its order.
    public static func decodeScanJSON(_ data: Data) throws -> [InputSourceInfo] {
        uniqueByID(try JSONDecoder().decode([InputSourceInfo].self, from: data))
    }

    /// Keeps the first source for each id, in order. TIS can list one source twice
    /// (seen with Sogou and Doubao, ISP #116), and every list keyed by id breaks on that.
    public static func uniqueByID(_ sources: [InputSourceInfo]) -> [InputSourceInfo] {
        Core.ask("match.onePerID", ["sources": sources], otherwise: sources)
    }

    /// Returns the first slot whose resolved source is selected, including fallback matches.
    public static func slotID(forSelectedSourceID selectedID: String?, sources: [InputSourceInfo], config: SwitcherConfig) -> InputRole? {
        try? slot(ofSelectedSourceID: selectedID, sources: sources, config: config)
    }

    /// The same for what goes on to select a source, which has to tell "no slot" from a core that failed.
    static func slot(
        ofSelectedSourceID selectedID: String?, sources: [InputSourceInfo], config: SwitcherConfig
    ) throws(CoreFault) -> InputRole? {
        try Core.askOrThrow("match.slotOf", ["source": selectedID, "sources": sources, "config": config])
    }

    public static func bestMatch(for role: InputRole, sources: [InputSourceInfo], config: SwitcherConfig) -> InputSourceInfo? {
        match(for: role, sources: sources, config: config).source
    }

    /// The best match of every slot that has one.
    static func bestMatches(sources: [InputSourceInfo], config: SwitcherConfig) -> [InputRole: InputSourceInfo] {
        let ids = config.ask("match.all", ["sources": sources], as: [String: String].self, otherwise: [:])
        return Dictionary(uniqueKeysWithValues: ids.compactMap { slot, id in
            sources.named(id).map { (InputRole(rawValue: slot), $0) }
        })
    }

    /// Same matching logic as `bestMatch`, but also reports which tier
    /// matched and which configured value was responsible, so callers (e.g.
    /// `keyboardctl diagnose`) can never diverge from the actual selection
    /// behavior.
    public static func match(for role: InputRole, sources: [InputSourceInfo], config: SwitcherConfig) -> InputSourceMatchResult {
        struct Match: Decodable {
            let source: String?
            let tier: InputSourceMatchTier
            let value: String?
        }
        let match = config.ask("match.find", ["slot": role, "sources": sources], otherwise: Match(source: nil, tier: .none, value: nil))
        return InputSourceMatchResult(source: sources.named(match.source), tier: match.tier, matchedValue: match.value)
    }

    public static func selectableSources(from sources: [InputSourceInfo]) -> [InputSourceInfo] {
        sources.named(Core.ask("match.selectable", ["sources": sources]))
    }

    /// Newly appearing IDs that are selectable, preserving the current scan's order.
    public static func newSelectableSources(previous: [InputSourceInfo], current: [InputSourceInfo]) -> [InputSourceInfo] {
        current.named(Core.ask("match.added", ["previous": previous, "sources": current]))
    }
}

/// Explains the actual matcher result relative to the slot's first preferred ID.
public enum SlotMatchExplanation: Equatable, Sendable {
    case pinned
    case unavailablePreferred(preferredID: String, using: InputSourceInfo)
    case automatic(source: InputSourceInfo)
    case unmatched

    public static func resolve(for role: InputRole, sources: [InputSourceInfo], config: SwitcherConfig) -> Self {
        struct Explanation: Decodable {
            let kind: String
            let preferred: String?
            let source: String?
        }
        let answer = config.ask("match.explain", ["slot": role, "sources": sources],
                                otherwise: Explanation(kind: "unmatched", preferred: nil, source: nil))
        return switch (answer.kind, sources.named(answer.source)) {
        case ("pinned", _): .pinned
        case let ("unavailablePreferred", source?): .unavailablePreferred(preferredID: answer.preferred ?? "", using: source)
        case let ("automatic", source?): .automatic(source: source)
        default: .unmatched
        }
    }
}

/// How a selectable input source currently participates in the slot board.
/// A declared first preference owns a source even if another slot also happens
/// to resolve to it through a fallback rule.
public enum SlotSourceUsage: Equatable, Sendable {
    case available
    case owned(by: InputRole)
    case resolved(by: InputRole, tier: InputSourceMatchTier)
}

/// Shared menu/execution policy. Ownership means the first declared preferred ID,
/// not a fallback match or an entry in a legacy slot's history.
public enum SlotSourceSelection: Equatable, Sendable {
    case unchanged
    case assign
    case swap(with: InputRole)
    case usedBy(InputRole)
    case unavailable

    public var isEnabled: Bool {
        switch self {
        case .unchanged, .assign, .swap: true
        case .usedBy, .unavailable: false
        }
    }
}

extension SwitcherConfig {
    private struct Use: Decodable {
        let kind: String
        let slot: InputRole?
        let tier: InputSourceMatchTier?
    }

    /// Returns the source's first slot-board use. First-preference ownership
    /// always wins; otherwise the first slot in board order whose matcher
    /// resolves to this source supplies the fallback usage.
    public func sourceUsage(of source: InputSourceInfo, among sources: [InputSourceInfo]) -> SlotSourceUsage {
        let use = ask("slots.usage", ["source": source, "sources": sources], otherwise: Use(kind: "available", slot: nil, tier: nil))
        return switch (use.kind, use.slot) {
        case let ("owned", slot?): .owned(by: slot)
        case let ("resolved", slot?): .resolved(by: slot, tier: use.tier ?? .none)
        default: .available
        }
    }

    public func inputSourceSelection(_ source: InputSourceInfo, for role: InputRole,
                                     sources: [InputSourceInfo]) -> SlotSourceSelection {
        let use = ask("slots.selection", ["source": source, "slot": role, "sources": sources],
                      otherwise: Use(kind: "unavailable", slot: nil, tier: nil))
        return switch (use.kind, use.slot) {
        case ("unchanged", _): .unchanged
        case ("assign", _): .assign
        case let ("swap", slot?): .swap(with: slot)
        case let ("usedBy", slot?): .usedBy(slot)
        default: .unavailable
        }
    }

    public func selectingInputSource(_ source: InputSourceInfo, for role: InputRole,
                                     sources: [InputSourceInfo]) throws -> SwitcherConfig {
        try changed(by: "slots.select", ["source": source, "slot": role, "sources": sources], orThrow: SlotError.self)
    }

    /// Atomically exchanges declared first preferences, leaving identity, triggers,
    /// and legacy matching rules/history attached to their original slots.
    public func swappingInputSources(between first: InputRole, and second: InputRole,
                                     sources: [InputSourceInfo]) throws -> SwitcherConfig {
        try changed(by: "slots.swap", ["first": first, "second": second, "sources": sources], orThrow: SlotError.self)
    }

    public mutating func pinInputSourceID(_ id: String, for role: InputRole) {
        self = changed(by: "match.pin", ["source": id, "slot": role])
    }

    public mutating func sanitizePreferredIDs(using sources: [InputSourceInfo]) {
        self = changed(by: "match.sanitize", ["sources": sources])
    }
}
