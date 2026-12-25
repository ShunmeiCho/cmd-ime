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
    let first = json!([{ "binding": 0, "epoch": 0 }]);
    let third = json!([{ "binding": 2, "epoch": 0 }]);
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
