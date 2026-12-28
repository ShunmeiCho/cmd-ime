mod common;

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use cmdime_core::gesture::{EventKind, flags, modifier_key};
use cmdime_core::shortcut::ONE_SHOT_NAMES;
use common::*;
use winime::keys::{Held, Key, MODIFIER_KEYS, code_of, event, name_of, virtual_key_of};
use winime::queue::{Next, Pace, Queue, Seen};
use winime::worker::{Input, hand_over};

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
    let mut held = Held::default();
    let mut event = |key, is_down| {
        let (key, before) = (Key::of(key), held);
        held = before.after(key, is_down);
        event(key, is_down, before, 1.0, 1.0)
    };
    let down = event(RIGHT_CTRL, true).unwrap();
    assert_eq!((down.kind, down.key_code, down.flags), (EventKind::FlagsChanged, 62, flags::CONTROL | 0x2000));
    assert_eq!(event(RIGHT_CTRL, true), None, "Windows repeats a modifier that is held");
    let letter = event(LETTER, true).unwrap();
    assert_eq!((letter.kind, letter.flags), (EventKind::KeyDown, flags::CONTROL | 0x2000));
    assert_eq!(event(RIGHT_CTRL, false).unwrap().flags, 0);
}

#[test]
fn what_is_held_is_known_key_by_key() {
    let keys: Vec<_> = (0..=0xff).filter(|key| Key::of(*key) != Key::Another).collect();
    assert_eq!(keys.len(), 8);
    for one in &keys {
        let held = Held::ask(|key| key == *one);
        assert_eq!(held, Held::default().after(Key::of(*one), true));
        assert_eq!(held.after(Key::of(*one), false), Held::default());
        assert_eq!(held.after(Key::of(LETTER), true), held);
        let has: Vec<_> = keys.iter().filter(|key| held.has(code_of(**key).unwrap())).collect();
        assert_eq!(has, [one], "and no other");
        assert_eq!(held.has_ctrl(), [LEFT_CTRL, RIGHT_CTRL].contains(one));
        let others = Held::ask(|_| true).after(Key::of(*one), false);
        assert_eq!(others, Held::ask(|key| key != *one));
    }
    assert_eq!(Held::ask(|key| key == 0x14), Held::default(), "Caps Lock is on or off, not held");
}

#[test]
fn a_tap_of_each_key_selects_its_source() {
    let mut program = Program::new();
    program.tap(RIGHT_CTRL).wait(1.0).tap(LEFT_CTRL).wait(1.0).tap(LEFT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE), (NOTEPAD, ENGLISH), (NOTEPAD, ENGLISH)]);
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
    let held = |ctrl: u16, seconds: f64| {
        move |program: &mut Program| {
            program.press(ctrl).wait(0.5);
            for _ in 0..(((seconds - 0.5) / 0.033) as usize) {
                program.press(ctrl).wait(0.033);
            }
            program.release(ctrl);
        }
    };
    for ctrl in [LEFT_CTRL, RIGHT_CTRL] {
        assert_eq!(requests(held(ctrl, 3.0)), 0, "{ctrl:x} held for three seconds, repeats and all");
        assert_eq!(requests(held(ctrl, 0.7)), 1, "{ctrl:x} held for a moment");
    }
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
                let seen = program.happens(RIGHT_CTRL, is_down);
                program.send(Input::Seen { seen, happened_at });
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
fn a_release_that_nobody_saw_costs_no_tap() {
    // Ctrl, Shift and Enter ask for more rights, and the keys are let go on the screen that covers everything then.
    for stuck in [&[LEFT_SHIFT][..], &[RIGHT_CTRL], &[LEFT_CTRL, LEFT_SHIFT]] {
        let mut program = Program::new();
        stuck.iter().for_each(|key| _ = program.press(*key));
        program.press(LETTER).wait(0.1).hold(&[]);
        program.wait(5.0).tap(RIGHT_CTRL).wait(1.0);
        assert_eq!(program.asked(), [(NOTEPAD, CHINESE)], "{stuck:x?}");
    }
}

#[test]
fn a_ctrl_key_that_another_program_keeps_for_itself_is_never_tapped() {
    // That program comes after this one, so the key is seen here, and Windows never calls it held.
    let kept = |ctrl: u16, repeats: usize, gap: bool| {
        move |program: &mut Program| {
            program.press(ctrl).wait(0.06).hold(&[]);
            for repeat in 0..repeats {
                if gap && repeat == repeats / 2 {
                    program.wait(0.25).send(Input::Missed);
                }
                program.wait(0.033).press(ctrl).hold(&[]);
            }
            program.release(ctrl);
        }
    };
    for ctrl in [LEFT_CTRL, RIGHT_CTRL] {
        for repeats in [0, 1, 20, 90] {
            for gap in [false, true] {
                let asked = requests(kept(ctrl, repeats, gap));
                assert_eq!(asked, 0, "{ctrl:x}, {repeats} repeats, and the hook thread stood still: {gap}");
            }
        }
        let then_not = |program: &mut Program| {
            kept(ctrl, 20, true)(program);
            program.wait(0.1).tap(ctrl);
        };
        assert_eq!(requests(then_not), 1, "the next one is not kept");
    }
}

/// Ctrl goes down, is repeated ten times, and is let go: twelve events. A program that comes after this one keeps those of
/// `kept`. The hook thread stands still before the event `gap`, and `missed` events go by.
fn long_hold(
    ctrl: u16,
    (delay, every): (f64, f64),
    kept: Range<usize>,
    gap: Option<usize>,
    missed: usize,
    click: bool,
) -> Program {
    const EVENTS: usize = 12;
    let mut program = Program::new();
    let (mut at, mut is_held) = (1.0, false);
    for event in 0..EVENTS {
        let pause = [0.0, delay].get(event).copied().unwrap_or(every);
        program.wait(pause);
        at += pause;
        if click && event == kept.end {
            program.send(Input::Seen { seen: Seen::Click, happened_at: at });
            program.bring(EDITOR);
        }
        if gap == Some(event) {
            program.send(Input::Missed);
        }
        let is_down = event + 1 < EVENTS;
        let is_kept = is_down && kept.contains(&event);
        let seen = program.happens(ctrl, is_down);
        if is_kept && !is_held {
            program.hold(&[]);
        }
        is_held = is_down && (is_held || !is_kept);
        if !gap.is_some_and(|gap| (gap - missed..gap).contains(&event)) {
            program.send(Input::Seen { seen, happened_at: at });
        }
    }
    program.wait(0.1);
    program
}

/// What was asked for by now, and by a tap of this key after it.
fn asked_and_next(program: &mut Program, ctrl: u16) -> (usize, usize) {
    let first = program.asked().len();
    (first, program.tap(ctrl).wait(0.1).asked().len() - first)
}

#[test]
fn a_long_hold_is_no_tap_whoever_keeps_part_of_it_and_whatever_was_missed() {
    let kept = [0, 1, 5].into_iter().flat_map(|from| (from..12).map(move |to| from..to));
    for (kept, ctrl) in kept.flat_map(|kept| [(kept.clone(), LEFT_CTRL), (kept, RIGHT_CTRL)]) {
        // As Windows repeats by default, and as slowly as it can be told to.
        for pace in [(0.5, 0.033), (1.0, 0.5)] {
            for click in [false, true] {
                let mut program = long_hold(ctrl, pace, kept.clone(), None, 0, click);
                assert_eq!(asked_and_next(&mut program, ctrl), (0, 1), "{ctrl:x}, kept {kept:?}, {pace:?}, {click}");
            }
            for (gap, missed) in (1..12_usize).flat_map(|gap| (0..=gap).map(move |missed| (gap, missed))) {
                // It is only known to be kept when two presses came before the gap, and to be held when the next one comes
                // soon. Else what is seen is the same as after a release that went by unseen, and then a tap has to count.
                let is_known = gap - missed >= 2 && (missed + 1) as f64 * pace.1 <= 1.1;
                if kept == (0..10) && gap == 10 && !is_known {
                    continue;
                }
                let mut program = long_hold(ctrl, pace, kept.clone(), Some(gap), missed, true);
                let case = (ctrl, &kept, pace, gap, missed);
                assert_eq!(asked_and_next(&mut program, ctrl), (0, 1), "{case:x?}");
            }
        }
    }
}

#[test]
fn a_key_in_between_does_not_make_a_repeat_a_new_press() {
    for (ctrl, other_ctrl) in [(LEFT_CTRL, RIGHT_CTRL), (RIGHT_CTRL, LEFT_CTRL)] {
        for other in [None, Some(LEFT_SHIFT), Some(RIGHT_ALT), Some(LETTER), Some(other_ctrl)] {
            for (held_for, pause) in [(0.13, 0.05), (0.13, 0.32), (0.13, 0.9), (0.7, 0.32)] {
                for (click, missed) in [(false, false), (true, false), (false, true), (true, true)] {
                    for kept in [true, false] {
                        let mut program = Program::new();
                        // Kept twice by the program behind this one, which lets it through after the other key.
                        for wait in [0.5, 0.05] {
                            program.press(ctrl);
                            if kept {
                                program.hold(&[]);
                            }
                            program.wait(wait);
                        }
                        if let Some(other) = other {
                            program.press(other).wait(held_for).release(other);
                        }
                        program.wait(pause);
                        if click {
                            let now = 1.55 + pause + other.map_or(0.0, |_| held_for);
                            program.send(Input::Seen { seen: Seen::Click, happened_at: now });
                            program.bring(EDITOR);
                        }
                        if missed {
                            program.send(Input::Missed);
                        }
                        program.press(ctrl).wait(0.07).release(ctrl).wait(0.1);
                        // Held for 0.67 seconds and nothing else.
                        let is_tap = !kept && !click && !missed && other.is_none() && pause == 0.05;
                        let case = (ctrl, other, held_for, pause, click, missed, kept);
                        assert_eq!(asked_and_next(&mut program, ctrl), (is_tap.into(), 1), "{case:x?}");
                    }
                }
            }
        }
    }
}

/// How often a switch is asked for when Ctrl goes down, a second press comes so many microseconds later, and that one is
/// let go. The times go through the queue, as those of the hook thread do. `held` is what Windows calls held in between.
fn asks_after(start: u64, apart: u64, [first, second]: [u16; 2], held: &[u16]) -> usize {
    let (mut program, queue) = (Program::new(), Queue::new());
    for (at, key, is_down) in
        [(start, first, true), (start + apart, second, true), (start + apart + 60_000, second, false)]
    {
        queue.put(program.happens_at(at, key, is_down), at);
        hand_over(|| None, &queue, |input| _ = program.send(input));
        if at == start {
            program.hold(held);
        }
    }
    program.wait(0.1).asked().len()
}

#[test]
fn how_long_a_press_counts_does_not_depend_on_when_the_program_started() {
    // From the first second to the last one that the queue has room for.
    for start in [1, 3, 15, 600, 3600, 86_400, 281_474_000].map(|seconds| seconds * 1_000_000 + 4) {
        for (first, second) in [LEFT_CTRL, RIGHT_CTRL].into_iter().flat_map(|key| [(key, LEFT_CTRL), (key, RIGHT_CTRL)])
        {
            for (apart, asked) in [(1_099_999, 0), (1_100_000, 0), (1_100_001, 1)] {
                let case = (start, apart, first, second);
                assert_eq!(asks_after(start, apart, [first, second], &[]), asked, "let go unseen: {case:x?}");
            }
        }
        for key in [LEFT_CTRL, RIGHT_CTRL] {
            for (apart, asked) in [(199_999, 0), (200_000, 1), (200_001, 1)] {
                assert_eq!(
                    asks_after(start, apart, [key, key], &[key]),
                    asked,
                    "still held: {:x?}",
                    (start, apart, key)
                );
            }
        }
    }
}

#[test]
fn a_ctrl_key_with_another_modifier_that_is_kept_is_no_tap() {
    for ctrl in [LEFT_CTRL, RIGHT_CTRL] {
        let mut before = Program::new();
        before.press(LEFT_SHIFT).hold(&[]);
        before.wait(0.05).press(ctrl).wait(0.05).release(LEFT_SHIFT).wait(0.05).release(ctrl).wait(0.1);
        assert_eq!(asked_and_next(&mut before, ctrl), (0, 1), "{ctrl:x}, Shift from before");
        let mut within = Program::new();
        within.press(ctrl).wait(0.05).press(LEFT_SHIFT).hold(&[ctrl]);
        within.wait(0.05).release(LEFT_SHIFT).wait(0.05).release(ctrl).wait(0.1);
        assert_eq!(asked_and_next(&mut within, ctrl), (0, 1), "{ctrl:x}, Shift in between");
    }
}

#[test]
fn other_keys_do_not_keep_a_ctrl_key_down_that_was_let_go_unseen() {
    for (ctrl, other_ctrl) in [(LEFT_CTRL, RIGHT_CTRL), (RIGHT_CTRL, LEFT_CTRL)] {
        for (presses, missed) in [(1, false), (1, true), (2, false), (2, true)] {
            for letters in [0, 3, 20] {
                for next in [ctrl, other_ctrl] {
                    let mut program = Program::new();
                    for _ in 0..presses {
                        program.press(ctrl).hold(&[]);
                        program.wait(0.5);
                    }
                    if missed {
                        program.send(Input::Missed);
                    }
                    for _ in 0..letters {
                        program.tap(LETTER).wait(0.44);
                    }
                    program.wait(if letters == 0 { 0.7 } else { 0.0 });
                    for count in 1..=4 {
                        program.tap(next).wait(0.44);
                        let case = (ctrl, presses, missed, letters, next);
                        assert_eq!(program.asked().len(), count, "{case:x?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_release_where_the_hook_sees_nothing_costs_no_later_tap() {
    for (ctrl, other_ctrl) in [(LEFT_CTRL, RIGHT_CTRL), (RIGHT_CTRL, LEFT_CTRL)] {
        for next in [ctrl, other_ctrl] {
            for (away, expected) in [(0.3, 0), (1.0, 0), (1.2, 1), (60.0, 1)] {
                let mut program = Program::new();
                program.press(ctrl).wait(away).hold(&[]);
                // Down for all it knows, as long as the key could still be repeated.
                program.tap(next).wait(1.2);
                assert_eq!(program.asked().len(), expected, "{ctrl:x}, {next:x} after {away} s");
                assert_eq!(
                    program.tap(ctrl).wait(0.1).asked().len(),
                    expected + 1,
                    "{ctrl:x}, {next:x} after {away} s"
                );
            }
            // The thread says so when it stood still, and then the next tap counts at once.
            let mut program = Program::new();
            program.press(ctrl).wait(0.3).hold(&[]);
            program.send(Input::Missed).tap(next).wait(0.1);
            assert_eq!(program.asked().len(), 1, "{ctrl:x}, {next:x}");
        }
    }
}

#[test]
fn nothing_is_left_of_the_keys_that_a_dead_hook_missed() {
    // What it still saw of them, and what is held when the new one is installed.
    let (ctrl, letter) = ((RIGHT_CTRL, true), (LETTER, true));
    for seen in [&[][..], &[ctrl], &[letter], &[ctrl, letter], &[(LEFT_SHIFT, true), ctrl]] {
        for held in [&[][..], &[RIGHT_CTRL], &[LEFT_SHIFT, RIGHT_CTRL]] {
            let mut program = Program::new();
            seen.iter()
                .for_each(|(key, is_down)| _ = if *is_down { program.press(*key) } else { program.release(*key) });
            program.wait(3.0);
            assert_eq!(program.asked(), [], "{seen:x?}: a hook that is gone brings nothing");
            program.hold(held);
            program.send(Input::Missed).wait(0.5);
            held.iter().for_each(|key| _ = program.release(*key));
            assert_eq!(program.wait(1.0).asked(), [], "{seen:x?}, {held:x?}: half of it was missed");
            program.tap(RIGHT_CTRL).wait(1.0);
            assert_eq!(program.asked(), [(NOTEPAD, CHINESE)], "{seen:x?}, {held:x?}");
        }
    }
}

#[test]
fn a_release_that_is_lost_while_windows_still_calls_the_key_held_costs_no_later_tap() {
    // The worker hears of the miss before the callback for the release is through.
    let mut program = Program::new();
    program.press(RIGHT_CTRL).wait(0.55).send(Input::Missed).wait(0.01).hold(&[]);
    program.wait(1.0).tap(RIGHT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE)]);
}

#[test]
fn what_comes_after_a_miss_counts_however_late_the_worker_is() {
    let queue = Queue::new();
    let mut program = Program::new();
    queue.put(program.happens(RIGHT_CTRL, true), 1_000_000);
    queue.miss();
    queue.put(program.happens(RIGHT_CTRL, false), 1_050_000);
    queue.put(program.happens(LEFT_CTRL, true), 1_100_000);
    queue.put(program.happens(LEFT_CTRL, false), 1_150_000);
    program.wait(0.2);
    drain(&queue, &mut program);
    assert_eq!(program.asked(), [(NOTEPAD, ENGLISH)], "the first was begun before it, and the second after it");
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

/// Gives the program what the queue has, as its thread does.
fn drain(queue: &Queue, program: &mut Program) {
    hand_over(|| None, queue, |input| _ = program.send(input));
}

#[test]
fn a_miss_comes_before_the_key_that_was_put_there_after_it() {
    // The reader comes at any moment between the two.
    let (queue, turn) = (Queue::new(), AtomicU64::new(0));
    const ROUNDS: u64 = 300_000;
    let mut too_late = 0;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for round in 1..=ROUNDS {
                while turn.load(Ordering::Acquire) < round {
                    std::hint::spin_loop();
                }
                queue.miss();
                queue.put(Seen::Click, round);
            }
        });
        for round in 1..=ROUNDS {
            turn.store(round, Ordering::Release);
            let first = std::iter::repeat_with(|| queue.take()).flatten().next();
            let second = std::iter::repeat_with(|| queue.take()).flatten().next();
            too_late += u32::from((first, second) != (Some(Next::Missed), Some(Next::Seen(Seen::Click, round))));
        }
    });
    assert_eq!(too_late, 0);
}

#[test]
fn a_key_that_was_dropped_between_ctrl_and_its_release_makes_no_tap() {
    let queue = Queue::new();
    let mut program = Program::new();
    (0..1023).for_each(|_| queue.put(program.happens(LETTER, false), 1_000_000));
    queue.put(program.happens(RIGHT_CTRL, true), 1_000_000);
    queue.put(program.happens(LETTER, true), 1_010_000);
    program.wait(0.06);
    // The queue has room again when the release comes.
    let first = queue.take();
    queue.put(program.happens(RIGHT_CTRL, false), 1_060_000);
    drain(&queue, &mut program);
    program.wait(1.0);
    assert_eq!((first, program.asked()), (Some(Next::Missed), vec![]));
}

#[test]
fn a_tap_that_waits_when_something_was_missed_does_not_count() {
    let queue = Queue::new();
    let mut program = Program::new();
    queue.put(program.happens(RIGHT_CTRL, true), 1_000_000);
    program.wait(0.15);
    // The screen was locked and unlocked, and that is said before the worker has come to the release.
    drain(&queue, &mut program);
    queue.miss();
    queue.put(program.happens(RIGHT_CTRL, false), 1_150_000);
    drain(&queue, &mut program);
    assert_eq!(program.asked(), []);
    let now = |program: &mut Program, is_down| {
        queue.put(program.happens(RIGHT_CTRL, is_down), 1_200_000 + u64::from(!is_down) * 50_000);
        program.wait(0.05);
        drain(&queue, program);
    };
    now(&mut program, true);
    now(&mut program, false);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE)], "the next one does");
}

#[test]
fn a_hook_thread_that_stood_still_with_ctrl_down_makes_no_tap() {
    // When the thread of the hook runs, in milliseconds, and what key it is called for then, as in hook.rs. The timer
    // calls it for none. In between Windows leaves the hook out, and nobody hears of the keys.
    let taps = |runs: &[(u64, Option<(u16, bool)>)]| {
        let (queue, pace) = (Queue::new(), Pace::new());
        let mut program = Program::new();
        let (mut is_held, mut last) = (false, 0);
        for (at, called_for) in runs {
            program.wait((at - last) as f64 / 1000.0);
            last = *at;
            if pace.runs(1_000_000 + at * 1000) && is_held {
                queue.miss();
            }
            if let Some((virtual_key, is_down)) = called_for {
                let is_down = *is_down;
                queue.put(program.happens(*virtual_key, is_down), 1_000_000 + at * 1000);
                is_held = if *virtual_key == RIGHT_CTRL { is_down } else { is_held };
            }
            drain(&queue, &mut program);
        }
        program.wait(1.0).asked().len()
    };
    let (down, up, c_up) = (Some((RIGHT_CTRL, true)), Some((RIGHT_CTRL, false)), Some((LETTER, false)));
    let well: Vec<_> = [(500, down)].into_iter().chain((1..8).map(|beat| (500 + beat * 50, None))).collect();
    assert_eq!(
        taps(&[&well[..], &[(900, up)]].concat()),
        1,
        "nothing else was pressed, and the thread ran all the time"
    );
    assert_eq!(taps(&[(500, down), (700, up)]), 1, "so short a pause costs no key");
    // C goes down after 60 ms. Windows gives up at 360, and at 370 the thread runs again.
    assert_eq!(taps(&[(500, down), (870, None), (900, c_up), (960, up)]), 0, "C is let go first");
    assert_eq!(taps(&[(500, down), (870, None), (900, up), (960, c_up)]), 0, "Ctrl is let go first");
    assert_eq!(taps(&[(500, down), (900, up), (960, c_up)]), 0, "its release is the first thing that is seen");
    assert_eq!(taps(&[(500, down), (900, up), (2000, down), (2060, up)]), 1, "the next one counts again");
    assert_eq!(taps(&[(500, Some((LETTER, true))), (2000, down), (2060, c_up), (2100, up)]), 1, "a letter from before");
}

#[test]
fn whatever_is_put_in_the_queue_comes_out_as_it_was() {
    let queue = Queue::new();
    let check = |seen| {
        queue.put(seen, 7);
        assert_eq!(queue.take(), Some(Next::Seen(seen, 7)));
    };
    for key in MODIFIER_KEYS.map(|(virtual_key, _, _)| Key::of(virtual_key)) {
        for held in 0..=u8::MAX {
            for (is_down, is_allowed) in [(false, false), (false, true), (true, false), (true, true)] {
                check(Seen::Key { key, is_down, before: Held(held), is_allowed });
            }
        }
    }
    check(Seen::Click);
    check(Seen::Scroll);
}

#[test]
fn the_queue_keeps_order_and_says_when_it_was_full() {
    let queue: &'static Queue = Box::leak(Box::new(Queue::new()));
    let seen = |index: u64| match index % 5 {
        0 => Seen::Click,
        1 => Seen::Scroll,
        2 => Seen::Key { key: Key::Another, is_down: true, before: Held(index as u8), is_allowed: true },
        3 => Seen::Key { key: Key::Another, is_down: false, before: Held(!(index as u8)), is_allowed: false },
        _ => {
            let key = Key::Modifier(54 + index as i64 % 9);
            Seen::Key {
                key,
                is_down: index.is_multiple_of(2),
                before: Held((index >> 3) as u8),
                is_allowed: index.is_multiple_of(3),
            }
        }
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
