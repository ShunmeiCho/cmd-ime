mod common;

use std::cell::Cell;

use cmdime_core::matcher;
use cmdime_core::model::InputSource;
use common::*;
use winime::plan::{listing_text, plan};
use winime::queue::Queue;
use winime::sources::{Listing, PINYIN, US, badge, layout_of_method, name_of};
use winime::watchdog::Watchdog;
use winime::worker::{Input, hand_over};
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
fn a_new_list_counts_for_every_key_that_is_taken_after_it_came() {
    // The list with a second Chinese source comes once so many of the two keys were handled. The second one waited there
    // already or comes right after the list.
    for (handled, is_waiting, expected) in [(0, true, 0), (1, true, 0), (1, false, 0), (2, true, 1)] {
        let (queue, count) = (Queue::new(), Cell::new(0));
        let mut program = Program::new();
        let [down, up] = [true, false].map(|is_down| program.happens(RIGHT_CTRL, is_down));
        queue.put(down, 1_000_000);
        if is_waiting {
            queue.put(up, 1_060_000);
        }
        program.wait(0.06);
        let mut list = Some(Input::Sources(with_wubi()));
        let mut others = || {
            let list = list.take_if(|_| count.get() >= handled)?;
            if !is_waiting {
                queue.put(up, 1_060_000);
            }
            Some(list)
        };
        for _ in 0..2 {
            hand_over(&mut others, &queue, |input| {
                count.set(count.get() + i32::from(matches!(input, Input::Seen { .. })));
                program.send(input);
            });
        }
        assert_eq!((count.get(), program.problems().len()), (2, 1), "both keys and the list came");
        assert_eq!(program.wait(1.0).asked().len(), expected, "after {handled} keys, the second waiting: {is_waiting}");
    }
}

#[test]
fn a_list_and_then_a_key_that_come_while_the_worker_looks_are_taken_in_that_order() {
    let queue = Queue::new();
    let mut program = Program::new();
    program.press(RIGHT_CTRL).wait(0.06);
    let up = program.happens(RIGHT_CTRL, false);
    let (mut has_come, mut list) = (false, Some(Input::Sources(with_wubi())));
    let mut others = || {
        if has_come {
            return list.take();
        }
        // The worker finds nothing, and right then both come.
        has_come = true;
        queue.put(up, 1_060_000);
        None
    };
    for _ in 0..2 {
        hand_over(&mut others, &queue, |input| _ = program.send(input));
    }
    assert_eq!((program.asked(), program.problems().len()), (vec![], 1));
}

#[test]
fn a_source_that_was_taken_away_is_named_in_the_log_and_not_on_the_screen() {
    let mut program = Program::new();
    program.send(Input::Sources(Ok(vec![sources().remove(0)]))).tap(RIGHT_CTRL).wait(3.0);
    assert_eq!((program.asked(), program.shown()), (vec![], vec![]));
    let why = format!("off: slot Chinese (right Ctrl): {PINYIN} is not enabled in Windows");
    assert!(program.logged().contains(&why.as_str()), "{:?}", program.logged());
}

#[test]
fn an_id_counts_as_it_is_written_just_as_in_the_core() {
    let with_ids = |ids: &[&str]| {
        let file = settings_of(|file| file["inputSources"]["chinese"]["windowsPreferredIDs"] = ids.into());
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
fn a_hook_that_misses_only_the_release_is_found_at_the_next_key() {
    let mut watchdog = Watchdog::default();
    for now in [1.2, 2.3, 3600.0] {
        assert!(!watchdog.look(now, 1_000, 1_100), "nothing was pressed since");
    }
    assert!(!watchdog.look(3600.3, 1_000, 3_600_100));
    assert!(watchdog.look(3601.4, 1_000, 3_600_100));
}

#[test]
fn a_hook_that_sees_keys_is_alive_however_far_the_two_are_apart() {
    for apart in [64, 1_000] {
        let mut watchdog = Watchdog::default();
        for key in 0..40 {
            let at = 1_000 + key * 250;
            assert!(!watchdog.look((at + apart + 10) as f64 / 1e3, at, at + apart), "{apart} ms");
        }
    }
    let mut watchdog = Watchdog::default();
    for now in [1.1, 2.0, 3.0] {
        assert!(!watchdog.look(now, 1_000, 1_064), "and nobody types any more");
    }
}

#[test]
fn a_dead_hook_is_found_a_second_and_a_half_after_the_first_key_it_missed() {
    // The hook saw its last key at 10.0 seconds. The interface looks every 250 ms.
    let found_after = |missed: &[u64], first_look: u64| {
        let mut watchdog = Watchdog::default();
        let mut looks = (0..60).map(|look| 10_000 + first_look + look * 250);
        let found = looks.find(|now| {
            let observer = missed.iter().copied().filter(|at| at <= now).max().unwrap_or(10_000);
            watchdog.look(*now as f64 / 1e3, 10_000, observer)
        });
        found.map(|now| now - missed[0])
    };
    for first_look in [0, 1, 90, 249] {
        for gap in [60, 250, 1_100] {
            let typed: Vec<u64> = (0..40).map(|key| 10_201 + key * gap).collect();
            let after = found_after(&typed, first_look).unwrap();
            assert!((1_000..=1_500).contains(&after), "{after} ms, a key every {gap} ms");
        }
        assert!(found_after(&[10_201], first_look).is_some_and(|after| after <= 1_500), "a single key is enough");
        assert_eq!(found_after(&[10_200], first_look), None, "it may be the one that the hook saw");
    }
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

#[test]
fn a_key_that_is_missed_is_found_within_two_seconds_whenever_a_window_with_more_rights_comes() {
    // The hook sees its last key, one goes by, and then that window comes, is typed in or not, and leaves. The interface
    // looks every 250 ms, and before and after another window comes in front.
    let found_at = |hook: u64, missed: Option<u64>, comes: u64, leaves: u64, typing: bool| {
        let mut watchdog = Watchdog::default();
        let mut looks: Vec<u64> = (40..240).map(|look| look * 250).chain([comes, leaves]).collect();
        looks.sort_unstable();
        looks.into_iter().find(|now| {
            let hook = if *now < hook { 9_000 } else { hook };
            let missed = missed.filter(|missed| missed <= now).unwrap_or(0);
            let above = if typing && *now > comes + 100 { leaves.min(*now) - 10 } else { 0 };
            if comes < *now && *now <= leaves {
                watchdog.excuse(*now);
            }
            watchdog.look(*now as f64 / 1e3, hook, hook.max(missed).max(above))
        })
    };
    for hook in (10_001..10_251).step_by(15) {
        for (comes, stays) in (1..1_300).step_by(33).flat_map(|comes| [(comes, 30), (comes, 480), (comes, 30_000)]) {
            for typing in [false, true] {
                for apart in [201, 208, 260, 700, 1_500] {
                    let (missed, comes) = (hook + apart, hook + apart + comes);
                    let after = found_at(hook, Some(missed), comes, comes + stays, typing).map(|at| at - missed);
                    let case = (hook, missed, comes, stays, typing);
                    assert!(after.is_some_and(|after| after <= 2_000), "{after:?}: {case:?}");
                }
                assert_eq!(
                    found_at(hook, None, hook + comes, hook + comes + stays, typing),
                    None,
                    "nothing was missed"
                );
            }
        }
    }
}

#[test]
fn a_window_with_more_rights_does_not_excuse_what_was_missed_before_it_came() {
    let mut watchdog = Watchdog::default();
    assert!(!watchdog.look(10.0, 9_000, 9_000));
    assert!(!watchdog.look(10.25, 9_000, 10_230), "missed, with an ordinary window in front");
    // That window is in front from now on, and somebody types there.
    for (now, observer) in [(10_500, 10_230), (10_750, 10_700), (11_000, 10_900)] {
        watchdog.excuse(now);
        assert!(!watchdog.look(now as f64 / 1e3, 9_000, observer));
    }
    watchdog.excuse(11_250);
    assert!(watchdog.look(11.25, 9_000, 11_200), "a second after it was noticed");
    for now in [11_500, 13_000] {
        watchdog.excuse(now);
        assert!(!watchdog.look(now as f64 / 1e3, 11_300, now - 50), "the new hook misses only what is typed there");
    }
}
