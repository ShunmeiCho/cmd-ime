//! What the reliability lab types, how it judges what came out, and what it says about a run.

use cmdime_core::api::call;
use cmdime_core::lab::*;
use serde_json::{Value, json};

const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";

fn ok(name: &str, input: Value) -> Value {
    let mut answer = call(name, &input, None);
    assert!(answer.get("error").is_none(), "{name}: {answer}");
    answer["ok"].take()
}

#[test]
fn a_source_is_known_by_the_start_of_its_id() {
    for (source, letters) in [
        (PINYIN, Some("nihao")),
        ("com.apple.inputmethod.SCIM.ITABC.Something", Some("nihao")),
        ("com.apple.inputmethod.SCIM", None),
        ("im.rime.inputmethod.Squirrel.Hans", Some("nihao")),
        ("im.rime.inputmethod.Squirrel", None),
        ("com.google.inputmethod.Japanese.base", Some("aiu")),
        ("com.apple.inputmethod.Korean.2SetKorean", Some("dks")),
        ("com.apple.inputmethod.TCIM.Zhuyin", None),
        ("", None),
    ] {
        assert_eq!(expectation_for(source).map(|e| e.letters), letters.map(str::to_owned), "{source}");
    }
}

#[test]
fn only_a_latin_layout_is_expected_to_type_latin() {
    for layout in ["ABC", "US", "French", "Dvorak-Left"] {
        assert_eq!(expectation_for(&format!("com.apple.keylayout.{layout}")), Some(Expectation::keyboard_layout()), "{layout}");
    }
    for layout in ["Russian", "Greek", "Hebrew", "abc", "ABC ", "", "ABC\u{301}"] {
        assert_eq!(expectation_for(&format!("com.apple.keylayout.{layout}")), None, "{layout}");
    }
}

#[test]
fn text_is_accepted_for_one_character_in_a_range_with_both_ends() {
    let han = Expectation::pinyin();
    for (text, is_accepted) in
        [("\u{4E00}", true), ("\u{9FFF}", true), ("\u{A000}", false), ("\u{3400}", true), ("ni 好", true), ("nihao", false), ("", false)]
    {
        assert_eq!(han.accepts(text), is_accepted, "{text}");
    }
    assert!(Expectation::japanese().accepts("あ"));
    assert!(!Expectation::japanese().accepts("한"));
    assert!(Expectation::korean().accepts("한"));
    assert!(Expectation::keyboard_layout().accepts("~") && !Expectation::keyboard_layout().accepts("\u{7F}"));
}

#[test]
fn a_latin_mode_goes_by_the_text_a_source_gives() {
    assert_eq!(LatinMode::of("com.google.inputmethod.Japanese.base"), Some(LatinMode::JAPANESE));
    assert_eq!(LatinMode::of(PINYIN), Some(LatinMode::PINYIN));
    assert_eq!(LatinMode::of("com.apple.keylayout.ABC"), None);
    assert_eq!(LatinMode::of("com.apple.inputmethod.Korean.2SetKorean"), None);
    for (probe, holds) in [("a ", true), ("\na\n", true), ("あ", false), ("b", false), ("", false), ("aあ", false), ("a\u{200B}", true)] {
        assert_eq!(LatinMode::holds(probe), holds, "{probe:?}");
    }
}

fn seen(before: &str, baseline: &str, text: &str) -> Observation {
    Observation { before: before.into(), baseline: baseline.into(), text: text.into() }
}

#[test]
fn an_attempt_is_judged_by_the_text_alone() {
    let pinyin = Some(Expectation::pinyin());
    let of = |observation: &Observation, expectation: &Option<Expectation>| judge(observation, expectation.as_ref());
    assert!(matches!(of(&seen("x", "n", "你好"), &pinyin), Verdict::Void(_)));
    assert!(matches!(of(&seen("", "", "你好"), &pinyin), Verdict::Void(_)));
    assert!(matches!(of(&seen("", "あ", "你好"), &pinyin), Verdict::Void(_)));
    assert!(matches!(of(&seen("", "n", "你好"), &None), Verdict::Unjudged(_)));
    assert!(matches!(of(&seen("", "n", "한"), &Some(Expectation::korean())), Verdict::Unjudged(_)));
    assert_eq!(of(&seen("", "n", " 你好\n"), &pinyin), Verdict::Pass);
    assert_eq!(of(&seen("", "n", "nihao "), &pinyin), Verdict::Fail(Failure::ProducedLatin));
    assert_eq!(of(&seen("", "n", "привет"), &pinyin), Verdict::Fail(Failure::ProducedWrongScript));
    assert_eq!(of(&seen("", "n", " \u{200B}\n"), &pinyin), Verdict::Fail(Failure::ProducedNothing));
}

#[test]
fn a_known_issue_belongs_to_one_failure_of_one_input_method() {
    let squirrel = "im.rime.inputmethod.Squirrel.Hans";
    assert!(known_issue(squirrel, Failure::ProducedLatin).is_some_and(|issue| issue.note.contains("squirrel/issues/1179")));
    assert!(known_issue(squirrel, Failure::ProducedNothing).is_none());
    assert!(known_issue(PINYIN, Failure::ProducedLatin).is_none());
}

#[test]
fn a_run_is_described_by_its_order_and_not_only_its_rate() {
    let bunched: Vec<bool> = [vec![false; 9], vec![true; 16]].concat();
    let shape = RunShape::of(&bunched);
    assert_eq!((shape.attempts, shape.failures, shape.longest_failure_streak, shape.longest_pass_streak), (25, 9, 9, 16));
    assert!(matches!(shape.clustering, Clustering::Clustered { runs: 2, .. }), "{:?}", shape.clustering);
    assert_eq!(
        shape.summary(),
        "25 attempts, 9 failed (36%); longest run of failures 9, of passes 16. Failures come in blocks: 2 runs where 12.5 would \
         be expected if each attempt stood alone. A short passing run proves little here."
    );
    let mixed: Vec<bool> = (0..20).map(|n| n % 2 == 0).collect();
    assert!(matches!(RunShape::of(&mixed).clustering, Clustering::NoPattern { runs: 20, .. }));
    assert_eq!(RunShape::of(&[true; 6]).clustering, Clustering::TooFewFailures(0));
    assert_eq!(RunShape::of(&[true, false, false, true]).clustering, Clustering::TooFewFailures(2));
    assert_eq!(RunShape::of(&[false; 3]).clustering, Clustering::EveryAttemptFailed(3));
    assert_eq!(RunShape::of(&[]).summary(), "no judged attempts");
    assert_eq!(RunShape::of(&[]).failure_rate(), 0.0);
}

/// Swift's %.1f and Rust round the same way when the number is exactly between two.
#[test]
fn an_expected_count_exactly_between_two_tenths_goes_to_the_even_one() {
    let line = |expected| Clustering::NoPattern { runs: 3, expected }.summary();
    assert!(line(6.25).contains("against 6.2 expected"), "{}", line(6.25));
    assert!(line(6.75).contains("against 6.8 expected"), "{}", line(6.75));
}

#[test]
fn only_judged_attempts_are_in_the_shape() {
    let shape = ok("lab.runShape", json!({ "outcomes": ["pass", "void", "fail", "unjudged", "fail"] }));
    assert_eq!((&shape["attempts"], &shape["failures"]), (&json!(3), &json!(2)));
    assert_eq!(
        shape["summary"],
        json!(
            "3 attempts, 2 failed (67%); longest run of failures 2, of passes 1. Only 2 failures: too few to say whether they come in runs."
        )
    );
}

#[test]
fn an_expectation_goes_out_and_comes_back() {
    let expectation = ok("lab.expectation", json!({ "source": PINYIN }));
    assert_eq!(expectation["accepted"], json!([[0x4E00, 0x9FFF], [0x3400, 0x4DBF]]));
    let judged = |text: &str| ok("lab.judge", json!({ "before": "", "baseline": "n", "text": text, "expectation": expectation }));
    assert_eq!(judged("你好"), json!({ "kind": "pass" }));
    assert_eq!(judged("nihao"), json!({ "kind": "fail", "failure": "producedLatin" }));
    assert_eq!(ok("lab.accepts", json!({ "expectation": expectation, "text": "好" })), json!(true));
    let error = call(
        "lab.accepts",
        &json!({ "expectation": { "keyCodes": [], "letters": "", "accepted": [[1]], "isVerified": true }, "text": "" }),
        None,
    );
    assert_eq!(error["error"], json!("unreadableInput"));
}
