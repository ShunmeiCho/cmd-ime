//! The bubble's lengths, its cells, its growth, its place on the screen and the caret it stands by.

use cmdime_core::api::call;
use cmdime_core::layout::*;
use cmdime_core::model::ContentStyle;
use serde_json::{Value, json};

fn ok(name: &str, input: Value) -> Value {
    let mut answer = call(name, &input, None);
    assert!(answer.get("error").is_none(), "{name}: {answer}");
    answer["ok"].take()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn look(archetype: Archetype) -> Look {
    Look { archetype, has_monospaced_detail: false, inset: 9.0, corner_radius: 16.0, tile_corner_radius: None }
}

#[test]
fn a_layout_draws_only_what_it_has_room_for() {
    for archetype in Archetype::ALL {
        let supported = archetype.supported_displays();
        for stored in ContentStyle::ALL {
            let drawn = archetype.effective_display(*stored);
            assert_eq!(drawn, if supported.contains(stored) { *stored } else { supported[0] }, "{archetype:?}");
        }
    }
    assert_eq!(Archetype::Mark.effective_display(ContentStyle::TextOnly), ContentStyle::IconOnly);
    assert_eq!(Archetype::StackedText.effective_display(ContentStyle::IconOnly), ContentStyle::TextOnly);
}

#[test]
fn an_adaptive_theme_is_a_mark_until_switching_goes_on() {
    use Occasion::*;
    assert_eq!(
        [Switched, SwitchedWhileVisible, Peek].map(|o| archetype_for(Archetype::Mark, true, o)),
        [Archetype::Mark, Archetype::Badge, Archetype::Badge]
    );
    for occasion in Occasion::ALL {
        assert_eq!(archetype_for(Archetype::Mark, false, *occasion), Archetype::Mark);
        assert_eq!(archetype_for(Archetype::Switcher, true, *occasion), Archetype::Switcher, "only a mark grows");
    }
    assert!(is_adaptive(Archetype::Mark, true) && !is_adaptive(Archetype::Badge, true) && !is_adaptive(Archetype::Mark, false));
}

#[test]
fn a_size_has_a_floor_and_the_slider_stands_on_whole_steps() {
    assert_eq!(effective_factor(0.1, Archetype::Switcher), 0.90);
    assert_eq!(effective_factor(0.1, Archetype::TileOnly), 0.33);
    assert_eq!(effective_factor(9.0, Archetype::Badge), 1.60);
    assert_eq!(effective_factor(f64::NAN, Archetype::Badge), 1.0);
    assert_eq!(slider_range(Archetype::TileOnly), (0.35, 1.60));
    assert_eq!(slider_range(Archetype::Switcher), (0.90, 1.60));
    assert_eq!(slider_range(Archetype::Mark), (0.70, 1.60));
    assert_eq!(snapped_factor(1.000_000_000_000_000_2), 1.0);
    assert_eq!(snapped_factor(0.984_9), 0.98);
}

#[test]
fn a_size_below_the_slider_is_not_made_larger_by_a_step_down() {
    let tile = Archetype::TileOnly;
    assert_eq!(factor_from_slider(0.35, 0.33, tile), None);
    assert_eq!(factor_from_slider(0.40, 0.33, tile), Some(0.40));
    assert_eq!(factor_from_slider(0.35, 0.80, tile), Some(0.35));
    assert_eq!(factor_from_slider(1.05, 1.0, tile), Some(1.05));
}

#[test]
fn every_length_follows_the_size() {
    for archetype in Archetype::ALL {
        let of = |factor| Metrics::new(factor, 1.0, &look(*archetype));
        let (one, larger) = (of(1.0), of(1.5));
        assert_eq!(one.size_factor, 1.0);
        assert!(close(larger.base_height, one.base_height * 1.5), "{archetype:?}");
        assert!(close(larger.inset, one.inset * 1.5));
        assert!(one.bubble_radius <= one.base_height / 2.0);
        assert!(one.tile_radius <= (if one.tile_side > 0.0 { one.tile_side } else { one.base_height }) / 2.0);
        assert_eq!(one.shadow_margin, 44.0);
        assert_eq!(larger.shadow_margin, 66.0);
    }
}

#[test]
fn the_lengths_of_each_layout_at_its_own_size() {
    let of = |archetype| {
        let m = Metrics::new(1.0, 1.0, &look(archetype));
        (m.tile_side, m.gap, m.trailing_padding, m.title_size, m.detail_size, m.max_bubble_width, m.base_height)
    };
    assert_eq!(of(Archetype::TileTwoLine), (32.0, 10.0, 15.0, 13.0, 11.0, 320.0, 50.0));
    assert_eq!(of(Archetype::TileOnly), (40.0, 10.0, 15.0, 13.0, 11.0, 320.0, 40.0));
    assert_eq!(of(Archetype::LineWithBar), (0.0, 8.0, 13.0, 13.0, 11.0, 320.0, 30.25));
    assert_eq!(of(Archetype::StackedText), (0.0, 10.0, 12.0, 20.0, 10.0, 320.0, 60.0));
    assert_eq!(of(Archetype::Switcher), (0.0, 10.0, 15.0, 13.0, 11.0, 320.0, 56.0));
    assert_eq!(of(Archetype::Badge), (0.0, 10.0, 3.0, 13.0, 11.0, 320.0, 24.0));
    assert_eq!(of(Archetype::Mark), (0.0, 10.0, 7.5, 13.0, 11.0, 320.0, 24.0));
    let monospaced = Look { has_monospaced_detail: true, ..look(Archetype::TileTwoLine) };
    assert_eq!(Metrics::new(1.0, 1.0, &monospaced).detail_size, 10.5);
    assert_eq!(Metrics::new(1.6, 1.0, &look(Archetype::Switcher)).max_bubble_width, 320.0, "a larger switcher has a carousel sooner");
}

#[test]
fn a_tile_is_concentric_unless_the_theme_says_otherwise() {
    let radius = |tile_corner_radius, corner_radius| {
        Metrics::new(1.0, 1.0, &Look { tile_corner_radius, corner_radius, ..look(Archetype::TileTwoLine) }).tile_radius
    };
    assert_eq!(radius(None, 16.0), 7.0);
    assert_eq!(radius(None, 4.0), 3.0);
    assert_eq!(radius(Some(5.0), 16.0), 5.0);
    assert_eq!(radius(Some(20.0), 16.0), 16.0);
}

fn symbol(glyph: &str, has_mark: bool) -> Symbol {
    Symbol { glyph: glyph.into(), has_mark }
}

#[test]
fn the_widest_glyph_decides_the_width_of_every_cell() {
    let units = |symbols: &[Symbol]| badge_glyph_units(symbols);
    assert_eq!(units(&[]), 1.0);
    assert_eq!(units(&[symbol("中", false), symbol("A", false)]), 1.0);
    assert_eq!(units(&[symbol("中", true)]), 1.62);
    assert_eq!(units(&[symbol("A", false), symbol("EN", false)]), 1.55);
    assert_eq!(units(&[symbol("EN", true)]), 1.55 + 0.62 * (10.0 / 13.0));
    assert_eq!(units(&[symbol("e\u{301}", false), symbol("👨\u{200D}👩", false)]), 1.0, "one character a reader sees");
}

#[test]
fn a_badge_is_its_window_and_the_padding() {
    let symbols = [symbol("A", false), symbol("中", false), symbol("あ", false)];
    let of = Drawn { size_factor: 1.0, title_size: 13.0, max_bubble_width: 320.0 };
    let Badge { lengths, arrangement } = Badge::new(of, &symbols, 1, Some(0));
    assert_eq!((lengths.cell_width, lengths.cell_height, lengths.step), (20.0, 18.0, 22.0));
    assert_eq!((lengths.window_width, lengths.bubble_width, lengths.bubble_height), (64.0, 70.0, 24.0));
    assert_eq!((lengths.thumb_radius, lengths.glyph_size, lengths.double_glyph_size), (9.0, 13.0, 10.0));
    assert_eq!((arrangement.variant, arrangement.columns), (Variant::Row, 3));
    let none = Badge::new(of, &[], 0, None);
    assert_eq!((none.lengths.window_width, none.lengths.bubble_width), (0.0, 6.0));
}

#[test]
fn text_is_never_smaller_than_can_be_read_nor_cut() {
    assert_eq!((badge_glyph_size(0.5, false), badge_glyph_size(0.5, true)), (9.0, 7.0));
    assert_eq!((badge_glyph_size(2.0, false), badge_glyph_size(2.0, true)), (26.0, 20.0));
    assert_eq!(badge_cell_height(1.0, 1.0), 18.0);
    assert!(close(badge_cell_height(1.0, 2.0), 33.2));
    assert!(close(badge_bubble_height(1.0, 2.0), 39.2));
    assert_eq!((mark_glyph_size(0.5), mark_glyph_size(1.0)), (9.0, 13.0));
    assert_eq!((mark_bubble_height(1.0, 1.0), mark_bubble_height(1.0, 2.0), mark_bubble_height(2.0, 1.0)), (24.0, 40.0, 48.0));
}

#[test]
fn a_mark_is_as_wide_as_what_it_holds() {
    assert_eq!(mark_content_units(&symbol("中", false)), 1.0);
    assert_eq!(mark_content_units(&symbol("EN", false)), 1.55);
    assert!(close(mark_content_units(&symbol("中", true)), 25.0 / 13.0));
    let one = Mark::new(1.0, 13.0, &symbol("中", false));
    assert_eq!((one.factor, one.glyph_size, one.bubble_width, one.bubble_height), (1.0, 13.0, 28.0, 24.0));
    assert!(close(one.mark_size, 10.0));
    assert!(close(Mark::new(1.0, 13.0, &symbol("中", true)).bubble_width, 40.0));
}

fn arranged(slots: i64, active: i64, previous: Option<i64>, max_width: f64) -> Arrangement {
    Arrangement::new(slots, active, previous, &Row { max_width, cell_width: 60.0, spacing: 2.0, padding: 5.0 })
}

#[test]
fn slots_are_a_row_while_they_fit() {
    let row = arranged(3, 2, Some(0), 10.0);
    assert_eq!((row.variant, row.columns, row.strip_travel_cells, row.crossfades_content), (Variant::Row, 3, 0, false), "three always fit");
    assert_eq!(row.items.iter().map(|i| (i.slot, i.is_active)).collect::<Vec<_>>(), [(0, false), (1, false), (2, true)]);
    assert_eq!((row.thumb_start_x, row.thumb_end_x), (Some(0.5 / 3.0), 2.5 / 3.0));
    assert_eq!(arranged(4, 0, None, 256.0).variant, Variant::Row, "the width counts");
    assert_eq!(arranged(4, 0, None, 255.9).variant, Variant::Carousel);
    assert_eq!(arranged(3, 9, Some(7), 320.0).thumb_end_x, 2.5 / 3.0, "an active slot past the end is the last");
    assert_eq!(arranged(3, 0, Some(7), 320.0).thumb_start_x, None);
    let none = arranged(0, 0, None, 320.0);
    assert_eq!((none.columns, none.items.len(), none.thumb_end_x), (0, 0, 0.5));
}

#[test]
fn a_carousel_travels_the_short_way_round() {
    let six = |active, previous| arranged(6, active, previous, 100.0);
    assert_eq!(six(0, Some(5)).strip_travel_cells, 1);
    assert_eq!(six(5, Some(0)).strip_travel_cells, -1);
    assert_eq!(six(0, None).strip_travel_cells, 0);
    let far = six(3, Some(0));
    assert_eq!((far.strip_travel_cells, far.crossfades_content), (2, true), "of two ways as long the one forward");
    assert_eq!(six(4, Some(0)).strip_travel_cells, -2);
    let strip = six(0, Some(5));
    assert_eq!(strip.items.iter().map(|i| i.slot).collect::<Vec<_>>(), [4, 5, 0, 1, 2]);
    assert_eq!(strip.items.iter().map(|i| i.x).collect::<Vec<_>>(), [-0.5 / 3.0, 0.5 / 3.0, 0.5, 2.5 / 3.0, 3.5 / 3.0]);
    assert_eq!((strip.columns, strip.thumb_start_x, strip.thumb_end_x), (3, Some(0.5), 0.5));
}

#[test]
fn the_growth_starts_at_nothing_and_settles() {
    let end = settle_time(SPRING_RESPONSE);
    assert_eq!((growth_progress(0.0, SPRING_RESPONSE), growth_progress(-1.0, SPRING_RESPONSE)), (0.0, 0.0));
    assert!(close(growth_progress(end, SPRING_RESPONSE), 1.0 - SETTLE_THRESHOLD));
    assert!((0..100).all(|n| growth_progress(f64::from(n) / 100.0, 0.24) <= growth_progress(f64::from(n + 1) / 100.0, 0.24)));
    assert!(close(settle_time(0.48), 2.0 * end));
    assert!(!is_growth_finished(end - 1e-6, 0) && is_growth_finished(end + 1e-6, 0));
    let last = 9.0 * STAGGER_DELAY + REVEAL_DURATION;
    assert!(!is_growth_finished(last - 1e-6, 10) && is_growth_finished(last + 1e-6, 10), "the furthest glyph is waited for");
}

#[test]
fn glyphs_arrive_one_after_another() {
    assert_eq!((reveal(0.0, 0), reveal(0.0, -3), reveal(0.0, 1)), (1.0, 1.0, 0.0));
    assert_eq!(reveal(REVEAL_DURATION, 1), 1.0);
    assert!(close(reveal(0.09, 1), 0.875));
    assert!(reveal(0.09, 2) < reveal(0.09, 1));
    assert_eq!((reveal_scale(0.0), reveal_scale(1.0)), (0.92, 1.0));
}

#[test]
fn a_moment_is_what_its_parts_say() {
    for time in [-0.1, 0.0, 0.05, 0.2, 0.5] {
        let moment = growth_moment(time, 3);
        assert_eq!((moment.is_finished, moment.progress), (is_growth_finished(time, 3), growth_progress(time, SPRING_RESPONSE)));
        assert_eq!(moment.arrivals, [0, 1, 2, 3].map(|d| (reveal(time, d), reveal_scale(reveal(time, d)))));
    }
    assert!(growth_moment(0.1, -1).arrivals.is_empty());
}

#[test]
fn a_pill_comes_with_its_corner_for_either_anchor() {
    let sizes = json!({ "compact": { "width": 28.5, "height": 26.0 }, "expanded": { "width": 74.0, "height": 24.0 }, "progress": 0.5 });
    let both = ok("layout.pill", sizes.clone());
    assert_eq!(both, json!({ "width": 51.25, "height": 25.0, "x": 0.0, "bottomLeading": 0.0, "topLeading": 1.0 }));
    let pill = ok("layout.pillSize", sizes.clone());
    assert_eq!((&pill["width"], &pill["height"]), (&both["width"], &both["height"]));
    let reserved = ok("layout.reservedSize", sizes);
    for anchor in ["bottomLeading", "topLeading"] {
        let corner = ok("layout.pillOrigin", json!({ "pill": pill, "reserved": reserved, "anchor": anchor }));
        assert_eq!((&corner["x"], &corner["y"]), (&both["x"], &both[anchor]), "{anchor}");
    }
}

#[test]
fn the_pill_grows_between_two_sizes_from_the_corner_at_the_caret() {
    let (mark, row) = (Size { width: 28.0, height: 24.0 }, Size { width: 70.0, height: 22.0 });
    let reserved = reserved_size(mark, row);
    assert_eq!(reserved, Size { width: 70.0, height: 24.0 });
    assert_eq!((pill_size(mark, row, 0.0), pill_size(mark, row, 1.0)), (mark, row));
    assert_eq!(pill_size(mark, row, 0.5), Size { width: 49.0, height: 23.0 });
    assert_eq!(pill_origin(row, reserved, Anchor::BottomLeading), (0.0, 0.0));
    assert_eq!(pill_origin(row, reserved, Anchor::TopLeading), (0.0, 2.0));
    assert_eq!((row_offset(0.0, 14.0, 35.0), row_offset(1.0, 14.0, 35.0)), (-21.0, 0.0));
}

#[test]
fn a_cell_has_a_centre_in_a_row_only() {
    let cells = Cells { padding: 3.0, step: 22.0, cell_width: 20.0 };
    assert_eq!(cell_centre(Variant::Row, &[0, 1, 2], cells, 1), Some(35.0));
    assert_eq!(cell_centre(Variant::Row, &[0, 1, 2], cells, 7), None);
    assert_eq!(cell_centre(Variant::Carousel, &[0, 1, 2], cells, 1), None);
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect { x, y, width, height }
}

#[test]
fn the_bubble_stands_above_the_caret_or_else_below() {
    let screen = rect(0.0, 0.0, 1000.0, 800.0);
    let bubble = Size { width: 100.0, height: 40.0 };
    let at = |caret, pointer| place(caret, pointer, bubble, screen);
    assert_eq!(at(Some(rect(200.0, 300.0, 2.0, 20.0)), (0.0, 0.0)), Placement { x: 211.0, y: 338.0, anchor: Anchor::BottomLeading });
    assert_eq!(at(Some(rect(200.0, 740.0, 0.0, 20.0)), (0.0, 0.0)), Placement { x: 210.0, y: 682.0, anchor: Anchor::TopLeading });
    assert_eq!(at(None, (500.0, 400.0)), Placement { x: 510.0, y: 418.0, anchor: Anchor::BottomLeading });
    assert_eq!(at(Some(rect(990.0, 300.0, 0.0, 20.0)), (0.0, 0.0)).x, 892.0, "kept on the screen");
    let wide = place(None, (500.0, 400.0), Size { width: 2000.0, height: 40.0 }, screen);
    assert_eq!(wide.x, 8.0, "the leading margin wins");
    assert_eq!(place(None, (500.0, 734.0), bubble, screen).anchor, Anchor::BottomLeading, "it may touch the margin");
}

#[test]
fn another_size_grows_from_the_corner_at_the_caret() {
    let screen = rect(0.0, 0.0, 1000.0, 800.0);
    let (old, size) = (rect(100.0, 200.0, 50.0, 40.0), Size { width: 80.0, height: 60.0 });
    assert_eq!(resized(old, Anchor::BottomLeading, size, screen), rect(100.0, 200.0, 80.0, 60.0));
    assert_eq!(resized(old, Anchor::TopLeading, size, screen), rect(100.0, 180.0, 80.0, 60.0));
    assert_eq!(resized(rect(950.0, 200.0, 50.0, 40.0), Anchor::BottomLeading, size, screen).x, 912.0);
}

#[test]
fn a_rect_is_flipped_by_the_primary_display() {
    assert_eq!(flipped(rect(-300.0, 100.0, 5.0, 20.0), 900.0), rect(-300.0, 780.0, 5.0, 20.0));
    assert_eq!(flipped(rect(0.0, -500.0, 5.0, 20.0), 900.0).y, 1380.0, "a display above it");
}

fn found(rect: Rect, text: &str) -> Lookup {
    Lookup::Found { rect, text: Some(text.to_owned()) }
}

#[test]
fn a_caret_stands_between_its_neighbours() {
    assert_eq!(caret_candidates(0), [(0, Beside::After)]);
    assert_eq!(caret_candidates(5), [(4, Beside::Before), (5, Beside::After)]);
    let (left, right) = (rect(10.0, 20.0, 8.0, 16.0), rect(18.0, 20.0, 8.0, 16.0));
    assert_eq!(caret_beside(left, Beside::Before), rect(18.0, 20.0, 0.0, 16.0));
    assert_eq!(caret_beside(right, Beside::After), rect(18.0, 20.0, 0.0, 16.0));
    let caret = Some(rect(18.0, 20.0, 0.0, 16.0));
    assert_eq!(caret_between(&found(left, "a"), &found(right, "b")), caret);
    assert_eq!(caret_between(&found(left, "a"), &Lookup::Nothing), caret);
    assert_eq!(caret_between(&Lookup::Nothing, &found(right, "b")), caret);
    assert_eq!(caret_between(&found(left, "a"), &Lookup::Unknown), None);
    assert_eq!(caret_between(&Lookup::Nothing, &Lookup::Nothing), None);
    let next_line = rect(0.0, 28.0, 8.0, 16.0);
    assert_eq!(caret_between(&found(left, "a"), &found(next_line, "b")), None, "half a line apart");
    assert_eq!(caret_between(&found(left, "א"), &Lookup::Nothing), None);
    assert_eq!(caret_between(&found(left, "a"), &found(right, "ع")), None);
    assert_eq!(caret_between(&Lookup::Found { rect: left, text: None }, &Lookup::Nothing), None);
    assert_eq!(caret_between(&found(left, ""), &Lookup::Nothing), None);
}

#[test]
fn a_caret_from_a_field_or_a_marker_is_one_line_tall() {
    assert_eq!(caret_in_field(rect(10.0, 20.0, 300.0, 40.0)), Some(rect(10.0, 31.0, 0.0, 18.0)));
    assert_eq!(caret_in_field(rect(10.0, 20.0, 300.0, 12.0)), Some(rect(10.0, 20.0, 0.0, 12.0)));
    assert_eq!(caret_in_field(rect(10.0, 20.0, 300.0, 120.0)).map(|r| r.y), Some(71.0));
    assert_eq!(caret_in_field(rect(10.0, 20.0, 300.0, 120.5)), None);
    assert_eq!(caret_in_field(rect(10.0, 20.0, 0.0, 40.0)), None);
    assert_eq!(caret_from_marker(rect(10.0, 20.0, 0.0, 40.0)), Some(rect(10.0, 20.0, 0.0, 40.0)));
    assert_eq!(caret_from_marker(rect(10.0, 20.0, 600.0, 20.0)), Some(rect(10.0, 20.0, 0.0, 20.0)));
    assert_eq!(caret_from_marker(rect(10.0, 20.0, 0.0, 41.0)), None);
    assert_eq!(caret_from_marker(rect(0.0, 0.0, 0.0, 0.0)), None);
    assert_eq!(caret_from_marker(rect(0.0, 0.0, -1.0, 20.0)), None);
}

#[test]
fn blank_text_has_nothing_to_see_in_it() {
    for (text, blank) in [("", true), ("\n", true), (" \t\u{3000}\r\n", true), ("a", false), ("\u{200B}", false), (" \u{301}", true)] {
        assert_eq!(is_blank(text), blank, "{text:?}");
    }
    assert_eq!(ok("layout.isBlank", json!({})), json!(false), "unknown text is not blank");
    assert!(is_left_to_right("a") && is_left_to_right("中") && !is_left_to_right("") && !is_left_to_right("\u{FEFF}a"));
}

#[test]
fn numbers_cross_to_the_last_bit() {
    let third: f64 = 1.0 / 3.0;
    let flip = |y: Value| {
        ok("layout.fromAccessibility", json!({ "rect": { "x": third, "y": y, "width": 0, "height": 0 }, "primaryDisplayHeight": 0 }))
    };
    let answer = flip(json!(third));
    assert_eq!(answer["x"].as_f64().map(f64::to_bits), Some(third.to_bits()));
    assert_eq!(answer["y"].as_f64().map(f64::to_bits), Some((-third).to_bits()));
    assert_eq!(flip(json!("nan"))["y"], json!("nan"));
    assert_eq!(flip(json!("inf"))["y"], json!("-inf"));
    let offset = ok("layout.rowOffset", json!({ "progress": 0, "markGlyphCenter": "-inf", "cellCenter": 0 }));
    assert_eq!(offset, json!("-inf"));
    assert_eq!(call("layout.settleTime", &json!({ "response": "soon" }), None)["error"], json!("unreadableInput"));
}

/// Which one is left when a number is no number is the older program's answer too.
#[test]
fn a_number_that_is_none_does_not_stop_the_bubble() {
    let nan = f64::NAN;
    let placement = place(Some(rect(nan, 10.0, 0.0, 20.0)), (0.0, 0.0), Size { width: 10.0, height: 10.0 }, rect(0.0, 0.0, 100.0, 100.0));
    assert!(placement.x.is_nan() && placement.y == 48.0);
    assert_eq!(caret_in_field(rect(0.0, 0.0, nan, 20.0)), None);
    assert_eq!(growth_progress(nan, SPRING_RESPONSE), 0.0);
    assert!(!is_growth_finished(nan, 2));
}
