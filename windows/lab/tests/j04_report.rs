mod common;

use std::sync::atomic::{AtomicU32, Ordering};

use common::*;
use lab::calibration::{Calibration, SelfTest};
use lab::ingest::{Counts, Intake, read_cases};
use lab::model::SourceKind;
use lab::protocol::{Protocol, readback};
use lab::report::{Summary, build};
use serde_json::{Value, json};

const PASSED_AT: &str = "2027-01-01T00:00:00Z";

const GOOD: (&str, &str, &str) = ("正确", "成功", "是目标");
const FAILED: (&str, &str, &str) = ("旧语言", "成功", "是目标");

/// Start and end lines of attempts in cell A-own that produced these texts.
fn attempts(texts: &[(&str, (&str, &str, &str))]) -> Vec<String> {
    let mut lines = Vec::new();
    for (index, (text, judged)) in texts.iter().enumerate() {
        let id = format!("b1-{index}");
        lines.push(start_row(&id, "A-lab", "甲", "lab", index as u32).to_string());
        lines.push(end_row(&id, "A-lab", raw_json(text), *judged).to_string());
    }
    lines
}

/// A group of the self test whose trials ended with this text.
fn group((text, typing, wide): (&str, &str, bool), returns: Value, count: usize, state: Value) -> Value {
    let row = with(with(raw_json(text), "returns", returns), "pre", state);
    let row = with(with(row, "typing", json!(typing)), "wide", json!(wide));
    json!({"completed": PASSED_AT, "trials": vec![row; count]})
}

/// The probe without its commit key: the letters stand there and are not committed.
fn unsubmitted(host: &str) -> Value {
    let mut group = group(("nihao", "判不了", false), json!([]), 3, on_pinyin());
    for row in group["trials"].as_array_mut().unwrap() {
        (row["expected_events"], row["injected_events"]) = (json!(10), json!(10));
        row["scancodes"].as_array_mut().unwrap().pop();
        row["committed"] = json!(false);
        if host == "notepad" {
            (row["enter_time"], row["enter_events"]) = (after_commit(500), json!(2));
            row["after_enter"] = read_at(3500, "nihao");
        }
    }
    group
}

/// The rows of a group as the host gives them.
fn typed_in(host: &str, mut group: Value) -> Value {
    if host == "notepad" {
        for row in group["trials"].as_array_mut().unwrap() {
            *row = confirmed(row.take());
        }
    }
    group
}

fn selftest_json() -> Value {
    let latin_mode = with(on_pinyin(), "mode", json!("open,latin"));
    let calibration = |host: &str| {
        json!({
            "id": format!("c-{host}"), "host": host, "source": "latin", "target": "zh",
            "probe": "n i h a o space", "readback": readback(host),
            "expected_source": "nihao ", "expected_target": "你好", "target_values": on_pinyin(),
            "unswitched": typed_in(host, group(("nihao ", "旧语言", true), json!(["0x1"]), 10, on_latin())),
            "preset": typed_in(host, group(("你好", "正确", false), json!([]), 10, on_pinyin())),
            "unsubmitted": unsubmitted(host),
            "latin_mode": typed_in(host, group(("nihao ", "旧语言", false), json!([]), 3, latin_mode.clone()))
        })
    };
    let sentinel = |host: &str, kind: &str| {
        json!({"host": host, "kind": kind, "time": PASSED_AT, "exit": 3, "stopped": true,
               "keys_pressed": 2, "keys_planned": 6, "before": "do not touch", "after": "do not touch"})
    };
    json!({
        "machine": MACHINE, "lab": EXE, "interactive": true,
        "sentinels": [
            sentinel("lab", "other-window"), sentinel("lab", "same-app"),
            sentinel("notepad", "other-window"), sentinel("notepad", "same-app")
        ],
        "calibrations": [calibration("lab"), calibration("notepad")]
    })
}

/// The same group, typed without the first key of the probe.
fn first_key_left_out(mut group: Value) -> Value {
    for row in group["trials"].as_array_mut().unwrap() {
        (row["expected_events"], row["injected_events"]) = (json!(10), json!(10));
        row["scancodes"].as_array_mut().unwrap().remove(0);
    }
    group
}

fn intake(lines: &[String]) -> Intake {
    let mut intake = Intake::default();
    intake.add_file("b1.jsonl", (lines.join("\n") + "\n").as_bytes());
    intake
}

/// What the report says, after making sure that the command says the same and ends accordingly.
fn report_with(lines: &[String], selftest: Value) -> Result<Summary, Vec<String>> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let folder = Folder::new(&format!("command-{}", COUNT.fetch_add(1, Ordering::Relaxed)));
    folder.write("PROTOCOL.md", format!("\n```json\n{}\n```\n", protocol_json()));
    folder.write("attempts/b1.jsonl", lines.join("\n") + "\n");
    folder.write("selftest/selftest-aa11bb22.json", selftest.to_string());
    let command =
        lab(&["report", "--json", &folder.path("attempts"), &folder.path("PROTOCOL.md"), &folder.path("selftest")]);
    let said = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    let (code, out, err) = (command.status.code(), said(command.stdout), said(command.stderr));

    let selftest: SelfTest = serde_json::from_value(selftest).expect("a self test");
    let result = build(&protocol(), &intake(lines), &[selftest]);
    match &result {
        Ok(summary) => assert_eq!((code, out), (Some(0), serde_json::to_string_pretty(summary).unwrap() + "\n")),
        Err(errors) => assert_eq!((code, out.as_str(), err), (Some(1), "", errors.join("\n") + "\n")),
    }
    result
}

fn report(lines: &[String]) -> Result<Summary, Vec<String>> {
    report_with(lines, selftest_json())
}

/// The report on one failure whose self test was edited.
fn change(edit: &dyn Fn(&mut Value)) -> Result<Summary, Vec<String>> {
    let mut selftest = selftest_json();
    edit(&mut selftest);
    report_with(&attempts(&[("nihao ", FAILED)]), selftest)
}

fn counts(summary: &Summary, cell: &str) -> Counts {
    let cell = summary.cells.iter().find(|row| row.cell.id == cell).expect("every cell is listed");
    let ended = cell.typing.values().sum();
    Counts { started: cell.started, interrupted: cell.interrupted, bad: cell.bad, ended }
}

#[test]
fn j04_report_lists_every_cell_and_attempt() {
    let summary = report(&attempts(&[("nihao ", FAILED), ("你好", GOOD)])).unwrap();
    let ids = summary.cells.iter().map(|cell| cell.cell.id.as_str()).collect::<Vec<_>>();
    assert_eq!(ids, ["A-lab", "B-lab", "C-lab", "A-notepad", "ru-lab", "back-lab"]);
    assert_eq!(summary.cells[0].wide_conclusion, "测到了");
    assert_eq!((summary.cells[0].strict_fail, summary.cells[0].strict_n), (1, 2));
    assert_eq!(summary.cells[1].wide_conclusion, "测不了，no_data");
    assert_eq!(summary.attempts.len(), 2);
}

#[test]
fn j04_report_refuses_a_stored_verdict_that_does_not_follow_from_the_raw_fields() {
    for wrong in [("正确", "成功", "是目标"), ("旧语言", "被拒", "是目标"), ("旧语言", "成功", "读不全")]
    {
        let errors = report(&attempts(&[("nihao ", wrong)])).unwrap_err();
        assert!(errors[0].contains("b1-0"), "{errors:?}");
    }
    for column in ["typing", "call", "pre_state"] {
        let mut lines = attempts(&[("nihao ", FAILED)]);
        lines[1] = without(serde_json::from_str(&lines[1]).unwrap(), column).to_string();
        assert!(report(&lines).is_err(), "no stored {column}");
    }
    let mut lines = attempts(&[("nihao ", FAILED)]);
    let end = serde_json::from_str::<Value>(&lines[1]).unwrap();
    lines[1] = ["typing", "call", "pre_state"].into_iter().fold(end, without).to_string();
    assert!(report(&lines).is_err(), "nothing stored at all");
}

#[test]
fn j04_report_refuses_attempts_that_do_not_match_the_protocol() {
    for (key, value) in [
        ("path", json!("乙")),
        ("host", json!("notepad")),
        ("target", json!("ru")),
        ("state", json!("没打过")),
        ("delay", json!(0)),
        ("id", json!("nowhere")),
        ("version", json!("6")),
        ("target_kind", json!("layout")),
        ("probe", json!("n i h a o enter")),
        ("readback", json!("a glance")),
        ("calibration", json!("c-notepad")),
        ("time", json!("2027-01-01T03:00:00Z")),
    ] {
        let mut lines = attempts(&[("nihao ", FAILED)]);
        lines[0] = with(serde_json::from_str(&lines[0]).unwrap(), key, value).to_string();
        assert!(report(&lines).is_err(), "{key}");
    }
    for (key, value) in [("id", json!("B-lab")), ("version", json!("6"))] {
        let mut lines = attempts(&[("nihao ", FAILED)]);
        lines[1] = with(serde_json::from_str(&lines[1]).unwrap(), key, value).to_string();
        assert!(report(&lines).is_err(), "{key} of the end line");
    }
}

#[test]
fn j04_report_refuses_attempts_measured_before_the_self_test_passed() {
    assert!(change(&|_| {}).is_ok());
    let late = json!("2027-01-01T03:00:00Z");
    for group in ["unswitched", "preset", "unsubmitted", "latin_mode"] {
        assert!(change(&|test| test["calibrations"][0][group]["completed"] = late.clone()).is_err(), "{group}");
    }
    let tail = |time: Value| {
        let tail = with(group(("nihao ", "旧语言", false), json!([]), 3, on_pinyin()), "completed", time);
        change(&|test| test["calibrations"][0]["without_first_key"] = first_key_left_out(tail.clone()))
    };
    assert!(tail(json!(PASSED_AT)).is_ok());
    assert!(tail(late.clone()).is_err(), "without_first_key");
    assert!(change(&|test| test["sentinels"][1]["time"] = late.clone()).is_err());
    assert!(change(&|test| test["lab"] = json!("bb22aa11")).is_err(), "another exe");
    assert!(change(&|test| test["machine"] = json!("a cloud machine")).is_err(), "another machine");
    assert!(change(&|test| test["interactive"] = json!(false)).is_err(), "nobody could type there");
    for (key, value) in [
        ("id", "c9"),
        ("host", "vscode"),
        ("source", "ru"),
        ("probe", "n i h a o"),
        ("readback", "a glance"),
        ("expected_source", "nihao"),
        ("expected_target", "拟好"),
    ] {
        assert!(change(&|test| test["calibrations"][0][key] = json!(value)).is_err(), "{key}");
    }
}

#[test]
fn j04_nothing_an_exe_measured_counts_once_it_typed_without_the_focus() {
    let failed_later = |test: &mut Value| {
        let sentinel = &mut test["sentinels"][2];
        assert_eq!(sentinel["host"], "notepad");
        (sentinel["time"], sentinel["after"]) = (json!("2027-01-01T03:00:00Z"), json!("do not touchni"));
    };
    let errors = change(&failed_later).unwrap_err();
    assert!(errors[0].contains("focus test failed in notepad"), "{errors:?}");
}

#[test]
fn j04_attempts_of_two_machines_are_never_one_report() {
    let mut lines = attempts(&[("nihao ", FAILED), ("你好", GOOD)]);
    assert_eq!(report(&lines).unwrap().machine.as_deref(), Some(MACHINE));
    lines[2] = with(serde_json::from_str(&lines[2]).unwrap(), "machine", json!("another")).to_string();
    let errors = report(&lines).unwrap_err();
    assert!(errors.iter().any(|error| error.ends_with("another, test machine")), "{errors:?}");
    // Also when it was interrupted and there is nothing to judge.
    lines.pop();
    assert_eq!(report(&lines).unwrap_err(), ["the attempts are from more than one machine: another, test machine"]);
    lines[2] = without(serde_json::from_str(&lines[2]).unwrap(), "machine").to_string();
    assert_eq!(counts(&report(&lines).unwrap(), "A-lab").bad, 1, "a start line that names no machine");
}

#[test]
fn j04_self_test_groups_must_all_pass() {
    let one_correct = |run: &mut Value| {
        let trial = &mut run["calibrations"][0]["unswitched"]["trials"][4];
        (trial["reads"], trial["typing"]) = (reads("你好"), json!("正确"));
    };
    let one_refused = |run: &mut Value| {
        let trial = &mut run["calibrations"][0]["unswitched"]["trials"][4];
        (trial["returns"], trial["wide"]) = (json!(["0x0"]), json!(false));
    };
    let one_old = |run: &mut Value| {
        let trial = &mut run["calibrations"][0]["preset"]["trials"][9];
        (trial["reads"], trial["typing"]) = (reads("nihao "), json!("旧语言"));
    };
    let nine = |run: &mut Value| {
        run["calibrations"][0]["preset"]["trials"].as_array_mut().unwrap().pop();
    };
    let went_on = |run: &mut Value| run["sentinels"][0]["exit"] = json!(0);
    let was_ended = |run: &mut Value| run["sentinels"][0]["stopped"] = json!(false);
    let touched = |run: &mut Value| run["sentinels"][1]["after"] = json!("do not touchni");
    let no_tab = |run: &mut Value| {
        run["sentinels"].as_array_mut().unwrap().remove(1);
    };
    assert!(change(&one_correct).is_err());
    assert!(change(&one_refused).is_err(), "it does not count towards the wide N");
    assert!(change(&one_old).is_err());
    assert!(change(&nine).is_err());
    assert!(change(&went_on).is_err());
    assert!(change(&was_ended).is_err());
    assert!(change(&touched).is_err());
    assert!(change(&no_tab).is_err());
    let crashed = |run: &mut Value| run["sentinels"][0]["exit"] = json!(101);
    let too_late = |run: &mut Value| run["sentinels"][0]["keys_pressed"] = json!(6);
    let too_early = |run: &mut Value| run["sentinels"][0]["keys_pressed"] = json!(0);
    assert!(change(&crashed).is_err(), "it did not stop on its own");
    assert!(change(&too_late).is_err(), "nothing was interrupted");
    assert!(change(&too_early).is_err(), "nothing was running yet");
}

#[test]
fn a_keyboard_layout_composes_nothing_and_needs_no_such_group() {
    let on_russian = json!({"hkl": "0x04190419", "tsf": "0419:00000419", "mode": "closed"});
    let keys = |group: Value| {
        let mut group = group;
        for row in group["trials"].as_array_mut().unwrap() {
            row["scancodes"] = json!([0x22, 0x23, 0x39]);
            (row["expected_events"], row["injected_events"]) = (json!(6), json!(6));
        }
        group
    };
    let calibration = json!({
        "id": "c-ru", "host": "lab", "source": "latin", "target": "ru", "probe": "g h space",
        "readback": readback("lab"), "expected_source": "gh ", "expected_target": "пр ", "target_values": on_russian,
        "unswitched": keys(group(("gh ", "旧语言", true), json!(["0x1"]), 10, on_latin())),
        "preset": keys(group(("пр ", "正确", false), json!([]), 10, on_russian.clone()))
    });
    let calibration: Calibration = serde_json::from_value(calibration).unwrap();
    calibration.evaluate(&protocol()).unwrap();
}

#[test]
fn j04_no_attempt_without_a_self_test_that_noticed_an_open_composition() {
    let change = |edit: &dyn Fn(&mut Value)| change(&|test| edit(&mut test["calibrations"][0]));
    let nothing = |calibration: &mut Value| {
        for row in calibration["unsubmitted"]["trials"].as_array_mut().unwrap() {
            (row["typing"], row["reads"]) = (json!("没出字"), reads(""));
        }
    };
    assert!(change(&nothing).is_ok(), "a host may show nothing before the commit key");
    let missing = |calibration: &mut Value| drop(calibration.as_object_mut().unwrap().remove("unsubmitted"));
    let two = |calibration: &mut Value| drop(calibration["unsubmitted"]["trials"].as_array_mut().unwrap().pop());
    let taken = |calibration: &mut Value| {
        let row = &mut calibration["unsubmitted"]["trials"][1];
        (row["typing"], row["committed"]) = (json!("别的文字"), json!(true));
    };
    let unreadable = |calibration: &mut Value| {
        calibration["unsubmitted"]["trials"][1]["reads"] = json!([failed_read_at(3000)]);
    };
    let incomplete = |calibration: &mut Value| {
        let row = calibration["unsubmitted"]["trials"][1].as_object_mut().unwrap();
        row.remove("permission");
        row.insert("committed".into(), json!(true));
    };
    let too_late = |calibration: &mut Value| calibration["unsubmitted"]["completed"] = json!("2027-01-01T09:00:00Z");
    for (edit, why) in [
        (&missing as &dyn Fn(&mut Value), "missing"),
        (&two, "two of three"),
        (&taken, "taken for committed"),
        (&unreadable, "undecided for another reason"),
        (&incomplete, "undecided for a missing field"),
        (&too_late, "finished after the attempt"),
    ] {
        assert!(change(edit).is_err(), "{why}");
    }
}

#[test]
fn j04_an_enter_key_nobody_saw_the_effect_of_calibrates_nothing() {
    let evaluate = |edit: &dyn Fn(&mut Value)| {
        let mut calibration = selftest_json()["calibrations"][1].take();
        calibration["unsubmitted"]["trials"].as_array_mut().unwrap().iter_mut().for_each(edit);
        serde_json::from_value::<Calibration>(calibration).unwrap().evaluate(&protocol())
    };
    assert!(evaluate(&|_| {}).is_ok(), "the letters took the key for themselves");
    assert!(evaluate(&|row| row["after_enter"] = failed_read_at(3500)).is_err(), "the read failed");
    assert!(evaluate(&|row| row["after_enter"] = json!(null)).is_err(), "it was never read");
    assert!(evaluate(&|row| row["after_enter"] = read_at(3499, "nihao")).is_err(), "it could still have come");
    assert!(evaluate(&|row| row["after_enter"] = read_at(3600, "nihao\n")).is_err(), "it came, only late");
    for events in [json!(0), json!(1), json!(null), json!("2")] {
        assert!(evaluate(&|row| row["enter_events"] = events.clone()).is_err(), "injected: {events}");
    }
    // The last read was 500 ms after the last letter.
    let early = |row: &mut Value| row["enter_time"] = after_commit(499);
    assert!(evaluate(&early).is_err(), "it was pressed before the letters had settled");
}

#[test]
fn j04_letters_that_waited_count_only_with_every_raw_field() {
    for (index, host) in ["lab", "notepad"].into_iter().enumerate() {
        let evaluate = |edit: &dyn Fn(&mut Value)| {
            let mut calibration = selftest_json()["calibrations"][index].take();
            edit(&mut calibration["unsubmitted"]["trials"][1]);
            serde_json::from_value::<Calibration>(calibration).unwrap().evaluate(&protocol())
        };
        assert!(evaluate(&|_| {}).is_ok());
        for key in [
            "permission",
            "focus",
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
        ] {
            assert!(evaluate(&|row| row[key] = json!(null)).is_err(), "{host}: no {key}");
        }
        assert!(evaluate(&|row| row["committed"] = json!(true)).is_err(), "{host}: it says that it was committed");
        assert!(evaluate(&|row| row["scancodes"][0] = json!(0x32)).is_err(), "{host}: another key");
        assert!(evaluate(&|row| row["scancodes"][4] = json!(0x39)).is_err(), "{host}: the commit key");
        assert!(evaluate(&|row| row["pre"] = json!({"hkl": "0x08040804"})).is_err(), "{host}: a state half recorded");
    }
}

#[test]
fn j04_what_the_self_test_stored_has_to_follow_from_its_raw_fields() {
    let change = |edit: &dyn Fn(&mut Value)| change(&|test| edit(&mut test["calibrations"][0]));
    assert!(change(&|test| test["unswitched"]["trials"][0]["typing"] = json!("正确")).is_err());
    assert!(change(&|test| test["unswitched"]["trials"][0]["wide"] = json!(false)).is_err());
    assert!(change(&|test| test["unswitched"]["trials"][0]["reads"] = reads("你好")).is_err());
    assert!(change(&|test| test["target_values"]["hkl"] = json!("0x04110411")).is_err());
    assert!(change(&|test| test["unsubmitted"]["trials"][0]["wide"] = json!(true)).is_err());
    assert!(change(&|test| test["latin_mode"]["trials"][0]["wide"] = json!(true)).is_err());
    let tail = first_key_left_out(group(("i好", "别的文字", false), json!([]), 3, on_pinyin()));
    let with_tail = |key: &str, value: Value| {
        change(&|test| {
            test["without_first_key"] = tail.clone();
            test["without_first_key"]["trials"][1][key] = value.clone();
        })
    };
    assert!(with_tail("typing", json!("别的文字")).is_ok());
    assert!(with_tail("typing", json!("正确")).is_err());
    assert!(with_tail("wide", json!(true)).is_err());
}

#[test]
fn j04_a_stored_verdict_is_checked_in_a_group_that_nothing_depends_on() {
    let mut protocol = protocol();
    protocol.sources.get_mut("zh").unwrap().kind = SourceKind::Layout;
    let evaluate = |group: &str, wide: bool| {
        let mut calibration = selftest_json()["calibrations"][0].take();
        calibration[group]["trials"][1]["wide"] = json!(wide);
        serde_json::from_value::<Calibration>(calibration).unwrap().evaluate(&protocol).is_ok()
    };
    for group in ["unsubmitted", "latin_mode"] {
        assert!(evaluate(group, false), "{group}: a keyboard layout needs none");
        assert!(!evaluate(group, true), "{group}: but its raw fields say otherwise");
    }
}

#[test]
fn j04_an_unproven_mode_reading_counts_as_unread() {
    let mut selftest = selftest_json();
    let same = group(("nihao ", "旧语言", false), json!([]), 3, on_pinyin());
    selftest["calibrations"][0]["latin_mode"] = same;
    let partial = ("旧语言", "成功", "读不全");
    let report = |selftest: &Value| report_with(&attempts(&[("nihao ", partial)]), selftest.clone());
    assert!(report(&selftest).is_err(), "the stored target values still claim to know the mode");
    selftest["calibrations"][0]["target_values"]["mode"] = json!("读不到");
    let summary = report(&selftest).unwrap();
    assert_eq!(summary.cells[0].wide_fail, 1);
    assert_eq!(summary.cells[0].strict_conclusion, "测不了，读不全");
    let calibration = selftest["calibrations"][0].as_object_mut().unwrap();
    calibration.remove("latin_mode");
    assert!(report(&selftest).is_ok());
}

#[test]
fn j04_a_mode_reading_is_proven_by_three_attempts_and_no_fewer() {
    for left in [1, 2] {
        let short = |test: &mut Value| {
            test["calibrations"][0]["latin_mode"]["trials"].as_array_mut().unwrap().truncate(left);
        };
        assert!(change(&short).is_err(), "{left} attempts, and the stored target values still claim to know the mode");
    }
    let one_differs = |test: &mut Value| {
        let trial = &mut test["calibrations"][0]["preset"]["trials"][4];
        trial["pre"]["mode"] = json!("open,something");
    };
    assert!(change(&one_differs).is_err(), "readings that disagree are no reading");
}

#[test]
fn j04_the_leak_tail_can_come_from_the_self_test() {
    let mut protocol = protocol_json();
    protocol["pairs"][0]["leak"]["tail"] = Value::Null;
    let mut selftest = selftest_json();
    let tail = group(("i好", "别的文字", false), json!([]), 3, on_pinyin());
    selftest["calibrations"][0]["without_first_key"] = first_key_left_out(tail);
    let build_with = |selftest: Value, judged| {
        let protocol = Protocol::parse(&protocol.to_string()).unwrap();
        let selftest = serde_json::from_value(selftest).unwrap();
        build(&protocol, &intake(&attempts(&[("ni好", judged)])), &[selftest])
    };
    let leak = ("首键漏出", "成功", "是目标");
    let other = ("别的文字", "成功", "是目标");
    assert!(build_with(selftest.clone(), leak).is_ok());
    selftest["calibrations"][0]["without_first_key"]["trials"][2]["reads"] = reads("i号");
    assert!(build_with(selftest.clone(), leak).is_err(), "the tails disagree");
    assert!(build_with(selftest, other).is_ok(), "then a leak is just other text");
}

#[test]
fn j05_every_launch_is_accounted_for() {
    let mut lines = attempts(&[("nihao ", FAILED), ("你好", GOOD), ("你好", GOOD), ("你好", GOOD)]);
    lines[3] = "{\"event\":\"结束\",\"attem".into();
    lines.remove(5);
    let summary = report(&lines).unwrap();
    let wanted = Counts { started: 4, interrupted: 1, bad: 1, ended: 2 };
    assert_eq!(counts(&summary, "A-lab"), wanted);
}

#[test]
fn j05_a_torn_start_line_is_charged_to_the_cell_its_end_line_names() {
    let mut lines = attempts(&[("你好", GOOD), ("你好", GOOD)]);
    lines[2] = "garbage".into();
    let summary = report(&lines).unwrap();
    let wanted = Counts { started: 2, interrupted: 0, bad: 1, ended: 1 };
    assert_eq!(counts(&summary, "A-lab"), wanted);
    assert!(summary.unattributed_bad_lines.is_empty());
}

#[test]
fn j05_a_missing_end_and_a_torn_start_are_two_different_losses() {
    let mut lines = attempts(&[("你好", GOOD), ("你好", GOOD)]);
    lines[1] = "garbage".into();
    lines.remove(2);
    let summary = report(&lines).unwrap();
    let wanted = Counts { started: 2, interrupted: 1, bad: 1, ended: 0 };
    assert_eq!(counts(&summary, "A-lab"), wanted);
}

#[test]
fn j05_a_bad_line_nobody_owns_is_charged_to_every_cell_of_its_file() {
    let mut lines = attempts(&[("你好", GOOD)]);
    lines.push(start_row("b1-9", "A-notepad", "甲", "notepad", 30).to_string());
    lines.push(end_row("b1-9", "A-notepad", confirmed(raw_json("你好")), GOOD).to_string());
    lines.push("\u{0}\u{0}\u{0}".into());
    let summary = report(&lines).unwrap();
    assert_eq!(summary.unattributed_bad_lines, ["b1.jsonl:5"]);
    let wanted = Counts { started: 2, interrupted: 0, bad: 1, ended: 1 };
    assert_eq!(counts(&summary, "A-lab"), wanted);
    assert_eq!(counts(&summary, "A-notepad"), wanted);
}

#[test]
fn j05_report_refuses_a_file_whose_bad_lines_cannot_be_charged() {
    let mut intake = Intake::default();
    intake.add_file("x.jsonl", b"\xff\xfe\x00{\n");
    assert_eq!(intake.errors, ["x.jsonl:1: unreadable, and no line of the file names a cell"]);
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
fn j05_an_attempt_that_is_over_does_not_end_again() {
    let once = attempts(&[("nihao ", FAILED)]);
    let end = serde_json::from_str::<Value>(&once[1]).unwrap();
    for again in [end.clone(), with(end, "call", json!("被拒"))] {
        // A line nobody can read in between is not the start line of the second one.
        let lines = [once.clone(), vec!["garbage".into(), again.to_string()]].concat();
        let errors = report(&lines).unwrap_err();
        assert_eq!(errors, ["b1.jsonl:4: attempt b1-0 ends without a start"]);
    }
    let torn = ["garbage".into(), once[1].clone(), once[0].clone()];
    assert_eq!(report(&torn).unwrap_err(), ["b1.jsonl:3: attempt b1-0 is started twice"]);
}

#[test]
fn j05_bad_lines_of_every_kind_are_seen() {
    let good = attempts(&[("nihao ", FAILED)]);
    let mut intake = Intake::default();
    let mut bytes = good.join("\n").into_bytes();
    bytes.extend_from_slice(b"\n\xff\xfe\n[1]\n{\"event\":\"other\"}\n{}\n");
    intake.add_file("x.jsonl", &bytes);
    assert_eq!(intake.unattributed.len(), 4, "{:?}", intake.unattributed);
}

#[test]
fn j05_a_missing_raw_field_costs_the_attempt_not_the_line() {
    let raw = without(raw_json("nihao "), "commit_evidence");
    let lines = [
        start_row("b1-0", "A-lab", "甲", "lab", 0).to_string(),
        end_row("b1-0", "A-lab", raw, ("判不了", "成功", "是目标")).to_string(),
    ];
    let summary = report(&lines).unwrap();
    assert_eq!(counts(&summary, "A-lab"), Counts { started: 1, ended: 1, ..Counts::default() });
    assert_eq!(summary.cells[0].typing["判不了"], 1);
}

#[test]
fn j05_a_line_that_stands_in_for_a_torn_one_counts_as_bad() {
    let mut lines = attempts(&[("nihao ", FAILED), ("你好", GOOD)]);
    lines[3] = json!({"event": "坏行", "attempt": "b1-1", "time": "2027-01-01T02:00:00Z",
                      "file": "b1-1.raw", "sha256": "00", "reason": "torn end line"})
    .to_string();
    let summary = report(&lines).unwrap();
    assert_eq!(counts(&summary, "A-lab"), Counts { started: 2, interrupted: 0, bad: 1, ended: 1 });
    lines.remove(2);
    assert!(report(&lines).is_err(), "nothing was started");
}

#[test]
fn j05_attempts_may_overlap_in_a_file() {
    let lines = attempts(&[("nihao ", FAILED), ("你好", GOOD), ("你好", GOOD)]);
    let mixed = [0, 2, 1, 4, 3].map(|index| lines[index].clone());
    let summary = report(&mixed).unwrap();
    assert_eq!(counts(&summary, "A-lab"), Counts { started: 3, interrupted: 1, bad: 0, ended: 2 });
}

#[test]
fn remarks_beside_the_attempts_say_why_a_cell_was_not_run() {
    let log = [
        json!({"kind": "batch", "batch": "b1"}).to_string(),
        json!({"kind": "skip", "version": "7", "id": "A-notepad", "reason": "already running"}).to_string(),
        json!({"kind": "skip", "version": "7", "id": "A-notepad", "reason": "already running"}).to_string(),
        "{\"kind\":\"sk".to_string(),
        json!({"kind": "no_reboot", "reference": "Q1", "answer": "不重启"}).to_string(),
    ];
    let mut intake = intake(&[]);
    intake.add_log(log.join("\n").as_bytes());
    let answer = intake.no_reboot.clone().expect("the answer of the owner");
    assert_eq!((answer.reference.as_str(), answer.answer.as_str()), ("Q1", "不重启"));
    let summary = build(&protocol(), &intake, &[]).unwrap();
    let notepad = summary.cells.iter().find(|cell| cell.cell.id == "A-notepad").unwrap();
    assert_eq!(notepad.reason.as_deref(), Some("already running"));

    intake.add_log(json!({"kind": "skip", "version": "7", "id": "nowhere", "reason": "x"}).to_string().as_bytes());
    assert!(build(&protocol(), &intake, &[]).is_err(), "a remark about a cell that does not exist");
}

#[test]
fn a_remark_about_a_version_nothing_was_measured_with_stands_in_nobodys_way() {
    let mut intake = intake(&[]);
    let skipped = json!({"kind": "skip", "version": "6", "id": "A-old", "reason": "already running"});
    intake.add_log(skipped.to_string().as_bytes());
    let summary = build(&protocol(), &intake, &[]).unwrap();
    assert!(summary.cells.iter().all(|cell| cell.cell.version == "7"));
}

fn event(name: &str, mut value: Value) -> String {
    value["event"] = json!(name);
    value.to_string()
}

#[test]
fn j04_a_file_of_cases_brings_its_own_protocol_and_self_test() {
    let attempts = attempts(&[("nihao ", FAILED), ("你好", GOOD)]);
    let mut lines = vec![event("协议", protocol_json()), event("自检", selftest_json())];
    lines.extend(attempts.iter().cloned());
    let read = |lines: &[String]| {
        let (protocol, tests, intake) = read_cases("cases.jsonl", lines.join("\n").as_bytes())?;
        build(&protocol, &intake, &tests).map_err(|errors| errors.join("; "))
    };
    let summary = read(&lines).unwrap();
    assert_eq!((summary.cells[0].wide_fail, summary.cells[0].wide_n), (1, 2));

    // Whoever writes the cases may leave the verdict to the report, but not give another one.
    let end = serde_json::from_str::<Value>(&lines[3]).unwrap();
    let silent = ["typing", "call", "pre_state"].into_iter().fold(end.clone(), without);
    lines[3] = silent.to_string();
    let summary = read(&lines).unwrap();
    assert_eq!(serde_json::to_value(&summary.attempts[0]).unwrap()["typing"], "旧语言");
    lines[3] = with(end, "typing", json!("正确")).to_string();
    assert!(read(&lines).is_err());

    assert!(read(&attempts).unwrap_err().contains("no line holds the protocol"));
}

#[test]
fn j04_attempts_of_an_earlier_version_keep_their_own_cells() {
    let mut protocol = protocol_json();
    let earlier = protocol_json();
    protocol["version"] = json!("8");
    protocol["changes"] = json!("fewer cells");
    protocol["cells"].as_array_mut().unwrap().truncate(1);
    protocol["cells"][0]["version"] = json!("8");
    protocol["earlier"] = json!([earlier]);
    let protocol = Protocol::parse(&protocol.to_string()).unwrap();
    let selftest = serde_json::from_value::<SelfTest>(selftest_json()).unwrap();

    let summary = build(&protocol, &intake(&attempts(&[("nihao ", FAILED)])), &[selftest]).unwrap();
    let cells = summary.cells.iter().map(|cell| (cell.cell.version.as_str(), cell.started)).collect::<Vec<_>>();
    assert_eq!(cells, [("7", 1), ("7", 0), ("7", 0), ("7", 0), ("7", 0), ("7", 0), ("8", 0)]);
    let summary = build(&protocol, &Intake::default(), &[]).unwrap();
    assert_eq!(summary.cells.len(), 1, "a version nothing was measured with is not listed");
}

/// The names the acceptance check reads, which does not share any code with this package.
#[test]
fn j04_the_report_has_the_names_the_acceptance_check_reads() {
    let summary = report(&attempts(&[("nihao ", FAILED), ("你好", GOOD)])).unwrap();
    let value = serde_json::to_value(&summary).unwrap();
    let cell = &value["cells"][0];
    for (key, wanted) in [
        ("id", json!("A-lab")),
        ("version", json!("7")),
        ("path", json!("甲")),
        ("state", json!("刚打过拉丁字母")),
        ("delay", json!(200)),
        ("started", json!(2)),
        ("interrupted", json!(0)),
        ("bad", json!(0)),
        ("decidable", json!(2)),
        ("rejected", json!(0)),
        ("wide_n", json!(2)),
        ("strict_n", json!(2)),
        ("wide_fail", json!(1)),
        ("strict_fail", json!(1)),
        ("wide_longest", json!(1)),
        ("strict_longest", json!(1)),
        ("wide_hkl_target", json!(1)),
        ("wide_by_state", json!({"是目标": 1, "不是目标": 0, "读不全": 0})),
        ("wide_conclusion", json!("测到了")),
        ("strict_conclusion", json!("测到了")),
        ("shortfall", json!(98)),
        ("boot_shortfall", json!(2)),
    ] {
        assert_eq!(cell[key], wanted, "{key}");
    }
    for typing in ["无效", "判不了", "旧语言", "正确", "首键漏出", "没出字", "别的文字"] {
        assert!(cell[typing].is_u64(), "{typing}");
    }
    let first =
        json!({"id": "b1-0", "version": "7", "cell": "A-lab", "typing": "旧语言", "call": "成功", "state": "是目标"});
    assert_eq!(value["attempts"][0], first);
}

#[test]
fn the_report_says_how_many_cells_were_tested_for_clusters() {
    let mut texts = vec![("nihao ", FAILED); 3];
    texts.extend(vec![("你好", GOOD); 30]);
    let mut lines = attempts(&texts);
    let count = |lines: &[String]| {
        let summary = report(lines).unwrap();
        (summary.wide_clusters_tested, summary.strict_clusters_tested)
    };
    assert_eq!(count(&lines), (1, 1));
    // None of them was on the target before typing.
    let off_target = lines.iter().map(|line| {
        let row = serde_json::from_str::<Value>(line).unwrap();
        let end = row["event"] == "结束";
        let row = if end { with(with(row, "pre", on_latin()), "pre_state", json!("不是目标")) } else { row };
        row.to_string()
    });
    assert_eq!(count(&off_target.collect::<Vec<_>>()), (1, 0));
    // Too few failures of a cell to say anything.
    lines.drain(..4);
    assert_eq!(count(&lines), (0, 0));
}

#[test]
fn the_short_table_names_every_gap() {
    let table = |count: usize| {
        let folder = Folder::new(&format!("table-{count}"));
        let mut lines = vec![event("协议", protocol_json()), event("自检", selftest_json())];
        lines.extend(attempts(&vec![("nihao ", FAILED); count]));
        folder.write("cases.jsonl", lines.join("\n"));
        String::from_utf8(lab(&["report", &folder.path("cases.jsonl")]).stdout).unwrap()
    };
    let one = table(1);
    assert!(
        one.contains("7 A-lab | 1 | 1 | 测到了 (1 of 1) | 测到了 (1 of 1) | 99 attempts, 2 boots, not col"),
        "{one}"
    );
    assert!(
        one.contains("7 B-lab | 0 | 0 | 测不了，no_data (0 of 0) | 测不了，no_data (0 of 0) | 30 attempts, not col")
    );
    // Enough attempts, but all of them in one boot.
    let hundred = table(100);
    assert!(hundred.contains("测到了 (100 of 100) | 1 boots, not collected yet\n"), "{hundred}");
    assert!(hundred.ends_with("tested for clustered failures: 0 cells wide, 0 strict, each at 5%\n"), "{hundred}");
}

#[test]
fn a_torn_line_ends_the_row_of_bad_attempts() {
    let undecided = ("判不了", "成功", "是目标");
    let mut lines = Vec::new();
    for index in 0..3 {
        let id = format!("b1-{index}");
        let raw = without(raw_json("nihao "), "commit_evidence");
        lines.push(start_row(&id, "A-lab", "甲", "lab", index).to_string());
        lines.push(end_row(&id, "A-lab", raw, undecided).to_string());
    }
    assert_eq!(report(&lines).unwrap().cells[0].bad_in_a_row, 3);
    lines[3].truncate(20);
    assert_eq!(report(&lines).unwrap().cells[0].bad_in_a_row, 1);
    lines.push(start_row("b1-3", "A-lab", "甲", "lab", 3).to_string());
    assert_eq!(report(&lines).unwrap().cells[0].bad_in_a_row, 0, "the last one was interrupted");
}
