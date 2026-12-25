//! The platform tells the arbiter of clicks and scrolls only until the time it asks for. Leaving out the
//! others must change nothing.

use cmdime_core::auto_space::{Before, Direction};
use cmdime_core::gesture::{Arbiter, EventKind, Fate, KeyEvent, MAXIMUM_TAP_HOLD, Verdict, flags, modifier_key};
use cmdime_core::model::{Action, Binding};
use cmdime_core::shortcut;

const LEFT_COMMAND: i64 = 55;
const RIGHT_COMMAND: i64 = 54;
const LEFT_SHIFT: i64 = 56;
const LEFT_OPTION: i64 = 58;
const MODIFIERS: [i64; 4] = [LEFT_COMMAND, RIGHT_COMMAND, LEFT_SHIFT, LEFT_OPTION];
const J: i64 = 38;

/// Left Command is tapped, Right Command tapped or tapped twice, Option+J pressed; Shift does nothing.
fn arbiter() -> Arbiter {
    let bindings = ["left-command", "right-command", "double-right-command", "option+j"]
        .map(|text| Binding::new(shortcut::parse(text).unwrap(), Action::switch("english".into())));
    Arbiter::new(bindings.into())
}

fn event(kind: EventKind, key_code: i64, held: &[i64], at: f64) -> KeyEvent {
    let flags = held.iter().fold(0, |bits, key| {
        let (modifier, side) = modifier_key(*key).unwrap();
        bits | flags::of(modifier) | flags::of_side(modifier, side)
    });
    KeyEvent { kind, key_code, flags, is_repeat: false, is_own: false, typed: Some('j'), happened_at: at, arrived_at: at }
}

fn random(state: &mut u64) -> impl FnMut(u64) -> u64 {
    |below| {
        *state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (*state >> 33) % below
    }
}

#[test]
fn nothing_changes_when_only_the_watched_clicks_and_scrolls_are_told() {
    let mut seed = 20_261_225;
    let mut draw = random(&mut seed);
    let (mut told_all, mut told_watched) = (arbiter(), arbiter());
    let mut held: Vec<i64> = Vec::new();
    let mut now = 100.0;
    let (mut left_out, mut too_late, mut told, mut fired, mut spaces) = (0, 0, 0, 0, 0);
    for step in 0..200_000 {
        now += [0.01, 0.05, 0.1, 0.3, 1.0][draw(5) as usize];
        let mut both = |verdict: &dyn Fn(&mut Arbiter) -> String| {
            let (all, watched) = (verdict(&mut told_all), verdict(&mut told_watched));
            assert_eq!(all, watched, "step {step}");
            all
        };
        both(&|a| format!("{:?}", a.deadline().filter(|due| *due <= now).and_then(|_| a.wait_over(now))));
        let answer = match draw(10) {
            0..=4 => {
                let key = MODIFIERS[draw(4) as usize];
                match held.iter().position(|k| *k == key) {
                    Some(index) => drop(held.remove(index)),
                    None => held.push(key),
                }
                both(&|a| format!("{:?}", a.handle(&event(EventKind::FlagsChanged, key, &held, now))))
            }
            5 | 6 => {
                let kind = if draw(2) == 0 { EventKind::KeyDown } else { EventKind::KeyUp };
                both(&|a| format!("{:?}", a.handle(&event(kind, J, &held, now))))
            }
            7 => both(&|a| {
                let generation = a.auto_space.arm(Direction::IntoLatin);
                a.auto_space.read(Before::Han, generation);
                String::new()
            }),
            _ => {
                let is_click = draw(2) == 0;
                let until = told_watched.watches_pointer_until(now);
                if until.is_none() && told_watched.watches_pointer_until(0.0).is_some() {
                    // Nobody hears it: see the_pointer_is_not_watched_for_a_key_held_too_long_to_be_tapped.
                    too_late += 1;
                    continue;
                }
                told_all.pointer_used(is_click);
                if until.is_some() {
                    told_watched.pointer_used(is_click);
                    told += 1;
                } else {
                    left_out += 1;
                }
                continue;
            }
        };
        fired += usize::from(answer.contains("Fired"));
        spaces += usize::from(answer.contains("SpaceFirst"));
    }
    let is_enough = left_out > 1_000 && too_late > 50 && told > 1_000 && fired > 1_000 && spaces > 500;
    assert!(is_enough, "{left_out} {too_late} {told} {fired} {spaces}");
}

fn press(a: &mut Arbiter, key: i64, held: &[i64], at: f64) -> Verdict {
    a.handle(&event(EventKind::FlagsChanged, key, held, at))
}

#[test]
fn a_click_matters_only_to_a_tap_or_a_space_to_come() {
    let mut keys = arbiter();
    let watched = |a: &Arbiter| a.watches_pointer_until(0.0).is_some();
    assert!(!watched(&keys));

    press(&mut keys, LEFT_SHIFT, &[LEFT_SHIFT], 1.0);
    assert!(!watched(&keys), "Shift does nothing when it is tapped");
    press(&mut keys, LEFT_SHIFT, &[], 1.1);

    press(&mut keys, LEFT_COMMAND, &[LEFT_COMMAND], 2.0);
    assert!(watched(&keys));
    keys.handle(&event(EventKind::KeyDown, J, &[LEFT_COMMAND], 2.1));
    assert!(!watched(&keys), "Command+J is no tap any more");
    press(&mut keys, LEFT_COMMAND, &[], 2.2);
    assert!(!watched(&keys));

    press(&mut keys, RIGHT_COMMAND, &[RIGHT_COMMAND], 3.0);
    press(&mut keys, RIGHT_COMMAND, &[], 3.1);
    assert!(watched(&keys), "it may still be the first of two taps");
    keys.pointer_used(false);
    assert!(!watched(&keys));

    let generation = keys.auto_space.arm(Direction::IntoLatin);
    assert!(watched(&keys));
    keys.auto_space.read(Before::Unknown, generation);
    assert!(!watched(&keys));
}

/// E4: a key held too long is no tap any more, so nothing is left for a click to cancel.
#[test]
fn the_pointer_is_not_watched_for_a_key_held_too_long_to_be_tapped() {
    let mut keys = arbiter();
    press(&mut keys, LEFT_COMMAND, &[LEFT_COMMAND], 2.0);
    let until = keys.watches_pointer_until(2.0).unwrap();
    assert!((2.0 + MAXIMUM_TAP_HOLD..2.0 + MAXIMUM_TAP_HOLD + 0.1).contains(&until), "until {until}");
    assert_eq!(keys.watches_pointer_until(until - 0.001), Some(until));
    for now in [until, 5.0, 3600.0] {
        assert_eq!(keys.watches_pointer_until(now), None, "at {now}");
    }
    assert_eq!(keys.watches_pointer_until(f64::NAN), Some(until), "at a time not known it is watched");
    assert_eq!(press(&mut keys, LEFT_COMMAND, &[], 5.0).fired().count(), 0);

    // Another modifier pressed meanwhile is part of what the first one is held for, clicked or not.
    press(&mut keys, LEFT_COMMAND, &[LEFT_COMMAND], 10.0);
    press(&mut keys, RIGHT_COMMAND, &[LEFT_COMMAND, RIGHT_COMMAND], 13.0);
    assert_eq!(keys.watches_pointer_until(13.0), None);
    assert_eq!(press(&mut keys, RIGHT_COMMAND, &[LEFT_COMMAND], 13.1).fired().count(), 0);
    press(&mut keys, LEFT_COMMAND, &[], 13.2);
}

/// What else a click would cancel is watched on, however long a key is held.
#[test]
fn a_waiting_tap_and_a_space_to_come_have_the_pointer_watched_whatever_is_held() {
    let mut keys = arbiter();
    press(&mut keys, RIGHT_COMMAND, &[RIGHT_COMMAND], 3.0);
    press(&mut keys, RIGHT_COMMAND, &[], 3.1);
    press(&mut keys, RIGHT_COMMAND, &[RIGHT_COMMAND], 3.2);
    assert_eq!(keys.watches_pointer_until(9.0), Some(f64::INFINITY), "a tap waits");

    let mut keys = arbiter();
    press(&mut keys, LEFT_COMMAND, &[LEFT_COMMAND], 2.0);
    let generation = keys.auto_space.arm(Direction::IntoLatin);
    assert_eq!(keys.watches_pointer_until(9.0), Some(f64::INFINITY), "the character before the caret is being read");
    keys.auto_space.read(Before::Han, generation);
    assert_eq!(keys.watches_pointer_until(9.0), Some(f64::INFINITY), "a space is to come");
}

/// B1: when keys may have gone by unseen, nothing half done counts any more, a space to come neither.
#[test]
fn nothing_half_done_outlives_an_interruption() {
    let is_idle = |a: &Arbiter| (a.watches_pointer_until(0.0), a.deadline()) == (None, None);
    for before in [None, Some(Before::Han)] {
        let mut keys = arbiter();
        let generation = keys.auto_space.arm(Direction::IntoLatin);
        if let Some(before) = before {
            keys.auto_space.read(before, generation);
        }
        keys.interrupted();
        assert!(is_idle(&keys), "interrupted, {before:?}");
        // The read that was under way comes in.
        keys.auto_space.read(Before::Han, generation);
        assert!(is_idle(&keys), "read too late, {before:?}");
        let typed = keys.handle(&event(EventKind::KeyDown, J, &[], 5.0));
        assert_eq!(typed.fate, Fate::Pass, "{before:?}");
    }
}
