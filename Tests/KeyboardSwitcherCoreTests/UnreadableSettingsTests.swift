import Foundation
import Testing
@testable import KeyboardSwitcherCore

/// What the app says of a settings file it cannot use. It says it in the user's language, so the sentence is the
/// system's own; where in the file it is, in English, is for the command line.
struct UnreadableSettingsTests {
    private let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)

    private static let files = [
        (#"{"version": 3, "bind"#, missing: false),
        (#"{"version": "two"}"#, missing: false),
        (#"{"version": 3}"#, missing: true),
        (#"{"version": 3, "bindings": null}"#, missing: true),
    ]

    private struct Version: Decodable {
        let version: Int
    }

    /// The error of a file that does not decode, as 0.18.4 passed it on.
    private func sentence(missing: Bool) throws -> String {
        let error = #expect(throws: DecodingError.self) {
            try JSONDecoder().decode(Version.self, from: Data((missing ? "{}" : "[]").utf8))
        }
        return try #require(error).localizedDescription
    }

    private func transfer(_ contents: String) throws -> SettingsTransfer {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let store = ConfigStore(url: folder.appendingPathComponent("config.json"))
        try Data(contents.utf8).write(to: store.url)
        return SettingsTransfer(store: store, recipesURL: folder.appendingPathComponent("activation-recipes.json"))
    }

    @Test("a change on disk that cannot be used", arguments: files)
    func reload(contents: String, missing: Bool) throws {
        let decision = ConfigReload.decide(fileData: Data(contents.utf8), applied: .default)
        #expect(decision == .unreadable(try sentence(missing: missing)))
    }

    @Test("an import that cannot be used", arguments: files)
    func importing(contents: String, missing: Bool) throws {
        let transfer = try transfer(contents)
        defer { try? FileManager.default.removeItem(at: folder) }
        #expect(throws: SettingsTransferError.unreadableConfig(try sentence(missing: missing))) {
            try transfer.inspect(folder)
        }
    }

    @Test("an export of settings that cannot be used", arguments: files)
    func exporting(contents: String, missing: Bool) throws {
        let transfer = try transfer(contents)
        defer { try? FileManager.default.removeItem(at: folder) }
        #expect(throws: SettingsTransferError.unreadableCurrentConfig(try sentence(missing: missing))) {
            try transfer.export(to: folder.appendingPathComponent("export"))
        }
    }
}
