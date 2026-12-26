mod common;

use cmdime_core::gesture::{EventKind, flags, modifier_key};
use cmdime_core::shortcut::ONE_SHOT_NAMES;
use common::*;
use winime::keys::{Key, Keyboard, MODIFIER_KEYS, code_of, name_of, virtual_key_of};
use winime::queue::{Queue, Seen};
use winime::worker::Input;

#[test]
fn the_table_reads_the_same_in_both_directions() {
    for (virtual_key, code, name) in MODIFIER_KEYS {
        assert_eq!(code_of(virtual_key), Some(code));
        assert_eq!(virtual_key_of(code), Some(virtual_key));
        assert_eq!(name_of(code), Some(name));
    }
    assert_eq!((code_of(LETTER), virtual_key_of(8), name_of(8)), (None, None, None));
}

#[test]
fn every_modifier_the_core_can_tap_is_in_the_table_on_the_side_its_name_says() {
    for (_, code, name) in ONE_SHOT_NAMES {
        let (_, side) = modifier_key(*code).unwrap();
        assert!(name_of(*code).unwrap().starts_with(side.text()), "{name} is {:?}", name_of(*code));
    }
}

#[test]
fn only_modifiers_can_be_told_apart() {
    assert_eq!(Key::of(LEFT_CTRL), Key::Modifier(59));
    assert_eq!(Key::of(LETTER), Key::Another);
    assert_eq!(Key::of(0x14), Key::Another, "Caps Lock is on or off, not held");
}

#[test]
fn events_say_what_is_held_and_on_which_side() {
    let mut keyboard = Keyboard::default();
    let mut event = |key, is_down| keyboard.event(Key::of(key), is_down, 1.0, 1.0);
    let down = event(RIGHT_CTRL, true).unwrap();
    assert_eq!((down.kind, down.key_code, down.flags), (EventKind::FlagsChanged, 62, flags::CONTROL | 0x2000));
    assert_eq!(event(RIGHT_CTRL, true), None, "Windows repeats a modifier that is held");
    let letter = event(LETTER, true).unwrap();
    assert_eq!((letter.kind, letter.flags), (EventKind::KeyDown, flags::CONTROL | 0x2000));
    assert_eq!(event(RIGHT_CTRL, false).unwrap().flags, 0);
}

#[test]
fn a_tap_of_each_key_selects_its_source() {
    let mut program = Program::new();
    program.tap(RIGHT_CTRL).wait(1.0).tap(LEFT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE), (NOTEPAD, ENGLISH)]);
}

/// Everything here ends with the key let go. How often did that switch?
fn requests(play: impl FnOnce(&mut Program)) -> usize {
    let mut program = Program::new();
    play(&mut program);
    program.wait(3.0);
    program.asked().len()
}

#[test]
fn what_is_no_tap_does_nothing() {
    let held = |seconds: f64| {
        move |program: &mut Program| {
            program.press(RIGHT_CTRL).wait(0.5);
            for _ in 0..(((seconds - 0.5) / 0.033) as usize) {
                program.press(RIGHT_CTRL).wait(0.033);
            }
            program.release(RIGHT_CTRL);
        }
    };
    assert_eq!(requests(held(3.0)), 0, "held for three seconds, repeats and all");
    assert_eq!(requests(held(0.7)), 1, "held for a moment");
    let chord = |program: &mut Program| {
        program.press(RIGHT_CTRL).wait(0.1).press(LETTER).wait(0.05).release(LETTER);
        program.press(RIGHT_CTRL).wait(0.05).release(RIGHT_CTRL);
    };
    assert_eq!(requests(chord), 0, "Ctrl and C, with a repeat of Ctrl after the C");
    let shift = |program: &mut Program| {
        program.press(RIGHT_CTRL).wait(0.05).tap(LEFT_SHIFT).wait(0.05).release(RIGHT_CTRL);
    };
    assert_eq!(requests(shift), 0, "Ctrl and Shift");
    let alt_gr = |program: &mut Program| {
        program.press(LEFT_CTRL).press(RIGHT_ALT).wait(0.05).release(LEFT_CTRL).release(RIGHT_ALT);
    };
    assert_eq!(requests(alt_gr), 0, "AltGr, which Windows reports as left Ctrl and right Alt");
}

#[test]
fn a_click_or_scrolling_in_between_is_no_tap() {
    for seen in [Seen::Click, Seen::Scroll] {
        let pointer = |program: &mut Program| {
            program.press(RIGHT_CTRL).wait(0.05).send(Input::Seen { seen, happened_at: 0.0 }).release(RIGHT_CTRL);
        };
        assert_eq!(requests(pointer), 0, "{seen:?}");
        let before = |program: &mut Program| {
            program.send(Input::Seen { seen, happened_at: 0.0 }).tap(RIGHT_CTRL);
        };
        assert_eq!(requests(before), 1, "{seen:?} before the press");
    }
}

#[test]
fn a_letter_held_from_before_does_not_spoil_a_tap() {
    let typing = |program: &mut Program| {
        program.press(LETTER).wait(0.05).press(RIGHT_CTRL).wait(0.03).release(LETTER).wait(0.03).release(RIGHT_CTRL);
    };
    assert_eq!(requests(typing), 1);
}

#[test]
fn the_time_of_the_key_counts_and_not_when_it_arrived() {
    // Held for 0.1 seconds while the program was stuck, and both events come at once afterwards; and held for a
    // second, with the same.
    for (held, expected) in [(0.1, 1), (1.0, 0)] {
        let late = |program: &mut Program| {
            program.wait(5.0);
            for (is_down, happened_at) in [(true, 2.0), (false, 2.0 + held)] {
                let key = Key::of(RIGHT_CTRL);
                program.send(Input::Seen { seen: Seen::Key { key, is_down }, happened_at });
            }
        };
        assert_eq!(requests(late), expected, "held for {held} seconds");
    }
}

#[test]
fn nothing_begun_before_missed_events_counts() {
    let missed = |program: &mut Program| {
        program.press(RIGHT_CTRL);
        program.hold(&[RIGHT_CTRL]);
        program.send(Input::Missed).wait(0.05).release(RIGHT_CTRL);
    };
    assert_eq!(requests(missed), 0, "still held");
    let repeated = |program: &mut Program| {
        program.press(RIGHT_CTRL).wait(0.5).hold(&[RIGHT_CTRL]);
        program.send(Input::Missed).press(RIGHT_CTRL).wait(0.03).press(RIGHT_CTRL).release(RIGHT_CTRL);
    };
    assert_eq!(requests(repeated), 0, "still held, and Windows goes on repeating it");
    let let_go = |program: &mut Program| {
        program.press(RIGHT_CTRL).hold(&[]);
        program.send(Input::Missed).tap(RIGHT_CTRL);
    };
    assert_eq!(requests(let_go), 1, "let go unseen, and tapped again");
}

#[test]
fn a_release_that_nobody_saw_costs_one_tap_at_most() {
    // Ctrl, Shift and Enter ask for more rights, and the keys are let go on the screen that covers everything then.
    for stuck in [&[LEFT_SHIFT][..], &[RIGHT_CTRL], &[LEFT_CTRL, LEFT_SHIFT]] {
        let mut program = Program::new();
        stuck.iter().for_each(|key| _ = program.press(*key));
        program.press(LETTER).wait(0.1).hold(&[]);
        program.wait(5.0).tap(RIGHT_CTRL).wait(1.0);
        let before = program.asked().len();
        program.tap(RIGHT_CTRL).wait(1.0);
        assert_eq!(program.asked().len(), before + 1, "{stuck:x?}");
    }
}

#[test]
fn a_modifier_that_is_really_held_stays_held() {
    let shift = |program: &mut Program| {
        program.press(LEFT_SHIFT).wait(0.1).tap(RIGHT_CTRL).wait(0.2).tap(RIGHT_CTRL).wait(0.1).release(LEFT_SHIFT);
    };
    assert_eq!(requests(shift), 0);
}

#[test]
fn the_queue_keeps_order_and_says_when_it_was_full() {
    let queue: &'static Queue = Box::leak(Box::new(Queue::new()));
    let seen = |index: u64| match index % 5 {
        0 => Seen::Click,
        1 => Seen::Scroll,
        2 => Seen::Key { key: Key::Another, is_down: true },
        3 => Seen::Key { key: Key::Another, is_down: false },
        _ => Seen::Key { key: Key::Modifier(54 + index as i64 % 9), is_down: index.is_multiple_of(2) },
    };
    let writer = std::thread::spawn(move || {
        for index in 0..100_000 {
            while queue.take_overrun() {}
            queue.put(seen(index), index);
            // A full queue drops; this writer only goes on when the reader has caught up.
            if index % 512 == 511 {
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
        }
    });
    let mut last = None;
    while !writer.is_finished() || last != Some(99_999) {
        let Some((what, happened_at)) = queue.take() else { if writer.is_finished() { break } else { continue } };
        assert_eq!(what, seen(happened_at));
        assert!(last.is_none_or(|last| happened_at > last), "{happened_at} after {last:?}");
        last = Some(happened_at);
    }
    writer.join().unwrap();

    let small: &'static Queue = Box::leak(Box::new(Queue::new()));
    for index in 0..1025 {
        assert!(!small.take_overrun());
        small.put(Seen::Click, index);
    }
    assert!(small.take_overrun());
    assert!(!small.take_overrun(), "said once");
    let mut taken = 0;
    while small.take().is_some() {
        taken += 1;
    }
    assert_eq!(taken, 1024);
}
