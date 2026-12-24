//! A batch: which cells still need attempts, in which order, and when to stop.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::clock::Stamp;
use crate::engine::{Desk, Halt, Trial, attempt};
use crate::judge::{Calibrated, Expect, judge};
use crate::model::{END, EndRow, Path, Raw, START, StartRow, TextResult, known};
use crate::protocol::{Cell, Protocol, readback};
use crate::report::{CellSummary, Summary};

pub trait Bench: Desk {
    /// Brings a test application to the front, opening it first if needed. The pair is the one that
    /// is going to be typed there.
    fn enter(&mut self, host: &str, pair: Option<(&str, &str)>) -> Result<(), String>;
}

pub trait Journal {
    /// Appends one line of an attempt and makes sure it is on disk.
    fn write(&mut self, row: &Value) -> Result<(), String>;
    /// Appends a remark that belongs to no attempt, in a file of its own.
    fn note(&mut self, note: &Value) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub cell: String,
    /// Decidable attempts still wanted.
    pub missing: u32,
    /// Invalid and undecided attempts that the raw files end with.
    pub bad_in_a_row: u32,
}

/// The groups a cell can be asked for by, besides the factors it varies.
pub const MAIN: &str = "main";
pub const EXTRA: &str = "extra";

#[derive(Clone, Debug)]
pub struct Choice {
    pub groups: Vec<String>,
    /// Empty means all.
    pub hosts: Vec<String>,
    pub cells: Vec<String>,
    /// Second round: more attempts, spread over boots, for the cells the protocol expands.
    pub expand: bool,
    pub boot: Stamp,
}

impl Choice {
    fn takes(&self, cell: &Cell) -> bool {
        let chosen = |list: &[String], name: &str| list.is_empty() || list.iter().any(|item| item == name);
        let in_group = |group: &String| match group.as_str() {
            MAIN => cell.main,
            EXTRA => !cell.main && cell.factors.is_empty(),
            factor => cell.factors.iter().any(|varied| varied == factor),
        };
        self.groups.iter().any(in_group) && chosen(&self.hosts, &cell.dims.host) && chosen(&self.cells, &cell.dims.id)
    }
}

/// What is left to do, given what the raw files already hold.
pub fn plan(protocol: &Protocol, summary: &Summary, choice: &Choice) -> Vec<Job> {
    let jobs = protocol.cells.iter().filter(|cell| choice.takes(cell)).filter_map(|cell| {
        let row = summary.cells.iter().find(|row| row.cell == cell.dims)?;
        let missing = missing(protocol, row, cell, choice);
        let given_up = row.bad_in_a_row >= protocol.stop_after_bad;
        (missing > 0 && !given_up).then(|| Job { cell: cell.dims.id.clone(), missing, bad_in_a_row: row.bad_in_a_row })
    });
    jobs.collect()
}

fn missing(protocol: &Protocol, row: &CellSummary, cell: &Cell, choice: &Choice) -> u32 {
    if !choice.expand {
        return cell.n.saturating_sub(row.decidable);
    }
    if !protocol.expands(cell, row.wide_fail > 0) {
        return 0;
    }
    let expand = &protocol.expand;
    let (this, others): (Vec<_>, Vec<_>) = row.boots.iter().partition(|boot| boot.boot.same_boot(choice.boot));
    let in_this_boot = this.iter().map(|boot| boot.decidable).sum::<u32>();
    let full = others.iter().filter(|boot| boot.decidable >= expand.per_boot).count() as u32;
    if full >= expand.min_boots || row.no_reboot.is_some() {
        return expand.n.saturating_sub(row.decidable);
    }
    // The boots still to come after this one keep their share.
    let later = expand.min_boots - full - 1;
    let total = expand.n.saturating_sub(later * expand.per_boot).saturating_sub(row.decidable);
    total.max(expand.per_boot.saturating_sub(in_this_boot))
}

#[derive(Clone, Debug)]
pub struct Identity {
    pub batch: String,
    pub boot: Stamp,
    /// SHA-256 of the exe.
    pub lab: String,
}

/// What the self tests established, by host, source and target, with the id of the self test.
pub type Calibrations = BTreeMap<(String, String, String), (String, Calibrated)>;

#[derive(Clone, Debug, PartialEq)]
pub enum Ended {
    Done,
    OutOfTime,
    Focus(String),
    Human(String),
    Fault(String),
}

struct Progress {
    missing: u32,
    starts_left: u32,
    bad_in_a_row: u32,
}

/// Runs the jobs in blocks, so that a slow drift of the machine does not fall on one cell alone.
/// Every other round goes backwards.
pub fn run(
    bench: &mut dyn Bench,
    journal: &mut dyn Journal,
    protocol: &Protocol,
    calibrations: &Calibrations,
    jobs: &[Job],
    identity: &Identity,
    deadline: Stamp,
) -> Ended {
    let result = Batch { bench, journal, protocol, calibrations, identity, deadline, sequence: 0 }.whole(jobs);
    match result {
        Ok(ended) => ended,
        Err(error) => Ended::Fault(error),
    }
}

struct Batch<'a> {
    bench: &'a mut dyn Bench,
    journal: &'a mut dyn Journal,
    protocol: &'a Protocol,
    calibrations: &'a Calibrations,
    identity: &'a Identity,
    deadline: Stamp,
    sequence: u32,
}

impl Batch<'_> {
    fn whole(&mut self, jobs: &[Job]) -> Result<Ended, String> {
        let mut todo = jobs
            .iter()
            .filter_map(|job| {
                let left = Progress {
                    missing: job.missing,
                    // Room for attempts that turn out invalid, but not for ever.
                    starts_left: 2 * job.missing + self.protocol.stop_after_bad,
                    bad_in_a_row: job.bad_in_a_row,
                };
                self.protocol.cell(&job.cell).map(|cell| (cell, left))
            })
            .collect::<Vec<_>>();
        while !todo.is_empty() {
            for (cell, progress) in &mut todo {
                if let Some(ended) = self.block(cell, progress)? {
                    return Ok(ended);
                }
            }
            todo.retain(|(_, progress)| progress.missing > 0 && progress.starts_left > 0);
            todo.reverse();
        }
        Ok(Ended::Done)
    }

    fn block(&mut self, cell: &Cell, progress: &mut Progress) -> Result<Option<Ended>, String> {
        let (host, source, target) = (&cell.dims.host, &cell.dims.source, &cell.dims.target);
        let Some((calibration, calibrated)) = self.calibrations.get(&(host.clone(), source.clone(), target.clone()))
        else {
            return self.give_up(cell, progress, "skip", "not calibrated: this host and pair passed no self test");
        };
        if matches!(cell.dims.path, Path::Control | Path::Product) {
            return self.give_up(cell, progress, "skip", "the tool does not make this switch itself");
        }
        if let Err(why) = self.bench.enter(host, Some((source, target))) {
            return self.give_up(cell, progress, "skip", &why);
        }
        for _ in 0..self.protocol.block {
            if progress.missing == 0 || progress.starts_left == 0 {
                break;
            }
            if self.bench.now() >= self.deadline {
                return Ok(Some(Ended::OutOfTime));
            }
            progress.starts_left -= 1;
            let text = match self.one(cell, calibration, calibrated)? {
                Ok(text) => text,
                Err(ended) => return Ok(Some(ended)),
            };
            if text.decidable() {
                progress.missing -= 1;
                progress.bad_in_a_row = 0;
            } else {
                progress.bad_in_a_row += 1;
                if progress.bad_in_a_row >= self.protocol.stop_after_bad {
                    let why = format!(
                        "stopped after {} invalid or undecided attempts in a row, {} short",
                        progress.bad_in_a_row, progress.missing
                    );
                    return self.give_up(cell, progress, "stop_cell", &why);
                }
            }
        }
        Ok(None)
    }

    fn give_up(
        &mut self,
        cell: &Cell,
        progress: &mut Progress,
        kind: &str,
        why: &str,
    ) -> Result<Option<Ended>, String> {
        progress.starts_left = 0;
        let time = self.bench.now();
        self.journal.note(&json!({
            "kind": kind, "time": time, "version": cell.dims.version, "id": cell.dims.id, "reason": why
        }))?;
        Ok(None)
    }

    fn one(
        &mut self,
        cell: &Cell,
        calibration: &str,
        calibrated: &Calibrated,
    ) -> Result<Result<TextResult, Ended>, String> {
        self.sequence += 1;
        let id = format!("{}-{:05}", self.identity.batch, self.sequence);
        let dims = &cell.dims;
        let pair = self.protocol.pair_of(cell);
        let start = StartRow {
            event: START.into(),
            attempt: id.clone(),
            batch: self.identity.batch.clone(),
            boot: self.identity.boot,
            time: self.bench.now(),
            lab: self.identity.lab.clone(),
            cell: dims.clone(),
            target_kind: self.protocol.sources[&dims.target].kind,
            interactive: self.bench.interactive(),
            calibration: calibration.into(),
            probe: pair.probe(),
            readback: readback(&dims.host).into(),
        };
        self.journal.write(&line(&start)?)?;

        let native_mode = known(&calibrated.target_state, "mode").map(str::to_string);
        let trial = Trial { path: dims.path, pair, start: dims.state, delay_ms: dims.delay, native_mode };
        let (raw, ended) = match attempt(self.bench, self.protocol, &trial) {
            Ok(raw) => (raw, None),
            Err(Halt::Focus(raw, why)) => (*raw, Some(Ended::Focus(why))),
            Err(Halt::Human(why)) => {
                // No end line: the attempt was interrupted, not measured.
                let time = self.bench.now();
                self.journal.note(&json!({"kind": "stop", "time": time, "attempt": id, "why": why}))?;
                return Ok(Err(Ended::Human(why)));
            }
        };
        let expect = Expect {
            interactive: start.interactive,
            ..Expect::new(self.protocol, dims.path, dims.state, pair, calibrated.clone())
        };
        let text = self.record(&start, raw, &expect)?;
        Ok(match ended {
            Some(ended) => Err(ended),
            None => Ok(text),
        })
    }

    fn record(&mut self, start: &StartRow, raw: Raw, expect: &Expect) -> Result<TextResult, String> {
        let judged = judge(&raw, expect);
        let end = EndRow {
            event: END.into(),
            attempt: start.attempt.clone(),
            id: start.cell.id.clone(),
            version: start.cell.version.clone(),
            time: self.bench.now(),
            judged,
            raw,
        };
        self.journal.write(&line(&end)?)?;
        Ok(judged.text)
    }
}

fn line<T: serde::Serialize>(row: &T) -> Result<Value, String> {
    serde_json::to_value(row).map_err(|error| error.to_string())
}
