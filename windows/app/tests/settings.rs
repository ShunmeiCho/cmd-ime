mod common;

use cmdime_core::gesture::Arbiter;
use common::*;
use serde_json::{Value, json};
use winime::keys::{self, Held, Key};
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
    for (slot, id) in [("english", US), ("chinese", PINYIN)] {
        assert_eq!(file["inputSources"][slot]["windowsPreferredIDs"], json!([id]));
        assert_eq!(file["inputSources"][slot].get("preferredIDs"), None, "nothing is said for the Mac");
    }
    assert_eq!(file["inputSources"]["chinese"].get("fallbackLanguage"), None);
}

/// The settings of a first run with these ids for the slot of right Ctrl. None is a field that is not there.
fn with_ids(windows: Option<Value>, mac: Option<Value>) -> String {
    settings_of(|file| {
        let slot = file["inputSources"]["chinese"].as_object_mut().unwrap();
        for (field, ids) in [("windowsPreferredIDs", windows), ("preferredIDs", mac)] {
            slot.remove(field);
            slot.extend(ids.map(|ids| (field.to_owned(), ids)));
        }
    })
}

/// What the field of the Mac may hold: nothing, sources of either system, and what is no list of ids.
fn of_the_mac() -> Vec<Option<Value>> {
    let lists = [json!(null), json!([]), json!(["com.apple.inputmethod.SCIM.ITABC"]), json!([US]), json!([PINYIN])];
    let wrong = [json!("com.apple.keylayout.ABC"), json!(5), json!({"id": PINYIN}), json!([1, null])];
    std::iter::once(None).chain(lists.into_iter().chain(wrong).map(Some)).collect()
}

fn plans(program: &Program) -> usize {
    program.outputs.iter().filter(|(_, output)| matches!(output, Output::Plan(_))).count()
}

#[test]
fn what_the_file_says_for_the_mac_changes_nothing() {
    for mac in of_the_mac() {
        let file = with_ids(Some(json!([PINYIN])), mac.clone());
        let mut from_the_start = Program::with(&file, Ok(sources()));
        let mut meanwhile = Program::new();
        let before = plans(&meanwhile);
        meanwhile.send(Input::File(Ok(file.into_bytes())));
        assert_eq!(plans(&meanwhile), before, "{mac:?}");
        for program in [&mut from_the_start, &mut meanwhile] {
            program.tap(RIGHT_CTRL).wait(1.0).tap(LEFT_CTRL).wait(1.0);
            assert_eq!(program.asked(), [(NOTEPAD, CHINESE), (NOTEPAD, ENGLISH)], "{mac:?}");
            assert_eq!(program.problems(), Vec::<String>::new(), "{mac:?}");
        }
    }
}

#[test]
fn a_slot_without_a_source_for_windows_takes_none_from_the_mac() {
    for windows in [None, Some(json!(null)), Some(json!([]))] {
        for mac in of_the_mac() {
            let file = with_ids(windows.clone(), mac.clone());
            let mut from_the_start = Program::with(&file, Ok(sources()));
            let mut meanwhile = Program::new();
            meanwhile.send(Input::File(Ok(file.into_bytes())));
            for program in [&mut from_the_start, &mut meanwhile] {
                program.tap(RIGHT_CTRL).wait(1.0).tap(LEFT_CTRL).wait(1.0);
                assert_eq!(program.asked(), [(NOTEPAD, ENGLISH)], "{windows:?} {mac:?}");
                assert_eq!(program.problems(), ["slot Chinese (right Ctrl): it names no input source"]);
            }
            // It works again as soon as the file names one.
            meanwhile.send(Input::File(Ok(with_ids(Some(json!([PINYIN])), mac).into_bytes())));
            meanwhile.tap(RIGHT_CTRL).wait(1.0);
            assert_eq!(meanwhile.asked().last(), Some(&(NOTEPAD, CHINESE)));
            assert_eq!(meanwhile.problems(), Vec::<String>::new());
        }
    }
}

#[test]
fn a_wrong_field_for_windows_is_named_and_the_settings_in_force_stay() {
    for windows in [json!(PINYIN), json!(5), json!({"id": PINYIN}), json!([1])] {
        let mut program = Program::new();
        let file = with_ids(Some(windows.clone()), Some(json!([US])));
        program.send(Input::File(Ok(file.into_bytes()))).tap(RIGHT_CTRL).wait(1.0);
        assert_eq!(program.asked(), [(NOTEPAD, CHINESE)], "{windows}");
        let problems = program.problems();
        let place = "settings file: inputSources.chinese.windowsPreferredIDs";
        assert!(problems.len() == 1 && problems[0].starts_with(place), "{problems:?}");
        assert!(!problems[0].contains("0804"), "it says nothing of what stands there: {problems:?}");
    }
}

#[test]
fn a_save_leaves_what_the_file_says_for_the_mac() {
    for mac in of_the_mac() {
        let on_disk = with_ids(Some(json!([PINYIN])), mac.clone());
        let (config, _) = shared::read(on_disk.as_bytes()).unwrap();
        let saved: Value = serde_json::from_str(&shared::text_of(&config)).unwrap();
        assert_eq!(saved, serde_json::from_str::<Value>(&on_disk).unwrap(), "{mac:?}");
    }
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
    assert_eq!(nowhere, ["slot klingon (right Ctrl): it names no input source"]);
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
    let starts: Vec<&str> = problems.iter().map(|problem| problem.split(':').next().unwrap()).collect();
    assert_eq!(starts, ["binding 3 (right Shift)", "binding 2 (left Ctrl)", "binding 4 (left Ctrl)"], "{problems:?}");
    assert!(problems[1].contains("does not read") && problems[1].contains("gesture"), "{problems:?}");
    let odd = |trigger: Value| {
        problems_with(|file| file["bindings"][0] = json!({"trigger": trigger, "action": {"type": "?"}})).remove(0)
    };
    assert!(odd(json!({"keyName": "left-control"})).starts_with("binding 1 (left-control): it does not read"));
    assert!(odd(json!(7)).starts_with("binding 1 (no key that is known): it does not read"));
}

#[test]
fn a_binding_that_is_refused_for_what_it_does_still_has_its_key() {
    let file = settings_of(|file| {
        let mut peek = file["bindings"][1].clone();
        peek["action"] = json!({"type": "showIndicator"});
        file["bindings"].as_array_mut().unwrap().insert(0, peek);
    });
    let mut program = Program::with(&file, Ok(sources()));
    program.tap(RIGHT_CTRL).wait(1.0).tap(LEFT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, ENGLISH)], "the core would carry out the first one");
    let problems = program.problems();
    let expected = [
        "binding 1 (right Ctrl): this version only switches to a slot",
        "binding 3 (right Ctrl): binding 1 already has this key",
    ];
    assert_eq!(problems, expected);
}

#[test]
fn a_binding_the_core_never_finds_leaves_its_key_to_the_next_one() {
    for gesture in ["tap", "doubleTap"] {
        let file = settings_of(|file| {
            let mut wrong = file["bindings"][1].clone();
            wrong["trigger"]["keyName"] = "left-control".into();
            wrong["trigger"]["gesture"] = gesture.into();
            file["bindings"].as_array_mut().unwrap().insert(0, wrong);
        });
        assert_eq!(by_the_core(&file, 1), ["chinese"]);
        let mut program = Program::with(&file, Ok(sources()));
        program.tap(RIGHT_CTRL).wait(1.0);
        assert_eq!((program.asked(), program.problems().len()), (vec![(NOTEPAD, CHINESE)], 1), "{gesture}");
    }
}

/// The slots the core switches to when right Ctrl is tapped so many times, 60 ms apart.
fn by_the_core(file: &str, taps: usize) -> Vec<String> {
    let (config, _) = shared::read(file.as_bytes()).unwrap();
    let mut arbiter = Arbiter::new(config.bindings.clone());
    let moves = (0..2 * taps).map(|step| (step % 2 == 0, 1.0 + 0.06 * step as f64));
    let held = |is_held| Held::ask(|key| is_held && key == RIGHT_CTRL);
    let events = moves.map(|(is_down, at)| keys::event(Key::of(RIGHT_CTRL), is_down, held(!is_down), at, at).unwrap());
    let fired = events.flat_map(|event| arbiter.handle(&event).fired().collect::<Vec<_>>());
    fired.map(|fired| config.bindings[fired.binding].action.role.clone().unwrap().0).collect()
}

#[test]
fn a_key_with_a_double_tap_does_nothing_at_all() {
    for place in [0, 2] {
        let file = settings_of(|file| {
            let mut double = file["bindings"][1].clone();
            double["trigger"]["gesture"] = "doubleTap".into();
            double["action"]["role"] = "english".into();
            file["bindings"].as_array_mut().unwrap().insert(place, double);
        });
        assert_eq!(by_the_core(&file, 2), ["english"], "it waits for the second tap");
        let mut program = Program::with(&file, Ok(sources()));
        program.tap(RIGHT_CTRL).wait(0.06).tap(RIGHT_CTRL).wait(1.0);
        assert_eq!(program.asked(), []);
        let problems = program.problems().join("\n");
        assert!(
            problems.contains("no double tap") && problems.contains("wants a double tap of this key"),
            "{problems}"
        );
        program.tap(LEFT_CTRL).wait(1.0);
        assert_eq!(program.asked(), [(NOTEPAD, ENGLISH)], "the other key goes on");
    }
}

#[test]
fn a_tap_ends_with_the_settings_that_are_there_then() {
    let mut program = Program::new();
    let file = settings_of(|file| file["bindings"][1]["action"]["role"] = "english".into());
    program.press(RIGHT_CTRL).wait(0.05).send(Input::File(Ok(file.into_bytes()))).release(RIGHT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, ENGLISH)]);
    program.send(Input::Status { caller: 1 });
    assert!(program.answers()[0].2.contains("left Ctrl and right Ctrl: English (US)"), "{:?}", program.answers());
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
fn unknown_fields_roundtrip_through_a_save() {
    let mut on_disk: Value = serde_json::from_str(&settings_of(|_| {})).unwrap();
    let places = ["", "/slots/1", "/bindings/0", "/bindings/0/trigger", "/bindings/0/action", "/inputSources/chinese"];
    for place in places {
        on_disk.pointer_mut(place).unwrap()["fromTheFuture"] = json!({"at": place});
    }
    let bytes = on_disk.to_string().into_bytes();
    let (mut config, _) = shared::read(&bytes).unwrap();
    config.shows_indicator = false;
    let saved: Value = serde_json::from_str(&shared::text_of(&config)).unwrap();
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
    let before = plans(&program);
    program.send(Input::File(Ok(settings_of(|_| {}).into_bytes()))).send(Input::Sources(Ok(sources())));
    assert_eq!(plans(&program), before);
}
