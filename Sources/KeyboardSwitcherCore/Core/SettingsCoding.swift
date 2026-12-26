import CmdimeCore
import Foundation

/// The settings between this app and the core, each under its name in the settings file. What the core
/// leaves out has its default. A file goes through the core first: see `SwitcherConfig.init(from:)`.
struct Settings: Codable, Sendable {
    var config: SwitcherConfig

    init(config: SwitcherConfig) {
        self.config = config
    }

    init(from decoder: any Decoder) throws {
        let stored = try decoder.container(keyedBy: Name.self)
        config = SwitcherConfig(slots: [], bindings: [], inputSources: [:])
        for field in Self.fields {
            try field.read(&config, stored)
        }
    }

    func encode(to encoder: any Encoder) throws {
        var stored = encoder.container(keyedBy: Name.self)
        for field in Self.fields {
            try field.write(config, &stored)
        }
    }

    private static let fields: [Field] = [
        Field("version", \.version),
        Field("hasCompletedSetup", \.hasCompletedSetup),
        Field("lastSeenWhatsNewVersion", \.lastSeenWhatsNewVersion),
        Field("slots", \.slots),
        Field("showSwitchIndicator", \.showSwitchIndicator),
        Field("switchIndicatorSizeFactor", \.switchIndicatorSizeFactor),
        Field("switchIndicatorColorStyle", \.switchIndicatorColorStyle),
        Field("switchIndicatorContentStyle", \.switchIndicatorContentStyle),
        Field("switchIndicatorCustomColorHex", \.switchIndicatorCustomColorHex),
        Field("switchIndicatorCustomRoleColorHexes", \.switchIndicatorCustomRoleColorHexes),
        Field("switchIndicatorThemeID", \.switchIndicatorThemeID),
        Field("switchIndicatorBehavior", \.switchIndicatorBehavior),
        Field("rememberInputSourcePerApp", \.rememberInputSourcePerApp),
        Field("appRules", \.appRules),
        Field("websiteRules", \.websiteRules),
        Field("programRules", \.programRules),
        Field("programRulesPaused", \.programRulesPaused),
        Field("herdrMachinesOverSSH", \.readsHerdrMachinesOverSSH),
        Field("appDefaultSlot", \.appDefaultSlot),
        Field("launcherDefault", \.launcherDefault),
        Field("restoreAfterPasswordField", \.restoreAfterPasswordField),
        Field("showCapsLockIndicator", \.showCapsLockIndicator),
        Field("autoSpaceBetweenChineseAndEnglish", \.autoSpaceBetweenChineseAndEnglish),
        Field("bindings", \.bindings),
        Field("inputSources", \.inputSources),
    ]

    private struct Field: Sendable {
        let read: @Sendable (inout SwitcherConfig, KeyedDecodingContainer<Name>) throws -> Void
        let write: @Sendable (SwitcherConfig, inout KeyedEncodingContainer<Name>) throws -> Void

        init<Value: Codable & Sendable>(_ name: String, _ path: WritableKeyPath<SwitcherConfig, Value> & Sendable) {
            let name = Name(stringValue: name)
            read = { config, stored in
                if let value = try stored.decodeIfPresent(Value.self, forKey: name) { config[keyPath: path] = value }
            }
            write = { config, stored in
                try stored.encode(config[keyPath: path], forKey: name)
            }
        }
    }

    private struct Name: CodingKey {
        let stringValue: String
        var intValue: Int? { nil }

        init(stringValue: String) {
            self.stringValue = stringValue
        }

        init?(intValue: Int) {
            nil
        }
    }
}

/// Settings read from anywhere, whatever version wrote them, and written as the settings file has them.
extension SwitcherConfig: Codable {
    public init(from decoder: any Decoder) throws {
        let input: CoreInput = ["config": try JSONValue(from: decoder), "knownOnly": true]
        do {
            self = try Core.ask("config.read", input, orThrow: NotSettings.self, as: SettingsFile.Answer.self).settings()
        } catch let refusal as NotSettings {
            throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: refusal.reason))
        }
    }

    /// What was to be decoded holds no settings. Anything else the core says instead of an answer is a fault.
    private struct NotSettings: CoreRefusal {
        let reason: String

        init?(_ error: CoreError) {
            guard error.kind == "unreadableInput" else { return nil }
            reason = error.about(as: String.self) ?? error.kind
        }
    }

    public func encode(to encoder: any Encoder) throws {
        struct Written: Decodable {
            let config: JSONValue
        }
        let input: CoreInput = ["config": Settings(config: self)]
        try Core.askOrThrow("config.read", input, as: Written.self).config.encode(to: encoder)
    }
}

extension KeyTrigger {
    private enum CodingKeys: String, CodingKey {
        case kind, gesture, keyCode, keyName, modifiers, modifierSides
    }

    public init(from decoder: any Decoder) throws {
        let stored = try decoder.container(keyedBy: CodingKeys.self)
        let modifiers = try stored.decode([Modifier].self, forKey: .modifiers)
        self.init(
            kind: try stored.decode(TriggerKind.self, forKey: .kind),
            keyCode: try stored.decode(Int.self, forKey: .keyCode),
            keyName: try stored.decode(String.self, forKey: .keyName),
            modifiers: modifiers,
            modifierSides: try stored.decodeIfPresent([Modifier: ModifierSide].self, forKey: .modifierSides) ?? [:],
            gesture: try stored.decode(TriggerGesture.self, forKey: .gesture)
        )
        // In the order they came, which a comparison sees.
        self.modifiers = modifiers
    }

    public func encode(to encoder: any Encoder) throws {
        var stored = encoder.container(keyedBy: CodingKeys.self)
        try stored.encode(kind, forKey: .kind)
        try stored.encode(gesture, forKey: .gesture)
        try stored.encode(keyCode, forKey: .keyCode)
        try stored.encode(keyName, forKey: .keyName)
        try stored.encode(modifiers, forKey: .modifiers)
        try stored.encodeIfPresent(modifierSides.isEmpty ? nil : modifierSides, forKey: .modifierSides)
    }
}

/// A dictionary by modifier is an object in JSON, not a list.
extension Modifier: CodingKeyRepresentable {}

/// JSON of any kind, for what only passes through.
enum JSONValue: Codable, Equatable, Sendable {
    case null
    case bool(Bool)
    case whole(Int)
    case number(Double)
    case text(String)
    case list([JSONValue])
    case object([String: JSONValue])

    init(from decoder: any Decoder) throws {
        let value = try decoder.singleValueContainer()
        // A wrong guess costs far more than a right one, so the common kinds come first.
        if value.decodeNil() {
            self = .null
        } else if let text = try? value.decode(String.self) {
            self = .text(text)
        } else if let object = try? value.decode([String: JSONValue].self) {
            self = .object(object)
        } else if let bool = try? value.decode(Bool.self) {
            self = .bool(bool)
        } else if let whole = try? value.decode(Int.self) {
            self = .whole(whole)
        } else if let number = try? value.decode(Double.self) {
            self = .number(number)
        } else {
            self = .list(try value.decode([JSONValue].self))
        }
    }

    func encode(to encoder: any Encoder) throws {
        var value = encoder.singleValueContainer()
        switch self {
        case .null: try value.encodeNil()
        case let .bool(bool): try value.encode(bool)
        case let .whole(whole): try value.encode(whole)
        case let .number(number): try value.encode(number)
        case let .text(text): try value.encode(text)
        case let .list(list): try value.encode(list)
        case let .object(object): try value.encode(object)
        }
    }
}
