mod common;

use cmdime_core::gesture::{EventKind, flags, modifier_key};
use cmdime_core::shortcut::ONE_SHOT_NAMES;
use common::*;
use winime::keys::{Key, Keyboard, MODIFIER_KEYS, code_of, name_of, virtual_key_of};
use winime::queue::{Next, Queue, Seen};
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
fn the_keys_have_the_numbers_of_windows() {
    // As winuser.h has them, from VK_LSHIFT to VK_RMENU, and VK_LWIN and VK_RWIN.
    let names = [0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0x5b, 0x5c].map(|key| code_of(key).and_then(name_of).unwrap());
    let expected =
        ["left Shift", "right Shift", "left Ctrl", "right Ctrl", "left Alt", "right Alt", "left Win", "right Win"];
    assert_eq!(names, expected);
}

#[test]
fn only_modifiers_can_be_told_apart() {
    assert_eq!(Key::of(LEFT_CTRL), Key::Modifier(59));
    assert_eq!(Key::of(LETTER), Key::Another);
    assert_eq!(Key::of(0x14), Key::Another, "Caps Lock is on or off, not held");
    for key in 0..=0xff {
        let expected = code_of(key).filter(|code| modifier_key(*code).is_some()).map_or(Key::Another, Key::Modifier);
        assert_eq!(Key::of(key), expected, "{key:#x} is to the core what it is here");
    }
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
fn a_key_held_when_the_program_starts_is_known_to_be_held() {
    let started_with = |held: &[u16]| {
        let mut program = Program::new();
        program.hold(held);
        // The hook says so whenever it is installed.
        program.send(Input::Missed);
        program
    };
    let mut shift = started_with(&[LEFT_SHIFT]);
    shift.tap(RIGHT_CTRL).wait(1.0);
    assert_eq!(shift.asked(), [], "Shift is held");
    let mut ctrl = started_with(&[RIGHT_CTRL]);
    ctrl.wait(1.5).press(RIGHT_CTRL).wait(0.025).release(RIGHT_CTRL).wait(1.0);
    assert_eq!(ctrl.asked(), [], "Windows repeats it, and that is no press");
}

fn key(virtual_key: u16, is_down: bool) -> Seen {
    Seen::Key { key: Key::of(virtual_key), is_down }
}

/// Gives the program what the queue has, as its thread does.
fn drain(queue: &Queue, program: &mut Program) {
    while let Some(next) = queue.take() {
        program.send(match next {
            Next::Seen(seen, happened_at) => Input::Seen { seen, happened_at: happened_at as f64 / 1e6 },
            Next::Missed => Input::Missed,
        });
    }
}

#[test]
fn a_key_that_was_dropped_between_ctrl_and_its_release_makes_no_tap() {
    let queue = Queue::new();
    let mut program = Program::new();
    (0..1023).for_each(|_| queue.put(key(LETTER, false), 1_000_000));
    queue.put(key(RIGHT_CTRL, true), 1_000_000);
    queue.put(key(LETTER, true), 1_010_000);
    program.wait(0.06);
    // The queue has room again when the release comes.
    let first = queue.take();
    queue.put(key(RIGHT_CTRL, false), 1_060_000);
    drain(&queue, &mut program);
    program.wait(1.0);
    assert_eq!((first, program.asked()), (Some(Next::Missed), vec![]));
}

#[test]
fn a_tap_that_waits_when_something_was_missed_does_not_count() {
    let queue = Queue::new();
    let mut program = Program::new();
    queue.put(key(RIGHT_CTRL, true), 1_000_000);
    program.wait(0.15);
    // The screen was locked and unlocked, and that is said before the worker has come to the release.
    drain(&queue, &mut program);
    queue.miss();
    queue.put(key(RIGHT_CTRL, false), 1_150_000);
    drain(&queue, &mut program);
    assert_eq!(program.asked(), []);
    let now = |program: &mut Program, is_down| {
        queue.put(key(RIGHT_CTRL, is_down), 1_200_000 + u64::from(!is_down) * 50_000);
        program.wait(0.05);
        drain(&queue, program);
    };
    now(&mut program, true);
    now(&mut program, false);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE)], "the next one does");
}

#[test]
fn a_key_pressed_while_windows_left_the_hook_out_makes_no_tap() {
    let taps = |moves: &[(u16, bool)]| {
        let queue = Queue::new();
        let mut program = Program::new();
        for (index, (virtual_key, is_down)) in moves.iter().enumerate() {
            if *virtual_key == RIGHT_CTRL {
                program.hold(if *is_down { &[RIGHT_CTRL] } else { &[] });
            }
            queue.put_key(*virtual_key, *is_down, 1_000_000 + index as u64 * 60_000);
            drain(&queue, &mut program);
            program.wait(0.06);
        }
        program.wait(1.0).asked().len()
    };
    let (ctrl, no_ctrl) = ((RIGHT_CTRL, true), (RIGHT_CTRL, false));
    assert_eq!(taps(&[ctrl, no_ctrl]), 1);
    assert_eq!(taps(&[(LETTER, true), ctrl, (LETTER, false), no_ctrl]), 1, "a letter from before");
    assert_eq!(taps(&[ctrl, (LETTER, false), no_ctrl]), 0, "nobody saw it go down, so it did so meanwhile");
    assert_eq!(taps(&[(LETTER, true), (LETTER, false), ctrl, (LETTER, false), no_ctrl]), 0, "nor the second time");
    assert_eq!(taps(&[(0x83, true), ctrl, (LETTER, false), no_ctrl]), 0, "another key that is down is another key");
    assert_eq!(taps(&[ctrl, (LETTER, false), no_ctrl, ctrl, no_ctrl]), 1, "the next one counts again");
    assert_eq!(taps(&[ctrl, (LETTER, true), (LETTER, false), no_ctrl, ctrl, no_ctrl]), 1, "nothing was missed here");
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
            queue.put(seen(index), index);
            if index % 512 == 511 {
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
        }
    });
    // Whoever reads is told of every gap before anything that came after it.
    let mut last = None;
    let mut is_gap = false;
    loop {
        let is_over = writer.is_finished();
        match queue.take() {
            None if is_over => break,
            None => {}
            Some(Next::Missed) => is_gap = true,
            Some(Next::Seen(what, happened_at)) => {
                assert_eq!(what, seen(happened_at));
                let follows = last.map_or(happened_at == 0, |last| happened_at == last + 1);
                assert!(
                    follows || is_gap && last.is_none_or(|last| happened_at > last),
                    "{happened_at} after {last:?}"
                );
                (last, is_gap) = (Some(happened_at), false);
            }
        }
    }
    writer.join().unwrap();
    assert!(last == Some(99_999) || is_gap);

    let small: &'static Queue = Box::leak(Box::new(Queue::new()));
    (0..1024).for_each(|index| small.put(Seen::Click, index));
    assert_eq!(small.take(), Some(Next::Seen(Seen::Click, 0)), "it holds that many");
    (0..2).for_each(|index| small.put(Seen::Scroll, index));
    assert_eq!(
        (small.take(), small.take()),
        (Some(Next::Missed), None),
        "one too many, and nothing from before counts"
    );
    small.put(Seen::Click, 7);
    assert_eq!(small.take(), Some(Next::Seen(Seen::Click, 7)));
}
