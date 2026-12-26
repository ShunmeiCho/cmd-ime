import Foundation
import KeyboardSwitcherCore
import XCTest

/// Runs the built `keyboardctl` against a settings file in a folder of its own. Only commands that
/// read are run here: none of them selects an input source or listens to the keyboard.
final class UnreadableConfigTests: XCTestCase {
    private struct Outcome {
        let status: Int32
        let output: String
        let errorLines: [String]
    }

    private var folder: URL!
    private var config: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("keyboardctl-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        config = folder.appendingPathComponent("settings.conf")
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: folder)
    }

    private func run(_ arguments: [String]) throws -> Outcome {
        let process = Process()
        process.executableURL = Bundle(for: Self.self).bundleURL
            .deletingLastPathComponent().appendingPathComponent("keyboardctl")
        process.arguments = ["--config", config.path] + arguments
        let output = Pipe(), errors = Pipe()
        process.standardOutput = output
        process.standardError = errors
        try process.run()
        let outputData = output.fileHandleForReading.readDataToEndOfFile()
        let errorData = errors.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return Outcome(
            status: process.terminationStatus,
            output: String(decoding: outputData, as: UTF8.self),
            errorLines: String(decoding: errorData, as: UTF8.self).split(separator: "\n").map(String.init)
        )
    }

    private func assertRefuses(
        _ arguments: [String], contents: String, reason: String, file: StaticString = #filePath, line: UInt = #line
    ) throws {
        let bytes = Data(contents.utf8)
        try bytes.write(to: config)

        let outcome = try run(arguments)

        XCTAssertEqual(outcome.status, 1, file: file, line: line)
        let message = outcome.errorLines.first { $0.hasPrefix("error:") && $0.contains(config.path) } ?? ""
        XCTAssertTrue(
            message.replacingOccurrences(of: config.path, with: "").contains(reason),
            "\(outcome.errorLines)", file: file, line: line
        )
        XCTAssertEqual(try Data(contentsOf: config), bytes, file: file, line: line)
        XCTAssertEqual(
            try FileManager.default.contentsOfDirectory(atPath: folder.path), ["settings.conf"], file: file, line: line
        )
    }

    func testBrokenJSONIsReportedAndLeftAlone() throws {
        try assertRefuses(["show"], contents: "{\"version\": 2, \"bindings\": [", reason: "invalid JSON")
    }

    func testAValueOfTheWrongTypeIsReportedAndLeftAlone() throws {
        try assertRefuses(["show"], contents: "{\"version\": \"two\"}", reason: "version has the wrong shape")
    }

    /// People paste the line into issues.
    func testTheReasonGivesNoValueOfTheFile() throws {
        for contents in [
            #"{"version": "zq7-private"}"#,
            #"{"version": 91827364.5}"#,
            #"{"version": 2, "bindings": [], "inputSources": {}, "switchIndicatorColorStyle": "zq7-private"}"#,
            #"{"version": 2, "bindings": [], "inputSources": {"one\ntwo": {"nameContains": {"id": "zq7-private"}}}}"#,
            #"{"version": 2, "note": zq7-private}"#,
        ] {
            try Data(contents.utf8).write(to: config)

            let outcome = try run(["show"])

            XCTAssertEqual(outcome.status, 1)
            XCTAssertEqual(outcome.errorLines.count, 1, "\(outcome.errorLines)")
            let line = outcome.errorLines.first ?? ""
            XCTAssertTrue(line.hasPrefix("error: cannot use the settings file \(config.path): "), line)
            XCTAssertFalse(line.contains("zq7") || line.contains("91827364"), line)
            XCTAssertLessThan(line.count - config.path.count, 400, line)
        }
    }

    func testAnEmptyFileIsReportedAndLeftAlone() throws {
        try assertRefuses(["show"], contents: "", reason: "invalid JSON")
    }

    func testListingTheSlotChoicesReportsABrokenFileAndLeavesItAlone() throws {
        try assertRefuses(["slot", "add"], contents: "{\"version\": 2,", reason: "invalid JSON")
    }

    func testAFileWithoutReadPermissionIsReportedAndLeftAlone() throws {
        let bytes = try JSONEncoder().encode(SwitcherConfig.default)
        try bytes.write(to: config)
        try FileManager.default.setAttributes([.posixPermissions: 0o000], ofItemAtPath: config.path)

        let outcome = try run(["show"])

        XCTAssertEqual(outcome.status, 1)
        XCTAssertTrue(
            outcome.errorLines.contains { $0.hasPrefix("error:") && $0.contains("\(config.path): no permission to read it") },
            "\(outcome.errorLines)"
        )
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: folder.path), ["settings.conf"])
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: config.path)
        XCTAssertEqual(try Data(contentsOf: config), bytes)
    }

    func testEveryListingCommandReportsABrokenFileAndLeavesItAlone() throws {
        for arguments in [
            ["slots"], ["diagnose"], ["app-rule", "list"], ["app-rule", "launcher-default"],
            ["website-rule", "list"], ["website-rule", "test", "https://example.com"], ["program-rule", "list"],
        ] {
            try assertRefuses(arguments, contents: "{\"version\": 2,", reason: "invalid JSON")
        }
    }

    func testACommandThatWouldWriteLeavesABrokenFileAloneToo() throws {
        try assertRefuses(["remap", "right-control", "escape"], contents: "{\"version\": 2,", reason: "invalid JSON")
    }

    /// Selects nothing either way: there is no source with that id.
    func testAMistypedCommandIsNotTakenForASourceID() throws {
        let outcome = try run(["shwo"])

        XCTAssertEqual(outcome.status, 1)
        XCTAssertEqual(outcome.errorLines, ["error: Unknown command: shwo."])
    }

    func testAnAbsentFileMeansTheDefaultsAndIsNotCreated() throws {
        let outcome = try run(["show"])

        XCTAssertEqual(outcome.status, 0)
        XCTAssertFalse(outcome.output.isEmpty)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: folder.path), [])
    }
}
