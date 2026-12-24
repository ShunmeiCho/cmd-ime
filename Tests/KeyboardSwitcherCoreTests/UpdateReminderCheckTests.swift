import XCTest
@testable import KeyboardSwitcherCore

@MainActor
final class UpdateReminderCheckTests: XCTestCase {
    private struct Offline: Error {}
    private let now = Date(timeIntervalSince1970: 1_000_000)

    func testASkippedVersionIsNotOfferedAgain() {
        XCTAssertFalse(UpdateReminderPolicy.shouldOffer(
            latest: "0.19.0", state: .init(skippedVersion: "0.19.0"), askedByUser: false
        ))
    }

    func testTheUsersOwnCheckStillShowsASkippedVersion() {
        XCTAssertTrue(UpdateReminderPolicy.shouldOffer(
            latest: "0.19.0", state: .init(skippedVersion: "0.19.0"), askedByUser: true
        ))
    }

    func testAVersionNewerThanTheSkippedOneIsOffered() {
        XCTAssertTrue(UpdateReminderPolicy.shouldOffer(
            latest: "0.19.1", state: .init(skippedVersion: "0.19.0"), askedByUser: false
        ))
        XCTAssertTrue(UpdateReminderPolicy.shouldOffer(latest: "0.19.0", state: .init(), askedByUser: false))
    }

    func testAFailedCheckDoesNotCountAsACheck() async {
        let reminder = UpdateReminderCheck()
        var state = UpdateReminderState()
        var attempts = 0

        for _ in 0..<2 {
            let answer: String? = await reminder.runIfDue(
                now: now, state: state,
                check: { attempts += 1; throw Offline() },
                answered: { state.lastCheck = self.now }
            )
            XCTAssertNil(answer)
        }

        XCTAssertNil(state.lastCheck)
        XCTAssertEqual(attempts, 2, "the next hourly call tries again")
    }

    func testAnAnsweredCheckCountsWhateverItFound() async {
        let reminder = UpdateReminderCheck()
        var state = UpdateReminderState()
        var attempts = 0

        for _ in 0..<2 {
            _ = await reminder.runIfDue(
                now: now, state: state,
                check: { attempts += 1; return "0.18.4" },
                answered: { state.lastCheck = self.now }
            )
        }

        XCTAssertEqual(state.lastCheck, now)
        XCTAssertEqual(attempts, 1, "the next one waits for the chosen interval")
    }

    func testOnlyOneCheckRunsAtATime() async {
        let reminder = UpdateReminderCheck()
        var attempts = 0
        var second: String? = "not asked"

        let first = await reminder.runIfDue(
            now: now, state: .init(),
            check: {
                attempts += 1
                // Due again while the first is still out, as with a changed frequency.
                second = await reminder.runIfDue(
                    now: self.now, state: .init(), check: { attempts += 1; return "second" }, answered: {}
                )
                return "first"
            },
            answered: {}
        )

        XCTAssertEqual(first, "first")
        XCTAssertNil(second)
        XCTAssertEqual(attempts, 1)
    }
}
