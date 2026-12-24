mod common;

use common::*;
use lab::calibration::SelfTest;
use lab::ingest::{Counts, Intake};
use lab::protocol::Protocol;
use lab::report::{Summary, Verdict, build};
use serde_json::{Value, json};

const EXE: &str = "aa11";
const PASSED_AT: &str = "2027-01-01T00:00:00.000Z";

fn start_row(id: &str, cell: &str, path: &str, host: &str, second: u32) -> Value {
    json!({
        "kind": "start", "attempt": id, "batch": "b1", "boot": "2026-12-31T20:00:00.000Z",
        "at": format!("2027-01-01T01:{:02}:{:02}.000Z", second / 60, second % 60),
        "exe_sha256": EXE, "protocol": 7, "cell": cell, "path": path, "host": host,
        "pair": "latin>zh", "start": "typed", "interval_ms": 200
    })
}

fn end_row(id: &str, cell: &str, raw: Value, judged: (&str, &str, &str)) -> Value {
    let mut row = raw;
    row["kind"] = json!("end");
    row["attempt"] = json!(id);
    row["protocol"] = json!(7);
    row["cell"] = json!(cell);
    row["at"] = json!("2027-01-01T02:00:00.000Z");
    row["judged"] = json!({"text": judged.0, "call": judged.1, "state": judged.2});
    row
}

const GOOD: (&str, &str, &str) = ("correct", "ok", "target");
const FAILED: (&str, &str, &str) = ("old", "ok", "target");

/// Start and end lines of attempts in cell A-own that produced these texts.
fn attempts(texts: &[(&str, (&str, &str, &str))]) -> Vec<String> {
    let mut lines = Vec::new();
    for (index, (text, judged)) in texts.iter().enumerate() {
        let id = format!("b1-{index}");
        lines.push(start_row(&id, "A-own", "A", "own", index as u32).to_string());
        lines.push(end_row(&id, "A-own", raw_json(text), *judged).to_string());
    }
    lines
}

fn group(texts: &str, calls: Value, count: usize, state: Value) -> Value {
    let row = with(with(raw_json(texts), "calls", calls), "state_before", state);
    Value::Array(vec![row; count])
}

fn selftest_json() -> Value {
    let pretend = json!([{"api": "pretend", "ret": "0x1", "at_us": 1, "done_us": 2}]);
    let latin_mode = with(on_pinyin(), "mode", json!("open,latin"));
    let calibration = |host: &str| {
        json!({
            "host": host, "pair": "latin>zh", "probe": protocol_json()["pairs"]["latin>zh"],
            "finished": PASSED_AT,
            "not_switched": group("nihao ", pretend.clone(), 10, on_latin()),
            "held": group("你好", json!([]), 10, on_pinyin()),
            "latin_mode": group("nihao ", json!([]), 3, latin_mode.clone())
        })
    };
    let sentinel = |host: &str, kind: &str| {
        json!({"host": host, "kind": kind, "finished": PASSED_AT, "exit_code": 3,
               "keys_pressed": 2, "keys_planned": 6,
               "text_before": "do not touch", "text_after": "do not touch"})
    };
    json!({
        "schema": 1, "exe_sha256": EXE,
        "runs": [{
            "at": PASSED_AT, "protocol": 7,
            "sentinels": [
                sentinel("own", "other_window"), sentinel("own", "same_app"),
                sentinel("notepad", "other_window"), sentinel("notepad", "same_app")
            ],
            "calibrations": [calibration("own"), calibration("notepad")]
        }]
    })
}

fn intake(lines: &[String]) -> Intake {
    let mut intake = Intake::default();
    intake.add_file("b1.jsonl", (lines.join("\n") + "\n").as_bytes());
    intake
}

fn report_with(lines: &[String], selftest: Value) -> Result<Summary, Vec<String>> {
    let protocol: Protocol = protocol();
    let selftest: SelfTest = serde_json::from_value(selftest).expect("a self test");
    build(&[protocol], &intake(lines), &[selftest])
}

fn report(lines: &[String]) -> Result<Summary, Vec<String>> {
    report_with(lines, selftest_json())
}

fn counts(summary: &Summary, cell: &str) -> Counts {
    let cell = summary.cells.iter().find(|row| row.cell == cell).expect("every cell is listed");
    Counts {
        launched: cell.launched,
        interrupted: cell.interrupted,
        bad_lines: cell.bad_lines,
        ended: cell.text.values().sum(),
    }
}

#[test]
fn j04_report_lists_every_cell_and_attempt() {
    let summary = report(&attempts(&[("nihao ", FAILED), ("你好", GOOD)])).unwrap();
    let ids = summary.cells.iter().map(|cell| cell.cell.as_str()).collect::<Vec<_>>();
    assert_eq!(ids, ["A-own", "B-own", "C-own", "A-notepad", "ru-own", "back-own"]);
    assert_eq!(summary.cells[0].wide.verdict, Verdict::Detected);
    assert_eq!((summary.cells[0].strict.failures, summary.cells[0].strict.n), (1, 2));
    assert_eq!(summary.cells[1].wide.reasons, ["no_data"]);
    assert_eq!(summary.attempts.len(), 2);
}

#[test]
fn j04_report_refuses_a_stored_verdict_that_does_not_follow_from_the_raw_fields() {
    for wrong in [("correct", "ok", "target"), ("old", "rejected", "target"), ("old", "ok", "partial")] {
        let errors = report(&attempts(&[("nihao ", wrong)])).unwrap_err();
        assert!(errors[0].contains("b1-0"), "{errors:?}");
    }
    let mut lines = attempts(&[("nihao ", FAILED)]);
    lines[1] = without(serde_json::from_str(&lines[1]).unwrap(), "judged").to_string();
    assert!(report(&lines).is_err(), "no stored verdict");
}

#[test]
fn j04_report_refuses_attempts_that_do_not_match_the_protocol() {
    for (key, value) in [
        ("path", json!("B")),
        ("host", json!("notepad")),
        ("pair", json!("latin>ru")),
        ("start", json!("fresh")),
        ("interval_ms", json!(0)),
        ("cell", json!("nowhere")),
        ("protocol", json!(6)),
        ("at", json!("yesterday")),
    ] {
        let mut lines = attempts(&[("nihao ", FAILED)]);
        lines[0] = with(serde_json::from_str(&lines[0]).unwrap(), key, value).to_string();
        assert!(report(&lines).is_err(), "{key}");
    }
}

#[test]
fn j04_report_refuses_attempts_measured_before_the_self_test_passed() {
    let lines = attempts(&[("nihao ", FAILED)]);
    let change = |edit: &dyn Fn(&mut Value)| {
        let mut selftest = selftest_json();
        edit(&mut selftest);
        report_with(&lines, selftest)
    };
    assert!(change(&|_| {}).is_ok());
    let late = json!("2027-01-01T03:00:00.000Z");
    assert!(change(&|test| test["runs"][0]["calibrations"][0]["finished"] = late.clone()).is_err());
    assert!(change(&|test| test["runs"][0]["sentinels"][1]["finished"] = late.clone()).is_err());
    assert!(change(&|test| test["exe_sha256"] = json!("bb22")).is_err(), "another exe");
    assert!(change(&|test| test["runs"][0]["trial"] = json!(true)).is_err(), "a trial run proves nothing");
    assert!(change(&|test| test["runs"][0]["calibrations"][0]["host"] = json!("vscode")).is_err());
    assert!(change(&|test| test["runs"][0]["calibrations"][0]["probe"]["expect_source"] = json!("nihao")).is_err());
}

#[test]
fn j04_self_test_groups_must_all_pass() {
    let lines = attempts(&[("nihao ", FAILED)]);
    let change = |edit: &dyn Fn(&mut Value)| {
        let mut selftest = selftest_json();
        edit(&mut selftest["runs"][0]);
        report_with(&lines, selftest)
    };
    let one_correct = |run: &mut Value| run["calibrations"][0]["not_switched"][4]["reads"] = reads("你好");
    let one_old = |run: &mut Value| run["calibrations"][0]["held"][9]["reads"] = reads("nihao ");
    let nine = |run: &mut Value| {
        run["calibrations"][0]["held"].as_array_mut().unwrap().pop();
    };
    let went_on = |run: &mut Value| run["sentinels"][0]["exit_code"] = json!(0);
    let touched = |run: &mut Value| run["sentinels"][1]["text_after"] = json!("do not touchni");
    let no_tab = |run: &mut Value| {
        run["sentinels"].as_array_mut().unwrap().remove(1);
    };
    assert!(change(&one_correct).is_err());
    assert!(change(&one_old).is_err());
    assert!(change(&nine).is_err());
    assert!(change(&went_on).is_err());
    assert!(change(&touched).is_err());
    assert!(change(&no_tab).is_err());
    let crashed = |run: &mut Value| run["sentinels"][0]["exit_code"] = json!(101);
    let too_late = |run: &mut Value| run["sentinels"][0]["keys_pressed"] = json!(6);
    let too_early = |run: &mut Value| run["sentinels"][0]["keys_pressed"] = json!(0);
    assert!(change(&crashed).is_err(), "it did not stop on its own");
    assert!(change(&too_late).is_err(), "nothing was interrupted");
    assert!(change(&too_early).is_err(), "nothing was running yet");
}

#[test]
fn j04_an_unproven_mode_reading_counts_as_unread() {
    let mut selftest = selftest_json();
    let same = group("nihao ", json!([]), 3, on_pinyin());
    selftest["runs"][0]["calibrations"][0]["latin_mode"] = same;
    let partial = ("old", "ok", "partial");
    let summary = report_with(&attempts(&[("nihao ", partial)]), selftest.clone()).unwrap();
    assert_eq!(summary.cells[0].wide.failures, 1);
    assert_eq!(summary.cells[0].strict.verdict, Verdict::Unmeasurable);
    selftest["runs"][0]["calibrations"][0]["latin_mode"] = json!([]);
    assert!(report_with(&attempts(&[("nihao ", partial)]), selftest).is_ok());
}

#[test]
fn j04_the_leak_tail_can_come_from_the_self_test() {
    let mut protocol = protocol_json();
    protocol["pairs"]["latin>zh"]["leak"]["tail"] = Value::Null;
    let mut selftest = selftest_json();
    for calibration in selftest["runs"][0]["calibrations"].as_array_mut().unwrap() {
        calibration["probe"] = protocol["pairs"]["latin>zh"].clone();
        let mut tail = group("i好", json!([]), 3, on_pinyin());
        for row in tail.as_array_mut().unwrap() {
            row["events_expected"] = json!(10);
            row["events_injected"] = json!(10);
        }
        calibration["tail"] = tail;
    }
    let build_with = |selftest: Value, judged| {
        let protocol = Protocol::parse(&protocol.to_string()).unwrap();
        let selftest = serde_json::from_value(selftest).unwrap();
        build(&[protocol], &intake(&attempts(&[("ni好", judged)])), &[selftest])
    };
    let leak = ("first_key_leak", "ok", "target");
    let other = ("other", "ok", "target");
    assert!(build_with(selftest.clone(), leak).is_ok());
    selftest["runs"][0]["calibrations"][0]["tail"][2]["reads"] = reads("i号");
    assert!(build_with(selftest.clone(), leak).is_err(), "the tails disagree");
    assert!(build_with(selftest, other).is_ok(), "then a leak is just other text");
}

#[test]
fn j05_every_launch_is_accounted_for() {
    let mut lines = attempts(&[("nihao ", FAILED), ("你好", GOOD), ("你好", GOOD), ("你好", GOOD)]);
    lines[3] = "{\"kind\":\"end\",\"attem".into();
    lines.remove(5);
    let summary = report(&lines).unwrap();
    let wanted = Counts { launched: 4, interrupted: 1, bad_lines: 1, ended: 2 };
    assert_eq!(counts(&summary, "A-own"), wanted);
}

#[test]
fn j05_a_torn_start_line_is_charged_to_the_cell_its_end_line_names() {
    let mut lines = attempts(&[("你好", GOOD), ("你好", GOOD)]);
    lines[2] = "garbage".into();
    let summary = report(&lines).unwrap();
    let wanted = Counts { launched: 2, interrupted: 0, bad_lines: 1, ended: 1 };
    assert_eq!(counts(&summary, "A-own"), wanted);
    assert!(summary.unattributed_bad_lines.is_empty());
}

#[test]
fn j05_a_missing_end_and_a_torn_start_are_two_different_losses() {
    let mut lines = attempts(&[("你好", GOOD), ("你好", GOOD)]);
    lines[1] = "garbage".into();
    lines.remove(2);
    let summary = report(&lines).unwrap();
    let wanted = Counts { launched: 2, interrupted: 1, bad_lines: 1, ended: 0 };
    assert_eq!(counts(&summary, "A-own"), wanted);
}

#[test]
fn j05_a_bad_line_nobody_owns_is_charged_to_every_cell_of_its_file() {
    let mut lines = attempts(&[("你好", GOOD)]);
    lines.push(start_row("b1-9", "A-notepad", "A", "notepad", 30).to_string());
    lines.push(end_row("b1-9", "A-notepad", raw_json("你好"), GOOD).to_string());
    lines.push("\u{0}\u{0}\u{0}".into());
    let summary = report(&lines).unwrap();
    assert_eq!(summary.unattributed_bad_lines, ["b1.jsonl:5"]);
    let wanted = Counts { launched: 2, interrupted: 0, bad_lines: 1, ended: 1 };
    assert_eq!(counts(&summary, "A-own"), wanted);
    assert_eq!(counts(&summary, "A-notepad"), wanted);
}

#[test]
fn j05_report_refuses_when_the_counts_do_not_add_up() {
    let mut twice = attempts(&[("nihao ", FAILED)]);
    twice.push(twice[1].clone());
    assert!(report(&twice).is_err(), "two end lines for one start");

    let mut alone = attempts(&[("nihao ", FAILED), ("你好", GOOD)]);
    alone.remove(0);
    assert!(report(&alone).is_err(), "an end line without a start");

    let same_id = [attempts(&[("nihao ", FAILED)]), attempts(&[("nihao ", FAILED)])].concat();
    assert!(report(&same_id).is_err(), "one attempt id used twice");
}

#[test]
fn j05_bad_lines_of_every_kind_are_seen() {
    let good = attempts(&[("nihao ", FAILED)]);
    let mut intake = Intake::default();
    let mut bytes = good.join("\n").into_bytes();
    bytes.extend_from_slice(b"\n\xff\xfe\n[1]\n{\"kind\":\"other\"}\n{}\n");
    intake.add_file("x.jsonl", &bytes);
    assert_eq!(intake.unattributed.len(), 4, "{:?}", intake.unattributed);
}

#[test]
fn j05_a_missing_raw_field_costs_the_attempt_not_the_line() {
    let raw = without(raw_json("nihao "), "commit");
    let lines = [
        start_row("b1-0", "A-own", "A", "own", 0).to_string(),
        end_row("b1-0", "A-own", raw, ("undecided", "ok", "target")).to_string(),
    ];
    let summary = report(&lines).unwrap();
    assert_eq!(counts(&summary, "A-own"), Counts { launched: 1, ended: 1, ..Counts::default() });
    assert_eq!(summary.cells[0].text["undecided"], 1);
}

#[test]
fn j05_notes_say_why_a_cell_was_not_run() {
    let lines = [
        json!({"kind": "skip", "protocol": 7, "cell": "A-notepad", "reason": "already running"}).to_string(),
        json!({"kind": "stop", "reason": "a key was pressed"}).to_string(),
        json!({"kind": "batch", "batch": "b1"}).to_string(),
    ];
    let summary = report(&lines).unwrap();
    assert!(summary.unattributed_bad_lines.is_empty());
    let notepad = summary.cells.iter().find(|cell| cell.cell == "A-notepad").unwrap();
    assert_eq!(notepad.notes, ["already running"]);
}
