import CmdimeCore
import Foundation

/// What a call to the core takes: values by name. One that is nil counts as left out.
struct CoreInput: ExpressibleByDictionaryLiteral {
    private var fields = Data()

    init(dictionaryLiteral elements: (String, (any Encodable)?)...) {
        for case let (name, value?) in elements {
            set(name, to: value)
        }
    }

    var json: Data {
        Data("{".utf8) + fields + Data("}".utf8)
    }

    func with(_ name: String, _ value: any Encodable) -> CoreInput {
        var result = self
        result.set(name, to: value)
        return result
    }

    private mutating func set(_ name: String, to value: any Encodable) {
        fields.append(contentsOf: "\(fields.isEmpty ? "" : ",")\"\(name)\":".utf8)
        fields.append(Self.json(of: value))
    }

    // A view asks a dozen questions about the same settings and sources in a row, and every page or
    // program that is read is held against the same rules.
    private static let settingsWritten = WrittenOnce<SwitcherConfig>()
    private static let sourcesWritten = WrittenOnce<[InputSourceInfo]>()
    private static let activationWritten = WrittenOnce<AppActivationSettings>()
    private static let websiteRulesWritten = WrittenOnce<[WebsiteRule]>()
    private static let programRulesWritten = WrittenOnce<[ProgramRule]>()

    private static func json(of value: any Encodable) -> Data {
        switch value {
        case let config as SwitcherConfig: settingsWritten.json(of: config) { written(Settings(config: $0)) }
        case let sources as [InputSourceInfo]: sourcesWritten.json(of: sources, writing: written)
        case let settings as AppActivationSettings: activationWritten.json(of: settings, writing: written)
        case let rules as [WebsiteRule]: websiteRulesWritten.json(of: rules, writing: written)
        case let rules as [ProgramRule]: programRulesWritten.json(of: rules, writing: written)
        default: written(value)
        }
    }

    private static func written(_ value: any Encodable) -> Data {
        let encoder = JSONEncoder()
        // JSON has no number for a time that is none. The core knows these words, and what to make of it.
        encoder.nonConformingFloatEncodingStrategy = .convertToString(
            positiveInfinity: "Infinity", negativeInfinity: "-Infinity", nan: "NaN"
        )
        do {
            return try encoder.encode(value)
        } catch {
            fatalError("cannot write \(type(of: value)) for the core")
        }
    }
}

/// The JSON of the last few values, so that asking about one again does not write it again.
private final class WrittenOnce<Value: Equatable>: @unchecked Sendable {
    private let lock = NSLock()
    private var kept: [(value: Value, json: Data)] = []

    func json(of value: Value, writing: (Value) -> Data) -> Data {
        lock.lock()
        defer { lock.unlock() }
        if let match = kept.first(where: { $0.value == value }) { return match.json }
        let json = writing(value)
        kept = [(value, json)] + kept.prefix(3)
        return json
    }
}

/// An error of the app's that the core has a name for.
protocol CoreRefusal: Error {
    init?(_ error: CoreError)
}

extension Core {
    /// For what the core always has an answer to. None coming back is a fault in this build.
    static func ask<Output: Decodable>(_ name: String, _ input: CoreInput = [:], file: Data? = nil,
                                       as output: Output.Type = Output.self) -> Output {
        do {
            return try call(name, json: input.json, file: file)
        } catch {
            fatalError("the core did not answer \(name): \((error as? CoreError)?.kind ?? "wrong shape")")
        }
    }

    /// For what the core can refuse.
    static func ask<Output: Decodable, Refusal: CoreRefusal>(
        _ name: String, _ input: CoreInput, orThrow refusal: Refusal.Type, as output: Output.Type = Output.self
    ) throws(Refusal) -> Output {
        do {
            return try call(name, json: input.json)
        } catch {
            if let error = error as? CoreError, let refusal = Refusal(error) { throw refusal }
            fatalError("the core did not answer \(name): \((error as? CoreError)?.kind ?? "wrong shape")")
        }
    }
}

/// Settings the core has changed.
struct ChangedSettings: Decodable {
    let config: Settings
}

extension SwitcherConfig {
    func ask<Output: Decodable>(_ name: String, _ input: CoreInput = [:], as output: Output.Type = Output.self) -> Output {
        Core.ask(name, input.with("config", self))
    }

    func ask<Output: Decodable, Refusal: CoreRefusal>(
        _ name: String, _ input: CoreInput = [:], orThrow refusal: Refusal.Type, as output: Output.Type = Output.self
    ) throws(Refusal) -> Output {
        try Core.ask(name, input.with("config", self), orThrow: refusal)
    }

    func changed(by name: String, _ input: CoreInput = [:]) -> SwitcherConfig {
        taking(ask(name, input, as: ChangedSettings.self).config)
    }

    func changed<Refusal: CoreRefusal>(
        by name: String, _ input: CoreInput = [:], orThrow refusal: Refusal.Type
    ) throws(Refusal) -> SwitcherConfig {
        taking(try ask(name, input, orThrow: refusal, as: ChangedSettings.self).config)
    }

    /// The changed settings. How many bindings of the file did not read is no setting, so it stays.
    func taking(_ settings: Settings) -> SwitcherConfig {
        var result = settings.config
        result.unreadableBindingCount = unreadableBindingCount
        return result
    }
}
