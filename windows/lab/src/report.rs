//! Turns raw attempts into the per-cell numbers and verdicts.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;

use crate::calibration::{SelfTest, SentinelKind};
use crate::clock;
use crate::ingest::{Attempt, CellKey, Counts, Intake};
use crate::judge::{Calibrated, Expect, hkl_on_target, judge, off_target};
use crate::model::{CallResult, Judged, OffTarget, Path, StartRow, StateResult, TextResult};
use crate::protocol::{Cell, Protocol, Tier};
use crate::stats::{self, Clustering};

/// Fewer attempts than this never read as "not detected".
pub const MIN_N: u32 = 30;

#[derive(Clone, Debug)]
pub struct Outcome {
    pub attempt: String,
    pub batch: String,
    pub at_ms: i64,
    pub boot_ms: i64,
    pub judged: Judged,
    pub off_target: Option<OffTarget>,
    pub hkl_on_target: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Detected,
    NotDetected,
    Unmeasurable,
}

#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    pub schema: u32,
    pub protocols: Vec<u32>,
    pub unattributed_bad_lines: Vec<String>,
    pub cells: Vec<CellSummary>,
    pub attempts: Vec<AttemptSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AttemptSummary {
    pub attempt: String,
    pub protocol: u32,
    pub cell: String,
    #[serde(flatten)]
    pub judged: Judged,
}

#[derive(Clone, Debug, Serialize)]
pub struct CellSummary {
    pub protocol: u32,
    pub cell: String,
    pub tier: Tier,
    pub path: Path,
    pub host: String,
    pub source: String,
    pub target: String,
    pub start: String,
    pub interval_ms: u32,
    pub launched: u32,
    pub interrupted: u32,
    pub bad_lines: u32,
    pub text: BTreeMap<String, u32>,
    /// Attempts whose text could be judged at all.
    pub decidable: u32,
    /// Decidable attempts whose switching call was refused.
    pub rejected: u32,
    pub wanted: u32,
    pub short_by: u32,
    pub wide: Scope,
    pub strict: Scope,
    /// Among the wide failures: the state before typing.
    pub wide_by_state: BTreeMap<String, u32>,
    /// Among the wide failures: the thread's HKL already was the target's.
    pub wide_hkl_on_target: u32,
    /// Among decidable attempts: what a state that was not the target looked like.
    pub off_target: BTreeMap<String, u32>,
    /// Text against state, among decidable attempts whose call succeeded.
    pub text_by_state: BTreeMap<String, BTreeMap<String, u32>>,
    pub boots: Vec<BootCount>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BootCount {
    pub boot: String,
    pub decidable: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Scope {
    pub failures: u32,
    pub n: u32,
    pub verdict: Verdict,
    /// Why nothing can be concluded.
    pub reasons: Vec<String>,
    pub longest_run: u32,
    pub clustering: Clustering,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upper_bound: Option<UpperBound>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UpperBound {
    pub percent: String,
    pub note: String,
}

pub fn summarise(
    protocol: &Protocol,
    cell: &Cell,
    counts: Counts,
    outcomes: &[Outcome],
    notes: &[String],
) -> Result<CellSummary, String> {
    let judged = outcomes.len() as u32;
    if counts.ended != judged || counts.launched != judged + counts.interrupted + counts.bad_lines {
        return Err(format!(
            "cell {}: {} launched, but {} judged of {} ended, {} interrupted and {} bad lines",
            cell.id, counts.launched, judged, counts.ended, counts.interrupted, counts.bad_lines
        ));
    }
    let mut ordered = outcomes.iter().collect::<Vec<_>>();
    ordered.sort_by(|a, b| (a.at_ms, &a.attempt).cmp(&(b.at_ms, &b.attempt)));

    let count = |text: TextResult| outcomes.iter().filter(|row| row.judged.text == text).count() as u32;
    let text = TextResult::ALL.map(|result| (name_of(&result), count(result))).into_iter().collect();
    let decidable = ordered.iter().copied().filter(|row| row.judged.text.decidable()).collect::<Vec<_>>();
    let rejected = decidable.iter().filter(|row| row.judged.call == CallResult::Rejected).count() as u32;

    let accepted = decidable.iter().copied().filter(|row| row.judged.call == CallResult::Ok).collect::<Vec<_>>();
    let wide = accepted.iter().copied().filter(|row| row.judged.text.names_a_language()).collect::<Vec<_>>();
    let strict = wide.iter().copied().filter(|row| row.judged.state == StateResult::Target).collect::<Vec<_>>();
    let wide_failures = wide.iter().copied().filter(|row| failed(row)).collect::<Vec<_>>();
    let by_state = tally(
        [StateResult::Target, StateResult::NotTarget, StateResult::Partial],
        wide_failures.iter().map(|row| row.judged.state),
    );

    let lost = counts.interrupted
        + counts.bad_lines
        + [TextResult::Invalid, TextResult::Undecided, TextResult::Empty, TextResult::Other]
            .map(count)
            .iter()
            .sum::<u32>();
    let mut blockers = Vec::new();
    if counts.launched == 0 {
        blockers.push("no_data");
    } else if lost * 5 > counts.launched {
        blockers.push("too_many_lost");
    }
    let unread = if by_state["partial"] > 0 { Some("wide_failure_with_unread_state") } else { None };
    let strict_blockers = blockers.iter().copied().chain(unread).collect::<Vec<_>>();

    let mut text_by_state = BTreeMap::new();
    for result in TextResult::ALL.into_iter().filter(|result| result.decidable()) {
        let states = accepted.iter().filter(|row| row.judged.text == result).map(|row| row.judged.state);
        text_by_state.insert(
            name_of(&result),
            tally([StateResult::Target, StateResult::NotTarget, StateResult::Partial], states),
        );
    }

    let pair = &protocol.pairs[&cell.pair];
    Ok(CellSummary {
        protocol: protocol.version,
        cell: cell.id.clone(),
        tier: cell.tier,
        path: cell.path,
        host: cell.host.clone(),
        source: pair.source.clone(),
        target: pair.target.clone(),
        start: cell.start.name().into(),
        interval_ms: cell.interval_ms,
        launched: counts.launched,
        interrupted: counts.interrupted,
        bad_lines: counts.bad_lines,
        text,
        decidable: decidable.len() as u32,
        rejected,
        wanted: cell.n,
        short_by: cell.n.saturating_sub(decidable.len() as u32),
        wide: scope(&wide, &blockers, protocol),
        strict: scope(&strict, &strict_blockers, protocol),
        wide_hkl_on_target: wide_failures.iter().filter(|row| row.hkl_on_target).count() as u32,
        wide_by_state: by_state,
        off_target: tally(
            [OffTarget::Old, OffTarget::Third, OffTarget::Mode],
            decidable.iter().filter_map(|row| row.off_target),
        ),
        text_by_state,
        boots: boots(&decidable),
        notes: notes.to_vec(),
    })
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

fn scope(rows: &[&Outcome], blockers: &[&str], protocol: &Protocol) -> Scope {
    let n = rows.len() as u32;
    let failures = rows.iter().filter(|row| failed(row)).count() as u32;
    let mut reasons = Vec::new();
    let verdict = if failures > 0 {
        Verdict::Detected
    } else {
        reasons.extend(blockers.iter().map(|reason| reason.to_string()));
        if n < MIN_N && !blockers.contains(&"no_data") {
            reasons.push("n_below_30".into());
        }
        if reasons.is_empty() { Verdict::NotDetected } else { Verdict::Unmeasurable }
    };
    let order = rows.iter().map(|row| failed(row)).collect::<Vec<_>>();
    // Attempts of different batches are not one after another.
    let longest_run = rows
        .chunk_by(|a, b| a.batch == b.batch)
        .map(|batch| stats::longest_run(&batch.iter().map(|row| failed(row)).collect::<Vec<_>>()))
        .max()
        .unwrap_or(0);
    let bound = &protocol.bound;
    let full_boots = boots(rows).iter().filter(|boot| boot.decidable >= bound.per_boot).count() as u32;
    let bounded = verdict == Verdict::NotDetected && n >= bound.min_n && full_boots >= bound.min_boots;
    Scope {
        failures,
        n,
        verdict,
        reasons,
        longest_run,
        clustering: stats::clustering(&order),
        upper_bound: bounded.then(|| UpperBound {
            percent: stats::upper_bound_zero_failures(n),
            note: "assumes that attempts are independent of each other".into(),
        }),
    }
}

fn boots(rows: &[&Outcome]) -> Vec<BootCount> {
    let mut times = rows.iter().map(|row| row.boot_ms).collect::<Vec<_>>();
    times.sort_unstable();
    let mut counts: Vec<(i64, u32)> = Vec::new();
    for time in times {
        match counts.last_mut() {
            Some((boot, count)) if time - *boot <= clock::SAME_BOOT_MS => *count += 1,
            _ => counts.push((time, 1)),
        }
    }
    counts
        .into_iter()
        .map(|(boot, decidable)| BootCount { boot: clock::format_ms(boot), decidable })
        .collect()
}

pub fn build(
    protocols: &[Protocol],
    intake: &Intake,
    selftests: &[SelfTest],
) -> Result<Summary, Vec<String>> {
    let mut errors = Vec::new();
    let mut outcomes: BTreeMap<CellKey, Vec<Outcome>> = BTreeMap::new();
    let mut attempts = Vec::new();
    let mut seen = BTreeSet::new();
    for attempt in &intake.attempts {
        let id = &attempt.start.attempt;
        if !seen.insert(id) {
            errors.push(format!("{id}: the attempt id is used twice"));
            continue;
        }
        match judge_attempt(protocols, selftests, attempt) {
            Ok(outcome) => {
                attempts.push(AttemptSummary {
                    attempt: id.clone(),
                    protocol: attempt.start.protocol,
                    cell: attempt.start.cell.clone(),
                    judged: outcome.judged,
                });
                let cell = (attempt.start.protocol, attempt.start.cell.clone());
                outcomes.entry(cell).or_default().push(outcome);
            }
            Err(error) => errors.push(format!("{id}: {error}")),
        }
    }

    let known = |key: &CellKey| {
        protocols.iter().any(|protocol| protocol.version == key.0 && protocol.cell(&key.1).is_some())
    };
    for key in intake.counts.keys().chain(intake.notes.keys()).filter(|key| !known(key)) {
        errors.push(format!("protocol {} has no cell {}", key.0, key.1));
    }
    let mut cells = Vec::new();
    // Rows that were refused above would only show up again as numbers that do not add up.
    if errors.is_empty() {
        for (protocol, cell) in
            protocols.iter().flat_map(|protocol| protocol.cells.iter().map(move |cell| (protocol, cell)))
        {
            let key = (protocol.version, cell.id.clone());
            let counts = intake.counts.get(&key).copied().unwrap_or_default();
            let rows = outcomes.get(&key).map(Vec::as_slice).unwrap_or_default();
            let notes = intake.notes.get(&key).map(Vec::as_slice).unwrap_or_default();
            match summarise(protocol, cell, counts, rows, notes) {
                Ok(summary) => cells.push(summary),
                Err(error) => errors.push(error),
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    attempts.sort_by(|a, b| a.attempt.cmp(&b.attempt));
    Ok(Summary {
        schema: 1,
        protocols: protocols.iter().map(|protocol| protocol.version).collect(),
        unattributed_bad_lines: intake.unattributed.clone(),
        cells,
        attempts,
    })
}

/// Judges the raw fields again. The verdict stored with them has to be the same one.
fn judge_attempt(
    protocols: &[Protocol],
    selftests: &[SelfTest],
    attempt: &Attempt,
) -> Result<Outcome, String> {
    let start = &attempt.start;
    let protocol = protocols
        .iter()
        .find(|protocol| protocol.version == start.protocol)
        .ok_or_else(|| format!("protocol {} was not given", start.protocol))?;
    let cell = protocol.cell(&start.cell).ok_or_else(|| format!("no cell {}", start.cell))?;
    let same_cell = cell.path == start.path
        && cell.host == start.host
        && cell.pair == start.pair
        && cell.start.name() == start.start
        && cell.interval_ms == start.interval_ms
        && attempt.end_cell == (start.protocol, start.cell.clone());
    if !same_cell {
        return Err(format!("it is not what cell {} of the protocol says", start.cell));
    }
    let at_ms = clock::parse_ms(&start.at).ok_or("the start time cannot be read")?;
    let boot_ms = clock::parse_ms(&start.boot).ok_or("the boot time cannot be read")?;

    let calibrated = calibrated_before(protocol, selftests, start, at_ms)?;
    let expect = Expect::new(protocol, cell.path, cell.start, &protocol.pairs[&cell.pair], calibrated);
    let judged = judge(&attempt.raw, &expect);
    if attempt.stored != Some(judged) {
        return Err(format!("the raw fields give {judged:?}, the stored verdict is {:?}", attempt.stored));
    }
    Ok(Outcome {
        attempt: start.attempt.clone(),
        batch: start.batch.clone(),
        at_ms,
        boot_ms,
        judged,
        off_target: off_target(&attempt.raw, &expect),
        hkl_on_target: hkl_on_target(&attempt.raw, &expect),
    })
}

/// The newest self test of this exe that passed for this host and pair before the attempt began.
pub fn calibrated_before(
    protocol: &Protocol,
    selftests: &[SelfTest],
    start: &StartRow,
    at_ms: i64,
) -> Result<Calibrated, String> {
    let earlier = |finished: &str| clock::parse_ms(finished).filter(|finished| *finished < at_ms);
    let runs = || {
        selftests
            .iter()
            .filter(|test| test.exe_sha256.eq_ignore_ascii_case(&start.exe_sha256))
            .flat_map(|test| &test.runs)
    };

    let mut sentinels: BTreeMap<(&str, SentinelKind), (i64, bool)> = BTreeMap::new();
    for sentinel in runs().flat_map(|run| &run.sentinels) {
        let Some(finished) = earlier(&sentinel.finished) else { continue };
        let newest = sentinels.entry((&sentinel.host, sentinel.kind)).or_insert((finished, false));
        if finished >= newest.0 {
            *newest = (finished, sentinel.passed());
        }
    }
    if let Some(((host, kind), _)) = sentinels.iter().find(|(_, (_, passed))| !passed) {
        return Err(format!("the {kind:?} focus test failed in {host}; nothing may be measured with this exe"));
    }
    for kind in [SentinelKind::OtherWindow, SentinelKind::SameApp] {
        if !sentinels.contains_key(&(start.host.as_str(), kind)) {
            return Err(format!("no {kind:?} focus test passed in {} beforehand", start.host));
        }
    }

    let mut newest: Option<(i64, Calibrated)> = None;
    let mut why = "no self test of this exe, host and pair finished beforehand".to_string();
    for calibration in runs().flat_map(|run| &run.calibrations) {
        if calibration.host != start.host || calibration.pair != start.pair {
            continue;
        }
        let Some(finished) = earlier(&calibration.finished) else { continue };
        match calibration.evaluate(protocol) {
            Ok(calibrated) => {
                if newest.as_ref().is_none_or(|(time, _)| finished >= *time) {
                    newest = Some((finished, calibrated));
                }
            }
            Err(error) => why = error,
        }
    }
    newest.map(|(_, calibrated)| calibrated).ok_or(why)
}
