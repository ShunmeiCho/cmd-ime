//! Replays what the Swift implementation was recorded doing. Every case has to come out the same, except
//! the ones EXCEPTIONS.tsv lists, and those have to differ the way it says.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors")
}

struct Case {
    id: String,
    function: String,
    input: Value,
    file: Option<String>,
    expected: Value,
}

struct Recording {
    name: String,
    header: Value,
    cases: Vec<Case>,
}

fn recordings() -> Vec<Recording> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder())
        .expect("tests/vectors is there")
        .map(|entry| entry.expect("a readable folder").path())
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    paths.sort();
    paths.iter().map(|path| recording(path)).collect()
}

fn recording(path: &Path) -> Recording {
    let name = path.file_stem().expect("a name").to_string_lossy().into_owned();
    let text = std::fs::read_to_string(path).expect("a readable recording");
    let mut lines = text.lines().map(|line| serde_json::from_str::<Value>(line).unwrap_or_else(|e| panic!("{name}: {e}: {line}")));
    let header = lines.next().unwrap_or_else(|| panic!("{name} is empty"));
    let cases = lines
        .enumerate()
        .map(|(index, mut line)| Case {
            id: format!("{name}:{}", index + 1),
            function: line["fn"].as_str().unwrap_or_else(|| panic!("{name}:{} names no function", index + 1)).to_owned(),
            file: line["file"].as_str().map(str::to_owned),
            input: line["in"].take(),
            expected: line["out"].take(),
        })
        .collect();
    Recording { name, header, cases }
}

/// The same result: a missing key and a null are one, and layout numbers may differ by rounding.
fn same(expected: &Value, actual: &Value, tolerance: f64) -> bool {
    match (expected, actual) {
        (Value::Object(a), Value::Object(b)) => {
            let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            keys.iter().all(|k| same(a.get(*k).unwrap_or(&Value::Null), b.get(*k).unwrap_or(&Value::Null), tolerance))
        }
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b, tolerance)),
        (Value::Number(a), Value::Number(b)) => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => a == b || (a - b).abs() <= tolerance,
            _ => a == b,
        },
        _ => expected == actual,
    }
}

/// Only the steps that differ, so that a long sequence is one readable line.
fn differing(expected: &Value, actual: &Value, tolerance: f64) -> (String, String) {
    if let (Some(a), Some(b)) = (expected["ok"].as_array(), actual["ok"].as_array())
        && a.len() == b.len()
    {
        let differ = |list: &[Value]| {
            let pick = list.iter().enumerate().filter(|(i, _)| !same(&a[*i], &b[*i], tolerance));
            pick.map(|(i, v)| format!("{i}:{v}")).collect::<Vec<_>>().join(" ")
        };
        return (differ(a), differ(b));
    }
    (expected.to_string(), actual.to_string())
}

/// id, then what Swift gave and what the core gives, for every case that differs.
fn differences(recordings: &[Recording]) -> BTreeMap<String, (String, String)> {
    let mut result = BTreeMap::new();
    for recording in recordings {
        for case in &recording.cases {
            let tolerance = if case.function.starts_with("layout.") { 1e-9 } else { 0.0 };
            let actual = cmdime_core::api::call(&case.function, &case.input, case.file.as_ref().map(String::as_bytes));
            if !same(&case.expected, &actual, tolerance) {
                result.insert(case.id.clone(), differing(&case.expected, &actual, tolerance));
            }
        }
    }
    result
}

struct Exception {
    number: String,
    swift: String,
    rust: String,
    test: String,
}

fn exceptions() -> BTreeMap<String, Exception> {
    let text = std::fs::read_to_string(folder().join("EXCEPTIONS.tsv")).unwrap_or_default();
    text.lines()
        .skip(1)
        .map(|line| {
            let columns: Vec<&str> = line.split('\t').collect();
            let [id, number, swift, rust, test] = columns[..] else { panic!("an exception needs five columns: {line}") };
            let text = |s: &str| s.to_owned();
            (text(id), Exception { number: text(number), swift: text(swift), rust: text(rust), test: text(test) })
        })
        .collect()
}

#[test]
fn every_recorded_case_comes_out_the_same_or_is_listed() {
    let actual = differences(&recordings());
    let listed = exceptions();
    let mut wrong = Vec::new();
    for (id, (swift, rust)) in &actual {
        match listed.get(id) {
            None => wrong.push(format!("{id}\n  swift {swift}\n  core  {rust}")),
            Some(e) if e.swift != *swift || e.rust != *rust => {
                wrong.push(format!("{id} is listed with another result\n  swift {swift}\n  core  {rust}"));
            }
            Some(_) => {}
        }
    }
    wrong.extend(listed.keys().filter(|id| !actual.contains_key(*id)).map(|id| format!("{id} is listed and does not differ")));
    // The whole list, for making EXCEPTIONS.tsv from.
    let report: String = actual.iter().map(|(id, (swift, rust))| format!("{id}\t{swift}\t{rust}\n")).collect();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("differences.tsv");
    std::fs::write(&path, report).expect("a writable target folder");
    let shown = wrong.iter().take(20).cloned().collect::<Vec<_>>().join("\n");
    assert!(wrong.is_empty(), "{} of the recorded cases are wrong, all in {}:\n{shown}", wrong.len(), path.display());
}

#[test]
fn every_exception_belongs_to_an_intended_change() {
    let intended = ["B1", "B2", "B3", "B3b", "B4", "T1", "B5", "B5b", "C1", "C3", "C4", "C5", "T2"];
    for (id, exception) in exceptions() {
        assert!(intended.contains(&exception.number.as_str()), "{id} names {}", exception.number);
        assert!(!exception.test.is_empty(), "{id} names no test");
    }
}

#[test]
fn every_recording_says_where_it_comes_from_and_is_whole() {
    for recording in recordings() {
        let name = &recording.name;
        assert_eq!(recording.header["count"].as_u64(), Some(recording.cases.len() as u64), "{name} is cut short");
        assert_eq!(recording.header["commit"].as_str().map(str::len), Some(40), "{name} names no commit");
        assert_eq!(recording.header["recorder"].as_str().map(str::len), Some(64), "{name} names no recorder");
        assert!(recording.header["seed"].is_number(), "{name} names no seed");
        let functions: BTreeSet<&str> = cmdime_core::api::names().collect();
        for case in &recording.cases {
            assert!(functions.contains(case.function.as_str()), "{} calls {}", case.id, case.function);
        }
    }
}
