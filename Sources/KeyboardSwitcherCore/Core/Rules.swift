import CmdimeCore
import Foundation

/// What an App Rule (CONTEXT.md) does when its app comes to the front.
public enum AppRuleTarget: Hashable, Sendable {
    /// Select this slot, with the slot's fallback and activation recipe.
    case slot(InputRole)
    /// Leave the input source alone, and keep the app out of App Memory (remote desktops,
    /// virtual machines, games).
    case keepAsIs
}

/// A per-app rule the user created. Persisted in config.json, keyed by app id (bundle id, or
/// the executable path for an app without one).
public struct AppRule: Hashable, Sendable {
    public var appID: String
    /// The app's name when the rule was made, shown when the app is not installed any more.
    public var name: String?
    public var target: AppRuleTarget
    /// Restore the source last used in the app, and use the rule only on a first visit. Meaningless
    /// for `keepAsIs`, which never restores.
    public var rememberInstead: Bool

    public init(appID: String, name: String? = nil, target: AppRuleTarget, rememberInstead: Bool = false) {
        self.appID = appID
        self.name = name
        self.target = target
        self.rememberInstead = rememberInstead
    }
}

/// A per-website rule the user created: the page in front on this domain gets the target, in every
/// browser. Persisted in config.json, one rule per domain.
public struct WebsiteRule: Hashable, Sendable {
    /// What `domain` is compared with. Only whole-host matching exists; a rule with a kind this
    /// build does not know is dropped on decode, never applied as a domain rule.
    public enum Match: String, Codable, Sendable {
        case domain
    }

    public var match: Match
    /// A lowercase ASCII (punycode) host: no scheme, port, path or trailing dot.
    public var domain: String
    public var includesSubdomains: Bool
    public var target: AppRuleTarget

    public init(match: Match = .domain, domain: String, includesSubdomains: Bool = true, target: AppRuleTarget) {
        self.match = match
        self.domain = domain
        self.includesSubdomains = includesSubdomains
        self.target = target
    }
}

/// A rule for the foreground program in a terminal pane, keyed by its exact, case-sensitive name.
public struct ProgramRule: Hashable, Sendable {
    public var name: String
    public var target: AppRuleTarget

    public init(name: String, target: AppRuleTarget) {
        self.name = name
        self.target = target
    }
}

// MARK: - As the settings file has them

/// The target beside a rule's own keys. "Keep as is" is one word for apps and websites and another
/// for programs.
private struct StoredTarget: Codable {
    let kind: String
    let slot: InputRole?

    init(_ target: AppRuleTarget, keep: String) {
        switch target {
        case let .slot(slot): (kind, self.slot) = ("slot", slot)
        case .keepAsIs: (kind, slot) = (keep, nil)
        }
    }

    static func read(from decoder: any Decoder, keep: String) throws -> AppRuleTarget {
        let stored = try decoder.container(keyedBy: CodingKeys.self)
        switch try stored.decode(String.self, forKey: .kind) {
        case "slot": return .slot(try stored.decode(InputRole.self, forKey: .slot))
        case keep: return .keepAsIs
        case let kind: throw DecodingError.dataCorruptedError(forKey: .kind, in: stored, debugDescription: "unknown kind \(kind)")
        }
    }
}

extension AppRule: Codable {
    private enum CodingKeys: String, CodingKey {
        case appID = "app"
        case name
        case rememberInstead
    }

    public init(from decoder: any Decoder) throws {
        let stored = try decoder.container(keyedBy: CodingKeys.self)
        self.init(
            appID: try stored.decode(String.self, forKey: .appID),
            name: try stored.decodeIfPresent(String.self, forKey: .name),
            target: try StoredTarget.read(from: decoder, keep: "keepAsIs"),
            rememberInstead: try stored.decodeIfPresent(Bool.self, forKey: .rememberInstead) ?? false
        )
    }

    public func encode(to encoder: any Encoder) throws {
        var stored = encoder.container(keyedBy: CodingKeys.self)
        try stored.encode(appID, forKey: .appID)
        try stored.encodeIfPresent(name, forKey: .name)
        try stored.encode(rememberInstead, forKey: .rememberInstead)
        try StoredTarget(target, keep: "keepAsIs").encode(to: encoder)
    }
}

extension WebsiteRule: Codable {
    private enum CodingKeys: String, CodingKey {
        case match
        case domain
        case includesSubdomains = "subdomains"
    }

    public init(from decoder: any Decoder) throws {
        let stored = try decoder.container(keyedBy: CodingKeys.self)
        self.init(
            match: try stored.decodeIfPresent(Match.self, forKey: .match) ?? .domain,
            domain: try stored.decode(String.self, forKey: .domain),
            includesSubdomains: try stored.decodeIfPresent(Bool.self, forKey: .includesSubdomains) ?? true,
            target: try StoredTarget.read(from: decoder, keep: "keepAsIs")
        )
    }

    public func encode(to encoder: any Encoder) throws {
        var stored = encoder.container(keyedBy: CodingKeys.self)
        try stored.encode(match, forKey: .match)
        try stored.encode(domain, forKey: .domain)
        try stored.encode(includesSubdomains, forKey: .includesSubdomains)
        try StoredTarget(target, keep: "keepAsIs").encode(to: encoder)
    }
}

extension ProgramRule: Codable {
    private enum CodingKeys: String, CodingKey {
        case name
    }

    public init(from decoder: any Decoder) throws {
        let stored = try decoder.container(keyedBy: CodingKeys.self)
        self.init(name: try stored.decode(String.self, forKey: .name), target: try StoredTarget.read(from: decoder, keep: "keep"))
    }

    public func encode(to encoder: any Encoder) throws {
        var stored = encoder.container(keyedBy: CodingKeys.self)
        try stored.encode(name, forKey: .name)
        try StoredTarget(target, keep: "keep").encode(to: encoder)
    }
}

// MARK: - In the settings

extension SwitcherConfig {
    public func appRule(for appID: String) -> AppRule? {
        ask("rules.app", ["app": appID])
    }

    /// Adds the rule, or replaces the one for the same app where it stands.
    public func setting(_ rule: AppRule) -> SwitcherConfig {
        changed(by: "rules.setApp", ["rule": rule])
    }

    public func removingAppRule(for appID: String) -> SwitcherConfig {
        changed(by: "rules.removeApp", ["app": appID])
    }

    public func websiteRule(for domain: String) -> WebsiteRule? {
        ask("rules.website", ["domain": domain])
    }

    /// Adds the rule, or replaces the one for the same domain where it stands.
    public func setting(_ rule: WebsiteRule) -> SwitcherConfig {
        changed(by: "rules.setWebsite", ["rule": rule])
    }

    public func removingWebsiteRule(for domain: String) -> SwitcherConfig {
        changed(by: "rules.removeWebsite", ["domain": domain])
    }

    public func programRule(for name: String) -> ProgramRule? {
        ProgramRuleMatcher.match(name: name, in: programRules)
    }

    /// Adds a rule, or replaces the rule for the same exact name in place.
    public func setting(_ rule: ProgramRule) -> SwitcherConfig {
        changed(by: "rules.setProgram", ["rule": rule])
    }

    public func removingProgramRule(for name: String) -> SwitcherConfig {
        changed(by: "rules.removeProgram", ["name": name])
    }

    public func settingProgramRulesPaused(_ paused: Bool) -> SwitcherConfig {
        var copy = self
        copy.programRulesPaused = paused
        return copy
    }

    public func settingReadsHerdrMachinesOverSSH(_ isOn: Bool) -> SwitcherConfig {
        var copy = self
        copy.readsHerdrMachinesOverSSH = isOn
        return copy
    }
}

extension [WebsiteRule] {
    /// One rule per domain: a later duplicate replaces the earlier one where it stands.
    func uniquedByDomain() -> [WebsiteRule] {
        Core.ask("rules.onePerDomain", ["rules": self], otherwise: self)
    }
}

extension [ProgramRule] {
    /// A later duplicate replaces the earlier rule where it stood.
    func uniquedByName() -> [ProgramRule] {
        Core.ask("rules.onePerName", ["rules": self], otherwise: self)
    }
}

// MARK: - Matching

/// Which website rule covers a host.
public enum WebsiteRuleMatcher {
    /// `host` as `WebsiteHost.host(of:)` gives it. A rule matches its own domain, and with
    /// subdomains on any host ending in "." + domain; an IP address matches only exactly. The
    /// longest matching domain wins, so the answer does not depend on the order of the list.
    public static func match(host: String, in rules: [WebsiteRule]) -> WebsiteRule? {
        Core.ask("rules.matching", ["host": host, "rules": rules])
    }
}

public enum ProgramRuleMatcher {
    public static func match(name: String, in rules: [ProgramRule]) -> ProgramRule? {
        Core.ask("rules.program", ["name": name, "rules": rules])
    }
}

public enum ProgramName {
    /// A command name, not a path or a command line. Case is significant.
    public static func normalized(userInput: String) -> String? {
        Core.ask("rules.programName", ["text": userInput])
    }
}

/// The host a website rule is compared with, taken from a page address or from what the user typed.
/// Foundation splits an address, so an international name reads as the system reads it.
public enum WebsiteHost {
    private struct Address: Encodable {
        let scheme: String?
        let host: String?

        init(_ url: URL) {
            scheme = url.scheme
            host = url.host
        }
    }

    /// The host of an http or https address: lowercase, without the port or a trailing dot. Nil for
    /// every other scheme (`file:`, `about:`, `chrome:`) and for an address with no host.
    public static func host(of url: URL) -> String? {
        Core.ask("website.host", ["address": Address(url)])
    }

    /// What a rule stores for a domain the user typed: `example.com`, `*.example.com` or a pasted
    /// address, reduced to its host. `www.` is kept as typed. An international name is stored as
    /// the punycode host `URL(string:)` gives; where that gives no ASCII host the input is refused,
    /// as is anything that is not a host name or an IP address.
    ///
    /// `includesSubdomains` is true unless the host is an IP address, which has no subdomains.
    public static func normalized(userInput: String) -> (domain: String, includesSubdomains: Bool)? {
        struct Domain: Decodable {
            let domain: String
            let includesSubdomains: Bool
        }
        var parsed: [String: Address] = [:]
        for address in Core.ask("website.toParse", ["text": userInput], as: [String].self) {
            parsed[address] = URL(string: address).map(Address.init)
        }
        return Core.ask("website.domain", ["text": userInput, "parsed": parsed], as: Domain?.self)
            .map { ($0.domain, $0.includesSubdomains) }
    }
}
