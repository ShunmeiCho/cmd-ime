mod common;

use common::mock::Event;
use common::mock::Mock;
use common::{calibrated, protocol};
use lab::batch::{self, Bench, Blocked, Calibrations, Choice, EXTRA, Ended, Identity, Job, Journal, MAIN, run};
use lab::clock::Stamp;
use lab::engine::Halt;
use lab::ingest::{Intake, NoReboot};
use lab::protocol::Protocol;
use lab::report::{BootCount, Summary, build};
use serde_json::Value;

impl Bench for Mock {
    fn enter(&mut self, host: &str, pair: Option<(&str, &str)>) -> Result<(), Blocked> {
        assert!(pair.is_some(), "the pair is named");
        self.entered += 1;
        if !self.deaf_in.is_empty() {
            self.deaf_to = self.deaf_in.contains(&self.entered).then(|| "latin".into());
        }
        match self.shut.get(host) {
            Some(blocked) if self.entered > self.shut_after => Err(blocked.clone()),
            _ => Ok(()),
        }
    }
}

#[derive(Default)]
struct Lines {
    rows: Vec<Value>,
    notes: Vec<Value>,
}

impl Journal for Lines {
    fn write(&mut self, row: &Value) -> Result<(), String> {
        self.rows.push(row.clone());
        Ok(())
    }
    fn note(&mut self, note: &Value) -> Result<(), String> {
        self.notes.push(note.clone());
        Ok(())
    }
}

impl Lines {
    fn started(&self) -> Vec<&Value> {
        self.rows.iter().filter(|row| row["event"] == "开始").collect()
    }
    fn ended(&self) -> Vec<&Value> {
        self.rows.iter().filter(|row| row["event"] == "结束").collect()
    }
    fn started_in(&self, cell: &str) -> usize {
        self.started().iter().filter(|row| row["id"] == cell).count()
    }
    fn noted(&self, kind: &str) -> Vec<&Value> {
        self.notes.iter().filter(|note| note["kind"] == kind).collect()
    }
}

/// A cell of the first round that has nothing yet but what is missing.
fn job(cell: &str, missing: u32) -> Job {
    Job { cell: cell.into(), missing, room: missing + 8, bad_in_a_row: 0 }
}

/// A cell of the second round, where every decidable attempt counts.
fn expanded(cell: &str, missing: u32) -> Job {
    Job { room: missing, ..job(cell, missing) }
}

/// Self tests that passed for the cells in these hosts, except the one with the Russian layout.
fn calibrations(hosts: &[&str]) -> Calibrations {
    let protocol = protocol();
    let cells = protocol.cells.iter().map(|cell| &cell.dims);
    let passed = cells.filter(|cell| hosts.contains(&cell.host.as_str()) && cell.target != "ru");
    passed.map(|cell| (cell.id.clone(), ("c1".to_string(), calibrated()))).collect()
}

fn identity() -> Identity {
    Identity { batch: "b1".into(), machine: common::MACHINE.into(), boot: Stamp(1), lab: "aa11".into() }
}

const NEVER: Stamp = Stamp(i64::MAX);

fn go(desk: &mut Mock, jobs: &[Job], deadline: Stamp) -> (Ended, Lines) {
    let mut lines = Lines::default();
    let calibrations = calibrations(&["lab", "notepad"]);
    let ended = run(desk, &mut lines, &protocol(), &calibrations, jobs, &identity(), deadline);
    (ended, lines)
}

fn empty_summary() -> Summary {
    build(&protocol(), &Intake::default(), &[]).unwrap()
}

fn plan(protocol: &Protocol, summary: &Summary, choice: &Choice) -> Vec<Job> {
    batch::plan(protocol, summary, choice).jobs
}

fn choice() -> Choice {
    Choice { groups: vec![MAIN.into()], hosts: vec![], cells: vec![], expand: false, boot: Stamp(0) }
}

#[test]
fn a_batch_writes_a_start_and_an_end_line_for_every_attempt() {
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-lab", 12)], NEVER);
    assert_eq!(ended, Ended::Done);
    assert_eq!((lines.started().len(), lines.ended().len()), (12, 12));
    for pair in lines.rows.chunks(2) {
        assert_eq!(pair[0]["attempt"], pair[1]["attempt"]);
        assert_eq!(pair[0]["machine"], common::MACHINE, "its self test is looked for by that name");
        assert_eq!(
            (&pair[1]["typing"], &pair[1]["call"], &pair[1]["pre_state"]),
            (&"正确".into(), &"成功".into(), &"是目标".into())
        );
    }
    assert!(lines.notes.is_empty());
}

#[test]
fn cells_take_turns_in_blocks_and_the_order_flips() {
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let (_, lines) = go(&mut desk, &[job("A-lab", 20), job("C-lab", 20)], NEVER);
    let cells = lines.started().iter().map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>();
    let blocks = cells.chunks(10).map(|block| block[0]).collect::<Vec<_>>();
    assert_eq!(blocks, ["A-lab", "C-lab", "C-lab", "A-lab"]);
}

#[test]
fn a_lost_focus_ends_the_batch_with_an_invalid_attempt() {
    let mut desk = Mock { source: "latin".into(), lose_focus_at: Some(40), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-lab", 30)], NEVER);
    assert_eq!(ended, Ended::Focus("another Window".into()));
    assert_eq!(lines.rows.last().unwrap()["typing"], "无效");
}

#[test]
fn j03_nothing_is_typed_anywhere_once_an_application_did_not_get_the_focus() {
    for (blocked, ended) in [
        (Blocked::Focus("another window".into()), Ended::Focus("another window".into())),
        (Blocked::Human("the mouse moved".into()), Ended::Human("the mouse moved".into())),
    ] {
        // Before the first cell, and between two of them.
        for shut_after in [0, 1] {
            let shut = [("lab".to_string(), blocked.clone())].into();
            let mut desk = Mock { source: "latin".into(), shut, shut_after, ..Mock::default() };
            let (why, lines) = go(&mut desk, &[job("A-lab", 10), job("C-lab", 10), job("A-notepad", 10)], NEVER);
            assert_eq!((&why, desk.entered), (&ended, shut_after + 1), "nothing else was opened");
            assert_eq!(lines.started().len(), 10 * shut_after);
            assert!(lines.noted("skip").is_empty(), "the cell was not found wanting");
            let last = desk.log.iter().rposition(|event| matches!(event, Event::Press(_)));
            assert!(shut_after > 0 || last.is_none(), "{:?}", desk.log);
        }
    }
}

#[test]
fn j03_what_stopped_an_attempt_of_the_self_test_stops_the_self_test() {
    let why = || "why".to_string();
    assert_eq!(Blocked::from(Halt::Focus(Box::default(), why())), Blocked::Focus(why()));
    assert_eq!(Blocked::from(Halt::Human(why())), Blocked::Human(why()));
    assert_eq!(Blocked::from(why()), Blocked::Unavailable(why()));
}

#[test]
fn a_person_ends_the_batch_and_the_attempt_has_no_end_line() {
    let mut desk = Mock { source: "latin".into(), human_at: Some(40), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-lab", 30)], NEVER);
    assert_eq!(ended, Ended::Human("the mouse moved".into()));
    assert_eq!(lines.started().len(), lines.ended().len() + 1);
    assert_eq!(lines.noted("stop")[0]["attempt"], lines.rows.last().unwrap()["attempt"]);
}

#[test]
fn a_cell_is_given_up_after_twenty_bad_attempts_in_a_row_and_the_others_go_on() {
    // On this desk the baseline of the other direction cannot be typed.
    let mut desk = Mock { source: "latin".into(), deaf_to: Some("zh".into()), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("back-lab", 30), job("A-lab", 1)], NEVER);
    assert_eq!(ended, Ended::Incomplete(vec!["back-lab".into()]));
    assert_eq!(lines.started_in("back-lab"), 20);
    let stopped = lines.noted("stop_cell");
    assert_eq!((&stopped[0]["version"], &stopped[0]["id"]), (&"7".into(), &"back-lab".into()));
    assert!(stopped[0]["reason"].as_str().unwrap().contains("30 short"));
    assert_eq!(lines.started_in("A-lab"), 9, "nothing comes out there either, which is decidable");
}

#[test]
fn an_attempt_that_shows_no_language_is_made_up_for() {
    let mut desk = Mock { source: "latin".into(), lost_probe: Some(3), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-lab", 30)], NEVER);
    assert_eq!((ended, lines.started().len()), (Ended::Done, 31));
    let nothing = lines.ended().iter().filter(|row| row["typing"] == "没出字").count();
    assert_eq!(nothing, 1);

    // One that is refused every time never gets there, and is not tried for ever.
    let mut desk = Mock { source: "latin".into(), refused: true, ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-lab", 30)], NEVER);
    assert_eq!((ended, lines.started().len()), (Ended::Done, 38));

    let mut summary = empty_summary();
    let mut left = |decidable: u32, wide_n: u32| {
        (summary.cells[0].decidable, summary.cells[0].wide_n) = (decidable, wide_n);
        let jobs = plan(&protocol(), &summary, &choice());
        jobs.into_iter().find(|job| job.cell == "A-lab").map(|job| (job.missing, job.room))
    };
    assert_eq!(left(0, 0), Some((30, 38)));
    assert_eq!(left(30, 30), None);
    assert_eq!(left(30, 29), Some((1, 8)));
    assert_eq!(left(37, 10), Some((20, 1)));
    assert_eq!(left(38, 10), None);
}

#[test]
fn bad_attempts_of_the_batch_before_count_towards_the_twenty() {
    let mut desk = Mock { source: "latin".into(), deaf_to: Some("zh".into()), ..Mock::default() };
    let (_, lines) = go(&mut desk, &[Job { bad_in_a_row: 13, ..job("back-lab", 30) }], NEVER);
    assert_eq!(lines.started_in("back-lab"), 7);

    let mut summary = empty_summary();
    summary.cells[0].bad_in_a_row = 19;
    let first = plan(&protocol(), &summary, &choice()).remove(0);
    assert_eq!(first, Job { bad_in_a_row: 19, ..job("A-lab", 30) });
    summary.cells[0].bad_in_a_row = 20;
    let plan = batch::plan(&protocol(), &summary, &choice());
    assert_eq!(plan.jobs[0].cell, "B-lab");
    assert_eq!(plan.given_up, [Job { bad_in_a_row: 20, ..job("A-lab", 30) }], "it is not complete either");
}

#[test]
fn hosts_that_cannot_open_and_pairs_without_a_self_test_are_skipped_with_a_reason() {
    let shut = [("notepad".to_string(), Blocked::Unavailable("already running".into()))].into();
    let mut desk = Mock { source: "latin".into(), shut, ..Mock::default() };
    let jobs = [job("ru-lab", 5), job("A-notepad", 5), job("A-lab", 1)];
    // Nothing was calibrated from latin to ru.
    let (ended, lines) = go(&mut desk, &jobs, NEVER);
    assert_eq!(ended, Ended::Incomplete(vec!["A-notepad".into(), "ru-lab".into()]));
    let skips = lines.noted("skip");
    assert_eq!(skips.len(), 2);
    assert!(skips[0]["reason"].as_str().unwrap().starts_with("not calibrated"));
    assert_eq!(skips[1]["reason"], "already running");
    assert_eq!(lines.started().len(), 1);
}

#[test]
fn a_batch_stops_between_attempts_when_its_time_is_up() {
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-lab", 30)], Stamp(6_000_000));
    assert_eq!(ended, Ended::OutOfTime);
    let count = lines.started().len();
    assert!((1..30).contains(&count));
    assert_eq!(count, lines.ended().len());
}

#[test]
fn j04_time_that_is_up_does_not_hide_a_cell_that_was_left_behind() {
    let shut = || [("notepad".to_string(), Blocked::Unavailable("already running".into()))].into();
    let mut desk = Mock { source: "latin".into(), shut: shut(), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("A-notepad", 5), job("C-lab", 30)], Stamp(6_000_000));
    assert!((1..30).contains(&lines.started().len()), "the time was up");
    assert_eq!(ended, Ended::Incomplete(vec!["A-notepad".into()]));

    // Given up after bad attempts instead of skipped.
    let mut desk = Mock { source: "latin".into(), deaf_to: Some("zh".into()), ..Mock::default() };
    let nearly = Job { bad_in_a_row: 19, ..job("back-lab", 30) };
    let (ended, lines) = go(&mut desk, &[nearly, job("C-lab", 30)], Stamp(30_000_000));
    assert_eq!((lines.noted("stop_cell").len(), lines.started_in("back-lab")), (1, 1));
    assert_eq!(ended, Ended::Incomplete(vec!["back-lab".into()]));

    // A person or a lost focus still comes first.
    let mut desk = Mock { source: "latin".into(), shut: shut(), human_at: Some(60), ..Mock::default() };
    let (ended, _) = go(&mut desk, &[job("A-notepad", 5), job("C-lab", 30)], NEVER);
    assert!(matches!(ended, Ended::Human(_)), "{ended:?}");
}

#[test]
fn a_cell_whose_last_start_completes_it_was_not_left_behind() {
    let mut json = common::protocol_json();
    json["block"] = 1.into();
    let protocol = Protocol::parse(&json.to_string()).unwrap();
    // Nineteen bad ones, one that shows no language, a bad one, a good one: 2 and 20 starts for one.
    let deaf_in = (1..20).chain([21]).collect();
    let mut desk = Mock { source: "latin".into(), deaf_in, lost_probe: Some(1), ..Mock::default() };
    let mut lines = Lines::default();
    let ended = run(&mut desk, &mut lines, &protocol, &calibrations(&["lab"]), &[job("C-lab", 1)], &identity(), NEVER);
    assert_eq!((ended, lines.started().len()), (Ended::Done, 22));
}

#[test]
fn the_plan_asks_for_what_is_missing() {
    let protocol = protocol();
    let mut summary = empty_summary();
    (summary.cells[0].decidable, summary.cells[0].wide_n) = (12, 12);
    (summary.cells[1].decidable, summary.cells[1].wide_n) = (30, 30);
    let jobs = plan(&protocol, &summary, &choice());
    assert_eq!(jobs[0], job("A-lab", 18));
    assert_eq!(jobs[1], job("C-lab", 30), "B-own is complete");
    let only = Choice { hosts: vec!["notepad".into()], ..choice() };
    assert_eq!(plan(&protocol, &summary, &only), [job("A-notepad", 30)]);
    let extra = Choice { groups: vec![EXTRA.into(), "delay".into()], ..choice() };
    assert_eq!(plan(&protocol, &summary, &extra), [], "every cell of the test protocol is a main one");
}

#[test]
fn factor_cells_are_asked_for_by_the_factor_they_vary() {
    let mut json = common::protocol_json();
    json["cells"][1]["main"] = false.into();
    json["cells"][1]["factors"] = serde_json::json!(["delay"]);
    json["cells"][4]["main"] = false.into();
    let protocol = lab::protocol::Protocol::parse(&json.to_string()).unwrap();
    let summary = build(&protocol, &Intake::default(), &[]).unwrap();
    let asked = |group: &str| {
        let jobs = plan(&protocol, &summary, &Choice { groups: vec![group.into()], ..choice() });
        jobs.into_iter().map(|job| job.cell).collect::<Vec<_>>()
    };
    assert_eq!(asked("delay"), ["B-lab"]);
    assert_eq!(asked(EXTRA), ["ru-lab"]);
    assert_eq!(asked(MAIN), ["A-lab", "C-lab", "A-notepad", "back-lab"]);
}

#[test]
fn the_second_round_expands_failing_and_listed_cells_across_boots() {
    let protocol = protocol();
    let mut summary = empty_summary();
    let expand = Choice { expand: true, ..choice() };
    // Thirty of the hundred wait for the second boot.
    assert_eq!(plan(&protocol, &summary, &expand), [expanded("A-notepad", 70)]);

    let (now, yesterday) = (Stamp(60_000_000), Stamp(-86_400_000_000));
    let mut left = |boots: &[(Stamp, u32)]| {
        let row = &mut summary.cells[2];
        row.wide_fail = 1;
        row.decidable = boots.iter().map(|(_, count)| count).sum();
        row.boots = boots.iter().map(|&(boot, decidable)| BootCount { boot, decidable }).collect();
        plan(&protocol, &summary, &expand).iter().find(|job| job.cell == "C-lab").map_or(0, |job| job.missing)
    };
    assert_eq!(left(&[(now, 30)]), 40, "the first round was in this boot");
    assert_eq!(left(&[(now, 90)]), 0, "the rest waits for another boot");
    assert_eq!(left(&[(yesterday, 90)]), 30, "ten would do for the hundred, not for the boot");
    assert_eq!(left(&[(yesterday, 30), (now, 30)]), 40);
    assert_eq!(left(&[(yesterday, 70), (now, 30)]), 0);

    summary.cells[2].boots = vec![BootCount { boot: now, decidable: 90 }];
    summary.cells[2].decidable = 90;
    summary.cells[2].no_reboot = Some(NoReboot { reference: "Q1".into(), answer: "no reboot".into() });
    assert!(plan(&protocol, &summary, &expand).contains(&expanded("C-lab", 10)), "there will be no other boot");
}

#[test]
fn j04_the_second_round_says_what_it_cannot_do_in_this_boot() {
    let protocol = protocol();
    let mut summary = empty_summary();
    let waiting = |summary: &Summary, choice: &Choice| batch::plan(&protocol, summary, choice).waiting;
    assert_eq!(waiting(&summary, &choice()), [], "the first round waits for nothing");
    let expand = Choice { expand: true, ..choice() };
    let of = |summary: &Summary, cell: &str| {
        waiting(summary, &expand).into_iter().find(|(waiting, _)| waiting == cell).map(|(_, what)| what)
    };
    assert_eq!(of(&summary, "A-notepad").unwrap(), "starts of the machine needed after this one: 1");
    (summary.cells[0].wide_n, summary.cells[0].decidable) = (28, 29);
    assert_eq!(of(&summary, "A-lab").unwrap(), "the first round is 2 short; run it without --expand");
    (summary.cells[0].wide_n, summary.cells[0].decidable) = (28, 38);
    assert_eq!(of(&summary, "A-lab"), None, "it gets no more in the first round either");
    (summary.cells[0].wide_n, summary.cells[0].decidable) = (30, 30);
    assert_eq!(of(&summary, "A-lab"), None);

    let cell = |id: &str| summary.cells.iter().position(|row| row.cell.id == id).unwrap();
    let (notepad, yesterday) = (cell("A-notepad"), Stamp(-86_400_000_000));
    summary.cells[notepad].boots = vec![BootCount { boot: yesterday, decidable: 29 }];
    assert!(of(&summary, "A-notepad").is_some(), "one short of a full boot");
    summary.cells[notepad].boots[0].decidable = 30;
    assert_eq!(of(&summary, "A-notepad"), None, "this boot is the last one");
    summary.cells[notepad].boots.clear();
    summary.cells[notepad].no_reboot = Some(NoReboot { reference: "Q1".into(), answer: "no reboot".into() });
    assert_eq!(of(&summary, "A-notepad"), None, "there will be no other boot");
}

#[test]
fn a_switch_the_tool_cannot_make_is_skipped() {
    let mut json = common::protocol_json();
    json["cells"][2]["path"] = "对照".into();
    let protocol = lab::protocol::Protocol::parse(&json.to_string()).unwrap();
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let mut lines = Lines::default();
    let calibrations = calibrations(&["lab"]);
    run(&mut desk, &mut lines, &protocol, &calibrations, &[job("C-lab", 5)], &identity(), NEVER);
    assert_eq!((lines.rows.len(), lines.noted("skip").len()), (0, 1));
}
