mod common;

use std::collections::BTreeMap;

use common::mock::Mock;
use common::{calibrated, protocol};
use lab::batch::{Bench, Choice, Ended, Identity, Job, Journal, plan, run};
use lab::ingest::Intake;
use lab::protocol::Tier;
use lab::report::{Summary, build};
use serde_json::Value;

impl Bench for Mock {
    fn enter(&mut self, host: &str, pair: &str) -> Result<(), String> {
        assert!(pair.contains('>'), "the pair is named: {pair}");
        if host == "notepad" { Err("already running".into()) } else { Ok(()) }
    }
}

#[derive(Default)]
struct Lines(Vec<Value>);

impl Journal for Lines {
    fn write(&mut self, row: &Value) -> Result<(), String> {
        self.0.push(row.clone());
        Ok(())
    }
}

impl Lines {
    fn of(&self, kind: &str) -> Vec<&Value> {
        self.0.iter().filter(|row| row["kind"] == kind).collect()
    }
}

fn job(cell: &str, missing: u32) -> Job {
    Job { cell: cell.into(), missing }
}

fn go(desk: &mut Mock, jobs: &[Job], deadline_us: u64) -> (Ended, Lines) {
    let calibrations = ["own", "notepad"]
        .map(|host| ((host.to_string(), "latin>zh".to_string()), calibrated()))
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let identity = Identity { batch: "b1".into(), boot: "2026-12-31T20:00:00.000Z".into(), exe_sha256: "aa11".into() };
    let mut lines = Lines::default();
    let ended = run(desk, &mut lines, &protocol(), &calibrations, jobs, &identity, deadline_us);
    (ended, lines)
}

fn empty_summary() -> Summary {
    build(&[protocol()], &Intake::default(), &[]).unwrap()
}

fn choice() -> Choice {
    Choice { tiers: vec![Tier::Main], hosts: vec![], cells: vec![], expand: false, boot_ms: 0 }
}

#[test]
fn a_batch_writes_a_start_and_an_end_line_for_every_attempt() {
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-own", 12)], u64::MAX);
    assert_eq!(ended, Ended::Done);
    assert_eq!((lines.of("start").len(), lines.of("end").len()), (12, 12));
    for pair in lines.0.chunks(2) {
        assert_eq!(pair[0]["attempt"], pair[1]["attempt"]);
        assert_eq!(pair[1]["judged"]["text"], "correct");
    }
}

#[test]
fn cells_take_turns_in_blocks_and_the_order_flips() {
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let (_, lines) = go(&mut desk, &[job("A-own", 20), job("C-own", 20)], u64::MAX);
    let cells = lines.of("start").iter().map(|row| row["cell"].as_str().unwrap()).collect::<Vec<_>>();
    let blocks = cells.chunks(10).map(|block| block[0]).collect::<Vec<_>>();
    assert_eq!(blocks, ["A-own", "C-own", "C-own", "A-own"]);
}

#[test]
fn a_lost_focus_ends_the_batch_with_an_invalid_attempt() {
    let mut desk = Mock { source: "latin".into(), lose_focus_at: Some(40), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-own", 30)], u64::MAX);
    assert_eq!(ended, Ended::Focus("another window".into()));
    assert_eq!(lines.0.last().unwrap()["judged"]["text"], "invalid");
}

#[test]
fn a_person_ends_the_batch_and_the_attempt_has_no_end_line() {
    let mut desk = Mock { source: "latin".into(), human_at: Some(40), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-own", 30)], u64::MAX);
    assert_eq!(ended, Ended::Human("the mouse moved".into()));
    assert_eq!(lines.of("start").len(), lines.of("end").len() + 1);
}

#[test]
fn a_cell_is_given_up_after_twenty_bad_attempts_in_a_row_and_the_others_go_on() {
    // On this desk the baseline of the other direction cannot be typed.
    let mut desk = Mock { source: "latin".into(), deaf_to: Some("zh".into()), ..Mock::default() };
    let calibrations = [
        (("own".to_string(), "zh>latin".to_string()), calibrated()),
        (("own".to_string(), "latin>zh".to_string()), calibrated()),
    ];
    let identity = Identity { batch: "b1".into(), boot: "x".into(), exe_sha256: "y".into() };
    let mut lines = Lines::default();
    let jobs = [job("back-own", 30), job("A-own", 1)];
    let ended = run(&mut desk, &mut lines, &protocol(), &calibrations.into(), &jobs, &identity, u64::MAX);
    assert_eq!(ended, Ended::Done);
    let launched = lines.of("start").iter().filter(|row| row["cell"] == "back-own").count();
    assert_eq!(launched, 20);
    let stopped = lines.of("stop_cell");
    assert_eq!(stopped[0]["cell"], "back-own");
    assert!(stopped[0]["reason"].as_str().unwrap().contains("30 short"));
    assert_eq!(lines.of("start").iter().filter(|row| row["cell"] == "A-own").count(), 1);
}

#[test]
fn hosts_that_cannot_open_and_pairs_without_a_self_test_are_skipped_with_a_reason() {
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let jobs = [job("A-notepad", 5), job("ru-own", 5), job("A-own", 1)];
    let (ended, lines) = go(&mut desk, &jobs, u64::MAX);
    assert_eq!(ended, Ended::Done);
    let skips = lines.of("skip");
    assert_eq!(skips.len(), 2);
    assert_eq!(skips[0]["reason"], "already running");
    assert!(skips[1]["reason"].as_str().unwrap().starts_with("not calibrated"));
    assert_eq!(lines.of("start").len(), 1);
}

#[test]
fn a_batch_stops_between_attempts_when_its_time_is_up() {
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let (ended, lines) = go(&mut desk, &[job("C-own", 30)], 6_000_000);
    assert_eq!(ended, Ended::OutOfTime);
    let count = lines.of("start").len();
    assert!((1..30).contains(&count));
    assert_eq!(count, lines.of("end").len());
}

#[test]
fn the_plan_asks_for_what_is_missing() {
    let protocol = protocol();
    let mut summary = empty_summary();
    summary.cells[0].decidable = 12;
    summary.cells[1].decidable = 30;
    let jobs = plan(&protocol, &summary, &choice());
    assert_eq!(jobs[0], job("A-own", 18));
    assert_eq!(jobs[1], job("C-own", 30), "B-own is complete");
    let only = Choice { hosts: vec!["notepad".into()], ..choice() };
    assert_eq!(plan(&protocol, &summary, &only), [job("A-notepad", 30)]);
}

#[test]
fn the_second_round_expands_failing_and_listed_cells_across_boots() {
    let protocol = protocol();
    let mut summary = empty_summary();
    let expand = Choice { expand: true, ..choice() };
    assert_eq!(plan(&protocol, &summary, &expand), [job("A-notepad", 100)]);

    summary.cells[2].wide.verdict = lab::report::Verdict::Detected;
    summary.cells[2].decidable = 90;
    let boot = |boot: &str, decidable| lab::report::BootCount { boot: boot.into(), decidable };
    summary.cells[2].boots = vec![boot("1970-01-02T00:00:00.000Z", 90)];
    assert_eq!(plan(&protocol, &summary, &expand)[0], job("C-own", 30), "thirty in this boot");
    summary.cells[2].boots = vec![boot("1970-01-01T00:01:00.000Z", 90)];
    assert_eq!(plan(&protocol, &summary, &expand)[0], job("C-own", 10), "ten to a hundred");
}
