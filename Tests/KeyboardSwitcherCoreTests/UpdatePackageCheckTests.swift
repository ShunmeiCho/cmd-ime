import XCTest
@testable import KeyboardSwitcherCore

/// The checks between a download and the swap, started from the main thread as the app does.
@MainActor
final class UpdatePackageCheckTests: XCTestCase {
    private final class Record: @unchecked Sendable {
        private let lock = NSLock()
        private var entries: [(step: String, onMain: Bool)] = []

        func add(_ step: String) {
            lock.withLock { entries.append((step, Thread.isMainThread)) }
        }

        var steps: [String] { lock.withLock { entries.map(\.step) } }

        func ranOnMain(_ step: String) -> [Bool] {
            lock.withLock { entries.filter { $0.step == step }.map(\.onMain) }
        }
    }

    private let record = Record()
    private var directory = URL(fileURLWithPath: "/")
    private var runningApp: URL { directory.appendingPathComponent("running/CmdIME.app") }

    override func setUp() async throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: directory)
    }

    /// Runs the checks over a made-up archive that passes them all unless told otherwise.
    private func check(
        digest: String = "good", unpacks: Bool = true, hasApp: Bool = true,
        newSignature: UpdatePackageCheck.Signature? = .init(team: "TEAM"),
        ownSignature: UpdatePackageCheck.Signature? = .init(team: "TEAM"),
        found: String? = "1.2.3"
    ) async throws -> URL {
        let record = record
        let runningApp = runningApp
        let steps = UpdatePackageCheck.Steps(
            sha256: { _ in
                record.add("checksum")
                return digest
            },
            unpack: { _, directory in
                record.add("unpack")
                if hasApp {
                    try FileManager.default.createDirectory(
                        at: directory.appendingPathComponent("CmdIME.app"), withIntermediateDirectories: true
                    )
                }
                return unpacks
            },
            signature: { app in
                record.add("signature")
                return app == runningApp ? ownSignature : newSignature
            },
            version: { _ in
                record.add("version")
                return found
            }
        )
        return try await UpdatePackageCheck(steps: steps).verifiedApp(
            in: directory.appendingPathComponent("CmdIME.zip"), checksum: "good",
            unpackingTo: directory.appendingPathComponent("unpacked"), version: "1.2.3", replacing: runningApp
        )
    }

    private func failure(_ check: () async throws -> URL) async -> UpdatePackageCheck.Failure? {
        do {
            _ = try await check()
            return nil
        } catch {
            return error as? UpdatePackageCheck.Failure
        }
    }

    func testTheChecksumIsReadOffTheMainThread() async throws {
        XCTAssertTrue(Thread.isMainThread)
        _ = try await check()
        XCTAssertEqual(record.ranOnMain("checksum"), [false])
    }

    func testTheArchiveIsUnpackedOffTheMainThread() async throws {
        XCTAssertTrue(Thread.isMainThread)
        _ = try await check()
        XCTAssertEqual(record.ranOnMain("unpack"), [false])
    }

    func testBothSignaturesAreCheckedOffTheMainThread() async throws {
        XCTAssertTrue(Thread.isMainThread)
        _ = try await check()
        XCTAssertEqual(record.ranOnMain("signature"), [false, false])
    }

    func testAPackageThatPassesIsHandedOver() async throws {
        let app = try await check()
        XCTAssertEqual(app.lastPathComponent, "CmdIME.app")
        XCTAssertEqual(record.steps, ["checksum", "unpack", "signature", "signature", "version"])
    }

    func testAnotherChecksumStopsBeforeUnpacking() async {
        let refusal = await failure { try await self.check(digest: "bad") }
        XCTAssertEqual(refusal, .checksumMismatch(expected: "good", actual: "bad"))
        XCTAssertEqual(record.steps, ["checksum"])
    }

    func testAnArchiveThatDoesNotUnpackIsRefused() async {
        let broken = await failure { try await self.check(unpacks: false) }
        XCTAssertEqual(broken, .unpackFailed)
        XCTAssertFalse(record.steps.contains("signature"))
    }

    func testAnArchiveWithoutTheAppIsRefused() async {
        let empty = await failure { try await self.check(hasApp: false) }
        XCTAssertEqual(empty, .unpackFailed)
        XCTAssertFalse(record.steps.contains("signature"))
    }

    func testAnInvalidSignatureIsRefused() async {
        let refusal = await failure { try await self.check(newSignature: nil) }
        XCTAssertEqual(refusal, .signatureInvalid)
    }

    func testAnotherTeamIsRefused() async {
        let other = await failure { try await self.check(newSignature: .init(team: "OTHER")) }
        XCTAssertEqual(other, .signedByAnotherTeam)
        let none = await failure { try await self.check(newSignature: .init(team: nil)) }
        XCTAssertEqual(none, .signedByAnotherTeam)
    }

    func testAnotherVersionIsRefused() async {
        let refusal = await failure { try await self.check(found: "1.2.2") }
        XCTAssertEqual(refusal, .wrongVersion(found: "1.2.2"))
    }

    func testARunningCopyWithoutATeamIsNotHeldAgainstTheNewOne() async throws {
        for own in [UpdatePackageCheck.Signature?.none, .init(team: nil)] {
            _ = try await check(ownSignature: own)
        }
    }
}
