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

    func testAChildThatDoesNotSelectStopsTheLab() throws {
        func reason(_ executable: String?) -> String? {
            do {
                try LabChild.select(Self.noSuchSource, with: executable)
                return nil
            } catch LabStop.notSelected(Self.noSuchSource, let reason) {
                return reason
            } catch {
                return "\(error)"
            }
        }

        let missing = folder.appendingPathComponent("nothing-here").path
        XCTAssertEqual(reason(nil), "keyboardctl did not find its own file.")
        XCTAssertTrue(reason(missing)?.hasPrefix("\(missing) did not start: ") == true)
        XCTAssertEqual(reason("/usr/bin/false"), "/usr/bin/false ended with code 1.")
        XCTAssertNil(reason("/usr/bin/true"))
        XCTAssertEqual(LabStop.notSelected(source: Self.noSuchSource, reason: "").exitCode, 11)
    }
}
