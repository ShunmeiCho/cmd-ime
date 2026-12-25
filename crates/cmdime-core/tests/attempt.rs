//! One attempt of the reliability lab: a pass has to mean that the app made the switch.

use cmdime_core::api::call;
use cmdime_core::attempt::{Plan, Route, Stroke, gesture_for};
use cmdime_core::gesture::{Arbiter, EventKind, KeyEvent};
use cmdime_core::json::Json;
use cmdime_core::lab::{Failure, Verdict, expectation_for};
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

fn plan(name: &str) -> Plan {
    Plan::new(&slot(name), &Config::default(), &installed(), false, false).expect("the slot has a source")
}

fn bound(trigger: KeyTrigger, name: &str) -> Config {
    Config { bindings: vec![Binding::new(trigger, Action::switch(slot(name)))], ..Config::default() }
}

fn judged(plan: &Plan, baseline: &str, text: &str) -> Verdict {
    plan.judge("", Some(baseline), text)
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
fn a_slot_is_switched_with_its_own_trigger() {
    let japanese = plan("japanese");
    assert_eq!((japanese.route, japanese.trigger.as_str()), (Route::App, "option+j"));
    assert_eq!(japanese.gesture.as_deref(), Some("left-option+j"));

    let mut config = bound(KeyTrigger::key_press(38, "j", &[Modifier::Option]), "japanese");
    config.bindings.push(Binding::new(KeyTrigger::one_shot(61, "right-option"), Action::switch(slot("japanese"))));
    let plan = |config: &Config| Plan::new(&slot("japanese"), config, &installed(), false, false).unwrap();
    assert_eq!(plan(&config).gesture.as_deref(), Some("right-option"), "a modifier alone comes first");
    config.bindings[1].enabled = false;
    assert_eq!(plan(&config).gesture.as_deref(), Some("left-option+j"));

    config.bindings = vec![Binding::new(KeyTrigger::one_shot(61, "right-option"), Action::toggle(slot("japanese"), slot("chinese"), None))];
    assert_eq!((plan(&config).route, plan(&config).gesture), (Route::Direct, None), "a Toggle is no trigger of the slot's own");
}

#[test]
fn a_run_that_selects_the_source_itself_does_not_go_through_the_app() {
    let plan = |itself, again| Plan::new(&slot("chinese"), &Config::default(), &installed(), itself, again).unwrap();
    assert_eq!((plan(true, false).route, plan(true, false).gesture), (Route::Direct, None));
    let again = plan(false, true);
    assert_eq!(again.route, Route::Direct);
    assert!(again.gesture.is_some(), "the trigger is still sent, and named");
}

#[test]
fn an_attempt_starts_where_a_switch_that_does_nothing_shows() {
    let english = plan("english");
    assert_eq!(english.start.source.id, PINYIN);
    assert!(!english.starts_from_target && english.is_telling);
    for name in ["chinese", "japanese"] {
        assert_eq!(plan(name).start.source.id, ABC, "{name}");
    }

    // Another Latin layout types the same letters as ABC.
    let mut sources = installed();
    sources[0] = source("com.apple.keylayout.US", "en");
    let plan = |sources: &[InputSource]| Plan::new(&slot("english"), &Config::default(), sources, false, false).unwrap();
    assert_eq!((plan(&sources).target.id.as_str(), plan(&sources).start.source.id.as_str()), ("com.apple.keylayout.US", PINYIN));

    let alone = plan(&[source(ABC, "en")]);
    assert!(alone.starts_from_target && !alone.is_telling);
    assert!(matches!(judged(&alone, "n", "nihao1"), Verdict::Unjudged(_)));
    assert!(alone.matches("nihao1"));

    // An input method the lab does not know cannot show that it had the client.
    assert!(!plan(&[source(ABC, "en"), source("com.apple.inputmethod.TCIM.Zhuyin", "zh-Hant")]).is_telling);
}

#[test]
fn a_tap_that_puts_a_start_in_its_latin_mode_rules_it_out() {
    // Without the app, a tap of Shift would leave the pinyin input method typing Latin letters by itself.
    let start = |trigger: KeyTrigger, sources: &[InputSource]| {
        let plan = Plan::new(&slot("english"), &bound(trigger, "english"), sources, false, false).unwrap();
        (plan.start.source.id, plan.is_telling)
    };
    for shift in [KeyTrigger::one_shot(56, "left-shift"), KeyTrigger::one_shot(60, "right-shift").double_tap()] {
        assert_eq!(start(shift.clone(), &installed()), (JAPANESE.to_owned(), true));
        assert_eq!(start(shift, &installed()[..2]), (ABC.to_owned(), false));
    }
    for other in [KeyTrigger::one_shot(55, "left-command"), KeyTrigger::key_press(38, "j", &[Modifier::Shift])] {
        assert_eq!(start(other, &installed()), (PINYIN.to_owned(), true));
    }
}

#[test]
fn a_layout_of_another_script_will_do_as_a_start() {
    let russian = source("com.apple.keylayout.Russian", "ru");
    let mut config = Config::default();
    config = config.adding_slot(&russian, None, None).expect("a free source").0;
    let plan = Plan::new(&slot("english"), &config, &[source(ABC, "en"), russian.clone()], false, false).unwrap();
    assert_eq!((plan.start.source.id.as_str(), plan.is_telling), (russian.id.as_str(), true));
    assert_eq!(judged(&plan, "т", "nihao1"), Verdict::Pass);
    assert!(matches!(judged(&plan, "n", "nihao1"), Verdict::Void(_)), "the Latin layout still had the client");
    assert_eq!(judged(&plan, "т", "тшрфщ1"), Verdict::Fail(Failure::ProducedWrongScript));
    assert_eq!(Plan::new(&slot("english"), &config, &[installed(), vec![russian]].concat(), false, false).unwrap().start.source.id, PINYIN);
}

#[test]
fn letters_still_being_composed_are_no_latin_layout() {
    let english = plan("english");
    assert_eq!(english.key_codes, [45, 34, 4, 0, 31, 18]);
    for (text, verdict) in [
        ("nihao1", Verdict::Pass),
        ("nihao&\n", Verdict::Pass),
        ("bcdar1", Verdict::Pass),
        ("nihao", Verdict::Fail(Failure::LeftComposing)),
        ("ni hao", Verdict::Fail(Failure::LeftComposing)),
        ("ni'hao", Verdict::Fail(Failure::LeftComposing)),
        ("你好", Verdict::Fail(Failure::ProducedWrongScript)),
        ("nihao你", Verdict::Fail(Failure::ProducedWrongScript)),
        ("", Verdict::Fail(Failure::ProducedNothing)),
    ] {
        assert_eq!(judged(&english, "你好", text), verdict, "{text}");
        assert_eq!(english.matches(text), verdict == Verdict::Pass, "{text}");
    }
    assert!(matches!(judged(&english, "nihao", "nihao1"), Verdict::Void(_)), "the start was not composing");
    assert!(matches!(judged(&english, " ", "nihao1"), Verdict::Void(_)));
    assert!(matches!(english.judge("x", Some("你好"), "nihao1"), Verdict::Void(_)));
    assert_eq!(english.judge("", None, "nihao1"), Verdict::Pass, "a run told not to look at the start");
}

#[test]
fn a_slot_the_app_did_not_switch_never_passes() {
    let config = Config { bindings: Vec::new(), ..Config::default() };
    let plan = Plan::new(&slot("chinese"), &config, &installed(), false, false).unwrap();
    assert_eq!((plan.route, plan.trigger.as_str(), plan.strokes.len()), (Route::Direct, "direct selection", 0));
    for text in ["你好", "nihao ", ""] {
        assert!(matches!(judged(&plan, "n", text), Verdict::NotThroughApp(_)), "{text}");
    }
    assert!(plan.matches("你好"), "the text is still compared");
    assert!(matches!(judged(&plan, "你", "你好"), Verdict::Void(_)), "an attempt that cannot be trusted is repeated");
}

#[test]
fn a_plan_goes_out_and_comes_back_by_name() {
    let sources: Vec<Value> = installed().iter().map(Json::write).collect();
    let config = Config::default().write();
    let mut answer = call("lab.plan", &json!({ "slot": "english", "config": config, "sources": sources }), None);
    let plan = answer["ok"].take();
    assert_eq!((&plan["route"], &plan["startsFromTarget"], &plan["expectedText"]), (&json!("app"), &json!(false), &json!("nihao1")));
    let outcome = |text: &str| {
        let mut answer = call("lab.outcome", &json!({ "plan": plan, "before": "", "baseline": "你好", "text": text }), None);
        answer["ok"].take()
    };
    assert_eq!(outcome("bcdar1"), json!({ "verdict": { "kind": "pass" }, "matched": true, "expectedText": "bcdar1" }));
    assert_eq!(
        outcome("nihao"),
        json!({ "verdict": { "kind": "fail", "failure": "leftComposing" }, "matched": false, "expectedText": "nihao1" })
    );
    let empty: Value = call("lab.plan", &json!({ "slot": "english", "config": config, "sources": [] }), None);
    assert_eq!(empty, json!({ "ok": null }));
}

#[test]
fn every_row_has_an_example_it_accepts() {
    for id in [ABC, PINYIN, JAPANESE, "com.apple.inputmethod.Korean.2SetKorean"] {
        let row = expectation_for(id).unwrap();
        assert!(row.accepts(row.example()), "{id}");
    }
}
