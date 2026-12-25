import CmdimeCore
import Foundation

/// A number that goes to the core and back to the last bit. JSON has no word for the ones that are not finite,
/// and an app can report a rect with one in it, so those travel by name.
struct Exact: Codable, Equatable {
    let value: Double

    init(_ value: Double) {
        self.value = value
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if let number = try? container.decode(Double.self) {
            value = number
        } else if let number = Double(try container.decode(String.self)) {
            value = number
        } else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "no number")
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        if let name {
            try container.encode(name)
        } else {
            try container.encode(value)
        }
    }

    private var name: String? {
        value.isFinite ? nil : value.isNaN ? "nan" : value > 0 ? "inf" : "-inf"
    }

    fileprivate var json: String {
        name.map { "\"\($0)\"" } ?? value.description
    }

    fileprivate init?(json text: Substring) {
        let isNamed = text.utf8.first == UInt8(ascii: "\"")
        guard let value = Double(isNamed ? text.dropFirst().dropLast() : text) else { return nil }
        self.value = value
    }

    /// Bit for bit, so that an answer is only used again for the very same question.
    static func == (a: Exact, b: Exact) -> Bool {
        a.value.bitPattern == b.value.bitPattern
    }
}

/// Numbers by name. A handful at most, so they are looked up one after another. With none at all every number
/// is zero: that is what stands in for an answer of numbers when the core fails, and nothing is drawn.
struct CoreNumbers: Codable, Equatable, ExpressibleByDictionaryLiteral {
    private let names: [String]
    private let numbers: [Exact]

    init(dictionaryLiteral elements: (String, Double)...) {
        names = elements.map(\.0)
        numbers = elements.map { Exact($0.1) }
    }

    init(from decoder: Decoder) throws {
        let fields = try decoder.singleValueContainer().decode([String: Exact].self)
        names = Array(fields.keys)
        numbers = Array(fields.values)
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(Dictionary(uniqueKeysWithValues: zip(names, numbers)))
    }

    subscript(name: String) -> Double {
        guard let place = names.firstIndex(of: name) else {
            if !names.isEmpty { CoreFaults.report(name, "missing") }
            return 0
        }
        return numbers[place].value
    }

    func write(into json: inout String) {
        json += "{"
        for (place, name) in names.enumerated() {
            json += place == 0 ? "\"" : ",\""
            json += name
            json += "\":"
            json += numbers[place].json
        }
        json += "}"
    }
}

/// What a question that only needs numbers and the core's own words takes. An animation asks several on every
/// frame, and an encoder and a decoder cost ten times what the core does, so such a question is written and
/// its answer read right here.
struct PlainInput: ExpressibleByDictionaryLiteral {
    fileprivate var json = "{"

    init(dictionaryLiteral elements: (String, (any PlainValue)?)...) {
        for case let (name, value?) in elements {
            json += json.utf8.count == 1 ? "\"" : ",\""
            json += name
            json += "\":"
            value.write(into: &json)
        }
        json += "}"
    }
}

protocol PlainValue {
    func write(into json: inout String)
}

extension Double: PlainValue {
    func write(into json: inout String) { json += Exact(self).json }
}

extension Int: PlainValue {
    func write(into json: inout String) { json += description }
}

extension Bool: PlainValue {
    func write(into json: inout String) { json += description }
}

extension Array: PlainValue where Element == Int {
    func write(into json: inout String) { json += description }
}

extension CoreNumbers: PlainValue {}

/// A word of the core's, which needs no escaping.
extension PlainValue where Self: RawRepresentable, RawValue == String {
    func write(into json: inout String) { json += "\"\(rawValue)\"" }
}

extension BubbleArchetype: PlainValue {}
extension SwitchIndicatorContentStyle: PlainValue {}
extension BubblePlacement.Anchor: PlainValue {}
extension CaretNeighbor.Side: PlainValue {}
extension SwitcherVariant: PlainValue {}

/// The answer to such a question: a number, a count, a word, yes or no, or an object of those. When the core
/// fails, a number is zero, and the rest is what the caller says.
struct PlainAnswer {
    private let function: String
    /// Nil when there is no answer, which is noted already.
    private let text: Substring?

    fileprivate init(_ function: String, _ text: Substring?) {
        (self.function, self.text) = (function, text)
    }

    /// Nil when the core answers with nothing.
    var ifAny: PlainAnswer? { text == nil || text == "null" ? nil : self }

    var number: Double { read(otherwise: 0) { Exact(json: $0)?.value } }

    var count: Int { read(otherwise: 0) { Int($0) } }

    func isTrue(otherwise: Bool) -> Bool { read(otherwise: otherwise) { Bool(String($0)) } }

    func word<Word: RawRepresentable>(otherwise: Word) -> Word where Word.RawValue == String {
        read(otherwise: otherwise) { Word(rawValue: String($0.dropFirst().dropLast())) }
    }

    /// The fields of an object, split once.
    var fields: Fields {
        Fields(function: function, all: read(otherwise: nil) { text in
            guard text.utf8.first == UInt8(ascii: "{") else { return nil }
            var all: [(name: Substring, value: PlainAnswer)] = []
            for field in text.utf8.dropFirst().dropLast().split(separator: UInt8(ascii: ",")) {
                guard let colon = field.firstIndex(of: UInt8(ascii: ":")) else { return nil }
                let name = field[..<colon].dropFirst().dropLast()
                all.append((Substring(name), PlainAnswer(function, Substring(field[field.index(after: colon)...]))))
            }
            return .some(all)
        })
    }

    struct Fields {
        fileprivate let function: String
        /// Nil when there is no answer.
        fileprivate let all: [(name: Substring, value: PlainAnswer)]?

        func ifAny(_ name: String) -> PlainAnswer? {
            all?.first { $0.name == name }?.value
        }

        subscript(name: String) -> PlainAnswer {
            if let value = ifAny(name) { return value }
            if all != nil { CoreFaults.report(function, "no \(name)") }
            return PlainAnswer(function, nil)
        }
    }

    private func read<Value>(otherwise: Value, _ read: (Substring) -> Value?) -> Value {
        guard let text else { return otherwise }
        if let value = read(text) { return value }
        CoreFaults.report(function, "wrong shape")
        return otherwise
    }
}

extension Core {
    static func plain(_ name: String, _ input: PlainInput) -> PlainAnswer {
        let answer = reply(to: name, Data(input.json.utf8))
        let text = String(decoding: answer, as: UTF8.self)
        let start = "{\"ok\":"
        guard text.utf8.starts(with: start.utf8) else {
            do {
                _ = try read(answer, as: JSONValue.self)
                CoreFaults.report(name, "wrong shape")
            } catch {
                _ = CoreFaults.report(name, error)
            }
            return PlainAnswer(name, nil)
        }
        return PlainAnswer(name, Substring(text.utf8.dropFirst(start.utf8.count).dropLast()))
    }

    static func number(_ name: String, _ input: PlainInput) -> Double {
        plain(name, input).number
    }
}

/// The last few answers: a view asks the same thing every time it is drawn.
final class LastAnswers<Question: Equatable, Answer>: @unchecked Sendable {
    private let lock = NSLock()
    private let most: Int
    private var kept: [(question: Question, answer: Answer)] = []

    init(keeping most: Int = 8) {
        self.most = most
    }

    func answer(to question: Question, asking core: () -> Answer) -> Answer {
        lock.lock()
        defer { lock.unlock() }
        if let match = kept.first(where: { $0.question == question }) { return match.answer }
        let answer = core()
        kept = [(question, answer)] + kept.prefix(most - 1)
        return answer
    }
}
