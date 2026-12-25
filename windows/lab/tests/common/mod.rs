#![allow(dead_code)]

pub mod mock;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use lab::judge::{Calibrated, Expect};
use lab::model::{Path, Raw, Reading, SourceKind, Start, UNREAD};
use lab::protocol::{Pair, Protocol, readback};
use serde_json::{Value, json};

pub const PINYIN: &str = "0804:{81d4e9c9-1d3b-41bc-9e6c-4b40bf79e35e}{fa550b04-5ad7-411f-a5ac-ca038ec515d7}";

pub fn protocol() -> Protocol {
    Protocol::parse(&protocol_json().to_string()).expect("the test protocol is valid")
}

pub fn protocol_json() -> Value {
    json!({
        "version": "7",
        "sources": {
            "latin": {"kind": "layout", "name": "US", "id": "0409:00000409",
                      "baseline_keys": ["enter", "a", "b", "c"], "baseline_text": "\nabc"},
            "zh": {"kind": "ime", "name": "Microsoft Pinyin", "id": PINYIN,
                   "baseline_keys": ["enter", "n", "i", "h", "a", "o", "space"],
                   "baseline_text": "\n你好", "mode_key": "lshift"},
            "ru": {"kind": "layout", "name": "Russian", "id": "0419:00000419",
                   "baseline_keys": ["enter", "a"], "baseline_text": "\nф"}
        },
        "pairs": [
            {"source": "latin", "target": "zh", "keys": ["n", "i", "h", "a", "o", "space"],
             "expected_source": "nihao ", "expected_target": "你好", "leak": {"head": "n", "tail": "爱好"}},
            {"source": "latin", "target": "ru", "keys": ["g", "h", "space"],
             "expected_source": "gh ", "expected_target": "пр ", "leak": {"head": "g", "tail": "р "}},
            {"source": "zh", "target": "latin", "keys": ["n", "i", "h", "a", "o", "space"],
             "expected_source": "你好", "expected_target": "nihao ", "leak": null}
        ],
        "settle": {"poll_ms": 100, "same_reads": 3, "span_ms": 400, "timeout_ms": 3000},
        "key_gap_ms": 30,
        "expand": {"n": 100, "min_boots": 2, "per_boot": 30, "hosts": ["notepad"]},
        "bound": {"min_n": 100, "min_boots": 2, "per_boot": 30},
        "stop_after_bad": 20,
        "block": 10,
        "cells": [
            cell("A-lab", "甲", "lab", ("latin", "zh"), "拉丁到中文"),
            cell("B-lab", "乙", "lab", ("latin", "zh"), "拉丁到中文"),
            cell("C-lab", "丙", "lab", ("latin", "zh"), "拉丁到中文"),
            cell("A-notepad", "甲", "notepad", ("latin", "zh"), "拉丁到中文"),
            cell("ru-lab", "丙", "lab", ("latin", "ru"), "拉丁到俄文"),
            cell("back-lab", "丙", "lab", ("zh", "latin"), "中文到拉丁")
        ]
    })
}

fn cell(id: &str, path: &str, host: &str, (source, target): (&str, &str), direction: &str) -> Value {
    json!({"id": id, "version": "7", "path": path, "source": source, "target": target, "host": host,
           "state": "刚打过拉丁字母", "delay": 200, "direction": direction, "main": true, "n": 30})
}

pub fn pinyin_pair(protocol: &Protocol) -> &Pair {
    protocol.pair("latin", "zh").expect("the pair of the test protocol")
}

pub fn on_latin() -> Value {
    json!({"hkl": "0x04090409", "tsf": "0409:00000409", "mode": "closed"})
}

pub fn on_pinyin() -> Value {
    json!({"hkl": "0x08040804", "tsf": PINYIN, "mode": "open,native"})
}

pub fn unread() -> Value {
    json!({"hkl": UNREAD, "tsf": UNREAD, "mode": UNREAD})
}

pub fn state(value: Value) -> Reading {
    serde_json::from_value(value).expect("a state reading")
}

pub fn calibrated() -> Calibrated {
    Calibrated { source_state: state(on_latin()), target_state: state(on_pinyin()), leak_tail: Some("爱好".into()) }
}

/// So many milliseconds after the commit key was sent.
pub fn after_commit(ms: i64) -> Value {
    json!(lab::clock::Stamp(1_798_765_200_000_000 + ms * 1000))
}

pub fn read_at(ms: i64, text: &str) -> Value {
    json!({"time": after_commit(ms), "ok": true, "text": text})
}

pub fn failed_read_at(ms: i64) -> Value {
    json!({"time": after_commit(ms), "ok": false, "text": ""})
}

/// SHA-256 of the exe, as far as the tests are concerned.
pub const EXE: &str = "aa11bb22";
pub const MACHINE: &str = "test machine";

/// A folder of its own for each test, laid out like the one of a measurement.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Folder {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("attempts")).unwrap();
        fs::create_dir_all(path.join("selftest")).unwrap();
        Folder(path)
    }
    pub fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), content).unwrap();
    }
    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }
    pub fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

/// Runs the command itself.
pub fn lab(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lab")).args(args).output().unwrap()
}

pub fn start_row(id: &str, cell: &str, path: &str, host: &str, second: u32) -> Value {
    json!({
        "event": "开始", "attempt": id, "batch": "b1", "boot": "2026-12-31T20:00:00Z",
        "time": format!("2027-01-01T10:{:02}:{:02}+09:00", second / 60, second % 60),
        "machine": MACHINE, "lab": EXE, "id": cell, "version": "7", "path": path, "source": "latin", "target": "zh",
        "host": host, "state": "刚打过拉丁字母", "delay": 200, "target_kind": "ime", "interactive": true,
        "calibration": format!("c-{host}"), "probe": "n i h a o space", "readback": readback(host)
    })
}

pub fn end_row(id: &str, cell: &str, raw: Value, judged: (&str, &str, &str)) -> Value {
    let mut row = raw;
    row["event"] = json!("结束");
    row["attempt"] = json!(id);
    row["version"] = json!("7");
    row["id"] = json!(cell);
    row["time"] = json!("2027-01-01T02:00:00Z");
    row["typing"] = json!(judged.0);
    row["call"] = json!(judged.1);
    row["pre_state"] = json!(judged.2);
    row
}

/// The same text read until it is settled. That nothing comes is known only at the end.
pub fn reads(text: &str) -> Value {
    let last = if text.is_empty() { 3000 } else { 500 };
    json!([read_at(100, text), read_at(300, text), read_at(last, text)])
}

pub fn focus(step: &str, ok: bool) -> Value {
    json!({"step": step, "ok": ok, "window": "0x1 lab", "control": "0x2", "document": "cmdime-a-1-"})
}

/// A complete, valid attempt on the message path that ended with this text.
pub fn raw_json(text: &str) -> Value {
    json!({
        "permission": "target not above tool",
        "focus": [focus("start", true), focus("end", true)],
        "baseline_text": "\nabc",
        "baseline_state": on_latin(),
        "returns": ["0x1"],
        "pre": on_pinyin(),
        "post": on_pinyin(),
        "scancodes": [0x31, 0x17, 0x23, 0x1e, 0x18, 0x39],
        "expected_events": 12,
        "injected_events": 12,
        "submit_time": after_commit(0),
        "reads": reads(text),
        "stable": true,
        "committed": true,
        "commit_evidence": "composition messages",
        "composition": []
    })
}

/// The same in a host that does not say what is committed: an Enter key afterwards started a new line.
pub fn confirmed(mut raw: Value) -> Value {
    let last = raw["reads"].as_array().and_then(|reads| reads.last()).cloned().unwrap_or_default();
    raw["enter_time"] = last["time"].clone();
    raw["enter_events"] = json!(2);
    raw["after_enter"] = read_at(700, &format!("{}\n", last["text"].as_str().unwrap_or_default()));
    raw
}

pub fn raw(value: Value) -> Raw {
    serde_json::from_value(value).expect("raw fields never fail to parse")
}

pub fn with(mut value: Value, key: &str, field: Value) -> Value {
    value[key] = field;
    value
}

pub fn without(mut value: Value, key: &str) -> Value {
    value.as_object_mut().expect("an object").remove(key);
    value
}

pub fn expect(protocol: &Protocol, path: Path) -> Expect<'_> {
    let expect = Expect::new(protocol, path, Start::Typed, "lab", pinyin_pair(protocol), calibrated());
    assert_eq!((expect.source_kind, expect.target_kind), (SourceKind::Layout, SourceKind::Tip));
    expect
}
