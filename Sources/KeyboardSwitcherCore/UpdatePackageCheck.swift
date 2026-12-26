import CryptoKit
import Foundation
import Security

/// Everything a downloaded release has to pass before it may replace the running app.
public struct UpdatePackageCheck: Sendable {
    public enum Failure: Error, Equatable {
        case checksumMismatch(expected: String, actual: String)
        case unpackFailed
        case signatureInvalid
        case signedByAnotherTeam
        case wrongVersion(found: String)
    }

    public struct Signature: Equatable, Sendable {
        /// Nil for a valid ad-hoc signature.
        public let team: String?

        public init(team: String?) {
            self.team = team
        }
    }

    /// The slow or outside parts, apart from the order they run in.
    public struct Steps: Sendable {
        public var sha256: @Sendable (_ file: URL) throws -> String
        /// False when the archive does not unpack.
        public var unpack: @Sendable (_ zip: URL, _ directory: URL) throws -> Bool
        /// Nil when the signature does not verify.
        public var signature: @Sendable (_ app: URL) -> Signature?
        public var version: @Sendable (_ app: URL) -> String?

        public init(
            sha256: @escaping @Sendable (URL) throws -> String,
            unpack: @escaping @Sendable (URL, URL) throws -> Bool,
            signature: @escaping @Sendable (URL) -> Signature?,
            version: @escaping @Sendable (URL) -> String?
        ) {
            self.sha256 = sha256
            self.unpack = unpack
            self.signature = signature
            self.version = version
        }

        public static let live = Steps(
            sha256: { try UpdatePackageCheck.sha256(of: $0) },
            unpack: { zip, directory in
                try UpdatePackageCheck.run("/usr/bin/ditto", ["-x", "-k", zip.path, directory.path]) == 0
            },
            signature: { UpdatePackageCheck.validSignature(ofAppAt: $0) },
            version: { Bundle(url: $0)?.infoDictionary?["CFBundleShortVersionString"] as? String }
        )
    }

    private let steps: Steps

    public init(steps: Steps = .live) {
        self.steps = steps
    }

    /// Unpacks `zip` into `directory` and returns the new app once it passed every check. The work
    /// stays off the main thread: the event tap runs there, so a busy main thread holds up every
    /// key pressed anywhere.
    public func verifiedApp(
        in zip: URL, checksum: String, unpackingTo directory: URL, version: String, replacing runningApp: URL
    ) async throws -> URL {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                continuation.resume(with: Result {
                    try check(zip, checksum: checksum, directory: directory, version: version, runningApp: runningApp)
                })
            }
        }
    }

    private func check(_ zip: URL, checksum: String, directory: URL, version: String, runningApp: URL) throws -> URL {
        let actual = try steps.sha256(zip)
        guard actual == checksum else { throw Failure.checksumMismatch(expected: checksum, actual: actual) }

        guard try steps.unpack(zip, directory) else { throw Failure.unpackFailed }
        let newApp = directory.appendingPathComponent(runningApp.lastPathComponent)
        guard FileManager.default.fileExists(atPath: newApp.path) else { throw Failure.unpackFailed }

        guard let newSignature = steps.signature(newApp) else { throw Failure.signatureInvalid }
        // An ad-hoc or unsigned development copy has no team to compare against.
        if let ownTeam = steps.signature(runningApp)?.team, ownTeam != newSignature.team {
            throw Failure.signedByAnotherTeam
        }
        let found = steps.version(newApp) ?? "unknown"
        guard found == version else { throw Failure.wrongVersion(found: found) }
        return newApp
    }

    private static func sha256(of url: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var hasher = SHA256()
        while let chunk = try handle.read(upToCount: 1 << 20), !chunk.isEmpty {
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    private static func run(_ tool: String, _ arguments: [String]) throws -> Int32 {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: tool)
        process.arguments = arguments
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
        process.waitUntilExit()
        return process.terminationStatus
    }

    private static func validSignature(ofAppAt url: URL) -> Signature? {
        var code: SecStaticCode?
        guard SecStaticCodeCreateWithPath(url as CFURL, [], &code) == errSecSuccess, let code else { return nil }
        let flags = SecCSFlags(rawValue: kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSStrictValidate)
        guard SecStaticCodeCheckValidity(code, flags, nil) == errSecSuccess else { return nil }
        var information: CFDictionary?
        guard SecCodeCopySigningInformation(code, SecCSFlags(rawValue: kSecCSSigningInformation), &information) == errSecSuccess
        else { return nil }
        let team = (information as? [String: Any])?[kSecCodeInfoTeamIdentifier as String] as? String
        return Signature(team: team)
    }
}
