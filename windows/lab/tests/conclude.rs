//! What conclude makes of the archive of a run. Every archive here is one that lab report accepts.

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

type Edit<'a> = &'a dyn Fn(&mut Files);

/// The files of one run, before they are written.
struct Files {
    about: Value,
    begun: bool,
    /// The self tests that came to an end, with the exit code that was written down.
    tested: Vec<(&'static str, Value)>,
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
    fn new() -> Files {
        let of_cell = |(cell, host, state)| vec![Attempt { cell, host, state, end: good(host) }; 30];
        let sentinels = HOSTS.iter().flat_map(|host| [sentinel(host, "other-window"), sentinel(host, "same-app")]);
        Files {
            about: json!({
                "what": "measurement", "registered": COMMIT, "commit": COMMIT, "protocol": "7", "run": "101",
                "attempt": "1", "machine": MACHINE, "earlier": []
            }),
            begun: true,
            tested: HOSTS.map(|host| (host, json!(0))).to_vec(),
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
        self.ended(host, json!(1));
    }

    fn ended(&mut self, host: &str, code: Value) {
        self.tested.iter_mut().filter(|(name, _)| *name == host).for_each(|(_, exit)| *exit = code.clone());
    }

    fn write(&self, folder: &Folder) {
        folder.write("PROTOCOL.md", protocol_text());
        folder.write("run.json", self.about.to_string());
        if !self.begun {
            return;
        }
        folder.write("begun.json", json!({"begun": PASSED_AT, "exe": EXE.to_uppercase()}).to_string());
        let command =
            |(host, exit): &(&str, Value)| json!({"did": format!("selftest {host}"), "exit": exit}).to_string();
        let commands = self.tested.iter().map(command);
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
                let state_read = if raw["pre"]["mode"] == "读不到" { "读不全" } else { "是目标" };
                lines.push(end_row(&id, cell, raw.clone(), (typing, "成功", state_read)).to_string());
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
    fn cell(&self, name: &str) -> &Value {
        self.all["cells"].as_array().unwrap().iter().find(|row| row["cell"] == name).unwrap()
    }

    fn wide(&self, cell: &str) -> &str {
        self.cell(cell)["wide"]["conclusion"].as_str().unwrap()
    }

    /// Cells whose conclusion is not the one of the tool.
    fn lowered(&self) -> Vec<&str> {
        let rows = self.all["cells"].as_array().unwrap().iter();
        let lowered = rows.filter(|row| row["wide"]["conclusion"] != row["wide"]["by_the_tool"]);
        lowered.map(|row| row["cell"].as_str().unwrap()).collect()
    }

    fn refuses(&self, why: &str) {
        assert_eq!(self.code, 2, "{}{}", self.out, self.err);
        assert!(self.err.contains(why), "{}", self.err);
        // What an earlier call wrote is gone.
        assert_eq!(self.all, Value::Null);
    }
}

fn conclude(folders: &[&Folder]) -> Said {
    let out = folders[0].path("conclusions.json");
    fs::write(&out, "{\"cells\": \"of an earlier call\"}").unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_conclude"));
    command.args(["--out", &out, &folders[0].path("PROTOCOL.md")]);
    let Output { status, stdout, stderr } = command.args(folders.iter().map(|folder| &folder.0)).output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    let all = fs::read_to_string(&out).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    Said { code: status.code().unwrap(), out: text(stdout), err: text(stderr), all }
}

fn run(name: &str, edit: Edit) -> Folder {
    let folder = Folder::new(&format!("conclude-{name}"));
    let mut files = Files::new();
    edit(&mut files);
    files.write(&folder);
    folder
}

fn over(name: &str, edit: Edit) -> Said {
    conclude(&[&run(name, edit)])
}

fn as_it_is(_: &mut Files) {}

fn without_vscode(files: &mut Files) {
    files.leave_out("vscode");
}

#[test]
fn nothing_is_taken_away_without_a_reason() {
    let said = over("whole", &as_it_is);
    assert_eq!((said.code, said.lowered()), (0, vec![]), "{}{}", said.out, said.err);
    assert!(CELLS.iter().all(|(cell, ..)| said.wide(cell) == "没测到，30 次"), "{}", said.out);
    assert_eq!((&said.all["counts"], &said.all["found_but_taken_away"]), (&json!(true), &json!([])));
    assert!(said.out.contains("one machine in the cloud, one run\n"), "{}", said.out);
    assert!(said.out.ends_with("it was taken away: none\nlacking: nothing\n"), "{}", said.out);
}

#[test]
fn waiting_letters_that_read_another_way_open_every_cell_of_the_host() {
    for host in HOSTS {
        let other = match host {
            "lab" | "terminal" => "chromium",
            "notepad" => "vscode",
            _ => "notepad",
        };
        let said = over(&format!("way-{host}"), &|files| {
            files.calibration(host)["unsubmitted"]["trials"][2] = waiting(other)["trials"][0].clone();
        });
        let of_host = CELLS.iter().filter(|(_, of, _)| *of == host).map(|(cell, ..)| *cell);
        assert_eq!((said.code, said.lowered()), (1, of_host.collect()), "{}{}", said.out, said.err);
        assert_eq!(said.out.contains("回车那一关这次没验到"), matches!(host, "notepad" | "vscode"));
    }
}

#[test]
fn a_browser_that_did_not_answer_has_not_said_that_it_composes() {
    let said = over("silent-page", &|files| {
        let trial = &mut files.calibration("chromium")["unsubmitted"]["trials"][0];
        trial["commit_evidence"] = json!("the application did not answer");
    });
    assert_eq!((said.code, said.lowered()), (1, vec!["A-chromium"]), "{}{}", said.out, said.err);
}

#[test]
fn text_that_is_late_with_any_pair_takes_away_what_no_text_shows() {
    let first_preset = |name: &str, edit: &dyn Fn(&mut Value)| {
        over(name, &|files| {
            let mut russian = to_russian("lab");
            edit(&mut russian["preset"]["trials"][0]);
            files.selftest["calibrations"].as_array_mut().unwrap().push(russian);
        })
    };
    let late = |ms: i64| {
        move |trial: &mut Value| {
            trial["reads"] = json!([read_at(ms, "пр "), read_at(ms + 200, "пр "), read_at(ms + 500, "пр ")]);
        }
    };
    let (none, of_lab) = (Vec::<&str>::new(), vec!["A-lab", "C-lab-fresh"]);
    assert_eq!(first_preset("half", &late(1500)).lowered(), none);
    let said = first_preset("late", &late(1501));
    assert_eq!((said.code, said.lowered()), (1, of_lab.clone()), "{}", said.out);
    // Its first letter came in time, and the rest did not.
    let in_part = first_preset("in-part", &|trial| {
        late(1501)(trial);
        trial["reads"].as_array_mut().unwrap().insert(0, read_at(100, "п"));
    });
    assert_eq!(in_part.lowered(), of_lab, "{}", in_part.out);
    // It was there early, and then it was not: a read failed, or the field was empty.
    for between in [failed_read_at(1400), read_at(1400, "")] {
        let broken = first_preset("broken", &|trial| {
            late(1501)(trial);
            let reads = trial["reads"].as_array_mut().unwrap();
            reads.splice(0..0, [read_at(100, "пр "), between.clone()]);
        });
        assert_eq!(broken.lowered(), of_lab, "{}{}", broken.out, broken.err);
    }
    let never = first_preset("never", &|trial| (trial["reads"], trial["typing"]) = (reads(""), json!("没出字")));
    assert_eq!(never.lowered(), of_lab, "{}", never.out);
    // It broke off at the baseline, and the keys were not sent.
    let unsent = first_preset("unsent", &|trial| {
        (trial["baseline_text"], trial["typing"], trial["wide"]) = (json!("\nabc?"), json!("无效"), json!(false));
        for field in ["submit_time", "reads", "stable", "injected_events", "scancodes"] {
            trial[field] = Value::Null;
        }
    });
    assert_eq!(unsent.lowered(), none, "{}{}", unsent.out, unsent.err);
}

#[test]
fn a_new_field_right_after_text_that_did_not_come_out() {
    let undecided = || Some((with(raw_json("你好"), "committed", json!(false)), "判不了"));
    let invalid = || Some((with(raw_json("你好"), "injected_events", json!(11)), "无效"));
    for (name, before) in [("empty", no_text()), ("undecided", undecided()), ("invalid", invalid()), ("ended", None)] {
        let said = over(&format!("after-{name}"), &|files| {
            // Something was typed elsewhere in between. The window of the tool is still the same.
            files.attempts.swap(30, 60);
            files.attempts[29].end = before.clone();
        });
        assert_eq!((said.code, said.lowered()), (1, vec!["C-lab-fresh"]), "{name}: {}{}", said.out, said.err);
        assert_eq!(said.all["after_nothing"][0]["attempt"], "a31");
    }
    let torn = over("after-torn", &|files| files.torn = Some(40));
    assert_eq!((torn.code, torn.lowered()), (1, vec!["C-lab-fresh"]), "{}{}", torn.out, torn.err);
}

#[test]
fn text_that_did_not_come_out_elsewhere_or_later_changes_nothing() {
    let said = over("elsewhere", &|files| {
        files.attempts[0].end = no_text();
        files.come_out("A-terminal", &[no_text()]);
    });
    assert_eq!(said.lowered(), Vec::<&str>::new(), "{}{}", said.out, said.err);
}

#[test]
fn a_finding_that_was_taken_away_is_listed() {
    let said = over("found", &|files| {
        files.attempts[29].end = no_text();
        files.come_out("C-lab-fresh", &[failed("lab"), failed("lab"), good("lab")]);
    });
    assert_eq!((said.code, said.wide("C-lab-fresh")), (1, "测不了，可能串了上一次的键"));
    let row = |scope: &str| json!({"cell": "C-lab-fresh", "scope": scope, "fail": 2, "n": 30, "why": "测不了，可能串了上一次的键"});
    assert_eq!(said.all["found_but_taken_away"], json!([row("wide"), row("strict")]), "{}", said.out);
    assert!(said.out.contains("C-lab-fresh, wide: 2 of 30; 测不了，可能串了上一次的键"), "{}", said.out);
}

#[test]
fn what_the_tool_left_open_keeps_its_reason() {
    let said = over("open", &|files| {
        files.attempts[29].end = no_text();
        files.attempts.retain(|attempt| attempt.cell != "C-lab-fresh");
        files.attempts.push(Attempt { cell: "C-lab-fresh", host: "lab", state: "没打过", end: good("lab") });
    });
    assert_eq!((said.wide("C-lab-fresh"), said.lowered()), ("测不了，n_below_30", vec![]), "{}", said.out);
    assert_eq!(said.all["found_but_taken_away"], json!([]));
}

#[test]
fn a_host_that_was_not_measured_takes_nothing_from_the_others() {
    let said = over("short", &|files| {
        without_vscode(files);
        files.come_out("A-lab", &[failed("lab")]);
    });
    assert_eq!((said.code, said.wide("A-lab"), said.wide("A-terminal")), (1, "测到了", "没测到，30 次"));
    assert!(said.wide("A-vscode").starts_with("测不了"), "{}", said.out);
    assert!(said.out.ends_with("lacking: A-vscode: 测不了, A-vscode: attempts\n"), "{}", said.out);
}

#[test]
fn a_finding_does_not_hide_that_attempts_are_missing() {
    let said = over("missing", &|files| {
        files.attempts.retain(|attempt| attempt.cell != "A-terminal");
        let end = failed("terminal");
        files.attempts.push(Attempt { cell: "A-terminal", host: "terminal", state: "刚打过拉丁字母", end });
    });
    assert_eq!((said.code, said.wide("A-terminal")), (1, "测到了"));
    assert!(said.out.contains("NOT COMPLETE, 29 attempts are missing"), "{}", said.out);
    assert!(said.out.ends_with("lacking: A-terminal: attempts\n"), "{}", said.out);
}

/// The tool gives up on a cell once a quarter more than its attempts gave nothing.
fn used_up(files: &mut Files) {
    let more = Attempt { cell: "A-terminal", host: "terminal", state: "刚打过拉丁字母", end: no_text() };
    files.attempts.extend(vec![more; 8]);
    files.come_out("A-terminal", &vec![no_text(); 9]);
    files.come_out("A-terminal", &[failed("terminal")]);
}

#[test]
fn a_cell_that_used_up_its_attempts_lacks_them_all_the_same() {
    let said = over("used-up", &used_up);
    assert_eq!((said.code, said.wide("A-terminal")), (1, "测到了"), "{}{}", said.out, said.err);
    assert!(said.out.ends_with("lacking: A-terminal: attempts\n"), "{}", said.out);
}

#[test]
fn a_failure_whose_state_is_not_known_leaves_strict_open() {
    let said = over("unread", &|files| {
        let (mut raw, typing) = failed("lab").unwrap();
        raw["pre"]["mode"] = json!("读不到");
        files.come_out("A-lab", &[Some((raw, typing))]);
    });
    let cell = said.cell("A-lab");
    assert_eq!(cell["wide"]["conclusion"], "测到了", "{}{}", said.out, said.err);
    assert_eq!(cell["strict"]["conclusion"], "测不了，读不全", "{}", said.out);
}

/// The second focus test did not notice. The tool writes that down, and does nothing more in any host.
fn astray(files: &mut Files) {
    files.selftest["sentinels"][1]["after"] = json!("do not touchn");
    HOSTS.iter().for_each(|host| files.ended(host, json!(1)));
    files.attempts.clear();
}

#[test]
fn a_failed_focus_test_takes_away_every_cell() {
    // Nobody knows what came out when nothing was written down after it, when it was ended by force, when it did not
    // even start, or when it says that all is well and its focus tests are not there.
    let ended = |code: Value| {
        move |files: &mut Files| {
            files.leave_out("terminal");
            files.ended("terminal", code.clone());
        }
    };
    let killed = |files: &mut Files| {
        files.leave_out("terminal");
        files.tested.pop();
    };
    let (forced, crashed, no_code, nothing_kept) =
        (ended(json!(-1073741510)), ended(json!(101)), ended(json!(null)), ended(json!(0)));
    let edits: [(&str, Edit); 6] = [
        ("astray", &astray),
        ("killed", &killed),
        ("forced", &forced),
        ("crashed", &crashed),
        ("no-code", &no_code),
        ("nothing-kept", &nothing_kept),
    ];
    for (name, edit) in edits {
        let said = over(name, &|files| {
            files.come_out("A-lab", &[failed("lab")]);
            edit(files);
        });
        let taken = |(cell, ..): &(&str, &str, &str)| said.wide(cell).starts_with("测不了");
        assert!(CELLS.iter().all(taken), "{name}: {}", said.out);
        assert_eq!(said.code, 1, "{name}: {}", said.err);
        assert!(!said.out.contains("against the focus tests: none"), "{name}: {}", said.out);
        // Nothing is typed after a focus test that failed, and then there is nothing to take away.
        if name != "astray" {
            assert!(said.wide("A-lab").starts_with("测不了，焦点自检没过"), "{name}: {}", said.out);
            assert_eq!(said.all["found_but_taken_away"][0]["cell"], "A-lab");
        }
    }
}

/// Nothing was typed then, so the report looks the same without the file.
#[test]
fn a_run_without_a_file_of_its_self_tests_says_so() {
    let folder = run("no-file", &|files| HOSTS.iter().for_each(|host| files.leave_out(host)));
    fs::remove_file(folder.0.join("selftest-aa11bb22.json")).unwrap();
    let said = conclude(&[&folder]);
    assert_eq!(said.code, 1, "{}{}", said.out, said.err);
    assert!(said.out.contains("against the focus tests: no self test was kept\n"), "{}", said.out);
}

#[test]
fn a_test_that_broke_off_by_itself_is_no_failure() {
    for code in [1, 3, 4, 5] {
        let said = over("broke-off", &|files| {
            files.leave_out("vscode");
            files.ended("vscode", json!(code));
        });
        assert_eq!((said.code, said.wide("A-lab")), (1, "没测到，30 次"), "{}", said.out);
    }
}

/// The tool replaces that file in one step. A step that broke off leaves the new one beside the old one.
#[test]
fn a_finding_that_did_not_get_into_the_file_counts_as_failed() {
    let folder = run("not-stored", &|files| files.leave_out("terminal"));
    folder.write("selftest-aa11bb22.next", "{\"machine\":");
    let said = conclude(&[&folder]);
    assert_eq!(said.code, 1, "{}{}", said.out, said.err);
    assert!(CELLS.iter().all(|(cell, ..)| said.wide(cell).starts_with("测不了")), "{}", said.out);
    assert!(said.out.contains("against the focus tests: selftest-aa11bb22.next was not stored\n"), "{}", said.out);
}

/// Whatever file of the archive is lost, or is not whole, no cell gets a conclusion by it.
#[test]
fn what_is_lost_from_an_archive_never_says_more() {
    let nothing_typed = |files: &mut Files| files.attempts.clear();
    let edits: [(&str, Edit); 5] = [
        ("whole", &as_it_is),
        ("short", &without_vscode),
        ("used-up", &used_up),
        ("astray", &astray),
        ("nothing", &nothing_typed),
    ];
    let files =
        ["run.json", "begun.json", "commands.jsonl", "selftest-aa11bb22.json", "attempts/b1.jsonl", "summary.json"];
    for (name, edit) in edits {
        let folder = run(&format!("lost-{name}"), edit);
        let before = conclude(&[&folder]);
        assert_ne!(before.code, 2, "{name}: {}", before.err);
        for file in files {
            let whole = folder.read(file);
            let lines = whole.lines().collect::<Vec<_>>();
            let all_but_one = lines[..lines.len().saturating_sub(1)].join("\n") + "\n";
            let half = whole.chars().take(whole.chars().count() / 2).collect::<String>();
            let left = [None, Some(String::new()), Some(half), Some(all_but_one), Some("[]\n".into())];
            for left in left.into_iter().filter(|left| left.as_ref() != Some(&whole)) {
                let what = format!("{name}, {file} is {:?}", left.as_ref().map(|left| left.len()));
                match &left {
                    None => fs::remove_file(folder.0.join(file)).unwrap(),
                    Some(left) => folder.write(file, left),
                }
                let after = conclude(&[&folder]);
                if after.code != 2 {
                    assert_eq!(after.code, 1, "{what}: {}", after.out);
                    let more = |(cell, ..): &&(&str, &str, &str)| {
                        after.wide(cell) != before.wide(cell) && !after.wide(cell).starts_with("测不了")
                    };
                    assert_eq!(CELLS.iter().find(more), None, "{what}: {}", after.out);
                }
            }
            folder.write(file, &whole);
        }
    }
}

#[test]
fn only_the_first_run_that_began_is_taken_and_only_once() {
    let [one, two] = ["one", "two"].map(|name| run(name, &as_it_is));
    conclude(&[&one, &two]).refuses("conclude [--out FILE] PROTOCOL ARCHIVE");
    let changed = |name: &str, key: &str, value: Value| over(name, &|files| files.about[key] = value.clone());
    changed("rerun", "attempt", json!("2")).refuses("run 101 is a re-run");
    changed("commit", "commit", json!("fedcba")).refuses("not of the registered commit");
    changed("protocol", "protocol", json!("6")).refuses("it is of protocol 6, not 7");
    over("not-begun", &|files| files.begun = false).refuses("does not say that it began");

    let before = |began: bool, commit: &str| json!([{"run": "90", "title": format!("MEASUREMENT of the registered commit {commit}"), "began": began}]);
    changed("second", "earlier", before(true, COMMIT)).refuses("run 90 of this commit began before it");
    // The build of that one failed, so that nothing was typed.
    let said = changed("first-to-begin", "earlier", before(false, COMMIT));
    assert_eq!(said.code, 0, "{}{}", said.out, said.err);
    let listed = "before it, run 90: MEASUREMENT of the registered commit 0123456789abcdef; did not begin\n";
    assert!(said.out.contains(listed), "{}", said.out);
    // That one was made under an earlier version. It is listed, and the report on the measurement says what it found.
    let said = changed("of-another", "earlier", before(true, "fedcba"));
    assert_eq!(said.code, 0, "{}{}", said.out, said.err);
    assert!(said.out.contains("the registered commit fedcba; began\n"), "{}", said.out);
}

#[test]
fn a_run_before_it_that_may_have_begun_keeps_this_one_from_counting() {
    let title = format!("MEASUREMENT of the registered commit {COMMIT}");
    let earlier = json!([{"run": "90", "title": title, "began": null}]);
    let said = over("perhaps", &|files| files.about["earlier"] = earlier.clone());
    said.refuses("nobody knows whether run 90 of this commit began");
    let said = over("perhaps-another", &|files| {
        files.about["earlier"] = earlier.clone();
        files.about["earlier"][0]["title"] = json!("MEASUREMENT of the registered commit fedcba");
    });
    assert_eq!(said.code, 0, "{}{}", said.out, said.err);
    assert!(said.out.contains("the registered commit fedcba; nobody knows whether it began\n"), "{}", said.out);
}

#[test]
fn a_file_of_the_archive_is_never_taken_for_the_output() {
    let folder = run("wrong-output", &as_it_is);
    for name in ["summary.json", "commands.jsonl", "PROTOCOL.md", "new.json"] {
        let before = fs::read_to_string(folder.path(name)).ok();
        let mut command = Command::new(env!("CARGO_BIN_EXE_conclude"));
        let done = command.args(["--out", &folder.path(name), &folder.path("PROTOCOL.md"), &folder.path("")]).output();
        assert_eq!(done.unwrap().status.code(), Some(2), "{name}");
        assert!(fs::read_to_string(folder.path(name)).ok() == before, "{name}");
    }
}

#[test]
fn the_report_has_to_follow_from_the_raw_files() {
    let folder = run("half-a-file", &as_it_is);
    let lines = folder.read("attempts/b1.jsonl");
    folder.write("attempts/b1.jsonl", lines.lines().take(100).collect::<Vec<_>>().join("\n") + "\n");
    conclude(&[&folder]).refuses("its raw files do not give the report");

    let folder = run("no-self-test", &as_it_is);
    fs::remove_file(folder.0.join("selftest-aa11bb22.json")).unwrap();
    conclude(&[&folder]).refuses("focus test of this exe");
    fs::remove_file(folder.0.join("attempts/b1.jsonl")).unwrap();
    conclude(&[&folder]).refuses("its raw files do not give the report");

    let folder = run("no-report", &as_it_is);
    fs::remove_file(folder.0.join("summary.json")).unwrap();
    conclude(&[&folder]).refuses("summary.json");

    let folder = run("another-exe", &as_it_is);
    folder.write("begun.json", json!({"exe": "ff"}).to_string());
    conclude(&[&folder]).refuses("another machine or exe");
}

#[test]
fn a_rehearsal_says_that_it_counts_for_nothing() {
    let said = over("rehearsal", &|files| {
        (files.about["what"], files.about["registered"]) = (json!("rehearsal of the measurement"), json!(""));
        files.about["earlier"] = json!([{"run": "90", "title": "MEASUREMENT of another", "began": true}]);
    });
    assert_eq!((said.code, &said.all["counts"]), (0, &json!(false)), "{}{}", said.out, said.err);
    assert!(said.out.contains("NOT A MEASUREMENT, it counts for nothing\n"), "{}", said.out);
}
