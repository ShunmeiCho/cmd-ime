//! A batch: which cells still need attempts, in which order, and when to stop.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::clock;
use crate::engine::{Desk, Halt, Trial, attempt};
use crate::judge::{Calibrated, Expect, judge};
use crate::model::{EndRow, Raw, StartRow, TextResult};
use crate::protocol::{Cell, Protocol, Tier};
use crate::report::{Summary, Verdict};

pub trait Bench: Desk {
    /// Brings a test application to the front, opening it first if needed.
    fn enter(&mut self, host: &str) -> Result<(), String>;
}

pub trait Journal {
    /// Appends one line and makes sure it is on disk.
    fn write(&mut self, row: &Value) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub cell: String,
    /// Decidable attempts still wanted.
    pub missing: u32,
}

#[derive(Clone, Debug)]
pub struct Choice {
    pub tiers: Vec<Tier>,
    /// Empty means all.
    pub hosts: Vec<String>,
    pub cells: Vec<String>,
    /// Second round: more attempts, spread over boots, for the cells the protocol expands.
    pub expand: bool,
    pub boot_ms: i64,
}

/// What is left to do, given what the raw files already hold.
pub fn plan(protocol: &Protocol, summary: &Summary, choice: &Choice) -> Vec<Job> {
    let chosen = |list: &[String], name: &str| list.is_empty() || list.iter().any(|item| item == name);
    protocol
        .cells
        .iter()
        .filter(|cell| choice.tiers.contains(&cell.tier))
        .filter(|cell| chosen(&choice.hosts, &cell.host) && chosen(&choice.cells, &cell.id))
        .filter_map(|cell| {
            let missing = missing(protocol, summary, cell, choice);
            (missing > 0).then(|| Job { cell: cell.id.clone(), missing })
        })
        .collect()
}

fn missing(protocol: &Protocol, summary: &Summary, cell: &Cell, choice: &Choice) -> u32 {
    let row = summary.cells.iter().find(|row| row.protocol == protocol.version && row.cell == cell.id);
    let done = row.map_or(0, |row| row.decidable);
    if !choice.expand {
        return cell.n.saturating_sub(done);
    }
    let failed = row.is_some_and(|row| row.wide.verdict == Verdict::Detected);
    let expanded = protocol.expand.always.contains(&cell.id) || (cell.tier == Tier::Main && failed);
    if !expanded {
        return 0;
    }
    let this_boot = row
        .iter()
        .flat_map(|row| &row.boots)
        .filter(|boot| {
            clock::parse_ms(&boot.boot)
                .is_some_and(|boot| (boot - choice.boot_ms).abs() <= clock::SAME_BOOT_MS)
        })
        .map(|boot| boot.decidable)
        .sum::<u32>();
    protocol
        .expand
        .n
        .saturating_sub(done)
        .max(protocol.expand.per_boot.saturating_sub(this_boot))
}

#[derive(Clone, Debug)]
pub struct Identity {
    pub batch: String,
    pub boot: String,
    pub exe_sha256: String,
}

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
    launches_left: u32,
    bad_in_a_row: u32,
}

/// Runs the jobs in blocks, so that a slow drift of the machine does not fall on one cell alone.
/// Every other round goes backwards.
pub fn run(
    bench: &mut dyn Bench,
    journal: &mut dyn Journal,
    protocol: &Protocol,
    calibrated: &BTreeMap<(String, String), Calibrated>,
    jobs: &[Job],
    identity: &Identity,
    deadline_us: u64,
) -> Ended {
    let result = Batch { bench, journal, protocol, calibrated, identity, deadline_us, sequence: 0 }.whole(jobs);
    match result {
        Ok(ended) => ended,
        Err(error) => Ended::Fault(error),
    }
}

struct Batch<'a> {
    bench: &'a mut dyn Bench,
    journal: &'a mut dyn Journal,
    protocol: &'a Protocol,
    calibrated: &'a BTreeMap<(String, String), Calibrated>,
    identity: &'a Identity,
    deadline_us: u64,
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
                    launches_left: 2 * job.missing + self.protocol.stop_after_bad,
                    bad_in_a_row: 0,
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
            todo.retain(|(_, progress)| progress.missing > 0 && progress.launches_left > 0);
            todo.reverse();
        }
        Ok(Ended::Done)
    }

    fn block(&mut self, cell: &Cell, progress: &mut Progress) -> Result<Option<Ended>, String> {
        let key = (cell.host.clone(), cell.pair.clone());
        let Some(calibrated) = self.calibrated.get(&key) else {
            return self.give_up(cell, progress, "skip", "not calibrated: this host and pair passed no self test");
        };
        if let Err(why) = self.bench.enter(&cell.host) {
            return self.give_up(cell, progress, "skip", &why);
        }
        for _ in 0..self.protocol.block {
            if progress.missing == 0 || progress.launches_left == 0 {
                break;
            }
            if self.bench.now_us() >= self.deadline_us {
                return Ok(Some(Ended::OutOfTime));
            }
            progress.launches_left -= 1;
            let text = match self.one(cell, calibrated)? {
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
        progress.launches_left = 0;
        self.journal.write(&json!({
            "kind": kind, "protocol": self.protocol.version, "cell": cell.id, "reason": why
        }))?;
        Ok(None)
    }

    fn one(&mut self, cell: &Cell, calibrated: &Calibrated) -> Result<Result<TextResult, Ended>, String> {
        self.sequence += 1;
        let id = format!("{}-{:05}", self.identity.batch, self.sequence);
        let start = StartRow {
            kind: "start".into(),
            attempt: id.clone(),
            batch: self.identity.batch.clone(),
            boot: self.identity.boot.clone(),
            at: clock::format_ms(clock::now_ms()),
            exe_sha256: self.identity.exe_sha256.clone(),
            protocol: self.protocol.version,
            cell: cell.id.clone(),
            path: cell.path,
            host: cell.host.clone(),
            pair: cell.pair.clone(),
            start: cell.start.name().into(),
            interval_ms: cell.interval_ms,
        };
        self.journal.write(&line(&start)?)?;

        let pair = &self.protocol.pairs[&cell.pair];
        let native_mode = calibrated.target_state.as_ref().and_then(|state| state.mode.clone());
        let trial = Trial {
            path: cell.path,
            pair,
            start: cell.start,
            interval_ms: cell.interval_ms,
            native_mode,
        };
        let (raw, ended) = match attempt(self.bench, self.protocol, &trial) {
            Ok(raw) => (raw, None),
            Err(Halt::Focus(raw, why)) => (*raw, Some(Ended::Focus(why))),
            Err(Halt::Human(why)) => {
                // No end line: the attempt was interrupted, not measured.
                self.journal.write(&json!({"kind": "stop", "attempt": id, "why": why}))?;
                return Ok(Err(Ended::Human(why)));
            }
        };
        let text = self.record(cell, &id, raw, calibrated)?;
        Ok(match ended {
            Some(ended) => Err(ended),
            None => Ok(text),
        })
    }

    fn record(
        &mut self,
        cell: &Cell,
        id: &str,
        raw: Raw,
        calibrated: &Calibrated,
    ) -> Result<TextResult, String> {
        let pair = &self.protocol.pairs[&cell.pair];
        let expect = Expect::new(self.protocol, cell.path, cell.start, pair, calibrated.clone());
        let judged = judge(&raw, &expect);
        let end = EndRow {
            kind: "end".into(),
            attempt: id.into(),
            protocol: self.protocol.version,
            cell: cell.id.clone(),
            at: clock::format_ms(clock::now_ms()),
            raw,
            judged,
        };
        self.journal.write(&line(&end)?)?;
        Ok(judged.text)
    }
}

fn line<T: serde::Serialize>(row: &T) -> Result<Value, String> {
    serde_json::to_value(row).map_err(|error| error.to_string())
}
