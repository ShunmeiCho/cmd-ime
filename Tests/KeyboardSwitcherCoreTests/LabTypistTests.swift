import XCTest
@testable import KeyboardSwitcherCore

/// Types into fakes only: no real key is sent and no real window is read.
final class LabTypistTests: XCTestCase {
    private final class Field {
        var text: String
        init(_ text: String = "") { self.text = text }
    }

    /// A desktop whose focus the test moves by hand.
    private final class FakeDesktop: LabDesktop {
        enum Step: Equatable {
            case readFocus
            case post(LabKeyEvent)
        }

        var focused: LabFocus?
        /// Runs while the lab waits, which is when a user has the time to click elsewhere.
        var onWait: (() -> Void)?
        var acceptsText = true
        private(set) var steps: [Step] = []

        var events: [LabKeyEvent] {
            steps.compactMap { step in
                guard case let .post(event) = step else { return nil }
                return event
            }
        }
        var presses: [Int] { events.filter(\.isDown).map(\.keyCode) }

        func focus() -> LabFocus? {
            steps.append(.readFocus)
            return focused
        }
        func post(_ event: LabKeyEvent) { steps.append(.post(event)) }
        func text(of element: AnyObject) -> String? { (element as? Field)?.text }
        func setText(_ text: String, of element: AnyObject) -> Bool {
            guard acceptsText, let field = element as? Field else { return false }
            field.text = text
            return true
        }
        func wait(milliseconds: Int) { onWait?() }
    }

    private let draft = URL(fileURLWithPath: "/tmp/cmd-ime-lab-test/cmd-ime-lab.txt")
    private let page = URL(fileURLWithPath: "/tmp/cmd-ime-lab-test/cmd-ime-lab.html")
    private let abc = InputSourceInfo(
        id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true
    )
    private let google = InputSourceInfo(
        id: "com.google.inputmethod.Japanese.base", localizedName: "Hiragana", languages: ["ja"], isSelectCapable: true
    )

    private func focus(_ document: URL?, pid: Int32 = 100, isTextArea: Bool = true, field: Field = Field()) -> LabFocus {
        LabFocus(processID: pid, document: document, isTextArea: isTextArea, element: field)
    }

    private func typist(on desktop: FakeDesktop, field: Field = Field(), document: URL? = nil) throws -> LabTypist {
        let document = document ?? draft
        desktop.focused = focus(document, field: field)
        return try LabTypist(confirming: document, on: desktop)
    }

    private func assertStops(_ stop: LabStop, _ body: () throws -> Void, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertThrowsError(try body(), file: file, line: line) { error in
            XCTAssertEqual(error as? LabStop, stop, file: file, line: line)
        }
    }

    func testAnotherWindowOfTheSameAppStopsTheRun() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        try lab.press(45)
        desktop.focused = focus(URL(fileURLWithPath: "/tmp/thesis.txt"))

        assertStops(.focusMoved) { try lab.press(34) }
        assertStops(.focusMoved) { try lab.tapModifier(55, flags: 0) }

        XCTAssertEqual(desktop.presses, [45], "nothing is pressed after the other window took the focus")
        XCTAssertEqual(LabStop.focusMoved.exitCode, 8)
    }

    func testAnotherTabOfTheSameBrowserStopsTheRun() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop, document: page)
        try lab.press(45)
        desktop.focused = focus(URL(string: "https://example.com/compose"))

        assertStops(.focusMoved) { try lab.press(LabExpectation.returnKey) }

        XCTAssertEqual(desktop.presses, [45])
    }

    func testAnotherFieldOfTheDraftsOwnWindowStopsTheRun() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        desktop.focused = focus(draft, isTextArea: false)

        assertStops(.focusMoved) { try lab.press(45) }

        XCTAssertEqual(desktop.presses, [])
    }

    func testAnUnreadableFocusStopsTheRun() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        desktop.focused = nil

        assertStops(.focusUnreadable) { try lab.press(45) }
        assertStops(.focusUnreadable) { try lab.tapModifier(55, flags: 0) }
        assertStops(.focusUnreadable) { try lab.emptyDraft() }

        XCTAssertEqual(desktop.presses, [])
        XCTAssertEqual(LabStop.focusUnreadable.exitCode, 8)
    }

    func testNothingIsTypedWhenTheAppKeepsShowingADocumentThatWasAlreadyOpen() {
        let theirs = Field("their text")
        let desktop = FakeDesktop()
        desktop.focused = focus(URL(fileURLWithPath: "/tmp/thesis.txt"), field: theirs)

        assertStops(.draftNotConfirmed) { _ = try LabTypist(confirming: draft, on: desktop) }

        XCTAssertEqual(desktop.events, [])
        XCTAssertEqual(theirs.text, "their text")
        XCTAssertEqual(LabStop.draftNotConfirmed.exitCode, 7)
    }

    func testTheRunWaitsForTheDraftToGetTheFocus() throws {
        let desktop = FakeDesktop()
        desktop.focused = focus(URL(fileURLWithPath: "/tmp/thesis.txt"))
        var waits = 0
        desktop.onWait = { [draft] in
            waits += 1
            if waits == 3 {
                desktop.focused = LabFocus(processID: 100, document: draft, isTextArea: true, element: Field())
            }
        }

        let lab = try LabTypist(confirming: draft, on: desktop)
        try lab.press(45)

        XCTAssertEqual(desktop.presses, [45])
    }

    func testEmptyingTheDraftNeverTouchesWhatTookTheFocus() throws {
        let desktop = FakeDesktop()
        let mine = Field("nihao")
        let theirs = Field("selected text")
        let lab = try typist(on: desktop, field: mine)
        desktop.focused = focus(URL(fileURLWithPath: "/tmp/thesis.txt"), field: theirs)

        assertStops(.focusMoved) { try lab.emptyDraft() }

        XCTAssertEqual(theirs.text, "selected text")
        XCTAssertEqual(desktop.events, [])
    }

    func testEmptyingTheDraftSendsNoKeyAndWritesOnlyToTheDraft() throws {
        let desktop = FakeDesktop()
        let mine = Field("nihao")
        let theirs = Field("selected text")
        let lab = try typist(on: desktop, field: mine)
        // The focus moves right after the write: the text read back is still the draft's.
        desktop.onWait = { [self] in desktop.focused = focus(URL(fileURLWithPath: "/tmp/thesis.txt"), field: theirs) }

        try lab.emptyDraft()

        XCTAssertEqual(mine.text, "")
        XCTAssertEqual(theirs.text, "selected text")
        XCTAssertEqual(desktop.events, [])
    }

    func testADraftThatCannotBeEmptiedStopsTheRun() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop, field: Field("nihao"))
        desktop.acceptsText = false

        assertStops(.draftNotEmptied) { try lab.emptyDraft() }

        XCTAssertEqual(desktop.events, [])
    }

    func testTheKanaKeyIsNotSentOnceTheFocusMoved() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        desktop.focused = focus(URL(fileURLWithPath: "/tmp/thesis.txt"))
        var selected = false

        assertStops(.focusMoved) {
            try lab.enter(google, current: abc, userRecipes: [], select: { selected = true })
        }

        XCTAssertEqual(desktop.events, [])
        XCTAssertFalse(selected)
    }

    func testTheKanaKeyGoesToTheDraftBeforeTheSelection() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        var pressesAtSelection: [Int] = []

        try lab.enter(google, current: abc, userRecipes: [], select: { pressesAtSelection = desktop.presses })

        XCTAssertEqual(pressesAtSelection, [SwitchActivationPolicy.kanaKeyCode])
        XCTAssertEqual(desktop.events.map(\.kind), [.kana, .kana])
    }

    /// The process the lab selects from has no view of the focus, so it must leave the Kana key out.
    func testTheSelectingChildProcessSendsNoKey() {
        let arguments = Array(SourceCommandPolicy.selectOnlyArguments(id: google.id).dropFirst())

        XCTAssertEqual(SourceCommandPolicy.parse(arguments), .select(id: google.id, waitMilliseconds: nil))
        XCTAssertEqual(
            SourceCommandPolicy.selectionStep(
                target: google, current: abc, userRecipes: [], canPostKeys: true, arguments: arguments
            ),
            .select(postsKana: false)
        )
    }

    func testComingBackFromTheOtherAppToAnotherWindowStopsTheRun() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        try lab.tapModifier(55, flags: 0x100000)
        let before = desktop.events
        // Another app and back: the client is in front again, on a different window.
        desktop.focused = focus(nil, pid: 200, isTextArea: false)
        desktop.focused = focus(URL(fileURLWithPath: "/tmp/letter.txt"), pid: 100)

        assertStops(.focusMoved) { try lab.press(45) }
        assertStops(.focusMoved) { _ = try lab.draftText() }

        XCTAssertEqual(desktop.events, before)
    }

    func testAnotherAppInFrontStopsTheRun() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        desktop.focused = focus(nil, pid: 200, isTextArea: false)

        assertStops(.focusMoved) { try lab.press(45) }

        XCTAssertEqual(desktop.events, [])
        XCTAssertEqual(LabStop.focusMoved.exitCode, 8)
    }

    func testAKeyAlreadyDownIsReleasedAfterTheFocusMoved() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        desktop.onWait = { [self] in desktop.focused = focus(URL(fileURLWithPath: "/tmp/thesis.txt")) }

        try lab.press(45)
        XCTAssertEqual(desktop.events.map(\.isDown), [true, false])
        assertStops(.focusMoved) { try lab.press(34) }

        desktop.focused = focus(draft)
        try lab.tapModifier(55, flags: 0x100000)
        XCTAssertEqual(desktop.events.map(\.isDown), [true, false, true, false])
        XCTAssertEqual(desktop.events.map(\.keyCode), [45, 45, 55, 55])
    }

    /// Option+J.
    private let chord = [
        LabStroke(keyCode: 58, isDown: true, flags: 0x8_0020, isModifier: true, waitMs: 30),
        LabStroke(keyCode: 38, isDown: true, flags: 0x8_0020, isModifier: false, waitMs: 30),
        LabStroke(keyCode: 38, isDown: false, flags: 0x8_0020, isModifier: false, waitMs: 30),
        LabStroke(keyCode: 58, isDown: false, flags: 0, isModifier: true, waitMs: 30),
    ]

    func testAChordStopsWhenTheFocusMovesAndLetsGoOfWhatIsDown() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        try lab.play(chord)
        XCTAssertEqual(desktop.events, chord.map(\.event))
        for (index, step) in desktop.steps.enumerated() {
            guard case let .post(event) = step, event.isDown else { continue }
            XCTAssertEqual(desktop.steps[index - 1], .readFocus)
        }

        desktop.onWait = { [self] in desktop.focused = focus(URL(fileURLWithPath: "/tmp/thesis.txt")) }
        assertStops(.focusMoved) { try lab.play(chord) }
        XCTAssertEqual(Array(desktop.events.dropFirst(4)), [chord[0].event, chord[3].event])
    }

    #if DEBUG
    func testAChordStopsWhenTheCoreFailsAndLetsGoOfWhatIsDown() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        // It fails while Option is down and J is not yet.
        desktop.onWait = { _ = LabPlan.modifierFlags(keyCode: 58) }
        try whileTheCoreCrashes(on: "lab.modifierFlags") {
            XCTAssertThrowsError(try lab.play(chord)) {
                XCTAssertEqual($0 as? CoreFault, CoreFault(function: "lab.modifierFlags", reason: "crashed"))
            }
        }
        XCTAssertEqual(desktop.events, [chord[0].event, chord[3].event])
    }
    #endif

    func testTheFocusIsReadRightBeforeEveryPress() throws {
        let desktop = FakeDesktop()
        let lab = try typist(on: desktop)
        try lab.press(45)
        try lab.tapModifier(55, flags: 0x100000)
        try lab.enter(google, current: abc, userRecipes: [], select: {})
        try lab.press(LabExpectation.returnKey)

        for (index, step) in desktop.steps.enumerated() {
            guard case let .post(event) = step, event.isDown else { continue }
            XCTAssertEqual(desktop.steps[index - 1], .readFocus)
        }
        XCTAssertEqual(desktop.presses.count, 4)
    }
}
