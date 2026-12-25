//! The platform tells the arbiter of clicks and scrolls only while watches_pointer is true. Leaving out
//! the others must change nothing.

use cmdime_core::auto_space::{Before, Direction};
use cmdime_core::gesture::{Arbiter, EventKind, KeyEvent, flags, modifier_key};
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
    let (mut left_out, mut told, mut fired, mut spaces) = (0, 0, 0, 0);
    for step in 0..200_000 {
        now += [0.01, 0.05, 0.1, 0.3][draw(4) as usize];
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
                told_all.pointer_used(is_click);
                if told_watched.watches_pointer() {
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
    assert!(left_out > 1_000 && told > 1_000 && fired > 1_000 && spaces > 500, "{left_out} {told} {fired} {spaces}");
}

#[test]
fn a_click_matters_only_to_a_tap_or_a_space_to_come() {
    let mut keys = arbiter();
    let press = |a: &mut Arbiter, key: i64, held: &[i64], at: f64| {
        a.handle(&event(EventKind::FlagsChanged, key, held, at));
    };
    assert!(!keys.watches_pointer());

    press(&mut keys, LEFT_SHIFT, &[LEFT_SHIFT], 1.0);
    assert!(!keys.watches_pointer(), "Shift does nothing when it is tapped");
    press(&mut keys, LEFT_SHIFT, &[], 1.1);

    press(&mut keys, LEFT_COMMAND, &[LEFT_COMMAND], 2.0);
    assert!(keys.watches_pointer());
    keys.handle(&event(EventKind::KeyDown, J, &[LEFT_COMMAND], 2.1));
    assert!(!keys.watches_pointer(), "Command+J is no tap any more");
    press(&mut keys, LEFT_COMMAND, &[], 2.2);
    assert!(!keys.watches_pointer());

    press(&mut keys, RIGHT_COMMAND, &[RIGHT_COMMAND], 3.0);
    press(&mut keys, RIGHT_COMMAND, &[], 3.1);
    assert!(keys.watches_pointer(), "it may still be the first of two taps");
    keys.pointer_used(false);
    assert!(!keys.watches_pointer());

    let generation = keys.auto_space.arm(Direction::IntoLatin);
    assert!(keys.watches_pointer());
    keys.auto_space.read(Before::Unknown, generation);
    assert!(!keys.watches_pointer());
}
