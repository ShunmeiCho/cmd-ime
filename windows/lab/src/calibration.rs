//! The self test's record, and whether a host and pair may be measured on the strength of it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::judge::{Calibrated, Expect, judge, normalise, settled_text};
use crate::model::{CallResult, Path, Raw, StateReading, TextResult};
use crate::protocol::{Pair, Protocol, SourceKind, Start};

/// Attempts in each of the two required groups.
pub const GROUP: usize = 10;
/// Attempts used to learn what the keys after a leaked first key produce.
pub const TAIL_GROUP: usize = 3;

/// Exit code of a run that stopped because the focus left its test document.
pub const EXIT_FOCUS: i32 = 3;

/// One file per exe, named after the first eight digits of its SHA-256.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SelfTest {
    pub schema: u32,
    pub exe_sha256: String,
    pub runs: Vec<SelfRun>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SelfRun {
    pub at: String,
    pub protocol: u32,
    /// Made where nothing may be measured, for example elevated on a build machine.
    #[serde(default)]
    pub trial: bool,
    pub sentinels: Vec<Sentinel>,
    pub calibrations: Vec<Calibration>,
}

/// Another window took the focus in the middle of a run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sentinel {
    pub host: String,
    pub kind: SentinelKind,
    pub finished: String,
    /// Exit code of the run that was interrupted.
    pub exit_code: i32,
    /// Probe keys it had pressed when it stopped, out of how many.
    pub keys_pressed: u32,
    pub keys_planned: u32,
    pub text_before: String,
    pub text_after: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentinelKind {
    /// A window of another program.
    OtherWindow,
    /// Another window or tab of the program under test.
    SameApp,
}

impl Sentinel {
    /// The run stopped halfway through the probe, on its own, and the window kept its text.
    pub fn passed(&self) -> bool {
        self.exit_code == EXIT_FOCUS
            && (1..self.keys_planned).contains(&self.keys_pressed)
            && !self.text_before.is_empty()
            && self.text_before == self.text_after
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Calibration {
    pub host: String,
    pub pair: String,
    /// The probe as it was typed; a pair changed later needs a new self test.
    pub probe: Pair,
    pub finished: String,
    pub not_switched: Vec<Raw>,
    pub held: Vec<Raw>,
    #[serde(default)]
    pub tail: Vec<Raw>,
    /// The target in its internal latin mode, to see whether the mode reading notices.
    #[serde(default)]
    pub latin_mode: Vec<Raw>,
}

impl Calibration {
    /// What this self test established, or why the pair may not be measured in this host.
    pub fn evaluate(&self, protocol: &Protocol) -> Result<Calibrated, String> {
        if protocol.pairs.get(&self.pair) != Some(&self.probe) {
            return Err("the self test typed another probe".into());
        }
        let results = |rows: &[Raw], path, pair: &Pair| {
            let expect = Expect::new(protocol, path, Start::Typed, pair, Calibrated::default());
            rows.iter().map(|row| judge(row, &expect)).collect::<Vec<_>>()
        };
        let pretended = results(&self.not_switched, Path::NotSwitched, &self.probe);
        let seen =
            pretended.iter().filter(|judged| judged.text == TextResult::Old && judged.call == CallResult::Ok).count();
        if pretended.len() != GROUP || seen != GROUP {
            return Err(format!("not switched: {seen} of {} read as old, {GROUP} wanted", pretended.len()));
        }
        let held = results(&self.held, Path::Held, &self.probe);
        let correct = held.iter().filter(|judged| judged.text == TextResult::Correct).count();
        if held.len() != GROUP || correct != GROUP {
            return Err(format!("held: {correct} of {} read as correct, {GROUP} wanted", held.len()));
        }

        let mut target_state = agreed(&self.held);
        let in_latin_mode = results(&self.latin_mode, Path::Held, &self.probe);
        let typed_latin =
            !in_latin_mode.is_empty() && in_latin_mode.iter().all(|judged| judged.text == TextResult::Old);
        let is_tip = protocol.sources[&self.probe.target].kind == SourceKind::Tip;
        if is_tip && !(typed_latin && mode_moved(&self.latin_mode, &target_state)) {
            // A reading that stays the same in both modes cannot say which one is active.
            target_state.mode = None;
        }
        Ok(Calibrated {
            source_state: Some(agreed(&self.not_switched)),
            target_state: Some(target_state),
            leak_tails: self.leak_tails(protocol),
        })
    }

    fn leak_tails(&self, protocol: &Protocol) -> Vec<String> {
        let Some(leak) = &self.probe.leak else { return Vec::new() };
        if let Some(tails) = &leak.tail {
            return tails.clone();
        }
        let Some(tail) = self.tail.first().and_then(|row| settled_text(row, &protocol.settle)) else {
            return Vec::new();
        };
        let rest = Pair {
            keys: self.probe.keys[1..].to_vec(),
            // Whatever this is, it is not the target's text.
            expect_source: self.probe.expect_source.clone(),
            expect_target: vec![tail.clone()],
            leak: None,
            ..self.probe.clone()
        };
        let expect = Expect::new(protocol, Path::Held, Start::Typed, &rest, Calibrated::default());
        let agree = self.tail.iter().all(|row| judge(row, &expect).text == TextResult::Correct);
        let distinct = !tail.is_empty() && !self.probe.is_expected(&format!("{}{tail}", leak.head));
        if self.tail.len() == TAIL_GROUP && agree && distinct { vec![tail] } else { Vec::new() }
    }
}

/// What the tool's own window saw of a pair's texts. Some applications do not say whether a text is
/// still being composed; there a text counts as committed when the own window saw the same keys
/// commit it and never saw it during a composition.
#[derive(Clone, Debug, Default)]
pub struct Committed {
    texts: BTreeSet<String>,
    while_composing: BTreeSet<String>,
    leaked_key: Option<String>,
}

impl Committed {
    pub fn learn(&mut self, calibration: &Calibration, protocol: &Protocol) {
        if calibration.host != "own" {
            return;
        }
        for raw in [&calibration.not_switched, &calibration.held, &calibration.tail].into_iter().flatten() {
            if raw.commit.as_ref().is_some_and(|commit| commit.confirmed) {
                self.texts.extend(settled_text(raw, &protocol.settle).filter(|text| !text.is_empty()));
            }
            let events = raw.composition.iter().flatten();
            self.while_composing.extend(events.filter_map(|event| event["preedit"].as_str()).map(normalise));
        }
        self.leaked_key = calibration.probe.leak.as_ref().map(|leak| leak.head.clone());
    }

    pub fn covers(&self, text: &str) -> bool {
        let known = |text: &str| self.texts.contains(text) && !self.while_composing.contains(text);
        let after_leak = self.leaked_key.as_deref().and_then(|key| text.strip_prefix(key));
        known(text) || after_leak.is_some_and(known)
    }
}

/// Each reading, when every attempt of the group read the same.
fn agreed(rows: &[Raw]) -> StateReading {
    let same = |pick: fn(&StateReading) -> &Option<String>| {
        let mut values = rows.iter().map(|row| row.state_before.as_ref().and_then(|state| pick(state).clone()));
        let first = values.next().flatten()?;
        values.all(|value| value.as_ref() == Some(&first)).then_some(first)
    };
    StateReading {
        hkl: same(|state| &state.hkl),
        tsf: same(|state| &state.tsf),
        mode: same(|state| &state.mode),
        raw: None,
    }
}

fn mode_moved(latin_mode: &[Raw], target: &StateReading) -> bool {
    target.mode.is_some()
        && latin_mode.iter().all(|row| {
            let mode = row.state_before.as_ref().and_then(|state| state.mode.as_ref());
            mode.is_some() && mode != target.mode.as_ref()
        })
}
