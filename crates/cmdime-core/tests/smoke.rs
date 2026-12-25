//! The core as a caller sees it, end to end through the API.

use cmdime_core::api::call;
use serde_json::{Value, json};

fn ok(name: &str, input: Value) -> Value {
    let mut answer = call(name, &input, None);
    assert!(answer.get("error").is_none(), "{name}: {answer}");
    answer["ok"].take()
}

#[test]
fn the_first_run_settings_read_back_as_they_were_written() {
    let config = ok("config.default", json!({}));
    let read = ok("config.read", json!({ "config": config }));
    assert_eq!(read["config"], config);
    assert_eq!(read["unreadableBindings"], 0);
    let saved = ok("config.save", json!({ "config": config }));
    assert_eq!(serde_json::from_str::<Value>(saved["text"].as_str().unwrap()).unwrap(), config);
    assert_eq!(saved["backup"], Value::Null);
}

#[test]
fn a_tap_switches_and_a_chord_is_swallowed() {
    let config = ok("config.default", json!({}));
    let left = 0x10_0008;
    let option = 0x8_0020;
    let answers = ok(
        "gesture.replay",
        json!({ "bindings": config["bindings"], "steps": [
            { "step": "flags", "key": 55, "flags": left, "at": 1.0 },
            { "step": "flags", "key": 55, "flags": 0, "at": 1.05 },
            { "step": "flags", "key": 58, "flags": option, "at": 2.0 },
            { "step": "down", "key": 38, "flags": option, "at": 2.1 },
            { "step": "up", "key": 38, "flags": option, "at": 2.2 },
            { "step": "flags", "key": 58, "flags": 0, "at": 2.3 },
        ] }),
    );
    let fired: Vec<Value> = answers.as_array().unwrap().iter().map(|a| a["fired"].clone()).collect();
    let first = json!([{ "binding": 0, "epoch": 0, "pressedAt": 1.05 }]);
    let third = json!([{ "binding": 2, "epoch": 0, "pressedAt": 2.1 }]);
    assert_eq!(fired, [json!([]), first, json!([]), third, json!([]), json!([])]);
    assert_eq!(answers[3]["fate"], "swallow");
    assert_eq!(answers[4]["fate"], "swallow");
    assert_eq!(answers[5]["fate"], "pass");
}

#[test]
fn an_app_comes_back_with_the_source_it_had() {
    let mut config = ok("config.default", json!({}));
    config["rememberInputSourcePerApp"] = json!(true);
    let settings = ok("rules.settings", json!({ "config": config }));
    let answers = ok(
        "memory.replay",
        json!({ "ownApp": "cmdime", "front": "editor", "settings": settings, "steps": [
            { "event": "sourceChanged", "source": "pinyin" },
            { "event": "appActivated", "app": "mail", "current": "pinyin" },
            { "event": "sourceChanged", "source": "abc" },
            { "event": "appActivated", "app": "editor", "current": "abc" },
        ] }),
    );
    assert_eq!(answers[1]["restore"], json!({ "kind": "none" }));
    assert_eq!(answers[3]["restore"], json!({ "kind": "select", "sourceID": "pinyin" }));
    assert_eq!(answers[3]["view"]["remembered"], json!({ "editor": "pinyin", "mail": "abc" }));
}

#[test]
fn a_tap_that_switches_ends_the_chance_of_a_space_the_last_switch_left() {
    let binding = json!({
        "enabled": true, "action": { "type": "switchInputSource", "role": "english" },
        "trigger": ok("shortcut.oneShot", json!({ "keyCode": 55 })),
    });
    let letter = json!({ "step": "down", "key": 0, "flags": 0, "at": 2.0, "typed": "a" });
    let after = json!({ "step": "armSpace", "direction": "intoLatin", "before": "han" });
    let tap = [
        json!({ "step": "flags", "key": 55, "flags": 0x10_0008, "at": 1.0 }),
        json!({ "step": "flags", "key": 55, "flags": 0, "at": 1.05 }),
    ];
    let fate = |steps: &[Value]| {
        let answers = ok("gesture.replay", json!({ "bindings": [binding], "steps": steps }));
        answers.as_array().unwrap().last().unwrap()["fate"].clone()
    };
    assert_eq!(fate(&[after.clone(), letter.clone()]), "spaceFirst");
    assert_eq!(fate(&[after, tap[0].clone(), tap[1].clone(), letter]), "pass");
}

/// Only what a trigger can lead to matters: its binding, the slots there are and the sources they stand for.
#[test]
fn settings_that_lead_triggers_elsewhere_start_an_epoch() {
    let config = ok("config.default", json!({}));
    let starts = |change: &dyn Fn(&mut Value)| {
        let mut next = config.clone();
        change(&mut next);
        ok("triggers.startsEpoch", json!({ "config": config, "next": next })) == json!(true)
    };
    assert!(!starts(&|_| {}));
    assert!(!starts(&|c| c["slots"][0]["tint"] = json!("#123456")));
    assert!(!starts(&|c| c["slots"].as_array_mut().unwrap().reverse()));
    assert!(!starts(&|c| c["showSwitchIndicator"] = json!(false)));
    assert!(starts(&|c| c["bindings"][0]["enabled"] = json!(false)));
    assert!(starts(&|c| c["inputSources"]["english"]["preferredIDs"] = json!(["another"])));
    assert!(starts(&|c| drop(c["slots"].as_array_mut().unwrap().pop())));
}

#[test]
fn only_a_remap_posts_a_key() {
    let key = |name: &str, modifiers: Value, sides: Value| json!({ "kind": "keyPress", "keyCode": 96, "keyName": name, "modifiers": modifiers, "modifierSides": sides });
    let from = key("f5", json!([]), json!({}));
    let bindings = json!([
        { "trigger": from, "action": { "type": "sendKey", "output": key("f5", json!(["command", "shift"]), json!({ "command": "right" })) }, "enabled": true },
        { "trigger": from, "action": { "type": "disable" }, "enabled": true },
        { "trigger": from, "action": { "type": "sendKey", "output": { "kind": "oneShotModifier", "keyCode": 55, "keyName": "left-command", "modifiers": [] } }, "enabled": true },
    ]);
    let posted = ok("gesture.postedKeys", json!({ "bindings": bindings }));
    assert_eq!(posted, json!([{ "keyCode": 96, "flags": 0x12_0010 }, null, null]));
}

#[test]
fn the_platform_learns_the_timings() {
    let timings = ok("gesture.timings", json!({}));
    assert_eq!(timings, json!({ "doubleTapWindow": 0.22, "doubleTapOnlyWindow": 0.35, "maximumTapHold": 0.8 }));
}
