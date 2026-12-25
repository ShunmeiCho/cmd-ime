//! What is said of a settings file that cannot be used: where and what, on one short line, and nothing the file holds but
//! the names of its keys. People paste these lines into issues.

use cmdime_core::api::call;
use serde_json::{Value, json};
use std::path::Path;

const TEXT: &str = "zq7-private";
/// The digits of the numbers put in.
const DIGITS: &str = "91827364";

/// The reason, and whether something that has to be there is not. None for a file that can be used.
fn refused_by(name: &str, file: &str) -> Option<(String, bool)> {
    let applied = call("config.default", &json!({}), None)["ok"].take();
    let answer = call(name, &json!({ "applied": applied }), Some(file.as_bytes()))["ok"].take();
    if answer["kind"] != "unreadable" {
        return None;
    }
    let reason = answer["reason"].as_str().unwrap();
    assert!(!reason.contains(TEXT) && !reason.contains(DIGITS), "{reason}");
    assert!(!reason.chars().any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}'), "{reason:?}");
    assert!(reason.chars().count() < 400, "{reason}");
    Some((reason.to_owned(), answer["missing"].as_bool().expect("missing")))
}

fn refused(file: &str) -> Option<(String, bool)> {
    refused_by("config.open", file)
}

fn places(value: &Value, at: String, into: &mut Vec<String>) {
    let inside: Vec<(String, &Value)> = match value {
        Value::Object(fields) => fields.iter().map(|(k, v)| (k.replace('~', "~0").replace('/', "~1"), v)).collect(),
        Value::Array(list) => list.iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect(),
        _ => Vec::new(),
    };
    for (key, value) in inside {
        places(value, format!("{at}/{key}"), into);
    }
    into.push(at);
}

#[test]
fn a_reason_never_gives_a_value_of_the_file() {
    let mut reasons = Vec::new();
    let mut samples = 0;
    for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/config")).unwrap() {
        let path = entry.unwrap().path();
        let Some(settings) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        samples += 1;
        let mut everywhere = Vec::new();
        places(&settings, String::new(), &mut everywhere);
        for place in everywhere {
            for other in [
                json!(TEXT),
                json!(91827364.5),
                json!(9.1827364e300),
                json!([TEXT]),
                json!({ "key": TEXT, "kind": TEXT }),
                json!(true),
                Value::Null,
            ] {
                let mut changed = settings.clone();
                *changed.pointer_mut(&place).unwrap() = other;
                reasons.extend(refused(&changed.to_string()));
            }
        }
    }
    assert!(samples > 20, "{samples}");
    // Every way a value can be wrong came up, or the search above looked in the wrong places.
    for problem in ["unknown value", "expected a whole number", "found text", "found a number", "found null", "is missing"] {
        assert!(reasons.iter().any(|(reason, _)| reason.contains(problem)), "{problem}");
    }
}

#[test]
fn a_reason_never_gives_a_piece_of_a_file_that_is_cut_short() {
    let whole = format!("{{\"version\": 2, \"bindings\": [], \"note\": [\"{TEXT}\", {DIGITS}, tru{TEXT}]}}");
    for end in 0..=whole.len() {
        refused(&whole[..end]).expect("not JSON");
    }
}

#[test]
fn a_key_that_breaks_the_line_or_never_ends_is_shown_short() {
    let key = format!("one\ntwo\u{1b}[2J\u{2028}{}", "long".repeat(2000));
    let file = json!({ "bindings": [], "inputSources": { key: { "nameContains": [1] } } }).to_string();
    let (reason, _) = refused(&file).expect("a number is no name");
    assert!(reason.starts_with("inputSources.one two [2J long"), "{reason}");
    assert!(reason.contains("….nameContains.0 has the wrong shape (expected text, found a number)"), "{reason}");
}

/// The system has one sentence for something that is not there and one for something that is of another kind, and the
/// app shows them.
#[test]
fn what_is_missing_is_told_from_what_is_of_another_kind() {
    for (file, missing) in [
        ("", false),
        ("{\"version\": 2,", false),
        ("[]", false),
        ("null", true),
        ("{\"version\": \"two\"}", false),
        ("{\"version\": 2}", true),
        ("{\"version\": 2, \"bindings\": null}", true),
        ("{\"bindings\": [], \"inputSources\": {\"english\": {\"nameContains\": [1]}}}", false),
        ("{\"bindings\": [], \"inputSources\": {\"english\": {\"nameContains\": [null]}}}", true),
    ] {
        let why = refused(file);
        assert_eq!(why.as_ref().map(|(_, missing)| *missing), Some(missing), "{file}");
        for name in ["config.reload", "config.import"] {
            assert_eq!(refused_by(name, file), why, "{name} {file}");
        }
    }
}
