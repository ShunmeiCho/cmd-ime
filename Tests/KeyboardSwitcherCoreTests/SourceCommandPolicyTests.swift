import XCTest
@testable import KeyboardSwitcherCore

final class SourceCommandPolicyTests: XCTestCase {
    func testNoArgumentsReadsTheCurrentSource() {
        XCTAssertEqual(SourceCommandPolicy.parse([]), .read)
        XCTAssertEqual(SourceCommandPolicy.parse(["current"]), .read)
        XCTAssertEqual(SourceCommandPolicy.parse(["--json"]), .read)
    }

    func testAnIDSelectsItWithOrWithoutTheVerb() {
        let id = "com.apple.keylayout.ABC"
        XCTAssertEqual(SourceCommandPolicy.parse([id]), .select(id: id, waitMilliseconds: nil))
        XCTAssertEqual(SourceCommandPolicy.parse(["select", id]), .select(id: id, waitMilliseconds: nil))
        XCTAssertEqual(SourceCommandPolicy.parse([id, "--quiet"]), .select(id: id, waitMilliseconds: nil))
    }

    func testWaitIsReadFromTheSecondArgumentAndNeverRejected() {
        let id = "com.apple.keylayout.ABC"
        XCTAssertEqual(SourceCommandPolicy.parse([id, "120"]), .select(id: id, waitMilliseconds: 120))
        XCTAssertEqual(SourceCommandPolicy.parse([id, "-5"]), .select(id: id, waitMilliseconds: 0))
        XCTAssertEqual(SourceCommandPolicy.parse([id, "soon"]), .select(id: id, waitMilliseconds: nil))
    }

    func testOnlyADottedUnknownTokenIsTreatedAsAnID() {
        let commands: Set<String> = ["scan", "source", "switch"]
        XCTAssertTrue(SourceCommandPolicy.looksLikeInputSourceID("com.apple.keylayout.ABC", knownCommands: commands))
        XCTAssertFalse(SourceCommandPolicy.looksLikeInputSourceID("nonsense", knownCommands: commands))
        XCTAssertFalse(SourceCommandPolicy.looksLikeInputSourceID("scan", knownCommands: commands))
        XCTAssertFalse(SourceCommandPolicy.looksLikeInputSourceID("--json", knownCommands: commands))
    }

    func testRejectionTellsInstalledAndDisabledApartFromUnknown() {
        let keyboard: Set<String> = ["com.apple.keylayout.ABC"]
        XCTAssertNil(SourceCommandPolicy.rejection(
            for: "com.apple.keylayout.ABC",
            selectable: ["com.apple.keylayout.ABC"],
            keyboardSources: keyboard,
            isInstalled: true
        ))
        XCTAssertEqual(
            SourceCommandPolicy.rejection(
                for: "com.apple.keylayout.Dvorak", selectable: [], keyboardSources: keyboard, isInstalled: true
            ),
            .installedButNotEnabled(id: "com.apple.keylayout.Dvorak")
        )
        XCTAssertEqual(
            SourceCommandPolicy.rejection(
                for: "com.example.nope", selectable: [], keyboardSources: keyboard, isInstalled: false
            ),
            .unknown(id: "com.example.nope")
        )
    }

    func testAPaletteSourceIsRejectedEvenThoughItIsSelectable() {
        XCTAssertEqual(
            SourceCommandPolicy.rejection(
                for: "com.apple.CharacterPaletteIM",
                selectable: ["com.apple.CharacterPaletteIM"],
                keyboardSources: ["com.apple.keylayout.ABC"],
                isInstalled: true
            ),
            .notAKeyboardSource(id: "com.apple.CharacterPaletteIM")
        )
    }

    func testRetryStopsWhenSomethingElseMovedTheInputSource() {
        XCTAssertFalse(SourceCommandPolicy.shouldRetrySelection(current: "target", target: "target", previous: "abc"))
        XCTAssertTrue(SourceCommandPolicy.shouldRetrySelection(current: "abc", target: "target", previous: "abc"))
        XCTAssertFalse(SourceCommandPolicy.shouldRetrySelection(current: "someone.else", target: "target", previous: "abc"))
        XCTAssertTrue(SourceCommandPolicy.shouldRetrySelection(current: nil, target: "target", previous: "abc"))
    }

    // MARK: - What a selection needs

    private let abc = InputSourceInfo(
        id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true
    )
    private let google = InputSourceInfo(
        id: "com.google.inputmethod.Japanese.base", localizedName: "Hiragana", languages: ["ja"], isSelectCapable: true
    )
    private let azooKey = InputSourceInfo(
        id: "dev.ensan.inputmethod.azooKeyMac.Japanese", localizedName: "azooKey", languages: ["ja"], isSelectCapable: true
    )
    private let pinyin = InputSourceInfo(
        id: "com.tencent.inputmethod.wetype.pinyin", localizedName: "WeType", languages: ["zh-Hans"], isSelectCapable: true
    )

    private func stepWithoutPermission(
        to target: InputSourceInfo, from current: InputSourceInfo?, recipes: [ActivationRecipe] = []
    ) -> SourceCommandPolicy.SelectionStep {
        SourceCommandPolicy.selectionStep(
            target: target, current: current, userRecipes: recipes, canPostKeys: false, arguments: [target.id]
        )
    }

    func testASourceThatIsAlreadyCurrentNeedsNoPermission() {
        XCTAssertEqual(stepWithoutPermission(to: google, from: google), .alreadyCurrent)
        XCTAssertEqual(stepWithoutPermission(to: abc, from: abc), .alreadyCurrent)
    }

    func testMovingBetweenJapaneseSourcesNeedsNoPermission() {
        XCTAssertEqual(stepWithoutPermission(to: google, from: azooKey), .select(postsKana: false))
        XCTAssertEqual(stepWithoutPermission(to: azooKey, from: google), .select(postsKana: false))
    }

    func testAKanaRecipeOnANonJapaneseSourceNeedsNoPermission() {
        let recipes = [ActivationRecipe(sourceIDPrefix: "com.tencent", strategy: .kanaThenSelect)]
        XCTAssertEqual(stepWithoutPermission(to: pinyin, from: abc, recipes: recipes), .select(postsKana: false))
    }

    func testEnteringAKanaSourceFromAnotherLanguageStillNeedsPermission() {
        XCTAssertEqual(stepWithoutPermission(to: google, from: abc), .needsAccessibility)
        XCTAssertEqual(stepWithoutPermission(to: azooKey, from: pinyin), .needsAccessibility)
        XCTAssertEqual(stepWithoutPermission(to: google, from: nil), .needsAccessibility)
        XCTAssertEqual(
            SourceCommandPolicy.selectionStep(
                target: google, current: abc, userRecipes: [], canPostKeys: true, arguments: [google.id]
            ),
            .select(postsKana: true)
        )
    }
}
