import Foundation
import KeyboardSwitcherCore
import XCTest
@testable import keyboardctl

/// The process the lab starts to select an input source. The source asked for here is on no Mac, so nothing is
/// ever selected, and no key is sent.
final class LabChildTests: XCTestCase {
    private static let noSuchSource = "com.example.inputmethod.nowhere"

    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("keyboardctl-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: folder)
    }

    /// Typed as `keyboardctl` and found through PATH, in a folder that holds another program of that name.
    func testTheLabStartsItselfAndNotTheProgramOfTheSameNameInTheCurrentFolder() throws {
        let ran = folder.appendingPathComponent("the-other-one-ran")
        let other = folder.appendingPathComponent("keyboardctl")
        try "#!/bin/sh\necho \"$@\" > '\(ran.path)'\n".write(to: other, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: other.path)

        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["keyboardctl", "lab-child", Self.noSuchSource]
        process.currentDirectoryURL = folder
        let built = Bundle(for: Self.self).bundleURL.deletingLastPathComponent().path
        process.environment = ["PATH": "\(built):/usr/bin:/bin"]
        let errors = Pipe()
        process.standardError = errors
        try process.run()
        let message = String(decoding: errors.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        process.waitUntilExit()

        XCTAssertFalse(FileManager.default.fileExists(atPath: ran.path), "it started the program in the current folder")
        XCTAssertEqual(process.terminationStatus, 11, message)
        // The child is keyboardctl, which says itself what it was asked for; then the lab says why it stops.
        let lines = message.split(separator: "\n").map(String.init)
        XCTAssertEqual(lines.count, 2, message)
        XCTAssertTrue(lines.first?.contains(Self.noSuchSource) == true, message)
        XCTAssertTrue(lines.last?.contains("/keyboardctl ended with code 1.") == true, message)
    }

    /// Why the lab stops when this program is the one it starts; nil when it goes on.
    private func reason(_ executable: String?) -> String? {
        do {
            try LabChild.select(Self.noSuchSource, with: executable)
            return nil
        } catch LabStop.notSelected(Self.noSuchSource, let reason) {
            return reason
        } catch {
            return "\(error)"
        }
    }

    func testAChildThatDoesNotSelectStopsTheLab() {
        let missing = folder.appendingPathComponent("nothing-here").path
        XCTAssertEqual(reason(nil), "keyboardctl did not find its own file.")
        XCTAssertTrue(reason(missing)?.hasPrefix("\(missing) did not start: ") == true)
        XCTAssertEqual(reason("/usr/bin/false"), "/usr/bin/false ended with code 1.")
        XCTAssertEqual(LabStop.notSelected(source: Self.noSuchSource, reason: "").exitCode, 11)
    }

    /// `source select` ends well too when something else selected another source while it waited, and says so.
    func testTheLabGoesOnOnlyWhenTheChildSaysThatItSelected() throws {
        func child(_ name: String, printing text: String) throws -> String {
            let program = folder.appendingPathComponent(name)
            try "#!/bin/sh\ncat <<'EOF'\n\(text)\nEOF\n".write(to: program, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: program.path)
            return program.path
        }

        XCTAssertNil(reason(try child("selected", printing: #"{"changed": true, "confirmed": true, "id": "a"}"#)))
        let doubtful = [
            "another-came-first": #"{"changed": true, "confirmed": false, "id": "a"}"#,
            "says-nothing": "",
            "is-no-json": "confirmed: true",
            "leaves-it-out": #"{"changed": true}"#,
            "says-it-in-words": #"{"confirmed": "true"}"#,
            "says-it-twice": #"{"confirmed": true}{"confirmed": false}"#,
        ]
        for (name, text) in doubtful {
            let program = try child(name, printing: text)
            XCTAssertEqual(reason(program), "\(program) did not say that it selected the source.", name)
        }
        XCTAssertEqual(reason("/usr/bin/true"), "/usr/bin/true did not say that it selected the source.")
    }

    /// The lab prints one line of JSON for each attempt, and nothing of the child's between them.
    func testWhatTheChildPrintsStaysOutOfWhatTheLabPrints() throws {
        let program = folder.appendingPathComponent("talks")
        try "#!/bin/sh\necho '{\"confirmed\": true}'\n".write(to: program, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: program.path)

        let printed = Pipe()
        let terminal = dup(STDOUT_FILENO)
        fflush(stdout)
        dup2(printed.fileHandleForWriting.fileDescriptor, STDOUT_FILENO)
        let stopped = reason(program.path)
        fflush(stdout)
        dup2(terminal, STDOUT_FILENO)
        close(terminal)
        try printed.fileHandleForWriting.close()
        XCTAssertNil(stopped)
        XCTAssertEqual(String(decoding: printed.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self), "")
    }
}
