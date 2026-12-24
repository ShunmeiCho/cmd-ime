import XCTest
@testable import KeyboardSwitcherCore

/// Everything here runs on stand-ins: no test reads or writes the real preference.
final class SystemInputBadgeTests: XCTestCase {
    private final class FakePreference: SystemInputBadgePreference {
        var storedValue: Any?
        /// What a configuration profile pins, if one does.
        var pinned: Any?
        private(set) var writes = 0
        var effectiveValue: Any? { pinned ?? storedValue }

        init(_ value: Any? = nil) { storedValue = value }

        func write(_ value: Any?) {
            writes += 1
            storedValue = value
        }
    }

    private final class FakeNotes: SystemInputBadgeNotes {
        private(set) var values: [String: Any] = [:]
        init(legacyMark: Bool = false) {
            if legacyMark { values[SystemInputBadge.NoteKey.legacyMark] = true }
        }
        func object(forKey key: String) -> Any? { values[key] }
        func set(_ value: Any?, forKey key: String) { values[key] = value }
        func removeObject(forKey key: String) { values[key] = nil }
    }

    private func badge(_ version: String, _ preference: FakePreference, _ notes: FakeNotes) -> SystemInputBadge {
        let parts = version.split(separator: ".").compactMap { Int($0) }
        return SystemInputBadge(
            version: OperatingSystemVersion(majorVersion: parts[0], minorVersion: parts[1], patchVersion: 0),
            preference: preference, notes: notes
        )
    }

    private func badge(_ preference: FakePreference, _ notes: FakeNotes) -> SystemInputBadge {
        badge("26.4", preference, notes)
    }

    private func assertSame(_ value: Any?, _ expected: Any?, _ message: String = "", line: UInt = #line) {
        XCTAssertTrue(SystemInputBadge.isSame(value, expected),
                      "\(message) \(String(describing: value)) is not \(String(describing: expected))", line: line)
    }

    private func assertHides(_ version: String, line: UInt = #line) throws {
        let preference = FakePreference()
        try badge(version, preference, FakeNotes()).sync(bubbleOn: true)
        assertSame(preference.storedValue, false, version, line: line)
    }

    private func assertLeavesAlone(_ version: String, line: UInt = #line) throws {
        let preference = FakePreference()
        try badge(version, preference, FakeNotes()).sync(bubbleOn: true)
        XCTAssertEqual(preference.writes, 0, version, line: line)
    }

    /// Hides the badge over `original`, turns the bubble off, and expects `original` back.
    private func assertRestores(_ original: Any?, line: UInt = #line) throws {
        let preference = FakePreference(original)
        let notes = FakeNotes()
        try badge(preference, notes).sync(bubbleOn: true)
        assertSame(preference.storedValue, false, "hidden", line: line)
        try badge(preference, notes).sync(bubbleOn: false)
        assertSame(preference.storedValue, original, "restored", line: line)
        XCTAssertTrue(notes.values.isEmpty, line: line)
    }

    // MARK: - Which versions

    func testMacOS27Point0And27Point1AreLeftAlone() throws {
        try assertLeavesAlone("27.0")
        try assertLeavesAlone("27.1")
    }

    func testBeforeMacOS14ThereIsNoBadgeToHide() throws {
        try assertLeavesAlone("13.6")
    }

    func testEveryOtherVersionHidesTheBadgeAsBefore() throws {
        for version in ["14.0", "15.2", "26.0", "26.4", "27.2", "28.0"] { try assertHides(version) }
    }

    func testMacOS27Point3HidesTheBadge() throws {
        try assertHides("27.3")
    }

    // MARK: - What CmdIME wrote is taken back

    func testAnUpgradeToAVersionLeftAloneTakesBackWhatCmdIMEWrote() throws {
        let preference = FakePreference(true)
        let notes = FakeNotes()
        try badge("26.4", preference, notes).sync(bubbleOn: true)

        try badge("27.0", preference, notes).sync(bubbleOn: true)

        assertSame(preference.storedValue, true)
        XCTAssertTrue(notes.values.isEmpty)
    }

    func testAValueTheUserWroteStaysOnAVersionLeftAlone() throws {
        let preference = FakePreference(false)
        try badge("27.0", preference, FakeNotes()).sync(bubbleOn: true)
        XCTAssertEqual(preference.writes, 0)
    }

    func testTheBadgeIsHiddenAgainOnceTheVersionAllowsIt() throws {
        let preference = FakePreference()
        let notes = FakeNotes()
        try badge("27.1", preference, notes).sync(bubbleOn: true)
        try badge("27.2", preference, notes).sync(bubbleOn: true)
        assertSame(preference.storedValue, false)
    }

    // MARK: - The original comes back

    func testAMissingKeyIsMissingAgain() throws { try assertRestores(nil) }

    func testANumberComesBackAsThatNumber() throws { try assertRestores(NSNumber(value: Int32(1))) }

    func testAStringComesBackAsThatString() throws { try assertRestores("YES") }

    func testABooleanTrueComesBack() throws { try assertRestores(true) }

    func testQuittingForGoodGivesTheOriginalBack() throws {
        let preference = FakePreference("1")
        let notes = FakeNotes()
        try badge(preference, notes).sync(bubbleOn: true)
        try badge(preference, notes).restoreBeforeQuitting()
        assertSame(preference.storedValue, "1")
    }

    // MARK: - The mark of 0.18.4 and earlier

    func testTheOldMarkWithBooleanFalseRemovesTheKey() throws {
        for (version, bubbleOn) in [("26.4", false), ("27.0", true)] {
            let preference = FakePreference(false)
            let notes = FakeNotes(legacyMark: true)
            try badge(version, preference, notes).sync(bubbleOn: bubbleOn)
            assertSame(preference.storedValue, nil, version)
            XCTAssertTrue(notes.values.isEmpty)
        }
    }

    func testTheOldMarkWithTheNumberZeroLeavesTheNumber() throws {
        let preference = FakePreference(NSNumber(value: Int32(0)))
        let notes = FakeNotes(legacyMark: true)
        try badge(preference, notes).sync(bubbleOn: false)
        assertSame(preference.storedValue, NSNumber(value: Int32(0)))
        XCTAssertTrue(notes.values.isEmpty)
    }

    func testTheOldMarkWithAStringLeavesTheString() throws {
        let preference = FakePreference("0")
        let notes = FakeNotes(legacyMark: true)
        try badge(preference, notes).sync(bubbleOn: false)
        assertSame(preference.storedValue, "0")
        XCTAssertTrue(notes.values.isEmpty)
    }

    // MARK: - The user's own hand

    func testAValueTheUserChangedAfterwardsIsNeverOverwritten() throws {
        let preference = FakePreference()
        let notes = FakeNotes()
        try badge(preference, notes).sync(bubbleOn: true)
        preference.storedValue = true

        // The next launch, a config reload, the launch after that.
        for _ in 0..<3 { try badge(preference, notes).sync(bubbleOn: true) }

        assertSame(preference.storedValue, true)
        XCTAssertNil(notes.object(forKey: SystemInputBadge.NoteKey.before))
        XCTAssertNil(notes.object(forKey: SystemInputBadge.NoteKey.legacyMark))
    }

    /// Quitting for good, or a macOS where CmdIME leaves the badge alone, may be the first look at it.
    func testAValueTheUserChangedSurvivesAQuitOrAnUpgradeInBetween() throws {
        for lookInBetween: (SystemInputBadge) throws -> Void in [
            { try $0.restoreBeforeQuitting() }, { try $0.sync(bubbleOn: true) },
        ] {
            let preference = FakePreference()
            let notes = FakeNotes()
            try badge("26.4", preference, notes).sync(bubbleOn: true)
            preference.storedValue = true

            try lookInBetween(badge("27.0", preference, notes))
            try badge("27.2", preference, notes).sync(bubbleOn: true)

            assertSame(preference.storedValue, true)
        }
    }

    func testTurningTheBubbleOffAndOnHandsTheBadgeBackToCmdIME() throws {
        let preference = FakePreference()
        let notes = FakeNotes()
        try badge(preference, notes).sync(bubbleOn: true)
        preference.storedValue = true
        try badge(preference, notes).sync(bubbleOn: true)

        try badge(preference, notes).sync(bubbleOn: false)
        assertSame(preference.storedValue, true)
        try badge(preference, notes).sync(bubbleOn: true)
        assertSame(preference.storedValue, false)
    }

    func testABadgeHiddenByHandStaysHiddenWithTheBubbleOff() throws {
        let preference = FakePreference(false)
        try badge(preference, FakeNotes()).sync(bubbleOn: false)
        assertSame(preference.storedValue, false)
        XCTAssertEqual(preference.writes, 0)
    }

    func testAWriteMacOSDoesNotTakeIsReportedAndUndone() {
        let preference = FakePreference("1")
        preference.pinned = true
        let notes = FakeNotes()
        XCTAssertThrowsError(try badge(preference, notes).sync(bubbleOn: true))
        assertSame(preference.storedValue, "1")
        XCTAssertTrue(notes.values.isEmpty)
    }
}
