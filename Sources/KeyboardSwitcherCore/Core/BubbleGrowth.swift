import CmdimeCore
import Foundation

/// Which layout an adaptive theme (`IndicatorTheme.isAdaptive`) draws: the Mark for a single switch, the
/// Badge row while switching goes on and for Peek. Every other theme keeps its own archetype.
public enum AdaptiveBubbleLayout {
    public enum Occasion: Equatable, Sendable {
        /// A switch, with whether a bubble was still on screen when it arrived.
        case switched(whileVisible: Bool)
        case peek

        fileprivate enum Name: String, PlainValue {
            case switched, switchedWhileVisible, peek
        }

        fileprivate var name: Name {
            switch self {
            case .switched(whileVisible: false): .switched
            case .switched(whileVisible: true): .switchedWhileVisible
            case .peek: .peek
            }
        }
    }

    /// Whether the theme the config selects (after the same fallback the resolver applies)
    /// is adaptive, so the panel can keep room for the row before the row is drawn.
    public static func isAdaptive(themeID: String?, in themes: [IndicatorTheme]) -> Bool {
        let theme = IndicatorBubbleResolver.resolvedTheme(id: themeID, in: themes).theme
        return Core.plain("layout.isAdaptive", [
            "archetype": theme.archetype, "expandsWhileSwitching": theme.expandsWhileSwitching,
        ]).isTrue(otherwise: false)
    }

    public static func archetype(for theme: IndicatorTheme, occasion: Occasion) -> BubbleArchetype {
        Core.plain("layout.archetype", [
            "archetype": theme.archetype, "expandsWhileSwitching": theme.expandsWhileSwitching, "occasion": occasion.name,
        ]).word(otherwise: theme.archetype)
    }
}

/// The adaptive bubble's growth from the Mark into the Badge row, as functions of the time since it
/// started. The panel is sized for the row from the first frame, so only the pill inside it moves.
public enum AdaptiveExpansion {
    /// Critically damped, with the same response as the Badge thumb's spring.
    public static let springResponse = LayoutTables.shared.springResponse
    /// The spring is treated as settled once less than this fraction of the growth is left.
    public static let settleThreshold = LayoutTables.shared.settleThreshold
    /// Between one glyph and the next one further from the Mark.
    public static let staggerDelay = LayoutTables.shared.staggerDelay
    /// Each glyph fades and grows in over this long, with a strong ease-out.
    public static let revealDuration = LayoutTables.shared.revealDuration
    /// Never from nothing: an arriving glyph starts at this scale.
    public static let revealStartScale = LayoutTables.shared.revealStartScale

    public struct Size: Equatable, Sendable {
        public var width: Double
        public var height: Double

        public init(width: Double, height: Double) {
            self.width = width
            self.height = height
        }

        fileprivate init(_ fields: PlainAnswer.Fields) {
            self.init(width: fields["width"].number, height: fields["height"].number)
        }

        fileprivate func isExactly(_ other: Size) -> Bool {
            Exact(width) == Exact(other.width) && Exact(height) == Exact(other.height)
        }

        fileprivate var numbers: CoreNumbers {
            ["width": width, "height": height]
        }
    }

    /// What the core says about one moment of the growth. A frame asks for it in a dozen places, `isFinished`
    /// first, so all of it is fetched then and kept until the next frame.
    private struct Moment: Sendable {
        struct Arrival {
            let reveal: Exact
            let scale: Double
        }

        let time: Exact
        let maxDistance: Int
        let isFinished: Bool
        let progress: Double
        /// By the distance from the Mark's glyph.
        let arrivals: [Arrival]

        init(time: Double, maxDistance: Int) {
            let moment = Core.plain("layout.growthMoment", ["time": time, "maxDistance": maxDistance]).fields
            self.time = Exact(time)
            self.maxDistance = maxDistance
            isFinished = moment["isFinished"].isTrue(otherwise: true)
            progress = moment["progress"].number
            arrivals = (0..<max(maxDistance + 1, 0)).map { distance in
                Arrival(reveal: Exact(moment["reveal\(distance)"].number), scale: moment["scale\(distance)"].number)
            }
        }
    }

    private final class Last<Value>: @unchecked Sendable {
        private let lock = NSLock()
        private var last: Value?

        var value: Value? {
            get { lock.withLock { last } }
            set { lock.withLock { last = newValue } }
        }
    }

    private static let lastMoment = Last<Moment>()

    private static func moment(at time: Double) -> Moment? {
        lastMoment.value.flatMap { $0.time == Exact(time) ? $0 : nil }
    }

    /// Spring progress from 0 to 1, `time` seconds after the growth began.
    public static func progress(at time: Double, response: Double = springResponse) -> Double {
        if response == springResponse, let moment = moment(at: time) { return moment.progress }
        return Core.number("layout.growthProgress", ["time": time, "response": response])
    }

    /// When the spring counts as settled, from the same closed form.
    public static func settleTime(response: Double = springResponse) -> Double {
        Core.number("layout.settleTime", ["response": response])
    }

    /// How far the glyph `distance` cells from the Mark's has arrived, 0 to 1. The Mark's
    /// own glyph (distance 0) is already there: it is the one the user was looking at.
    public static func reveal(at time: Double, distance: Int) -> Double {
        if let arrivals = moment(at: time)?.arrivals, arrivals.indices.contains(distance) {
            return arrivals[distance].reveal.value
        }
        return Core.number("layout.reveal", ["time": time, "distance": distance])
    }

    /// The scale that goes with a reveal value.
    public static func revealScale(_ reveal: Double) -> Double {
        lastMoment.value?.arrivals.first { $0.reveal == Exact(reveal) }?.scale
            ?? Core.number("layout.revealScale", ["reveal": reveal])
    }

    /// Done when the spring has settled and the furthest glyph has arrived.
    public static func isFinished(at time: Double, maxDistance: Int) -> Bool {
        if let moment = moment(at: time), moment.maxDistance == maxDistance { return moment.isFinished }
        let moment = Moment(time: time, maxDistance: maxDistance)
        lastMoment.value = moment
        return moment.isFinished
    }

    private struct Sizes: Equatable {
        let compact: Size
        let expanded: Size
    }

    private static let reservedSizes = LastAnswers<Sizes, Size>()

    /// The area the panel keeps for the bubble: room for either layout, so growing never
    /// resizes or moves the panel.
    public static func reservedSize(compact: Size, expanded: Size) -> Size {
        reservedSizes.answer(to: Sizes(compact: compact, expanded: expanded)) {
            Size(Core.plain("layout.reservedSize", ["compact": compact.numbers, "expanded": expanded.numbers]).fields)
        }
    }

    /// A pill the core gave, with where its corner stands for either anchor: a frame asks for the corner right
    /// after the size.
    private struct Pill {
        let sizes: Sizes
        let size: Size
        let x: Double
        let y: [BubblePlacement.Anchor: Double]
    }

    private static let lastPill = Last<Pill>()

    /// The pill at `progress`, between the Mark's size and the row's.
    public static func pillSize(compact: Size, expanded: Size, progress: Double) -> Size {
        let fields = Core.plain("layout.pill", [
            "compact": compact.numbers, "expanded": expanded.numbers, "progress": progress,
        ]).fields
        let size = Size(fields)
        lastPill.value = Pill(
            sizes: Sizes(compact: compact, expanded: expanded), size: size, x: fields["x"].number,
            y: [.bottomLeading: fields["bottomLeading"].number, .topLeading: fields["topLeading"].number]
        )
        return size
    }

    /// The pill's bottom-left corner inside the reserved area, y growing upward. It keeps
    /// the leading edge and the edge nearest the caret: above the caret that is the bottom.
    public static func pillOrigin(pill: Size, reserved: Size, anchor: BubblePlacement.Anchor) -> (x: Double, y: Double) {
        if let last = lastPill.value, last.size.isExactly(pill), let y = last.y[anchor],
           reservedSize(compact: last.sizes.compact, expanded: last.sizes.expanded).isExactly(reserved) {
            return (last.x, y)
        }
        let origin = Core.plain("layout.pillOrigin", [
            "pill": pill.numbers, "reserved": reserved.numbers, "anchor": anchor,
        ]).fields
        return (origin["x"].number, origin["y"].number)
    }

    /// How far the row is shifted so the Mark's glyph starts where the Mark drew it and
    /// slides into its own cell as the pill grows. `markGlyphCenter` and `cellCenter` are
    /// both measured from the pill's leading edge.
    public static func rowOffset(progress: Double, markGlyphCenter: Double, cellCenter: Double) -> Double {
        Core.number("layout.rowOffset", [
            "progress": progress, "markGlyphCenter": markGlyphCenter, "cellCenter": cellCenter,
        ])
    }

    private struct Cell: Equatable {
        let metrics: BadgeMetrics
        let slotIndex: Int
    }

    private static let cellCenters = LastAnswers<Cell, Double?>()

    /// The centre of `slotIndex`'s cell in a Badge row laid out in a plain row, from the
    /// pill's leading edge; nil for a carousel, whose window scrolls rather than grows.
    public static func badgeCellCenter(_ metrics: BadgeMetrics, slotIndex: Int) -> Double? {
        cellCenters.answer(to: Cell(metrics: metrics, slotIndex: slotIndex)) {
            let cells: CoreNumbers = ["padding": metrics.padding, "step": metrics.step, "cellWidth": metrics.cellWidth]
            return Core.plain("layout.cellCenter", [
                "variant": metrics.arrangement.variant, "slots": metrics.arrangement.items.map(\.slotIndex),
                "cells": cells, "slot": slotIndex,
            ]).ifAny?.number
        }
    }
}
