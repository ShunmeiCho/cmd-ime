import CmdimeCore
import Foundation

/// The decisions behind `keyboardctl source`, which editor plugins written for `im-select` and `macism`
/// call unchanged: read prints one input source id, write takes one and prints nothing.
public enum SourceCommandPolicy {
    private struct Tables: Decodable {
        let verbs: Set<String>
        let flags: Set<String>
        let selectOnly: String
    }

    private static let tables: Tables = Core.ask("source.tables", otherwise: Tables(verbs: [], flags: [], selectOnly: ""))

    /// What the arguments after the `source` noun asked for.
    public enum Request: Equatable {
        case read
        /// `waitMilliseconds` caps how long the confirmation may retry; nil uses the default ladder.
        case select(id: String, waitMilliseconds: Int?)
    }

    /// Why an id cannot be selected. The three cases are separate because the user's next
    /// action differs: install it, enable it, or pick a different id.
    public enum Rejection: Equatable {
        case unknown(id: String)
        case installedButNotEnabled(id: String)
        case notAKeyboardSource(id: String)

        fileprivate enum Kind: String, Codable {
            case unknown, installedButNotEnabled, notAKeyboardSource
        }

        public var message: String {
            let (kind, id): (Kind, String) = switch self {
            case let .unknown(id): (.unknown, id)
            case let .installedButNotEnabled(id): (.installedButNotEnabled, id)
            case let .notAKeyboardSource(id): (.notAKeyboardSource, id)
            }
            return Core.ask("source.rejectionMessage", ["rejection": kind, "source": id], otherwise: "\(id): \(kind)")
        }
    }

    /// The verbs `source` accepts. Every other token after `source` is an input source id.
    public static let verbs: Set<String> = tables.verbs

    /// Flags the command understands, so they can be stripped before positional parsing.
    public static let flags: Set<String> = tables.flags

    /// Selects and sends no key at all, not even the Kana key an input method may need first. For
    /// a caller that sends that key itself after its own checks, as the reliability lab does.
    public static let selectOnlyFlag = tables.selectOnly

    /// The command line of a child process that must only select.
    public static func selectOnlyArguments(id: String) -> [String] {
        Core.ask("source.selectOnlyArguments", ["source": id])
    }

    /// What `source <id>` has to do once the id itself is acceptable.
    public enum SelectionStep: Equatable {
        case alreadyCurrent
        /// The Kana key has to be posted first, which this process may not do.
        case needsAccessibility
        case select(postsKana: Bool)
    }

    public static func selectionStep(
        target: InputSourceInfo,
        current: InputSourceInfo?,
        userRecipes: [ActivationRecipe],
        canPostKeys: Bool,
        arguments: [String]
    ) -> SelectionStep {
        struct Step: Decodable {
            enum Kind: String, Decodable {
                case alreadyCurrent, needsAccessibility, select
            }
            let kind: Kind
            let postsKana: Bool?
        }
        let step = Core.ask("source.step", [
            "target": target, "current": current, "recipes": userRecipes, "canPostKeys": canPostKeys, "arguments": arguments,
        ], otherwise: Step(kind: .needsAccessibility, postsKana: nil))
        return switch step.kind {
        case .alreadyCurrent: .alreadyCurrent
        case .needsAccessibility: .needsAccessibility
        case .select: .select(postsKana: step.postsKana == true)
        }
    }

    public static func parse(_ arguments: [String]) -> Request {
        struct Parsed: Decodable {
            let source: String?
            let waitMs: Int?
        }
        let parsed = Core.ask("source.parse", ["arguments": arguments], otherwise: Parsed(source: nil, waitMs: nil))
        return parsed.source.map { .select(id: $0, waitMilliseconds: parsed.waitMs) } ?? .read
    }

    /// True when a bare first argument should be read as an input source id rather than a mistyped command.
    public static func looksLikeInputSourceID(_ token: String, knownCommands: Set<String>) -> Bool {
        Core.ask("source.looksLikeID", ["word": token, "commands": knownCommands], otherwise: false)
    }

    /// `selectable` and `keyboardSources` come from the live system; `isInstalled` answers the
    /// disabled-versus-absent question that the selectable list alone cannot.
    public static func rejection(
        for id: String,
        selectable: [String],
        keyboardSources: Set<String>,
        isInstalled: Bool
    ) -> Rejection? {
        let kind = Core.ask("source.rejection", [
            "source": id, "selectable": selectable, "keyboardSources": keyboardSources, "isInstalled": isInstalled,
        ], as: Rejection.Kind?.self, otherwise: .unknown)
        return switch kind {
        case .unknown: .unknown(id: id)
        case .installedButNotEnabled: .installedButNotEnabled(id: id)
        case .notAKeyboardSource: .notAKeyboardSource(id: id)
        case nil: nil
        }
    }

    /// Retrying a selection is only ours to do while nothing else has moved the input source.
    public static func shouldRetrySelection(current: String?, target: String, previous: String?) -> Bool {
        Core.ask("source.shouldRetry", ["current": current, "target": target, "previous": previous], otherwise: false)
    }
}
