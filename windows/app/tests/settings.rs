mod common;

use common::*;
use serde_json::{Value, json};
use winime::shared;
use winime::sources::{PINYIN, US};
use winime::worker::{Input, Output};

/// The file with one binding changed, and what is said about it.
fn problems_with(change: impl FnOnce(&mut Value)) -> Vec<String> {
    Program::with(&settings_of(change), Ok(sources())).problems()
}

fn trigger(code: i64, name: &str) -> Value {
    json!({"kind": "oneShotModifier", "gesture": "tap", "keyCode": code, "keyName": name, "modifiers": []})
}

#[test]
fn the_settings_of_a_first_run_have_the_two_slots_and_the_two_keys() {
    let program = Program::new();
    assert_eq!(program.problems(), Vec::<String>::new());
    let file: Value = serde_json::from_str(&settings_of(|_| {})).unwrap();
    assert_eq!(file["inputSources"]["english"]["preferredIDs"], json!([US]));
    assert_eq!(file["inputSources"]["chinese"]["preferredIDs"], json!([PINYIN]));
    assert_eq!(file["inputSources"]["chinese"].get("fallbackLanguage"), None);
}

#[test]
fn keys_that_were_exchanged_work_from_then_on() {
    let mut program = Program::new();
    program.tap(LEFT_CTRL).wait(1.0);
    let exchanged = settings_of(|file| {
        let first = file["bindings"][0]["trigger"].take();
        file["bindings"][0]["trigger"] = file["bindings"][1]["trigger"].take();
        file["bindings"][1]["trigger"] = first;
    });
    program.send(Input::File(Ok(exchanged.into_bytes()))).tap(LEFT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, ENGLISH), (NOTEPAD, CHINESE)]);
}

#[test]
fn a_key_this_version_does_not_take_is_refused_by_name_and_the_other_binding_works() {
    let chord = json!({"kind": "keyPress", "keyCode": 49, "keyName": "space", "modifiers": ["control"]});
    let mut double = trigger(59, "left-control");
    double["gesture"] = "doubleTap".into();
    let cases = [
        (trigger(60, "right-shift"), "binding 1 (right Shift)", "Pinyin uses Shift"),
        (trigger(55, "left-command"), "binding 1 (left Win)", "start menu"),
        (trigger(61, "right-option"), "binding 1 (right Alt)", "menu bar"),
        (trigger(57, "caps-lock"), "binding 1 (Caps Lock)", "left or the right Ctrl"),
        (trigger(162, "left-control"), "binding 1 (left-control)", "left or the right Ctrl"),
        (trigger(59, "leftctrl"), "binding 1 (left Ctrl)", "keyCode 59 is left-control, but keyName says leftctrl"),
        (double, "binding 1 (double left Ctrl)", "no double tap"),
        (chord, "binding 1 (control+space)", "no keys pressed together"),
    ];
    for (trigger, which, why) in cases {
        let file = settings_of(|file| file["bindings"][0]["trigger"] = trigger.clone());
        let mut program = Program::with(&file, Ok(sources()));
        let problems = program.problems();
        assert!(problems.len() == 1 && problems[0].starts_with(which) && problems[0].contains(why), "{problems:?}");
        program.tap(LEFT_CTRL).tap(RIGHT_CTRL).wait(1.0);
        assert_eq!(program.asked(), [(NOTEPAD, CHINESE)], "{which}");
    }
}

#[test]
fn an_action_this_version_does_not_take_is_refused() {
    let peek = problems_with(|file| file["bindings"][1]["action"] = json!({"type": "showIndicator"}));
    assert_eq!(peek, ["binding 2 (right Ctrl): this version only switches to a slot"]);
    let nowhere = problems_with(|file| file["bindings"][1]["action"]["role"] = "klingon".into());
    assert_eq!(nowhere, ["slot klingon: it names no input source"]);
    let nothing = problems_with(|file| file["bindings"][1]["action"] = json!({"type": "switchInputSource"}));
    assert_eq!(nothing, ["binding 2 (right Ctrl): it names no slot"]);
}

#[test]
fn two_bindings_on_one_key_are_named_and_the_first_one_works() {
    let file = settings_of(|file| file["bindings"][1]["trigger"] = trigger(59, "left-control"));
    let mut program = Program::with(&file, Ok(sources()));
    assert_eq!(program.problems(), ["binding 2 (left Ctrl): binding 1 already has this key"]);
    program.tap(LEFT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, ENGLISH)]);
}

#[test]
fn a_binding_that_is_switched_off_is_not_looked_at() {
    let problems = problems_with(|file| {
        file["bindings"][1]["trigger"] = trigger(60, "right-shift");
        file["bindings"][1]["enabled"] = false.into();
    });
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn bindings_are_counted_as_they_stand_in_the_file_with_those_that_do_not_read() {
    let mut program = Program::new();
    let file = settings_of(|file| {
        let mut bad = file["bindings"][0].clone();
        bad["trigger"]["gesture"] = "tripleTap".into();
        let bindings = file["bindings"].as_array_mut().unwrap();
        bindings.insert(1, bad.clone());
        bindings[2]["trigger"] = trigger(60, "right-shift");
        bindings.push(bad);
    });
    // Nothing but bindings that do not read was added since, and it is said all the same.
    program.send(Input::File(Ok(file.into_bytes())));
    let problems = program.problems();
    let starts: Vec<&str> = problems.iter().map(|problem| &problem[..10]).collect();
    assert_eq!(starts, ["binding 3 ", "binding 2:", "binding 4:"], "{problems:?}");
    assert!(problems[1].contains("does not read") && problems[1].contains("gesture"), "{problems:?}");
}

#[test]
fn a_file_that_does_not_read_leaves_the_settings_in_force() {
    let mut program = Program::new();
    program.send(Input::File(Ok(b"{\"version\": 3, \"slots\": [".to_vec()))).tap(RIGHT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE)]);
    let problems = program.problems();
    assert!(problems.len() == 1 && problems[0].starts_with("settings file: "), "{problems:?}");
    assert!(problems[0].ends_with("the settings from before stay"));
    program.send(Input::File(Ok(settings_of(|_| {}).into_bytes())));
    assert_eq!(program.problems(), Vec::<String>::new());
    program.send(Input::File(Err("another program has it open".into())));
    assert_eq!(program.problems(), ["settings file: another program has it open; the settings from before stay"]);

    let mut from_the_start = Program::with("nonsense", Ok(sources()));
    from_the_start.tap(RIGHT_CTRL).tap(LEFT_CTRL).wait(1.0);
    assert_eq!(from_the_start.asked(), []);
    assert!(from_the_start.problems()[0].ends_with("no key does anything"));
}

#[test]
fn what_the_program_does_not_know_is_still_there_after_a_save() {
    let mut on_disk: Value = serde_json::from_str(&settings_of(|_| {})).unwrap();
    let places = ["", "/slots/1", "/bindings/0", "/bindings/0/trigger", "/bindings/0/action", "/inputSources/chinese"];
    for place in places {
        on_disk.pointer_mut(place).unwrap()["fromTheFuture"] = json!({"at": place});
    }
    let bytes = on_disk.to_string().into_bytes();
    let (mut config, _) = shared::read(&bytes).unwrap();
    config.shows_indicator = false;
    let saved: Value = serde_json::from_str(&shared::text_of(&config, Some(&bytes))).unwrap();
    on_disk["showSwitchIndicator"] = false.into();
    assert_eq!(saved, on_disk);
}

#[test]
fn the_indicator_can_be_turned_off() {
    let file = settings_of(|file| file["showSwitchIndicator"] = false.into());
    let mut program = Program::with(&file, Ok(sources()));
    program.tap(RIGHT_CTRL).wait(1.0);
    assert_eq!((program.asked().len(), program.shown().len()), (1, 0));
}

#[test]
fn the_same_settings_again_change_nothing() {
    let mut program = Program::new();
    let plans =
        |program: &Program| program.outputs.iter().filter(|(_, output)| matches!(output, Output::Plan(_))).count();
    let before = plans(&program);
    program.send(Input::File(Ok(settings_of(|_| {}).into_bytes()))).send(Input::Sources(Ok(sources())));
    assert_eq!(plans(&program), before);
}
