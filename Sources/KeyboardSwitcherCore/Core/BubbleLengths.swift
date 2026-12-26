import CmdimeCore
import Foundation

/// What the core says once about the bubble, for as long as the process runs.
struct LayoutTables: Decodable {
    let badge: CoreNumbers
    let badgeInk: CoreNumbers
    let mark: CoreNumbers
    let switcherMinimumFactor: Double
    let badgeMinimumFactor: Double
    let markMinimumFactor: Double
    let sizeSliderStep: Double
    let springResponse: Double
    let settleThreshold: Double
    let staggerDelay: Double
    let revealDuration: Double
    let revealStartScale: Double
    let caretOffsetX: Double
    let caretOffsetY: Double
    let screenMargin: Double
    let maximumFieldHeight: Double
    let maximumLineHeight: Double
    let blankCheckMaximumLength: Int

    static let shared: LayoutTables = Core.ask("layout.tables", otherwise: nothing)

    /// Nothing is drawn with these. A slider needs a step.
    private static let nothing = LayoutTables(
        badge: [:], badgeInk: [:], mark: [:],
        switcherMinimumFactor: 0, badgeMinimumFactor: 0, markMinimumFactor: 0, sizeSliderStep: 1,
        springResponse: 0, settleThreshold: 0, staggerDelay: 0, revealDuration: 0, revealStartScale: 0,
        caretOffsetX: 0, caretOffsetY: 0, screenMargin: 0,
        maximumFieldHeight: 0, maximumLineHeight: 0, blankCheckMaximumLength: 0
    )
}

/// How the stored Display setting composes with a theme's layout. The stored value
/// is never rewritten; an unsupported one is coerced for rendering only.
public enum IndicatorDisplayComposition {
    public static func supported(_ archetype: BubbleArchetype) -> [SwitchIndicatorContentStyle] {
        Core.ask("layout.displays", ["archetype": archetype])
    }

    public static func effective(
        _ stored: SwitchIndicatorContentStyle,
        for archetype: BubbleArchetype
    ) -> SwitchIndicatorContentStyle {
        Core.plain("layout.display", ["archetype": archetype, "stored": stored]).word(otherwise: stored)
    }
}

/// Every length the shared bubble view needs, in points, already multiplied by the
/// Size and Scale settings. The bubble itself is measured from its content; these
/// are the inputs of that layout, not a size table.
public struct BubbleMetrics: Equatable, Sendable {
    public static let switcherMinimumFactor = LayoutTables.shared.switcherMinimumFactor
    public static let badgeMinimumFactor = LayoutTables.shared.badgeMinimumFactor
    public static let markMinimumFactor = LayoutTables.shared.markMinimumFactor

    public static func minimumFactor(for archetype: BubbleArchetype) -> Double {
        Core.number("layout.minimumFactor", ["archetype": archetype])
    }

    /// The size the bubble really draws at, so the settings slider can show the truth
    /// instead of a number the archetype's floor then overrides.
    public static func effectiveFactor(_ factor: Double, archetype: BubbleArchetype) -> Double {
        Core.number("layout.effectiveFactor", ["factor": factor, "archetype": archetype])
    }

    /// The settings slider moves in five-percent steps, counted from its lower bound.
    public static let sizeSliderStep = LayoutTables.shared.sizeSliderStep

    /// The slider's range with its lower bound rounded up onto the step grid. A stored value below the
    /// bound still draws at its own size; the slider only shows it at the bound.
    public static func sizeSliderRange(for archetype: BubbleArchetype) -> ClosedRange<Double> {
        guard let range = Core.plain("layout.sliderRange", ["archetype": archetype]).ifAny?.fields else { return 0 ... 1 }
        let lower = range["lower"].number
        return lower ... max(lower, range["upper"].number)
    }

    /// A slider value as a whole percentage, so the file keeps 1.0 and not 1.0000000000000002.
    public static func snappedSizeFactor(_ factor: Double) -> Double {
        Core.number("layout.snappedFactor", ["factor": factor])
    }

    /// The size to store for a value the slider reports, or nil to store nothing.
    public static func sizeFactor(fromSlider value: Double, stored: Double, archetype: BubbleArchetype) -> Double? {
        Core.plain("layout.factorFromSlider", ["value": value, "stored": stored, "archetype": archetype]).ifAny?.number
    }

    public let sizeFactor: Double
    public let inset: Double
    public let tileSide: Double
    public let tileRadius: Double
    public let bubbleRadius: Double
    public let gap: Double
    public let trailingPadding: Double
    public let titleSize: Double
    public let detailSize: Double
    public let titleLineHeight: Double
    public let detailLineHeight: Double
    public let textMinWidth: Double
    public let textMaxWidth: Double
    public let maxBubbleWidth: Double
    public let shadowMargin: Double
    /// Height of the bubble before any content grows it; caps the corner radius.
    public let baseHeight: Double

    /// What the lengths depend on.
    private struct Question: Encodable, Equatable {
        struct Look: Encodable, Equatable {
            let archetype: BubbleArchetype
            let hasMonospacedDetail: Bool
            let inset: Exact
            let cornerRadius: Exact
            let tileCornerRadius: Exact?
        }
        let sizeFactor: Exact
        let textScale: Exact
        let look: Look
    }

    private static let answers = LastAnswers<Question, CoreNumbers>()

    public init(sizeFactor requested: Double, textScale: Double, theme: IndicatorTheme) {
        let question = Question(
            sizeFactor: Exact(requested),
            textScale: Exact(IndicatorTypography.clampedTextScale(textScale)),
            look: .init(
                archetype: theme.archetype,
                hasMonospacedDetail: theme.typography.utilityDesign == .monospaced,
                inset: Exact(theme.inset),
                cornerRadius: Exact(theme.cornerRadius),
                tileCornerRadius: theme.tileCornerRadius.map(Exact.init)
            )
        )
        let lengths = Self.answers.answer(to: question) {
            Core.ask("layout.metrics", [
                "sizeFactor": question.sizeFactor, "textScale": question.textScale, "look": question.look,
            ], otherwise: [:])
        }
        sizeFactor = lengths["sizeFactor"]
        inset = lengths["inset"]
        tileSide = lengths["tileSide"]
        tileRadius = lengths["tileRadius"]
        bubbleRadius = lengths["bubbleRadius"]
        gap = lengths["gap"]
        trailingPadding = lengths["trailingPadding"]
        titleSize = lengths["titleSize"]
        detailSize = lengths["detailSize"]
        titleLineHeight = lengths["titleLineHeight"]
        detailLineHeight = lengths["detailLineHeight"]
        textMinWidth = lengths["textMinWidth"]
        textMaxWidth = lengths["textMaxWidth"]
        maxBubbleWidth = lengths["maxBubbleWidth"]
        shadowMargin = lengths["shadowMargin"]
        baseHeight = lengths["baseHeight"]
    }
}

/// What the lengths of a cell depend on: how many characters the glyph has and whether a mark stands beside it.
private struct CellSymbol: Encodable, Equatable {
    let glyph: String
    let hasMark: Bool

    init(_ symbol: SlotSymbol) {
        glyph = symbol.glyph
        hasMark = symbol.mark != nil
    }
}

/// Every length of the caret badge, in points, already multiplied by the Size and Scale settings: the
/// switcher's row reduced to glyph-sized cells.
public struct BadgeMetrics: Equatable, Sendable {
    public enum Base {
        private static let table = LayoutTables.shared.badge
        public static let cellHeight = table["cellHeight"]
        public static let padding = table["padding"]
        public static let spacing = table["spacing"]
        public static let glyphSize = table["glyphSize"]
        public static let doubleGlyphSize = table["doubleGlyphSize"]
        public static let cellHorizontalPadding = table["cellHorizontalPadding"]
        public static let cellVerticalPadding = table["cellVerticalPadding"]
        public static let glyphLineFactor = table["glyphLineFactor"]
        /// Widths, in multiples of `glyphSize`.
        public static let singleGlyphUnits = table["singleGlyphUnits"]
        public static let doubleGlyphUnits = table["doubleGlyphUnits"]
        /// Must equal the view's `BubbleLayout.inlineMarkRatio`: the mark is drawn at
        /// this fraction of its glyph's size, and the cell has to budget for it.
        public static let markRatio = table["markRatio"]
        public static let minimumGlyphSize = table["minimumGlyphSize"]
        public static let minimumDoubleGlyphSize = table["minimumDoubleGlyphSize"]
        public static let dotSize = table["dotSize"]
        public static let dotGap = table["dotGap"]
        public static let activeDotWidth = table["activeDotWidth"]
        public static let dotsTopGap = table["dotsTopGap"]
    }

    /// Translucency is the badge's material, not a fallback for one colour style, so
    /// these apply unconditionally rather than only to a neutral thumb.
    public enum Ink {
        private static let table = LayoutTables.shared.badgeInk
        public static let restingOpacity = table["restingOpacity"]
        /// Under Increase Contrast the resting slot stops being half-glimpsed.
        public static let increasedContrastRestingOpacity = table["increasedContrastRestingOpacity"]
        public static let thumbOpacity = (dark: table["thumbOpacityDark"], light: table["thumbOpacityLight"])
        /// Specular light along the thumb's edge, softer than the switcher's 0.35.
        public static let thumbHairlineOpacity = table["thumbHairlineOpacity"]
        public static let restingDotOpacity = table["restingDotOpacity"]
        public static let activeDotOpacity = table["activeDotOpacity"]
    }

    public let factor: Double
    public let glyphSize: Double
    public let doubleGlyphSize: Double
    public let cellWidth: Double
    public let cellHeight: Double
    public let spacing: Double
    public let padding: Double
    public let thumbRadius: Double
    public let arrangement: SwitcherArrangement
    /// From one cell to the next.
    public let step: Double
    public let windowWidth: Double
    public let bubbleWidth: Double
    public let bubbleHeight: Double

    private struct Question: Equatable {
        let sizeFactor: Exact
        let titleSize: Exact
        let maxBubbleWidth: Exact
        let symbols: [CellSymbol]
        let activeIndex: Int
        let previousIndex: Int?
    }

    private struct Answer: Decodable {
        let lengths: CoreNumbers
        let arrangement: SwitcherArrangement
    }

    private static let answers = LastAnswers<Question, Answer>()

    public init(model: BubbleRenderModel) {
        let question = Question(
            sizeFactor: Exact(model.metrics.sizeFactor),
            titleSize: Exact(model.metrics.titleSize),
            maxBubbleWidth: Exact(model.metrics.maxBubbleWidth),
            symbols: model.cells.map { CellSymbol($0.symbol) },
            activeIndex: model.activeIndex,
            previousIndex: model.previousIndex
        )
        let answer = Self.answers.answer(to: question) {
            Core.ask("layout.badge", [
                "sizeFactor": question.sizeFactor, "titleSize": question.titleSize, "maxBubbleWidth": question.maxBubbleWidth,
                "symbols": question.symbols, "activeIndex": question.activeIndex, "previousIndex": question.previousIndex,
            ], otherwise: Answer(lengths: [:], arrangement: .nothing))
        }
        factor = answer.lengths["factor"]
        glyphSize = answer.lengths["glyphSize"]
        doubleGlyphSize = answer.lengths["doubleGlyphSize"]
        cellWidth = answer.lengths["cellWidth"]
        cellHeight = answer.lengths["cellHeight"]
        spacing = answer.lengths["spacing"]
        padding = answer.lengths["padding"]
        thumbRadius = answer.lengths["thumbRadius"]
        arrangement = answer.arrangement
        step = answer.lengths["step"]
        windowWidth = answer.lengths["windowWidth"]
        bubbleWidth = answer.lengths["bubbleWidth"]
        bubbleHeight = answer.lengths["bubbleHeight"]
    }

    public static func glyphSize(textFactor: Double, isDouble: Bool) -> Double {
        Core.number("layout.badgeGlyphSize", ["textFactor": textFactor, "isDouble": isDouble])
    }

    /// The cell never shrinks past the glyph it carries, so a larger Text setting
    /// grows the badge instead of clipping inside a fixed height.
    public static func cellHeight(factor: Double, textFactor: Double) -> Double {
        Core.number("layout.badgeCellHeight", ["factor": factor, "textFactor": textFactor])
    }

    /// `BubbleMetrics.baseHeight` for the badge; the measured bubble is the same height.
    public static func bubbleHeight(factor: Double, textFactor: Double) -> Double {
        Core.number("layout.badgeBubbleHeight", ["factor": factor, "textFactor": textFactor])
    }

    /// Cells share one width, so the widest content decides it, its mark included.
    public static func glyphUnits(for cells: [BubbleRenderModel.Cell]) -> Double {
        Core.ask("layout.badgeGlyphUnits", ["symbols": cells.map { CellSymbol($0.symbol) }], otherwise: 0)
    }
}

/// Every length of the caret mark, in points, already multiplied by the Size setting: one symbol inside
/// one surface, the way the system's own caret badge does it.
public struct MarkMetrics: Equatable, Sendable {
    public enum Base {
        private static let table = LayoutTables.shared.mark
        public static let glyphSize = table["glyphSize"]
        public static let lineBox = table["lineBox"]
        public static let verticalPadding = table["verticalPadding"]
        public static let horizontalPadding = table["horizontalPadding"]
        public static let minimumWidth = table["minimumWidth"]
        /// The disambiguating mark, in multiples of the glyph size.
        public static let markRatio = table["markRatio"]
        public static let markGap = table["markGap"]
        /// Widths, in multiples of the glyph size.
        public static let singleGlyphUnits = table["singleGlyphUnits"]
        public static let doubleGlyphUnits = table["doubleGlyphUnits"]
        public static let minimumGlyphSize = table["minimumGlyphSize"]
    }

    public let factor: Double
    public let glyphSize: Double
    public let markSize: Double
    public let bubbleWidth: Double
    public let bubbleHeight: Double

    private struct Question: Equatable {
        let sizeFactor: Exact
        let titleSize: Exact
        let symbol: CellSymbol
    }

    private static let answers = LastAnswers<Question, CoreNumbers>()

    public init(model: BubbleRenderModel) {
        let question = Question(
            sizeFactor: Exact(model.metrics.sizeFactor),
            titleSize: Exact(model.metrics.titleSize),
            symbol: CellSymbol(model.symbol)
        )
        let lengths = Self.answers.answer(to: question) {
            Core.ask("layout.mark", [
                "sizeFactor": question.sizeFactor, "titleSize": question.titleSize, "symbol": question.symbol,
            ], otherwise: [:])
        }
        factor = lengths["factor"]
        glyphSize = lengths["glyphSize"]
        markSize = lengths["markSize"]
        bubbleWidth = lengths["bubbleWidth"]
        bubbleHeight = lengths["bubbleHeight"]
    }

    public static func glyphSize(textFactor: Double) -> Double {
        Core.number("layout.markGlyphSize", ["textFactor": textFactor])
    }

    /// `BubbleMetrics.baseHeight` for the badge, and the height the panel measures.
    public static func bubbleHeight(factor: Double, textFactor: Double) -> Double {
        Core.number("layout.markBubbleHeight", ["factor": factor, "textFactor": textFactor])
    }

    /// What the capsule has to hold, in multiples of the glyph size.
    public static func contentUnits(for symbol: SlotSymbol) -> Double {
        Core.ask("layout.markContentUnits", ["symbol": CellSymbol(symbol)], otherwise: 0)
    }
}

public enum SwitcherVariant: String, Decodable, Sendable {
    /// Every slot is visible and the thumb travels between cells.
    case row
    /// Three cells are visible, the thumb stays centred and the strip travels.
    case carousel
}

/// Positions are fractions of the strip width, leading to trailing. The view
/// mirrors them when the app's layout direction is right-to-left.
public struct SwitcherArrangement: Decodable, Equatable, Sendable {
    public struct Item: Decodable, Equatable, Sendable {
        public let slotIndex: Int
        public let x: Double
        public let y: Double
        public let isActive: Bool
    }

    public let variant: SwitcherVariant
    public let columns: Int
    public let items: [Item]
    /// Nil when there is no previous slot: the thumb fades in on the target.
    public let thumbStartX: Double?
    public let thumbEndX: Double
    /// Carousel only: signed cells the strip slides, the short way round.
    public let stripTravelCells: Int
    /// Carousel only: the jump is longer than the strip can show, so contents crossfade.
    public let crossfadesContent: Bool

    static let nothing = SwitcherArrangement(
        variant: .row, columns: 0, items: [], thumbStartX: nil, thumbEndX: 0, stripTravelCells: 0, crossfadesContent: false
    )
}

public enum SwitcherLayout {
    private struct Question: Equatable {
        let slotCount: Int
        let activeIndex: Int
        let previousIndex: Int?
        let row: CoreNumbers
    }

    private static let answers = LastAnswers<Question, SwitcherArrangement>()

    public static func arrangement(
        slotCount: Int,
        activeIndex: Int,
        previousIndex: Int?,
        maxWidth: Double,
        cellWidth: Double,
        spacing: Double,
        padding: Double
    ) -> SwitcherArrangement {
        let question = Question(
            slotCount: slotCount, activeIndex: activeIndex, previousIndex: previousIndex,
            row: ["maxWidth": maxWidth, "cellWidth": cellWidth, "spacing": spacing, "padding": padding]
        )
        return answers.answer(to: question) {
            Core.ask("layout.arrangement", [
                "slotCount": slotCount, "activeIndex": activeIndex, "previousIndex": previousIndex, "row": question.row,
            ], otherwise: .nothing)
        }
    }
}
