#if os(macOS)
import CoreGraphics
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// Which list of input sources a listener goes by while the app is having a new one made (B6).
final class ListenerSourcesTests: XCTestCase {
    /// What this process lists, which a test can change. Selecting only remembers the source.
    private final class ChangingSources: InputSourceService {
        var listed = [RememberingSources.abc, RememberingSources.pinyin, RememberingSources.kana]
        private(set) var selected: [String] = []

        func listInputSources() throws -> [InputSourceInfo] { listed }
        func currentInputSource() throws -> InputSourceInfo? {
            selected.last.map { InputSourceInfo(id: $0, localizedName: $0, languages: [], isSelectCapable: true) }
        }
        func selectInputSource(id: String) throws { selected.append(id) }
    }

    private let added = InputSourceInfo(id: "added.japanese", localizedName: "Added", languages: ["ja"], isSelectCapable: true)
    private let withoutJapanese = [RememberingSources.abc, RememberingSources.pinyin]
    private let sources = ChangingSources()
    private lazy var switcher = InputSourceSwitcher(config: .default, inputSources: sources, postKana: nil)

    private func startedListener() throws -> EventTapMonitor {
        let listener = EventTapMonitor(switcher: switcher, access: FakeTaps().access, loop: TapLoop(CFRunLoopGetMain()))
        try listener.start()
        return listener
    }

    /// Presses Option+J, the trigger of the Japanese slot, and says what was selected.
    private func pressJapanese(_ listener: EventTapMonitor) -> [String] {
        let before = sources.selected.count
        let optionJ = CGEvent(keyboardEventSource: nil, virtualKey: 38, keyDown: true)!
        optionJ.flags = .maskAlternate
        XCTAssertNil(listener.handle(.keyDown, optionJ))
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        return Array(sources.selected.dropFirst(before))
    }

    /// A listener runs on a list with no Japanese source. One is added, the app hears of it, and the listener is paused.
    private func addASourceAndPause() throws {
        switcher.updateConfig(switcher.config, sources: withoutJapanese)
        let listener = try startedListener()
        sources.listed = withoutJapanese + [added]
        switcher.sourcesChanged()
        listener.stop()
    }

    func testAListenerThatStartsWhileTheNewListIsStillBeingMadeKnowsTheAddedSource() throws {
        try addASourceAndPause()
        let resumed = try startedListener()
        XCTAssertEqual(pressJapanese(resumed), [added.id])

        // The new list comes after all, and stands from here on, for the next listener too.
        switcher.updateConfig(switcher.config, sources: withoutJapanese + [RememberingSources.kana])
        XCTAssertEqual(pressJapanese(resumed), [RememberingSources.kana.id])
        resumed.stop()
        let next = try startedListener()
        defer { next.stop() }
        XCTAssertEqual(pressJapanese(next), [RememberingSources.kana.id])
    }

    func testAListenerThatStartsAfterNoNewListCouldBeMadeKnowsTheAddedSource() throws {
        try addASourceAndPause()
        // What the app does then: it goes over its settings again and keeps the list it had.
        switcher.updateConfig(switcher.config)
        let resumed = try startedListener()
        defer { resumed.stop() }

        XCTAssertEqual(pressJapanese(resumed), [added.id])
    }

    func testAListenerThatRunsGoesByANewListAsSoonAsItComes() throws {
        // This process goes on listing Kotoeri, which was removed.
        let listener = try startedListener()
        defer { listener.stop() }
        XCTAssertEqual(pressJapanese(listener), [RememberingSources.kana.id])

        switcher.updateConfig(switcher.config, sources: withoutJapanese + [added])

        XCTAssertEqual(pressJapanese(listener), [added.id])
    }

    /// Opening the settings window has a list made too. Nothing came or went, so whether or not that works out,
    /// the last list is better than what this process still lists.
    func testAListenerGoesByTheLastListWhenANewOneWasAskedForWithoutAChange() throws {
        switcher.updateConfig(switcher.config, sources: withoutJapanese + [added])
        switcher.updateConfig(switcher.config)
        let listener = try startedListener()
        defer { listener.stop() }

        XCTAssertEqual(pressJapanese(listener), [added.id])
    }
}
#endif
