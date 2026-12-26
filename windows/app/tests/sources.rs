mod common;

use cmdime_core::matcher;
use cmdime_core::model::InputSource;
use common::*;
use winime::plan::{listing_text, plan};
use winime::sources::{Listing, PINYIN, US, badge, layout_of_method, name_of};
use winime::watchdog::Watchdog;
use winime::worker::Input;
use winime::{settings, shared};

/// Taps both keys and says what was asked for.
fn asked_with(listing: Listing) -> (Vec<u32>, Vec<String>) {
    let mut program = Program::with(&settings_of(|_| {}), listing);
    program.tap(LEFT_CTRL).wait(1.0).tap(RIGHT_CTRL).wait(1.0);
    (program.asked().into_iter().map(|(_, layout)| layout).collect(), program.problems())
}

fn with_wubi() -> Listing {
    let mut listing = sources();
    listing.push(source(WUBI, "Microsoft Wubi", "zh-Hans-CN", CHINESE));
    Ok(listing)
}

#[test]
fn a_layout_two_enabled_sources_share_is_not_bound() {
    let (asked, problems) = asked_with(with_wubi());
    assert_eq!(asked, [ENGLISH], "the other key works");
    let expected = "slot Chinese (right Ctrl): ambiguous: Microsoft Pinyin and Microsoft Wubi share the layout 0x08040804, \
                    and a switch could select any";
    assert_eq!(problems, [expected]);
    assert_eq!(name_of(CHINESE, &with_wubi()), "0x08040804, several input methods");

    let mut turned_off = with_wubi().unwrap();
    turned_off[2].is_enabled = false;
    assert_eq!(asked_with(Ok(turned_off)), (vec![ENGLISH, CHINESE], vec![]));
}

#[test]
fn a_source_that_is_not_there_is_not_replaced_by_another_one_of_its_language() {
    let mut wubi_alone = with_wubi().unwrap();
    wubi_alone[1].is_enabled = false;
    let (asked, problems) = asked_with(Ok(wubi_alone.clone()));
    assert_eq!(
        (asked, problems),
        (vec![ENGLISH], vec!["slot Chinese (right Ctrl): Microsoft Pinyin is not enabled in Windows".into()])
    );
    assert_eq!(name_of(CHINESE, &Ok(wubi_alone.clone())), "Microsoft Wubi");
    wubi_alone.remove(1);
    let (asked, problems) = asked_with(Ok(wubi_alone));
    assert_eq!(
        (asked, problems),
        (vec![ENGLISH], vec![format!("slot Chinese (right Ctrl): {PINYIN} is not enabled in Windows")])
    );
}

#[test]
fn a_source_without_a_layout_is_not_bound() {
    let mut listing = sources();
    listing[1].layout = None;
    let (asked, problems) = asked_with(Ok(listing));
    assert_eq!(asked, [ENGLISH]);
    assert_eq!(problems, ["slot Chinese (right Ctrl): Microsoft Pinyin does not say on which layout it runs"]);
}

#[test]
fn an_input_method_runs_on_the_layout_of_its_language_unless_it_names_one() {
    let loaded = [ENGLISH, 0x0409_0804, CHINESE];
    assert_eq!(layout_of_method(None, 0x0804, &loaded), Some(CHINESE));
    assert_eq!(layout_of_method(None, 0x0411, &loaded), None, "no such layout is loaded");
    assert_eq!(layout_of_method(Some(0xe001_0411), 0x0411, &loaded), Some(0xe001_0411));
}

#[test]
fn nothing_is_bound_while_the_sources_cannot_be_listed() {
    let mut program = Program::with(&settings_of(|_| {}), Err("out of memory".into()));
    program.tap(LEFT_CTRL).tap(RIGHT_CTRL).wait(1.0);
    assert_eq!(program.asked(), []);
    assert_eq!(program.problems().len(), 2);
    program.send(Input::Sources(Ok(sources()))).tap(RIGHT_CTRL).wait(1.0);
    assert_eq!((program.asked(), program.problems()), (vec![(NOTEPAD, CHINESE)], vec![]));
}

#[test]
fn a_source_added_while_the_program_runs_is_noticed() {
    let mut program = Program::new();
    program.send(Input::Sources(with_wubi())).tap(RIGHT_CTRL).wait(1.0);
    assert_eq!(program.asked(), []);
}

#[test]
fn an_id_counts_as_it_is_written_just_as_in_the_core() {
    let with_ids = |ids: &[&str]| {
        let file = settings_of(|file| file["inputSources"]["chinese"]["preferredIDs"] = ids.into());
        let mut program = Program::with(&file, Ok(sources()));
        program.tap(RIGHT_CTRL).wait(1.0);
        (program.asked(), program.problems())
    };
    let lower = PINYIN.to_lowercase();
    let why = format!("slot Chinese (right Ctrl): the id of Microsoft Pinyin has to be written {PINYIN}");
    assert_eq!(with_ids(&[&lower]), (vec![], vec![why]));
    let (config, _) = shared::read(settings_of(|_| {}).as_bytes()).unwrap();
    let known = InputSource { id: PINYIN.into(), name: "Pinyin".into(), languages: vec![], is_selectable: true };
    let us = InputSource { id: US.into(), ..known.clone() };
    let mut lowered = config.clone();
    lowered.input_sources.get_mut("chinese").unwrap().preferred_ids = vec![lower.clone(), US.into()];
    assert_eq!(matcher::best(&"chinese".into(), &[known, us], &lowered).unwrap().id, US, "the core takes the second");
    assert_eq!(with_ids(&[&lower, US]), (vec![(NOTEPAD, ENGLISH)], vec![]));
}

#[test]
fn a_list_says_what_every_source_is_for() {
    let config = settings::first();
    let text = |listing: &Listing| listing_text(&plan(&config, listing), listing);
    let expected =
        format!("0x04090409  US  0409:00000409  slot english\n0x08040804  Microsoft Pinyin  {PINYIN}  slot chinese\n");
    assert_eq!(text(&Ok(sources())), expected);
    let ambiguous = text(&with_wubi());
    let line = |name: &str| ambiguous.lines().find(|line| line.contains(name)).unwrap().to_owned();
    assert!(line(WUBI).contains("ambiguous") && line(PINYIN).contains("ambiguous"), "{ambiguous}");
    assert!(!ambiguous.contains("slot chinese"));
    assert_eq!(text(&Err("no".into())), "the input sources could not be listed: no\n");
}

#[test]
fn a_badge_names_the_language() {
    let badges: Vec<String> = ["en-US", "zh-Hans-CN", "ja", "ko-KR", "ru-RU", ""].map(badge).to_vec();
    assert_eq!(badges, ["EN", "中", "あ", "한", "RU", "?"]);
}

#[test]
fn a_hook_that_misses_keys_is_dead() {
    let mut watchdog = Watchdog::default();
    // The time in seconds, and when each of the two last saw a key in milliseconds.
    let mut look = |now, hook, observer| watchdog.look(now, hook, observer);
    assert!(!look(0.0, 1, 0));
    assert!(!look(5.2, 5_000, 4_920), "the other one has yet to hear of the last key");
    assert!(!look(5.4, 5_000, 5_016), "now it has: the same key");
    assert!(!look(60.0, 5_000, 5_016), "and nobody typed since");
    assert!(!look(61.1, 5_000, 61_000), "the hook may be a moment behind");
    assert!(!look(61.4, 61_300, 61_000), "it has caught up");
    assert!(!look(90.1, 61_300, 90_000));
    assert!(!look(91.0, 61_300, 90_500));
    assert!(look(91.2, 61_300, 90_500));
    assert!(!look(99.0, 61_300, 90_500), "said once");
    assert!(!look(100.1, 61_300, 100_000));
    assert!(look(101.2, 61_300, 100_000), "and again when it misses more");
}

#[test]
fn a_hook_that_misses_only_the_release_is_dead() {
    let mut watchdog = Watchdog::default();
    assert!(!watchdog.look(1.2, 1_000, 1_060));
    assert!(watchdog.look(2.3, 1_000, 1_060));
}

#[test]
fn a_month_without_a_key_does_not_hide_the_next_one() {
    const MONTH: u64 = 30 * 24 * 60 * 60 * 1_000;
    let mut watchdog = Watchdog::default();
    assert!(!watchdog.look(0.0, 1_000, 1_000));
    assert!(!watchdog.look(1.0, 1_000, MONTH));
    assert!(watchdog.look(2.1, 1_000, MONTH));
}

#[test]
fn keys_for_a_window_with_more_rights_are_not_missed() {
    let mut watchdog = Watchdog::default();
    watchdog.excuse(10_200);
    assert!(!watchdog.look(10.2, 1_000, 10_000));
    // It was in front between two looks only, and left at 12.0 seconds.
    watchdog.excuse(12_000);
    assert!(!watchdog.look(12.2, 1_000, 11_900));
    assert!(!watchdog.look(14.0, 1_000, 11_900), "it was typed before that window left");
    assert!(!watchdog.look(15.1, 1_000, 15_000));
    assert!(watchdog.look(16.2, 1_000, 15_000));
}
