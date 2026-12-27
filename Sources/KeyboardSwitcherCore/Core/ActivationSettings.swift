import CmdimeCore
import Foundation

/// What to select when an app comes to the front, before comparing with the source it arrived with.
public enum AppActivationTarget: Equatable, Sendable {
    case none
    /// A concrete source App Memory remembered.
    case source(String)
    case slot(InputRole)
}

extension AppActivationTarget: Decodable {
    private enum CodingKeys: String, CodingKey {
        case kind, source, slot
    }

    public init(from decoder: any Decoder) throws {
        let answer = try decoder.container(keyedBy: CodingKeys.self)
        self = switch try answer.decode(String.self, forKey: .kind) {
        case "source": .source(try answer.decode(String.self, forKey: .source))
        case "slot": .slot(try answer.decode(InputRole.self, forKey: .slot))
        default: .none
        }
    }
}

/// The per-app settings the activation layer follows, taken from the config in one piece.
public struct AppActivationSettings: Equatable, Sendable {
    public var remembersPerApp: Bool
    public var rules: [String: AppRule]
    /// For an app with no rule and nothing remembered; nil leaves the source unchanged.
    public var defaultSlot: InputRole?
    /// For a launcher panel with no rule and nothing remembered, before the default slot: people
    /// search a launcher in English. Nil when no slot is English.
    public var launcherSlot: InputRole?
    public var restoresAfterPasswordField: Bool
    /// Slots that exist: a rule or default naming a deleted slot does nothing.
    public var slotIDs: Set<InputRole>
    /// Website rules, one per domain. On the page in front of a browser a matching one beats the
    /// browser's own slot rule, its memory and the default slot.
    public var websiteRules: [WebsiteRule]
    /// Program rules, one per exact name; paused rules are retained but never applied.
    public var programRules: [ProgramRule]
    public var programRulesPaused: Bool
    /// Another machine's Herdr is read over CmdIME's own ssh connection, not the herdr CLI.
    public var readsHerdrMachinesOverSSH: Bool

    public init(
        remembersPerApp: Bool = false,
        rules: [AppRule] = [],
        defaultSlot: InputRole? = nil,
        restoresAfterPasswordField: Bool = false,
        slotIDs: Set<InputRole> = [],
        websiteRules: [WebsiteRule] = [],
        programRules: [ProgramRule] = [],
        programRulesPaused: Bool = false,
        readsHerdrMachinesOverSSH: Bool = false,
        launcherSlot: InputRole? = nil
    ) {
        self.remembersPerApp = remembersPerApp
        // A later duplicate wins, the same as `setting(_:)` replacing in place.
        self.rules = Dictionary(rules.map { ($0.appID, $0) }, uniquingKeysWith: { _, later in later })
        self.defaultSlot = defaultSlot
        self.restoresAfterPasswordField = restoresAfterPasswordField
        self.slotIDs = slotIDs
        self.websiteRules = websiteRules
        self.programRules = programRules
        self.programRulesPaused = programRulesPaused
        self.readsHerdrMachinesOverSSH = readsHerdrMachinesOverSSH
        self.launcherSlot = launcherSlot
    }

    public init(config: SwitcherConfig) {
        self = config.ask("rules.settings", otherwise: AppActivationSettings())
    }

    /// The program rules' targets by name.
    public var programTargets: [String: AppRuleTarget] {
        Dictionary(programRules.uniquedByName().map { ($0.name, $0.target) }, uniquingKeysWith: { _, later in later })
    }

    /// Whether anything needs to follow app activations at all.
    public var isAnythingOn: Bool {
        Core.ask("rules.isAnythingOn", ["settings": self], otherwise: false)
    }

    /// Whether the pages of browser `appID` are read: only with a website rule to apply, and never
    /// for a "Keep as is" browser, where CmdIME changes nothing.
    public func watchesWebsites(in appID: String) -> Bool {
        about(appID).watchesWebsites
    }

    /// What the website rule for `domain` selects: nothing for a "Keep as is" site or a deleted
    /// slot. Nil when there is no such rule.
    public func websiteTarget(forRule domain: String) -> AppActivationTarget? {
        Core.ask("rules.ofPage", ["settings": self, "kind": "browser", "key": domain])
    }

    /// A Keep as is app is never queried, even when a program inside it has a rule.
    public func watchesPrograms(in appID: String) -> Bool {
        about(appID).watchesPrograms
    }

    /// Nil for no active rule; no switch for Keep as is or a deleted slot.
    public func programTarget(forRule name: String) -> AppActivationTarget? {
        Core.ask("rules.ofPage", ["settings": self, "kind": "terminal", "key": name])
    }

    /// "Keep as is" means CmdIME never changes the input source in that app, Password Put-back included.
    public func leavesSourceAlone(in appID: String) -> Bool {
        about(appID).leavesSourceAlone
    }

    /// Whether the source used in `appID` is recorded. A rule decides for its own app: "keep as is"
    /// never, a slot rule only with "remember instead" (even while App Memory is off globally).
    public func usesMemory(for appID: String) -> Bool {
        about(appID).usesMemory
    }

    /// App Rule beats App Memory unless the rule says "remember instead"; the default slot only
    /// covers an app with neither.
    public func target(for appID: String, rememberedSourceID: String?) -> AppActivationTarget {
        about(appID, remembered: rememberedSourceID).target
    }

    private struct AboutApp: Decodable {
        let target: AppActivationTarget
        let usesMemory: Bool
        let leavesSourceAlone: Bool
        let watchesWebsites: Bool
        let watchesPrograms: Bool

        static let leftAlone = AboutApp(
            target: .none, usesMemory: false, leavesSourceAlone: true, watchesWebsites: false, watchesPrograms: false
        )
    }

    private func about(_ appID: String, remembered: String? = nil) -> AboutApp {
        Core.ask("rules.ofApp", ["settings": self, "app": appID, "remembered": remembered], otherwise: .leftAlone)
    }
}

/// As the core has them: the rules are a list there.
extension AppActivationSettings: Codable {
    private enum CodingKeys: String, CodingKey {
        case remembersPerApp, rules, defaultSlot, launcherSlot, restoresAfterPasswordField, slotIDs
        case websiteRules, programRules, programRulesPaused, readsHerdrMachinesOverSSH
    }

    public init(from decoder: any Decoder) throws {
        let stored = try decoder.container(keyedBy: CodingKeys.self)
        self.init(
            remembersPerApp: try stored.decode(Bool.self, forKey: .remembersPerApp),
            rules: try stored.decode([AppRule].self, forKey: .rules),
            defaultSlot: try stored.decodeIfPresent(InputRole.self, forKey: .defaultSlot),
            restoresAfterPasswordField: try stored.decode(Bool.self, forKey: .restoresAfterPasswordField),
            slotIDs: try stored.decode(Set<InputRole>.self, forKey: .slotIDs),
            websiteRules: try stored.decode([WebsiteRule].self, forKey: .websiteRules),
            programRules: try stored.decode([ProgramRule].self, forKey: .programRules),
            programRulesPaused: try stored.decode(Bool.self, forKey: .programRulesPaused),
            readsHerdrMachinesOverSSH: try stored.decode(Bool.self, forKey: .readsHerdrMachinesOverSSH),
            launcherSlot: try stored.decodeIfPresent(InputRole.self, forKey: .launcherSlot)
        )
    }

    public func encode(to encoder: any Encoder) throws {
        var stored = encoder.container(keyedBy: CodingKeys.self)
        try stored.encode(remembersPerApp, forKey: .remembersPerApp)
        try stored.encode(Array(rules.values), forKey: .rules)
        try stored.encodeIfPresent(defaultSlot, forKey: .defaultSlot)
        try stored.encodeIfPresent(launcherSlot, forKey: .launcherSlot)
        try stored.encode(restoresAfterPasswordField, forKey: .restoresAfterPasswordField)
        try stored.encode(slotIDs, forKey: .slotIDs)
        try stored.encode(websiteRules, forKey: .websiteRules)
        try stored.encode(programRules, forKey: .programRules)
        try stored.encode(programRulesPaused, forKey: .programRulesPaused)
        try stored.encode(readsHerdrMachinesOverSSH, forKey: .readsHerdrMachinesOverSSH)
    }
}
