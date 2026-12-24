// Shared by the recorders in crates/recorder. record.sh copies these files into the old worktree's
// Tests/KeyboardSwitcherCoreTests, where they call the Swift implementation through @testable import
// and write what it did to crates/cmdime-core/tests/vectors. Nothing here sends a key, switches an
// input source or creates an event tap: every input is made up.

import CryptoKit
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// A JSON value that writes its keys sorted, so the same recording comes out byte for byte the same.
indirect enum J: Equatable {
    case null
    case bool(Bool)
    case int(Int)
    case double(Double)
    case string(String)
    case array([J])
    case object([String: J])

    /// The same value without the object keys that hold nothing.
    var compacted: J {
        switch self {
        case let .array(items):
            return .array(items.map(\.compacted))
        case let .object(fields):
            var kept: [String: J] = [:]
            for (key, value) in fields where value != .null {
                kept[key] = value.compacted
            }
            return .object(kept)
        default:
            return self
        }
    }

    var text: String {
        var out = ""
        write(to: &out)
        return out
    }

    private func write(to out: inout String) {
        switch self {
        case .null:
            out += "null"
        case let .bool(value):
            out += value ? "true" : "false"
        case let .int(value):
            out += String(value)
        case let .double(value):
            precondition(value.isFinite, "a recording holds finite numbers only")
            out += value == value.rounded() && abs(value) < 1e15 ? String(Int(value)) : "\(value)"
        case let .string(value):
            J.quote(value, into: &out)
        case let .array(items):
            out += "["
            for (index, item) in items.enumerated() {
                if index > 0 { out += "," }
                item.write(to: &out)
            }
            out += "]"
        case let .object(fields):
            out += "{"
            // Sorted by UTF-8 bytes, which is how serde_json and most readers compare keys.
            let keys = fields.keys.sorted { Array($0.utf8).lexicographicallyPrecedes(Array($1.utf8)) }
            for (index, key) in keys.enumerated() {
                if index > 0 { out += "," }
                J.quote(key, into: &out)
                out += ":"
                fields[key]!.write(to: &out)
            }
            out += "}"
        }
    }

    private static func quote(_ value: String, into out: inout String) {
        out += "\""
        for scalar in value.unicodeScalars {
            switch scalar {
            case "\"": out += "\\\""
            case "\\": out += "\\\\"
            case "\n": out += "\\n"
            case "\r": out += "\\r"
            case "\t": out += "\\t"
            default:
                // U+0085, U+2028 and U+2029 end a line for some readers (Python's splitlines), so they are escaped too.
                if scalar.value < 0x20 || scalar.value == 0x7F || scalar.value == 0x85 || (0x2028...0x2029).contains(scalar.value) {
                    out += String(format: "\\u%04x", scalar.value)
                } else {
                    out.unicodeScalars.append(scalar)
                }
            }
        }
        out += "\""
    }

    /// A Codable value as Swift's own JSONEncoder writes it.
    static func encoded<T: Encodable>(_ value: T) -> J {
        let data = try! JSONEncoder().encode(value)
        let object = try! JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
        return from(object)
    }

    static func from(_ object: Any) -> J {
        switch object {
        case is NSNull:
            return .null
        case let number as NSNumber:
            if CFGetTypeID(number) == CFBooleanGetTypeID() { return .bool(number.boolValue) }
            if CFNumberIsFloatType(number) {
                let value = number.doubleValue
                return value == value.rounded() && abs(value) < 1e15 ? .int(Int(value)) : .double(value)
            }
            return .int(number.intValue)
        case let string as String:
            return .string(string)
        case let list as [Any]:
            return .array(list.map(from))
        case let dictionary as [String: Any]:
            return .object(dictionary.mapValues(from))
        default:
            preconditionFailure("not a JSON value: \(object)")
        }
    }

    subscript(key: String) -> J {
        if case let .object(fields) = self { return fields[key] ?? .null }
        return .null
    }
}

extension J: ExpressibleByStringLiteral, ExpressibleByIntegerLiteral, ExpressibleByBooleanLiteral {
    init(stringLiteral value: String) { self = .string(value) }
    init(integerLiteral value: Int) { self = .int(value) }
    init(booleanLiteral value: Bool) { self = .bool(value) }
}

func ok(_ value: J) -> J { .object(["ok": value]) }
func fail(_ kind: String, _ about: J = .null) -> J { .object(["error": .string(kind), "about": about]) }
func obj(_ fields: [String: J]) -> J { .object(fields) }
func str(_ value: String?) -> J { value.map(J.string) ?? .null }
func list(_ values: [String]) -> J { .array(values.map(J.string)) }

/// What a Codable value turns into after a trip through Swift's encoder and decoder: the input a case
/// gives the core, and the value the Swift call is made with.
func roundTrip<T: Codable>(_ value: T) -> (T, J) {
    let data = try! JSONEncoder().encode(value)
    let back = try! JSONDecoder().decode(T.self, from: data)
    return (back, J.encoded(back))
}

/// SplitMix64: small, fixed, and the same on every machine.
struct Random {
    private var state: UInt64

    init(seed: UInt64) {
        state = seed
    }

    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }

    /// A number in 0..<bound.
    mutating func below(_ bound: Int) -> Int {
        precondition(bound > 0)
        return Int(next() % UInt64(bound))
    }

    mutating func within(_ range: ClosedRange<Int>) -> Int {
        range.lowerBound + below(range.upperBound - range.lowerBound + 1)
    }

    mutating func chance(_ percent: Int) -> Bool {
        below(100) < percent
    }

    mutating func pick<T>(_ items: [T]) -> T {
        items[below(items.count)]
    }

    /// Some of the items, each kept with this chance, in a shuffled order.
    mutating func some<T>(_ items: [T], percent: Int) -> [T] {
        shuffled(items.filter { _ in chance(percent) })
    }

    mutating func shuffled<T>(_ items: [T]) -> [T] {
        var out = items
        if out.count < 2 { return out }
        for index in stride(from: out.count - 1, to: 0, by: -1) {
            out.swapAt(index, below(index + 1))
        }
        return out
    }
}

/// Where the recorder reads and writes, all named by record.sh.
enum Place {
    static func env(_ name: String) -> String? {
        ProcessInfo.processInfo.environment[name].flatMap { $0.isEmpty ? nil : $0 }
    }

    /// Set only when record.sh runs; every recorder skips itself otherwise.
    static var vectors: URL? { env("CMD_IME_VECTOR_DIR").map { URL(fileURLWithPath: $0) } }
    static var parts: URL { URL(fileURLWithPath: env("CMD_IME_RECORD_PARTS")!) }
    static var newTree: URL { URL(fileURLWithPath: env("CMD_IME_NEW_TREE")!) }
    static var oldTree: URL { URL(fileURLWithPath: env("CMD_IME_OLD_TREE")!) }
    static var commit: String { env("CMD_IME_OLD_COMMIT")! }
}

func sha256(of url: URL) -> String {
    let data = try! Data(contentsOf: url)
    return SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
}

/// Finds where a table entry stands in the Swift source, for constants.tsv.
struct SourceFile {
    let path: String
    let lines: [String]

    init(_ path: String) {
        self.path = path
        let text = try! String(contentsOf: Place.oldTree.appendingPathComponent(path), encoding: .utf8)
        lines = text.components(separatedBy: "\n")
    }

    /// The line number of the first line with this text at or after a line, counted from 1.
    func line(of needle: String, from start: Int = 1) -> Int {
        for index in max(start - 1, 0)..<lines.count where lines[index].contains(needle) {
            return index + 1
        }
        preconditionFailure("\(path) has no line with \(needle)")
    }

    func place(of needle: String, from start: Int = 1) -> String {
        "Sources/KeyboardSwitcherCore/\(URL(fileURLWithPath: path).lastPathComponent):\(line(of: needle, from: start))"
    }

    /// The line a place names, without the white space around it: the value constants.tsv gives.
    func text(at place: String) -> String {
        let text = lines[Int(place.split(separator: ":").last!)! - 1].trimmingCharacters(in: .whitespaces)
        let breaks: [Unicode.Scalar] = ["\t", "\r", "\u{0085}", "\u{2028}", "\u{2029}"]
        precondition(!text.unicodeScalars.contains(where: breaks.contains), "\(place) holds a tab or a line break")
        return text
    }
}

/// A string as a Swift literal writes it, to find a table key in the source.
func swiftLiteral(_ value: String) -> String {
    "\"" + value.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"") + "\""
}

/// One vector file being made.
final class Recording {
    let className: String
    let file: String
    let prefix: String
    let recorder: String
    let seed: UInt64
    private var lines: [String] = []
    private var counters: [String: Int] = [:]
    private var constants: [String] = []
    private(set) var ids: [String] = []

    init(className: String, file: String, prefix: String, recorder: String, seed: UInt64) {
        self.className = className
        self.file = file
        self.prefix = prefix
        self.recorder = recorder
        self.seed = seed
    }

    var count: Int { lines.count }

    func count(of kind: String) -> Int { counters[kind] ?? 0 }

    /// Adds a case; the call and the answer drop the keys that hold nothing. Returns the case's id.
    @discardableResult
    func add(_ kind: String, _ function: String, _ input: J, _ expected: J, file text: String? = nil,
             extra: [String: J] = [:]) -> String {
        let letter = ["random": "r", "manual": "m", "constant": "c"][kind]!
        let number = (counters[kind] ?? 0) + 1
        counters[kind] = number
        let id = "\(prefix)-\(letter)-\(String(format: "%04d", number))"
        var call: [String: J] = ["fn": .string(function), "in": input]
        if let text { call["file"] = .string(text) }
        var line: [String: J] = ["id": .string(id), "kind": .string(kind), "input": J.object(call).compacted,
                                 "expected": expected.compacted]
        for (key, value) in extra { line[key] = value }
        lines.append(J.object(line).text)
        ids.append(id)
        return id
    }

    /// A constant-table entry, written to constants.tsv as well: the table, where its line stands, and that line.
    @discardableResult
    func constant(_ function: String, _ input: J, _ expected: J, table: String, place: String, line: String) -> String {
        let id = add("constant", function, input, expected)
        constants.append([table, place, line, id].joined(separator: "\t"))
        return id
    }

    var constantRows: Int { constants.count }

    /// Every file in crates/recorder with its sha256, so a header names all the code behind it.
    private static func recorderFiles() -> [String: J] {
        let folder = Place.newTree.appendingPathComponent("crates/recorder")
        let names = try! FileManager.default.contentsOfDirectory(atPath: folder.path).filter { !$0.hasPrefix(".") }
        return Dictionary(uniqueKeysWithValues: names.map {
            ("crates/recorder/\($0)", J.string(sha256(of: folder.appendingPathComponent($0))))
        })
    }

    func save() {
        guard let folder = Place.vectors else { return }
        let recorderURL = Place.newTree.appendingPathComponent(recorder)
        let supportPath = "crates/recorder/RecorderSupport.swift"
        let patchPath = "crates/recorder/visibility.patch"
        let header: J = .object([
            "class": .string(className),
            "commit": .string(Place.commit),
            "recorder": .string(recorder),
            "sha256": .string(sha256(of: recorderURL)),
            "support": .string(supportPath),
            "support_sha256": .string(sha256(of: Place.newTree.appendingPathComponent(supportPath))),
            "visibility_patch": .string(patchPath),
            "patch_sha256": .string(sha256(of: Place.newTree.appendingPathComponent(patchPath))),
            "recorder_files": .object(Self.recorderFiles()),
            "seed": .int(Int(seed)),
            "count": .int(lines.count),
            "test": .string("every_recorded_case_comes_out_the_same_or_is_listed"),
        ])
        let text = ([header.text] + lines).joined(separator: "\n") + "\n"
        try! Data(text.utf8).write(to: folder.appendingPathComponent(file))
        let rows = constants.isEmpty ? "" : constants.joined(separator: "\n") + "\n"
        try! FileManager.default.createDirectory(at: Place.parts, withIntermediateDirectories: true)
        try! Data(rows.utf8).write(to: Place.parts.appendingPathComponent("\(prefix).constants.tsv"))
        let summary = "\(file)\t\(lines.count)\trandom \(count(of: "random"))\tmanual \(count(of: "manual"))\tconstant \(count(of: "constant"))\n"
        try! Data(summary.utf8).write(to: Place.parts.appendingPathComponent("\(prefix).summary.tsv"))
    }
}

/// Made-up input sources for a monitor: selecting one only remembers it, nothing on the system changes.
final class MadeUpSources: InputSourceService {
    var sources: [InputSourceInfo]
    private(set) var selected: [String] = []
    private var current: String?

    init(_ sources: [InputSourceInfo] = [], current: String? = nil) {
        self.sources = sources
        self.current = current
    }

    func listInputSources() throws -> [InputSourceInfo] { sources }

    func currentInputSource() throws -> InputSourceInfo? { sources.first { $0.id == current } }

    func selectInputSource(id: String) throws {
        current = id
        selected.append(id)
    }
}

/// A monitor that is never started: no event tap, no mouse monitors on the system.
func madeUpMonitor(_ config: SwitcherConfig = .default, sources: MadeUpSources = MadeUpSources()) -> EventTapMonitor {
    EventTapMonitor(config: config, inputSources: sources,
                    addGlobalMouseDownMonitor: { _, _ in nil },
                    addLocalMouseDownMonitor: { _, _ in nil },
                    removeMouseDownMonitor: { _ in })
}

/// Skips a recorder outside record.sh, so the old suite runs as before even with the files copied in.
func requireRecording() throws {
    if Place.vectors == nil {
        throw XCTSkip("set CMD_IME_VECTOR_DIR through crates/recorder/record.sh to record")
    }
}
