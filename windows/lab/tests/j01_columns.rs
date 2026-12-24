mod common;

use common::*;
use lab::judge::{judge, off_target};
use lab::model::{CallResult, OffTarget, Path, StateResult, TextResult};
use lab::protocol::{SourceKind, Start};
use serde_json::{Value, json};

fn text_of(value: Value) -> TextResult {
    let protocol = protocol();
    judge(&raw(value), &expect(&protocol, Path::A)).text
}

fn call_of(path: Path, calls: Value) -> CallResult {
    let protocol = protocol();
    judge(&raw(with(raw_json("你好"), "calls", calls)), &expect(&protocol, path)).call
}

fn state_of(state: Value) -> (StateResult, Option<OffTarget>) {
    let protocol = protocol();
    let raw = raw(with(raw_json("nihao "), "state_before", state));
    let expect = expect(&protocol, Path::A);
    (judge(&raw, &expect).state, off_target(&raw, &expect))
}

#[test]
fn j01_text_invalid_when_the_focus_changed() {
    let lost = json!([{"step": "start", "ok": true}, {"step": "key 3", "ok": false, "why": "another window"}]);
    assert_eq!(text_of(with(raw_json("nihao "), "focus", lost)), TextResult::Invalid);
}

#[test]
fn j01_text_invalid_when_the_baseline_failed() {
    for text in [json!("\n啊不错"), json!("\nab"), json!(""), Value::Null] {
        let baseline = json!({"text": text, "state": on_latin()});
        assert_eq!(text_of(with(raw_json("你好"), "baseline", baseline)), TextResult::Invalid, "{text}");
    }
}

#[test]
fn j01_text_invalid_when_an_untyped_start_was_not_on_the_source() {
    let protocol = protocol();
    let mut expect = expect(&protocol, Path::A);
    expect.start = Start::Fresh;
    let started = |state: Value| raw(with(raw_json("你好"), "baseline", json!({"text": null, "state": state})));
    assert_eq!(judge(&started(on_latin()), &expect).text, TextResult::Correct);
    assert_eq!(judge(&started(on_pinyin()), &expect).text, TextResult::Invalid);
    assert_eq!(judge(&started(json!({"hkl": null, "tsf": null, "mode": null})), &expect).text, TextResult::Invalid);
    expect.calibrated.source_state = None;
    assert_eq!(judge(&started(on_latin()), &expect).text, TextResult::Invalid);
}

#[test]
fn j01_text_invalid_when_nobody_could_type_there() {
    let locked = json!({"interactive": false, "tool_elevated": false, "target_elevated": false});
    let above = json!({"interactive": true, "tool_elevated": false, "target_elevated": true});
    assert_eq!(text_of(with(raw_json("你好"), "session", locked)), TextResult::Invalid);
    assert_eq!(text_of(with(raw_json("你好"), "session", above)), TextResult::Invalid);
}

#[test]
fn j01_text_invalid_when_events_were_not_injected() {
    assert_eq!(text_of(with(raw_json("你好"), "events_injected", json!(11))), TextResult::Invalid);
}

#[test]
fn j01_text_invalid_comes_before_missing_fields() {
    let lost = json!({"focus": [{"step": "key 1", "ok": false}]});
    assert_eq!(text_of(lost), TextResult::Invalid);
}

#[test]
fn j01_text_undecided_when_a_last_read_failed() {
    let mut value = raw_json("nihao ");
    value["reads"][2] = json!({"at_us": SPACE_AT + 500_000, "ok": false, "text": null});
    assert_eq!(text_of(value), TextResult::Undecided);
}

#[test]
fn j01_text_undecided_when_it_never_settled() {
    let mut changing = raw_json("nihao ");
    changing["reads"][2]["text"] = json!("你好");
    assert_eq!(text_of(changing), TextResult::Undecided, "still changing");

    let mut brief = raw_json("nihao ");
    brief["reads"][2]["at_us"] = json!(SPACE_AT + 499_999);
    assert_eq!(text_of(brief), TextResult::Undecided, "the agreeing reads span less than asked");

    let mut few = raw_json("nihao ");
    few["reads"].as_array_mut().unwrap().remove(1);
    assert_eq!(text_of(few), TextResult::Undecided, "one read short");

    let mut early = raw_json("nihao ");
    early["reads"][0]["at_us"] = json!(SPACE_AT - 1);
    assert_eq!(text_of(early), TextResult::Undecided, "a read before the commit key");
}

#[test]
fn j01_text_an_early_failed_read_does_not_matter_once_settled() {
    let mut value = raw_json("nihao ");
    let failed = json!({"at_us": SPACE_AT + 10, "ok": false, "text": null});
    value["reads"].as_array_mut().unwrap().insert(0, failed);
    assert_eq!(text_of(value), TextResult::Old);
}

#[test]
fn j01_text_settles_on_many_quick_reads_as_well_as_on_three_slow_ones() {
    let quick = (1..=5).map(|step| json!({"at_us": SPACE_AT + step * 100_000, "ok": true, "text": "nihao "}));
    assert_eq!(text_of(with(raw_json(""), "reads", quick.collect())), TextResult::Old);
    let mut gap = raw_json("nihao ");
    gap["reads"][1] = json!({"at_us": SPACE_AT + 300_000, "ok": false, "text": null});
    assert_eq!(text_of(gap), TextResult::Undecided, "a failed read in between");
}

#[test]
fn j01_text_undecided_when_it_may_not_be_committed() {
    let open = json!({"confirmed": false, "by": "composition-messages"});
    for text in ["nihao", "你好", "nihao "] {
        assert_eq!(text_of(with(raw_json(text), "commit", open.clone())), TextResult::Undecided, "{text}");
    }
}

#[test]
fn j01_text_undecided_when_a_raw_field_is_missing_or_mistyped() {
    let fields = [
        "session",
        "baseline",
        "calls",
        "state_before",
        "state_after",
        "keys",
        "events_expected",
        "events_injected",
        "commit_at_us",
        "focus",
        "reads",
        "commit",
    ];
    for field in fields {
        assert_eq!(text_of(without(raw_json("nihao "), field)), TextResult::Undecided, "{field} missing");
        assert_eq!(text_of(with(raw_json("nihao "), field, json!("?"))), TextResult::Undecided, "{field} mistyped");
    }
    assert_eq!(text_of(with(raw_json("nihao "), "focus", json!([]))), TextResult::Undecided, "no focus check");
    assert_eq!(text_of(with(raw_json("nihao "), "keys", json!([]))), TextResult::Undecided, "no key");
    let half = json!({"hkl": "0x04090409", "tsf": null});
    assert_eq!(text_of(with(raw_json("nihao "), "state_before", half)), TextResult::Undecided, "no mode key");
}

#[test]
fn j01_text_undecided_when_the_event_count_is_not_the_probes() {
    let mut value = raw_json("nihao ");
    value["events_expected"] = json!(10);
    value["events_injected"] = json!(10);
    assert_eq!(text_of(value), TextResult::Undecided);
}

#[test]
fn j01_text_old() {
    assert_eq!(text_of(raw_json("nihao ")), TextResult::Old);
}

#[test]
fn j01_text_correct_for_every_accepted_target_text() {
    assert_eq!(text_of(raw_json("你好")), TextResult::Correct);
    assert_eq!(text_of(raw_json("拟好")), TextResult::Correct);
}

#[test]
fn j01_text_first_key_leak() {
    assert_eq!(text_of(raw_json("n爱好")), TextResult::FirstKeyLeak);
    assert_eq!(text_of(raw_json("n")), TextResult::Other, "nothing after the leaked key");
    assert_eq!(text_of(raw_json("n爱 ")), TextResult::Other, "the rest is not the target's");
    assert_eq!(text_of(raw_json("爱好")), TextResult::Other, "nothing leaked");
}

#[test]
fn j01_text_first_key_leak_needs_a_known_tail() {
    let protocol = protocol();
    let mut expect = expect(&protocol, Path::A);
    expect.calibrated.leak_tails.clear();
    assert_eq!(judge(&raw(raw_json("n爱好")), &expect).text, TextResult::Other);
}

#[test]
fn j01_text_empty_even_when_the_commit_is_unknown() {
    assert_eq!(text_of(raw_json("")), TextResult::Empty);
    let open = json!({"confirmed": false, "by": "none"});
    assert_eq!(text_of(with(raw_json(""), "commit", open)), TextResult::Empty);
}

#[test]
fn j01_text_other_for_mixed_and_unknown_text() {
    for text in ["ni好", "nihao", "ni'hao", "你好 ", "привет", " "] {
        assert_eq!(text_of(raw_json(text)), TextResult::Other, "{text}");
    }
}

#[test]
fn j01_call_none_only_for_the_system_keys() {
    assert_eq!(call_of(Path::Control, json!([])), CallResult::None);
    assert_eq!(call_of(Path::Held, json!([])), CallResult::None);
    assert_eq!(call_of(Path::A, json!([])), CallResult::Rejected);
}

#[test]
fn j01_call_ok_and_rejected_for_the_message() {
    assert_eq!(call_of(Path::A, json!([post("0x1")])), CallResult::Ok);
    assert_eq!(call_of(Path::A, json!([post("0x0")])), CallResult::Rejected);
    assert_eq!(call_of(Path::A, json!([post("yes")])), CallResult::Rejected);
    assert_eq!(call_of(Path::A, json!([activate("0x00000000")])), CallResult::Rejected);
}

#[test]
fn j01_call_ok_only_for_s_ok_from_the_profile_manager() {
    assert_eq!(call_of(Path::B, json!([activate("0x00000000")])), CallResult::Ok);
    assert_eq!(call_of(Path::B, json!([activate("0x00000001")])), CallResult::Rejected, "S_FALSE");
    assert_eq!(call_of(Path::B, json!([activate("0x80004005")])), CallResult::Rejected, "E_FAIL");
    assert_eq!(call_of(Path::B, json!([post("0x1")])), CallResult::Rejected);
}

#[test]
fn j01_call_ok_needs_both_halves_on_the_combined_path() {
    assert_eq!(call_of(Path::C, json!([activate("0x00000000"), post("0x1")])), CallResult::Ok);
    assert_eq!(call_of(Path::C, json!([activate("0x00000001"), post("0x1")])), CallResult::Rejected);
    assert_eq!(call_of(Path::C, json!([activate("0x00000000"), post("0x0")])), CallResult::Rejected);
    assert_eq!(call_of(Path::C, json!([activate("0x00000000")])), CallResult::Rejected);
}

#[test]
fn j01_call_follows_the_products_own_report() {
    let said = |ret: &str| json!([{"api": "product", "ret": ret, "at_us": 1, "done_us": 2}]);
    assert_eq!(call_of(Path::Product, said("0x1")), CallResult::Ok);
    assert_eq!(call_of(Path::Product, said("0x0")), CallResult::Rejected);
}

#[test]
fn j01_call_of_the_pretended_switch_is_ok() {
    let pretended = json!([{"api": "pretend", "ret": "0x1", "at_us": 1, "done_us": 2}]);
    assert_eq!(call_of(Path::NotSwitched, pretended), CallResult::Ok);
}

#[test]
fn j01_state_target_needs_all_three_readings_of_a_text_service() {
    assert_eq!(state_of(on_pinyin()), (StateResult::Target, None));
    for missing in ["hkl", "tsf", "mode"] {
        assert_eq!(state_of(with(on_pinyin(), missing, Value::Null)), (StateResult::Partial, None), "{missing}");
    }
}

#[test]
fn j01_state_not_target_says_what_it_was_instead() {
    let not = StateResult::NotTarget;
    assert_eq!(state_of(on_latin()), (not, Some(OffTarget::Old)));
    let third = with(on_pinyin(), "hkl", json!("0x04110411"));
    assert_eq!(state_of(third), (not, Some(OffTarget::Third)));
    let latin_mode = with(on_pinyin(), "mode", json!("open,latin"));
    assert_eq!(state_of(latin_mode), (not, Some(OffTarget::Mode)));
}

#[test]
fn j01_state_not_target_comes_before_partial() {
    let known = json!({"hkl": "0x04090409", "tsf": null, "mode": null});
    assert_eq!(state_of(known), (StateResult::NotTarget, Some(OffTarget::Old)));
}

#[test]
fn j01_state_of_a_layout_is_its_hkl_alone() {
    let protocol = protocol();
    let mut expect = expect(&protocol, Path::A);
    expect.target_kind = SourceKind::Layout;
    let state = |hkl: Value| {
        let state = json!({"hkl": hkl, "tsf": null, "mode": null});
        judge(&raw(with(raw_json("你好"), "state_before", state)), &expect).state
    };
    assert_eq!(state(json!("0x08040804")), StateResult::Target);
    assert_eq!(state(json!("0x04090409")), StateResult::NotTarget);
    assert_eq!(state(Value::Null), StateResult::Partial);
}

#[test]
fn j01_state_partial_when_the_self_test_could_not_read_the_target() {
    let protocol = protocol();
    let mut expect = expect(&protocol, Path::A);
    expect.calibrated.target_state.as_mut().unwrap().mode = None;
    assert_eq!(judge(&raw(raw_json("nihao ")), &expect).state, StateResult::Partial);
    expect.calibrated.target_state = None;
    assert_eq!(judge(&raw(raw_json("nihao ")), &expect).state, StateResult::Partial);
}
