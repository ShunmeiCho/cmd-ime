#if os(macOS)
import CoreGraphics
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// Which source a press selects when scans fail, overlap or come back late, and when a listener is paused in between (B6).
/// Kotoeri comes and goes. Once it was there this process goes on listing it, as macOS does, so that only a scan tells
/// whether it still is. The Japanese slot names it first, and falls back on another one that is always there. The scans
/// are real ones, with a script in the place of keyboardctl.
@MainActor
final class InputSourceScansTests: XCTestCase {
    /// What this process lists. Selecting only remembers the source.
    private final class Listed: InputSourceService {
        var sources = [RememberingSources.abc, InputSourceScansTests.other, RememberingSources.kana]
        /// What is there once those have been listed one more time, nil for the same.
        var next: [InputSourceInfo]?
        var fails = false
        /// Whether selecting a source that is not there fails, as it does on macOS, and those it has failed for.
        var refusesAbsent = false
        private(set) var refused: [String] = []
        private(set) var selected: [String] = []
        private(set) var timesListed = 0

        func listInputSources() throws -> [InputSourceInfo] {
            timesListed += 1
            if fails { throw CocoaError(.featureUnsupported) }
            defer {
                sources = next ?? sources
                next = nil
            }
            return sources
        }
        func currentInputSource() throws -> InputSourceInfo? { sources.first { $0.id == selected.last } }
        func selectInputSource(id: String) throws {
            if refusesAbsent, !sources.contains(where: { $0.id == id }) {
                refused.append(id)
                throw CocoaError(.featureUnsupported)
            }
            selected.append(id)
        }
    }

    /// A scan that has begun, and ends when the test says so.
    private struct Scan {
        let folder: URL
        var over: URL { folder.appendingPathComponent("over") }
    }

    private nonisolated static let other = InputSourceInfo(id: "other.japanese", localizedName: "Other", languages: ["ja"], isSelectCapable: true)
    private let kana = RememberingSources.kana.id, other = InputSourceScansTests.other.id, abc = RememberingSources.abc.id
    private let without = [RememberingSources.abc, InputSourceScansTests.other]
    private let with = [RememberingSources.abc, InputSourceScansTests.other, RememberingSources.kana]

    private let listed = Listed()
    private var begun: [Scan] = []
    private var timesEnded = 0
    /// How long the scans asked to wait before each further try, and those waits that are not over.
    private var waits: [Duration] = []
    private var waiting: [CheckedContinuation<Void, Never>] = []
    private var outcomes: [InputSourceScans.Outcome] = []
    /// What the settings window shows of the scans. The user can take it down.
    private var window = SettingsNotices()
    private var notice: String? { window.failure(.sourceScan) }
    private var listener: EventTapMonitor?
    private lazy var switcher = InputSourceSwitcher(config: .default, inputSources: listed, postKana: nil)
    private lazy var scans: InputSourceScans = {
        let scans = InputSourceScans(for: switcher, pause: { [unowned self] in await hold($0) }, scan: { [unowned self] in try await scan() })
        scans.onScan = { [unowned self] in outcomes.append($0) }
        scans.onNotice = { [unowned self] in window.sourcesScanned($0) }
        return scans
    }()

    override func tearDown() async throws { finish() }

    private func finish() {
        listener?.stop()
        waiting.forEach { $0.resume() }
        for scan in begun { try? Data().write(to: scan.over) }
        runMainLoop(for: 5) { timesEnded == begun.count }
        for scan in begun { try? FileManager.default.removeItem(at: scan.folder) }
    }

    private func hold(_ time: Duration) async {
        waits.append(time)
        await withCheckedContinuation { waiting.append($0) }
    }

    private func scan() async throws -> InputSourceRefreshResult {
        let scan = Scan(folder: FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString))
        try FileManager.default.createDirectory(at: scan.folder, withIntermediateDirectories: false)
        let scanner = scan.folder.appendingPathComponent("scanner")
        try Data("""
            #!/bin/sh
            cd "${0%/*}" || exit 9
            while [ ! -e over ]; do /bin/sleep 0.01; done
            cat list 2>/dev/null || exit 7
            """.utf8).write(to: scanner)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: scanner.path)
        begun.append(scan)
        defer { timesEnded += 1 }
        return try await listed.refreshedInputSources(using: scanner)
    }

    private func runMainLoop(for time: TimeInterval = 0.02, orUntil isDone: () -> Bool = { false }) {
        let end = Date(timeIntervalSinceNow: time)
        while !isDone(), Date() < end { _ = RunLoop.main.run(mode: .default, before: min(end, Date(timeIntervalSinceNow: 0.005))) }
    }

    /// The scan that `action` makes begin, nil when it makes none.
    private func scan(begunBy action: () throws -> Void) rethrows -> Scan? {
        let before = begun.count
        try action()
        runMainLoop(for: 0.5) { begun.count > before }
        XCTAssertLessThanOrEqual(begun.count, before + 1)
        return begun.count > before ? begun.last : nil
    }

    /// Asks for a scan, as the app does when macOS says that the sources changed.
    private func request() -> Scan? {
        scan { Task { await scans.refresh() } }
    }

    private func resume() throws -> Scan? {
        _ = scans
        let next = EventTapMonitor(switcher: switcher, access: FakeTaps().access, loop: TapLoop(CFRunLoopGetMain()))
        listener = next
        return try scan { try next.start() }
    }

    private func afterTheWaits() -> Scan? {
        scan {
            let over = waiting
            waiting = []
            over.forEach { $0.resume() }
        }
    }

    /// Ends a scan, with nothing found when it fails. Nothing happens when there is no such scan: what a press selects then
    /// shows that one was missing.
    private func end(_ scan: Scan?, finding found: [InputSourceInfo]?) throws {
        guard let scan else { return }
        if let found { try JSONEncoder().encode(found).write(to: scan.folder.appendingPathComponent("list")) }
        let before = timesEnded
        try Data().write(to: scan.over)
        runMainLoop(for: 5) { timesEnded > before }
        XCTAssertGreaterThan(timesEnded, before, "the scan is not back")
        runMainLoop()
    }

    /// Presses Option+J, the trigger of the Japanese slot, and says what was selected.
    private func pressJapanese() throws -> String? {
        try selected {
            let optionJ = CGEvent(keyboardEventSource: nil, virtualKey: 38, keyDown: true)!
            optionJ.flags = .maskAlternate
            XCTAssertNil($0.handle(.keyDown, optionJ))
        }
    }

    private func selected(by press: (EventTapMonitor) -> Void) throws -> String? {
        let before = listed.selected.count
        press(try XCTUnwrap(listener))
        runMainLoop(for: 0.05)
        XCTAssertLessThanOrEqual(listed.selected.count, before + 1)
        return listed.selected.count > before ? listed.selected.last : nil
    }

    /// A listener has run and is paused, and the last scan has found Kotoeri gone.
    private func pauseWithKotoeriGone() throws {
        let resumed = try resume()
        try end(resumed, finding: with)
        try end(request(), finding: without)
        XCTAssertEqual(try pressJapanese(), other)
        XCTAssertNil(notice)
        listener?.stop()
    }

    // MARK: - After a pause

    func testASourcePutBackIsSelectedOnceTheScanOfTheResumeHasFoundIt() throws {
        try pauseWithKotoeriGone()
        let resumed = try resume()
        XCTAssertEqual(try pressJapanese(), other, "nobody has seen that it is back")
        XCTAssertTrue(notice?.contains("Hiragana") == true, "the user is not told: \(notice ?? "nothing")")

        try end(resumed, finding: with)
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertNil(notice)
    }

    /// Two that no slot names suit the Japanese slot alike, and the first in the list is taken.
    func testTheFirstOfTwoPutBackIsMissedAsWell() throws {
        let first = InputSourceInfo(id: "first.japanese", localizedName: "First", languages: ["ja"], isSelectCapable: true)
        listed.sources = [RememberingSources.abc, first, Self.other]
        try end(resume(), finding: without)
        XCTAssertEqual(try pressJapanese(), other)
        XCTAssertNil(notice)
        listener?.stop()

        let resumed = try resume()
        XCTAssertEqual(try pressJapanese(), other)
        XCTAssertTrue(notice?.hasPrefix("First ") == true, "the user is not told: \(notice ?? "nothing")")
        try end(resumed, finding: listed.sources)
        XCTAssertEqual(try pressJapanese(), first.id)
        XCTAssertNil(notice)
    }

    func testAScanFromBeforeTheResumeTakesNothingFromTheOneAfterIt() throws {
        try pauseWithKotoeriGone()
        let early = request()
        let resumed = try resume()
        try end(resumed, finding: with)
        try end(early, finding: without)
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertNil(notice)
    }

    func testTheFirstScanEverLeavesOutWhatOnlyThisProcessLists() throws {
        let first = try resume()
        XCTAssertEqual(try pressJapanese(), kana, "no scan has found it gone")
        try end(first, finding: without)
        XCTAssertEqual(try pressJapanese(), other)
        XCTAssertNil(notice)
    }

    func testAListenerThatCannotStartHasNothingScanned() throws {
        _ = scans
        var access = FakeTaps().access
        access.makeTap = { _, _, _ in nil }
        let failing = EventTapMonitor(switcher: switcher, access: access, loop: TapLoop(CFRunLoopGetMain()))
        XCTAssertNil(try scan { XCTAssertThrowsError(try failing.start()) })
    }

    // MARK: - Two at once

    /// The later one fails, before or after the earlier one is back.
    func testAnEarlierScanThatWorkedCountsWhenTheLaterOneFails() throws {
        for (isBack, isEarlierFirst) in [(true, true), (true, false), (false, true), (false, false)] {
            try pauseWithKotoeriGone()
            try end(resume(), finding: isBack ? without : with)
            try end(request(), finding: isBack ? without : with)
            let earlier = request()
            let later = request()
            if isEarlierFirst { try end(earlier, finding: isBack ? with : without) }
            try end(later, finding: nil)
            if !isEarlierFirst { try end(earlier, finding: isBack ? with : without) }
            XCTAssertEqual(try pressJapanese(), isBack ? kana : other, "\(isBack ? "put back" : "removed"), the \(isEarlierFirst ? "earlier" : "later") one first")
            listener?.stop()
        }
    }

    @MainActor
    private final class UnderWay {
        var scans: [CheckedContinuation<InputSourceRefreshResult, Never>] = []
        var timesOver = 0
        var outcome: SwitchOutcome?
    }

    /// Three scans, which find Kotoeri, find it gone or fail, and end in every order.
    func testWhatTheLastOneBegunThatWorkedFoundIsInUseAfterEveryOrder() {
        var orders = 0
        var wrong: [String] = []

        /// `ends` has the scans in the order they end, each with how many have begun by then.
        func check(_ ends: [(scan: Int, begunBefore: Int)], _ found: [Bool?]) {
            orders += 1
            let underWay = UnderWay()
            let switcher = InputSourceSwitcher(config: .default, inputSources: listed, postKana: nil)
            switcher.updateConfig(.default, scan: result(false))
            let scans = InputSourceScans(for: switcher) { await withCheckedContinuation { underWay.scans.append($0) } }
            for end in ends {
                while underWay.scans.count < end.begunBefore {
                    let next = underWay.scans.count + 1
                    Task { await scans.refresh(); underWay.timesOver += 1 }
                    runMainLoop(for: 5) { underWay.scans.count == next }
                }
                let next = underWay.timesOver + 1
                underWay.scans[end.scan].resume(returning: result(found[end.scan]))
                runMainLoop(for: 5) { underWay.timesOver == next }
            }
            let expected = (found.last { $0 != nil } ?? false) == true ? kana : other
            switcher.requestSwitch(toSlot: .japanese) { underWay.outcome = $0 }
            runMainLoop(for: 5) { underWay.outcome != nil }
            if underWay.outcome != .confirmed || listed.selected.last != expected {
                wrong.append("\(ends.map { "\($0.scan + 1) of \($0.begunBefore)" }) \(found.map { $0.map { $0 ? "there" : "gone" } ?? "failed" })")
            }
        }

        func result(_ found: Bool?) -> InputSourceRefreshResult {
            InputSourceRefreshResult(
                sources: found == false ? without : with, listedBefore: found == nil ? nil : Set(with.map(\.id)), fallbackReason: found == nil ? "failed" : nil
            )
        }

        func every(_ ends: [(scan: Int, begunBefore: Int)], _ found: [Bool?]) {
            guard ends.count < 3 else { return check(ends, found) }
            for begun in max(1, ends.last?.begunBefore ?? 1)...3 {
                for scan in 0..<begun where !ends.contains(where: { $0.scan == scan }) {
                    every(ends + [(scan, begun)], found)
                }
            }
        }

        for first in [true, false, nil] as [Bool?] {
            for second in [true, false, nil] as [Bool?] {
                for third in [true, false, nil] as [Bool?] { every([], [first, second, third]) }
            }
        }
        XCTAssertEqual(orders, 405)
        XCTAssertEqual(wrong.count, 0, wrong.prefix(5).joined(separator: "\n"))
    }

    // MARK: - After a failure

    func testAScanThatFailsIsTriedAgainFourTimesAndNoMore() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: nil)
        for _ in 1...4 {
            XCTAssertEqual(try pressJapanese(), other, "found gone, and listed here all along")
            try end(afterTheWaits(), finding: nil)
        }
        XCTAssertEqual(waits, [.seconds(1), .seconds(2), .seconds(4), .seconds(8)])
        XCTAssertNil(afterTheWaits())
        XCTAssertEqual(notice, "Input source refresh failed: The input-source scanner exited with status 7.")
        XCTAssertEqual(try pressJapanese(), other)
        XCTAssertTrue(notice?.contains("Hiragana") == true, "the user is not told: \(notice ?? "nothing")")

        try end(request(), finding: with)
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertNil(notice)
        XCTAssertNil(afterTheWaits())
    }

    func testTheFirstTryThatWorksIsTheLast() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: nil)
        try end(afterTheWaits(), finding: nil)
        try end(afterTheWaits(), finding: with)
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertNil(notice)
        XCTAssertEqual(waits.count, 2)
        XCTAssertNil(afterTheWaits())
    }

    /// Two that fail one after the other do not have twice as many tries.
    func testALaterRequestTakesOverTheTries() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: nil)
        try end(request(), finding: nil)
        XCTAssertEqual(waits, [.seconds(1), .seconds(1)])
        try end(afterTheWaits(), finding: with)
        XCTAssertEqual(waits.count, 2)
        XCTAssertEqual(try pressJapanese(), kana)
    }

    func testNothingIsTriedAgainOnceTheListenerHasStopped() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: nil)
        XCTAssertEqual(waits.count, 1)
        listener?.stop()
        XCTAssertNil(afterTheWaits())

        try end(request(), finding: nil)
        XCTAssertEqual(waits.count, 1, "asked for in the pause")
    }

    func testATryUnderWayWhenTheListenerStopsChangesNothing() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: nil)
        let tried = afterTheWaits()
        XCTAssertNotNil(tried)
        listener?.stop()
        let before = outcomes
        try end(tried, finding: with)
        XCTAssertEqual(outcomes, before)
        XCTAssertNil(afterTheWaits())

        let resumed = try resume()
        XCTAssertEqual(try pressJapanese(), other)
        try end(resumed, finding: with)
        XCTAssertEqual(try pressJapanese(), kana)
    }

    #if DEBUG
    /// With a scanner that never works, in a pause and with tries given up in every pause.
    func testRequestsThatFailedDoNotPileUp() throws {
        var underWay: [CheckedContinuation<InputSourceRefreshResult, Never>] = [], waiting: [CheckedContinuation<Void, Never>] = []
        var last: InputSourceScans.Outcome?
        let failure = InputSourceRefreshResult(sources: with, listedBefore: nil, fallbackReason: "no scanner")
        let scans = InputSourceScans(
            for: switcher, pause: { _ in await withCheckedContinuation { waiting.append($0) } },
            scan: { await withCheckedContinuation { underWay.append($0) } }
        )
        func end(_ index: Int, _ result: InputSourceRefreshResult) {
            underWay.remove(at: index).resume(returning: result)
            runMainLoop()
        }
        func request() {
            let next = underWay.count + 1
            Task { last = await scans.refresh() }
            runMainLoop(for: 5) { underWay.count == next }
        }

        for _ in 1...20 {
            request()
            end(0, failure)
        }
        XCTAssertEqual(scans.requestsKeptForTesting, 1)

        for _ in 1...5 {
            switcher.listenerDidStart()
            runMainLoop(for: 5) { underWay.count == 1 }
            end(0, failure)
            waiting.removeLast().resume()
            runMainLoop(for: 5) { underWay.count == 1 }
            switcher.listenerDidStop()
            end(0, failure)
        }
        XCTAssertEqual(scans.requestsKeptForTesting, 1)

        // The earlier of two fails first, and the later one is cancelled.
        for _ in 1...5 {
            request()
            let later = Task { await scans.refresh() }
            runMainLoop(for: 5) { underWay.count == 2 }
            end(0, failure)
            later.cancel()
            end(0, failure)
        }
        XCTAssertEqual(scans.requestsKeptForTesting, 1)

        // Three at once: the last two fail, and the first one still counts.
        for _ in 1...3 { request() }
        XCTAssertEqual(scans.requestsKeptForTesting, 4)
        end(1, failure)
        XCTAssertEqual(scans.requestsKeptForTesting, 2)
        end(1, failure)
        XCTAssertEqual(scans.requestsKeptForTesting, 1)
        end(0, InputSourceRefreshResult(sources: without, listedBefore: Set(with.map(\.id)), fallbackReason: nil))
        XCTAssertEqual(last, .taken(without))
        request()
        end(0, InputSourceRefreshResult(sources: with, listedBefore: Set(with.map(\.id)), fallbackReason: nil))
        XCTAssertEqual(scans.requestsKeptForTesting, 0)
        waiting.forEach { $0.resume() }
    }
    #endif

    // MARK: - What is still said once a scan has worked

    private static let failure = "Input source refresh failed: The input-source scanner exited with status 7."

    /// A press that goes to the other one, and says why.
    private func pressMissesKotoeri(line: UInt = #line) throws {
        XCTAssertEqual(try pressJapanese(), other, line: line)
        XCTAssertTrue(notice?.hasPrefix("Hiragana was not used") == true, "the user is told: \(notice ?? "nothing")", line: line)
    }

    func testASourceIsNotSaidToBeMissingOnceAScanHasFoundIt() throws {
        try pauseWithKotoeriGone()
        let earlier = try resume(), later = request()
        try pressMissesKotoeri()
        try end(earlier, finding: with)
        XCTAssertNil(notice, "it has been found")
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertNil(notice)
        try end(later, finding: with)
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertNil(notice)
    }

    /// The later one may still see it, so the user has to know.
    func testASourceIsStillSaidToBeMissingWhenOnlyTheEarlierScanIsBackWithoutIt() throws {
        try pauseWithKotoeriGone()
        let earlier = try resume(), later = request()
        try end(earlier, finding: without)
        try pressMissesKotoeri()
        try end(later, finding: with)
        XCTAssertNil(notice)
        XCTAssertEqual(try pressJapanese(), kana)
    }

    private enum After: CaseIterable { case itFailed, itIsTriedAgain, anotherIsAskedFor }

    /// The later one has failed. That is still so when the earlier one finds the source, and is no reason for another try.
    func testOnlyTheLaterFailureIsLeftOnceTheEarlierScanHasFoundTheSource() throws {
        for after in After.allCases {
            try pauseWithKotoeriGone()
            let earlier = try resume()
            try end(request(), finding: nil)
            XCTAssertEqual(notice, Self.failure)
            let last = after == .itFailed ? nil : after == .itIsTriedAgain ? afterTheWaits() : request()
            let tries = waits
            try pressMissesKotoeri()
            try end(earlier, finding: with)
            XCTAssertEqual(notice, Self.failure, "\(after)")
            XCTAssertEqual(try pressJapanese(), kana, "\(after)")
            XCTAssertEqual(notice, Self.failure, "\(after)")
            XCTAssertEqual(waits, tries, "\(after)")

            try end(last ?? afterTheWaits(), finding: with)
            XCTAssertNil(notice, "\(after)")
            XCTAssertEqual(try pressJapanese(), kana, "\(after)")
            XCTAssertNil(afterTheWaits(), "\(after)")
            listener?.stop()
        }
    }

    func testAFailureTheUserTookDownStaysDownWhenAnEarlierScanWorks() throws {
        try pauseWithKotoeriGone()
        let earlier = try resume()
        try end(request(), finding: nil)
        window.dismissFailure(.sourceScan)
        try end(earlier, finding: with)
        XCTAssertNil(notice)
        try end(afterTheWaits(), finding: nil)
        XCTAssertEqual(notice, Self.failure, "it has failed again")
    }

    /// With the last one on its way. What failed without a word goes on being held back for that one.
    func testAFailureIsOverOnceALaterScanHasWorked() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: nil)
        let next = request(), last = request()
        XCTAssertEqual(notice, Self.failure)
        try end(next, finding: with)
        XCTAssertNil(notice)
        XCTAssertEqual(try pressJapanese(), kana)

        let more = request()
        try end(last, finding: nil)
        XCTAssertNil(notice)
        try end(more, finding: nil)
        XCTAssertEqual(notice, Self.failure)
    }

    /// The third fails without a word, for the fourth is on its way. What was said of the second is still so when the first
    /// one works, which began before it.
    func testAFailureThatWasSaidStandsWhenTheNextOneFailsWithoutAWord() throws {
        for isTakenDown in [false, true] {
            try pauseWithKotoeriGone()
            let first = try resume()
            try end(request(), finding: nil)
            XCTAssertEqual(notice, Self.failure)
            if isTakenDown { window.dismissFailure(.sourceScan) }
            let said = notice, before = outcomes
            let third = request(), last = request()
            try end(third, finding: nil)
            XCTAssertEqual(notice, said, "taken down: \(isTakenDown)")
            try end(first, finding: with)
            XCTAssertEqual(notice, said, "taken down: \(isTakenDown), the fourth is not back")
            XCTAssertEqual(try pressJapanese(), kana)
            XCTAssertEqual(notice, said, "taken down: \(isTakenDown)")
            try end(last, finding: with)
            XCTAssertNil(notice)
            XCTAssertEqual(outcomes, before + [.taken(with), .taken(with)])
            listener?.stop()
        }
    }

    // MARK: - When the first choice goes as well

    private static let first = InputSourceInfo(id: "first.japanese", localizedName: "First", languages: ["ja"], isSelectCapable: true)
    /// First goes in the pause, or only once the listener runs, which finds that out by selecting it. With another one to
    /// fall back on or without.
    private static let waysToGo: [(inThePause: Bool, hasOther: Bool)] = [(true, true), (true, false), (false, true), (false, false)]

    /// The slot names First and then Kotoeri. A scan has found Kotoeri gone, a listener has been paused and resumed, and
    /// First has gone.
    private func resumeWithoutTheFirst(_ way: (inThePause: Bool, hasOther: Bool), listing isListed: Bool) throws -> Scan? {
        let always = way.hasOther ? without : [RememberingSources.abc]
        var config = SwitcherConfig.default
        config.inputSources[InputRole.japanese.rawValue] = RoleInputSourcePreference(preferredIDs: [Self.first.id, kana], fallbackLanguage: "ja")
        switcher.updateConfig(config)
        listed.refusesAbsent = true
        listed.sources = always + [RememberingSources.kana, Self.first]
        try end(resume(), finding: listed.sources)
        try end(request(), finding: always + [Self.first])
        XCTAssertEqual(try pressJapanese(), Self.first.id)
        XCTAssertNil(notice)
        listener?.stop()

        let left = always + (isListed ? [RememberingSources.kana] : [])
        if way.inThePause { listed.sources = left }
        defer { listed.sources = left }
        return try resume()
    }

    private var isKotoeriMissed: Bool { notice?.hasPrefix("Hiragana was not used") == true }

    /// The press selects the other one or nothing. Before that it asks for First, when nothing has said yet that it is gone.
    private func pressFindsTheFirstGone(_ way: (inThePause: Bool, hasOther: Bool), line: UInt = #line) throws {
        let before = listed.refused.count
        XCTAssertEqual(try pressJapanese(), way.hasOther ? other : nil, "\(way)", line: line)
        XCTAssertEqual(Array(listed.refused[before...]), way.inThePause ? [] : [Self.first.id], "\(way)", line: line)
    }

    func testASourceLeftOutIsToldThoughTheFirstChoiceHasGone() throws {
        for way in Self.waysToGo {
            let resumed = try resumeWithoutTheFirst(way, listing: true)
            try pressFindsTheFirstGone(way)
            XCTAssertTrue(isKotoeriMissed, "\(way), the user is told: \(notice ?? "nothing")")
            try end(resumed, finding: listed.sources)
            XCTAssertNil(notice, "\(way)")
            XCTAssertEqual(try pressJapanese(), kana, "\(way)")
            XCTAssertNil(notice, "\(way)")
            listener?.stop()
        }
    }

    func testNothingIsToldWhenTheFirstChoiceHasGoneAndNothingWasLeftOut() throws {
        for way in Self.waysToGo {
            let resumed = try resumeWithoutTheFirst(way, listing: false)
            try pressFindsTheFirstGone(way)
            XCTAssertNil(notice, "\(way)")
            try end(resumed, finding: listed.sources)
            XCTAssertNil(notice, "\(way)")
            listener?.stop()
        }
    }

    /// Kotoeri comes or goes right after the list that a press goes by.
    func testWhatIsToldGoesByTheSameListAsThePress() throws {
        for way in Self.waysToGo {
            for isListed in [true, false] {
                let resumed = try resumeWithoutTheFirst(way, listing: isListed)
                listed.next = listed.sources.filter { $0.id != kana } + (isListed ? [] : [RememberingSources.kana])
                let before = listed.timesListed
                try pressFindsTheFirstGone(way)
                XCTAssertEqual(listed.timesListed, before + 1, "\(way)")
                XCTAssertEqual(isKotoeriMissed, isListed, "\(way), the user is told: \(notice ?? "nothing")")
                try end(resumed, finding: listed.sources)
                XCTAssertNil(notice, "\(way)")
                listener?.stop()
            }
        }
    }

    /// The scan began when this process could not list them, and is all there is to go by. A list is made for what is told,
    /// and none when nothing can be missing.
    func testAScanThatAloneCountsIsGoneByWithoutAListUnlessALaterOneIsOnItsWay() throws {
        listed.sources = without + [RememberingSources.kana]
        try end(resume(), finding: with)
        listed.fails = true
        try end(request(), finding: without)
        listed.fails = false
        for _ in 1...2 {
            let before = listed.timesListed
            XCTAssertEqual(try pressJapanese(), other)
            XCTAssertEqual(listed.timesListed, before)
            XCTAssertNil(notice)
        }

        let later = request(), before = listed.timesListed
        XCTAssertEqual(try pressJapanese(), other)
        XCTAssertEqual(listed.timesListed, before + 1)
        XCTAssertTrue(isKotoeriMissed, "the user is told: \(notice ?? "nothing")")
        try end(later, finding: with)
        XCTAssertNil(notice)
        XCTAssertEqual(try pressJapanese(), kana)
    }

    // MARK: - A request that is cancelled

    /// Asks for a scan, and cancels that once the scan has begun and `meanwhile` is over. From before it was asked for until
    /// it is over, the app hears of `heard` and of nothing else.
    private func requestAndCancel(hearing heard: [InputSourceScans.Outcome] = [], meanwhile: () throws -> Void = {}) throws {
        let before = outcomes
        var outcome: InputSourceScans.Outcome?
        var request: Task<Void, Never>?
        XCTAssertNotNil(scan { request = Task { outcome = await scans.refresh() } })
        try meanwhile()
        request?.cancel()
        runMainLoop(for: 5) { outcome != nil }
        runMainLoop()
        XCTAssertEqual(outcome, .passedOver)
        XCTAssertEqual(outcomes, before + heard)
    }

    func testACancelledRequestChangesNothing() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: without)
        try requestAndCancel()
        XCTAssertNil(notice)
        XCTAssertEqual(try pressJapanese(), other)
        XCTAssertNil(notice)

        // Nor when a key was pressed before it was cancelled.
        try requestAndCancel { XCTAssertEqual(try pressJapanese(), other) }
        XCTAssertNil(notice)
        XCTAssertEqual(try pressJapanese(), other)
        XCTAssertNil(notice)
        XCTAssertEqual(waits, [])
    }

    func testACancelledRequestLeavesTheOneBeforeItsTriesAndNoMore() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: nil)
        try requestAndCancel()
        XCTAssertEqual(waits, [.seconds(1)], "the wait goes on")
        try end(afterTheWaits(), finding: nil)

        // This wait is over before the other request is cancelled.
        try requestAndCancel { XCTAssertNil(afterTheWaits()) }
        XCTAssertEqual(waits, [.seconds(1), .seconds(2), .seconds(4)])
        try end(afterTheWaits(), finding: nil)
        try requestAndCancel { XCTAssertNil(afterTheWaits()) }
        XCTAssertNil(afterTheWaits())
        try requestAndCancel()
        XCTAssertNil(afterTheWaits())
        XCTAssertEqual(waits.count, 4)
        XCTAssertEqual(notice, "Input source refresh failed: The input-source scanner exited with status 7.")
    }

    /// The first one failed when the second was to say how things are.
    func testAFailureIsToldWhenTheRequestAfterItIsCancelled() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: without)
        let first = request()
        try requestAndCancel {
            try end(first, finding: nil)
            XCTAssertNil(notice)
        }
        XCTAssertEqual(notice, "Input source refresh failed: The input-source scanner exited with status 7.")
        try end(afterTheWaits(), finding: with)
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertNil(notice)
    }

    /// The one before was said and taken down. This is another failure.
    func testAFailureHeldBackIsToldThoughTheOneBeforeWasTakenDown() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: nil)
        window.dismissFailure(.sourceScan)
        let next = request()
        try requestAndCancel {
            try end(next, finding: nil)
            XCTAssertNil(notice)
        }
        XCTAssertEqual(notice, Self.failure)
    }

    func testCancellingALaterRequestDoesNotBringBackWhatIsOver() throws {
        try pauseWithKotoeriGone()
        let earlier = try resume()
        try requestAndCancel(hearing: [.taken(with)]) {
            try pressMissesKotoeri()
            try end(earlier, finding: with)
            XCTAssertNil(notice)
        }
        XCTAssertNil(notice)
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertNil(notice)
    }

    /// Nobody has seen yet that it is back, whether the one before is on its way or has failed.
    func testCancellingALaterRequestTakesNothingFromWhatIsSaidOfAMissingSource() throws {
        for hasFailed in [false, true] {
            try pauseWithKotoeriGone()
            var earlier = try resume()
            if hasFailed { try end(earlier, finding: nil) }
            let tries = waits
            try requestAndCancel { try pressMissesKotoeri() }
            XCTAssertTrue(notice?.hasPrefix("Hiragana was not used") == true, "failed: \(hasFailed), the user is told: \(notice ?? "nothing")")
            XCTAssertEqual(waits, tries)
            if hasFailed { earlier = afterTheWaits() }
            try end(earlier, finding: with)
            XCTAssertNil(notice)
            XCTAssertEqual(try pressJapanese(), kana)
            listener?.stop()
        }
    }

    // MARK: - What the app hears

    func testAScannerThatHangsIsAFailure() throws {
        try pauseWithKotoeriGone()
        let before = timesEnded
        _ = try resume()
        runMainLoop(for: 5) { timesEnded > before }
        runMainLoop()
        XCTAssertEqual(notice, "Input source refresh failed: The input-source scanner did not finish in time.")
        try end(afterTheWaits(), finding: with)
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertNil(notice)
    }

    /// App Memory picks from the app's list, which must not bring back what a scan found gone.
    func testAfterAFailureTheAppGoesByTheSameListAsTheKeys() throws {
        try pauseWithKotoeriGone()
        try end(resume(), finding: nil)
        var sources: [InputSourceInfo]?
        if case .failed(_, let known)? = outcomes.last { sources = known }
        XCTAssertEqual(sources, without, "\(outcomes)")
    }

    // MARK: - What does not change

    func testASlotThatHasItsFirstChoiceNeitherWaitsNorLooks() throws {
        try end(resume(), finding: with)
        listener?.stop()
        _ = try resume()
        let before = listed.timesListed
        XCTAssertEqual(try pressJapanese(), kana)
        XCTAssertEqual(try selected {
            _ = $0.handle(.flagsChanged, leftCommand(.maskCommand))
            _ = $0.handle(.flagsChanged, leftCommand([]))
        }, abc)
        XCTAssertEqual(listed.timesListed, before)
        XCTAssertNil(notice)
    }

    private func leftCommand(_ flags: CGEventFlags) -> CGEvent {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: 55, keyDown: true)!
        event.flags = flags
        return event
    }

    func testAFallbackThatIsNotForWantOfAScanIsNoNews() throws {
        listed.sources = without
        try end(resume(), finding: without)
        _ = request()
        XCTAssertEqual(try pressJapanese(), other)
        XCTAssertNil(notice)
    }
}
#endif
