//! What conclude makes of the archives of the runs. Every archive here is one that lab report accepts.

mod common;

use std::fs;
use std::process::{Command, Output};

use common::*;
use serde_json::{Value, json};

const COMMIT: &str = "0123456789abcdef";
const PASSED_AT: &str = "2027-01-01T00:00:00Z";
const HOSTS: [&str; 5] = ["lab", "notepad", "chromium", "vscode", "terminal"];
const CELLS: [(&str, &str, &str); 6] = [
    ("A-lab", "lab", "刚打过拉丁字母"),
    ("C-lab-fresh", "lab", "没打过"),
    ("A-notepad", "notepad", "刚打过拉丁字母"),
    ("A-chromium", "chromium", "刚打过拉丁字母"),
    ("A-vscode", "vscode", "刚打过拉丁字母"),
    ("A-terminal", "terminal", "刚打过拉丁字母"),
];

/// The files of one run, before they are written.
struct Files {
    about: Value,
    begun: bool,
    tested: Vec<&'static str>,
    selftest: Value,
    attempts: Vec<Attempt>,
    /// Goes into the raw file as it is, before the attempt with this index.
    torn: Option<usize>,
}

#[derive(Clone)]
struct Attempt {
    cell: &'static str,
    host: &'static str,
    state: &'static str,
    /// What came out; None has no end line.
    end: Option<(Value, &'static str)>,
}

fn host_raw(host: &str, text: &str) -> Value {
    let raw = raw_json(text);
    if matches!(host, "notepad" | "vscode") { confirmed(raw) } else { raw }
}

fn good(host: &str) -> Option<(Value, &'static str)> {
    Some((host_raw(host, "你好"), "正确"))
}

/// The latin letters came out although the call succeeded.
fn failed(host: &str) -> Option<(Value, &'static str)> {
    Some((host_raw(host, "nihao "), "旧语言"))
}

fn no_text() -> Option<(Value, &'static str)> {
    Some((raw_json(""), "没出字"))
}

fn group(raw: Value, typing: &str, wide: bool, returns: Value, state: Value, count: usize) -> Value {
    let row = with(with(raw, "returns", returns), "pre", state);
    let row = with(with(row, "typing", json!(typing)), "wide", json!(wide));
    json!({"completed": PASSED_AT, "trials": vec![row; count]})
}

/// The letters without the commit key, read the way they always were.
fn waiting(host: &str) -> Value {
    let mut raw =
        with(raw_json(if matches!(host, "chromium" | "vscode") { "nihao" } else { "" }), "committed", json!(false));
    (raw["expected_events"], raw["injected_events"]) = (json!(10), json!(10));
    raw["scancodes"].as_array_mut().unwrap().pop();
    raw["commit_evidence"] = json!(match host {
        "chromium" => "composition events of the page",
        "vscode" => "an Enter key after the text did not start a new line",
        _ => "there is no text",
    });
    if host == "vscode" {
        (raw["enter_time"], raw["enter_events"]) = (after_commit(500), json!(2));
        raw["after_enter"] = read_at(3500, "nihao");
    }
    let typing = if matches!(host, "chromium" | "vscode") { "判不了" } else { "没出字" };
    group(raw, typing, false, json!([]), on_pinyin(), 3)
}

fn calibration(host: &str) -> Value {
    let latin_mode = with(on_pinyin(), "mode", json!("open,latin"));
    json!({
        "id": format!("c-{host}"), "host": host, "source": "latin", "target": "zh",
        "probe": "n i h a o space", "readback": lab::protocol::readback(host),
        "expected_source": "nihao ", "expected_target": "你好", "target_values": on_pinyin(),
        "unswitched": group(host_raw(host, "nihao "), "旧语言", true, json!(["0x1"]), on_latin(), 10),
        "preset": group(host_raw(host, "你好"), "正确", false, json!([]), on_pinyin(), 10),
        "unsubmitted": waiting(host),
        "latin_mode": group(host_raw(host, "nihao "), "旧语言", false, json!([]), latin_mode, 3),
    })
}

/// A pair whose target composes nothing, so that it has no group without the commit key.
fn to_russian(host: &str) -> Value {
    let typed = |text: &str| {
        let mut raw = with(host_raw(host, text), "scancodes", json!([0x22, 0x23, 0x39]));
        (raw["expected_events"], raw["injected_events"]) = (json!(6), json!(6));
        raw
    };
    let russian = json!({"hkl": "0x04190419", "tsf": "0419:00000419", "mode": "closed"});
    json!({
        "id": format!("ru-{host}"), "host": host, "source": "latin", "target": "ru",
        "probe": "g h space", "readback": lab::protocol::readback(host),
        "expected_source": "gh ", "expected_target": "пр ", "target_values": russian,
        "unswitched": group(typed("gh "), "旧语言", true, json!(["0x1"]), on_latin(), 10),
        "preset": group(typed("пр "), "正确", false, json!([]), russian, 10),
    })
}

fn sentinel(host: &str, kind: &str) -> Value {
    json!({"host": host, "kind": kind, "time": PASSED_AT, "exit": 3, "stopped": true,
           "keys_pressed": 2, "keys_planned": 6, "before": "do not touch", "after": "do not touch"})
}

fn protocol_text() -> String {
    let mut protocol = protocol_json();
    let cell = |(id, host, state): (&str, &str, &str)| {
        json!({"id": id, "version": "7", "path": "甲", "source": "latin", "target": "zh", "host": host,
               "state": state, "delay": 200, "direction": "拉丁到中文", "main": true, "n": 30})
    };
    protocol["cells"] = CELLS.map(cell).to_vec().into();
    protocol["expand"]["hosts"] = json!([]);
    format!("\n```json\n{protocol}\n```\n")
}

impl Files {
    fn new(number: usize) -> Files {
        let title = |number: usize| format!("MEASUREMENT {number} of at most 3 on the registered commit {COMMIT}");
        let earlier = (1..number).map(|before| json!({"run": format!("10{before}"), "title": title(before)}));
        let of_cell = |(cell, host, state)| vec![Attempt { cell, host, state, end: good(host) }; 30];
        let sentinels = HOSTS.iter().flat_map(|host| [sentinel(host, "other-window"), sentinel(host, "same-app")]);
        Files {
            about: json!({
                "what": "measurement", "number": number.to_string(), "registered": COMMIT, "commit": COMMIT,
                "protocol": "7", "run": format!("10{number}"), "attempt": "1", "machine": MACHINE, "refused": [],
                "earlier": earlier.collect::<Vec<_>>()
            }),
            begun: true,
            tested: HOSTS.to_vec(),
            selftest: json!({
                "machine": MACHINE, "lab": EXE, "interactive": true,
                "sentinels": sentinels.collect::<Vec<_>>(), "calibrations": HOSTS.map(calibration)
            }),
            attempts: CELLS.into_iter().flat_map(of_cell).collect(),
            torn: None,
        }
    }

    fn calibration(&mut self, host: &str) -> &mut Value {
        let all = self.selftest["calibrations"].as_array_mut().unwrap();
        all.iter_mut().find(|calibration| calibration["host"] == host).unwrap()
    }

    /// The attempts of a cell come out like this instead, as many as there are.
    fn come_out(&mut self, cell: &str, ends: &[Option<(Value, &'static str)>]) {
        let of_cell = self.attempts.iter_mut().filter(|attempt| attempt.cell == cell);
        of_cell.zip(ends).for_each(|(attempt, end)| attempt.end = end.clone());
    }

    /// The host did not pass its self test, so nothing is measured in it.
    fn leave_out(&mut self, host: &str) {
        for list in ["sentinels", "calibrations"] {
            self.selftest[list].as_array_mut().unwrap().retain(|row| row["host"] != host);
        }
        self.attempts.retain(|attempt| attempt.host != host);
    }

    fn write(&self, folder: &Folder) {
        folder.write("PROTOCOL.md", protocol_text());
        folder.write("run.json", self.about.to_string());
        if !self.begun {
            return;
        }
        folder.write("begun.json", json!({"begun": PASSED_AT, "exe": EXE.to_uppercase()}).to_string());
        let commands = self.tested.iter().map(|host| json!({"did": format!("selftest {host}"), "exit": 0}).to_string());
        folder.write("commands.jsonl", commands.collect::<Vec<_>>().join("\n") + "\n");
        folder.write("selftest-aa11bb22.json", self.selftest.to_string());
        let mut lines = Vec::new();
        for (index, Attempt { cell, host, state, end }) in self.attempts.iter().enumerate() {
            if self.torn == Some(index) {
                lines.push("{\"event\":\"开".to_string());
            }
            let id = format!("a{index}");
            lines.push(with(start_row(&id, cell, "甲", host, index as u32), "state", json!(state)).to_string());
            if let Some((raw, typing)) = end {
                lines.push(end_row(&id, cell, raw.clone(), (typing, "成功", "是目标")).to_string());
            }
        }
        folder.write("attempts/b1.jsonl", lines.join("\n") + "\n");
        report(folder);
    }
}

fn report(folder: &Folder) {
    let [out, attempts, protocol] = ["summary.json", "attempts", "PROTOCOL.md"].map(|name| folder.path(name));
    let done = lab(&["report", "--json", "--out", &out, &attempts, &protocol, &folder.path("")]);
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

struct Said {
    code: i32,
    out: String,
    err: String,
    all: Value,
}

impl Said {
    fn wide(&self, cell: &str) -> String {
        let cells = self.all["cells"].as_array().unwrap();
        let cell = cells.iter().find(|row| row["cell"] == cell).unwrap();
        cell["wide"].as_str().unwrap().into()
    }

    /// Cells of the run with this index whose conclusion is not the one of the tool.
    fn lowered(&self, run: usize) -> Vec<String> {
        let rows = self.all["runs"][run]["cells"].as_array().unwrap().iter();
        let lowered = rows.filter(|row| row["wide"]["conclusion"] != row["wide"]["by_the_tool"]);
        lowered.map(|row| row["cell"].as_str().unwrap().to_string()).collect()
    }

    fn refuses(&self, why: &str) {
        assert_eq!(self.code, 2, "{}{}", self.out, self.err);
        assert!(self.err.contains(why), "{}", self.err);
    }
}

fn conclude(one: bool, folders: &[&Folder]) -> Said {
    let out = folders[0].path("conclusions.json");
    let _ = fs::remove_file(&out);
    let mut command = Command::new(env!("CARGO_BIN_EXE_conclude"));
    command.args(one.then_some("--one")).args(["--out", &out, &folders[0].path("PROTOCOL.md")]);
    let Output { status, stdout, stderr } = command.args(folders.iter().map(|folder| &folder.0)).output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    let all = fs::read_to_string(&out).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    Said { code: status.code().unwrap(), out: text(stdout), err: text(stderr), all }
}

/// One run after the other, each changed by its own function.
fn runs(name: &str, edits: &[&dyn Fn(&mut Files)]) -> Vec<Folder> {
    let run = |(index, edit): (usize, &&dyn Fn(&mut Files))| {
        let folder = Folder::new(&format!("conclude-{name}-{}", index + 1));
        let mut files = Files::new(index + 1);
        edit(&mut files);
        files.write(&folder);
        folder
    };
    edits.iter().enumerate().map(run).collect()
}

fn over_all(name: &str, edits: &[&dyn Fn(&mut Files)]) -> Said {
    conclude(false, &runs(name, edits).iter().collect::<Vec<_>>())
}

fn as_it_is(_: &mut Files) {}

fn without_vscode(files: &mut Files) {
    files.leave_out("vscode");
}

#[test]
fn nothing_is_taken_away_without_a_reason() {
    let said = over_all("whole", &[&as_it_is]);
    assert_eq!((said.code, said.lowered(0)), (0, vec![]), "{}{}", said.out, said.err);
    assert!(CELLS.iter().all(|(cell, ..)| said.wide(cell) == "没测到"), "{}", said.out);
    assert_eq!(said.all["next"], "no further run, every cell is concluded");
    assert_eq!(said.all["found_but_taken_away"], json!([]));
}

#[test]
fn waiting_letters_that_read_another_way_open_every_cell_of_the_host() {
    for host in HOSTS {
        let other = match host {
            "lab" | "terminal" => "chromium",
            "notepad" => "vscode",
            _ => "notepad",
        };
        let said = over_all(
            &format!("way-{host}"),
            &[&|files: &mut Files| {
                files.calibration(host)["unsubmitted"]["trials"][2] = waiting(other)["trials"][0].clone();
            }],
        );
        let of_host = CELLS.iter().filter(|(_, of, _)| *of == host).map(|(cell, ..)| cell.to_string());
        assert_eq!((said.code, said.lowered(0)), (1, of_host.collect()), "{}{}", said.out, said.err);
        assert_eq!(said.out.contains("回车那一关这次没验到"), matches!(host, "notepad" | "vscode"));
        assert_eq!(said.all["next"], "run 2");
    }
}

#[test]
fn a_browser_that_did_not_answer_has_not_said_that_it_composes() {
    let said = over_all(
        "silent-page",
        &[&|files: &mut Files| {
            let trial = &mut files.calibration("chromium")["unsubmitted"]["trials"][0];
            trial["commit_evidence"] = json!("the application did not answer");
        }],
    );
    assert_eq!((said.code, said.lowered(0)), (1, vec!["A-chromium".to_string()]), "{}{}", said.out, said.err);
}

#[test]
fn text_that_is_late_with_any_pair_takes_away_what_no_text_shows() {
    let first_preset = |name: &str, edit: &dyn Fn(&mut Value)| {
        let with_russian = |files: &mut Files| {
            let mut russian = to_russian("lab");
            edit(&mut russian["preset"]["trials"][0]);
            files.selftest["calibrations"].as_array_mut().unwrap().push(russian);
        };
        over_all(name, &[&with_russian])
    };
    let late = |ms: i64| {
        move |trial: &mut Value| {
            trial["reads"] = json!([read_at(ms, "пр "), read_at(ms + 200, "пр "), read_at(ms + 500, "пр ")]);
        }
    };
    let of_lab = vec!["A-lab".to_string(), "C-lab-fresh".to_string()];
    assert_eq!(first_preset("half", &late(1500)).lowered(0), Vec::<String>::new());
    let said = first_preset("late", &late(1501));
    assert_eq!((said.code, said.lowered(0)), (1, of_lab.clone()), "{}", said.out);
    let never = first_preset("never", &|trial| (trial["reads"], trial["typing"]) = (reads(""), json!("没出字")));
    assert_eq!(never.lowered(0), of_lab, "{}", never.out);
    // It broke off at the baseline, and the keys were not sent.
    let unsent = first_preset("unsent", &|trial| {
        (trial["baseline_text"], trial["typing"], trial["wide"]) = (json!("\nabc?"), json!("无效"), json!(false));
        for field in ["submit_time", "reads", "stable", "injected_events", "scancodes"] {
            trial[field] = Value::Null;
        }
    });
    assert_eq!(unsent.lowered(0), Vec::<String>::new(), "{}{}", unsent.out, unsent.err);
}

#[test]
fn a_new_field_right_after_text_that_did_not_come_out() {
    let undecided = || Some((with(raw_json("你好"), "committed", json!(false)), "判不了"));
    let invalid = || Some((with(raw_json("你好"), "injected_events", json!(11)), "无效"));
    for (name, before) in [("empty", no_text()), ("undecided", undecided()), ("invalid", invalid()), ("ended", None)] {
        let said = over_all(
            &format!("after-{name}"),
            &[&|files: &mut Files| {
                // Something was typed elsewhere in between. The window of the tool is still the same.
                files.attempts.swap(30, 60);
                files.attempts[29].end = before.clone();
            }],
        );
        assert_eq!(
            (said.code, said.lowered(0)),
            (1, vec!["C-lab-fresh".to_string()]),
            "{name}: {}{}",
            said.out,
            said.err
        );
        assert_eq!(said.all["runs"][0]["after_nothing"][0]["attempt"], "a31");
    }
    let torn = over_all("after-torn", &[&|files: &mut Files| files.torn = Some(40)]);
    assert_eq!((torn.code, torn.lowered(0)), (1, vec!["C-lab-fresh".to_string()]), "{}{}", torn.out, torn.err);
}

#[test]
fn text_that_did_not_come_out_elsewhere_or_later_changes_nothing() {
    let said = over_all(
        "elsewhere",
        &[&|files: &mut Files| {
            files.attempts[0].end = no_text();
            files.come_out("A-terminal", &[no_text()]);
        }],
    );
    assert_eq!(said.lowered(0), Vec::<String>::new(), "{}{}", said.out, said.err);
}

#[test]
fn a_finding_that_was_taken_away_is_listed_and_no_other_run_makes_up_for_it() {
    let found = |files: &mut Files| {
        files.attempts[29].end = no_text();
        files.come_out("C-lab-fresh", &[failed("lab"), failed("lab"), good("lab")]);
    };
    let said = over_all("found", &[&found, &as_it_is]);
    assert_eq!(
        (said.code, said.wide("C-lab-fresh").as_str()),
        (1, "测不了，第 1 次运行里工具说过测到了，核数时降掉了")
    );
    let row = &said.all["found_but_taken_away"][0];
    assert_eq!(
        [&row["run"], &row["cell"], &row["scope"], &row["why"]],
        ["101", "C-lab-fresh", "wide", "测不了，可能串了上一次的键"]
    );
    assert_eq!([&row["fail"], &row["n"]], [2, 30]);
    assert!(said.out.contains("run 1 (101), C-lab-fresh, wide: 2 of 30; 测不了，可能串了上一次的键"), "{}", said.out);

    let seen_again =
        over_all("found-twice", &[&found, &|files: &mut Files| files.come_out("C-lab-fresh", &[failed("lab")])]);
    assert_eq!((seen_again.code, seen_again.wide("C-lab-fresh").as_str()), (0, "测到了"), "{}", seen_again.out);
    assert_eq!(seen_again.all["found_but_taken_away"][0]["number"], "1");
}

#[test]
fn what_the_tool_left_open_keeps_its_reason() {
    let said = over_all(
        "open",
        &[&|files: &mut Files| {
            files.attempts[29].end = no_text();
            files.attempts.retain(|attempt| attempt.cell != "C-lab-fresh");
            files.attempts.push(Attempt { cell: "C-lab-fresh", host: "lab", state: "没打过", end: good("lab") });
        }],
    );
    let row = &said.all["runs"][0]["cells"][1];
    assert_eq!((&row["wide"]["conclusion"], said.lowered(0)), (&json!("测不了，n_below_30"), vec![]), "{}", said.out);
}

#[test]
fn a_cell_is_found_once_and_filled_in_by_a_later_run() {
    let said = over_all(
        "filled",
        &[&|files: &mut Files| {
            files.leave_out("vscode");
            files.come_out("A-lab", &[failed("lab")]);
        }],
    );
    assert_eq!((said.code, said.wide("A-lab").as_str(), said.wide("A-vscode").as_str()), (1, "测到了", "测不了"));
    assert_eq!(said.all["next"], "run 2");
    let said = over_all(
        "filled",
        &[
            &|files: &mut Files| {
                files.leave_out("vscode");
                files.come_out("A-lab", &[failed("lab")]);
            },
            &as_it_is,
        ],
    );
    assert_eq!((said.code, said.wide("A-lab").as_str(), said.wide("A-vscode").as_str()), (0, "测到了", "没测到"));
}

#[test]
fn a_finding_does_not_hide_that_attempts_are_missing() {
    let said = over_all(
        "short",
        &[&|files: &mut Files| {
            files.attempts.retain(|attempt| attempt.cell != "A-terminal");
            files.attempts.push(Attempt {
                cell: "A-terminal",
                host: "terminal",
                state: "刚打过拉丁字母",
                end: failed("terminal"),
            });
        }],
    );
    assert_eq!((said.code, said.wide("A-terminal").as_str()), (1, "测到了"));
    assert!(said.out.contains("NOT COMPLETE, 29 attempts are missing"), "{}", said.out);
    assert!(said.out.ends_with("lacking: A-terminal: attempts\n"), "{}", said.out);
}

#[test]
fn a_failed_focus_test_takes_away_every_run() {
    let astray = |files: &mut Files| {
        files.selftest["sentinels"][3]["after"] = json!("do not touchn");
        files.attempts.clear();
    };
    // It broke off for good, and nobody wrote down what had come out.
    let killed = |files: &mut Files| {
        files.leave_out("terminal");
        files.tested.pop();
    };
    for (name, edit) in [("astray", &astray as &dyn Fn(&mut Files)), ("killed", &killed)] {
        let first = |files: &mut Files| {
            files.leave_out("vscode");
            files.come_out("A-lab", &[failed("lab")]);
        };
        let said = over_all(name, &[&first, edit]);
        assert!(
            CELLS.iter().all(|(cell, ..)| said.wide(cell).starts_with("测不了，焦点自检没过")),
            "{name}: {}",
            said.out
        );
        assert_eq!((said.code, &said.all["next"]), (1, &json!("no further run, a focus test did not pass")));
        assert_eq!(said.all["found_but_taken_away"][0]["cell"], "A-lab");
    }
}

#[test]
fn no_run_can_be_left_out_or_stand_in_for_another() {
    let all = runs("chain", &[&without_vscode, &without_vscode, &as_it_is]);
    let [one, two, three] = all.as_slice() else { panic!() };
    let whole = conclude(false, &[one, two, three]);
    assert_eq!(whole.code, 0, "{}{}", whole.out, whole.err);
    conclude(false, &[one, three]).refuses("there is no archive of run 102");
    conclude(false, &[two]).refuses("there is no archive of run 101");
    conclude(false, &[two, one, three]).refuses("in the order");
    conclude(false, &[one, one]).refuses("in the order");

    // A re-run is refused under the number of the run that it repeats.
    let rerun = Folder::new("conclude-chain-rerun");
    let mut files = Files::new(2);
    (files.about["attempt"], files.about["refused"], files.begun) = (json!("2"), json!(["a re-run"]), false);
    files.write(&rerun);
    conclude(false, &[one, &rerun, three]).refuses("there is no archive of run 102");
    assert_eq!(conclude(false, &[one, two, &rerun, three]).code, 0);
    over_all("rerun", &[&|files: &mut Files| files.about["attempt"] = json!("2")]).refuses("is a re-run");
}

#[test]
fn the_order_is_the_one_in_which_the_runs_were_started() {
    let swapped = runs(
        "swapped",
        &[
            &|files: &mut Files| {
                files.leave_out("vscode");
                files.about["earlier"] = json!([{"run": "102", "title": format!("MEASUREMENT 2 {COMMIT}")}]);
            },
            &|files: &mut Files| files.about["earlier"] = json!([]),
        ],
    );
    conclude(false, &swapped.iter().collect::<Vec<_>>()).refuses("in the order");
}

#[test]
fn there_is_no_run_after_the_last_one() {
    let found = |files: &mut Files| files.come_out("A-lab", &[failed("lab")]);
    over_all("more", &[&as_it_is, &found]).refuses("although every cell was concluded before it");
    let four: [&dyn Fn(&mut Files); 4] = [&without_vscode; 4];
    over_all("four", &four).refuses("number 1, 2 and 3");
    let said = over_all("three", &four[..3]);
    assert_eq!((said.code, &said.all["next"]), (1, &json!("no further run, there were 3")));
}

#[test]
fn a_run_of_another_commit_or_protocol_or_a_rehearsal_is_not_taken() {
    let change = |name: &str, key: &str, value: &str| {
        over_all(name, &[&without_vscode, &|files: &mut Files| files.about[key] = json!(value)])
    };
    change("commit", "commit", "fedcba").refuses("not of the registered commit");
    change("protocol", "protocol", "6").refuses("it is of protocol 6, not 7");
    change("rehearsal", "what", "rehearsal of the measurement").refuses("counts for nothing");
}

#[test]
fn what_did_not_begin_takes_no_number_and_concludes_nothing() {
    let refused = |files: &mut Files| {
        (files.begun, files.about["refused"]) = (false, json!(["the measurement before it has not ended"]));
    };
    for one in [false, true] {
        let said = conclude(one, &runs("refused", &[&refused]).iter().collect::<Vec<_>>());
        assert_eq!(said.code, 1, "{}", said.out);
        assert!(said.out.ends_with("lacking: no run has begun\n"), "{}", said.out);
    }
    let folders = runs("refused-first", &[&refused, &|files: &mut Files| files.about["number"] = json!("1")]);
    let said = conclude(false, &folders.iter().collect::<Vec<_>>());
    // The refused one was started before it and is no run that began, so the next one is still the first.
    assert_eq!(said.code, 0, "{}{}", said.out, said.err);

    fs::write(folders[0].0.join("attempts/b1.jsonl"), "").unwrap();
    conclude(false, &folders.iter().collect::<Vec<_>>()).refuses("does not say that it began");
}

#[test]
fn the_report_has_to_follow_from_the_raw_files() {
    let fresh = |name: &str| runs(name, &[&as_it_is]).remove(0);
    let folder = fresh("half-a-file");
    let lines = folder.read("attempts/b1.jsonl");
    folder.write("attempts/b1.jsonl", lines.lines().take(100).collect::<Vec<_>>().join("\n") + "\n");
    conclude(false, &[&folder]).refuses("its raw files do not give the report");

    let folder = fresh("no-self-test");
    fs::remove_file(folder.0.join("selftest-aa11bb22.json")).unwrap();
    conclude(false, &[&folder]).refuses("focus test of this exe");
    fs::remove_file(folder.0.join("attempts/b1.jsonl")).unwrap();
    conclude(false, &[&folder]).refuses("its raw files do not give the report");

    let folder = fresh("no-report");
    fs::remove_file(folder.0.join("summary.json")).unwrap();
    conclude(false, &[&folder]).refuses("summary.json");

    let folder = fresh("another-exe");
    folder.write("begun.json", json!({"exe": "ff"}).to_string());
    conclude(false, &[&folder]).refuses("another machine or exe");
}

#[test]
fn a_rehearsal_is_looked_at_by_itself() {
    let folders = runs(
        "alone",
        &[&as_it_is, &|files: &mut Files| {
            files.about["what"] = json!("rehearsal of the measurement");
            files.leave_out("vscode");
        }],
    );
    let said = conclude(true, &[&folders[1]]);
    assert_eq!((said.code, &said.all["cells"], &said.all["next"]), (1, &json!([]), &json!("one run by itself")));
    assert!(said.out.contains("lacking: A-vscode: 测不了, A-vscode: attempts"), "{}", said.out);
}
