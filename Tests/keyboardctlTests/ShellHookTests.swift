import Foundation
import XCTest
@testable import keyboardctl

/// The hook a shell runs before every command names keyboardctl by its file. The rc files here are made up.
final class ShellHookTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("keyboardctl-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: folder)
    }

    /// Typed as `keyboardctl` and found through PATH, from another folder.
    func testTheHookNamesTheFileThatRuns() throws {
        let built = Bundle(for: Self.self).bundleURL.deletingLastPathComponent().resolvingSymlinksInPath().path
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["keyboardctl", "shell-init", "zsh"]
        process.currentDirectoryURL = folder
        process.environment = ["PATH": "\(built):/usr/bin:/bin"]
        let output = Pipe()
        process.standardOutput = output
        try process.run()
        let hook = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        process.waitUntilExit()

        XCTAssertEqual(process.terminationStatus, 0)
        XCTAssertTrue(hook.contains("'\(built)/keyboardctl'"), hook)
        XCTAssertFalse(hook.contains(folder.lastPathComponent), hook)
    }

    func testWithoutItsOwnFileNoHookIsWritten() throws {
        let rcFile = folder.appendingPathComponent(".zshrc")
        let before = Data("# mine\n".utf8)
        try before.write(to: rcFile)
        func says(_ command: () throws -> Void) -> String? {
            do {
                try command()
                return nil
            } catch {
                return error.localizedDescription
            }
        }

        let reason = "keyboardctl did not find its own file, which the shell hook has to name. Nothing was changed."
        let install = CLI(args: ["shell-integration", "install", "--file", rcFile.path])
        XCTAssertEqual(says { try install.manageShellIntegration(executable: nil) }, reason)
        XCTAssertEqual(try Data(contentsOf: rcFile), before)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: folder.path), [".zshrc"])
        XCTAssertEqual(says { try CLI(args: ["shell-init", "zsh"]).printShellHook(executable: nil) }, reason)
    }
}
