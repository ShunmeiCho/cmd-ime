//! Judges one attempt from its raw fields: text, call and state, each exactly one value.
//!
//! The text alone decides whether the switch worked. What the system reported is kept beside it.

use crate::model::{
    CallResult, Judged, OffTarget, Path, Raw, ReadBack, StateReading, StateResult, TextResult,
};
use crate::protocol::{Pair, Protocol, Settle, SourceKind, Start};

/// Everything the judgement compares an attempt with.
#[derive(Clone, Debug)]
pub struct Expect<'a> {
    pub path: Path,
    pub start: Start,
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
        pair: &'a Pair,
        calibrated: Calibrated,
    ) -> Expect<'a> {
        let source = &protocol.sources[&pair.source];
        Expect {
            path,
            start,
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
    pub source_state: Option<StateReading>,
    pub target_state: Option<StateReading>,
    /// What the keys after the first one produce on the target.
    pub leak_tails: Vec<String>,
}

/// Line ends and no-break spaces differ between hosts and mean the same here.
pub fn normalise(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\u{a0}', " ")
}

pub fn judge(raw: &Raw, expect: &Expect) -> Judged {
    Judged {
        text: text_result(raw, expect),
        call: call_result(raw, expect.path),
        state: state_result(raw, expect),
    }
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
    if !raw.commit.as_ref().is_some_and(|commit| commit.confirmed) {
        return TextResult::Undecided;
    }
    if text == expect.pair.expect_source {
        return TextResult::Old;
    }
    if expect.pair.expect_target.contains(&text) {
        return TextResult::Correct;
    }
    if is_first_key_leak(&text, expect) { TextResult::FirstKeyLeak } else { TextResult::Other }
}

/// The attempt says nothing about switching. Checked on whatever fields are there, before asking
/// whether any is missing.
fn is_invalid(raw: &Raw, expect: &Expect) -> bool {
    let focus_lost = raw.focus.iter().flatten().any(|check| !check.ok);
    let no_session =
        raw.session.as_ref().is_some_and(|session| !session.interactive || session.target_elevated);
    let not_injected = match (raw.events_expected, raw.events_injected) {
        (Some(expected), Some(injected)) => injected < expected,
        _ => false,
    };
    focus_lost || no_session || not_injected || baseline_failed(raw, expect)
}

fn baseline_failed(raw: &Raw, expect: &Expect) -> bool {
    let Some(baseline) = &raw.baseline else { return false };
    if expect.path == Path::Held {
        // Nothing is switched and the source is not involved; the probe itself is the proof.
        return false;
    }
    match expect.start {
        Start::Typed | Start::LatinMode => {
            baseline.text.as_deref().map(normalise).as_deref() != Some(expect.baseline_text)
        }
        Start::Fresh => {
            let wanted = expect.calibrated.source_state.as_ref();
            compare(baseline.state.as_ref(), wanted, expect.source_kind) != StateResult::Target
        }
    }
}

fn is_complete(raw: &Raw, expect: &Expect) -> bool {
    raw.session.is_some()
        && raw.baseline.is_some()
        && raw.calls.is_some()
        && raw.state_before.is_some()
        && raw.state_after.is_some()
        && raw.keys.as_ref().is_some_and(|keys| !keys.is_empty())
        && raw.events_expected == Some(2 * expect.pair.keys.len() as u32)
        && raw.events_injected.is_some()
        && raw.commit_at_us.is_some()
        && raw.focus.as_ref().is_some_and(|checks| !checks.is_empty())
        && raw.reads.is_some()
        && raw.commit.is_some()
}

fn is_first_key_leak(text: &str, expect: &Expect) -> bool {
    let Some(leak) = &expect.pair.leak else { return false };
    match text.strip_prefix(leak.head.as_str()) {
        Some(rest) => !rest.is_empty() && expect.calibrated.leak_tails.iter().any(|tail| tail == rest),
        None => false,
    }
}

/// The text once it stopped changing: the same in enough reads at the end, over enough time. None
/// while it still changed, or when the last read failed.
pub fn settled_text(raw: &Raw, settle: &Settle) -> Option<String> {
    let commit_at = raw.commit_at_us?;
    let reads = raw.reads.as_ref()?;
    let read_text = |read: &ReadBack| match &read.text {
        Some(text) if read.ok && read.at_us >= commit_at => Some(normalise(text)),
        _ => None,
    };
    let last = reads.last()?;
    let text = read_text(last)?;
    let agreeing = reads.iter().rev().take_while(|read| read_text(read).as_ref() == Some(&text));
    let (count, first) = agreeing.fold((0, last), |(count, _), read| (count + 1, read));
    let span = last.at_us.checked_sub(first.at_us)?;
    (count >= settle.same_reads && span >= u64::from(settle.span_ms) * 1000).then_some(text)
}

fn call_result(raw: &Raw, path: Path) -> CallResult {
    let succeeded = |api: &str, ok: fn(u32) -> bool| {
        let mut calls = raw.calls.iter().flatten().filter(|call| call.api == api).peekable();
        calls.peek().is_some() && calls.all(|call| hex(&call.ret).is_some_and(ok))
    };
    // Exactly S_OK. S_FALSE is not negative, so a plain SUCCEEDED test would let it through.
    let activated = || succeeded("ActivateProfile", |hresult| hresult == 0);
    let posted = || succeeded("PostMessageW", |ret| ret != 0);
    let ok = match path {
        Path::Control | Path::Held => return CallResult::None,
        Path::A => posted(),
        Path::B => activated(),
        Path::C => activated() && posted(),
        Path::Product => succeeded("product", |ret| ret != 0),
        Path::NotSwitched => succeeded("pretend", |ret| ret != 0),
    };
    if ok { CallResult::Ok } else { CallResult::Rejected }
}

fn hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text.strip_prefix("0x")?, 16).ok()
}

fn state_result(raw: &Raw, expect: &Expect) -> StateResult {
    let wanted = expect.calibrated.target_state.as_ref();
    compare(raw.state_before.as_ref(), wanted, expect.target_kind)
}

/// The readings that say whether an input source of this kind is active.
fn required<'a>(state: Option<&'a StateReading>, kind: SourceKind) -> Vec<Option<&'a str>> {
    let hkl = state.and_then(|state| state.hkl.as_deref());
    match kind {
        SourceKind::Layout => vec![hkl],
        SourceKind::Tip => vec![
            hkl,
            state.and_then(|state| state.tsf.as_deref()),
            state.and_then(|state| state.mode.as_deref()),
        ],
    }
}

fn compare(
    read: Option<&StateReading>,
    wanted: Option<&StateReading>,
    kind: SourceKind,
) -> StateResult {
    let mut result = StateResult::Target;
    for (read, wanted) in required(read, kind).into_iter().zip(required(wanted, kind)) {
        match (read, wanted) {
            (Some(read), Some(wanted)) if read.eq_ignore_ascii_case(wanted) => {}
            (Some(_), Some(_)) => return StateResult::NotTarget,
            _ => result = StateResult::Partial,
        }
    }
    result
}

/// Which way the state before typing differed from the target.
pub fn off_target(raw: &Raw, expect: &Expect) -> Option<OffTarget> {
    if state_result(raw, expect) != StateResult::NotTarget {
        return None;
    }
    let kind = expect.target_kind;
    let read = required(raw.state_before.as_ref(), kind);
    let wanted = required(expect.calibrated.target_state.as_ref(), kind);
    let source = required(expect.calibrated.source_state.as_ref(), kind);
    let same = |a: Option<&str>, b: Option<&str>| match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => false,
    };
    // HKL and TSF identity name the input source; the third reading is its internal mode.
    let differs = |index: usize| {
        read[index].is_some() && wanted[index].is_some() && !same(read[index], wanted[index])
    };
    let identity = (0..read.len().min(2)).filter(|index| differs(*index)).collect::<Vec<_>>();
    if identity.is_empty() {
        return Some(OffTarget::Mode);
    }
    let still_source = identity.iter().all(|index| same(read[*index], source[*index]));
    Some(if still_source { OffTarget::Old } else { OffTarget::Third })
}

/// The target thread's HKL already was the target's before typing.
pub fn hkl_on_target(raw: &Raw, expect: &Expect) -> bool {
    let hkl = |state: Option<&StateReading>| state.and_then(|state| state.hkl.clone());
    match (hkl(raw.state_before.as_ref()), hkl(expect.calibrated.target_state.as_ref())) {
        (Some(read), Some(wanted)) => read.eq_ignore_ascii_case(&wanted),
        _ => false,
    }
}
