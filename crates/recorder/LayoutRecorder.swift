// 气泡布局: the bubble's lengths, cells, growth and place and the caret it stands by, recorded from
// AdaptiveBubbleLayout, AdaptiveExpansion, BadgeMetrics, BubbleMetrics, BubblePlacement, CaretNeighbor, MarkMetrics
// and SwitcherLayout.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

final class RecordLayout: XCTestCase {
    private static let seed: UInt64 = 0x4C41_594F_5554_5245
    private lazy var metricsSource = SourceFile("Sources/KeyboardSwitcherCore/Indicator/BubbleMetrics.swift")

    func testRecord() throws {
        try requireRecording()
        let recording = Recording(className: "气泡布局", file: "layout.jsonl", prefix: "layout",
                                  recorder: "crates/recorder/LayoutRecorder.swift", seed: Self.seed)
        var random = Random(seed: Self.seed)
        recordTables(recording)
        recordManualSizes(recording)
        recordManualRows(recording)
        recordManualGrowth(recording)
        recordManualPlaces(recording)
        recordManualCarets(recording)
        for _ in 0..<400 { recordRandomSize(recording, &random) }
        for _ in 0..<400 { recordRandomRow(recording, &random) }
        for _ in 0..<500 { recordRandomGrowth(recording, &random) }
        for _ in 0..<400 { recordRandomPlace(recording, &random) }
        for _ in 0..<400 { recordRandomCaret(recording, &random) }
        precondition(recording.count(of: "constant") == recording.constantRows)
        precondition(recording.count(of: "constant") == BubbleArchetype.allCases.count * 2)
        precondition(recording.count(of: "random") >= 500)
        recording.save()
    }

    // MARK: Values as the core writes them

    /// JSON has no word for the numbers that are not finite.
    private func num(_ value: Double) -> J {
        value.isFinite ? .double(value) : .string(value.isNaN ? "nan" : value > 0 ? "inf" : "-inf")
    }

    private func num(_ value: Double?) -> J {
        value.map { num($0) } ?? .null
    }

    private func numbers(_ values: [String: Double]) -> J {
        .object(values.mapValues { num($0) })
    }

    private func json(_ arrangement: SwitcherArrangement) -> J {
        obj([
            "variant": .string(arrangement.variant.rawValue),
            "columns": .int(arrangement.columns),
            "items": .array(arrangement.items.map { item in
                obj(["slotIndex": .int(item.slotIndex), "x": num(item.x), "y": num(item.y), "isActive": .bool(item.isActive)])
            }),
            "thumbStartX": num(arrangement.thumbStartX),
            "thumbEndX": num(arrangement.thumbEndX),
            "stripTravelCells": .int(arrangement.stripTravelCells),
            "crossfadesContent": .bool(arrangement.crossfadesContent),
        ])
    }

    private func json(_ symbol: SlotSymbol) -> J {
        obj(["glyph": .string(symbol.glyph), "hasMark": .bool(symbol.mark != nil)])
    }

    private func json(_ size: AdaptiveExpansion.Size) -> J {
        numbers(["width": size.width, "height": size.height])
    }

    private func json(_ rect: BubblePlacement.Rect) -> J {
        numbers(["x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height])
    }

    private func json(_ rect: CaretNeighbor.Rect?) -> J {
        rect.map { numbers(["x": $0.x, "y": $0.y, "width": $0.width, "height": $0.height]) } ?? .null
    }

    private func name(_ anchor: BubblePlacement.Anchor) -> J {
        anchor == .bottomLeading ? "bottomLeading" : "topLeading"
    }

    private func name(_ side: CaretNeighbor.Side) -> J {
        side == .before ? "before" : "after"
    }

    private func name(_ archetype: BubbleArchetype) -> J {
        .string(archetype.rawValue)
    }

    // MARK: Tables

    private func recordTables(_ recording: Recording) {
        /// The line of a function's switch that names this case.
        func place(_ archetype: BubbleArchetype, after declaration: String) -> String {
            "\(metricsSource.path):\(metricsSource.line(of: ".\(archetype.rawValue)", from: metricsSource.line(of: declaration)))"
        }
        for archetype in BubbleArchetype.allCases {
            let displays = place(archetype, after: "func supported(")
            recording.constant("layout.displays", obj(["archetype": name(archetype)]),
                               ok(list(IndicatorDisplayComposition.supported(archetype).map(\.rawValue))),
                               table: "气泡显示项", place: displays, line: metricsSource.text(at: displays))
            let floor = place(archetype, after: "func minimumFactor(")
            recording.constant("layout.minimumFactor", obj(["archetype": name(archetype)]),
                               ok(num(BubbleMetrics.minimumFactor(for: archetype))),
                               table: "气泡最小倍数", place: floor, line: metricsSource.text(at: floor))
        }
        typealias Badge = BadgeMetrics.Base
        typealias Ink = BadgeMetrics.Ink
        typealias Mark = MarkMetrics.Base
        typealias Growth = AdaptiveExpansion
        recording.add("manual", "layout.tables", obj([:]), ok(obj([
            "badge": numbers([
                "cellHeight": Badge.cellHeight, "padding": Badge.padding, "spacing": Badge.spacing, "glyphSize": Badge.glyphSize,
                "doubleGlyphSize": Badge.doubleGlyphSize, "cellHorizontalPadding": Badge.cellHorizontalPadding,
                "cellVerticalPadding": Badge.cellVerticalPadding, "glyphLineFactor": Badge.glyphLineFactor,
                "singleGlyphUnits": Badge.singleGlyphUnits, "doubleGlyphUnits": Badge.doubleGlyphUnits, "markRatio": Badge.markRatio,
                "minimumGlyphSize": Badge.minimumGlyphSize, "minimumDoubleGlyphSize": Badge.minimumDoubleGlyphSize,
                "dotSize": Badge.dotSize, "dotGap": Badge.dotGap, "activeDotWidth": Badge.activeDotWidth, "dotsTopGap": Badge.dotsTopGap,
            ]),
            "badgeInk": numbers([
                "restingOpacity": Ink.restingOpacity, "increasedContrastRestingOpacity": Ink.increasedContrastRestingOpacity,
                "thumbOpacityDark": Ink.thumbOpacity.dark, "thumbOpacityLight": Ink.thumbOpacity.light,
                "thumbHairlineOpacity": Ink.thumbHairlineOpacity, "restingDotOpacity": Ink.restingDotOpacity,
                "activeDotOpacity": Ink.activeDotOpacity,
            ]),
            "mark": numbers([
                "glyphSize": Mark.glyphSize, "lineBox": Mark.lineBox, "verticalPadding": Mark.verticalPadding,
                "horizontalPadding": Mark.horizontalPadding, "minimumWidth": Mark.minimumWidth, "markRatio": Mark.markRatio,
                "markGap": Mark.markGap, "singleGlyphUnits": Mark.singleGlyphUnits, "doubleGlyphUnits": Mark.doubleGlyphUnits,
                "minimumGlyphSize": Mark.minimumGlyphSize,
            ]),
            "switcherMinimumFactor": num(BubbleMetrics.switcherMinimumFactor),
            "badgeMinimumFactor": num(BubbleMetrics.badgeMinimumFactor),
            "markMinimumFactor": num(BubbleMetrics.markMinimumFactor),
            "sizeSliderStep": num(BubbleMetrics.sizeSliderStep),
            "springResponse": num(Growth.springResponse),
            "settleThreshold": num(Growth.settleThreshold),
            "staggerDelay": num(Growth.staggerDelay),
            "revealDuration": num(Growth.revealDuration),
            "revealStartScale": num(Growth.revealStartScale),
            "caretOffsetX": num(BubblePlacement.caretOffsetX),
            "caretOffsetY": num(BubblePlacement.caretOffsetY),
            "screenMargin": num(BubblePlacement.screenMargin),
            "maximumFieldHeight": num(CaretNeighbor.maxFieldHeight),
            "maximumLineHeight": num(CaretNeighbor.maxLineBoxHeight),
            "blankCheckMaximumLength": .int(CaretNeighbor.blankCheckMaxLength),
        ])))
    }

    // MARK: Themes and sizes

    private static let displays: [SwitchIndicatorContentStyle] = [.iconAndText, .iconOnly, .textOnly]
    private static let occasions: [(AdaptiveBubbleLayout.Occasion, J)] = [
        (.switched(whileVisible: false), "switched"), (.switched(whileVisible: true), "switchedWhileVisible"), (.peek, "peek"),
    ]

    private func recordTheme(_ recording: Recording, _ kind: String, _ archetype: BubbleArchetype, expands: Bool) {
        let theme = IndicatorTheme(id: "made-up", name: "", archetype: archetype, expandsWhileSwitching: expands)
        let input: [String: J] = ["archetype": name(archetype), "expandsWhileSwitching": .bool(expands)]
        recording.add(kind, "layout.isAdaptive", .object(input), ok(.bool(AdaptiveBubbleLayout.isAdaptive(themeID: theme.id, in: [theme]))))
        for (occasion, word) in Self.occasions {
            recording.add(kind, "layout.archetype", .object(input.merging(["occasion": word]) { $1 }),
                          ok(name(AdaptiveBubbleLayout.archetype(for: theme, occasion: occasion))))
        }
    }

    private func recordFactor(_ recording: Recording, _ kind: String, _ value: Double, stored: Double, _ archetype: BubbleArchetype) {
        recording.add(kind, "layout.effectiveFactor", obj(["factor": num(value), "archetype": name(archetype)]),
                      ok(num(BubbleMetrics.effectiveFactor(value, archetype: archetype))))
        recording.add(kind, "layout.snappedFactor", obj(["factor": num(value)]), ok(num(BubbleMetrics.snappedSizeFactor(value))))
        recording.add(kind, "layout.factorFromSlider", obj(["value": num(value), "stored": num(stored), "archetype": name(archetype)]),
                      ok(num(BubbleMetrics.sizeFactor(fromSlider: value, stored: stored, archetype: archetype))))
    }

    /// Records the lengths of a bubble and gives them back.
    @discardableResult
    private func recordMetrics(_ recording: Recording, _ kind: String, size: Double, text: Double, _ theme: IndicatorTheme) -> BubbleMetrics {
        let metrics = BubbleMetrics(sizeFactor: size, textScale: text, theme: theme)
        let look = obj([
            "archetype": name(theme.archetype), "hasMonospacedDetail": .bool(theme.typography.utilityDesign == .monospaced),
            "inset": num(theme.inset), "cornerRadius": num(theme.cornerRadius), "tileCornerRadius": num(theme.tileCornerRadius),
        ])
        let input = obj(["sizeFactor": num(size), "textScale": num(IndicatorTypography.clampedTextScale(text)), "look": look])
        recording.add(kind, "layout.metrics", input, ok(numbers([
            "sizeFactor": metrics.sizeFactor, "inset": metrics.inset, "tileSide": metrics.tileSide, "tileRadius": metrics.tileRadius,
            "bubbleRadius": metrics.bubbleRadius, "gap": metrics.gap, "trailingPadding": metrics.trailingPadding,
            "titleSize": metrics.titleSize, "detailSize": metrics.detailSize, "titleLineHeight": metrics.titleLineHeight,
            "detailLineHeight": metrics.detailLineHeight, "textMinWidth": metrics.textMinWidth, "textMaxWidth": metrics.textMaxWidth,
            "maxBubbleWidth": metrics.maxBubbleWidth, "shadowMargin": metrics.shadowMargin, "baseHeight": metrics.baseHeight,
        ])))
        return metrics
    }

    private func theme(_ archetype: BubbleArchetype, monospaced: Bool = false, radius: Double = 16, tileRadius: Double? = nil, inset: Double = 9) -> IndicatorTheme {
        var theme = IndicatorTheme(id: "made-up", name: "", archetype: archetype,
                                   typography: IndicatorTypography(utilityDesign: monospaced ? .monospaced : .default))
        // Set after the initializer, which keeps them in their ranges.
        (theme.cornerRadius, theme.tileCornerRadius, theme.inset) = (radius, tileRadius, inset)
        return theme
    }

    private func recordManualSizes(_ recording: Recording) {
        for archetype in BubbleArchetype.allCases {
            for expands in [true, false] { recordTheme(recording, "manual", archetype, expands: expands) }
            for stored in Self.displays {
                recording.add("manual", "layout.display", obj(["archetype": name(archetype), "stored": .string(stored.rawValue)]),
                              ok(.string(IndicatorDisplayComposition.effective(stored, for: archetype).rawValue)))
            }
            let range = BubbleMetrics.sizeSliderRange(for: archetype)
            recording.add("manual", "layout.sliderRange", obj(["archetype": name(archetype)]),
                          ok(numbers(["lower": range.lowerBound, "upper": range.upperBound])))
            for value in [0, 0.33, 0.35, 0.7, 0.75, 0.9, 0.95, 1, 1.0000000000000002, 1.6, 2, -1, .nan, .infinity, -.infinity] {
                recordFactor(recording, "manual", value, stored: 1, archetype)
                recordFactor(recording, "manual", range.lowerBound, stored: value, archetype)
            }
            for size in [0.33, 0.7, 0.9, 1, 1.22, 1.6, .nan] {
                recordMetrics(recording, "manual", size: size, text: 1, theme(archetype))
                recordMetrics(recording, "manual", size: size, text: 1.3, theme(archetype, monospaced: true, radius: 28, tileRadius: 20, inset: 4))
            }
            for radius in [0, 3, 12, .infinity, .nan] {
                recordMetrics(recording, "manual", size: 1, text: 1, theme(archetype, radius: radius))
                recordMetrics(recording, "manual", size: 1, text: 1, theme(archetype, tileRadius: radius, inset: 16))
            }
            recordMetrics(recording, "manual", size: 1, text: .nan, theme(archetype, inset: .nan))
        }
    }

    private func randomFactor(_ random: inout Random) -> Double {
        Double(random.within(20...180)) / 100 + (random.chance(30) ? Double(random.within(-9...9)) / 7000 : 0)
    }

    private func recordRandomSize(_ recording: Recording, _ random: inout Random) {
        let archetype = random.pick(BubbleArchetype.allCases)
        if random.chance(40) {
            return recordFactor(recording, "random", randomFactor(&random), stored: randomFactor(&random), archetype)
        }
        recordMetrics(recording, "random", size: randomFactor(&random), text: randomFactor(&random), theme(
            archetype, monospaced: random.chance(30), radius: Double(random.within(0...280)) / 10,
            tileRadius: random.chance(50) ? nil : Double(random.within(0...200)) / 10, inset: Double(random.within(40...160)) / 10
        ))
    }

    // MARK: Badge, Mark and the switcher's strip

    private static let symbols = [
        SlotSymbol(glyph: "A"), SlotSymbol(glyph: "中"), SlotSymbol(glyph: "あ", mark: "1"), SlotSymbol(glyph: "EN"),
        SlotSymbol(glyph: "EN", mark: "2"), SlotSymbol(glyph: "拼音"), SlotSymbol(glyph: "e\u{301}"), SlotSymbol(glyph: "👨\u{200D}👩\u{200D}👧"),
        SlotSymbol(glyph: "🇯🇵"), SlotSymbol(glyph: ""), SlotSymbol(glyph: "한", mark: ""), SlotSymbol(glyph: "\r\n"), SlotSymbol(glyph: "क्षि"),
    ]

    private func model(_ metrics: BubbleMetrics, _ symbols: [SlotSymbol], active: Int, previous: Int?) -> BubbleRenderModel {
        BubbleRenderModel(
            themeID: "", fellBackFromThemeID: nil, archetype: .badge, display: .iconOnly, substrate: .none,
            symbol: symbols.first ?? Self.symbols[0], title: "", detail: "", isRightToLeft: false, tileFillHex: nil, glyphHex: "",
            titleHex: "", detailHex: "", detailOpacity: 1, barHex: nil, strokeOpacity: 0, highlightStrength: 0, shadowStrength: 0,
            typography: IndicatorTypography(), metrics: metrics,
            cells: symbols.map { BubbleRenderModel.Cell(symbol: $0, name: "", fillHex: "", glyphHex: "") },
            activeIndex: active, previousIndex: previous
        )
    }

    private func recordStrips(_ recording: Recording, _ kind: String, _ metrics: BubbleMetrics, _ symbols: [SlotSymbol], active: Int, previous: Int?) {
        let model = model(metrics, symbols, active: active, previous: previous)
        let badge = BadgeMetrics(model: model)
        recording.add(kind, "layout.badge", obj([
            "sizeFactor": num(metrics.sizeFactor), "titleSize": num(metrics.titleSize), "maxBubbleWidth": num(metrics.maxBubbleWidth),
            "symbols": .array(symbols.map { json($0) }), "activeIndex": .int(active), "previousIndex": previous.map(J.int) ?? .null,
        ]), ok(obj([
            "lengths": numbers([
                "factor": badge.factor, "glyphSize": badge.glyphSize, "doubleGlyphSize": badge.doubleGlyphSize,
                "cellWidth": badge.cellWidth, "cellHeight": badge.cellHeight, "spacing": badge.spacing, "padding": badge.padding,
                "thumbRadius": badge.thumbRadius, "step": badge.step, "windowWidth": badge.windowWidth,
                "bubbleWidth": badge.bubbleWidth, "bubbleHeight": badge.bubbleHeight,
            ]),
            "arrangement": json(badge.arrangement),
        ])))
        for slot in [active, previous ?? -1] {
            recording.add(kind, "layout.cellCenter", obj([
                "variant": .string(badge.arrangement.variant.rawValue), "slots": .array(badge.arrangement.items.map { .int($0.slotIndex) }),
                "cells": numbers(["padding": badge.padding, "step": badge.step, "cellWidth": badge.cellWidth]), "slot": .int(slot),
            ]), ok(num(AdaptiveExpansion.badgeCellCenter(badge, slotIndex: slot))))
        }
        recording.add(kind, "layout.badgeGlyphUnits", obj(["symbols": .array(symbols.map { json($0) })]),
                      ok(num(BadgeMetrics.glyphUnits(for: model.cells))))
        let mark = MarkMetrics(model: model)
        recording.add(kind, "layout.mark", obj([
            "sizeFactor": num(metrics.sizeFactor), "titleSize": num(metrics.titleSize), "symbol": json(model.symbol),
        ]), ok(numbers([
            "factor": mark.factor, "glyphSize": mark.glyphSize, "markSize": mark.markSize, "bubbleWidth": mark.bubbleWidth,
            "bubbleHeight": mark.bubbleHeight,
        ])))
        recording.add(kind, "layout.markContentUnits", obj(["symbol": json(model.symbol)]), ok(num(MarkMetrics.contentUnits(for: model.symbol))))
    }

    private func recordHeights(_ recording: Recording, _ kind: String, factor: Double, text: Double) {
        let both = numbers(["factor": factor, "textFactor": text])
        for isDouble in [true, false] {
            recording.add(kind, "layout.badgeGlyphSize", obj(["textFactor": num(text), "isDouble": .bool(isDouble)]),
                          ok(num(BadgeMetrics.glyphSize(textFactor: text, isDouble: isDouble))))
        }
        recording.add(kind, "layout.badgeCellHeight", both, ok(num(BadgeMetrics.cellHeight(factor: factor, textFactor: text))))
        recording.add(kind, "layout.badgeBubbleHeight", both, ok(num(BadgeMetrics.bubbleHeight(factor: factor, textFactor: text))))
        recording.add(kind, "layout.markGlyphSize", obj(["textFactor": num(text)]), ok(num(MarkMetrics.glyphSize(textFactor: text))))
        recording.add(kind, "layout.markBubbleHeight", both, ok(num(MarkMetrics.bubbleHeight(factor: factor, textFactor: text))))
    }

    private func recordArrangement(_ recording: Recording, _ kind: String, slots: Int, active: Int, previous: Int?,
                                   width: Double, cell: Double, spacing: Double, padding: Double) {
        let arrangement = SwitcherLayout.arrangement(slotCount: slots, activeIndex: active, previousIndex: previous,
                                                     maxWidth: width, cellWidth: cell, spacing: spacing, padding: padding)
        recording.add(kind, "layout.arrangement", obj([
            "slotCount": .int(slots), "activeIndex": .int(active), "previousIndex": previous.map(J.int) ?? .null,
            "row": numbers(["maxWidth": width, "cellWidth": cell, "spacing": spacing, "padding": padding]),
        ]), ok(json(arrangement)))
    }

    private func recordManualRows(_ recording: Recording) {
        for slots in 0...7 {
            for active in -1...slots {
                for previous in [nil, -1, 0, 1, slots - 1, slots].map({ $0 }) as [Int?] {
                    recordArrangement(recording, "manual", slots: slots, active: active, previous: previous, width: 200, cell: 60, spacing: 2, padding: 5)
                }
            }
        }
        for width in [0, 253.99, 254, 254.01, .infinity, .nan] {
            recordArrangement(recording, "manual", slots: 4, active: 1, previous: 0, width: width, cell: 59.5, spacing: 2, padding: 5)
        }
        let plain = BubbleMetrics(sizeFactor: 1, textScale: 1, theme: theme(.badge))
        for symbol in Self.symbols { recordStrips(recording, "manual", plain, [symbol], active: 0, previous: nil) }
        recordStrips(recording, "manual", plain, [], active: 0, previous: nil)
        for size in [0.33, 0.7, 1, 1.6] {
            for text in [0.8, 1, 1.4] {
                let metrics = BubbleMetrics(sizeFactor: size, textScale: text, theme: theme(.badge))
                recordStrips(recording, "manual", metrics, Self.symbols, active: 3, previous: 0)
                recordStrips(recording, "manual", metrics, Array(Self.symbols.prefix(3)), active: 2, previous: 1)
            }
        }
        for factor in [0, 0.5, 0.7, 1, 1.6, .nan, .infinity] {
            for text in [0, 0.69, 0.7, 1, 2, .nan] { recordHeights(recording, "manual", factor: factor, text: text) }
        }
    }

    private func recordRandomRow(_ recording: Recording, _ random: inout Random) {
        switch random.below(4) {
        case 0: recordHeights(recording, "random", factor: randomFactor(&random), text: randomFactor(&random))
        case 1:
            let metrics = BubbleMetrics(sizeFactor: randomFactor(&random), textScale: randomFactor(&random),
                                        theme: theme(random.pick([.badge, .mark, .switcher])))
            let symbols = (0..<random.within(0...14)).map { _ in random.pick(Self.symbols) }
            recordStrips(recording, "random", metrics, symbols, active: random.within(-1...14), previous: random.chance(20) ? nil : random.within(-1...14))
        default:
            recordArrangement(recording, "random", slots: random.within(0...12), active: random.within(-2...13),
                              previous: random.chance(20) ? nil : random.within(-2...13), width: Double(random.within(0...900)),
                              cell: Double(random.within(100...900)) / 10, spacing: Double(random.within(0...80)) / 10,
                              padding: Double(random.within(0...120)) / 10)
        }
    }

    // MARK: Growth

    private func recordMoment(_ recording: Recording, _ kind: String, time: Double, response: Double, distance: Int) {
        typealias Growth = AdaptiveExpansion
        recording.add(kind, "layout.growthProgress", obj(["time": num(time), "response": num(response)]),
                      ok(num(Growth.progress(at: time, response: response))))
        let reveal = Growth.reveal(at: time, distance: distance)
        recording.add(kind, "layout.reveal", obj(["time": num(time), "distance": .int(distance)]), ok(num(reveal)))
        recording.add(kind, "layout.revealScale", obj(["reveal": num(reveal)]), ok(num(Growth.revealScale(reveal))))
        recording.add(kind, "layout.isGrowthFinished", obj(["time": num(time), "maxDistance": .int(distance)]),
                      ok(.bool(Growth.isFinished(at: time, maxDistance: distance))))
        var moment: [String: J] = [
            "isFinished": .bool(Growth.isFinished(at: time, maxDistance: distance)), "progress": num(Growth.progress(at: time)),
        ]
        for near in 0..<max(distance + 1, 0) {
            let reveal = Growth.reveal(at: time, distance: near)
            moment["reveal\(near)"] = num(reveal)
            moment["scale\(near)"] = num(Growth.revealScale(reveal))
        }
        recording.add(kind, "layout.growthMoment", obj(["time": num(time), "maxDistance": .int(distance)]), ok(.object(moment)))
    }

    private func recordPill(_ recording: Recording, _ kind: String, compact: AdaptiveExpansion.Size, expanded: AdaptiveExpansion.Size, progress: Double) {
        typealias Growth = AdaptiveExpansion
        let reserved = Growth.reservedSize(compact: compact, expanded: expanded)
        recording.add(kind, "layout.reservedSize", obj(["compact": json(compact), "expanded": json(expanded)]), ok(json(reserved)))
        let pill = Growth.pillSize(compact: compact, expanded: expanded, progress: progress)
        recording.add(kind, "layout.pillSize", obj(["compact": json(compact), "expanded": json(expanded), "progress": num(progress)]), ok(json(pill)))
        for anchor in [BubblePlacement.Anchor.bottomLeading, .topLeading] {
            let origin = Growth.pillOrigin(pill: pill, reserved: reserved, anchor: anchor)
            recording.add(kind, "layout.pillOrigin", obj(["pill": json(pill), "reserved": json(reserved), "anchor": name(anchor)]),
                          ok(numbers(["x": origin.x, "y": origin.y])))
        }
        let (mark, cell) = (compact.width / 2, expanded.width / 3)
        recording.add(kind, "layout.rowOffset", numbers(["progress": progress, "markGlyphCenter": mark, "cellCenter": cell]),
                      ok(num(Growth.rowOffset(progress: progress, markGlyphCenter: mark, cellCenter: cell))))
    }

    private func recordManualGrowth(_ recording: Recording) {
        for time in [-1, 0, 0.001, 0.0299, 0.03, 0.1, 0.18, 0.21, 0.28, 0.2905, 0.35, 1, 100, .infinity, .nan] {
            for distance in [-1, 0, 1, 2, 6] { recordMoment(recording, "manual", time: time, response: 0.24, distance: distance) }
        }
        for response in [0.24, 0.1, 1, 0, -1, .infinity, .nan] {
            recordMoment(recording, "manual", time: 0.1, response: response, distance: 1)
            recording.add("manual", "layout.settleTime", obj(["response": num(response)]), ok(num(AdaptiveExpansion.settleTime(response: response))))
        }
        for progress in [0, 0.25, 1, 1.2, .nan] {
            recordPill(recording, "manual", compact: .init(width: 28, height: 24), expanded: .init(width: 74, height: 24), progress: progress)
            recordPill(recording, "manual", compact: .init(width: 40, height: 26.5), expanded: .init(width: 38, height: 24.25), progress: progress)
            recordPill(recording, "manual", compact: .init(width: .nan, height: 0), expanded: .init(width: 1, height: .infinity), progress: progress)
        }
    }

    private func recordRandomGrowth(_ recording: Recording, _ random: inout Random) {
        if random.chance(50) {
            recordMoment(recording, "random", time: Double(random.within(0...60_000)) / 100_000,
                         response: Double(random.within(5...60)) / 100, distance: random.within(0...8))
        } else {
            func size() -> AdaptiveExpansion.Size {
                .init(width: Double(random.within(200...3300)) / 10, height: Double(random.within(160...600)) / 10)
            }
            let (compact, expanded) = (size(), size())
            recordPill(recording, "random", compact: compact, expanded: expanded, progress: Double(random.within(0...1000)) / 1000)
        }
    }

    // MARK: Places

    private func recordPlace(_ recording: Recording, _ kind: String, caret: BubblePlacement.Rect?, pointer: (Double, Double),
                             width: Double, height: Double, visible: BubblePlacement.Rect) {
        let place = BubblePlacement.resolve(caret: caret, pointerX: pointer.0, pointerY: pointer.1, bubbleWidth: width, bubbleHeight: height, visible: visible)
        recording.add(kind, "layout.place", obj([
            "caret": caret.map { json($0) } ?? .null, "pointerX": num(pointer.0), "pointerY": num(pointer.1),
            "bubble": numbers(["width": width, "height": height]), "visible": json(visible),
        ]), ok(obj(["x": num(place.originX), "y": num(place.originY), "anchor": name(place.anchor)])))
    }

    private func recordResize(_ recording: Recording, _ kind: String, _ old: BubblePlacement.Rect, width: Double, height: Double, visible: BubblePlacement.Rect) {
        for anchor in [BubblePlacement.Anchor.bottomLeading, .topLeading] {
            recording.add(kind, "layout.resize", obj([
                "old": json(old), "anchor": name(anchor), "size": numbers(["width": width, "height": height]), "visible": json(visible),
            ]), ok(json(BubblePlacement.resized(from: old, anchor: anchor, width: width, height: height, visible: visible))))
        }
    }

    private func recordFlip(_ recording: Recording, _ kind: String, _ rect: BubblePlacement.Rect, height: Double) {
        recording.add(kind, "layout.fromAccessibility", obj(["rect": json(rect), "primaryDisplayHeight": num(height)]),
                      ok(json(BubblePlacement.appKitRect(fromAccessibility: rect, primaryDisplayHeight: height))))
    }

    private func recordManualPlaces(_ recording: Recording) {
        typealias Rect = BubblePlacement.Rect
        let screens = [Rect(x: 0, y: 0, width: 1728, height: 1079), Rect(x: -1920, y: 200, width: 1920, height: 1055), Rect(x: 0, y: 0, width: 60, height: 30)]
        let carets: [Rect?] = [
            nil, Rect(x: 400, y: 300, width: 0, height: 17), Rect(x: 1720, y: 300, width: 2, height: 17), Rect(x: 400, y: 1060, width: 0, height: 17),
            Rect(x: 400, y: 0, width: 0, height: 17), Rect(x: -50, y: -50, width: 0, height: 0), Rect(x: 400, y: 991, width: 0, height: 14),
            Rect(x: .nan, y: 300, width: 0, height: 17), Rect(x: 400, y: .nan, width: 0, height: 17),
            Rect(x: .infinity, y: -.infinity, width: 0, height: 17), Rect(x: 400, y: 300, width: .infinity, height: .nan),
        ]
        for visible in screens {
            for caret in carets {
                recordPlace(recording, "manual", caret: caret, pointer: (700.5, 500.25), width: 80, height: 48, visible: visible)
                recordResize(recording, "manual", caret ?? Rect(x: 5, y: 6, width: 7, height: 8), width: 120, height: 24, visible: visible)
                recordFlip(recording, "manual", caret ?? Rect(x: 5, y: 6, width: 7, height: 8), height: 1117)
            }
            recordPlace(recording, "manual", caret: nil, pointer: (.nan, .infinity), width: .nan, height: 48, visible: visible)
        }
    }

    private func randomRect(_ random: inout Random) -> BubblePlacement.Rect {
        .init(x: Double(random.within(-20_000...30_000)) / 10, y: Double(random.within(-10_000...20_000)) / 10,
              width: Double(random.within(0...400)) / 8, height: Double(random.within(0...600)) / 7)
    }

    private func recordRandomPlace(_ recording: Recording, _ random: inout Random) {
        let visible = BubblePlacement.Rect(x: Double(random.within(-2000...2000)), y: Double(random.within(-1000...1000)),
                                           width: Double(random.within(300...3000)), height: Double(random.within(200...2000)))
        let (width, height) = (Double(random.within(100...3500)) / 10, Double(random.within(100...800)) / 10)
        switch random.below(4) {
        case 0: recordResize(recording, "random", randomRect(&random), width: width, height: height, visible: visible)
        case 1: recordFlip(recording, "random", randomRect(&random), height: Double(random.within(600...2000)))
        default:
            recordPlace(recording, "random", caret: random.chance(20) ? nil : randomRect(&random),
                        pointer: (Double(random.within(-2000...4000)), Double(random.within(-1000...3000))), width: width, height: height, visible: visible)
        }
    }

    // MARK: The caret

    private static let texts: [String?] = [
        "a", "中", "あ", "\n", " ", "א", "ع", "ﷺ", "\u{0590}", "\u{08FF}", "\u{0900}", "\u{FB1C}", "\u{FB1D}", "\u{FDFF}", "\u{FE00}", "\u{FE70}",
        "\u{FEFF}", "\u{FF01}", "aא", "אa", "", nil, "😀", "\u{058F}", "\u{0301}",
    ]
    private static let blanks: [String?] = [
        nil, "", " ", "\n", "\r\n", "\t", "\u{00A0}", "\u{3000}", "\u{200B}", "\u{2028}", "\u{0085}", "\u{FEFF}", "a", " a", "a ", " \u{0301}", "\u{180E}", "\u{1680} ",
    ]

    private func json(_ lookup: CaretNeighbor.Lookup) -> J {
        switch lookup {
        case let .found(neighbor): obj(["kind": "found", "rect": json(neighbor.rect), "text": str(neighbor.text)])
        case .none: obj(["kind": "none"])
        case .unknown: obj(["kind": "unknown"])
        }
    }

    private func recordBetween(_ recording: Recording, _ kind: String, _ before: CaretNeighbor.Lookup, _ after: CaretNeighbor.Lookup) {
        recording.add(kind, "layout.caretBetween", obj(["before": json(before), "after": json(after)]),
                      ok(json(CaretNeighbor.caret(before: before, after: after))))
    }

    private func recordRects(_ recording: Recording, _ kind: String, _ rect: CaretNeighbor.Rect) {
        for side in [CaretNeighbor.Side.before, .after] {
            recording.add(kind, "layout.caretBeside", obj(["rect": json(rect), "side": name(side)]),
                          ok(json(CaretNeighbor.caret(fromCharacter: rect, side: side))))
        }
        recording.add(kind, "layout.caretInField", obj(["field": json(rect)]), ok(json(CaretNeighbor.caret(inField: rect))))
        recording.add(kind, "layout.caretFromMarker", obj(["bounds": json(rect)]), ok(json(CaretNeighbor.caret(fromTextMarkerBounds: rect))))
    }

    private func recordCandidates(_ recording: Recording, _ kind: String, _ caret: Int) {
        let candidates = CaretNeighbor.candidates(caretLocation: caret)
        precondition(candidates.last?.side == .after && candidates.dropLast().allSatisfy { $0.side == .before } && candidates.count <= 2)
        recording.add(kind, "layout.caretCandidates", obj(["caret": .int(caret)]), ok(obj([
            "before": candidates.first { $0.side == .before }.map { .int($0.location) } ?? .null,
            "after": candidates.last.map { .int($0.location) } ?? .null,
        ])))
    }

    private func recordManualCarets(_ recording: Recording) {
        typealias Rect = CaretNeighbor.Rect
        for caret in [-1, 0, 1, 2, 12, Int.max] { recordCandidates(recording, "manual", caret) }
        for text in Self.blanks {
            recording.add("manual", "layout.isBlank", obj(["text": str(text)]), ok(.bool(CaretNeighbor.isBlank(text))))
        }
        let rect = Rect(x: 412.5, y: 300.25, width: 8.5, height: 17)
        let known = CaretNeighbor.Lookup.found(.init(rect: rect, text: "a"))
        for text in Self.texts {
            let other = CaretNeighbor.Lookup.found(.init(rect: Rect(x: 421, y: 300.25, width: 9, height: 17), text: text))
            for side in [known, .none, .unknown] {
                recordBetween(recording, "manual", other, side)
                recordBetween(recording, "manual", side, other)
            }
        }
        recordBetween(recording, "manual", .none, .none)
        for y in [283.25, 291.74, 291.75, 291.76, 300.25, 308.74, 308.75, 317.25, .nan, .infinity] {
            for height in [17, 12, 0, .nan] {
                recordBetween(recording, "manual", known, .found(.init(rect: Rect(x: 0, y: y, width: 9, height: height), text: "b")))
            }
        }
        for height in [-1, 0, 0.5, 17.99, 18, 18.01, 40, 40.01, 119, 120, 120.01, .infinity, .nan] {
            for width in [-1, 0, 300, .nan] { recordRects(recording, "manual", Rect(x: 10.1, y: 20.2, width: width, height: height)) }
        }
    }

    private func recordRandomCaret(_ recording: Recording, _ random: inout Random) {
        func rect(_ y: Double) -> CaretNeighbor.Rect {
            .init(x: Double(random.within(-5000...30_000)) / 9, y: y, width: Double(random.within(0...300)) / 11, height: Double(random.within(0...1400)) / 10)
        }
        if random.chance(50) { return recordRects(recording, "random", rect(Double(random.within(-900...9000)) / 7)) }
        if random.chance(10) { return recordCandidates(recording, "random", random.within(0...100_000)) }
        let line = Double(random.within(0...9000)) / 7
        func lookup() -> CaretNeighbor.Lookup {
            if random.chance(20) { return random.chance(50) ? .none : .unknown }
            return .found(.init(rect: rect(line + Double(random.within(-300...300)) / 10), text: random.chance(70) ? "a" : random.pick(Self.texts)))
        }
        let before = lookup()
        recordBetween(recording, "random", before, lookup())
    }
}
