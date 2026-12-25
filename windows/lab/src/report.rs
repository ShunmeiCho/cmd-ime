//! Turns raw attempts into the per-cell numbers and conclusions.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::calibration::{SelfTest, calibrated};
use crate::clock::Stamp;
use crate::ingest::{Attempt, CellKey, Counts, Intake, NoReboot, key_of};
use crate::judge::{Expect, hkl_on_target, judge, off_target};
use crate::model::{CallResult, Dims, Judged, OffTarget, StateResult, TextResult};
use crate::protocol::{Cell, Protocol, readback};
use crate::stats::{self, Clustering};

/// Fewer attempts than this never read as "not detected".
pub const MIN_N: u32 = 30;

pub const DETECTED: &str = "测到了";

#[derive(Clone, Debug)]
pub struct Outcome {
    pub attempt: String,
    pub time: Stamp,
    pub boot: Stamp,
    pub judged: Judged,
    pub off_target: Option<OffTarget>,
    pub hkl_on_target: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    pub version: String,
    /// Where the attempts were made; none were when it is absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    pub unattributed_bad_lines: Vec<String>,
    /// How many cells were tested for clustered failures. One in twenty of those without any pattern
    /// would still be called clustered.
    pub wide_clusters_tested: u32,
    pub strict_clusters_tested: u32,
    pub cells: Vec<CellSummary>,
    pub attempts: Vec<AttemptSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AttemptSummary {
    pub id: String,
    pub version: String,
    pub cell: String,
    pub typing: TextResult,
    pub call: CallResult,
    pub state: StateResult,
}

#[derive(Clone, Debug, Serialize)]
pub struct CellSummary {
    #[serde(flatten)]
    pub cell: Dims,
    pub direction: String,
    pub started: u32,
    pub interrupted: u32,
    pub bad: u32,
    /// Attempts per result of the text.
    #[serde(flatten)]
    pub typing: BTreeMap<String, u32>,
    /// Attempts whose text could be judged at all.
    pub decidable: u32,
    /// Attempts whose switching call was refused, whatever the text.
    pub rejected: u32,
    pub wide_n: u32,
    pub wide_fail: u32,
    pub wide_longest: u32,
    pub wide_conclusion: String,
    pub strict_n: u32,
    pub strict_fail: u32,
    pub strict_longest: u32,
    pub strict_conclusion: String,
    /// Among the wide failures: the state before typing.
    pub wide_by_state: BTreeMap<String, u32>,
    /// Among the wide failures: the thread's HKL already was the target's.
    pub wide_hkl_target: u32,
    /// Decidable attempts still wanted, and why they are missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortfall: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boot_shortfall: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_reboot: Option<NoReboot>,
    pub boots: Vec<BootCount>,
    /// Invalid and undecided attempts in a row at the end.
    pub bad_in_a_row: u32,
    /// Among decidable attempts: what a state that was not the target looked like.
    pub off_target: BTreeMap<String, u32>,
    /// Text against state, among decidable attempts whose call succeeded.
    pub typing_by_state: BTreeMap<String, BTreeMap<String, u32>>,
    pub wide_clusters: Clustering,
    pub strict_clusters: Clustering,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wide_upper_bound: Option<UpperBound>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strict_upper_bound: Option<UpperBound>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BootCount {
    pub boot: Stamp,
    pub decidable: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UpperBound {
    pub percent: String,
    pub note: String,
}

/// Everything the raw files hold about one cell.
#[derive(Clone, Copy, Debug, Default)]
pub struct Collected<'a> {
    pub counts: Counts,
    pub outcomes: &'a [Outcome],
    pub lost: &'a [Stamp],
    pub notes: &'a [String],
    pub no_reboot: Option<&'a NoReboot>,
}

pub fn summarise(protocol: &Protocol, cell: &Cell, collected: Collected) -> Result<CellSummary, String> {
    let Collected { counts, outcomes, lost, notes, no_reboot } = collected;
    let judged = outcomes.len() as u32;
    if counts.ended != judged || counts.started != judged + counts.interrupted + counts.bad {
        return Err(format!(
            "cell {}: {} started, but {} judged of {} ended, {} interrupted and {} bad lines",
            cell.dims.id, counts.started, judged, counts.ended, counts.interrupted, counts.bad
        ));
    }
    let mut ordered = outcomes.iter().collect::<Vec<_>>();
    ordered.sort_by(|a, b| (a.time, &a.attempt).cmp(&(b.time, &b.attempt)));

    let count = |text: TextResult| outcomes.iter().filter(|row| row.judged.text == text).count() as u32;
    let typing = TextResult::ALL.map(|result| (name_of(&result), count(result))).into_iter().collect();
    let decidable = ordered.iter().copied().filter(|row| row.judged.text.decidable()).collect::<Vec<_>>();
    let accepted = decidable.iter().copied().filter(|row| row.judged.call == CallResult::Ok).collect::<Vec<_>>();
    let wide = accepted.iter().copied().filter(|row| row.judged.text.names_a_language()).collect::<Vec<_>>();
    let strict = wide.iter().copied().filter(|row| row.judged.state == StateResult::Target).collect::<Vec<_>>();
    let wide_failures = wide.iter().copied().filter(|row| failed(row)).collect::<Vec<_>>();
    let unread = |rows: &[&Outcome]| rows.iter().any(|row| row.judged.state == StateResult::Partial);

    let losses = counts.interrupted
        + counts.bad
        + [TextResult::Invalid, TextResult::Undecided, TextResult::Empty, TextResult::Other]
            .map(count)
            .iter()
            .sum::<u32>();
    let blocked =
        if counts.started == 0 { Some("no_data") } else { (losses * 5 > counts.started).then_some("too_many_lost") };
    let state_unread = unread(&wide_failures) || (strict.len() < MIN_N as usize && unread(&wide));
    let strict_blocked = blocked.or(state_unread.then_some("读不全"));

    let states = [StateResult::Target, StateResult::NotTarget, StateResult::Partial];
    let typing_by_state = TextResult::ALL.into_iter().filter(|result| result.decidable()).map(|result| {
        let rows = accepted.iter().filter(|row| row.judged.text == result);
        (name_of(&result), tally(states, rows.map(|row| row.judged.state)))
    });

    let boots = boots(&decidable);
    let expanded = protocol.expands(cell, !wide_failures.is_empty());
    let wanted = if expanded { protocol.expand.n } else { cell.n };
    let shortfall = wanted.saturating_sub(decidable.len() as u32);
    let full_boots = boots.iter().filter(|boot| boot.decidable >= protocol.expand.per_boot).count() as u32;
    let boot_shortfall = protocol.expand.min_boots.saturating_sub(full_boots);
    let short_of_boots = expanded && !decidable.is_empty() && boot_shortfall > 0;
    let short = shortfall > 0 || (short_of_boots && no_reboot.is_none());
    let bad_in_a_row = bad_in_a_row(&ordered, lost);
    let mut reasons = notes.to_vec();
    // The run may have ended with the attempt that made it too many, before it could say so.
    if bad_in_a_row >= protocol.stop_after_bad && !notes.iter().any(|note| note.contains(GIVEN_UP)) {
        reasons.push(given_up(bad_in_a_row));
    }
    let reason = if reasons.is_empty() { "not collected yet".to_string() } else { reasons.join("; ") };

    let row = |rows: &[&Outcome], blocked: Option<&str>| Scope::new(rows, blocked, protocol);
    let (in_wide, in_strict) = (row(&wide, blocked), row(&strict, strict_blocked));
    Ok(CellSummary {
        cell: cell.dims.clone(),
        direction: cell.direction.clone(),
        started: counts.started,
        interrupted: counts.interrupted,
        bad: counts.bad,
        typing,
        decidable: decidable.len() as u32,
        rejected: outcomes.iter().filter(|row| row.judged.call == CallResult::Rejected).count() as u32,
        wide_n: in_wide.n,
        wide_fail: in_wide.failures,
        wide_longest: in_wide.longest,
        wide_conclusion: in_wide.conclusion,
        strict_n: in_strict.n,
        strict_fail: in_strict.failures,
        strict_longest: in_strict.longest,
        strict_conclusion: in_strict.conclusion,
        wide_by_state: tally(states, wide_failures.iter().map(|row| row.judged.state)),
        wide_hkl_target: wide_failures.iter().filter(|row| row.hkl_on_target).count() as u32,
        shortfall: (shortfall > 0).then_some(shortfall),
        boot_shortfall: (short_of_boots && no_reboot.is_none()).then_some(boot_shortfall),
        reason: short.then_some(reason),
        no_reboot: no_reboot.filter(|_| short_of_boots).cloned(),
        boots,
        bad_in_a_row,
        off_target: tally(
            [OffTarget::Old, OffTarget::Third, OffTarget::Mode],
            decidable.iter().filter_map(|row| row.off_target),
        ),
        typing_by_state: typing_by_state.collect(),
        wide_clusters: in_wide.clusters,
        strict_clusters: in_strict.clusters,
        wide_upper_bound: in_wide.upper_bound,
        strict_upper_bound: in_strict.upper_bound,
        notes: notes.to_vec(),
    })
}

const GIVEN_UP: &str = "invalid or undecided attempts in a row";

/// Why a cell gets no more attempts.
pub fn given_up(bad_in_a_row: u32) -> String {
    format!("stopped after {bad_in_a_row} {GIVEN_UP}")
}

fn failed(row: &Outcome) -> bool {
    row.judged.text == TextResult::Old
}

/// The name a value has in the JSON.
fn name_of<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        other => unreachable!("only plain enum values are named: {other:?}"),
    }
}

fn tally<T, const N: usize>(all: [T; N], seen: impl Iterator<Item = T>) -> BTreeMap<String, u32>
where
    T: Serialize,
{
    let mut counts = all.iter().map(|value| (name_of(value), 0)).collect::<BTreeMap<_, _>>();
    for value in seen {
        *counts.entry(name_of(&value)).or_default() += 1;
    }
    counts
}

/// The wide or the strict half of a cell.
struct Scope {
    n: u32,
    failures: u32,
    longest: u32,
    conclusion: String,
    clusters: Clustering,
    upper_bound: Option<UpperBound>,
}

impl Scope {
    fn new(rows: &[&Outcome], blocked: Option<&str>, protocol: &Protocol) -> Scope {
        let n = rows.len() as u32;
        let order = rows.iter().map(|row| failed(row)).collect::<Vec<_>>();
        let failures = order.iter().filter(|failed| **failed).count() as u32;
        let why_not = blocked.or((n < MIN_N).then_some("n_below_30"));
        let conclusion = match why_not {
            _ if failures > 0 => DETECTED.to_string(),
            Some(reason) => format!("测不了，{reason}"),
            None => format!("没测到，{n} 次"),
        };
        let bound = &protocol.bound;
        let full_boots = boots(rows).iter().filter(|boot| boot.decidable >= bound.per_boot).count() as u32;
        let bounded = failures == 0 && why_not.is_none() && n >= bound.min_n && full_boots >= bound.min_boots;
        Scope {
            n,
            failures,
            longest: stats::longest_run(&order),
            conclusion,
            clusters: stats::clustering(&order),
            upper_bound: bounded.then(|| UpperBound {
                percent: stats::upper_bound_zero_failures(n),
                note: "assumes that attempts are independent of each other".into(),
            }),
        }
    }
}

fn boots(rows: &[&Outcome]) -> Vec<BootCount> {
    let mut times = rows.iter().map(|row| row.boot).collect::<Vec<_>>();
    times.sort_unstable();
    let mut counts: Vec<BootCount> = Vec::new();
    for boot in times {
        match counts.last_mut() {
            Some(last) if boot.same_boot(last.boot) => last.decidable += 1,
            _ => counts.push(BootCount { boot, decidable: 1 }),
        }
    }
    counts
}

/// An attempt without an end line says nothing about the cell, so it ends the row.
fn bad_in_a_row(ordered: &[&Outcome], lost: &[Stamp]) -> u32 {
    let last_lost = lost.iter().max();
    let after = ordered.iter().rev().take_while(|row| last_lost.is_none_or(|lost| row.time > *lost));
    after.take_while(|row| !row.judged.text.decidable()).count() as u32
}

pub fn build(protocol: &Protocol, intake: &Intake, selftests: &[SelfTest]) -> Result<Summary, Vec<String>> {
    let mut errors = intake.errors.clone();
    let mut outcomes: BTreeMap<CellKey, Vec<Outcome>> = BTreeMap::new();
    let mut attempts = Vec::new();
    for attempt in &intake.attempts {
        let start = &attempt.start;
        match judge_attempt(protocol, selftests, attempt, intake.verdict_optional) {
            Ok(outcome) => {
                attempts.push(AttemptSummary {
                    id: start.attempt.clone(),
                    version: start.cell.version.clone(),
                    cell: start.cell.id.clone(),
                    typing: outcome.judged.text,
                    call: outcome.judged.call,
                    state: outcome.judged.state,
                });
                outcomes.entry(key_of(&start.cell)).or_default().push(outcome);
            }
            Err(error) => errors.push(format!("{}: {error}", start.attempt)),
        }
    }
    // A remark about a version that nothing was measured with explains nothing here.
    let known = |key: &&CellKey| protocol.version(&key.0).is_some();
    for (version, id) in intake.counts.keys().chain(intake.notes.keys().filter(known)) {
        if protocol.version(version).and_then(|protocol| protocol.cell(id)).is_none() {
            errors.push(format!("protocol {version} has no cell {id}"));
        }
    }

    if intake.machines.len() > 1 {
        let machines = intake.machines.iter().map(String::as_str).collect::<Vec<_>>();
        errors.push(format!("the attempts are from more than one machine: {}", machines.join(", ")));
    }

    let mut cells: Vec<CellSummary> = Vec::new();
    // Rows that were refused above would only show up again as numbers that do not add up.
    if errors.is_empty() {
        let has_data = |version: &str| intake.counts.keys().any(|(used, _)| used == version);
        let earlier = protocol.earlier.iter().filter(|protocol| has_data(&protocol.version));
        for protocol in earlier.chain([protocol]) {
            for cell in &protocol.cells {
                let key = key_of(&cell.dims);
                let collected = Collected {
                    counts: intake.counts.get(&key).copied().unwrap_or_default(),
                    outcomes: outcomes.get(&key).map(Vec::as_slice).unwrap_or_default(),
                    lost: intake.lost.get(&key).map(Vec::as_slice).unwrap_or_default(),
                    notes: intake.notes.get(&key).map(Vec::as_slice).unwrap_or_default(),
                    no_reboot: intake.no_reboot.as_ref(),
                };
                match summarise(protocol, cell, collected) {
                    Ok(summary) => cells.push(summary),
                    Err(error) => errors.push(error),
                }
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    attempts.sort_by(|a, b| a.id.cmp(&b.id));
    let tested = |clusters: fn(&CellSummary) -> &Clustering| {
        cells.iter().filter(|cell| clusters(cell).chance.is_some()).count() as u32
    };
    Ok(Summary {
        version: protocol.version.clone(),
        machine: intake.machines.first().cloned(),
        unattributed_bad_lines: intake.unattributed.clone(),
        wide_clusters_tested: tested(|cell| &cell.wide_clusters),
        strict_clusters_tested: tested(|cell| &cell.strict_clusters),
        cells,
        attempts,
    })
}

/// Judges the raw fields again. The verdict stored with them has to be the same one.
fn judge_attempt(
    protocol: &Protocol,
    selftests: &[SelfTest],
    attempt: &Attempt,
    verdict_optional: bool,
) -> Result<Outcome, String> {
    let Attempt { start, end } = attempt;
    let dims = &start.cell;
    let protocol = protocol.version(&dims.version).ok_or_else(|| format!("no protocol {}", dims.version))?;
    let cell = protocol.cell(&dims.id).ok_or_else(|| format!("no cell {}", dims.id))?;
    let pair = protocol.pair_of(cell);
    let as_planned = cell.dims == *dims
        && (&end.version, &end.id) == (&dims.version, &dims.id)
        && start.target_kind == protocol.sources[&dims.target].kind
        && start.probe == pair.probe()
        && start.readback == readback(&dims.host);
    if !as_planned {
        return Err(format!("it is not what cell {} of the protocol says", dims.id));
    }
    if end.time < start.time {
        return Err("it ended before it started".into());
    }
    let ends = (dims.host.as_str(), dims.source.as_str(), dims.target.as_str());
    let (_, calibrated) =
        calibrated(protocol, selftests, (&start.machine, &start.lab), ends, Some(&start.calibration), start.time)?;
    let expect = Expect {
        interactive: start.interactive,
        ..Expect::new(protocol, dims.path, dims.state, &dims.host, pair, calibrated)
    };
    let judged = judge(&end.raw, &expect);
    if !end.stores(&judged) && !(verdict_optional && end.stores_nothing()) {
        return Err(format!("the raw fields give {judged:?}, and another verdict is stored"));
    }
    Ok(Outcome {
        attempt: start.attempt.clone(),
        time: start.time,
        boot: start.boot,
        judged,
        off_target: off_target(&end.raw, &expect),
        hkl_on_target: hkl_on_target(&end.raw, &expect),
    })
}
