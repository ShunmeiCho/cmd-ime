//! The files as they lie on the disk, and the command that reads them.

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use common::*;
use lab::files::{attempts, line_of, quarantine, sha256};
use serde_json::{Value, json};

/// A folder of its own for each test, laid out like the one of a measurement.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("attempts")).unwrap();
        Folder(path)
    }
    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), content).unwrap();
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }
}

fn start(id: &str) -> String {
    line_of(&start_row(id, "A-lab", "甲", "lab", 0))
}

fn end(id: &str) -> String {
    line_of(&end_row(id, "A-lab", raw_json("你好"), ("正确", "成功", "是目标")))
}

#[test]
fn a_torn_end_line_is_moved_aside_and_its_place_is_marked() {
    let folder = Folder::new("torn");
    let torn = &end("b1-2")[..70].trim_end().to_string();
    folder.write("attempts/b1.jsonl", [start("b1-1"), end("b1-1"), start("b1-2"), torn.clone()].concat());
    folder.write("attempts/b2.jsonl", [start("b2-1"), end("b2-1")].concat());
    let untouched = folder.read("attempts/b2.jsonl");

    let before = attempts(&folder.0.join("attempts")).unwrap();
    assert_eq!(quarantine(&folder.0.join("attempts")).unwrap(), ["b1.jsonl:4"]);
    let text = folder.read("attempts/b1.jsonl");
    let marked = serde_json::from_str::<Value>(text.lines().last().unwrap()).unwrap();
    assert_eq!((&marked["event"], &marked["attempt"]), (&json!("坏行"), &json!("b1-2")));
    assert_eq!(marked["reason"], "torn end line");
    let kept = format!("bad/{}", marked["file"].as_str().unwrap());
    assert_eq!(&folder.read(&kept), torn);
    assert_eq!(marked["sha256"], sha256(&folder.0.join(&kept)).unwrap());
    assert_eq!(text.lines().count(), 4);
    assert_eq!(folder.read("attempts/b2.jsonl"), untouched);

    let after = attempts(&folder.0.join("attempts")).unwrap();
    assert_eq!(before.counts, after.counts, "it was counted as a bad line before, and still is");
    assert!(quarantine(&folder.0.join("attempts")).unwrap().is_empty(), "nothing is left to move");
}

#[test]
fn a_digest_is_the_one_other_tools_compute() {
    let folder = Folder::new("digest");
    folder.write("abc", "abc");
    let known = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(sha256(&folder.0.join("abc")).unwrap(), known);
}

#[test]
fn an_attempt_cannot_name_a_place_outside_the_folder() {
    let folder = Folder::new("escape");
    folder.write("attempts/b1.jsonl", [&start("../outside"), &end("../outside")[..70]].concat());
    quarantine(&folder.0.join("attempts")).unwrap();
    assert!(!folder.0.join("outside.raw").exists());
    assert_eq!(fs::read_dir(folder.0.join("bad")).unwrap().count(), 1);
}

#[test]
fn a_torn_start_line_is_left_for_a_person() {
    let folder = Folder::new("torn-start");
    let text = [&start("b1-1")[..50], "\n", &start("b1-2"), &end("b1-2")].concat();
    folder.write("attempts/b1.jsonl", &text);
    assert!(quarantine(&folder.0.join("attempts")).unwrap_err().contains("b1.jsonl:1"));
    assert_eq!(folder.read("attempts/b1.jsonl"), text);
}

#[test]
fn a_line_stays_one_line_for_every_reader() {
    let row = json!({"text": "a\nb\u{b}c\u{85}d\u{2028}e\u{2029}f"});
    let line = line_of(&row);
    assert_eq!(line, "{\"text\":\"a\\nb\\u000bc\\u0085d\\u2028e\\u2029f\"}\n");
    assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), row);
}

fn lab(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lab")).args(args).output().unwrap()
}

#[test]
fn both_helps_name_the_arguments() {
    for (args, wanted) in [(vec!["--help"], "lab run"), (vec!["report", "--help"], "ATTEMPTS PROTOCOL SELFTESTS")] {
        let output = lab(&args);
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout).unwrap().contains(wanted), "{args:?}");
    }
    assert_eq!(lab(&["report"]).status.code(), Some(2));
    assert_eq!(lab(&["report", "--jsn", "x"]).status.code(), Some(2));
}

#[test]
fn the_report_reads_the_folders_and_gives_the_same_bytes_every_time() {
    let folder = Folder::new("report");
    fs::create_dir_all(folder.0.join("selftest")).unwrap();
    folder.write("PROTOCOL.md", format!("# Protocol\n\n```json\n{:#}\n```\n", protocol_json()));
    folder.write("attempts/b1.jsonl", start("b1-1"));
    folder.write(
        "attempts/b1.log",
        "{\"kind\":\"skip\",\"version\":\"7\",\"id\":\"A-notepad\",\"reason\":\"not here\"}\n",
    );
    let path = |name: &str| folder.0.join(name).to_string_lossy().into_owned();
    let args = ["report", "--json", &path("attempts"), &path("PROTOCOL.md"), &path("selftest")];
    let first = lab(&args);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    assert_eq!(first.stdout, lab(&args).stdout);
    let summary = serde_json::from_slice::<Value>(&first.stdout).unwrap();
    assert_eq!(summary["cells"][0]["interrupted"], 1);
    assert_eq!(summary["cells"][3]["reason"], "not here");

    folder.write("attempts/b1.jsonl", start("b1-1") + "\n{}\n{}\n");
    let table = String::from_utf8(lab(&[&args[..1], &args[2..]].concat()).stdout).unwrap();
    assert!(table.ends_with("charged to every cell of its file: b1.jsonl:4\n"), "{table}");

    // Without a self test nothing may be judged.
    folder.write("attempts/b1.jsonl", start("b1-1") + &end("b1-1"));
    let refused = lab(&args);
    assert_eq!((refused.status.code(), refused.stdout.len()), (Some(1), 0));
}
