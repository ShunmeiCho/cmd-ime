import CmdimeFFI
import Foundation

/// Why the core has no result for a call: its name for the problem, and what the problem is about.
public struct CoreError: Error, Equatable {
    public let kind: String
    /// JSON, null when there is nothing to add.
    public let about: Data

    public init(kind: String, about: Data = Data("null".utf8)) {
        self.kind = kind
        self.about = about
    }

    public func about<Value: Decodable>(as type: Value.Type) -> Value? {
        try? JSONDecoder().decode(type, from: about)
    }
}

/// The core by function name. Everything but a key press goes through here; for keys see Arbiter.
public enum Core {
    /// What the library in this program was built from. `script/check_linked_core.sh` reads the same from the file.
    public static let build: String = {
        let build = cmdime_core_build()
        return String(decoding: UnsafeBufferPointer(start: build.data, count: build.count), as: UTF8.self)
    }()

    /// Calls name with input as JSON, and with a file's bytes for the calls that read one.
    public static func call<Input: Encodable, Output: Decodable>(
        _ name: String,
        _ input: Input,
        file: Data? = nil,
        as output: Output.Type = Output.self
    ) throws -> Output {
        try call(name, json: try JSONEncoder().encode(input), file: file)
    }

    /// The same with the input as JSON already.
    public static func call<Output: Decodable>(
        _ name: String,
        json input: Data,
        file: Data? = nil,
        as output: Output.Type = Output.self
    ) throws -> Output {
        try read(answer(to: name, input: input, file: file))
    }

    /// The result in an answer as the core gave it.
    public static func read<Output: Decodable>(_ answer: Data, as output: Output.Type = Output.self) throws -> Output {
        do {
            return try JSONDecoder().decode(Answer<Output>.self, from: answer).value
        } catch let failure as Failure {
            throw CoreError(kind: failure.error, about: Self.about(in: answer))
        }
    }

    /// The answer as the core gave it.
    public static func answer(to name: String, input: Data, file: Data? = nil) -> Data {
        let buffer = Data(name.utf8).lent { name in
            input.lent { input in
                guard let file else { return cmdime_call(name, input, CmdimeBytes(data: nil, count: 0)) }
                return file.lent { cmdime_call(name, input, $0) }
            }
        }
        defer { cmdime_free(buffer) }
        guard let data = buffer.data else { return Data() }
        return Data(bytes: data, count: buffer.count)
    }

    private static func about(in answer: Data) -> Data {
        guard let object = try? JSONSerialization.jsonObject(with: answer) as? [String: Any], let about = object["about"] else {
            return Data("null".utf8)
        }
        return (try? JSONSerialization.data(withJSONObject: about, options: .fragmentsAllowed)) ?? Data("null".utf8)
    }

    private struct Failure: Error {
        let error: String
    }

    private struct Answer<Value: Decodable>: Decodable {
        let value: Value

        enum CodingKeys: String, CodingKey {
            case ok, error
        }

        init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            if let error = try container.decodeIfPresent(String.self, forKey: .error) {
                throw Failure(error: error)
            }
            value = try container.decode(Value.self, forKey: .ok)
        }
    }
}

extension Data {
    /// Lends the bytes for one call. Empty data is no bytes with a pointer, so that the core can tell
    /// an empty file from none.
    func lent<Result>(_ body: (CmdimeBytes) -> Result) -> Result {
        withUnsafeBytes { bytes in
            if let start = bytes.bindMemory(to: UInt8.self).baseAddress, !bytes.isEmpty {
                return body(CmdimeBytes(data: start, count: bytes.count))
            }
            var nothing: UInt8 = 0
            return Swift.withUnsafePointer(to: &nothing) { body(CmdimeBytes(data: $0, count: 0)) }
        }
    }
}
