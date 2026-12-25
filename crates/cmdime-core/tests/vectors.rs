//! Replays what the Swift implementation was recorded doing. Every case has to come out the same, except
//! the ones EXCEPTIONS.tsv lists, and those have to differ the way it says. tests/vectors/README.md has
//! the format.

use serde_json::{Number, Value};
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
    let words = |value: &Value| value.as_str().map(str::to_owned);
    let cases = lines
        .map(|mut line| {
            let id = words(&line["id"]).unwrap_or_else(|| panic!("{name} has a case without an id"));
            let function = words(&line["input"]["fn"]).unwrap_or_else(|| panic!("{id} names no function"));
            let file = words(&line["input"]["file"]);
            Case { id, function, file, input: line["input"]["in"].take(), expected: line["expected"].take() }
        })
        .collect();
    Recording { name, header, cases }
}

/// The answer without the keys that hold nothing, the way a recording leaves them out.
fn answer(case: &Case) -> Value {
    let mut answer = cmdime_core::api::call(&case.function, &case.input, case.file.as_ref().map(String::as_bytes));
    drop_nulls(&mut answer);
    answer
}

fn drop_nulls(value: &mut Value) {
    match value {
        Value::Object(object) => {
            object.retain(|_, v| !v.is_null());
            object.values_mut().for_each(drop_nulls);
        }
        Value::Array(list) => list.iter_mut().for_each(drop_nulls),
        _ => {}
    }
}

/// Numbers compare as numbers, however they are written; layout numbers may differ by rounding.
fn same(expected: &Value, actual: &Value, tolerance: f64) -> bool {
    match (expected, actual) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w, tolerance)))
        }
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b, tolerance)),
        (Value::Number(a), Value::Number(b)) => same_number(a, b, tolerance),
        _ => expected == actual,
    }
}

/// Without a tolerance to the last digit: 38 is 38.0, and no whole number is another one that rounds to
/// the same double.
fn same_number(a: &Number, b: &Number, tolerance: f64) -> bool {
    let whole = |n: &Number| n.as_i128().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e30).map(|f| f as i128));
    match (whole(a), whole(b), a.as_f64(), b.as_f64()) {
        (Some(a), Some(b), _, _) if a == b => true,
        (None, None, Some(a), Some(b)) if a == b => true,
        (_, _, Some(a), Some(b)) => tolerance > 0.0 && (a - b).abs() <= tolerance,
        _ => false,
    }
}

fn holds_null(value: &Value) -> bool {
    match value {
        Value::Object(object) => object.values().any(holds_null),
        Value::Array(list) => list.iter().any(holds_null),
        _ => value.is_null(),
    }
}

fn tolerance(case: &Case) -> f64 {
    if case.function.starts_with("layout.") { 1e-9 } else { 0.0 }
}

struct Exception {
    number: String,
    swift: Value,
    rust: Value,
    test: String,
}

fn exceptions() -> BTreeMap<String, Exception> {
    let text = std::fs::read_to_string(folder().join("EXCEPTIONS.tsv")).unwrap_or_default();
    let json = |text: &str| serde_json::from_str(text).unwrap_or_else(|e| panic!("EXCEPTIONS.tsv: {e}: {text}"));
    let mut listed = BTreeMap::new();
    for line in text.lines().skip(1) {
        let columns: Vec<&str> = line.split('\t').collect();
        let [id, number, swift, rust, test] = columns[..] else { panic!("an exception needs five columns: {line}") };
        let exception = Exception { number: number.to_owned(), swift: json(swift), rust: json(rust), test: test.to_owned() };
        assert!(listed.insert(id.to_owned(), exception).is_none(), "{id} is listed twice");
    }
    listed
}

/// The value on one line for every reader: some take these characters for the end of a line.
fn one_line(value: &Value) -> String {
    let escape = |text: String, c: char| text.replace(c, &format!("\\u{:04x}", c as u32));
    ['\u{85}', '\u{2028}', '\u{2029}'].into_iter().fold(value.to_string(), escape)
}

/// Where the evidence goes: the folder the acceptance check names, else cargo's own.
fn evidence(name: &str) -> PathBuf {
    let folder = std::env::var_os("CMD_IME_EVIDENCE_DIR").map_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")), PathBuf::from);
    folder.join(name)
}

#[test]
fn every_recorded_case_comes_out_the_same_or_is_listed() {
    let recordings = recordings();
    let listed = exceptions();
    let mut wrong = Vec::new();
    let mut results = String::from("向量\tRust 的结果\n");
    let mut differing = String::new();
    let mut met = BTreeSet::new();
    for case in recordings.iter().flat_map(|r| &r.cases) {
        let id = &case.id;
        let actual = answer(case);
        results.push_str(&format!("{id}\t{}\n", one_line(&actual)));
        let is_same = same(&case.expected, &actual, tolerance(case));
        if !is_same {
            differing.push_str(&format!("{id}\t{}\t{}\n", one_line(&case.expected), one_line(&actual)));
        }
        match listed.get(id) {
            Some(_) if is_same => wrong.push(format!("{id} is listed and does not differ")),
            Some(e) if !same(&e.swift, &case.expected, 0.0) || !same(&e.rust, &actual, 0.0) => {
                wrong.push(format!("{id} is listed with another result\n  swift {}\n  core  {actual}", case.expected));
            }
            None if !is_same => wrong.push(format!("{id}\n  swift {}\n  core  {actual}", case.expected)),
            _ => {}
        }
        met.insert(id.as_str());
    }
    wrong.extend(listed.keys().filter(|id| !met.contains(id.as_str())).map(|id| format!("{id} is listed and not recorded")));
    std::fs::write(evidence("vector-actual.tsv"), results).expect("a writable folder");
    // Every case that differs, for making EXCEPTIONS.tsv from.
    std::fs::write(evidence("vector-differences.tsv"), differing).expect("a writable folder");
    let shown = wrong.iter().take(20).cloned().collect::<Vec<_>>().join("\n");
    assert_eq!(wrong.len(), 0, "recorded cases are wrong, all in {}:\n{shown}", evidence("").display());
}

#[test]
fn every_exception_belongs_to_an_intended_change() {
    let intended = ["B1", "B2", "B3", "B3b", "B4", "T1", "B5", "B5b", "C1", "C3", "C4", "C5", "T2"];
    let tests = tests();
    for (id, exception) in exceptions() {
        assert!(intended.contains(&exception.number.as_str()), "{id} names {}", exception.number);
        assert!(tests.contains(&format!("\nfn {}()", exception.test)), "{id} names no test here: {}", exception.test);
    }
}

/// The text of every test file next to this one.
fn tests() -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let files = std::fs::read_dir(folder).expect("tests is there").map(|entry| entry.expect("a readable folder").path());
    files
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .map(|path| std::fs::read_to_string(path).expect("a readable test"))
        .collect()
}

#[test]
fn every_recording_says_where_it_comes_from_and_is_whole() {
    let functions: BTreeSet<&str> = cmdime_core::api::names().collect();
    let recordings = recordings();
    let names: Vec<&str> = recordings.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["gesture", "memory", "recipe", "rules", "shortcut", "slots", "triggers"]);
    let mut ids = BTreeSet::new();
    for recording in &recordings {
        let name = &recording.name;
        let header = &recording.header;
        assert_eq!(header["count"].as_u64(), Some(recording.cases.len() as u64), "{name} is cut short");
        assert_eq!(header["commit"].as_str().map(str::len), Some(40), "{name} names no commit");
        assert_eq!(header["sha256"].as_str().map(str::len), Some(64), "{name} does not say which recorder made it");
        assert!(header["seed"].is_u64(), "{name} names no seed");
        for case in &recording.cases {
            assert!(functions.contains(case.function.as_str()), "{} calls {}", case.id, case.function);
            assert!(ids.insert(case.id.clone()), "{} is there twice", case.id);
            assert!(!holds_null(&case.expected), "{} expects null; a key that holds nothing is left out", case.id);
        }
    }
}
