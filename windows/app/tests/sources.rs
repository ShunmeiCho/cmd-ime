mod common;

use std::cell::Cell;

use cmdime_core::matcher;
use cmdime_core::model::InputSource;
use common::*;
use winime::plan::{listing_text, plan};
use winime::queue::Queue;
use winime::sources::{Listing, PINYIN, US, badge, layout_of_method, name_of};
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
