import CmdimeCore
import Foundation

/// What the core makes of a settings file. The bytes are read and written by `ConfigStore`.
enum SettingsFile {
    enum Opened {
        case firstRun(SwitcherConfig)
        case loaded(SwitcherConfig, migratedFrom: Int?)
        case unreadable(reason: String, replacement: SwitcherConfig)
    }

    enum Imported {
        case tooNew(Int)
        case unreadable(reason: String)
        case ready(SwitcherConfig, text: String)
    }

    /// Why the file about to be replaced needs a copy first.
    enum BackUp: String, Decodable {
        case beforeSlots, unreadable
    }

    struct Text: Decodable {
        let text: String
        let backup: BackUp?
    }

    /// Settings in an answer, with how many bindings of the file did not read. Which keys there are
    /// depends on the call and its outcome.
    struct Answer: Decodable {
        let kind: String?
        let config: Settings?
        let unreadableBindings: Int?
        let migratedFrom: Int?
        let reason: String?
        let version: Int?
        let text: String?

        func settings() throws(CoreFault) -> SwitcherConfig {
            guard var config = config?.config else { throw CoreFaults.report("config", "no settings") }
            config.unreadableBindingCount = unreadableBindings ?? 0
            return config
        }
    }

    struct Unreadable: CoreRefusal {
        let reason: String

        init?(_ error: CoreError) {
            guard error.kind == "unreadableFile", let reason = error.about(as: String.self) else { return nil }
            self.reason = reason
        }
    }

    /// The settings as they are, before any migration.
    static func read(_ file: Data) throws -> SwitcherConfig {
        try Core.ask("config.read", known, file: file, orThrow: Unreadable.self, as: Answer.self).settings()
    }

    static func open(_ file: Data?) throws(CoreFault) -> Opened {
        let answer = try Core.askOrThrow("config.open", known, file: file, as: Answer.self)
        let settings = try answer.settings()
        switch answer.kind {
        case "firstRun": return .firstRun(settings)
        case "loaded": return .loaded(settings, migratedFrom: answer.migratedFrom)
        case "unreadable": return .unreadable(reason: answer.reason ?? "", replacement: settings)
        default: throw CoreFaults.report("config.open", "wrong shape")
        }
    }

    /// The text to write for these settings over a file, or over none.
    static func text(for config: SwitcherConfig, over file: Data?) throws(CoreFault) -> Text {
        try Core.askOrThrow("config.save", ["config": config], file: file)
    }

    static func importing(_ file: Data) throws(CoreFault) -> Imported {
        let answer = try Core.askOrThrow("config.import", known, file: file, as: Answer.self)
        switch (answer.kind, answer.text) {
        case ("tooNew", _): return .tooNew(answer.version ?? 0)
        case let ("ready", text?): return .ready(try answer.settings(), text: text)
        case ("unreadable", _): return .unreadable(reason: answer.reason ?? "")
        default: throw CoreFaults.report("config.import", "wrong shape")
        }
    }

    /// The app's own types hold what this build knows. What else the file has stays in the file.
    fileprivate static let known: CoreInput = ["knownOnly": true]
}

/// What the running app does when its config file changes. A save rewrites this file, and so does
/// another program: only different settings are applied, which is how the app tells its own writes
/// from anyone else's.
public enum ConfigReloadDecision: Equatable, Sendable {
    /// Same settings as the ones applied (the app's own save), or no file at all. A
    /// missing file is left alone: the next save writes it again.
    case unchanged
    /// Someone else wrote different settings (`keyboardctl`, an editor, an import).
    case apply(SwitcherConfig)
    /// The file cannot be used, often because an editor is halfway through a save.
    /// The app keeps its settings and never moves this file aside, unlike at launch.
    case unreadable(String)
}

public enum ConfigReload {
    public static func decide(fileData: Data?, applied: SwitcherConfig) -> ConfigReloadDecision {
        do {
            let input = SettingsFile.known.with("applied", applied)
            let answer = try Core.askOrThrow("config.reload", input, file: fileData, as: SettingsFile.Answer.self)
            return switch answer.kind {
            case "unchanged": .unchanged
            case "apply": .apply(try answer.settings())
            default: .unreadable(answer.reason ?? "")
            }
        } catch {
            return .unreadable(error.localizedDescription)
        }
    }
}
