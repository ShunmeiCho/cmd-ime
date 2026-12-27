//! What the arbiter does differently from the Swift code it replaces. Each test names the change it
//! belongs to; everything else about gestures is covered by the recorded cases and the ported tests.

use cmdime_core::api::call;
use cmdime_core::gesture::{Arbiter, EventKind, KeyEvent, Verdict, posted_key};
use cmdime_core::json::Json;
use cmdime_core::model::Binding;
use serde_json::{Value, json};

const COMMAND: u64 = 0x10_0000;
const OPTION: u64 = 0x8_0000;
const FN: u64 = 0x80_0000;
const LEFT_COMMAND: u64 = COMMAND | 0x8;
const RIGHT_COMMAND: u64 = COMMAND | 0x10;
const LEFT_OPTION: u64 = OPTION | 0x20;

const LEFT_COMMAND_KEY: i64 = 55;
const RIGHT_COMMAND_KEY: i64 = 54;
const LEFT_OPTION_KEY: i64 = 58;
const FN_KEY: i64 = 63;
const A: i64 = 0;
const J: i64 = 38;

fn ok(name: &str, input: Value) -> Value {
    let mut answer = call(name, &input, None);
    assert!(answer.get("error").is_none(), "{name}: {answer}");
    answer["ok"].take()
}

fn tap(key: i64) -> Value {
    ok("shortcut.oneShot", json!({ "keyCode": key }))
}

fn double_tap(key: i64) -> Value {
    let mut trigger = tap(key);
    trigger["gesture"] = json!("doubleTap");
    trigger
}

fn chord(text: &str) -> Value {
    ok("shortcut.parse", json!({ "text": text }))
}

fn switch(trigger: Value, slot: &str) -> Value {
    json!({ "enabled": true, "trigger": trigger, "action": { "type": "switchInputSource", "role": slot } })
}

fn remap(from: &str, to: &str) -> Value {
    json!({ "enabled": true, "trigger": chord(from), "action": { "type": "sendKey", "output": chord(to) } })
}

fn flags(key: i64, flags: u64, at: f64) -> Value {
    json!({ "step": "flags", "key": key, "flags": flags, "at": at })
}

/// The same, stamped with a time of its own and handled later.
fn late(key: i64, flags: u64, happened: f64, at: f64) -> Value {
    json!({ "step": "flags", "key": key, "flags": flags, "happened": happened, "at": at })
}

fn down(key: i64, flags: u64, at: f64) -> Value {
    json!({ "step": "down", "key": key, "flags": flags, "at": at })
}

fn repeat(key: i64, flags: u64, at: f64) -> Value {
    json!({ "step": "down", "key": key, "flags": flags, "at": at, "repeat": true })
}

fn up(key: i64, flags: u64, at: f64) -> Value {
    json!({ "step": "up", "key": key, "flags": flags, "at": at })
}

fn wait_over(at: f64) -> Value {
    json!({ "step": "settle", "at": at })
}

fn event(name: &str) -> Value {
    json!({ "step": name })
}

/// The bindings each step carried out, by their place in the list.
fn fired(bindings: &[Value], steps: &[Value]) -> Vec<Vec<u64>> {
    answers(bindings, steps)
        .iter()
        .map(|a| a["fired"].as_array().unwrap().iter().map(|f| f["binding"].as_u64().unwrap()).collect())
        .collect()
}

fn answers(bindings: &[Value], steps: &[Value]) -> Vec<Value> {
    ok("gesture.replay", json!({ "bindings": bindings, "steps": steps })).as_array().unwrap().clone()
}

const NOTHING: Vec<u64> = Vec::new();

// B1: a missed release

#[test]
fn b1_a_release_missed_while_the_tap_was_off_does_not_cost_the_next_tap() {
    let bindings = [switch(tap(LEFT_COMMAND_KEY), "english")];
    let steps = [
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        // Left Command goes up here, unseen.
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 5.0),
        flags(LEFT_COMMAND_KEY, 0, 5.05),
    ];
    assert_eq!(fired(&bindings, &steps), [NOTHING, NOTHING, vec![0]]);

    let steps = [
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        event("tapReenabled"),
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.2),
        flags(LEFT_COMMAND_KEY, 0, 1.25),
    ];
    assert_eq!(fired(&bindings, &steps), [NOTHING, NOTHING, NOTHING, vec![0]], "the tap was turned off and on");

    let steps = [
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        down(A, 0, 1.2),
        up(A, 0, 1.3),
        flags(LEFT_OPTION_KEY, LEFT_OPTION, 1.4),
        flags(LEFT_OPTION_KEY, 0, 1.45),
    ];
    let bindings = [switch(tap(LEFT_OPTION_KEY), "english")];
    assert_eq!(fired(&bindings, &steps)[4], [0], "a letter without Command says that Command is up");
}

#[test]
fn b1_of_two_keys_of_one_modifier_only_the_one_that_went_up_is_forgotten() {
    let bindings = [switch(tap(RIGHT_COMMAND_KEY), "chinese")];
    let missed = [
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        // Left Command goes up here, unseen: the next event carries the right key's bit alone.
        flags(RIGHT_COMMAND_KEY, RIGHT_COMMAND, 2.0),
        flags(RIGHT_COMMAND_KEY, 0, 2.05),
    ];
    assert_eq!(fired(&bindings, &missed), [NOTHING, NOTHING, vec![0]]);

    let held = [
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        flags(RIGHT_COMMAND_KEY, LEFT_COMMAND | RIGHT_COMMAND, 2.0),
        flags(RIGHT_COMMAND_KEY, LEFT_COMMAND, 2.05),
        flags(LEFT_COMMAND_KEY, 0, 2.5),
    ];
    assert_eq!(fired(&bindings, &held), [NOTHING, NOTHING, NOTHING, NOTHING], "Left Command is still held");
}

#[test]
fn b1_a_release_missed_while_a_shortcut_is_recorded_does_not_cost_the_next_tap() {
    let bindings = [switch(tap(LEFT_COMMAND_KEY), "english")];
    let steps = [
        json!({ "step": "capture", "on": true }),
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        // Left Command goes up here, unseen.
        json!({ "step": "capture", "on": false }),
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 2.0),
        flags(LEFT_COMMAND_KEY, 0, 2.05),
    ];
    assert_eq!(fired(&bindings, &steps)[4], [0]);
}

/// A tap in progress, a tap waiting for a second one and a key thought to be held all end there.
fn ends_every_gesture(notice: &str) {
    let bindings = [switch(tap(LEFT_COMMAND_KEY), "english"), switch(double_tap(LEFT_COMMAND_KEY), "chinese")];
    let in_progress = [flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0), event(notice), flags(LEFT_COMMAND_KEY, 0, 1.1), wait_over(1.33)];
    assert_eq!(fired(&bindings, &in_progress), [NOTHING, NOTHING, NOTHING, NOTHING], "in progress");

    let waiting = [flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0), flags(LEFT_COMMAND_KEY, 0, 1.05), event(notice), wait_over(1.28)];
    assert_eq!(fired(&bindings, &waiting), [NOTHING, NOTHING, NOTHING, NOTHING], "waiting");

    let held = [
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        event(notice),
        flags(LEFT_OPTION_KEY, LEFT_OPTION, 2.0),
        flags(LEFT_OPTION_KEY, 0, 2.05),
    ];
    let bindings = [switch(tap(LEFT_OPTION_KEY), "english")];
    assert_eq!(fired(&bindings, &held)[3], [0], "held");
}

#[test]
fn b1_waking_up_ends_every_gesture() {
    ends_every_gesture("wake");
}

#[test]
fn b1_unlocking_ends_every_gesture() {
    ends_every_gesture("unlock");
}

// B2: a held chord

#[test]
fn b2_a_held_chord_acts_once_and_a_held_remap_keeps_repeating() {
    let peek = json!({ "enabled": true, "trigger": chord("option+j"), "action": { "type": "showIndicator" } });
    let toggle = json!({
        "enabled": true, "trigger": chord("option+j"), "action": { "type": "toggleSlots", "roles": ["english", "chinese"] },
    });
    for binding in [switch(chord("option+j"), "japanese"), toggle, peek] {
        let steps = [
            down(J, LEFT_OPTION, 1.0),
            repeat(J, LEFT_OPTION, 1.5),
            repeat(J, LEFT_OPTION, 1.6),
            up(J, LEFT_OPTION, 1.7),
            down(J, LEFT_OPTION, 2.0),
        ];
        let answers = answers(std::slice::from_ref(&binding), &steps);
        let counts: Vec<usize> = answers.iter().map(|a| a["fired"].as_array().unwrap().len()).collect();
        assert_eq!(counts, [1, 0, 0, 0, 1], "{binding}");
        assert!(answers.iter().all(|a| a["fate"] == "swallow"), "{binding}");
    }
    let steps = [down(J, LEFT_OPTION, 1.0), repeat(J, LEFT_OPTION, 1.5), repeat(J, LEFT_OPTION, 1.6), up(J, LEFT_OPTION, 1.7)];
    assert_eq!(fired(&[remap("option+j", "escape")], &steps), [vec![0], vec![0], vec![0], NOTHING]);
}

#[test]
fn b2_a_letter_held_before_the_modifier_neither_switches_nor_keeps_its_release() {
    let steps = [down(J, 0, 1.0), repeat(J, LEFT_OPTION, 1.5), repeat(J, LEFT_OPTION, 1.6), up(J, 0, 1.7)];
    let answers = answers(&[switch(chord("option+j"), "japanese")], &steps);
    assert!(answers.iter().all(|a| a["fired"] == json!([])));
    let fates: Vec<&str> = answers.iter().map(|a| a["fate"].as_str().unwrap()).collect();
    assert_eq!(fates, ["pass", "swallow", "swallow", "pass"], "the app got the press, so it gets the release");
}

// B3: another key right after a tap that could still become a double tap

fn both() -> [Value; 2] {
    [switch(tap(LEFT_COMMAND_KEY), "english"), switch(double_tap(LEFT_COMMAND_KEY), "chinese")]
}

#[test]
fn b3_a_letter_right_after_a_tap_carries_the_tap_out_at_once() {
    let steps =
        [flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0), flags(LEFT_COMMAND_KEY, 0, 1.05), down(A, 0, 1.1), up(A, 0, 1.15), wait_over(9.0)];
    assert_eq!(fired(&both(), &steps), [NOTHING, NOTHING, vec![0], NOTHING, NOTHING], "once, and with the letter");
}

#[test]
fn b3_pressing_another_modifier_right_after_a_tap_carries_the_tap_out() {
    let steps = [
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        flags(LEFT_COMMAND_KEY, 0, 1.05),
        flags(LEFT_OPTION_KEY, LEFT_OPTION, 1.1),
        flags(LEFT_OPTION_KEY, 0, 1.15),
        wait_over(9.0),
    ];
    assert_eq!(fired(&both(), &steps), [NOTHING, NOTHING, vec![0], NOTHING, NOTHING]);
}

#[test]
fn b3_releasing_another_modifier_right_after_a_tap_carries_the_tap_out() {
    let steps = [
        flags(FN_KEY, FN, 0.5),
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND | FN, 1.0),
        flags(LEFT_COMMAND_KEY, FN, 1.05),
        flags(FN_KEY, 0, 1.1),
        wait_over(9.0),
    ];
    assert_eq!(fired(&both(), &steps), [NOTHING, NOTHING, NOTHING, vec![0], NOTHING]);
}

#[test]
fn b3_the_tap_comes_before_what_the_letter_itself_does() {
    let steps = |letter: Value| [flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0), flags(LEFT_COMMAND_KEY, 0, 1.05), letter];
    let answer = answers(&both(), &steps(down(A, 0, 1.1)))[2].clone();
    assert_eq!((&answer["fired"][0]["binding"], &answer["fate"]), (&json!(0), &json!("pass")), "the switch, then the letter");

    let [first, second] = both();
    let bindings = [first, second, switch(chord("f5"), "japanese")];
    let f5 = chord("f5")["keyCode"].as_i64().unwrap();
    assert_eq!(fired(&bindings, &steps(down(f5, 0, 1.1)))[2], [0, 2], "the key is a trigger of its own");
}

#[test]
fn b3b_a_letter_between_two_taps_makes_them_two_single_taps() {
    let bindings = [switch(double_tap(LEFT_COMMAND_KEY), "chinese")];
    let mut steps = vec![
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        flags(LEFT_COMMAND_KEY, 0, 1.05),
        down(A, 0, 1.1),
        up(A, 0, 1.12),
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.2),
        flags(LEFT_COMMAND_KEY, 0, 1.25),
    ];
    assert_eq!(fired(&bindings, &steps), vec![NOTHING; 6]);
    // The second tap is the first of a new pair.
    steps.extend([flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.35), flags(LEFT_COMMAND_KEY, 0, 1.4)]);
    assert_eq!(fired(&bindings, &steps)[7], [0]);
}

// B4: what a remap posts

/// Presses a key and hands the arbiter back whatever it asks to have posted, as the event tap does.
/// Returns the bindings carried out, at most ten, and the keys posted.
fn press_and_post(bindings: &[Value], key: i64) -> (Vec<usize>, Vec<i64>) {
    let bindings: Vec<Binding> = bindings.iter().map(|b| Binding::read(b).unwrap()).collect();
    let mut arbiter = Arbiter::new(bindings.clone());
    let (mut carried_out, mut posted) = (Vec::new(), Vec::new());
    let mut presses = vec![(key, 0, false)];
    while let Some((key_code, flags, is_own)) = presses.pop() {
        let press = KeyEvent {
            kind: EventKind::KeyDown,
            key_code,
            flags,
            is_repeat: false,
            is_own,
            typed: None,
            happened_at: 1.0,
            arrived_at: 1.0,
        };
        let verdict = arbiter.handle(&press);
        if is_own {
            assert_eq!(verdict, Verdict::default(), "a key CmdIME posted reaches the app and does nothing else");
        }
        for fired in verdict.fired() {
            carried_out.push(fired.binding);
            if let Some(key) = posted_key(&bindings[fired.binding]) {
                posted.push(key.key_code);
                presses.push((key.key_code, key.flags, key.is_marked));
            }
        }
        if carried_out.len() >= 10 {
            break;
        }
    }
    (carried_out, posted)
}

#[test]
fn b4_two_keys_that_stand_for_each_other_do_not_go_round() {
    let bindings = [remap("f5", "f6"), remap("f6", "f5")];
    let (f5, f6) = (chord("f5")["keyCode"].as_i64().unwrap(), chord("f6")["keyCode"].as_i64().unwrap());
    assert_eq!(press_and_post(&bindings, f5), (vec![0], vec![f6]));
    assert_eq!(press_and_post(&bindings, f6), (vec![1], vec![f5]));
}

#[test]
fn b4_a_remap_onto_another_trigger_does_not_set_it_off() {
    let bindings = [remap("f5", "f6"), switch(chord("f6"), "japanese")];
    let (f5, f6) = (chord("f5")["keyCode"].as_i64().unwrap(), chord("f6")["keyCode"].as_i64().unwrap());
    assert_eq!(press_and_post(&bindings, f5), (vec![0], vec![f6]));
    assert_eq!(press_and_post(&bindings, f6), (vec![1], vec![]), "pressed by hand it is a trigger as before");
}

#[test]
fn b4_a_modifier_the_app_moves_itself_is_not_a_tap() {
    let bindings = [switch(tap(LEFT_COMMAND_KEY), "japanese")];
    let steps = [flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0), flags(LEFT_COMMAND_KEY, 0, 1.05)];
    assert_eq!(fired(&bindings, &steps), [NOTHING, vec![0]]);
    let own = steps.map(|mut step| {
        step["own"] = json!(true);
        step
    });
    assert_eq!(fired(&bindings, &own), vec![NOTHING; 2]);
}

// T1: the times events carry

#[test]
fn t1_two_quick_taps_handled_late_are_still_a_double_tap() {
    let steps = [
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        flags(LEFT_COMMAND_KEY, 0, 1.05),
        // The thread was held up for 300 ms: the wait is reported over before the second tap is.
        wait_over(1.45),
        late(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.15, 1.45),
        late(LEFT_COMMAND_KEY, 0, 1.2, 1.451),
        wait_over(9.0),
    ];
    assert_eq!(fired(&both(), &steps), [NOTHING, NOTHING, NOTHING, NOTHING, vec![1], NOTHING]);
}

#[test]
fn t1_a_late_wait_with_nothing_behind_it_still_ends_in_a_single_tap() {
    let steps = [flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0), flags(LEFT_COMMAND_KEY, 0, 1.05), wait_over(1.45), wait_over(1.6)];
    let fired = fired(&both(), &steps);
    assert_eq!(fired.concat(), [0]);
}

#[test]
fn t1_how_long_a_key_was_held_does_not_grow_by_the_delay() {
    let bindings = [switch(tap(LEFT_COMMAND_KEY), "english")];
    let quick = [flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0), late(LEFT_COMMAND_KEY, 0, 1.1, 2.5)];
    assert_eq!(fired(&bindings, &quick)[1], [0], "a tap handled late");
    let long = [late(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0, 2.5), late(LEFT_COMMAND_KEY, 0, 2.0, 2.501)];
    assert_eq!(fired(&bindings, &long)[1], NOTHING, "a long hold handled late");
}

#[test]
fn t1_a_release_at_the_hold_limit_counts_at_any_point_on_the_clock() {
    let bindings = [switch(tap(LEFT_COMMAND_KEY), "english")];
    let releases = |down: f64, up: f64| {
        let steps = [flags(LEFT_COMMAND_KEY, LEFT_COMMAND, down), flags(LEFT_COMMAND_KEY, 0, up)];
        fired(&bindings, &steps)[1].len()
    };
    for start in [1_000_000_u64, 3_000_005, 15_000_000, 3_600_000_000, (1 << 48) - 2_000_000] {
        for gap in [799_999, 800_000, 800_001] {
            let taps = releases(start as f64 / 1e6, (start + gap) as f64 / 1e6);
            assert_eq!(taps, usize::from(gap <= 800_000), "start {start}, held {gap} microseconds");
        }
    }
    // A finer clock can tell that either end of the press was a little further out.
    assert_eq!(releases(15.0, 15.800_000_001), 0);
    assert_eq!(releases(14.999_999_999, 15.8), 0);
}

#[test]
fn t1_two_taps_too_far_apart_are_two_single_taps_however_they_are_handled() {
    let steps = [
        flags(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.0),
        flags(LEFT_COMMAND_KEY, 0, 1.05),
        late(LEFT_COMMAND_KEY, LEFT_COMMAND, 1.4, 1.6),
        late(LEFT_COMMAND_KEY, 0, 1.45, 1.601),
        wait_over(9.0),
        wait_over(9.5),
    ];
    assert_eq!(fired(&both(), &steps).concat(), [0, 0]);
}

#[test]
fn t1_a_stamp_that_cannot_be_right_gives_way_to_the_time_of_arrival() {
    let bindings = [switch(tap(LEFT_COMMAND_KEY), "english")];
    for (what, press, release) in [("zero", 0.0, 0.0), ("backwards", 1.0, 0.4), ("after its arrival", 1.0, 7.0)] {
        let released = |at: f64| [late(LEFT_COMMAND_KEY, LEFT_COMMAND, press, 1.0), late(LEFT_COMMAND_KEY, 0, release, at)];
        assert_eq!(fired(&bindings, &released(1.05))[1], [0], "{what}: a tap");
        assert_eq!(fired(&bindings, &released(3.0))[1], NOTHING, "{what}: a hold");
    }
}
