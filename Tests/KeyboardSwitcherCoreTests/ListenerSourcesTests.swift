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

    private func switcher(_ sources: ChangingSources) -> InputSourceSwitcher {
        InputSourceSwitcher(config: .default, inputSources: sources, postKana: nil)
    }

    private func startedListener(_ switcher: InputSourceSwitcher) throws -> EventTapMonitor {
        let listener = EventTapMonitor(switcher: switcher, access: FakeTaps().access, loop: TapLoop(CFRunLoopGetMain()))
        try listener.start()
        return listener
    }

    /// Presses Option+J, the trigger of the Japanese slot, and says what was selected.
    private func pressJapanese(_ listener: EventTapMonitor, _ sources: ChangingSources) -> [String] {
        let before = sources.selected.count
        let optionJ = CGEvent(keyboardEventSource: nil, virtualKey: 38, keyDown: true)!
        optionJ.flags = .maskAlternate
        XCTAssertNil(listener.handle(.keyDown, optionJ))
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        return Array(sources.selected.dropFirst(before))
    }

    func testAListenerThatRunsGoesByANewListAsSoonAsItComes() throws {
        // This process goes on listing Kotoeri, which was removed.
        let sources = ChangingSources()
        let switcher = switcher(sources)
        let listener = try startedListener(switcher)
        defer { listener.stop() }
        XCTAssertEqual(pressJapanese(listener, sources), [RememberingSources.kana.id])

        switcher.updateConfig(switcher.config, sources: withoutJapanese + [added])

        XCTAssertEqual(pressJapanese(listener, sources), [added.id])
    }

    /// Pause, and Resume while the new list is still being made, or after nobody could make it: the app then
    /// only goes over its settings again.
    func testAListenerThatStartsWithoutTheNewListDoesNotGoByTheOneBeforeIt() throws {
        for (name, isLost) in [("late", false), ("lost", true)] {
            let sources = ChangingSources()
            let switcher = switcher(sources)
            switcher.updateConfig(switcher.config, sources: withoutJapanese)
            let paused = try startedListener(switcher)
            sources.listed = withoutJapanese + [added]
            switcher.sourcesChanged()
            if isLost { switcher.updateConfig(switcher.config) }
            paused.stop()

            let resumed = try startedListener(switcher)
            XCTAssertEqual(pressJapanese(resumed, sources), [added.id], name)

            // It came after all. That one stands from here on, for the next listener too.
            switcher.updateConfig(switcher.config, sources: withoutJapanese + [RememberingSources.kana])
            XCTAssertEqual(pressJapanese(resumed, sources), [RememberingSources.kana.id], name)
            resumed.stop()
            let next = try startedListener(switcher)
            XCTAssertEqual(pressJapanese(next, sources), [RememberingSources.kana.id], name)
            next.stop()
        }
    }
}
#endif
