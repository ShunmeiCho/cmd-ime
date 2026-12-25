//! One attempt of the reliability lab: what it sends, and how its plan goes out and comes back.

use cmdime_core::api::call;
use cmdime_core::attempt::{Stroke, gesture_for};
use cmdime_core::gesture::{Arbiter, EventKind, KeyEvent};
use cmdime_core::json::Json;
use cmdime_core::lab::expectation_for;
use cmdime_core::model::{Action, Binding, Config, InputSource, KeyTrigger, Modifier, Side, SlotId};
use serde_json::{Value, json};

const ABC: &str = "com.apple.keylayout.ABC";
const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";
const JAPANESE: &str = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese";
const LEFT_OPTION: (i64, u64) = (58, 0x8_0020);

fn source(id: &str, language: &str) -> InputSource {
    InputSource { id: id.to_owned(), name: id.to_owned(), languages: vec![language.to_owned()], is_selectable: true }
}

fn installed() -> Vec<InputSource> {
    vec![source(ABC, "en"), source(PINYIN, "zh-Hans"), source(JAPANESE, "ja")]
}

fn slot(id: &str) -> SlotId {
    SlotId::new(id)
}

/// What the running app makes of the strokes: how often the binding fires.
fn fires(trigger: &KeyTrigger) -> usize {
    let mut arbiter = Arbiter::new(vec![Binding::new(trigger.clone(), Action::switch(slot("japanese")))]);
    let (mut at, mut fired) = (1.0, 0);
    for stroke in gesture_for(trigger).1 {
        let kind = match (stroke.is_modifier, stroke.is_down) {
            (true, _) => EventKind::FlagsChanged,
            (false, true) => EventKind::KeyDown,
            (false, false) => EventKind::KeyUp,
        };
        let Stroke { key_code, flags, wait_ms, .. } = stroke;
        let event = KeyEvent { kind, key_code, flags, is_repeat: false, is_own: false, typed: None, happened_at: at, arrived_at: at };
        fired += arbiter.handle(&event).fired().count();
        at += wait_ms as f64 / 1000.0;
    }
    fired + usize::from(arbiter.deadline().is_some_and(|deadline| arbiter.wait_over(deadline + 1.0).is_some()))
}

#[test]
fn a_chord_is_sent_key_by_key_on_its_own_side() {
    let trigger = KeyTrigger::key_press(38, "j", &[Modifier::Option]);
    let (name, strokes) = gesture_for(&trigger);
    assert_eq!(name, "left-option+j");
    let moves: Vec<(i64, bool, u64)> = strokes.iter().map(|s| (s.key_code, s.is_down, s.flags)).collect();
    let (key, held) = LEFT_OPTION;
    assert_eq!(moves, [(key, true, held), (38, true, held), (38, false, held), (key, false, 0)]);

    let (name, strokes) = gesture_for(&trigger.requiring_sides([(Modifier::Option, Side::Right)].into()));
    assert_eq!((name.as_str(), strokes[0].key_code, strokes[0].flags), ("right-option+j", 61, 0x8_0040));

    let (name, strokes) = gesture_for(&KeyTrigger::key_press(38, "j", &[Modifier::Shift, Modifier::Command]));
    assert_eq!(name, "left-command+left-shift+j");
    assert_eq!(strokes.iter().map(|s| s.key_code).collect::<Vec<_>>(), [55, 56, 38, 38, 56, 55]);
    assert_eq!(strokes[4].flags, 0x10_0008, "Command is still held when Shift comes up");
}

#[test]
fn the_app_recognises_every_gesture_the_lab_sends() {
    let key = |modifiers: &[Modifier]| KeyTrigger::key_press(38, "j", modifiers);
    for trigger in [
        KeyTrigger::one_shot(55, "left-command"),
        KeyTrigger::one_shot(62, "right-control"),
        KeyTrigger::one_shot(56, "left-shift").double_tap(),
        key(&[Modifier::Option]),
        key(&[Modifier::Option]).requiring_sides([(Modifier::Option, Side::Right)].into()),
        key(&[Modifier::Command, Modifier::Control, Modifier::Shift]),
        key(&[Modifier::Fn]),
        key(&[Modifier::CapsLock, Modifier::Control]),
        KeyTrigger::key_press(79, "f18", &[]),
    ] {
        assert_eq!(fires(&trigger), 1, "{}", trigger.display_name());
    }
}

#[test]
fn a_plan_goes_out_and_comes_back_by_name() {
    let sources: Vec<Value> = installed().iter().map(Json::write).collect();
    let config = Config::default().write();
    let mut answer = call("lab.plan", &json!({ "slot": "chinese", "config": config, "sources": sources }), None);
    let plan = answer["ok"].take();
    assert_eq!((&plan["route"], &plan["startsFromTarget"], &plan["expectedText"]), (&json!("app"), &json!(false), &json!("你好")));
    let outcome = |text: &str| {
        let mut answer = call("lab.outcome", &json!({ "plan": plan, "before": "", "baseline": "n", "text": text }), None);
        answer["ok"].take()
    };
    assert_eq!(outcome("你号"), json!({ "verdict": { "kind": "pass" }, "matched": true, "expectedText": "你号" }));
    assert_eq!(
        outcome("nihao "),
        json!({ "verdict": { "kind": "fail", "failure": "producedLatin" }, "matched": false, "expectedText": "你好" })
    );
    let empty: Value = call("lab.plan", &json!({ "slot": "chinese", "config": config, "sources": [] }), None);
    assert_eq!(empty, json!({ "ok": null }));
}

#[test]
fn every_row_has_an_example_it_accepts() {
    for id in [ABC, PINYIN, JAPANESE, "com.apple.inputmethod.Korean.2SetKorean"] {
        let row = expectation_for(id).unwrap();
        assert!(row.accepts(row.example()), "{id}");
    }
}
