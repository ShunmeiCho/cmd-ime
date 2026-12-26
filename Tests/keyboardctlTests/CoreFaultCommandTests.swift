#if DEBUG
import Foundation
import KeyboardSwitcherCore
import XCTest

/// The built `keyboardctl` while one call to the core crashes: it goes on to say so, and writes nothing.
/// Only commands that work on a settings file are run, against one in a folder of the test's own.
final class CoreFaultCommandTests: XCTestCase {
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

    private func run(_ arguments: [String], crashing call: String?) throws -> (status: Int32, output: String, errors: String) {
        let process = Process()
        process.executableURL = Bundle(for: Self.self).bundleURL
            .deletingLastPathComponent().appendingPathComponent("keyboardctl")
        process.arguments = ["--config", config.path] + arguments
        var environment = ProcessInfo.processInfo.environment
        environment["CMDIME_CRASHING_CORE_CALL"] = call
        process.environment = environment
        let output = Pipe(), errors = Pipe()
        process.standardOutput = output
        process.standardError = errors
        try process.run()
        let texts = [output, errors].map { String(decoding: $0.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self) }
        process.waitUntilExit()
        XCTAssertEqual(process.terminationReason, .exit, texts[1])
        return (process.terminationStatus, texts[0], texts[1])
    }

    func testACommandWhoseChangeTheCoreFailsSaysSoAndWritesNothing() throws {
        // Written by hand, so that a save of the same settings would show.
        let bytes = Data(##"{"version":\##(SwitcherConfig.currentVersion),"slots":[{"id":"english","displayName":"English","tintHex":"#4D8CFF"}],"bindings":[],"inputSources":{}}"##.utf8)
        let commands: [(call: String, arguments: [String])] = [
            ("triggers.bindSlot", ["bind", "left-control", "english"]),
            // Asked before the change, to say which slots it leaves without a trigger.
            ("triggers.leftWithout", ["bind", "left-control", "english"]),
            ("triggers.bindPeek", ["bind", "left-control", "peek"]),
            // Asked before the change too, whether macOS has the key.
            ("triggers.reserved", ["bind", "left-control", "peek"]),
            ("triggers.remap", ["remap", "right-control", "escape"]),
            ("rules.setApp", ["app-rule", "set", "com.example.app", "english"]),
            ("rules.setWebsite", ["website-rule", "set", "example.com", "english"]),
            ("rules.setProgram", ["program-rule", "set", "vim", "english"]),
            ("config.save", ["remap", "right-control", "escape"]),
            ("config.open", ["remap", "right-control", "escape"]),
        ]
        for (call, arguments) in commands {
            try bytes.write(to: config)

            let failed = try run(arguments, crashing: call)

            XCTAssertEqual(failed.status, 1, "\(call): \(failed)")
            XCTAssertEqual(failed.output, "", call)
            XCTAssertEqual(failed.errors, "error: CmdIME ran into an internal error (\(call): crashed). Nothing was changed.\n", call)
            XCTAssertEqual(try Data(contentsOf: config), bytes, call)
            XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: folder.path), ["settings.conf"], call)

            let done = try run(arguments, crashing: nil)
            XCTAssertEqual(done.status, 0, "\(call): \(done)")
            XCTAssertNotEqual(try Data(contentsOf: config), bytes, call)
        }
    }

    /// The core is asked again once the work is done, to say what that was.
    func testAFaultAfterTheWorkIsDoneDoesNotSayThatNothingWasChanged() throws {
        let first = Data(##"{"version":\##(SwitcherConfig.currentVersion),"slots":[{"id":"english","displayName":"English","tintHex":"#4D8CFF"}],"bindings":[],"inputSources":{}}"##.utf8)
        try first.write(to: config)
        let export = folder.appendingPathComponent("export").path
        XCTAssertEqual(try run(["export", export], crashing: nil).status, 0)
        let done: [(call: String, arguments: [String], sentence: String)] = [
            ("shortcut.text", ["bind", "left-control", "english"], "The settings were saved before that."),
            ("config.read", ["import", export], "The settings were imported before that."),
        ]
        for (call, arguments, sentence) in done {
            let before = try Data(contentsOf: config)

            let failed = try run(arguments, crashing: call)

            XCTAssertEqual(failed.status, 1, "\(call): \(failed)")
            XCTAssertEqual(failed.errors, "error: CmdIME ran into an internal error (\(call): crashed). \(sentence)\n", call)
            XCTAssertNotEqual(try Data(contentsOf: config), before, call)
        }

        let half = try run(["export", folder.appendingPathComponent("half").path], crashing: "config.import")
        XCTAssertEqual(half.status, 1, "\(half)")
        XCTAssertEqual(half.errors, "error: CmdIME ran into an internal error (config.import: crashed). The export may not be complete.\n")
    }

    /// Settings that cannot be read end this command without a word, and a core that fails to read them does not.
    func testTheCommandOfTheShellHookSaysSoToo() throws {
        try Data("not settings".utf8).write(to: config)
        XCTAssertEqual(try run(["program-switch", "vim"], crashing: nil).status, 0)
        try Data(##"{"version":\##(SwitcherConfig.currentVersion),"slots":[],"bindings":[],"inputSources":{}}"##.utf8).write(to: config)
        XCTAssertEqual(try run(["program-switch", "vim"], crashing: nil).status, 0)

        let failed = try run(["program-switch", "vim"], crashing: "config.read")

        XCTAssertEqual(failed.status, 1, "\(failed)")
        XCTAssertEqual(failed.errors, "error: CmdIME ran into an internal error (config.read: crashed). Nothing was changed.\n")
    }

    func testAListTheCoreFailsIsNotTakenForACompleteOne() throws {
        let failed = try run(["website-rule", "test", "https://example.com"], crashing: "website.host")
        XCTAssertEqual(failed.status, 1, "\(failed)")
        XCTAssertEqual(try run(["website-rule", "test", "https://example.com"], crashing: nil).status, 0)
    }
}
#endif
