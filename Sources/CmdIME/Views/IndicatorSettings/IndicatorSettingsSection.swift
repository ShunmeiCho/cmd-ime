import KeyboardSwitcherCore
import SwiftUI

/// Builds the render models the settings draw: the same resolver the live panel
/// uses, so the preview and the miniatures cannot drift from the real bubble.
@MainActor
enum IndicatorPreviewModel {
    /// Miniatures are drawn at the smallest scale the Scale setting allows.
    static let miniatureScale = 0.65
    /// Display, Size and Color share one width so their segments line up down the column.
    static let segmentedWidth: CGFloat = 330

    /// The appearance always comes from the system, as it does for the live panel:
    /// the preview must show the glass the user will really get over either page.
    static func make(
        model: AppModel,
        slot: SwitchSlot,
        previous: InputRole? = nil,
        miniatureOf theme: IndicatorTheme? = nil,
        sizeFactor: Double? = nil,
        textScale: Double? = nil,
        occasion: AdaptiveBubbleLayout.Occasion = .switched(whileVisible: false)
    ) -> BubbleRenderModel? {
        var config = model.config
        if let sizeFactor {
            config.switchIndicatorSizeFactor = sizeFactor
        }
        var themes = model.indicatorLibrary.themes
        // By the theme the bubble resolves to: no id yet (a fresh install) or a missing one
        // falls back to the default, and the draft has to reach that theme too.
        let resolvedID = model.indicatorLibrary.theme(id: config.switchIndicatorThemeID).id
        if let textScale, let index = themes.firstIndex(where: { $0.id == resolvedID }) {
            themes[index].typography.textScale = textScale
        }
        if let theme {
            config.switchIndicatorThemeID = theme.id
            config.switchIndicatorSizeFactor = miniatureScale
        }
        return IndicatorBubbleResolver.model(
            config: config,
            themes: themes,
            sources: model.sources,
            slotID: slot.id,
            previousSlotID: previous,
            source: model.matchedSource(for: slot.id),
            context: .current(),
            occasion: occasion
        )
    }
}

/// The "Switch indicator" settings card. Controls are the console components of
/// the settings window; the new design language lives in the bubble it previews.
struct IndicatorSettingsSection: View {
    /// A tooltip, so it stands alone as a sentence about the dimmed segments.
    static let unsupportedDisplayHelp = String(localized: "The dimmed options are not available in this theme.")
    /// A whole row the current theme leaves nothing to choose in.
    static let unavailableRowOpacity = 0.45
    static let inksColorCaption = String(localized: "This theme prints with its own inks.")

    @ObservedObject var model: AppModel
    @ObservedObject private var library: IndicatorLibrary
    @State private var isAdjusting = false
    /// The size while the slider is dragged; the model gets it once, on release. A change to
    /// the model reaches every view that watches it, and going through the model on each step
    /// left the knob up to 158 px (four steps) behind a 0.5 s drag; with the draft, 29 px.
    @State private var sizeDraft: Double?
    /// The same for the Text slider, whose every step also rewrote the theme file.
    @State private var textScaleDraft: Double?

    init(model: AppModel) {
        self.model = model
        _library = ObservedObject(wrappedValue: model.indicatorLibrary)
    }

    private var theme: IndicatorTheme { library.theme(id: model.config.switchIndicatorThemeID) }

    var body: some View {
        CompactSection(title: String(localized: "Switch indicator")) {
            // The preview is a pinned header: it stays at the top of the page while the theme,
            // size, colour and typography rows scroll under it, so a change far down the page is
            // still seen in the preview.
            LazyVStack(alignment: .leading, spacing: 10, pinnedViews: [.sectionHeaders]) {
                enabledRow
                Section {
                    settingsRows
                } header: {
                    IndicatorPreviewRow(
                        model: model,
                        library: library,
                        isAdjusting: isAdjusting,
                        sizeDraft: sizeDraft,
                        textScaleDraft: textScaleDraft
                    )
                    .opacity(model.config.showSwitchIndicator ? 1 : 0.45)
                    .padding(.vertical, DesignTokens.Layout.rowGap / 2)
                    // Opaque, so the rows do not show through the pinned preview: the card's own
                    // surface is translucent, so the window colour goes under it.
                    .background(DesignTokens.Colors.surfaceRaised)
                    .background(Color(nsColor: .windowBackgroundColor))
                }
            }
        }
    }

    @ViewBuilder private var settingsRows: some View {
                Text("Appears near the focused caret after each switch.")
                    .font(.caption)
                    .foregroundStyle(DesignTokens.Colors.textMuted)
                    .explanation()
                if SystemInputIndicator.hidesBadge(on: ProcessInfo.processInfo.operatingSystemVersion) {
                    Text("While it is on, CmdIME hides the macOS badge under the cursor. Turn it off to get the badge back.")
                        .font(.caption)
                        .foregroundStyle(DesignTokens.Colors.textMuted)
                        .fixedSize(horizontal: false, vertical: true)
                        .briefNote()
                    Text("While it is on, CmdIME hides the badge macOS draws under the cursor, so a switch shows one bubble. Apps pick that up as they relaunch; log out for all of them. Control+Space then shows its older list in the middle of the screen. Turn the indicator off, or quit CmdIME from General, to get the macOS badge back.")
                        .font(.caption)
                        .foregroundStyle(DesignTokens.Colors.textMuted)
                        .fixedSize(horizontal: false, vertical: true)
                        .explanation()
                }

                IndicatorThemePicker(model: model, library: library)
                displayRow
                sizeRow
                colorRow
                IndicatorSlotChips(model: model)
                IndicatorTypographyRows(
                    model: model,
                    library: library,
                    theme: theme,
                    isAdjusting: $isAdjusting,
                    textScaleDraft: $textScaleDraft
                )
                if !theme.isBuiltIn {
                    IndicatorThemeEditor(model: model, theme: theme, isAdjusting: $isAdjusting)
                }
                IndicatorFontsRow(library: library)

                if let message = library.message {
                    IndicatorNotice(text: message)
                }
    }

    private var enabledRow: some View {
        CompactSettingRow(String(localized: "Enabled")) {
            Toggle(
                "Show switch indicator",
                isOn: Binding(
                    get: { model.config.showSwitchIndicator },
                    set: { model.setSwitchIndicatorVisible($0) }
                )
            )
            .labelsHidden()
            .toggleStyle(.switch)
            .tint(DesignTokens.Colors.success)
            .controlSize(.small)
            Spacer()
        }
    }

    /// The stored Display value is never rewritten by a theme; a segment the theme's
    /// layout cannot show is disabled and the bubble coerces it for drawing only.
    private var displayRow: some View {
        let supported = IndicatorDisplayComposition.supported(theme.archetype)
        return CompactSettingRow(String(localized: "Display")) {
            VStack(alignment: .leading, spacing: 4) {
                ConsoleSegmentedControl(
                    options: SwitchIndicatorContentStyle.allCases.map {
                        // Dimming one segment against another only says something while
                        // a choice remains; below that the whole row is already quiet.
                        ConsoleSegmentOption(
                            value: $0,
                            label: $0.displayName,
                            isEnabled: supported.count <= 1 || supported.contains($0)
                        )
                    },
                    selection: Binding(
                        // What the bubble is really drawing, so the selected segment is
                        // never one this theme cannot show.
                        get: { IndicatorDisplayComposition.effective(model.config.switchIndicatorContentStyle, for: theme.archetype) },
                        set: { if supported.contains($0) { model.setSwitchIndicatorContentStyle($0) } }
                    )
                )
                .frame(width: IndicatorPreviewModel.segmentedWidth)
                // One option left is no choice at all, so the whole row goes quiet, the
                // way Color does when a theme prints with its own inks. With two or more
                // left there is still something to pick, and only the rest are dimmed.
                .disabled(supported.count <= 1)
                .opacity(supported.count <= 1 ? Self.unavailableRowOpacity : 1)
                if supported.count < SwitchIndicatorContentStyle.allCases.count {
                    let names = supported.map(\.displayName).joined(separator: String(localized: " and "))
                    Text("\(theme.localizedDisplayName) has room for \(names) only. Your choice is kept for the other themes.")
                        .font(.caption2)
                        .foregroundStyle(DesignTokens.Colors.textMuted)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .help(supported.count < SwitchIndicatorContentStyle.allCases.count ? Self.unsupportedDisplayHelp : "")
        }
    }

    /// One control, and the percentage is the size the bubble really draws at. It used
    /// to be two that multiplied, so the same percentage meant a different size under
    /// each Size button, and on the switcher the slider bottomed out reading 110 %.
    private var sizeRow: some View {
        let stored = sizeDraft ?? model.config.switchIndicatorSizeFactor
        let effective = BubbleMetrics.effectiveFactor(stored, archetype: theme.archetype)
        let minimum = BubbleMetrics.effectiveFactor(
            SwitcherConfig.minSwitchIndicatorSizeFactor,
            archetype: theme.archetype
        )
        let percent = Int((effective * 100).rounded())
        return VStack(alignment: .leading, spacing: 4) {
            CompactSettingRow(String(localized: "Size \(percent)%")) {
                Slider(
                    value: Binding(
                        get: { effective },
                        set: { value in
                            guard let next = BubbleMetrics.sizeFactor(fromSlider: value, stored: stored, archetype: theme.archetype) else {
                                return
                            }
                            // A drag keeps a draft; keys and VoiceOver change the size in one step.
                            if isAdjusting {
                                sizeDraft = next
                            } else {
                                model.setSwitchIndicatorSizeFactor(next)
                            }
                        }
                    ),
                    in: BubbleMetrics.sizeSliderRange(for: theme.archetype),
                    step: BubbleMetrics.sizeSliderStep,
                    onEditingChanged: { editing in
                        if !editing, let sizeDraft {
                            model.setSwitchIndicatorSizeFactor(sizeDraft)
                        }
                        if !editing { sizeDraft = nil }
                        isAdjusting = editing
                    }
                )
                .accessibilityLabel("Indicator size")
                .accessibilityValue("\(percent) percent")
                Button("Reset") {
                    model.setSwitchIndicatorSizeFactor(SwitcherConfig.defaultSwitchIndicatorSizeFactor)
                }
                .buttonStyle(ConsoleButtonStyle())
            }
            // A theme that stops early says so, rather than leaving a slider that
            // looks free and is not.
            if minimum > SwitcherConfig.minSwitchIndicatorSizeFactor {
                Text("\(theme.localizedDisplayName) does not shrink below \(Int((minimum * 100).rounded()))%.")
                    .font(.caption2)
                    .foregroundStyle(DesignTokens.Colors.textMuted)
            }
        }
    }

    private var colorRow: some View {
        let usesSlotColor = theme.colorSource == .slot
        return CompactSettingRow(String(localized: "Color")) {
            VStack(alignment: .leading, spacing: 4) {
                ConsoleSegmentedControl(
                    options: SwitchIndicatorColorStyle.selectable.map {
                        ConsoleSegmentOption(value: $0, label: $0.displayName)
                    },
                    selection: Binding(
                        // A style that is no longer offered reads as Slot until it is migrated.
                        get: {
                            let style = model.config.switchIndicatorColorStyle
                            return SwitchIndicatorColorStyle.selectable.contains(style) ? style : .role
                        },
                        set: { model.setSwitchIndicatorColorStyle($0) }
                    )
                )
                .frame(width: IndicatorPreviewModel.segmentedWidth)
                .disabled(!usesSlotColor)
                .opacity(usesSlotColor ? 1 : Self.unavailableRowOpacity)
                if !usesSlotColor {
                    Text(Self.inksColorCaption)
                        .font(.caption2)
                        .foregroundStyle(DesignTokens.Colors.textMuted)
                }
            }
        }
    }
}

/// An inline problem report: warning colour plus a glyph, so it does not rely on colour alone.
struct IndicatorNotice: View {
    let text: String

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 5) {
            Image(systemName: "exclamationmark.triangle.fill").accessibilityHidden(true)
            Text(text).fixedSize(horizontal: false, vertical: true)
        }
        .font(.caption2)
        .foregroundStyle(DesignTokens.Colors.warning)
    }
}
