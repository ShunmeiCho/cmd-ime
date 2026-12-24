mod common;

use common::protocol;
use lab::ingest::Counts;
use lab::model::{CallResult, Judged, OffTarget, StateResult, TextResult};
use lab::report::{CellSummary, Outcome, Verdict, summarise};

use CallResult::{None as NoCall, Ok as CallOk, Rejected};
use StateResult::{NotTarget, Partial, Target};
use TextResult::{Correct, Empty, FirstKeyLeak, Invalid, Old, Other, Undecided};
use Verdict::{Detected, NotDetected, Unmeasurable};

fn rows(count: usize, text: TextResult, call: CallResult, state: StateResult) -> Vec<Outcome> {
    let row = Outcome {
        attempt: String::new(),
        batch: "b1".into(),
        at_ms: 0,
        boot_ms: 0,
        judged: Judged { text, call, state },
        off_target: (state == NotTarget).then_some(OffTarget::Old),
        hkl_on_target: state != NotTarget,
    };
    vec![row; count]
}

fn cell(groups: &[Vec<Outcome>], interrupted: u32, bad_lines: u32) -> CellSummary {
    let protocol = protocol();
    let outcomes = groups
        .concat()
        .into_iter()
        .enumerate()
        .map(|(index, row)| Outcome { attempt: format!("b1-{index}"), at_ms: index as i64, ..row })
        .collect::<Vec<_>>();
    let ended = outcomes.len() as u32;
    let counts = Counts { launched: ended + interrupted + bad_lines, interrupted, bad_lines, ended };
    summarise(&protocol, protocol.cell("A-own").unwrap(), counts, &outcomes, &[]).expect("it adds up")
}

fn verdicts(groups: &[Vec<Outcome>]) -> (Verdict, Verdict) {
    let cell = cell(groups, 0, 0);
    (cell.wide.verdict, cell.strict.verdict)
}

#[test]
fn j02_decidable_excludes_only_invalid_and_undecided() {
    let all = [Invalid, Undecided, Old, Correct, FirstKeyLeak, Empty, Other];
    let cell = cell(&all.map(|text| rows(1, text, CallOk, Target)), 0, 0);
    assert_eq!(cell.decidable, 5);
    assert_eq!((cell.launched, cell.wanted, cell.short_by), (7, 30, 25));
    assert_eq!(cell.text["empty"], 1);
}

#[test]
fn j02_wide_n_counts_accepted_calls_whose_text_names_a_language() {
    for text in [Old, Correct, FirstKeyLeak] {
        assert_eq!(cell(&[rows(3, text, CallOk, Target)], 0, 0).wide.n, 3, "{text:?}");
        assert_eq!(cell(&[rows(3, text, Rejected, Target)], 0, 0).wide.n, 0, "{text:?} refused");
        assert_eq!(cell(&[rows(3, text, NoCall, Target)], 0, 0).wide.n, 0, "{text:?} no call");
    }
    for text in [Invalid, Undecided, Empty, Other] {
        assert_eq!(cell(&[rows(3, text, CallOk, Target)], 0, 0).wide.n, 0, "{text:?}");
    }
}

#[test]
fn j02_strict_n_also_needs_the_target_state() {
    for (state, n) in [(Target, 3), (Partial, 0), (NotTarget, 0)] {
        let cell = cell(&[rows(3, Correct, CallOk, state)], 0, 0);
        assert_eq!((cell.wide.n, cell.strict.n), (3, n), "{state:?}");
    }
}

#[test]
fn j02_wide_failure_is_old_text_whatever_the_state() {
    let cell = cell(
        &[
            rows(1, Old, CallOk, Target),
            rows(2, Old, CallOk, NotTarget),
            rows(4, Old, CallOk, Partial),
            rows(8, Old, Rejected, Target),
            rows(16, FirstKeyLeak, CallOk, Target),
        ],
        0,
        0,
    );
    assert_eq!((cell.wide.failures, cell.strict.failures), (7, 1));
    assert_eq!(cell.wide_by_state["target"], 1);
    assert_eq!(cell.wide_by_state["not_target"], 2);
    assert_eq!(cell.wide_by_state["partial"], 4);
    assert_eq!(cell.wide_hkl_on_target, 5);
    assert_eq!(cell.rejected, 8);
    assert_eq!(cell.off_target["old"], 2);
}

#[test]
fn j02_detected_from_a_single_failure_however_small_the_sample() {
    assert_eq!(verdicts(&[rows(1, Old, CallOk, Target)]), (Detected, Detected));
    let mostly_bad = [rows(1, Old, CallOk, Target), rows(20, Undecided, CallOk, Partial)];
    assert_eq!(verdicts(&mostly_bad), (Detected, Detected));
    let refused = [rows(99, Old, Rejected, Target), rows(1, Old, CallOk, Target)];
    assert_eq!(verdicts(&refused), (Detected, Detected));
}

#[test]
fn j02_a_failure_off_the_target_state_is_wide_only() {
    assert_eq!(verdicts(&[rows(30, Old, CallOk, NotTarget)]), (Detected, Unmeasurable));
}

#[test]
fn j02_not_detected_needs_thirty() {
    assert_eq!(verdicts(&[rows(30, Correct, CallOk, Target)]), (NotDetected, NotDetected));
    let short = cell(&[rows(29, Correct, CallOk, Target)], 0, 0);
    assert_eq!((short.wide.verdict, short.strict.verdict), (Unmeasurable, Unmeasurable));
    assert_eq!(short.wide.reasons, ["n_below_30"]);
    let refused = [rows(100, Old, Rejected, Target)];
    assert_eq!(verdicts(&refused), (Unmeasurable, Unmeasurable), "refusals are not evidence");
}

#[test]
fn j02_strict_not_detected_needs_thirty_of_its_own() {
    let groups = [rows(29, Correct, CallOk, Target), rows(1, Correct, CallOk, Partial)];
    assert_eq!(verdicts(&groups), (NotDetected, Unmeasurable));
}

#[test]
fn j02_strict_not_detected_needs_every_wide_failure_readable() {
    let unread = [rows(40, Correct, CallOk, Target), rows(1, Old, CallOk, Partial)];
    assert_eq!(verdicts(&unread), (Detected, Unmeasurable));
    let read = [rows(40, Correct, CallOk, Target), rows(1, Old, CallOk, NotTarget)];
    assert_eq!(verdicts(&read), (Detected, NotDetected));
    let both = [rows(1, Old, CallOk, Target), rows(1, Old, CallOk, Partial)];
    assert_eq!(verdicts(&both), (Detected, Detected), "a strict failure still counts");
}

#[test]
fn j02_not_detected_allows_a_fifth_lost_and_no_more() {
    for lost in [Invalid, Undecided, Empty, Other] {
        let fifth = [rows(32, Correct, CallOk, Target), rows(8, lost, CallOk, Target)];
        assert_eq!(verdicts(&fifth), (NotDetected, NotDetected), "{lost:?}");
        let more = [rows(31, Correct, CallOk, Target), rows(8, lost, CallOk, Target)];
        assert_eq!(verdicts(&more), (Unmeasurable, Unmeasurable), "{lost:?}");
    }
    let refused = [rows(30, Correct, CallOk, Target), rows(30, Correct, Rejected, Target)];
    assert_eq!(verdicts(&refused), (NotDetected, NotDetected), "a refusal is not a loss");
}

#[test]
fn j02_interrupted_and_bad_lines_are_losses_too() {
    let good = [rows(32, Correct, CallOk, Target)];
    assert_eq!(cell(&good, 8, 0).wide.verdict, NotDetected);
    assert_eq!(cell(&good, 4, 4).wide.verdict, NotDetected);
    let over = cell(&good, 8, 1);
    assert_eq!(over.wide.verdict, Unmeasurable);
    assert_eq!(over.wide.reasons, ["too_many_lost"]);
}

#[test]
fn j02_nothing_run_is_unmeasurable_and_keeps_its_note() {
    let protocol = protocol();
    let notes = ["host not installed".to_string()];
    let cell = summarise(&protocol, protocol.cell("A-own").unwrap(), Counts::default(), &[], &notes).unwrap();
    assert_eq!((cell.wide.verdict, cell.strict.verdict), (Unmeasurable, Unmeasurable));
    assert_eq!(cell.wide.reasons, ["no_data"]);
    assert_eq!(cell.notes, notes);
}

#[test]
fn j06_longest_run_of_failures() {
    let order = [
        rows(2, Old, CallOk, Target),
        rows(1, Correct, CallOk, Target),
        rows(1, Old, CallOk, Target),
        // Neither of these says which language was typed, so they do not end a run.
        rows(1, Undecided, CallOk, Target),
        rows(1, Old, Rejected, Target),
        rows(2, Old, CallOk, NotTarget),
        rows(1, FirstKeyLeak, CallOk, Target),
        rows(2, Old, CallOk, Target),
    ];
    let cell = cell(&order, 0, 0);
    assert_eq!(cell.wide.longest_run, 3);
    assert_eq!(cell.strict.longest_run, 2);
}

#[test]
fn j06_longest_run_follows_time_and_ends_with_the_batch() {
    let protocol = protocol();
    let mut outcomes = rows(4, Old, CallOk, Target);
    outcomes.extend(rows(1, Correct, CallOk, Target));
    for (index, (batch, at_ms)) in [("b1", 5), ("b1", 1), ("b2", 9), ("b1", 2), ("b1", 3)].into_iter().enumerate() {
        outcomes[index].attempt = format!("{batch}-{index}");
        outcomes[index].batch = batch.into();
        outcomes[index].at_ms = at_ms;
    }
    // In time order: b1 old, old, correct, old; then b2 old.
    let counts = Counts { launched: 5, ended: 5, ..Counts::default() };
    let cell = summarise(&protocol, protocol.cell("A-own").unwrap(), counts, &outcomes, &[]).unwrap();
    assert_eq!(cell.wide.longest_run, 2);
}

fn over_boots(per_boot: &[usize], text: TextResult) -> CellSummary {
    let protocol = protocol();
    let mut outcomes = Vec::new();
    for (boot, count) in per_boot.iter().enumerate() {
        for mut row in rows(*count, text, CallOk, Target) {
            row.attempt = format!("b{boot}-{}", outcomes.len());
            row.batch = format!("b{boot}");
            row.at_ms = outcomes.len() as i64;
            row.boot_ms = boot as i64 * 86_400_000 + (outcomes.len() as i64 % 2) * 60_000;
            outcomes.push(row);
        }
    }
    let ended = outcomes.len() as u32;
    let counts = Counts { launched: ended, ended, ..Counts::default() };
    summarise(&protocol, protocol.cell("A-own").unwrap(), counts, &outcomes, &[]).unwrap()
}

#[test]
fn j07_upper_bound_only_when_the_protocols_conditions_hold() {
    let given = over_boots(&[70, 30], Correct);
    let bound = given.wide.upper_bound.expect("100 attempts over two boots");
    // 1 - 0.05^(1/100) = 0.029513, rounded up.
    assert_eq!(bound.percent, "2.96");
    assert_eq!(bound.note, "assumes that attempts are independent of each other");
    assert_eq!(given.boots.len(), 2);
    assert!(given.strict.upper_bound.is_some());

    assert!(over_boots(&[69, 30], Correct).wide.upper_bound.is_none(), "99 attempts");
    assert!(over_boots(&[100], Correct).wide.upper_bound.is_none(), "one boot");
    assert!(over_boots(&[71, 29], Correct).wide.upper_bound.is_none(), "29 in the second boot");
}

#[test]
fn j07_no_upper_bound_after_a_failure() {
    let protocol = protocol();
    let mut outcomes = Vec::new();
    for (index, mut row) in rows(120, Correct, CallOk, Target).into_iter().enumerate() {
        row.attempt = index.to_string();
        row.batch = format!("b{}", index / 60);
        row.at_ms = index as i64;
        row.boot_ms = (index as i64 / 60) * 86_400_000;
        outcomes.push(row);
    }
    outcomes[7].judged.text = Old;
    let counts = Counts { launched: 120, ended: 120, ..Counts::default() };
    let cell = summarise(&protocol, protocol.cell("A-own").unwrap(), counts, &outcomes, &[]).unwrap();
    assert!(cell.wide.upper_bound.is_none());
}
