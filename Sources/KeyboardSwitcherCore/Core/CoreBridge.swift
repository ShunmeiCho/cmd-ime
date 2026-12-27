import CmdimeCore
import Foundation
#if canImport(os)
import os
#endif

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
    private static let settingsWritten = LastAnswers<SwitcherConfig, Data>(keeping: 4)
    private static let sourcesWritten = LastAnswers<[InputSourceInfo], Data>(keeping: 4)
    private static let activationWritten = LastAnswers<AppActivationSettings, Data>(keeping: 4)
    private static let websiteRulesWritten = LastAnswers<[WebsiteRule], Data>(keeping: 4)
    private static let programRulesWritten = LastAnswers<[ProgramRule], Data>(keeping: 4)

    private static func json(of value: any Encodable) -> Data {
        switch value {
        case let config as SwitcherConfig: settingsWritten.answer(to: config) { written(Settings(config: config)) }
        case let sources as [InputSourceInfo]: sourcesWritten.answer(to: sources) { written(sources) }
        case let settings as AppActivationSettings: activationWritten.answer(to: settings) { written(settings) }
        case let rules as [WebsiteRule]: websiteRulesWritten.answer(to: rules) { written(rules) }
        case let rules as [ProgramRule]: programRulesWritten.answer(to: rules) { written(rules) }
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
            // The core refuses it, and that is the fault the caller hears of.
            return Data("null".utf8)
        }
    }
}

/// The core gave no answer where it always has one, because this build has a fault. Whoever asked changes
/// nothing, and the app goes on, but it writes no settings any more.
public struct CoreFault: Error, Equatable, LocalizedError, Sendable {
    let function: String
    let reason: String

    /// The first fault of this process. What came after it may rest on an answer that was only stood in for: the
    /// settings the app holds may be the defaults it went on with when it could not read the file. So it is never
    /// taken back, and `ConfigStore` writes nothing from then on.
    public static var first: CoreFault? { CoreFaults.record.first }

    /// Which call it was and how it failed.
    public var cause: String { "\(function): \(reason)" }

    public var errorDescription: String? {
        CoreLocalization.text(
            "CmdIME ran into an internal error (%@). Nothing was changed, and no settings are saved until you quit CmdIME and open it again.",
            cause
        )
    }
}

enum CoreFaults {
    final class Record: @unchecked Sendable {
        private let lock = NSLock()
        private var fault: CoreFault?

        var first: CoreFault? { lock.withLock { fault } }

        func note(_ next: CoreFault) { lock.withLock { fault = fault ?? next } }
    }

    static let ofThisProcess = Record()

    #if !DEBUG
    static var record: Record { ofThisProcess }
    #else
    /// A test that has the core fail keeps a record of its own, so that the tests beside it go on saving.
    @TaskLocal static var record = ofThisProcess

    /// Answers in the core's place, in a test of what happens when that fails.
    @TaskLocal static var standIn: (@Sendable (_ function: String) -> Data?)?

    static let crash = Data(#"{"error":"crashed","about":null}"#.utf8)

    /// The call that crashes in this process, for a test that starts keyboardctl.
    fileprivate static let crashing = ProcessInfo.processInfo.environment["CMDIME_CRASHING_CORE_CALL"]

    /// A test that asked for no fault stops at one, so that none hides behind the answer that stands in. The app
    /// and keyboardctl go on in every build.
    private static let isUnderTest = NSClassFromString("XCTestCase") != nil
    #endif

    /// Notes a fault, wherever it comes from.
    @discardableResult
    static func report(_ function: String, _ reason: String) -> CoreFault {
        let fault = CoreFault(function: function, reason: reason)
        #if canImport(os)
        Logger(subsystem: Bundle.main.bundleIdentifier ?? "keyboardctl", category: "core")
            .fault("the core did not answer \(function, privacy: .public): \(reason, privacy: .public), \(Core.build, privacy: .public)")
        #endif
        record.note(fault)
        #if DEBUG
        assert(!isUnderTest || record !== ofThisProcess, "the core did not answer \(function): \(reason)")
        #endif
        return fault
    }

    static func report(_ function: String, _ error: any Error) -> CoreFault {
        report(function, (error as? CoreError)?.kind ?? "wrong shape")
    }
}

/// An error of the app's that the core has a name for.
protocol CoreRefusal: Error {
    init?(_ error: CoreError)
}

/// An answer that can say nothing at all, which stands in for it when the core fails.
protocol CanBeNothing {
    static var nothing: Self { get }
}

extension Optional: CanBeNothing {
    static var nothing: Wrapped? { nil }
}

extension Array: CanBeNothing {
    static var nothing: [Element] { [] }
}

extension Core {
    static func reply(to name: String, _ input: Data, file: Data? = nil) -> Data {
        #if DEBUG
        if let answer = CoreFaults.standIn?(name) { return answer }
        if name == CoreFaults.crashing { return CoreFaults.crash }
        #endif
        return answer(to: name, input: input, file: file)
    }

    /// For what somebody waits for, who has to hear when there is no answer.
    static func askOrThrow<Output: Decodable>(_ name: String, _ input: CoreInput = [:], file: Data? = nil,
                                              as output: Output.Type = Output.self) throws(CoreFault) -> Output {
        do {
            return try read(reply(to: name, input.json, file: file))
        } catch {
            throw CoreFaults.report(name, error)
        }
    }

    /// For the rest, with what stands in for an answer: whatever has the app do nothing.
    static func ask<Output: Decodable>(_ name: String, _ input: CoreInput = [:], file: Data? = nil,
                                       as output: Output.Type = Output.self, otherwise: @autoclosure () -> Output) -> Output {
        do {
            return try askOrThrow(name, input, file: file)
        } catch {
            return otherwise()
        }
    }

    static func ask<Output: Decodable & CanBeNothing>(_ name: String, _ input: CoreInput = [:], file: Data? = nil,
                                                      as output: Output.Type = Output.self) -> Output {
        ask(name, input, file: file, otherwise: .nothing)
    }

    /// For what the core can refuse. Throws the refusal, or a `CoreFault`.
    static func ask<Output: Decodable, Refusal: CoreRefusal>(
        _ name: String, _ input: CoreInput, file: Data? = nil, orThrow refusal: Refusal.Type,
        as output: Output.Type = Output.self
    ) throws -> Output {
        do {
            return try read(reply(to: name, input.json, file: file))
        } catch {
            if let refusal = (error as? CoreError).flatMap(Refusal.init) { throw refusal }
            throw CoreFaults.report(name, error)
        }
    }
}

extension Arbiter {
    /// Nil when it goes by these bindings now.
    func take(_ bindings: [KeyBinding], startsEpoch: Bool) -> CoreFault? {
        let name = "arbiter.setBindings"
        #if DEBUG
        if CoreFaults.standIn?(name) != nil { return CoreFaults.report(name, "refused") }
        #endif
        guard let json = try? JSONEncoder().encode(bindings), setBindings(json, startsEpoch: startsEpoch) else {
            return CoreFaults.report(name, "refused")
        }
        return nil
    }
}

/// Settings the core has changed.
struct ChangedSettings: Decodable {
    let config: Settings
}

extension SwitcherConfig {
    func ask<Output: Decodable>(_ name: String, _ input: CoreInput = [:], as output: Output.Type = Output.self,
                                otherwise: @autoclosure () -> Output) -> Output {
        Core.ask(name, input.with("config", self), otherwise: otherwise())
    }

    func ask<Output: Decodable & CanBeNothing>(_ name: String, _ input: CoreInput = [:],
                                               as output: Output.Type = Output.self) -> Output {
        Core.ask(name, input.with("config", self))
    }

    func ask<Output: Decodable, Refusal: CoreRefusal>(
        _ name: String, _ input: CoreInput = [:], orThrow refusal: Refusal.Type, as output: Output.Type = Output.self
    ) throws -> Output {
        try Core.ask(name, input.with("config", self), orThrow: refusal)
    }

    /// The settings as they were when the core fails, and yet not equal to them: see `coreFault`.
    func changed(by name: String, _ input: CoreInput = [:]) -> SwitcherConfig {
        do {
            return taking(try Core.askOrThrow(name, input.with("config", self), as: ChangedSettings.self).config)
        } catch {
            return failing(with: error)
        }
    }

    func failing(with fault: CoreFault) -> SwitcherConfig {
        var result = self
        result.coreFault = coreFault ?? fault
        return result
    }

    func changed<Refusal: CoreRefusal>(
        by name: String, _ input: CoreInput = [:], orThrow refusal: Refusal.Type
    ) throws -> SwitcherConfig {
        taking(try ask(name, input, orThrow: refusal, as: ChangedSettings.self).config)
    }

    /// The changed settings. How many bindings of the file did not read is no setting, so it stays, and so does
    /// an earlier fault.
    func taking(_ settings: Settings) -> SwitcherConfig {
        var result = settings.config
        result.unreadableBindingCount = unreadableBindingCount
        result.coreFault = coreFault
        return result
    }
}
