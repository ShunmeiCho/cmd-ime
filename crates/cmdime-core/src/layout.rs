//! The indicator bubble's arithmetic: every length it draws, how its cells are arranged, where it stands on
//! the screen, how the small form grows into the row, and where a caret is when an app only tells about the
//! characters beside it. Lengths are points.

use crate::json::{Exact, Fields, Json, ReadError, ReadResult, Writer};
use crate::json_choice;
use crate::model::{ContentStyle, clamped_indicator_size};
use crate::text;
use serde_json::{Value, json};
use std::f64::consts::PI;
use unicode_segmentation::UnicodeSegmentation;

/// The smaller and the larger of two the way Swift picks: which one stays when a number is no number or
/// both are zero is part of the answer, and f64::min and f64::max leave it open.
fn least(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
fn most(a: f64, b: f64) -> f64 {
    if b >= a { b } else { a }
}

/// A set of named numbers.
macro_rules! numbers {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $field:ident = $key:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct $name { $($(#[$vmeta])* pub $field: f64),+ }

        impl Json for $name {
            fn read(value: &Value) -> ReadResult<Self> {
                let f = Fields::of(value)?;
                Ok($name { $($field: f.need::<Exact>($key)?.0),+ })
            }
            fn write(&self) -> Value {
                json!({ $($key: Exact(self.$field).write()),+ })
            }
        }
    };
}

json_choice! {
    pub enum Archetype {
        TileTwoLine = "tileTwoLine",
        LineWithBar = "lineWithBar",
        StackedText = "stackedText",
        TileOnly = "tileOnly",
        Switcher = "switcher",
        Badge = "badge",
        Mark = "mark",
    }
}

impl Archetype {
    /// What the Display setting can be with this layout, the one drawn instead of another first.
    pub fn supported_displays(self) -> &'static [ContentStyle] {
        match self {
            Archetype::TileTwoLine | Archetype::LineWithBar | Archetype::Switcher => {
                &[ContentStyle::IconAndText, ContentStyle::IconOnly, ContentStyle::TextOnly]
            }
            Archetype::StackedText => &[ContentStyle::TextOnly],
            Archetype::TileOnly | Archetype::Badge | Archetype::Mark => &[ContentStyle::IconOnly],
        }
    }

    /// For drawing only: the stored setting is never rewritten.
    pub fn effective_display(self, stored: ContentStyle) -> ContentStyle {
        let supported = self.supported_displays();
        if supported.contains(&stored) { stored } else { supported[0] }
    }

    /// Below this size the text of the layout would be too small to read, or its cells would overlap.
    pub fn minimum_factor(self) -> f64 {
        match self {
            Archetype::Switcher => SWITCHER_MINIMUM_FACTOR,
            Archetype::Badge => BADGE_MINIMUM_FACTOR,
            Archetype::Mark => MARK_MINIMUM_FACTOR,
            Archetype::TileTwoLine | Archetype::LineWithBar | Archetype::StackedText | Archetype::TileOnly => 0.0,
        }
    }
}

json_choice! {
    /// What the bubble is shown for.
    pub enum Occasion {
        Switched = "switched",
        /// A switch while a bubble was still on the screen: the user is looking for a slot.
        SwitchedWhileVisible = "switchedWhileVisible",
        Peek = "peek",
    }
}

/// Whether a theme draws the Mark for one switch and the Badge row while switching goes on.
pub fn is_adaptive(archetype: Archetype, expands_while_switching: bool) -> bool {
    expands_while_switching && archetype == Archetype::Mark
}

/// The layout a theme draws on this occasion.
pub fn archetype_for(archetype: Archetype, expands_while_switching: bool, occasion: Occasion) -> Archetype {
    match occasion {
        _ if !is_adaptive(archetype, expands_while_switching) => archetype,
        Occasion::Switched => Archetype::Mark,
        Occasion::SwitchedWhileVisible | Occasion::Peek => Archetype::Badge,
    }
}

// The Size setting

/// The switcher's glyphs and names have smallest sizes; below this its cells would shrink under them.
pub const SWITCHER_MINIMUM_FACTOR: f64 = 0.90;
/// 13 points fall under 9 here, the smallest size anything in the bubble draws text at.
pub const BADGE_MINIMUM_FACTOR: f64 = 0.70;
pub const MARK_MINIMUM_FACTOR: f64 = 0.70;
/// The slider moves in steps of five percent, counted from its lower end.
pub const SIZE_SLIDER_STEP: f64 = 0.05;

/// The size the bubble is drawn at.
pub fn effective_factor(factor: f64, archetype: Archetype) -> f64 {
    most(clamped_indicator_size(factor), archetype.minimum_factor())
}

/// The slider's ends. The lower one is rounded up onto the steps: from 33 % every stop would fall between
/// whole steps, and neither 100 % nor the maximum could be reached by dragging.
pub fn slider_range(archetype: Archetype) -> (f64, f64) {
    let floor_percent = (effective_factor(f64::MIN, archetype) * 100.0).round();
    let step_percent = (SIZE_SLIDER_STEP * 100.0).round();
    let lower_percent = (floor_percent / step_percent).ceil() * step_percent;
    (lower_percent / 100.0, clamped_indicator_size(f64::MAX))
}

/// A whole percentage, so that the file holds 1.0 and not 1.0000000000000002.
pub fn snapped_factor(factor: f64) -> f64 {
    (factor * 100.0).round() / 100.0
}

/// The size to store for what the slider reports; none stores nothing. A size below the slider's range
/// shows at its bottom stop, and storing that stop on a step down would make the bubble larger.
pub fn factor_from_slider(value: f64, stored: f64, archetype: Archetype) -> Option<f64> {
    let snapped = snapped_factor(value);
    let (bottom, _) = slider_range(archetype);
    let would_grow = snapped <= bottom && effective_factor(stored, archetype) < bottom;
    (!would_grow).then_some(snapped)
}

// Lengths

mod bubble {
    pub const TILE_SIDE: f64 = 32.0;
    pub const BARE_TILE_SIDE: f64 = 40.0;
    pub const TITLE_SIZE: f64 = 13.0;
    pub const DETAIL_SIZE: f64 = 11.0;
    pub const MONOSPACED_DETAIL_SIZE: f64 = 10.5;
    pub const STACKED_TITLE_SIZE: f64 = 20.0;
    pub const STACKED_DETAIL_SIZE: f64 = 10.0;
    pub const TITLE_LINE_FACTOR: f64 = 1.25;
    pub const DETAIL_LINE_FACTOR: f64 = 1.3;
    pub const TEXT_MIN_WIDTH: f64 = 44.0;
    pub const TEXT_MAX_WIDTH: f64 = 168.0;
    pub const MAX_BUBBLE_WIDTH: f64 = 320.0;
    pub const MINIMUM_TILE_RADIUS: f64 = 3.0;
    pub const SHADOW_RADIUS: f64 = 18.0;
    pub const SHADOW_OFFSET: f64 = 8.0;
    pub const LINE_VERTICAL_PADDING: f64 = 7.0;
    pub const STACKED_VERTICAL_PADDING: f64 = 9.0;
    pub const STACKED_RULE_GAP: f64 = 4.0;
    pub const SWITCHER_CELL_HEIGHT: f64 = 46.0;
    pub const SWITCHER_PADDING: f64 = 5.0;
}

numbers! {
    BadgeBase {
        cell_height = "cellHeight",
        padding = "padding",
        spacing = "spacing",
        glyph_size = "glyphSize",
        double_glyph_size = "doubleGlyphSize",
        cell_horizontal_padding = "cellHorizontalPadding",
        cell_vertical_padding = "cellVerticalPadding",
        glyph_line_factor = "glyphLineFactor",
        /// Widths in multiples of the glyph size. The widest single glyph is CJK at 0.99 em; two are an ISO
        /// code or, chosen by the user, two CJK characters, 1.53 em of the size of a single one.
        single_glyph_units = "singleGlyphUnits",
        double_glyph_units = "doubleGlyphUnits",
        /// The view draws the mark at this fraction of its glyph, and the cell has to leave room for it.
        mark_ratio = "markRatio",
        /// Reached only by a theme that turns the text down as well.
        minimum_glyph_size = "minimumGlyphSize",
        minimum_double_glyph_size = "minimumDoubleGlyphSize",
        dot_size = "dotSize",
        dot_gap = "dotGap",
        active_dot_width = "activeDotWidth",
        dots_top_gap = "dotsTopGap",
    }
}

pub const BADGE: BadgeBase = BadgeBase {
    cell_height: 18.0,
    padding: 3.0,
    spacing: 2.0,
    glyph_size: 13.0,
    double_glyph_size: 10.0,
    cell_horizontal_padding: 3.5,
    cell_vertical_padding: 2.0,
    glyph_line_factor: 1.2,
    single_glyph_units: 1.0,
    double_glyph_units: 1.55,
    mark_ratio: 0.62,
    minimum_glyph_size: 9.0,
    minimum_double_glyph_size: 7.0,
    dot_size: 2.5,
    dot_gap: 3.0,
    active_dot_width: 5.0,
    dots_top_gap: 3.0,
};

numbers! {
    /// The badge's opacities. It is translucent by design, whatever the colours are.
    BadgeInk {
        /// The lowest at which a glyph that is not active still reaches the contrast text needs over light
        /// glass: 7.16:1 in the dark, 4.55:1 in the light.
        resting = "restingOpacity",
        increased_contrast_resting = "increasedContrastRestingOpacity",
        thumb_dark = "thumbOpacityDark",
        thumb_light = "thumbOpacityLight",
        thumb_hairline = "thumbHairlineOpacity",
        resting_dot = "restingDotOpacity",
        active_dot = "activeDotOpacity",
    }
}

pub const BADGE_INK: BadgeInk = BadgeInk {
    resting: 0.62,
    increased_contrast_resting: 0.85,
    thumb_dark: 0.72,
    thumb_light: 0.66,
    thumb_hairline: 0.22,
    resting_dot: 0.30,
    active_dot: 0.90,
};

numbers! {
    MarkBase {
        /// The system sets text of this size on a line of 16.
        glyph_size = "glyphSize",
        line_box = "lineBox",
        vertical_padding = "verticalPadding",
        horizontal_padding = "horizontalPadding",
        minimum_width = "minimumWidth",
        /// Ten points beside a glyph of thirteen, on the baseline.
        mark_ratio = "markRatio",
        mark_gap = "markGap",
        single_glyph_units = "singleGlyphUnits",
        double_glyph_units = "doubleGlyphUnits",
        /// Reached only by a theme that turns the text down as well.
        minimum_glyph_size = "minimumGlyphSize",
    }
}

pub const MARK: MarkBase = MarkBase {
    glyph_size: 13.0,
    line_box: 16.0,
    vertical_padding: 4.0,
    horizontal_padding: 7.5,
    minimum_width: 28.0,
    mark_ratio: 10.0 / 13.0,
    mark_gap: 2.0,
    single_glyph_units: 1.0,
    double_glyph_units: 1.55,
    minimum_glyph_size: 9.0,
};

/// What a theme says about lengths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub archetype: Archetype,
    pub has_monospaced_detail: bool,
    pub inset: f64,
    pub corner_radius: f64,
    /// None keeps the tile's corners concentric with the bubble's.
    pub tile_corner_radius: Option<f64>,
}

impl Json for Look {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Look {
            archetype: f.need("archetype")?,
            has_monospaced_detail: f.need("hasMonospacedDetail")?,
            inset: f.need::<Exact>("inset")?.0,
            corner_radius: f.need::<Exact>("cornerRadius")?.0,
            tile_corner_radius: f.maybe::<Exact>("tileCornerRadius")?.map(|n| n.0),
        })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put("archetype", &self.archetype)
            .put("hasMonospacedDetail", &self.has_monospaced_detail)
            .put("inset", &Exact(self.inset))
            .put("cornerRadius", &Exact(self.corner_radius))
            .put_some("tileCornerRadius", &self.tile_corner_radius.map(Exact))
            .done()
    }
}

numbers! {
    /// The lengths of the bubble, multiplied by the Size and Text settings. The bubble itself is measured
    /// from what it holds.
    Metrics {
        size_factor = "sizeFactor",
        inset = "inset",
        tile_side = "tileSide",
        tile_radius = "tileRadius",
        bubble_radius = "bubbleRadius",
        gap = "gap",
        trailing_padding = "trailingPadding",
        title_size = "titleSize",
        detail_size = "detailSize",
        title_line_height = "titleLineHeight",
        detail_line_height = "detailLineHeight",
        text_min_width = "textMinWidth",
        text_max_width = "textMaxWidth",
        max_bubble_width = "maxBubbleWidth",
        shadow_margin = "shadowMargin",
        /// The bubble's height before anything makes it taller; the corner radius is at most half of it.
        base_height = "baseHeight",
    }
}

impl Metrics {
    pub fn new(size_factor: f64, text_scale: f64, look: &Look) -> Self {
        use bubble::*;
        let archetype = look.archetype;
        let factor = effective_factor(size_factor, archetype);
        let text_factor = factor * text_scale;
        let is_stacked = archetype == Archetype::StackedText;
        let base_detail = match look.has_monospaced_detail {
            _ if is_stacked => STACKED_DETAIL_SIZE,
            true => MONOSPACED_DETAIL_SIZE,
            false => DETAIL_SIZE,
        };
        let inset = look.inset * factor;
        let tile_side = match archetype {
            Archetype::TileTwoLine => TILE_SIDE * factor,
            Archetype::TileOnly => BARE_TILE_SIDE * factor,
            Archetype::LineWithBar | Archetype::StackedText | Archetype::Switcher | Archetype::Badge | Archetype::Mark => 0.0,
        };
        let gap = (if archetype == Archetype::LineWithBar { 8.0 } else { 10.0 }) * factor;
        let trailing_padding = match archetype {
            Archetype::LineWithBar => 13.0,
            Archetype::StackedText => 12.0,
            Archetype::TileTwoLine | Archetype::TileOnly | Archetype::Switcher => 15.0,
            Archetype::Badge => BADGE.padding,
            Archetype::Mark => MARK.horizontal_padding,
        } * factor;
        let title_size = (if is_stacked { STACKED_TITLE_SIZE } else { TITLE_SIZE }) * text_factor;
        let detail_size = base_detail * text_factor;
        let title_line_height = title_size * TITLE_LINE_FACTOR;
        let detail_line_height = detail_size * DETAIL_LINE_FACTOR;
        // The switcher's width is limited whatever its size, so a larger bubble has a carousel sooner.
        let max_bubble_width = if archetype == Archetype::Switcher { MAX_BUBBLE_WIDTH } else { MAX_BUBBLE_WIDTH * factor };
        let base_height = match archetype {
            Archetype::TileTwoLine => most(tile_side, title_line_height + detail_line_height) + 2.0 * inset,
            Archetype::TileOnly => tile_side,
            Archetype::LineWithBar => title_line_height + 2.0 * LINE_VERTICAL_PADDING * factor,
            Archetype::StackedText => title_line_height + detail_line_height + (STACKED_RULE_GAP + 2.0 * STACKED_VERTICAL_PADDING) * factor,
            Archetype::Switcher => (SWITCHER_CELL_HEIGHT + 2.0 * SWITCHER_PADDING) * factor,
            Archetype::Badge => badge_bubble_height(factor, text_factor),
            Archetype::Mark => mark_bubble_height(factor, text_factor),
        };
        let concentric = most(MINIMUM_TILE_RADIUS, look.corner_radius - look.inset);
        let tile_radius_cap = (if tile_side > 0.0 { tile_side } else { base_height }) / 2.0;
        Metrics {
            size_factor: factor,
            inset,
            tile_side,
            tile_radius: least(look.tile_corner_radius.unwrap_or(concentric) * factor, tile_radius_cap),
            bubble_radius: least(look.corner_radius * factor, base_height / 2.0),
            gap,
            trailing_padding,
            title_size,
            detail_size,
            title_line_height,
            detail_line_height,
            text_min_width: TEXT_MIN_WIDTH * text_factor,
            text_max_width: TEXT_MAX_WIDTH * text_factor,
            max_bubble_width,
            shadow_margin: ((2.0 * SHADOW_RADIUS + SHADOW_OFFSET) * factor).ceil(),
            base_height,
        }
    }
}

/// What a slot is shown as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub glyph: String,
    pub has_mark: bool,
}

impl Symbol {
    fn is_double(&self) -> bool {
        text::visible_characters(&self.glyph) > 1
    }
}

impl Json for Symbol {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Symbol { glyph: f.need("glyph")?, has_mark: f.or("hasMark", false)? })
    }
    fn write(&self) -> Value {
        json!({ "glyph": self.glyph, "hasMark": self.has_mark })
    }
}

/// The Text setting comes folded into the title size.
fn text_factor_of(title_size: f64) -> f64 {
    title_size / bubble::TITLE_SIZE
}

// The Badge row

numbers! {
    /// The lengths of the row of slots in cells no larger than their glyph.
    BadgeLengths {
        factor = "factor",
        glyph_size = "glyphSize",
        double_glyph_size = "doubleGlyphSize",
        cell_width = "cellWidth",
        cell_height = "cellHeight",
        spacing = "spacing",
        padding = "padding",
        thumb_radius = "thumbRadius",
        /// From one cell to the next.
        step = "step",
        window_width = "windowWidth",
        bubble_width = "bubbleWidth",
        bubble_height = "bubbleHeight",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Badge {
    pub lengths: BadgeLengths,
    pub arrangement: Arrangement,
}

/// The bubble's lengths that the row depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawn {
    pub size_factor: f64,
    pub title_size: f64,
    pub max_bubble_width: f64,
}

impl Badge {
    pub fn new(of: Drawn, symbols: &[Symbol], active: i64, previous: Option<i64>) -> Self {
        let factor = of.size_factor;
        let text_factor = text_factor_of(of.title_size);
        let glyph_size = badge_glyph_size(text_factor, false);
        let cell_height = badge_cell_height(factor, text_factor);
        // Only the width is rounded, because it comes from measured text. With a rounded height the bubble's
        // radius would be short of half of it and the capsule would not close.
        let cell_width = most(cell_height, glyph_size * badge_glyph_units(symbols) + 2.0 * BADGE.cell_horizontal_padding * factor).ceil();
        let spacing = BADGE.spacing * factor;
        let padding = BADGE.padding * factor;
        let row = Row { max_width: of.max_bubble_width, cell_width, spacing, padding };
        let arrangement = Arrangement::new(symbols.len() as i64, active, previous, &row);
        let columns = arrangement.columns;
        let window_width = columns as f64 * cell_width + (columns - 1).max(0) as f64 * spacing;
        let lengths = BadgeLengths {
            factor,
            glyph_size,
            double_glyph_size: badge_glyph_size(text_factor, true),
            cell_width,
            cell_height,
            spacing,
            padding,
            thumb_radius: cell_height / 2.0,
            step: cell_width + spacing,
            window_width,
            bubble_width: window_width + 2.0 * padding,
            bubble_height: cell_height + 2.0 * padding,
        };
        Badge { lengths, arrangement }
    }

    pub fn write(&self) -> Value {
        json!({ "lengths": self.lengths.write(), "arrangement": self.arrangement.write() })
    }
}

pub fn badge_glyph_size(text_factor: f64, is_double: bool) -> f64 {
    if is_double {
        most(BADGE.double_glyph_size * text_factor, BADGE.minimum_double_glyph_size)
    } else {
        most(BADGE.glyph_size * text_factor, BADGE.minimum_glyph_size)
    }
}

/// Never smaller than the glyph in it, so that larger text makes the badge taller and is not cut.
pub fn badge_cell_height(factor: f64, text_factor: f64) -> f64 {
    most(BADGE.cell_height * factor, badge_glyph_size(text_factor, false) * BADGE.glyph_line_factor + BADGE.cell_vertical_padding * factor)
}

pub fn badge_bubble_height(factor: f64, text_factor: f64) -> f64 {
    badge_cell_height(factor, text_factor) + 2.0 * BADGE.padding * factor
}

/// The cells share one width, so the widest content decides. A mark counts: it is never cut, and would
/// be drawn over the next cell.
pub fn badge_glyph_units(symbols: &[Symbol]) -> f64 {
    let units = symbols.iter().map(|symbol| {
        let is_double = symbol.is_double();
        let glyph = if is_double { BADGE.double_glyph_units } else { BADGE.single_glyph_units };
        let mark_scale = if is_double { BADGE.double_glyph_size / BADGE.glyph_size } else { 1.0 };
        if symbol.has_mark { glyph + BADGE.mark_ratio * mark_scale } else { glyph }
    });
    units.reduce(most).unwrap_or(BADGE.single_glyph_units)
}

// The Mark

numbers! {
    /// The lengths of the capsule that holds one glyph.
    Mark {
        factor = "factor",
        glyph_size = "glyphSize",
        mark_size = "markSize",
        bubble_width = "bubbleWidth",
        bubble_height = "bubbleHeight",
    }
}

impl Mark {
    pub fn new(size_factor: f64, title_size: f64, symbol: &Symbol) -> Self {
        let text_factor = text_factor_of(title_size);
        let glyph_size = mark_glyph_size(text_factor);
        Mark {
            factor: size_factor,
            glyph_size,
            mark_size: glyph_size * MARK.mark_ratio,
            bubble_width: most(
                MARK.minimum_width * size_factor,
                glyph_size * mark_content_units(symbol) + 2.0 * MARK.horizontal_padding * size_factor,
            ),
            bubble_height: mark_bubble_height(size_factor, text_factor),
        }
    }
}

pub fn mark_glyph_size(text_factor: f64) -> f64 {
    most(MARK.glyph_size * text_factor, MARK.minimum_glyph_size)
}

/// The line follows the larger of Size and Text, so that larger text is not cut.
pub fn mark_bubble_height(factor: f64, text_factor: f64) -> f64 {
    most(MARK.line_box * factor, MARK.line_box * text_factor) + 2.0 * MARK.vertical_padding * factor
}

/// What the capsule has to hold, in multiples of the glyph size.
pub fn mark_content_units(symbol: &Symbol) -> f64 {
    let glyph = if symbol.is_double() { MARK.double_glyph_units } else { MARK.single_glyph_units };
    if symbol.has_mark { glyph + MARK.mark_ratio + MARK.mark_gap / MARK.glyph_size } else { glyph }
}

// How the cells are arranged

json_choice! {
    pub enum Variant {
        /// Every slot shows and the thumb travels.
        Row = "row",
        /// Three cells show, the thumb stays in the middle and the strip travels.
        Carousel = "carousel",
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    pub slot: i64,
    /// Fractions of the strip, from its leading edge.
    pub x: f64,
    pub y: f64,
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arrangement {
    pub variant: Variant,
    pub columns: i64,
    pub items: Vec<Item>,
    /// None without a previous slot: the thumb fades in where it belongs.
    pub thumb_start_x: Option<f64>,
    pub thumb_end_x: f64,
    /// How many cells a carousel slides, the short way round and with its direction.
    pub strip_travel_cells: i64,
    /// The jump is longer than the strip can show, so its contents cross-fade.
    pub crossfades_content: bool,
}

numbers! {
    Row {
        max_width = "maxWidth",
        cell_width = "cellWidth",
        spacing = "spacing",
        padding = "padding",
    }
}

/// So few slots are a row at any width.
const MAXIMUM_ROW_SLOTS_AT_ANY_WIDTH: i64 = 3;
const CAROUSEL_COLUMNS: i64 = 3;
const CAROUSEL_REACH: i64 = 2;
const CENTRE: f64 = 0.5;

impl Arrangement {
    pub fn new(slots: i64, active: i64, previous: Option<i64>, row: &Row) -> Self {
        let empty = Arrangement {
            variant: Variant::Row,
            columns: 0,
            items: Vec::new(),
            thumb_start_x: None,
            thumb_end_x: CENTRE,
            strip_travel_cells: 0,
            crossfades_content: false,
        };
        if slots <= 0 {
            return empty;
        }
        let active = active.max(0).min(slots - 1);
        let previous = previous.filter(|p| (0..slots).contains(p));
        let row_width = 2.0 * row.padding + slots as f64 * row.cell_width + (slots - 1) as f64 * row.spacing;
        let item = |slot, x, is_active| Item { slot, x, y: CENTRE, is_active };
        if slots <= MAXIMUM_ROW_SLOTS_AT_ANY_WIDTH || row_width <= row.max_width {
            let x = |index: i64| (index as f64 + 0.5) / slots as f64;
            return Arrangement {
                columns: slots,
                items: (0..slots).map(|slot| item(slot, x(slot), slot == active)).collect(),
                thumb_start_x: previous.map(x),
                thumb_end_x: x(active),
                ..empty
            };
        }
        let distance = previous.map_or(0, |previous| shortest_way(previous, active, slots));
        // The outermost two stand outside the window, so that the strip has something to show as it travels.
        let around = |offset: i64| item((active + offset).rem_euclid(slots), (offset as f64 + 1.5) / CAROUSEL_COLUMNS as f64, offset == 0);
        Arrangement {
            variant: Variant::Carousel,
            columns: CAROUSEL_COLUMNS,
            items: (-CAROUSEL_REACH..=CAROUSEL_REACH).map(around).collect(),
            thumb_start_x: previous.map(|_| CENTRE),
            strip_travel_cells: distance.clamp(-CAROUSEL_REACH, CAROUSEL_REACH),
            crossfades_content: distance.abs() > CAROUSEL_REACH,
            ..empty
        }
    }

    pub fn write(&self) -> Value {
        let item = |i: &Item| json!({ "slotIndex": i.slot, "x": Exact(i.x).write(), "y": Exact(i.y).write(), "isActive": i.is_active });
        let mut answer = Writer::default()
            .put("variant", &self.variant)
            .put("columns", &self.columns)
            .put_some("thumbStartX", &self.thumb_start_x.map(Exact))
            .put("thumbEndX", &Exact(self.thumb_end_x))
            .put("stripTravelCells", &self.strip_travel_cells)
            .put("crossfadesContent", &self.crossfades_content);
        answer.0.insert("items".to_owned(), self.items.iter().map(item).collect());
        answer.done()
    }
}

/// Steps from one slot to another around the ring; of two ways as long as each other, the one forward.
fn shortest_way(from: i64, to: i64, slots: i64) -> i64 {
    let forward = (to - from).rem_euclid(slots);
    if forward <= slots - forward { forward } else { forward - slots }
}

// Growing from the Mark into the Badge row

/// Critically damped, with the response of the thumb's own spring, so that the row and the thumb in it
/// move as one.
pub const SPRING_RESPONSE: f64 = 0.24;
/// The spring counts as settled with this fraction of the way left: under half a point on a usual row.
pub const SETTLE_THRESHOLD: f64 = 0.004;
/// Seconds between one glyph and the next one further from the Mark.
pub const STAGGER_DELAY: f64 = 0.03;
pub const REVEAL_DURATION: f64 = 0.18;
/// The size an arriving glyph starts at.
pub const REVEAL_START_SCALE: f64 = 0.92;

numbers! { Size { width = "width", height = "height" } }

/// How far the spring has come, 0 to 1, this many seconds after it started.
pub fn growth_progress(time: f64, response: f64) -> f64 {
    if time > 0.0 {
        let omega = 2.0 * PI / response;
        1.0 - (1.0 + omega * time) * (-omega * time).exp()
    } else {
        0.0
    }
}

/// When the spring counts as settled.
pub fn settle_time(response: f64) -> f64 {
    // (1 + x) e^-x only falls, so halving finds where it reaches the threshold.
    let (mut low, mut high) = (0.0, 50.0);
    for _ in 0..60 {
        let middle: f64 = (low + high) / 2.0;
        if (1.0 + middle) * (-middle).exp() > SETTLE_THRESHOLD { low = middle } else { high = middle }
    }
    high * response / (2.0 * PI)
}

/// How far the glyph this many cells from the Mark's has arrived, 0 to 1. The Mark's own is there already.
pub fn reveal(time: f64, distance: i64) -> f64 {
    if distance <= 0 {
        return 1.0;
    }
    let start = (distance - 1) as f64 * STAGGER_DELAY;
    let remaining = 1.0 - least(most((time - start) / REVEAL_DURATION, 0.0), 1.0);
    1.0 - remaining * remaining * remaining
}

pub fn reveal_scale(reveal: f64) -> f64 {
    REVEAL_START_SCALE + (1.0 - REVEAL_START_SCALE) * reveal
}

pub fn is_growth_finished(time: f64, max_distance: i64) -> bool {
    let last_reveal = if max_distance > 0 { (max_distance - 1) as f64 * STAGGER_DELAY + REVEAL_DURATION } else { 0.0 };
    time >= most(settle_time(SPRING_RESPONSE), last_reveal)
}

/// One moment of the growth, with every glyph up to this many cells from the Mark's.
pub struct Moment {
    pub is_finished: bool,
    pub progress: f64,
    /// How far each has arrived and its scale, by its distance.
    pub arrivals: Vec<(f64, f64)>,
}

pub fn growth_moment(time: f64, max_distance: i64) -> Moment {
    let arrival = |distance| {
        let reveal = reveal(time, distance);
        (reveal, reveal_scale(reveal))
    };
    Moment {
        is_finished: is_growth_finished(time, max_distance),
        progress: growth_progress(time, SPRING_RESPONSE),
        arrivals: (0..=max_distance).map(arrival).collect(),
    }
}

/// Room for either layout, so that growing never resizes or moves the window.
pub fn reserved_size(compact: Size, expanded: Size) -> Size {
    Size { width: most(compact.width, expanded.width), height: most(compact.height, expanded.height) }
}

pub fn pill_size(compact: Size, expanded: Size, progress: f64) -> Size {
    Size {
        width: compact.width + (expanded.width - compact.width) * progress,
        height: compact.height + (expanded.height - compact.height) * progress,
    }
}

/// The pill's lower left corner in the reserved room. It keeps the edge nearest the caret.
pub fn pill_origin(pill: Size, reserved: Size, anchor: Anchor) -> (f64, f64) {
    (0.0, if anchor == Anchor::BottomLeading { 0.0 } else { reserved.height - pill.height })
}

/// How far the row is shifted so that the active glyph starts where the Mark drew it. Both places are
/// measured from the pill's leading edge.
pub fn row_offset(progress: f64, mark_glyph_centre: f64, cell_centre: f64) -> f64 {
    (1.0 - progress) * (mark_glyph_centre - cell_centre)
}

numbers! { Cells { padding = "padding", step = "step", cell_width = "cellWidth" } }

/// The centre of a slot's cell, from the pill's leading edge. None in a carousel, which scrolls and does
/// not grow, and for a slot that is not there.
pub fn cell_centre(variant: Variant, slots: &[i64], cells: Cells, slot: i64) -> Option<f64> {
    let position = slots.iter().position(|s| *s == slot).filter(|_| variant != Variant::Carousel)?;
    Some(cells.padding + position as f64 * cells.step + cells.cell_width / 2.0)
}

// Where the bubble stands. Screen coordinates with y upward.

json_choice! {
    /// The corner of the bubble nearest the caret, which it grows from.
    pub enum Anchor {
        /// Above the caret.
        BottomLeading = "bottomLeading",
        /// Below it, for want of room above.
        TopLeading = "topLeading",
    }
}

numbers! { Rect { x = "x", y = "y", width = "width", height = "height" } }

impl Rect {
    fn max_x(&self) -> f64 {
        self.x + self.width
    }
    fn max_y(&self) -> f64 {
        self.y + self.height
    }
}

/// This far to the right of the caret's centre and above its top.
pub const CARET_OFFSET_X: f64 = 10.0;
pub const CARET_OFFSET_Y: f64 = 18.0;
pub const SCREEN_MARGIN: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub anchor: Anchor,
}

/// A rect with y downward from the top of the primary display as one with y upward from its bottom. Only
/// that display's height converts between them, whichever display the rect is on.
pub fn flipped(rect: Rect, primary_display_height: f64) -> Rect {
    Rect { y: primary_display_height - (rect.y + rect.height), ..rect }
}

/// The low end wins when the bubble is larger than the room between the margins.
fn kept(value: f64, low: f64, high: f64) -> f64 {
    most(least(value, high), low)
}

/// Without a caret the pointer stands in for it. The bubble stays inside the visible part of the screen;
/// its shadow may hang over the edge.
pub fn place(caret: Option<Rect>, pointer: (f64, f64), bubble: Size, visible: Rect) -> Placement {
    let target = caret.unwrap_or(Rect { x: pointer.0, y: pointer.1, width: 0.0, height: 0.0 });
    let x = target.x + target.width / 2.0 + CARET_OFFSET_X;
    let above = target.max_y() + CARET_OFFSET_Y;
    let fits_above = above + bubble.height <= visible.max_y() - SCREEN_MARGIN;
    let y = if fits_above { above } else { target.y - CARET_OFFSET_Y - bubble.height };
    Placement {
        x: kept(x, visible.x + SCREEN_MARGIN, visible.max_x() - SCREEN_MARGIN - bubble.width),
        y: kept(y, visible.y + SCREEN_MARGIN, visible.max_y() - SCREEN_MARGIN - bubble.height),
        anchor: if fits_above { Anchor::BottomLeading } else { Anchor::TopLeading },
    }
}

/// Another size while the bubble shows: it grows from the corner nearest the caret.
pub fn resized(old: Rect, anchor: Anchor, size: Size, visible: Rect) -> Rect {
    let y = if anchor == Anchor::BottomLeading { old.y } else { old.max_y() - size.height };
    Rect {
        x: kept(old.x, visible.x + SCREEN_MARGIN, visible.max_x() - SCREEN_MARGIN - size.width),
        y: kept(y, visible.y + SCREEN_MARGIN, visible.max_y() - SCREEN_MARGIN - size.height),
        width: size.width,
        height: size.height,
    }
}

// Where the caret is, from what stands beside it: many web fields give an empty rect for the caret itself

json_choice! {
    pub enum Beside {
        /// The character before the caret, which stands at its trailing edge.
        Before = "before",
        /// The character after it, which has the caret at its leading edge.
        After = "after",
    }
}

/// The characters to ask about, by their place in the text.
pub fn caret_candidates(caret: i64) -> Vec<(i64, Beside)> {
    let before = (caret > 0).then(|| (caret - 1, Beside::Before));
    before.into_iter().chain([(caret, Beside::After)]).collect()
}

/// A caret as tall as the character, at its edge.
pub fn caret_beside(character: Rect, side: Beside) -> Rect {
    let x = if side == Beside::Before { character.max_x() } else { character.x };
    Rect { x, width: 0.0, ..character }
}

/// What asking about one side gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Lookup {
    Found {
        rect: Rect,
        text: Option<String>,
    },
    /// The text starts or ends here.
    Nothing,
    /// The app did not answer in time.
    Unknown,
}

impl Json for Lookup {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let kind: String = f.need("kind")?;
        Ok(match kind.as_str() {
            "found" => Lookup::Found { rect: f.need("rect")?, text: f.maybe("text")? },
            "none" => Lookup::Nothing,
            "unknown" => Lookup::Unknown,
            _ => return Err(ReadError::new(format!("unknown value \"{kind}\"")).within("kind")),
        })
    }
    fn write(&self) -> Value {
        match self {
            Lookup::Found { rect, text } => {
                Writer::default().put("kind", &"found".to_owned()).put("rect", rect).put_some("text", text).done()
            }
            Lookup::Nothing => json!({ "kind": "none" }),
            Lookup::Unknown => json!({ "kind": "unknown" }),
        }
    }
}

/// None when it cannot be told: text that is unknown or runs from right to left, whose edges may be the
/// other way round; two characters on different lines, where the caret could be at either; a side that is
/// unknown, which could hide such a break.
pub fn caret_between(before: &Lookup, after: &Lookup) -> Option<Rect> {
    let runs_rightward = |text: &Option<String>| text.as_deref().is_some_and(is_left_to_right);
    match (before, after) {
        (Lookup::Found { rect: first, text: first_text }, Lookup::Found { rect: second, text: second_text }) => {
            let line_height = least(first.height, second.height);
            let is_one_line = (first.y - second.y).abs() < line_height / 2.0;
            (runs_rightward(first_text) && runs_rightward(second_text) && is_one_line).then(|| caret_beside(*first, Beside::Before))
        }
        (Lookup::Found { rect, text }, Lookup::Nothing) => runs_rightward(text).then(|| caret_beside(*rect, Beside::Before)),
        (Lookup::Nothing, Lookup::Found { rect, text }) => runs_rightward(text).then(|| caret_beside(*rect, Beside::After)),
        _ => None,
    }
}

/// A taller field holds several lines, and its edge says nothing about where the caret is.
pub const MAXIMUM_FIELD_HEIGHT: f64 = 120.0;
const FIELD_LINE_HEIGHT: f64 = 18.0;

/// A caret at the leading edge of a field of one line. No inset: the bubble stands to the right of the caret
/// already, and a web field's text often starts at its edge.
pub fn caret_in_field(field: Rect) -> Option<Rect> {
    if !(field.width > 0.0 && field.height > 0.0 && field.height <= MAXIMUM_FIELD_HEIGHT) {
        return None;
    }
    let height = least(field.height, FIELD_LINE_HEIGHT);
    Some(Rect { x: field.x, y: field.y + (field.height - height) / 2.0, width: 0.0, height })
}

/// A taller rect is not one line of text.
pub const MAXIMUM_LINE_HEIGHT: f64 = 40.0;

/// The caret from the bounds of an editor's selected text marker range while nothing is selected, for the
/// Chromium and Electron fields whose plain range comes back empty: the caret itself inside text, the box of
/// the line when the line is empty.
pub fn caret_from_marker(bounds: Rect) -> Option<Rect> {
    let is_line = bounds.width >= 0.0 && bounds.height > 0.0 && bounds.height <= MAXIMUM_LINE_HEIGHT;
    is_line.then_some(Rect { width: 0.0, ..bounds })
}

/// Text no longer than this is read to tell whether it is blank.
pub const BLANK_CHECK_MAXIMUM_LENGTH: i64 = 4;

/// Nothing visible in it: an empty Electron editor can say it holds one line break.
pub fn is_blank(text: &str) -> bool {
    text.graphemes(true).all(|character| character.starts_with(char::is_whitespace))
}

/// By its first character. Hebrew, Arabic, Syriac, Thaana, N'Ko and their presentation forms run the other way.
pub fn is_left_to_right(text: &str) -> bool {
    text.chars().next().is_some_and(|c| !matches!(u32::from(c), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF))
}
