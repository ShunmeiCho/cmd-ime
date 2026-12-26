import CmdimeCore
import Foundation

extension SwitchActivationPolicy {
    struct Plan: Decodable {
        let strategy: SwitchActivationStrategy
        let needsKana: Bool
        /// From the Kana key to the select.
        let delay: TimeInterval

        /// What a source gets that no recipe is for.
        static let plain = Plan(strategy: .select, needsKana: false, delay: 0)

        private enum CodingKeys: String, CodingKey {
            case strategy, needsKana, delayMs
        }

        private init(strategy: SwitchActivationStrategy, needsKana: Bool, delay: TimeInterval) {
            (self.strategy, self.needsKana, self.delay) = (strategy, needsKana, delay)
        }

        init(from decoder: any Decoder) throws {
            let values = try decoder.container(keyedBy: CodingKeys.self)
            strategy = try values.decode(SwitchActivationStrategy.self, forKey: .strategy)
            needsKana = try values.decode(Bool.self, forKey: .needsKana)
            delay = TimeInterval(try values.decode(Int.self, forKey: .delayMs)) / 1000
        }
    }

    /// The user's recipes win over the built-in ones, so a `select` recipe can switch one off.
    static func plan(for target: InputSourceInfo, from current: InputSourceInfo? = nil, _ userRecipes: [ActivationRecipe]) -> Plan {
        Core.ask("recipe.plan", ["target": target, "current": current, "recipes": userRecipes], otherwise: .plain)
    }

    /// Input methods measured to need more than a plain select.
    public static let builtInRecipes: [ActivationRecipe] = Core.ask("recipe.builtIn")

    public static func strategy(for target: InputSourceInfo, userRecipes: [ActivationRecipe] = []) -> SwitchActivationStrategy {
        plan(for: target, userRecipes).strategy
    }

    public static func kanaToSelectDelay(for target: InputSourceInfo, userRecipes: [ActivationRecipe] = []) -> TimeInterval {
        plan(for: target, userRecipes).delay
    }

    /// Time the Kana switch needs before the slot's source is selected, where no recipe says otherwise.
    public static let kanaToSelectDelay: TimeInterval = kanaToSelectDelay(
        for: InputSourceInfo(id: "", localizedName: "", languages: [], isSelectCapable: false)
    )

    /// Kana only switches to Japanese sources, and inside Japanese the system no longer switches on it:
    /// the app would get the key.
    public static func needsKanaPrelude(target: InputSourceInfo, current: InputSourceInfo?, userRecipes: [ActivationRecipe] = []) -> Bool {
        plan(for: target, from: current, userRecipes).needsKana
    }
}

/// Reads the user's activation recipes from `activation-recipes.json` beside the config file.
/// A separate file on purpose: older versions ignore it, and saving settings never rewrites it.
///
///     { "recipes": [ { "sourceIDPrefix": "com.example.inputmethod", "strategy": "kanaThenSelect", "delayMs": 60 } ] }
public struct ActivationRecipeStore {
    public struct LoadResult: Equatable, Sendable {
        public var recipes: [ActivationRecipe]
        /// Entries that were skipped, worded for the status line.
        public var problems: [String]
    }

    public let url: URL

    public init(url: URL = ActivationRecipeStore.defaultURL) {
        self.url = url
    }

    public static var defaultURL: URL {
        ConfigStore.defaultURL.deletingLastPathComponent().appendingPathComponent("activation-recipes.json")
    }

    /// A missing file is the normal case and yields no recipes and no problems.
    public func load() -> LoadResult {
        struct Contents: Decodable {
            let recipes: [ActivationRecipe]
            let problems: [Problem]
        }
        guard let data = try? Data(contentsOf: url) else { return LoadResult(recipes: [], problems: []) }
        do {
            let contents = try Core.askOrThrow("recipe.readFile", file: data, as: Contents.self)
            return LoadResult(recipes: contents.recipes, problems: contents.problems.map(description(of:)))
        } catch {
            return LoadResult(recipes: [], problems: [error.localizedDescription])
        }
    }

    private struct Problem: Decodable {
        let kind: String
        /// Counts from 1.
        let entry: Int?
    }

    private func description(of problem: Problem) -> String {
        let entry = String(problem.entry ?? 0)
        return switch problem.kind {
        case "unknownShape":
            CoreLocalization.text("Recipe %@ was skipped: it needs \"sourceIDPrefix\" and a known \"strategy\".", entry)
        case "emptyPrefix":
            CoreLocalization.text("Recipe %@ was skipped: \"sourceIDPrefix\" is empty.", entry)
        default:
            CoreLocalization.text("%@ is not valid: expected {\"recipes\": [...]}", url.lastPathComponent)
        }
    }
}
