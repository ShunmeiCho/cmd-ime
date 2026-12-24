//! The self test's record, and whether a host and pair may be measured on the strength of it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::clock::Stamp;
use crate::judge::{Calibrated, Expect, judge, normalise, settled_text};
use crate::model::{CallResult, Judged, Path, Raw, Reading, SourceKind, Start, TextResult, UNREAD, known, reading};
use crate::protocol::{OWN, Pair, Protocol, readback};

/// Attempts in each of the two required groups.
pub const GROUP: usize = 10;
/// Attempts in the groups that only teach something.
pub const SMALL_GROUP: usize = 3;

/// Exit code of a run that stopped because the focus left its test document.
pub const EXIT_FOCUS: i32 = 3;

/// One file per exe, named after the first eight digits of its SHA-256.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SelfTest {
    pub machine: String,
    /// SHA-256 of the exe.
    pub lab: String,
    pub interactive: bool,
    /// Made where nothing may be measured, for example elevated on a build machine.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trial: bool,
    pub sentinels: Vec<Sentinel>,
    pub calibrations: Vec<Calibration>,
}

/// Another window took the focus in the middle of a run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sentinel {
    pub host: String,
    pub kind: SentinelKind,
    pub time: Stamp,
    /// Exit code of the run that was interrupted.
    pub exit: i32,
    /// It noticed by itself, rather than being ended.
    pub stopped: bool,
    /// Probe keys it had pressed when it stopped, out of how many.
    pub keys_pressed: u32,
    pub keys_planned: u32,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SentinelKind {
    /// A window of another process.
    #[serde(rename = "other-window")]
    OtherWindow,
    /// Another window or tab of the program under test.
    #[serde(rename = "same-app")]
    SameApp,
}

impl Sentinel {
    /// The run stopped halfway through the probe, on its own, and the window kept its text.
    pub fn passed(&self) -> bool {
        self.stopped
            && self.exit == EXIT_FOCUS
            && (1..self.keys_planned).contains(&self.keys_pressed)
            && !self.before.is_empty()
            && self.before == self.after
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Calibration {
    pub id: String,
    pub host: String,
    pub source: String,
    pub target: String,
    /// The keys, the expectations and the way of reading; changing one of them needs a new self test.
    pub probe: String,
    pub readback: String,
    pub expected_source: String,
    pub expected_target: String,
    pub target_values: Reading,
    /// The tool claims a switch and makes none.
    pub unswitched: Group,
    /// The target was selected beforehand.
    pub preset: Group,
    /// The preset target, typed without the first key of the probe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub without_first_key: Option<Group>,
    /// The preset target in its internal latin mode, to see whether the mode reading notices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latin_mode: Option<Group>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Group {
    pub completed: Stamp,
    pub trials: Vec<TrialRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrialRow {
    pub typing: TextResult,
    /// It counts towards the wide N: the call succeeded and the text names a language.
    pub wide: bool,
    #[serde(flatten)]
    pub raw: Raw,
}

fn counts_as_wide(judged: &Judged) -> bool {
    judged.call == CallResult::Ok && judged.text.names_a_language()
}

/// All groups are judged alike, the one in the internal latin mode included: the baseline was typed,
/// and no state is known yet to compare with.
fn group_expect<'a>(protocol: &'a Protocol, path: Path, pair: &'a Pair) -> Expect<'a> {
    Expect::new(protocol, path, Start::Typed, pair, Calibrated::default())
}

impl Group {
    pub fn new(protocol: &Protocol, path: Path, pair: &Pair, raws: Vec<Raw>) -> Group {
        let expect = group_expect(protocol, path, pair);
        let trials = raws.into_iter().map(|raw| {
            let judged = judge(&raw, &expect);
            TrialRow { typing: judged.text, wide: counts_as_wide(&judged), raw }
        });
        Group { trials: trials.collect(), completed: Stamp::now() }
    }

    /// Every attempt judged again from its raw fields.
    fn judged(&self, protocol: &Protocol, path: Path, pair: &Pair) -> Result<Vec<Judged>, String> {
        let expect = group_expect(protocol, path, pair);
        let judged = self.trials.iter().map(|trial| (trial, judge(&trial.raw, &expect)));
        let judged = judged.map(|(trial, judged)| {
            let same = trial.typing == judged.text && trial.wide == counts_as_wide(&judged);
            same.then_some(judged).ok_or("the raw fields of a trial give another verdict than the stored one")
        });
        Ok(judged.collect::<Result<_, _>>()?)
    }
}

impl Calibration {
    /// What this self test established, or why the pair may not be measured in this host.
    pub fn evaluate(&self, protocol: &Protocol) -> Result<Calibrated, String> {
        let pair = protocol.pair(&self.source, &self.target).ok_or("the protocol has no such pair")?;
        let same = self.probe == pair.probe()
            && self.readback == readback(&self.host)
            && self.expected_source == pair.expected_source
            && self.expected_target == pair.expected_target;
        if !same {
            return Err("the self test typed another probe or read it another way".into());
        }
        let unswitched = self.unswitched.judged(protocol, Path::Pretended, pair)?;
        let old = unswitched.iter().filter(|judged| judged.text == TextResult::Old && counts_as_wide(judged)).count();
        if unswitched.len() != GROUP || old != GROUP {
            return Err(format!("not switched: {old} of {} read as old, {GROUP} wanted", unswitched.len()));
        }
        let preset = self.preset.judged(protocol, Path::Preset, pair)?;
        let correct = preset.iter().filter(|judged| judged.text == TextResult::Correct).count();
        if preset.len() != GROUP || correct != GROUP {
            return Err(format!("preset: {correct} of {} read as correct, {GROUP} wanted", preset.len()));
        }
        let target_state = self.read_target_values(protocol)?;
        if target_state != self.target_values {
            return Err("the stored target values are not what the trials read".into());
        }
        Ok(Calibrated {
            source_state: agreed(&self.unswitched),
            target_state,
            leak_tail: self.leak_tail(protocol, pair),
        })
    }

    /// The state of the target while it typed its own language.
    pub fn read_target_values(&self, protocol: &Protocol) -> Result<Reading, String> {
        let pair = protocol.pair(&self.source, &self.target).ok_or("the protocol has no such pair")?;
        let mut state = agreed(&self.preset);
        if protocol.sources[&pair.target].kind == SourceKind::Tip && !self.mode_reading_works(protocol, pair, &state)? {
            // A reading that stays the same in both modes cannot say which one is active.
            state.insert("mode".into(), UNREAD.into());
        }
        Ok(state)
    }

    fn mode_reading_works(&self, protocol: &Protocol, pair: &Pair, target: &Reading) -> Result<bool, String> {
        let (Some(group), Some(native)) = (&self.latin_mode, known(target, "mode")) else { return Ok(false) };
        let typed_latin =
            group.judged(protocol, Path::Preset, pair)?.iter().all(|judged| judged.text == TextResult::Old);
        let moved = group.trials.iter().all(|trial| {
            let mode = trial.raw.pre.as_ref().and_then(|state| known(state, "mode"));
            mode.is_some_and(|mode| mode != native)
        });
        Ok(!group.trials.is_empty() && typed_latin && moved)
    }

    fn leak_tail(&self, protocol: &Protocol, pair: &Pair) -> Option<String> {
        let leak = pair.leak.as_ref()?;
        if let Some(tail) = &leak.tail {
            return Some(tail.clone());
        }
        let group = self.without_first_key.as_ref()?;
        let tail = settled_text(&group.trials.first()?.raw, &protocol.settle)?;
        let rest = Pair { expected_target: tail.clone(), ..without_first_key(pair) };
        let expect = group_expect(protocol, Path::Preset, &rest);
        let agree = group.trials.iter().all(|trial| judge(&trial.raw, &expect).text == TextResult::Correct);
        let distinct = !tail.is_empty() && !pair.is_expected(&format!("{}{tail}", leak.head));
        (group.trials.len() == SMALL_GROUP && agree && distinct).then_some(tail)
    }
}

/// The probe that shows what follows a leaked key.
pub fn without_first_key(pair: &Pair) -> Pair {
    Pair { keys: pair.keys[1..].to_vec(), leak: None, ..pair.clone() }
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
        if calibration.host != OWN {
            return;
        }
        let groups = [Some(&calibration.unswitched), Some(&calibration.preset), calibration.without_first_key.as_ref()];
        for raw in groups.into_iter().flatten().flat_map(|group| &group.trials).map(|trial| &trial.raw) {
            if raw.committed == Some(true) {
                self.texts.extend(settled_text(raw, &protocol.settle).filter(|text| !text.is_empty()));
            }
            let events = raw.composition.iter().flatten();
            self.while_composing.extend(events.filter_map(|event| event["preedit"].as_str()).map(normalise));
        }
        let pair = protocol.pair(&calibration.source, &calibration.target);
        self.leaked_key = pair.and_then(|pair| pair.leak.as_ref()).map(|leak| leak.head.clone());
    }

    pub fn covers(&self, text: &str) -> bool {
        let known = |text: &str| self.texts.contains(text) && !self.while_composing.contains(text);
        let after_leak = self.leaked_key.as_deref().and_then(|key| text.strip_prefix(key));
        known(text) || after_leak.is_some_and(known)
    }
}

/// Each reading, when every attempt of the group read the same.
pub fn agreed(group: &Group) -> Reading {
    let same = |key: &str| {
        let mut values = group.trials.iter().map(|trial| trial.raw.pre.as_ref().and_then(|state| known(state, key)));
        let first = values.next().flatten()?;
        values.all(|value| value == Some(first)).then(|| first.to_string())
    };
    reading(same("hkl"), same("tsf"), same("mode"))
}

/// The self test an attempt names, when it passed for this exe, host and pair before the attempt.
pub fn calibrated<'a>(
    protocol: &Protocol,
    selftests: &'a [SelfTest],
    lab: &str,
    (host, source, target): (&str, &str, &str),
    id: Option<&str>,
    before: Stamp,
) -> Result<(&'a Calibration, Calibrated), String> {
    let tests =
        || selftests.iter().filter(|test| test.lab.eq_ignore_ascii_case(lab) && !test.trial && test.interactive);
    let sentinels = || tests().flat_map(|test| &test.sentinels).filter(|sentinel| sentinel.time < before);
    if let Some(failed) = sentinels().find(|sentinel| !sentinel.passed()) {
        let (kind, host) = (failed.kind, &failed.host);
        return Err(format!("the {kind:?} focus test failed in {host}; nothing may be measured with this exe"));
    }
    for kind in [SentinelKind::OtherWindow, SentinelKind::SameApp] {
        if !sentinels().any(|sentinel| sentinel.kind == kind && sentinel.host == host) {
            return Err(format!("no {kind:?} focus test passed in {host} beforehand"));
        }
    }
    let mut why = "no self test of this exe, host and pair finished beforehand".to_string();
    let mut found: Option<(&Calibration, Calibrated)> = None;
    for calibration in tests().flat_map(|test| &test.calibrations) {
        let finished = calibration.unswitched.completed.max(calibration.preset.completed);
        let asked = (calibration.host.as_str(), calibration.source.as_str(), calibration.target.as_str())
            == (host, source, target)
            && id.is_none_or(|id| calibration.id == id);
        if !asked || finished >= before {
            continue;
        }
        match calibration.evaluate(protocol) {
            // The last one in the file is the newest.
            Ok(calibrated) => found = Some((calibration, calibrated)),
            Err(error) => why = error,
        }
    }
    found.ok_or(why)
}
