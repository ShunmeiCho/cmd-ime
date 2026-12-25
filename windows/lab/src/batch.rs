//! A batch: which cells still need attempts, in which order, and when to stop.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::clock::Stamp;
use crate::engine::{Desk, Halt, Trial, attempt};
use crate::judge::{Calibrated, Expect, judge};
use crate::model::{END, EndRow, Judged, Path, Raw, START, StartRow, known};
use crate::protocol::{Cell, Protocol, readback};
use crate::report::{CellSummary, Summary, given_up};

/// Why a test application is not in front.
#[derive(Clone, Debug, PartialEq)]
pub enum Blocked {
    /// It is not there, or cannot be used. The others may still be measured.
    Unavailable(String),
    /// Something else has the focus.
    Focus(String),
    /// Somebody is at the machine.
    Human(String),
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (Blocked::Unavailable(why) | Blocked::Focus(why) | Blocked::Human(why)) = self;
        out.write_str(why)
    }
}

/// An error that says nothing about a person or the focus.
impl From<String> for Blocked {
    fn from(why: String) -> Blocked {
        Blocked::Unavailable(why)
    }
}

impl From<Halt> for Blocked {
    fn from(halt: Halt) -> Blocked {
        match halt {
            Halt::Focus(_, why) => Blocked::Focus(why),
            Halt::Human(why) => Blocked::Human(why),
        }
    }
}

pub trait Bench: Desk {
    /// Brings a test application to the front, opening it first if needed. The pair is the one that
    /// is going to be typed there.
    fn enter(&mut self, host: &str, pair: Option<(&str, &str)>) -> Result<(), Blocked>;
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
    /// Attempts still wanted that count towards the wide N.
    pub missing: u32,
    /// Decidable attempts that may still be made for them.
    pub room: u32,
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
    /// Refuses a choice that the protocol has no cell for, even in part. Otherwise a slip of the pen
    /// would look like work that is done.
    pub fn check(&self, protocol: &Protocol) -> Result<(), String> {
        let taken = protocol.cells.iter().filter(|cell| self.takes(cell)).collect::<Vec<_>>();
        let unused = |names: &[String], has: fn(&Cell, &str) -> bool| {
            names.iter().filter(|name| !taken.iter().any(|cell| has(cell, name))).cloned().collect::<Vec<_>>()
        };
        let unused = [
            unused(&self.groups, in_group),
            unused(&self.hosts, |cell, host| cell.dims.host == host),
            unused(&self.cells, |cell, id| cell.dims.id == id),
        ]
        .concat();
        if unused.is_empty() { Ok(()) } else { Err(format!("no cell to be measured belongs to {}", unused.join(", "))) }
    }

    fn takes(&self, cell: &Cell) -> bool {
        let chosen = |list: &[String], name: &str| list.is_empty() || list.iter().any(|item| item == name);
        self.groups.iter().any(|group| in_group(cell, group))
            && chosen(&self.hosts, &cell.dims.host)
            && chosen(&self.cells, &cell.dims.id)
    }
}

fn in_group(cell: &Cell, group: &str) -> bool {
    match group {
        MAIN => cell.main,
        EXTRA => !cell.main && cell.factors.is_empty(),
        factor => cell.factors.iter().any(|varied| varied == factor),
    }
}

/// What is left to do, given what the raw files already hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub jobs: Vec<Job>,
    /// Cells that lack attempts and get no more: too many in a row were invalid or undecided.
    pub given_up: Vec<Job>,
    /// Cells that lack what no batch can give them now, and what that is.
    pub waiting: Vec<(String, String)>,
}

pub fn plan(protocol: &Protocol, summary: &Summary, choice: &Choice) -> Plan {
    let jobs = protocol.cells.iter().filter(|cell| choice.takes(cell)).filter_map(|cell| {
        let row = summary.cells.iter().find(|row| row.cell == cell.dims)?;
        let (missing, room) = left(protocol, row, cell, choice);
        let id = cell.dims.id.clone();
        (missing > 0 && room > 0).then_some(Job { cell: id, missing, room, bad_in_a_row: row.bad_in_a_row })
    });
    let (given_up, jobs) = jobs.partition(|job| job.bad_in_a_row >= protocol.stop_after_bad);
    let waiting = protocol.cells.iter().filter(|cell| choice.expand && choice.takes(cell)).filter_map(|cell| {
        let row = summary.cells.iter().find(|row| row.cell == cell.dims)?;
        Some((cell.dims.id.clone(), waits_for(protocol, row, cell, choice)?))
    });
    Plan { jobs, given_up, waiting: waiting.collect() }
}

/// What the second round has to leave open in this boot.
fn waits_for(protocol: &Protocol, row: &CellSummary, cell: &Cell, choice: &Choice) -> Option<String> {
    if protocol.expands(cell, row.wide_fail > 0) {
        let later = boots_after_this(protocol, row, choice.boot).filter(|later| *later > 0)?;
        return Some(format!("starts of the machine needed after this one: {later}"));
    }
    let first = Choice { expand: false, ..choice.clone() };
    let (missing, room) = left(protocol, row, cell, &first);
    (missing > 0 && room > 0).then(|| format!("the first round is {missing} short; run it without --expand"))
}

/// The attempts still wanted, and how many decidable ones may be made for them.
fn left(protocol: &Protocol, row: &CellSummary, cell: &Cell, choice: &Choice) -> (u32, u32) {
    if choice.expand {
        let missing = missing_in_this_boot(protocol, row, cell, choice);
        return (missing, missing);
    }
    // What shows no language is made up for, up to a quarter more than planned. A cell that loses more
    // than that has no conclusion anyway.
    let most = cell.n + cell.n.div_ceil(4);
    (cell.n.saturating_sub(row.wide_n), most.saturating_sub(row.decidable))
}

fn missing_in_this_boot(protocol: &Protocol, row: &CellSummary, cell: &Cell, choice: &Choice) -> u32 {
    if !protocol.expands(cell, row.wide_fail > 0) {
        return 0;
    }
    let expand = &protocol.expand;
    let Some(later) = boots_after_this(protocol, row, choice.boot) else {
        return expand.n.saturating_sub(row.decidable);
    };
    let this = row.boots.iter().filter(|boot| boot.boot.same_boot(choice.boot));
    let in_this_boot = this.map(|boot| boot.decidable).sum::<u32>();
    // The boots still to come after this one keep their share.
    let total = expand.n.saturating_sub(later * expand.per_boot).saturating_sub(row.decidable);
    total.max(expand.per_boot.saturating_sub(in_this_boot))
}

/// How many boots are needed after this one has given its share. None when not even this one is.
fn boots_after_this(protocol: &Protocol, row: &CellSummary, this: Stamp) -> Option<u32> {
    let expand = &protocol.expand;
    let others = row.boots.iter().filter(|boot| !boot.boot.same_boot(this) && boot.decidable >= expand.per_boot);
    let needed = expand.min_boots.saturating_sub(others.count() as u32);
    needed.checked_sub(1).filter(|_| row.no_reboot.is_none())
}

#[derive(Clone, Debug)]
pub struct Identity {
    pub batch: String,
    pub machine: String,
    pub boot: Stamp,
    /// SHA-256 of the exe.
    pub lab: String,
}

/// What the self test of each cell's host and pair established, by cell, with the id of the self test.
pub type Calibrations = BTreeMap<String, (String, Calibrated)>;

#[derive(Clone, Debug, PartialEq)]
pub enum Ended {
    /// Nothing is missing any more.
    Done,
    /// These cells were skipped or given up.
    Incomplete(Vec<String>),
    OutOfTime,
    Focus(String),
    Human(String),
    Fault(String),
}

struct Progress {
    missing: u32,
    room: u32,
    starts_left: u32,
    bad_in_a_row: u32,
}

impl Progress {
    fn goes_on(&self) -> bool {
        self.wants_more() && self.starts_left > 0
    }

    fn wants_more(&self) -> bool {
        self.missing > 0 && self.room > 0
    }

    /// No attempt is made any more, although some are wanted.
    fn left_behind(&self) -> bool {
        self.wants_more() && self.starts_left == 0
    }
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
    let mut batch = Batch { bench, journal, protocol, calibrations, identity, deadline, sequence: 0 };
    batch.whole(jobs).unwrap_or_else(Ended::Fault)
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
                    room: job.room,
                    // Enough for attempts that turn out invalid, but not for ever.
                    starts_left: 2 * job.missing + self.protocol.stop_after_bad,
                    bad_in_a_row: job.bad_in_a_row,
                };
                self.protocol.cell(&job.cell).map(|cell| (cell, left))
            })
            .collect::<Vec<_>>();
        let ended = self.rounds(&mut todo)?;
        todo.retain(|(_, progress)| progress.left_behind());
        let mut short = todo.into_iter().map(|(cell, _)| cell.dims.id.clone()).collect::<Vec<_>>();
        short.sort_unstable();
        Ok(match ended {
            // Time that is up must not hide what no other batch would make up for.
            Ended::Done | Ended::OutOfTime if !short.is_empty() => Ended::Incomplete(short),
            ended => ended,
        })
    }

    fn rounds(&mut self, todo: &mut [(&Cell, Progress)]) -> Result<Ended, String> {
        while todo.iter().any(|(_, progress)| progress.goes_on()) {
            for (cell, progress) in todo.iter_mut().filter(|(_, progress)| progress.goes_on()) {
                if let Some(ended) = self.block(cell, progress)? {
                    return Ok(ended);
                }
            }
            todo.reverse();
        }
        Ok(Ended::Done)
    }

    fn block(&mut self, cell: &Cell, progress: &mut Progress) -> Result<Option<Ended>, String> {
        let (host, source, target) = (&cell.dims.host, &cell.dims.source, &cell.dims.target);
        let Some((calibration, calibrated)) = self.calibrations.get(&cell.dims.id) else {
            return self.give_up(cell, progress, "skip", "not calibrated: this host and pair passed no self test");
        };
        if matches!(cell.dims.path, Path::Control | Path::Product) {
            return self.give_up(cell, progress, "skip", "the tool does not make this switch itself");
        }
        match self.bench.enter(host, Some((source, target))) {
            Ok(()) => {}
            Err(Blocked::Unavailable(why)) => return self.give_up(cell, progress, "skip", &why),
            Err(Blocked::Focus(why)) => return Ok(Some(Ended::Focus(why))),
            Err(Blocked::Human(why)) => return Ok(Some(Ended::Human(why))),
        }
        for _ in 0..self.protocol.block {
            if !progress.goes_on() {
                break;
            }
            if self.bench.now() >= self.deadline {
                return Ok(Some(Ended::OutOfTime));
            }
            progress.starts_left -= 1;
            let judged = match self.one(cell, calibration, calibrated)? {
                Ok(judged) => judged,
                Err(ended) => return Ok(Some(ended)),
            };
            if judged.text.decidable() {
                progress.missing -= u32::from(judged.counts_as_wide());
                progress.room -= 1;
                progress.bad_in_a_row = 0;
            } else {
                progress.bad_in_a_row += 1;
                if progress.bad_in_a_row >= self.protocol.stop_after_bad {
                    let why = format!("{}, {} short", given_up(progress.bad_in_a_row), progress.missing);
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
    ) -> Result<Result<Judged, Ended>, String> {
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
            machine: self.identity.machine.clone(),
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
            ..Expect::new(self.protocol, dims.path, dims.state, &dims.host, pair, calibrated.clone())
        };
        let judged = self.record(&start, raw, &expect)?;
        Ok(match ended {
            Some(ended) => Err(ended),
            None => Ok(judged),
        })
    }

    fn record(&mut self, start: &StartRow, raw: Raw, expect: &Expect) -> Result<Judged, String> {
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
        Ok(judged)
    }
}

fn line<T: serde::Serialize>(row: &T) -> Result<Value, String> {
    serde_json::to_value(row).map_err(|error| error.to_string())
}
