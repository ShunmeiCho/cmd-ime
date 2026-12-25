//! Judges one attempt from its raw fields: text, call and state, each exactly one value.
//!
//! The text alone decides whether the switch worked. What the system reported is kept beside it.

use std::ops::RangeInclusive;

use serde_json::Value;

use crate::model::{
    CallResult, FOCUS_LOST, FocusCheck, Judged, OffTarget, PERMISSION_NOT_ABOVE, PERMISSION_TARGET_ABOVE, Path, Raw,
    ReadBack, Reading, SourceKind, Start, StateResult, TextResult, known,
};
use crate::protocol::{Pair, Protocol, Settle, says_committed};

/// Everything the judgement compares an attempt with.
#[derive(Clone, Debug)]
pub struct Expect<'a> {
    pub path: Path,
    pub start: Start,
    /// Somebody could have typed on that desktop.
    pub interactive: bool,
    pub host: &'a str,
    pub pair: &'a Pair,
    pub settle: &'a Settle,
    pub source_kind: SourceKind,
    pub target_kind: SourceKind,
    /// What the baseline keys must have produced on the source.
    pub baseline_text: &'a str,
    pub calibrated: Calibrated,
}

impl<'a> Expect<'a> {
    pub fn new(
        protocol: &'a Protocol,
        path: Path,
        start: Start,
        host: &'a str,
        pair: &'a Pair,
        calibrated: Calibrated,
    ) -> Expect<'a> {
        let source = &protocol.sources[&pair.source];
        Expect {
            path,
            start,
            interactive: true,
            host,
            pair,
            settle: &protocol.settle,
            source_kind: source.kind,
            target_kind: protocol.sources[&pair.target].kind,
            baseline_text: &source.baseline_text,
            calibrated,
        }
    }
}

/// What the self test read while the source and the target were known to be active.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Calibrated {
    pub source_state: Reading,
    pub target_state: Reading,
    /// What the keys after the first one produce on the target.
    pub leak_tail: Option<String>,
}

/// Line ends and no-break spaces differ between hosts and mean the same here.
pub fn normalise(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\u{a0}', " ")
}

pub fn judge(raw: &Raw, expect: &Expect) -> Judged {
    Judged { text: text_result(raw, expect), call: call_result(raw, expect.path), state: state_result(raw, expect) }
}

fn text_result(raw: &Raw, expect: &Expect) -> TextResult {
    if is_invalid(raw, expect) {
        return TextResult::Invalid;
    }
    if !is_complete(raw, expect) {
        return TextResult::Undecided;
    }
    let Some(text) = settled_text(raw, expect.settle) else {
        return TextResult::Undecided;
    };
    if text.is_empty() {
        return TextResult::Empty;
    }
    if raw.committed != Some(true) || !(says_committed(expect.host) || starts_new_line(raw, &text, expect.settle)) {
        return TextResult::Undecided;
    }
    if text == expect.pair.expected_source {
        return TextResult::Old;
    }
    if text == expect.pair.expected_target {
        return TextResult::Correct;
    }
    if is_first_key_leak(&text, expect) { TextResult::FirstKeyLeak } else { TextResult::Other }
}

/// The attempt says nothing about switching. Checked on whatever fields are there, before asking
/// whether any is missing.
fn is_invalid(raw: &Raw, expect: &Expect) -> bool {
    let focus_lost = raw.focus.iter().flatten().any(|check| check.ok == Some(false))
        || raw.composition.as_deref().is_some_and(lost_focus);
    let target_above = raw.permission.as_deref() == Some(PERMISSION_TARGET_ABOVE);
    let not_injected = match (raw.expected_events, raw.injected_events) {
        (Some(expected), Some(injected)) => injected < expected,
        _ => false,
    };
    !expect.interactive || focus_lost || target_above || not_injected || baseline_failed(raw, expect)
}

fn baseline_failed(raw: &Raw, expect: &Expect) -> bool {
    if expect.path == Path::Preset {
        // Nothing is switched and the source is not involved; the probe itself is the proof.
        return false;
    }
    match expect.start {
        Start::Typed | Start::LatinMode => {
            raw.baseline_text.as_deref().is_some_and(|text| normalise(text) != expect.baseline_text)
        }
        // A reading that is not there at all is a missing field and proves no failure.
        Start::Fresh => raw.baseline_state.as_ref().is_some_and(|state| {
            let mut there = required(expect.source_kind).iter().filter(|key| state.contains_key(**key));
            there.any(|key| agree(Some(state), &expect.calibrated.source_state, key) != Some(true))
        }),
    }
}

fn is_complete(raw: &Raw, expect: &Expect) -> bool {
    let asked = |state: &Option<Reading>, kind: SourceKind| {
        state.as_ref().is_some_and(|state| required(kind).iter().all(|key| state.contains_key(*key)))
    };
    let has_baseline = match (expect.path, expect.start) {
        (Path::Preset, _) => true,
        (_, Start::Fresh) => asked(&raw.baseline_state, expect.source_kind),
        _ => raw.baseline_text.is_some(),
    };
    let keys = expect.pair.scan_codes();
    has_baseline
        && raw.permission.as_deref() == Some(PERMISSION_NOT_ABOVE)
        && raw.returns.as_ref().is_some_and(|returns| calls(expect.path).contains(&returns.len()))
        && asked(&raw.pre, expect.target_kind)
        && asked(&raw.post, expect.target_kind)
        && raw.scancodes.as_ref() == Some(&keys)
        && raw.expected_events == Some(2 * keys.len() as u32)
        && raw.injected_events == raw.expected_events
        && raw.submit_time.is_some()
        && raw.focus.as_ref().is_some_and(|checks| !checks.is_empty() && checks.iter().all(FocusCheck::is_complete))
        && raw.reads.is_some()
        && raw.stable == Some(true)
        && raw.committed.is_some()
        && raw.commit_evidence.as_ref().is_some_and(|evidence| !evidence.is_empty())
}

fn is_first_key_leak(text: &str, expect: &Expect) -> bool {
    let Some(leak) = &expect.pair.leak else { return false };
    match (text.strip_prefix(leak.head.as_str()), &expect.calibrated.leak_tail) {
        (Some(rest), Some(tail)) => rest == tail,
        _ => false,
    }
}

/// What the document held after the extra Enter key, and how long after. None unless the whole key was
/// injected, after the last read of the text that counts, and the document could be read then: anything
/// less proves nothing, neither that a line began nor that none did.
fn after_enter(raw: &Raw, settle: &Settle) -> Option<(String, u64)> {
    let (pressed, read) = (raw.enter_time?, raw.after_enter.as_ref()?);
    let settled = reads_in_time(raw, settle)?.last()?.time <= pressed;
    let proves = settled && raw.enter_events == Some(2) && read.ok && pressed <= read.time;
    proves.then(|| (normalise(&read.text), read.time.since(pressed)))
}

/// The Enter key added a line break and nothing else, while there was time. An open composition takes
/// that key for itself.
pub fn starts_new_line(raw: &Raw, text: &str, settle: &Settle) -> bool {
    let limit = u64::from(settle.timeout_ms) * 1000;
    after_enter(raw, settle).is_some_and(|(held, waited)| waited <= limit && held == format!("{text}\n"))
}

/// The Enter key had all its time, and no line began: the input method kept it.
fn keeps_enter(raw: &Raw, settle: &Settle) -> bool {
    let limit = u64::from(settle.timeout_ms) * 1000;
    after_enter(raw, settle).is_some_and(|(held, waited)| waited >= limit && !held.ends_with('\n'))
}

/// Settled text that was found not to be committed, and nothing else about the attempt is in doubt.
pub fn waits_for_commit(raw: &Raw, expect: &Expect) -> bool {
    raw.committed == Some(false)
        && is_complete(raw, expect)
        && settled_text(raw, expect.settle).is_some()
        && (says_committed(expect.host) || keeps_enter(raw, expect.settle))
}

/// Whether the test window noted that it lost the focus. Only the own one tells.
pub fn lost_focus(noted: &[Value]) -> bool {
    noted.iter().any(|event| event["kind"] == FOCUS_LOST)
}

/// The reads up to the first one that came when the time for reading was over. That is the last one that
/// counts, whatever was read after it.
fn reads_in_time<'a>(raw: &'a Raw, settle: &Settle) -> Option<&'a [ReadBack]> {
    let (submitted, reads) = (raw.submit_time?, raw.reads.as_deref()?);
    let limit = u64::from(settle.timeout_ms) * 1000;
    let last = reads.iter().position(|read| read.time.since(submitted) >= limit);
    Some(&reads[..last.map_or(reads.len(), |last| last + 1)])
}

/// The text once it stopped changing: the same in enough reads at the end, over enough time. None
/// while it still changed, or when the last read failed. No text at all may still be on its way until
/// the time for reading is over.
pub fn settled_text(raw: &Raw, settle: &Settle) -> Option<String> {
    let submitted = raw.submit_time?;
    let reads = reads_in_time(raw, settle)?;
    let read_text = |read: &ReadBack| (read.ok && read.time >= submitted).then(|| normalise(&read.text));
    let last = reads.last()?;
    let text = read_text(last)?;
    let agreeing = reads.iter().rev().take_while(|read| read_text(read).as_ref() == Some(&text));
    let (count, first) = agreeing.fold((0, last), |(count, _), read| (count + 1, read));
    let span = last.time.since(first.time);
    let waited = !text.is_empty() || last.time.since(submitted) >= u64::from(settle.timeout_ms) * 1000;
    (waited && count >= settle.same_reads && span >= u64::from(settle.span_ms) * 1000).then_some(text)
}

/// How many calls a path makes. The product may have decided not to make its one.
fn calls(path: Path) -> RangeInclusive<usize> {
    match path {
        Path::Control | Path::Preset => 0..=0,
        Path::Product => 0..=1,
        Path::Message | Path::Profile | Path::Pretended => 1..=1,
        Path::Both => 2..=2,
    }
}

fn call_result(raw: &Raw, path: Path) -> CallResult {
    let returns = raw.returns.iter().flatten().map(|text| hex(text)).collect::<Vec<_>>();
    let posted = |value: &Option<u32>| value.is_some_and(|value| value != 0);
    // Exactly S_OK. S_FALSE is not negative, so a plain SUCCEEDED test would let it through.
    let activated = |value: &Option<u32>| *value == Some(0);
    let ok = match (path, returns.as_slice()) {
        (Path::Control | Path::Preset, _) => return CallResult::None,
        // Nothing was triggered: the control group without the product.
        (Path::Product, []) => return CallResult::None,
        (Path::Message | Path::Product | Path::Pretended, [message]) => posted(message),
        (Path::Profile, [profile]) => activated(profile),
        (Path::Both, [profile, message]) => activated(profile) && posted(message),
        _ => false,
    };
    if ok { CallResult::Ok } else { CallResult::Rejected }
}

fn hex(text: &str) -> Option<u32> {
    let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))?;
    u32::from_str_radix(digits, 16).ok()
}

fn state_result(raw: &Raw, expect: &Expect) -> StateResult {
    compare(raw.pre.as_ref(), &expect.calibrated.target_state, expect.target_kind)
}

/// The readings that say whether an input source of this kind is active.
fn required(kind: SourceKind) -> &'static [&'static str] {
    match kind {
        SourceKind::Layout => &["hkl"],
        SourceKind::Tip => &["hkl", "tsf", "mode"],
    }
}

/// Whether two states agree in one reading. None when one of them lacks it.
fn agree(read: Option<&Reading>, wanted: &Reading, key: &str) -> Option<bool> {
    Some(known(read?, key)?.eq_ignore_ascii_case(known(wanted, key)?))
}

fn compare(read: Option<&Reading>, wanted: &Reading, kind: SourceKind) -> StateResult {
    let mut result = StateResult::Target;
    for key in required(kind) {
        match agree(read, wanted, key) {
            Some(true) => {}
            Some(false) => return StateResult::NotTarget,
            None => result = StateResult::Partial,
        }
    }
    result
}

/// Which way the state before typing differed from the target.
pub fn off_target(raw: &Raw, expect: &Expect) -> Option<OffTarget> {
    if state_result(raw, expect) != StateResult::NotTarget {
        return None;
    }
    let Calibrated { source_state: source, target_state: target, .. } = &expect.calibrated;
    // HKL and TSF identity name the input source; the third reading is its internal mode.
    let identity = required(expect.target_kind).iter().filter(|key| **key != "mode");
    let wrong = identity.filter(|key| agree(raw.pre.as_ref(), target, key) == Some(false)).collect::<Vec<_>>();
    if wrong.is_empty() {
        return Some(OffTarget::Mode);
    }
    let still_source = wrong.iter().all(|key| agree(raw.pre.as_ref(), source, key) == Some(true));
    Some(if still_source { OffTarget::Old } else { OffTarget::Third })
}

/// The target thread's HKL already was the target's before typing.
pub fn hkl_on_target(raw: &Raw, expect: &Expect) -> bool {
    agree(raw.pre.as_ref(), &expect.calibrated.target_state, "hkl") == Some(true)
}
