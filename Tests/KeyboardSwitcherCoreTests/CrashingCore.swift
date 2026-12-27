#if DEBUG
import Foundation
@testable import KeyboardSwitcherCore

/// Runs `body` as a process of its own would: what the core fails at in there is not held against the tests beside it.
func inAProcessOfItsOwn<Result>(_ body: () throws -> Result) rethrows -> Result {
    try CoreFaults.$record.withValue(CoreFaults.Record(), operation: body)
}

/// The core answers `function` with a crash, as it does when it panics. Other calls, those of a test that runs at the
/// same time included, get their real answers.
func whileTheCoreCrashes<Result>(on function: String, _ body: () throws -> Result) rethrows -> Result {
    let record = CoreFaults.record === CoreFaults.ofThisProcess ? CoreFaults.Record() : CoreFaults.record
    return try CoreFaults.$record.withValue(record) {
        try CoreFaults.$standIn.withValue({ $0 == function ? CoreFaults.crash : nil }, operation: body)
    }
}
#endif
