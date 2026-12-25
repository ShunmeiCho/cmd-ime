mod common;

use common::*;
use lab::judge::{Calibrated, Expect, hkl_on_target, judge, off_target};
use lab::model::{CallResult, OffTarget, Path, SourceKind, Start, StateResult, TextResult, UNREAD};
use lab::protocol::Protocol;
use serde_json::{Value, json};

fn fresh(protocol: &Protocol) -> Expect<'_> {
    Expect { start: Start::Fresh, ..expect(protocol, Path::Message) }
}

fn text_of(value: Value) -> TextResult {
    let protocol = protocol();
    judge(&raw(value), &expect(&protocol, Path::Message)).text
}

fn call_of(path: Path, returns: Value) -> CallResult {
    let protocol = protocol();
    judge(&raw(with(raw_json("你好"), "returns", returns)), &expect(&protocol, path)).call
}

fn state_of(state: Value) -> (StateResult, Option<OffTarget>) {
    let protocol = protocol();
    let raw = raw(with(raw_json("nihao "), "pre", state));
    let expect = expect(&protocol, Path::Message);
    (judge(&raw, &expect).state, off_target(&raw, &expect))
}

#[test]
fn j01_text_invalid_when_the_focus_changed() {
    let lost = json!([focus("start", true), focus("key 3", false)]);
    assert_eq!(text_of(with(raw_json("nihao "), "focus", lost)), TextResult::Invalid);
}

#[test]
fn j01_text_invalid_when_the_window_noted_that_it_lost_the_focus() {
    let noted = |kind: &str| text_of(with(raw_json("你好"), "composition", json!([{"kind": "char"}, {"kind": kind}])));
    assert_eq!(noted("focus_lost"), TextResult::Invalid, "every check found it in its place");
    assert_eq!(noted("composition_end"), TextResult::Correct);
    assert_eq!(text_of(without(raw_json("你好"), "composition")), TextResult::Correct, "other programs note nothing");
}

#[test]
fn j01_text_invalid_when_the_baseline_failed() {
    for text in ["\n啊不错", "\nab", ""] {
        assert_eq!(text_of(with(raw_json("你好"), "baseline_text", json!(text))), TextResult::Invalid, "{text}");
    }
}

#[test]
fn j01_text_invalid_when_an_untyped_start_was_not_on_the_source() {
    let protocol = protocol();
    let mut expect = fresh(&protocol);
    let started = |state: Value| raw(with(raw_json("你好"), "baseline_state", state));
    assert_eq!(judge(&started(on_latin()), &expect).text, TextResult::Correct);
    assert_eq!(judge(&started(on_pinyin()), &expect).text, TextResult::Invalid);
    assert_eq!(judge(&started(unread()), &expect).text, TextResult::Invalid);
    expect.calibrated.source_state = state(unread());
    assert_eq!(judge(&started(on_latin()), &expect).text, TextResult::Invalid);
    // What was typed does not matter here, because nothing was.
    let unasked = |key: &str| judge(&raw(without(raw_json("你好"), key)), &fresh(&protocol)).text;
    assert_eq!(unasked("baseline_text"), TextResult::Correct);
    assert_eq!(unasked("baseline_state"), TextResult::Undecided);
}

#[test]
fn j01_a_start_state_with_a_reading_missing_is_undecided_and_one_that_differs_is_invalid() {
    let protocol = protocol();
    let latin = fresh(&protocol);
    let started =
        |state: Value, expect: &Expect| judge(&raw(with(raw_json("你好"), "baseline_state", state)), expect).text;
    let unread = with(on_latin(), "hkl", json!(UNREAD));
    for state in [without(on_latin(), "hkl"), with(on_latin(), "hkl", json!(1033)), json!({}), json!("0x04090409")] {
        assert_eq!(started(state.clone(), &latin), TextResult::Undecided, "{state}");
    }
    assert_eq!(started(unread, &latin), TextResult::Invalid, "it was asked for and could not be read");
    assert_eq!(started(json!({"hkl": "0x04090409"}), &latin), TextResult::Correct, "a layout has no other reading");

    // A source that is an input method has three.
    let service = Expect { source_kind: SourceKind::Tip, ..fresh(&protocol) };
    let service = Expect { calibrated: Calibrated { source_state: state(on_pinyin()), ..calibrated() }, ..service };
    assert_eq!(started(on_pinyin(), &service), TextResult::Correct);
    for key in ["hkl", "tsf", "mode"] {
        assert_eq!(started(without(on_pinyin(), key), &service), TextResult::Undecided, "{key}");
        assert_eq!(started(with(on_pinyin(), key, json!(UNREAD)), &service), TextResult::Invalid, "{key}");
        let others = ["hkl", "tsf", "mode"].into_iter().filter(|other| *other != key);
        for other in others {
            let state = with(without(on_pinyin(), key), other, json!("another"));
            assert_eq!(started(state, &service), TextResult::Invalid, "{other} differs beside a missing {key}");
        }
    }
}

#[test]
fn j01_text_invalid_when_nobody_could_type_there() {
    let protocol = protocol();
    let locked = Expect { interactive: false, ..expect(&protocol, Path::Message) };
    assert_eq!(judge(&raw(raw_json("你好")), &locked).text, TextResult::Invalid);
    assert_eq!(text_of(with(raw_json("你好"), "permission", json!("target above tool"))), TextResult::Invalid);
}

#[test]
fn j01_text_invalid_when_events_were_not_injected() {
    assert_eq!(text_of(with(raw_json("你好"), "injected_events", json!(11))), TextResult::Invalid);
}

#[test]
fn j01_text_invalid_comes_before_missing_fields() {
    let lost = json!({"focus": [focus("key 1", false)]});
    assert_eq!(text_of(lost), TextResult::Invalid);
}

#[test]
fn j01_text_invalid_is_seen_beside_a_check_that_cannot_be_read() {
    let lost = focus("key 2", false);
    let good = focus("key 1", true);
    let halves = ["step", "ok", "window", "control", "document"].map(|key| without(good.clone(), key));
    let others = [with(good.clone(), "ok", json!("yes")), json!("key 1"), json!(null)];
    for broken in halves.into_iter().chain(others) {
        for checks in [json!([lost, broken]), json!([broken, lost])] {
            assert_eq!(text_of(with(raw_json("nihao "), "focus", checks)), TextResult::Invalid, "{broken}");
        }
        let checks = json!([good, broken]);
        assert_eq!(text_of(with(raw_json("nihao "), "focus", checks)), TextResult::Undecided, "{broken}");
    }
    let half = json!([without(lost, "control")]);
    assert_eq!(text_of(with(raw_json("nihao "), "focus", half)), TextResult::Invalid);
}

#[test]
fn j01_one_value_of_the_wrong_type_does_not_hide_the_others() {
    let protocol = protocol();
    let started = |state: Value| judge(&raw(with(raw_json("你好"), "baseline_state", state)), &fresh(&protocol)).text;
    assert_eq!(started(with(on_pinyin(), "tsf", json!(5))), TextResult::Invalid, "it was not on the source");
    assert_eq!(state_of(with(on_latin(), "mode", json!([]))), (StateResult::NotTarget, Some(OffTarget::Old)));
    assert_eq!(state_of(with(on_pinyin(), "mode", json!(5))), (StateResult::Partial, None));
}

#[test]
fn j01_text_undecided_when_a_last_read_failed() {
    let mut value = raw_json("nihao ");
    value["reads"][2] = failed_read_at(500);
    assert_eq!(text_of(value), TextResult::Undecided);
}

#[test]
fn j01_text_undecided_when_it_never_settled() {
    let mut changing = raw_json("nihao ");
    changing["reads"][2]["text"] = json!("你好");
    assert_eq!(text_of(changing), TextResult::Undecided, "still changing");

    let mut brief = raw_json("nihao ");
    brief["reads"][2] = read_at(499, "nihao ");
    assert_eq!(text_of(brief), TextResult::Undecided, "the agreeing reads span less than asked");

    let mut few = raw_json("nihao ");
    few["reads"].as_array_mut().unwrap().remove(1);
    assert_eq!(text_of(few), TextResult::Undecided, "one read short");

    let mut early = raw_json("nihao ");
    early["reads"][0] = read_at(-1, "nihao ");
    assert_eq!(text_of(early), TextResult::Undecided, "a read before the commit key");
}

#[test]
fn j01_text_the_first_read_when_the_time_is_up_is_the_last_one_that_counts() {
    let read = |times: &[i64], text: &str| times.iter().map(|ms| read_at(*ms, text)).collect::<Vec<_>>();
    let judged = |reads: Vec<Value>| text_of(with(raw_json("你好"), "reads", json!(reads)));
    // 300 ms are not enough, and the read that would make it 400 comes too late.
    let late = read(&[2700, 2800, 2900, 3000], "你好");
    assert_eq!(judged(late.clone()), TextResult::Undecided);
    assert_eq!(judged([late.clone(), read(&[3100, 3200], "你好")].concat()), TextResult::Undecided);
    // One that lies just before the end is not the last one.
    let mut early = late;
    early[3] = json!({"time": lab::clock::Stamp(1_798_765_200_000_000 + 2_999_999), "ok": true, "text": "你好"});
    assert_eq!(judged([early, read(&[3100], "你好")].concat()), TextResult::Correct);
    // What was settled by then stays so, whatever came after it.
    let settled = read(&[2600, 2800, 3050], "你好");
    assert_eq!(judged([settled, read(&[3100], "nihao ")].concat()), TextResult::Correct);
}

#[test]
fn j01_text_an_early_failed_read_does_not_matter_once_settled() {
    let mut value = raw_json("nihao ");
    value["reads"].as_array_mut().unwrap().insert(0, failed_read_at(10));
    assert_eq!(text_of(value), TextResult::Old);
}

#[test]
fn j01_text_settles_on_many_quick_reads_as_well_as_on_three_slow_ones() {
    let quick = (1..=5).map(|step| read_at(step * 100, "nihao "));
    assert_eq!(text_of(with(raw_json(""), "reads", quick.collect())), TextResult::Old);
    let mut gap = raw_json("nihao ");
    gap["reads"][1] = failed_read_at(300);
    assert_eq!(text_of(gap), TextResult::Undecided, "a failed read in between");
}

#[test]
fn j01_text_undecided_when_it_may_not_be_committed() {
    for text in ["nihao", "你好", "nihao "] {
        assert_eq!(text_of(with(raw_json(text), "committed", json!(false))), TextResult::Undecided, "{text}");
    }
}

#[test]
fn j01_text_undecided_when_a_raw_field_is_missing_or_mistyped() {
    let fields = [
        "permission",
        "focus",
        "baseline_text",
        "returns",
        "pre",
        "post",
        "scancodes",
        "expected_events",
        "injected_events",
        "submit_time",
        "reads",
        "stable",
        "committed",
        "commit_evidence",
    ];
    for field in fields {
        assert_eq!(text_of(without(raw_json("nihao "), field)), TextResult::Undecided, "{field} missing");
        assert_eq!(text_of(with(raw_json("nihao "), field, json!(-1))), TextResult::Undecided, "{field} mistyped");
    }
    assert_eq!(
        text_of(with(raw_json("nihao "), "permission", json!("unknown"))),
        TextResult::Undecided,
        "no such word"
    );
    assert_eq!(text_of(with(raw_json("nihao "), "focus", json!([]))), TextResult::Undecided, "no focus check");
    assert_eq!(text_of(with(raw_json("nihao "), "commit_evidence", json!(""))), TextResult::Undecided, "no evidence");
    for key in ["hkl", "tsf", "mode"] {
        for state in ["pre", "post"] {
            let half = with(raw_json("nihao "), state, without(on_pinyin(), key));
            assert_eq!(text_of(half), TextResult::Undecided, "{key} was never asked for in {state}");
            let unread = with(raw_json("nihao "), state, with(on_pinyin(), key, json!(UNREAD)));
            assert_eq!(text_of(unread), TextResult::Old, "{key} was asked for in {state} and could not be read");
        }
    }
}

#[test]
fn j01_text_undecided_when_other_keys_than_the_probe_were_sent() {
    let mut value = raw_json("nihao ");
    value["expected_events"] = json!(10);
    value["injected_events"] = json!(10);
    assert_eq!(text_of(value), TextResult::Undecided);
    for codes in [json!([]), json!([0x31, 0x17, 0x23, 0x1e, 0x18]), json!([0x31, 0x17, 0x23, 0x1e, 0x39, 0x18])] {
        assert_eq!(text_of(with(raw_json("nihao "), "scancodes", codes.clone())), TextResult::Undecided, "{codes}");
    }
}

#[test]
fn j01_text_undecided_when_more_events_were_injected_than_the_keys_make() {
    assert_eq!(text_of(with(raw_json("nihao "), "injected_events", json!(24))), TextResult::Undecided);
}

#[test]
fn j01_text_undecided_unless_there_is_one_return_value_for_every_call_of_the_path() {
    let protocol = protocol();
    for (path, right) in [
        (Path::Message, 1..=1),
        (Path::Profile, 1..=1),
        (Path::Both, 2..=2),
        (Path::Pretended, 1..=1),
        (Path::Product, 0..=1),
        (Path::Control, 0..=0),
        (Path::Preset, 0..=0),
    ] {
        for count in 0..=3 {
            let raw = raw(with(raw_json("nihao "), "returns", json!(vec!["0x1"; count])));
            let wanted = if right.contains(&count) { TextResult::Old } else { TextResult::Undecided };
            assert_eq!(judge(&raw, &expect(&protocol, path)).text, wanted, "{path:?} with {count}");
        }
    }
}

#[test]
fn j01_text_undecided_unless_the_record_says_it_was_stable() {
    assert_eq!(text_of(with(raw_json("nihao "), "stable", json!(false))), TextResult::Undecided);
}

#[test]
fn j01_text_old() {
    assert_eq!(text_of(raw_json("nihao ")), TextResult::Old);
}

#[test]
fn j01_text_does_not_depend_on_how_an_editor_keeps_spaces_and_lines() {
    assert_eq!(text_of(raw_json("nihao\u{a0}")), TextResult::Old);
    assert_eq!(text_of(with(raw_json("nihao "), "baseline_text", json!("\r\nabc"))), TextResult::Old);
}

#[test]
fn j01_text_correct() {
    assert_eq!(text_of(raw_json("你好")), TextResult::Correct);
    assert_eq!(text_of(raw_json("拟好")), TextResult::Other, "another candidate is not the expected text");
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
    let mut expect = expect(&protocol, Path::Message);
    expect.calibrated.leak_tail = None;
    assert_eq!(judge(&raw(raw_json("n爱好")), &expect).text, TextResult::Other);
}

#[test]
fn j01_text_empty_even_when_the_commit_is_unknown() {
    assert_eq!(text_of(raw_json("")), TextResult::Empty);
    assert_eq!(text_of(with(raw_json(""), "committed", json!(false))), TextResult::Empty);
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
    assert_eq!(call_of(Path::Preset, json!([])), CallResult::None);
    assert_eq!(call_of(Path::Message, json!([])), CallResult::Rejected);
}

#[test]
fn j01_call_ok_and_rejected_for_the_message() {
    assert_eq!(call_of(Path::Message, json!(["0x1"])), CallResult::Ok);
    for returns in [json!(["0x0"]), json!(["yes"]), json!(["1"]), json!(["0x1", "0x1"])] {
        assert_eq!(call_of(Path::Message, returns.clone()), CallResult::Rejected, "{returns}");
    }
}

#[test]
fn j01_call_ok_only_for_s_ok_from_the_profile_manager() {
    assert_eq!(call_of(Path::Profile, json!(["0x00000000"])), CallResult::Ok);
    assert_eq!(call_of(Path::Profile, json!(["0x00000001"])), CallResult::Rejected, "S_FALSE");
    assert_eq!(call_of(Path::Profile, json!(["0x80004005"])), CallResult::Rejected, "E_FAIL");
}

#[test]
fn j01_call_ok_needs_both_halves_on_the_combined_path() {
    assert_eq!(call_of(Path::Both, json!(["0x00000000", "0x1"])), CallResult::Ok);
    assert_eq!(call_of(Path::Both, json!(["0x00000001", "0x1"])), CallResult::Rejected);
    assert_eq!(call_of(Path::Both, json!(["0x00000000", "0x0"])), CallResult::Rejected);
    assert_eq!(call_of(Path::Both, json!(["0x00000000"])), CallResult::Rejected);
    assert_eq!(call_of(Path::Both, json!(["0x1", "0x00000000"])), CallResult::Rejected, "the profile comes first");
}

#[test]
fn j01_call_follows_the_products_own_report() {
    assert_eq!(call_of(Path::Product, json!(["0x1"])), CallResult::Ok);
    assert_eq!(call_of(Path::Product, json!(["0x0"])), CallResult::Rejected);
    assert_eq!(call_of(Path::Product, json!([])), CallResult::None, "the product was not running");
}

#[test]
fn j01_call_of_the_pretended_switch_is_ok() {
    assert_eq!(call_of(Path::Pretended, json!(["0x1"])), CallResult::Ok);
}

#[test]
fn j01_state_target_needs_all_three_readings_of_a_text_service() {
    assert_eq!(state_of(on_pinyin()), (StateResult::Target, None));
    for missing in ["hkl", "tsf", "mode"] {
        assert_eq!(state_of(with(on_pinyin(), missing, json!(UNREAD))), (StateResult::Partial, None), "{missing}");
    }
}

#[test]
fn j01_state_not_target_says_what_it_was_instead() {
    let not = StateResult::NotTarget;
    assert_eq!(state_of(on_latin()), (not, Some(OffTarget::Old)));
    // One reading that differs is enough, whichever it is, and an unread one beside it changes nothing.
    for (key, value, instead) in [
        ("hkl", "0x04110411", OffTarget::Third),
        ("hkl", "0x04090409", OffTarget::Old),
        ("tsf", "0804:{another}{service}", OffTarget::Third),
        ("tsf", "0409:00000409", OffTarget::Old),
        ("mode", "open,latin", OffTarget::Mode),
    ] {
        let differs = with(on_pinyin(), key, json!(value));
        assert_eq!(state_of(differs.clone()), (not, Some(instead)), "{key}");
        for missing in ["hkl", "tsf", "mode"].into_iter().filter(|missing| *missing != key) {
            let half = with(differs.clone(), missing, json!(UNREAD));
            assert_eq!(state_of(half), (not, Some(instead)), "{key} differs, {missing} is unread");
        }
    }
}

#[test]
fn j01_state_of_a_layout_is_its_hkl_alone() {
    let protocol = protocol();
    let mut expect = expect(&protocol, Path::Message);
    expect.target_kind = SourceKind::Layout;
    let state = |hkl: Value| {
        let state = with(unread(), "hkl", hkl);
        judge(&raw(with(raw_json("你好"), "pre", state)), &expect).state
    };
    assert_eq!(state(json!("0x08040804")), StateResult::Target);
    assert_eq!(state(json!("0x04090409")), StateResult::NotTarget);
    assert_eq!(state(json!(UNREAD)), StateResult::Partial);
}

#[test]
fn j01_state_partial_when_the_self_test_could_not_read_the_target() {
    let protocol = protocol();
    let mut expect = expect(&protocol, Path::Message);
    expect.calibrated.target_state.insert("mode".into(), UNREAD.into());
    assert_eq!(judge(&raw(raw_json("nihao ")), &expect).state, StateResult::Partial);
    expect.calibrated.target_state.clear();
    assert_eq!(judge(&raw(raw_json("nihao ")), &expect).state, StateResult::Partial);
}

#[test]
fn a_state_that_was_not_read_is_neither_the_source_nor_the_target() {
    let protocol = protocol();
    let raw = |state: Value| raw(with(raw_json("nihao "), "pre", state));
    let mut expect = expect(&protocol, Path::Message);
    assert!(hkl_on_target(&raw(on_pinyin()), &expect));
    assert!(!hkl_on_target(&raw(on_latin()), &expect));
    assert!(!hkl_on_target(&raw(unread()), &expect));
    assert_eq!(off_target(&raw(on_latin()), &expect), Some(OffTarget::Old));
    expect.calibrated.source_state = state(unread());
    assert_eq!(off_target(&raw(on_latin()), &expect), Some(OffTarget::Third), "nothing says it is the source");
}
