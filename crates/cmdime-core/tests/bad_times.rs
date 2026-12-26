//! A time that is no time, not a number or endless, counts as not known, and nothing stops over it.

use cmdime_core::api::call;
use cmdime_core::catalog::{LauncherPresence, LauncherRead};
use cmdime_core::gesture::{Arbiter, EventKind, Fired, KeyEvent, flags, modifier_key};
use cmdime_core::model::{Action, Binding};
use cmdime_core::shortcut;
use serde_json::{Value, json};

const BAD: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
/// The same three in JSON, which has no numbers for them.
const BAD_WORDS: [&str; 3] = ["NaN", "Infinity", "-Infinity"];

const LEFT_COMMAND: i64 = 55;
const LEFT_SHIFT: i64 = 56;

fn arbiter() -> Arbiter {
    let bindings =
        ["left-command", "double-left-command"].map(|text| Binding::new(shortcut::parse(text).unwrap(), Action::switch("english".into())));
    Arbiter::new(bindings.into())
}

/// A modifier key that moves while no other is held.
fn moved(key_code: i64, is_down: bool, happened_at: f64, arrived_at: f64) -> KeyEvent {
    let (modifier, side) = modifier_key(key_code).unwrap();
    let flags = if is_down { flags::of(modifier) | flags::of_side(modifier, side) } else { 0 };
    KeyEvent { kind: EventKind::FlagsChanged, key_code, flags, is_repeat: false, is_own: false, typed: None, happened_at, arrived_at }
}

/// Two taps of Left Command four seconds apart, handled together a second after the last.
fn two_late_taps(arbiter: &mut Arbiter) -> Vec<Fired> {
    [(true, 11.0), (false, 11.05), (true, 15.0), (false, 15.05)]
        .into_iter()
        .flat_map(|(is_down, at)| arbiter.handle(&moved(LEFT_COMMAND, is_down, at, 16.0)).fired().collect::<Vec<_>>())
        .collect()
}

#[test]
fn an_event_at_a_bad_time_spoils_no_later_one() {
    let expected = two_late_taps(&mut arbiter());
    assert_eq!(expected.len(), 1, "the first is a single tap, the second waits");
    for bad in BAD {
        for happened_at in [bad, 10.0] {
            let mut arbiter = arbiter();
            for is_down in [true, false] {
                assert_eq!(arbiter.handle(&moved(LEFT_SHIFT, is_down, happened_at, bad)).fired().count(), 0);
            }
            assert_eq!(two_late_taps(&mut arbiter), expected, "after {happened_at} {bad}");
        }
    }
}

#[test]
fn a_tap_that_arrives_at_a_bad_time_keeps_its_stamp() {
    for bad in BAD {
        let mut arbiter = arbiter();
        for (is_down, at) in [(true, 11.0), (false, 11.05)] {
            arbiter.handle(&moved(LEFT_COMMAND, is_down, at, bad));
        }
        assert_eq!(arbiter.deadline(), Some(11.05 + cmdime_core::gesture::DOUBLE_TAP_WINDOW), "{bad}");
    }
}

#[test]
fn a_timer_that_goes_off_at_a_bad_time_ends_the_wait() {
    for bad in BAD {
        let mut arbiter = arbiter();
        for (is_down, at) in [(true, 11.0), (false, 11.05)] {
            arbiter.handle(&moved(LEFT_COMMAND, is_down, at, at));
        }
        assert_eq!(arbiter.wait_over(bad).map(|fired| fired.binding), Some(0), "{bad}");
        assert_eq!(arbiter.deadline(), None, "{bad}");
    }
}

#[test]
fn a_panel_with_a_bad_beginning_or_end_drops_no_waiting_tap() {
    for bad in BAD {
        for (opened_after, closed_after) in [(bad, 12.0), (10.0, bad), (bad, bad)] {
            let mut arbiter = arbiter();
            for (is_down, at) in [(true, 11.0), (false, 11.05)] {
                arbiter.handle(&moved(LEFT_COMMAND, is_down, at, at));
            }
            arbiter.drop_waiting_tap(opened_after, closed_after);
            assert!(arbiter.has_pending_tap(), "{opened_after} {closed_after}");
        }
    }
}

#[test]
fn a_launcher_read_at_a_bad_time_dates_no_change() {
    let panel = LauncherRead::Launcher(1);
    for bad in BAD {
        let mut presence = LauncherPresence::default();
        presence.record(LauncherRead::Other, 1.0, Some(1.0));
        presence.record(LauncherRead::Other, bad, None);
        assert!(presence.record(panel, 3.0, None));
        assert_eq!(presence.changed_after, None, "begun at {bad}");

        let mut presence = LauncherPresence::default();
        presence.record(LauncherRead::Other, 1.0, Some(1.0));
        assert!(presence.record(panel, 3.0, Some(bad)));
        assert_eq!(presence.changed_after, None, "ended at {bad}");

        for (pressed_at, begun_at, ended_at) in [(bad, 2.0, 2.0), (2.0, bad, 2.0), (2.0, 2.0, bad)] {
            let mut presence = LauncherPresence::default();
            presence.record(LauncherRead::Other, 1.0, Some(1.0));
            presence.record_look(LauncherRead::Other, pressed_at, begun_at, ended_at);
            let is_dated = presence.record(panel, 3.0, None) && presence.changed_after.is_some_and(|at| at != 2.0);
            assert!(!is_dated, "looked at {pressed_at} {begun_at} {ended_at}: {:?}", presence.changed_after);
        }
    }
}

fn ok(name: &str, input: Value) -> Value {
    let answer = call(name, &input, None);
    answer.get("ok").unwrap_or_else(|| panic!("{name}: {answer}")).clone()
}

/// The launcher presence takes the same three times by name.
#[test]
fn a_launcher_read_at_a_bad_time_is_answered() {
    let read = json!({ "kind": "other" });
    for bad in BAD_WORDS {
        for (step, changed_after) in [
            (json!({ "step": "read", "read": read, "at": bad }), None),
            (json!({ "step": "read", "read": read, "at": 1, "endedAt": bad }), Some(1.0)),
            (json!({ "step": "look", "read": read, "pressedAt": bad, "begunAt": 1, "endedAt": 1 }), Some(1.0)),
        ] {
            let answer = ok("launcher.step", step);
            let mut opens = json!({ "step": "read", "read": { "kind": "launcher", "pid": 1 }, "at": 3 });
            opens["state"] = answer["state"].clone();
            assert_eq!(ok("launcher.step", opens)["answer"]["changedAfter"].as_f64(), changed_after, "{bad}");
        }
    }
}

/// Every event the memory takes, and the times that can come with it.
#[test]
fn what_the_memory_is_told_at_a_bad_time_it_takes_as_not_dated() {
    let settings = json!({
        "remembersPerApp": true,
        "restoresAfterPasswordField": true,
        "slotIDs": ["english"],
        "programRules": [{ "name": "vim", "kind": "slot", "slot": "english" }],
    });
    let start = ok("memory.new", json!({ "ownApp": "own", "front": "one", "settings": settings }));
    let events = [
        json!({ "event": "sourceChanged", "source": "abc" }),
        json!({ "event": "triggerConfirmed", "source": "abc", "seenApp": "one" }),
        json!({ "event": "appActivated", "app": "com.raycast.macos", "current": "abc" }),
        json!({ "event": "appActivated", "app": "two", "current": "abc", "surface": { "kind": "terminal", "pid": 7 } }),
        json!({ "event": "paneFocused", "pid": 7, "pane": "p", "seenApp": "two", "seenPID": 7 }),
        json!({ "event": "secureInputEnded", "current": "abc" }),
    ];
    for (key, is_moments) in [("at", false), ("panelChangedAfter", false), ("triggerPressedAt", true)] {
        for bad in BAD_WORDS {
            for moment in [json!({}), json!({ "isOwnSwitchPending": true }), json!({ "isSecureInputInFrontmostApp": true })] {
                let (mut told, mut untold) = (start["state"].clone(), start["state"].clone());
                for event in &events {
                    let mut input = event.clone();
                    input["moment"] = moment.clone();
                    input["state"] = untold;
                    let expected = ok("memory.step", input.clone());
                    input["state"] = told;
                    if is_moments {
                        input["moment"][key] = json!(bad)
                    } else {
                        input[key] = json!(bad)
                    }
                    let answer = ok("memory.step", input.clone());
                    assert_eq!(answer, expected, "{key} {bad} {event}");
                    (told, untold) = (answer["state"].clone(), expected["state"].clone());
                }
            }
        }
    }
}
