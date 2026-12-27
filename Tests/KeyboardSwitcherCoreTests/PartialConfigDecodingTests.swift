import XCTest
@testable import KeyboardSwitcherCore

final class PartialConfigDecodingTests: XCTestCase {
    func testPartialConfigLoadsWithoutRecoveryOrDiskChanges() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let store = ConfigStore(url: directory.appendingPathComponent("config.json"))
        let data = Data(#"{"version":2,"slots":[{"id":"korean"}],"bindings":[],"inputSources":{"korean":{"preferredIDs":["ko.source"],"fallbackLanguage":"ko"}}}"#.utf8)
        try data.write(to: store.url)

        let result = try store.loadOrRecover()

        XCTAssertNil(result.recoveredBackupURL)
        XCTAssertFalse(result.isFirstRun)
        XCTAssertEqual(result.config.slots.map(\.id.rawValue), ["korean"])
        XCTAssertEqual(result.config.preference(for: InputRole(rawValue: "korean")).preferredIDs, ["ko.source"])
        XCTAssertEqual(try Data(contentsOf: store.url), data)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: directory.path), ["config.json"])
        let roundTrip = try JSONDecoder().decode(SwitcherConfig.self, from: JSONEncoder().encode(result.config))
        XCTAssertEqual(roundTrip, result.config)
    }
}
