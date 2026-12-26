#if os(macOS)
import CoreGraphics
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// Which input sources a listener starts with: before the app has heard of a change, while it scans for them, and after
/// a scan that worked or did not (B6). The scans are real ones, with a script in the place of keyboardctl.
@MainActor
final class ListenerSourcesTests: XCTestCase {
    /// What this process lists itself, which a test changes. Selecting only remembers the source.
    private final class ChangingSources: InputSourceService {
        var listed: [InputSourceInfo] = []
        var fails = false
        private(set) var selected: [String] = []
        private(set) var timesListed = 0

        func listInputSources() throws -> [InputSourceInfo] {
            timesListed += 1
            if fails { throw InputSourceServiceError.missingProperty("sources") }
            return listed
        }
        func currentInputSource() throws -> InputSourceInfo? {
            selected.last.map { InputSourceInfo(id: $0, localizedName: $0, languages: [], isSelectCapable: true) }
        }
        func selectInputSource(id: String) throws { selected.append(id) }
    }

    /// When a listener starts after a change.
    private enum Moment: CaseIterable {
        case beforeTheAppHeardOfIt, whileTheScanIsMade, afterAScanThatFailed
    }

    private let otherChinese = InputSourceInfo(id: "other.chinese", localizedName: "Other", languages: ["zh-Hans"], isSelectCapable: true)
    private let added = InputSourceInfo(id: "added.japanese", localizedName: "Added", languages: ["ja"], isSelectCapable: true)
    /// The Japanese slot takes this one before `added`, so `added` is selected only when this one is not in the list.
    private let kana = RememberingSources.kana
    private lazy var withoutJapanese = [RememberingSources.abc, otherChinese]
    private let sources = ChangingSources()
    private lazy var switcher = InputSourceSwitcher(config: .default, inputSources: sources, postKana: nil)

    /// The app after a scan, with a listener that has run and was paused.
    private func begin(listing listed: [InputSourceInfo], finding found: [InputSourceInfo]) throws {
        sources.listed = listed
        switcher = InputSourceSwitcher(config: .default, inputSources: sources, postKana: nil)
        try scan(finding: found)
        try startedListener().stop()
    }

    /// Has the sources scanned for and takes the result, as the app does. `meanwhile` runs when the scan has listed `found`
    /// and has not come back. With nothing to find there is no scanner, and the scan fails.
    private func scan(finding found: [InputSourceInfo]?, meanwhile: () throws -> Void = {}) throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: folder) }
        let scanner = folder.appendingPathComponent("scanner")
        try Data("""
            #!/bin/sh
            cd "${0%/*}" && list=$(cat list) && : > listed
            while [ ! -e over ]; do /bin/sleep 0.01; done
            printf %s "$list"
            """.utf8).write(to: scanner)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: scanner.path)
        try JSONEncoder().encode(found ?? []).write(to: folder.appendingPathComponent("list"))

        let isBack = expectation(description: "the scan is back")
        var result: InputSourceRefreshResult?
        Task {
            result = try? await sources.refreshedInputSources(using: found == nil ? nil : scanner)
            isBack.fulfill()
        }
        if found != nil {
            let end = Date(timeIntervalSinceNow: 2)
            while !FileManager.default.fileExists(atPath: folder.appendingPathComponent("listed").path), Date() < end {
                RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
            }
            XCTAssertTrue(FileManager.default.fileExists(atPath: folder.appendingPathComponent("listed").path), "the scan has not listed them")
            try meanwhile()
            try Data().write(to: folder.appendingPathComponent("over"))
        }
        wait(for: [isBack], timeout: 5)
        let scan = try XCTUnwrap(result)
        XCTAssertEqual(scan.fallbackReason == nil, found != nil)
        switcher.updateConfig(switcher.config, scan: scan)
    }

    private func startedListener() throws -> EventTapMonitor {
        let listener = EventTapMonitor(switcher: switcher, access: FakeTaps().access, loop: TapLoop(CFRunLoopGetMain()))
        try listener.start()
        return listener
    }

    /// Presses Option+J, the trigger of the Japanese slot, and says what was selected.
    private func pressJapanese(_ listener: EventTapMonitor) -> [String] {
        selected {
            XCTAssertNil(listener.handle(.keyDown, key(38, flags: .maskAlternate)))
        }
    }

    /// Taps right Command, the trigger of the Chinese slot, and says what was selected.
    private func pressChinese(_ listener: EventTapMonitor) -> [String] { tapCommand(54, listener) }

    /// Taps left Command, the trigger of the English slot, and says what was selected.
    private func pressEnglish(_ listener: EventTapMonitor) -> [String] { tapCommand(55, listener) }

    private func tapCommand(_ keyCode: Int, _ listener: EventTapMonitor) -> [String] {
        selected {
            _ = listener.handle(.flagsChanged, key(keyCode, flags: .maskCommand))
            _ = listener.handle(.flagsChanged, key(keyCode, flags: []))
        }
    }

    private func selected(by press: () -> Void) -> [String] {
        let before = sources.selected.count
        press()
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        return Array(sources.selected.dropFirst(before))
    }

    private func key(_ keyCode: Int, flags: CGEventFlags) -> CGEvent {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(keyCode), keyDown: true)!
        event.flags = flags
        return event
    }

    /// Resumes and presses the Japanese slot's trigger once.
    private func resumeAndPressJapanese() throws -> [String] {
        let listener = try startedListener()
        defer { listener.stop() }
        return pressJapanese(listener)
    }

    /// The same at one of the moments after a change, which a scan finds as `found` or fails to.
    private func resumeAndPressJapanese(_ moment: Moment, found: [InputSourceInfo]) throws -> [String] {
        switch moment {
        case .beforeTheAppHeardOfIt:
            return try resumeAndPressJapanese()
        case .whileTheScanIsMade:
            let listener = try startedListener(whileScanningFor: found)
            defer { listener.running.stop() }
            // The same one goes by what the scan has found once that is back.
            XCTAssertEqual(pressJapanese(listener.running), [found.contains(kana) ? kana.id : added.id])
            return listener.selected
        case .afterAScanThatFailed:
            try scan(finding: nil)
            return try resumeAndPressJapanese()
        }
    }

    /// Resumes when the scan has listed `found` and is not back, and presses the Japanese slot's trigger once before it is.
    private func startedListener(
        whileScanningFor found: [InputSourceInfo], after change: () -> Void = {}
    ) throws -> (running: EventTapMonitor, selected: [String]) {
        var listener: EventTapMonitor?
        var selected: [String] = []
        try scan(finding: found) {
            change()
            let started = try startedListener()
            selected = pressJapanese(started)
            listener = started
        }
        return (try XCTUnwrap(listener), selected)
    }

    // MARK: - A source that was added

    private func addASourceInThePauseAndResume(_ moment: Moment) throws -> [String] {
        try begin(listing: withoutJapanese, finding: withoutJapanese)
        sources.listed += [added]
        return try resumeAndPressJapanese(moment, found: withoutJapanese + [added])
    }

    func testAnAddedSourceIsThereBeforeTheAppHasHeardOfIt() throws {
        XCTAssertEqual(try addASourceInThePauseAndResume(.beforeTheAppHeardOfIt), [added.id])
    }

    func testAnAddedSourceIsThereWhileTheScanIsMade() throws {
        XCTAssertEqual(try addASourceInThePauseAndResume(.whileTheScanIsMade), [added.id])
    }

    func testAnAddedSourceIsThereAfterAScanThatFailed() throws {
        XCTAssertEqual(try addASourceInThePauseAndResume(.afterAScanThatFailed), [added.id])
    }

    func testAnAddedSourceIsThereAfterAScanThatFoundIt() throws {
        try begin(listing: withoutJapanese, finding: withoutJapanese)
        let listener = try startedListener()
        sources.listed += [added]
        try scan(finding: withoutJapanese + [added])
        listener.stop()

        XCTAssertEqual(try resumeAndPressJapanese(), [added.id])
    }

    /// The scan had listed them already, and this process lists it by the time the scan is back.
    func testASourceAddedInTheMiddleOfAScanIsThere() throws {
        try begin(listing: withoutJapanese, finding: withoutJapanese)
        let listener = try startedListener()
        try scan(finding: withoutJapanese) { sources.listed += [added] }
        XCTAssertEqual(pressJapanese(listener), [added.id])
        listener.stop()

        XCTAssertEqual(try resumeAndPressJapanese(), [added.id])
    }

    func testAnOlderScanDoesNotTakeAwayWhatWasAddedBeforeTheListenerStarted() throws {
        try begin(listing: withoutJapanese, finding: withoutJapanese)
        let listener = try startedListener(whileScanningFor: withoutJapanese) { sources.listed += [added] }
        defer { listener.running.stop() }

        XCTAssertEqual(listener.selected, [added.id])
        XCTAssertEqual(pressJapanese(listener.running), [added.id], "when the scan is back")
    }

    /// The scan is another process and may see it first.
    func testASourceOnlyTheScanFoundIsThereAsSoonAsThisProcessListsIt() throws {
        try begin(listing: withoutJapanese + [added], finding: withoutJapanese + [added, kana])
        let listener = try startedListener()
        defer { listener.stop() }
        XCTAssertEqual(pressJapanese(listener), [added.id])

        sources.listed += [kana]
        XCTAssertEqual(pressJapanese(listener), [kana.id])
    }

    // MARK: - A source that was removed

    /// This process goes on listing Kotoeri, which a scan has found gone.
    func testASourceRemovedEarlierStaysOutWhenAnotherIsAdded() throws {
        for moment in Moment.allCases {
            try begin(listing: withoutJapanese + [kana], finding: withoutJapanese)
            sources.listed += [added]
            XCTAssertEqual(try resumeAndPressJapanese(moment, found: withoutJapanese + [added]), [added.id], "\(moment)")
        }
    }

    /// Until then it looks the same here as one that this process never stopped listing.
    func testASourcePutBackIsThereOnlyOnceAScanHasFoundIt() throws {
        for moment in Moment.allCases {
            try begin(listing: withoutJapanese + [kana], finding: withoutJapanese)
            XCTAssertEqual(try resumeAndPressJapanese(moment, found: withoutJapanese + [kana]), [], "\(moment)")

            try scan(finding: withoutJapanese + [kana])
            XCTAssertEqual(try resumeAndPressJapanese(), [kana.id], "\(moment)")
        }
    }

    func testASourceThisProcessNoLongerListsIsGone() throws {
        for moment in Moment.allCases {
            try begin(listing: withoutJapanese + [kana, added], finding: withoutJapanese + [kana, added])
            sources.listed.removeAll { $0 == kana }
            XCTAssertEqual(try resumeAndPressJapanese(moment, found: withoutJapanese + [added]), [added.id], "\(moment)")
        }
    }

    func testASourceOnlyTheScanFoundIsGoneOnceItIsRemoved() throws {
        // This process did not list Kotoeri when the scan began, and does not after it was removed.
        try begin(listing: withoutJapanese + [added], finding: withoutJapanese + [added, kana])
        XCTAssertEqual(try resumeAndPressJapanese(), [added.id])
    }

    // MARK: - The list in use

    /// The first choice of a slot is selected without a look at the list. For any other the first may have appeared.
    func testASourceTheScanFoundGoneIsNotSelectedThoughThisProcessListsIt() throws {
        sources.listed = withoutJapanese + [kana, added]
        let listener = try startedListener()
        defer { listener.stop() }
        try scan(finding: withoutJapanese + [added])
        let before = sources.timesListed

        XCTAssertEqual(pressEnglish(listener) + pressEnglish(listener), [RememberingSources.abc.id, RememberingSources.abc.id])
        XCTAssertEqual(sources.timesListed, before)
        XCTAssertEqual(pressJapanese(listener) + pressJapanese(listener), [added.id, added.id])
        XCTAssertEqual(sources.timesListed, before + 2)
    }

    func testAListenerThatRunsGoesByANewListAsSoonAsItComes() throws {
        sources.listed = withoutJapanese + [kana]
        let listener = try startedListener()
        defer { listener.stop() }
        XCTAssertEqual(pressJapanese(listener), [kana.id])

        sources.listed += [added]
        try scan(finding: withoutJapanese + [added])

        XCTAssertEqual(pressJapanese(listener), [added.id])
    }

    /// Opening the settings window has the sources scanned for too.
    func testAScanWithoutAChangeLeavesWhatTheLastOneFound() throws {
        for found in [withoutJapanese + [added], nil] {
            try begin(listing: withoutJapanese + [kana, added], finding: withoutJapanese + [added])
            try scan(finding: found)
            XCTAssertEqual(try resumeAndPressJapanese(), [added.id], found == nil ? "it failed" : "it worked")
        }
    }

    func testWhatAListenerStartedWithStandsUntilTheNextScan() throws {
        try begin(listing: withoutJapanese, finding: withoutJapanese)
        sources.listed += [added]
        let listener = try startedListener()
        defer { listener.stop() }

        switcher.updateConfig(switcher.config)
        XCTAssertEqual(pressJapanese(listener), [added.id], "after a change of the settings")
        try scan(finding: nil)
        XCTAssertEqual(pressJapanese(listener), [added.id], "after a scan that failed")
        try scan(finding: withoutJapanese)
        XCTAssertEqual(pressJapanese(listener), [], "after a scan that did not find it")
    }

    func testEveryStartGoesByTheScanAndNotByTheStartBefore() throws {
        try begin(listing: withoutJapanese, finding: withoutJapanese)
        sources.listed += [added]
        XCTAssertEqual(try resumeAndPressJapanese(), [added.id])

        sources.listed += [RememberingSources.pinyin]
        let second = try startedListener()
        XCTAssertEqual(pressJapanese(second), [added.id])
        XCTAssertEqual(pressChinese(second), [RememberingSources.pinyin.id])
        second.stop()

        sources.listed.removeAll { $0 == added }
        let third = try startedListener()
        defer { third.stop() }
        XCTAssertEqual(pressJapanese(third), [])
        XCTAssertEqual(pressChinese(third), [RememberingSources.pinyin.id])
    }

    func testAListenerGoesByTheScanAloneWhenThisProcessCouldNotListThem() throws {
        // Not when the scan began: nothing says that Kotoeri is not one the scan found gone.
        sources.fails = true
        try scan(finding: withoutJapanese + [added])
        sources.fails = false
        sources.listed = withoutJapanese + [kana]
        XCTAssertEqual(try resumeAndPressJapanese(), [added.id])

        // Not when the listener starts, though it could in between.
        try begin(listing: withoutJapanese, finding: withoutJapanese + [added])
        sources.listed += [kana]
        XCTAssertEqual(try resumeAndPressJapanese(), [kana.id])
        var messages: [String] = []
        switcher.onMessage = { messages.append($0) }
        sources.fails = true
        let listener = try startedListener()
        defer { listener.stop() }
        XCTAssertEqual(messages.filter { $0.hasPrefix("Input source refresh failed") }.count, 1, "\(messages)")
        XCTAssertEqual(pressJapanese(listener), [added.id])
    }
}
#endif
