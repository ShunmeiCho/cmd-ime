//! Reads every settings file in tests/config and writes it back: what this build does not know has to
//! stay in place, and the rest has to come out as the Swift implementation wrote it.
//!
//! cases.tsv lists the samples and the Swift result of each (a file here, or error), UNKNOWN.tsv what each sample holds that this build does not know, and coverage.tsv where
//! the samples come from.

mod decimal;

use cmdime_core::json::{self, Json};
use cmdime_core::model::Config;
use cmdime_core::store;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/config")
}

fn table<const N: usize>(name: &str, header: [&str; N]) -> Vec<[String; N]> {
    let text = std::fs::read_to_string(folder().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some(header.join("\t").as_str()), "{name}");
    let columns = |line: &str| line.split('\t').map(str::to_owned).collect::<Vec<_>>();
    lines.map(|line| columns(line).try_into().unwrap_or_else(|_| panic!("{name} needs {N} columns: {line}"))).collect()
}

enum Swift {
    Fails,
    Wrote(String),
}

struct Sample {
    name: String,
    covers: Vec<String>,
    swift: Swift,
}

fn samples() -> Vec<Sample> {
    let rows = table("cases.tsv", ["样例", "覆盖", "Swift 结果"]);
    rows.into_iter()
        .map(|[name, covers, swift]| Sample {
            name,
            covers: covers.split(',').map(str::to_owned).collect(),
            swift: match swift.as_str() {
                "error" => Swift::Fails,
                _ => Swift::Wrote(swift),
            },
        })
        .collect()
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(folder().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn value(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// What reading a sample and writing it back gives: the settings and the text of the file.
fn written(name: &str) -> json::ReadResult<(Value, String)> {
    let file = bytes(name);
    let (config, _) = store::read(&file)?;
    Ok((config.write(), store::save(&config, Some(&file)).0))
}

/// The content of each sample this build does not know, by JSON pointer.
fn unknown() -> BTreeMap<String, Vec<(String, Value)>> {
    let mut all: BTreeMap<String, Vec<(String, Value)>> = BTreeMap::new();
    for [name, pointer, value] in table("UNKNOWN.tsv", ["样例", "JSON指针", "原值"]) {
        let value = serde_json::from_str(&value).unwrap_or_else(|e| panic!("{name} {pointer}: {e}"));
        all.entry(name).or_default().push((pointer, value));
    }
    all
}

fn remove(document: &mut Value, pointer: &str) {
    let (parent, key) = pointer.rsplit_once('/').expect("a pointer");
    match document.pointer_mut(parent) {
        Some(Value::Object(object)) => {
            object.remove(key);
        }
        Some(Value::Array(list)) => {
            let index: usize = key.parse().expect("an index");
            if index < list.len() {
                list.remove(index);
            }
        }
        _ => {}
    }
}

/// Entries of a list go last first, so that the ones before keep their place.
fn without(mut document: Value, unknown: &[(String, Value)]) -> Value {
    let steps = |pointer: &str| pointer.split('/').map(|s| (s.parse().unwrap_or(0_usize), s.to_owned())).collect::<Vec<_>>();
    let mut pointers: Vec<&str> = unknown.iter().map(|(pointer, _)| pointer.as_str()).collect();
    pointers.sort_by_key(|p| std::cmp::Reverse((p.matches('/').count(), steps(p))));
    for pointer in pointers {
        remove(&mut document, pointer);
    }
    document
}

/// Numbers compare to the last digit, however they are written.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w))),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Number(a), Value::Number(b)) => decimal::same(a, b),
        _ => a == b,
    }
}

fn sha256(data: &[u8]) -> String {
    let primes: Vec<u32> = (2..312).filter(|n| (2..*n).all(|d| n % d != 0)).collect();
    let fraction = |root: f64| (root.fract() * 4_294_967_296.0) as u32;
    let k: Vec<u32> = primes.iter().map(|p| fraction(f64::from(*p).cbrt())).collect();
    let mut hash: Vec<u32> = primes[..8].iter().map(|p| fraction(f64::from(*p).sqrt())).collect();
    let mut message = data.to_vec();
    message.push(0x80);
    message.resize((message.len() + 8).next_multiple_of(64) - 8, 0);
    message.extend((data.len() as u64 * 8).to_be_bytes());
    for block in message.as_chunks::<64>().0 {
        let mut w: Vec<u32> = block.as_chunks().0.iter().map(|c| u32::from_be_bytes(*c)).collect();
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w.push(w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1));
        }
        let mut s = hash.clone();
        for i in 0..64 {
            let s1 = s[4].rotate_right(6) ^ s[4].rotate_right(11) ^ s[4].rotate_right(25);
            let choice = (s[4] & s[5]) ^ (!s[4] & s[6]);
            let first = s[7].wrapping_add(s1).wrapping_add(choice).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = s[0].rotate_right(2) ^ s[0].rotate_right(13) ^ s[0].rotate_right(22);
            let majority = (s[0] & s[1]) ^ (s[0] & s[2]) ^ (s[1] & s[2]);
            s.rotate_right(1);
            s[4] = s[4].wrapping_add(first);
            s[0] = first.wrapping_add(s0).wrapping_add(majority);
        }
        for (h, s) in hash.iter_mut().zip(s) {
            *h = h.wrapping_add(s);
        }
    }
    hash.iter().map(|h| format!("{h:08x}")).collect()
}

/// Where the evidence goes: the folder the acceptance check names, else cargo's own.
fn evidence(name: &str) -> PathBuf {
    let folder = std::env::var_os("CMD_IME_EVIDENCE_DIR").map_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")), PathBuf::from);
    folder.join(name)
}

fn files() -> BTreeSet<String> {
    let entries = std::fs::read_dir(folder()).expect("tests/config is there");
    entries.map(|entry| entry.expect("a readable folder").file_name().to_string_lossy().into_owned()).collect()
}

#[test]
fn every_sample_the_swift_build_reads_is_read_and_every_other_is_left_alone() {
    let mut results = Map::new();
    let mut wrong = Vec::new();
    for Sample { name, swift, .. } in samples() {
        let before = sha256(&bytes(&name));
        let files_before = files();
        let result = match (written(&name), swift) {
            (Ok((value, text)), Swift::Fails) => {
                wrong.push(format!("{name} is read, and Swift could not"));
                json!({ "status": "ok", "value": value, "written": text })
            }
            (Ok((value, text)), _) => {
                let reread: Value = serde_json::from_str(&text).unwrap();
                if !same(&reread, &value) {
                    wrong.push(format!("{name} is saved as something else than what was read"));
                }
                for key in ["switchIndicatorSize", "switchIndicatorScale"] {
                    if value.get(key).is_none() {
                        wrong.push(format!("{name} is written without {key}"));
                    }
                }
                json!({ "status": "ok", "value": value, "written": text })
            }
            (Err(error), swift) => {
                if !matches!(swift, Swift::Fails) {
                    wrong.push(format!("{name} does not read: {error}"));
                }
                let after = sha256(&bytes(&name));
                let extra: Vec<String> = files().difference(&files_before).cloned().collect();
                if after != before || !extra.is_empty() {
                    wrong.push(format!("{name} was changed, or files appeared beside it: {extra:?}"));
                }
                json!({ "status": "error", "before": before, "after": after, "extra": extra })
            }
        };
        results.insert(name, result);
    }
    std::fs::write(evidence("config-actual.json"), Value::Object(results).to_string()).expect("a writable folder");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn content_this_build_does_not_know_stays_in_place() {
    let mut lost = Vec::new();
    for (name, unknown) in unknown() {
        let (_, text) = written(&name).unwrap_or_else(|e| panic!("{name}: {e}"));
        let written: Value = serde_json::from_str(&text).unwrap();
        for (pointer, value) in unknown {
            match written.pointer(&pointer) {
                Some(kept) if same(kept, &value) => {}
                found => lost.push(format!("{name} {pointer}: {value} became {}", found.map_or("nothing".into(), Value::to_string))),
            }
        }
    }
    assert!(lost.is_empty(), "{} lost:\n{}", lost.len(), lost.join("\n"));
}

#[test]
fn everything_else_is_written_as_swift_wrote_it() {
    let unknown = unknown();
    let mut wrong = Vec::new();
    for Sample { name, swift, .. } in samples() {
        let Swift::Wrote(file) = swift else { continue };
        let swift = value(&file);
        let known = without(written(&name).unwrap_or_else(|e| panic!("{name}: {e}")).0, unknown.get(&name).map_or(&[], Vec::as_slice));
        if !same(&known, &swift) {
            wrong.push(format!("{name}\n  swift {swift}\n  core  {known}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_tables_describe_the_samples() {
    let samples = samples();
    let names: BTreeSet<&str> = samples.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names.len(), samples.len(), "a sample is listed twice");
    let results: BTreeSet<&str> =
        samples.iter().filter_map(|s| if let Swift::Wrote(file) = &s.swift { Some(file.as_str()) } else { None }).collect();
    let files = files();
    let on_disk: BTreeSet<&str> = files.iter().map(String::as_str).filter(|f| f.ends_with(".json") && !results.contains(f)).collect();
    assert_eq!(on_disk, names);

    let covered: BTreeSet<&str> = samples.iter().flat_map(|s| s.covers.iter().map(String::as_str)).collect();
    for tag in [
        "顶层",
        "槽",
        "绑定",
        "触发键",
        "规则",
        "inputSources",
        "未知绑定",
        "未知规则",
        "旧版本",
        "null",
        "38.0",
        "空文件",
        "语法错",
        "顶层非对象",
        "modifierSides数字",
        "modifierSides数组",
    ] {
        assert!(covered.contains(tag), "no sample covers {tag}");
    }

    for (name, unknown) in unknown() {
        assert!(names.contains(name.as_str()), "{name}");
        for (pointer, stored) in unknown {
            assert_eq!(value(&name).pointer(&pointer), Some(&stored), "{name} {pointer}");
        }
    }
    for [kind, place, name, pointer] in table("coverage.tsv", ["类", "基线文件:行号", "样例", "JSON指针"]) {
        assert!(names.contains(name.as_str()), "{place} {name}");
        match kind.as_str() {
            "Swift样例" => assert_eq!(pointer, "-", "{place}"),
            "可省字段" => assert_eq!(value(&name).pointer(&pointer), Some(&Value::Null), "{name} {pointer}"),
            _ => panic!("{place} is of the kind {kind}"),
        }
    }
}

/// What a file holds beyond this build's understanding does not make other settings of it, as in the Swift
/// implementation, which drops it on reading and counts the bindings among it.
#[test]
fn settings_differ_by_how_many_bindings_do_not_read_and_by_nothing_else_unknown() {
    let settings = |more: &str| store::read(format!(r#"{{"version":3,"inputSources":{{}}{more}}}"#).as_bytes()).unwrap().0;
    let plain = settings(r#","bindings":[]"#);
    for unknown in [r#""future":1"#, r#""appRules":["text"]"#, r#""programRules":[7]"#, r#""launcherDefault":{"kind":"future"}"#] {
        assert_eq!(settings(&format!(r#","bindings":[],{unknown}"#)), plain, "{unknown}");
    }
    assert_ne!(settings(r#","bindings":[7]"#), plain);
    assert_eq!(settings(r#","bindings":[7]"#), settings(r#","bindings":[{"future":1}]"#));
}

/// The app's own save keeps what the file held, so what comes back is no change from outside.
#[test]
fn a_save_that_keeps_what_does_not_read_is_no_change_from_outside() {
    let applied = Config::default();
    for (key, unknown) in [
        ("launcherDefault", json!({ "kind": "future" })),
        ("launcherDefault", json!({ "kind": "english", "future": 1 })),
        ("bindings", json!([{ "future": 1 }])),
        ("appRules", json!(["future"])),
    ] {
        let mut file = applied.write();
        file[key] = unknown.clone();
        let (text, backup) = store::save(&applied, Some(file.to_string().as_bytes()));
        assert_eq!(backup, None, "{key} {unknown}");
        assert!(text.contains("future"), "{key} {unknown} is kept in {text}");
        assert_eq!(store::reload(Some(text.as_bytes()), &applied), store::Reloaded::Unchanged, "{key} {unknown}");
    }
}

/// What someone else took out of the file does not come back with the next save, even when the program
/// that saves still has it from the last time it read the file.
#[test]
fn a_save_does_not_bring_back_what_was_taken_out_of_the_file() {
    let plain = Config::default().write();
    let mut full = plain.clone();
    full["launcherDefault"] = json!({ "kind": "future" });
    full["future"] = json!(1);
    full["slots"][0]["future"] = json!(1);
    full["bindings"][0]["future"] = json!(1);
    full["bindings"][0]["trigger"]["future"] = json!(1);
    full["inputSources"]["english"]["future"] = json!(1);
    full["switchIndicatorBehavior"]["future"] = json!(1);
    for list in ["bindings", "appRules", "websiteRules", "programRules"] {
        let mut entries = full.get(list).and_then(Value::as_array).cloned().unwrap_or_default();
        entries.push(json!({ "future": 1 }));
        full[list] = Value::Array(entries);
    }
    let (held, unread) = store::read(full.to_string().as_bytes()).unwrap();
    assert_eq!(unread, 1);
    let (text, _) = store::save(&held, Some(plain.to_string().as_bytes()));
    assert!(!text.contains("future"), "{text}");
    let (text, _) = store::save(&held, Some(full.to_string().as_bytes()));
    assert!(same(&serde_json::from_str(&text).unwrap(), &full), "{text}");
    // A binding moved to another trigger is not in the file yet, and keeps what it came with.
    let mut moved = held;
    moved.bindings[0].trigger.key_code += 100;
    let (text, _) = store::save(&moved, Some(full.to_string().as_bytes()));
    full["bindings"][0]["trigger"]["keyCode"] = json!(moved.bindings[0].trigger.key_code);
    assert!(same(&serde_json::from_str(&text).unwrap(), &full), "{text}");
}

#[test]
fn numbers_compare_to_the_last_digit() {
    let same = |a: &str, b: &str| same(&serde_json::from_str(a).unwrap(), &serde_json::from_str(b).unwrap());
    for (a, b) in [("38", "38.0"), ("0.25", "0.250"), ("-0.0012e5", "-120"), ("0", "-0.0"), ("1e21", "1000000000000000000000")] {
        assert!(same(a, b), "{a} {b}");
    }
    for (a, b) in [
        ("1", "1.5"),
        ("1", "-1"),
        ("1", "10"),
        ("1", "1.0000000000000001"),
        ("0.25", "0.25000000000000001"),
        ("9007199254740993", "9007199254740992"),
        ("9007199254740993", "9007199254740992.0"),
        ("9007199254740992", "9007199254740993.0"),
    ] {
        assert!(!same(a, b), "{a} {b}");
    }
}

#[test]
fn the_checksum_is_sha256() {
    assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(sha256(&[b'a'; 119]), "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb");
}
