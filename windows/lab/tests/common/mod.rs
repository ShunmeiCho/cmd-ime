#![allow(dead_code)]

pub mod mock;

use lab::judge::{Calibrated, Expect};
use lab::model::{Path, Raw, StateReading};
use lab::protocol::{Protocol, SourceKind, Start};
use serde_json::{Value, json};

pub const PINYIN: &str = "0804:{81d4e9c9-1d3b-41bc-9e6c-4b40bf79e35e}{fa550b04-5ad7-411f-a5ac-ca038ec515d7}";
pub const SPACE_AT: u64 = 1_000_000;

pub fn protocol() -> Protocol {
    Protocol::parse(&protocol_json().to_string()).expect("the test protocol is valid")
}

pub fn protocol_json() -> Value {
    json!({
        "version": 7,
        "sources": {
            "latin": {"kind": "layout", "name": "US", "id": "0409:00000409",
                      "baseline_keys": ["enter", "a", "b", "c"], "baseline_text": "\nabc"},
            "zh": {"kind": "tip", "name": "Microsoft Pinyin", "id": PINYIN,
                   "baseline_keys": ["enter", "n", "i", "h", "a", "o", "space"],
                   "baseline_text": "\n你好", "mode_key": "lshift"},
            "ru": {"kind": "layout", "name": "Russian", "id": "0419:00000419",
                   "baseline_keys": ["enter", "a"], "baseline_text": "\nф"}
        },
        "pairs": {
            "latin>zh": {"source": "latin", "target": "zh",
                         "keys": ["n", "i", "h", "a", "o", "space"],
                         "expect_source": "nihao ", "expect_target": ["你好", "拟好"],
                         "leak": {"head": "n", "tail": ["爱好"]}},
            "latin>ru": {"source": "latin", "target": "ru",
                         "keys": ["g", "h", "space"],
                         "expect_source": "gh ", "expect_target": ["пр "],
                         "leak": {"head": "g", "tail": ["р "]}},
            "zh>latin": {"source": "zh", "target": "latin",
                         "keys": ["n", "i", "h", "a", "o", "space"],
                         "expect_source": "你好", "expect_target": ["nihao "], "leak": null}
        },
        "settle": {"poll_ms": 100, "same_reads": 3, "span_ms": 400, "timeout_ms": 3000},
        "key_gap_ms": 30,
        "expand": {"n": 100, "min_boots": 2, "per_boot": 30, "always": ["A-notepad"]},
        "bound": {"min_n": 100, "min_boots": 2, "per_boot": 30},
        "stop_after_bad": 20,
        "block": 10,
        "cells": [
            cell("A-own", "A", "own", "latin>zh"),
            cell("B-own", "B", "own", "latin>zh"),
            cell("C-own", "C", "own", "latin>zh"),
            cell("A-notepad", "A", "notepad", "latin>zh"),
            cell("ru-own", "C", "own", "latin>ru"),
            cell("back-own", "C", "own", "zh>latin")
        ]
    })
}

fn cell(id: &str, path: &str, host: &str, pair: &str) -> Value {
    json!({"id": id, "tier": "main", "path": path, "host": host, "pair": pair,
           "start": "typed", "interval_ms": 200, "n": 30})
}

pub fn on_latin() -> Value {
    json!({"hkl": "0x04090409", "tsf": "0409:00000409", "mode": "closed"})
}

pub fn on_pinyin() -> Value {
    json!({"hkl": "0x08040804", "tsf": PINYIN, "mode": "open,native"})
}

pub fn reading(value: Value) -> Option<StateReading> {
    Some(serde_json::from_value(value).expect("a state reading"))
}

pub fn calibrated() -> Calibrated {
    Calibrated {
        source_state: reading(on_latin()),
        target_state: reading(on_pinyin()),
        leak_tails: vec!["爱好".into()],
    }
}

pub fn post(ret: &str) -> Value {
    json!({"api": "PostMessageW", "ret": ret, "at_us": 700_000, "done_us": 700_010})
}

pub fn activate(hresult: &str) -> Value {
    json!({"api": "ActivateProfile", "ret": hresult, "at_us": 700_000, "done_us": 700_010})
}

/// The same text read until it is settled.
pub fn reads(text: &str) -> Value {
    json!([
        {"at_us": SPACE_AT + 100_000, "ok": true, "text": text},
        {"at_us": SPACE_AT + 300_000, "ok": true, "text": text},
        {"at_us": SPACE_AT + 500_000, "ok": true, "text": text}
    ])
}

/// A complete, valid attempt on path A that ended with this text.
pub fn raw_json(text: &str) -> Value {
    json!({
        "session": {"interactive": true, "tool_elevated": false, "target_elevated": false},
        "baseline": {"text": "\nabc", "state": on_latin()},
        "calls": [post("0x1")],
        "state_before": on_pinyin(),
        "state_after": on_pinyin(),
        "keys": [{"scan": "0x31", "up": false, "at_us": 900_000}, {"scan": "0x31", "up": true, "at_us": 900_000}],
        "events_expected": 12,
        "events_injected": 12,
        "commit_at_us": SPACE_AT,
        "focus": [{"step": "start", "ok": true}, {"step": "end", "ok": true}],
        "reads": reads(text),
        "commit": {"confirmed": true, "by": "composition-messages"}
    })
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
    Expect {
        path,
        start: Start::Typed,
        pair: &protocol.pairs["latin>zh"],
        settle: &protocol.settle,
        source_kind: SourceKind::Layout,
        target_kind: SourceKind::Tip,
        baseline_text: "\nabc",
        calibrated: calibrated(),
    }
}
