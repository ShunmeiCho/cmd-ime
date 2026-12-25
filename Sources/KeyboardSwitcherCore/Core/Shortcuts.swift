import CmdimeCore
import Foundation

public enum ShortcutParserError: Error, Equatable, LocalizedError {
    case empty
    case unknownKey(String)
    case missingKey(String)
    case duplicateModifier(String)

    public var errorDescription: String? {
        switch self {
        case .empty:
            CoreLocalization.text("Shortcut is empty.")
        case let .unknownKey(key):
            CoreLocalization.text("Unknown key: %@.", String(describing: key))
        case let .missingKey(shortcut):
            CoreLocalization.text("Shortcut needs a non-modifier key: %@.", String(describing: shortcut))
        case let .duplicateModifier(modifier):
            CoreLocalization.text("Duplicate modifier: %@.", String(describing: modifier))
        }
    }
}

extension ShortcutParserError: CoreRefusal {
    init?(_ error: CoreError) {
        let text = error.about(as: String.self) ?? ""
        switch error.kind {
        case "empty": self = .empty
        case "unknownKey": self = .unknownKey(text)
        case "missingKey": self = .missingKey(text)
        case "duplicateModifier": self = .duplicateModifier(text)
        default: return nil
        }
    }
}

public enum ShortcutParser {
    public static func parse(_ rawValue: String) throws -> KeyTrigger {
        try Core.ask("shortcut.parse", ["text": rawValue], orThrow: ShortcutParserError.self)
    }
}

extension KeyTrigger {
    private struct Names: Decodable {
        let text: String
        let modifiers: [String]
    }

    private static let names = LastAnswers<KeyTrigger, Names>(keeping: 16)

    private var names: Names {
        Self.names.answer(to: self) {
            Core.ask("shortcut.text", ["trigger": self], otherwise: Names(text: keyName, modifiers: modifiers.map(\.rawValue)))
        }
    }

    public var displayName: String { names.text }

    /// The chord's modifiers as key names: `left-option` where a side is required, else `option`.
    public var modifierKeyNames: [String] { names.modifiers }
}
