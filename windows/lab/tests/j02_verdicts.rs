mod common;

use common::protocol;
use lab::clock::Stamp;
use lab::ingest::{Counts, NoReboot};
use lab::model::{CallResult, Judged, OffTarget, StateResult, TextResult};
use lab::protocol::Protocol;
use lab::report::{CellSummary, Collected, Outcome, summarise};

use CallResult::{None as NoCall, Ok as CallOk, Rejected};
use StateResult::{NotTarget, Partial, Target};
use TextResult::{Correct, Empty, FirstKeyLeak, Invalid, Old, Other, Undecided};
use Verdict::{Detected, NotDetected, Unmeasurable};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    Detected,
    NotDetected,
    Unmeasurable,
}

/// Which of the three conclusions a text is. The numbers in it have their own test.
fn verdict(conclusion: &str) -> Verdict {
    match conclusion {
        "测到了" => Detected,
        text if text.starts_with("没测到，") && text.ends_with(" 次") => NotDetected,
        text if text.starts_with("测不了，") => Unmeasurable,
        other => panic!("not a conclusion: {other}"),
    }
}

fn rows(count: usize, text: TextResult, call: CallResult, state: StateResult) -> Vec<Outcome> {
    let row = Outcome {
        attempt: String::new(),
        time: Stamp(0),
        boot: Stamp(0),
        judged: Judged { text, call, state },
        off_target: (state == NotTarget).then_some(OffTarget::Old),
        hkl_on_target: state != NotTarget,
    };
    vec![row; count]
}

/// The cell of the test protocol that the first round is enough for, with these attempts.
fn summary_of(counts: Counts, outcomes: &[Outcome], notes: &[String]) -> CellSummary {
    summary_under(&protocol(), counts, outcomes, notes)
}

fn summary_under(protocol: &Protocol, counts: Counts, outcomes: &[Outcome], notes: &[String]) -> CellSummary {
    let collected = Collected { counts, outcomes, notes, ..Collected::default() };
    summarise(protocol, protocol.cell("A-lab").unwrap(), collected).expect("it adds up")
}

fn cell(groups: &[Vec<Outcome>], interrupted: u32, bad: u32) -> CellSummary {
    let outcomes = groups
        .concat()
        .into_iter()
        .enumerate()
        .map(|(index, row)| Outcome { attempt: format!("b1-{index}"), time: Stamp(index as i64), ..row })
        .collect::<Vec<_>>();
    let ended = outcomes.len() as u32;
    summary_of(Counts { started: ended + interrupted + bad, interrupted, bad, ended }, &outcomes, &[])
}

fn verdicts(groups: &[Vec<Outcome>]) -> (Verdict, Verdict) {
    let cell = cell(groups, 0, 0);
    (verdict(&cell.wide_conclusion), verdict(&cell.strict_conclusion))
}

#[test]
fn j02_decidable_excludes_only_invalid_and_undecided() {
    let all = [Invalid, Undecided, Old, Correct, FirstKeyLeak, Empty, Other];
    let cell = cell(&all.map(|text| rows(1, text, CallOk, Target)), 0, 0);
    assert_eq!(cell.decidable, 5);
    assert_eq!((cell.started, cell.shortfall), (7, Some(95)), "a cell with a failure is expanded to a hundred");
    assert_eq!(cell.typing["没出字"], 1);
}

#[test]
fn j02_wide_n_counts_accepted_calls_whose_text_names_a_language() {
    for text in [Old, Correct, FirstKeyLeak] {
        assert_eq!(cell(&[rows(3, text, CallOk, Target)], 0, 0).wide_n, 3, "{text:?}");
        assert_eq!(cell(&[rows(3, text, Rejected, Target)], 0, 0).wide_n, 0, "{text:?} refused");
        assert_eq!(cell(&[rows(3, text, NoCall, Target)], 0, 0).wide_n, 0, "{text:?} no call");
    }
    for text in [Invalid, Undecided, Empty, Other] {
        assert_eq!(cell(&[rows(3, text, CallOk, Target)], 0, 0).wide_n, 0, "{text:?}");
    }
}

#[test]
fn j02_strict_n_also_needs_the_target_state() {
    for text in [Old, Correct, FirstKeyLeak] {
        for (state, n) in [(Target, 3), (Partial, 0), (NotTarget, 0)] {
            let cell = cell(&[rows(3, text, CallOk, state)], 0, 0);
            assert_eq!((cell.wide_n, cell.strict_n), (3, n), "{text:?} {state:?}");
            assert_eq!(cell.strict_fail, if text == Old { n } else { 0 }, "{text:?} {state:?}");
        }
    }
}

#[test]
fn j02_strict_n_leaves_out_what_the_wide_one_does() {
    let strict_n = |text, call| cell(&[rows(3, text, call, Target)], 0, 0).strict_n;
    for text in [Old, Correct, FirstKeyLeak] {
        assert_eq!((strict_n(text, Rejected), strict_n(text, NoCall)), (0, 0), "{text:?}");
    }
    for text in [Invalid, Undecided, Empty, Other] {
        assert_eq!(strict_n(text, CallOk), 0, "{text:?}");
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
    assert_eq!((cell.wide_fail, cell.strict_fail), (7, 1));
    assert_eq!(cell.wide_by_state["是目标"], 1);
    assert_eq!(cell.wide_by_state["不是目标"], 2);
    assert_eq!(cell.wide_by_state["读不全"], 4);
    assert_eq!(cell.wide_hkl_target, 5);
    assert_eq!(cell.rejected, 8);
    assert_eq!(cell.off_target["旧的"], 2);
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
    assert_eq!((short.wide_conclusion.as_str(), short.shortfall), ("测不了，n_below_30", Some(1)));
    assert_eq!(short.strict_conclusion, "测不了，n_below_30");
    let refused = [rows(100, Old, Rejected, Target)];
    assert_eq!(verdicts(&refused), (Unmeasurable, Unmeasurable), "refusals are not evidence");
}

#[test]
fn j02_strict_not_detected_needs_thirty_of_its_own() {
    let groups = [rows(29, Correct, CallOk, Target), rows(1, Correct, CallOk, NotTarget)];
    assert_eq!(verdicts(&groups), (NotDetected, Unmeasurable));
    assert_eq!(cell(&groups, 0, 0).strict_conclusion, "测不了，n_below_30");
    let unread = [rows(29, Correct, CallOk, Target), rows(1, Correct, CallOk, Partial)];
    assert_eq!(cell(&unread, 0, 0).strict_conclusion, "测不了，读不全", "that is what is missing");
    let enough = [rows(30, Correct, CallOk, Target), rows(1, Correct, CallOk, Partial)];
    assert_eq!(cell(&enough, 0, 0).strict_conclusion, "没测到，30 次");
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
    for (interrupted, bad) in [(8, 0), (0, 8), (4, 4)] {
        let fifth = cell(&good, interrupted, bad);
        assert_eq!(fifth.wide_conclusion, "没测到，32 次", "{interrupted} and {bad}");
        assert_eq!(fifth.strict_conclusion, "没测到，32 次", "{interrupted} and {bad}");
    }
    for (interrupted, bad) in [(9, 0), (0, 9), (8, 1)] {
        let over = cell(&good, interrupted, bad);
        assert_eq!(over.wide_conclusion, "测不了，too_many_lost", "{interrupted} and {bad}");
        assert_eq!(over.strict_conclusion, "测不了，too_many_lost", "{interrupted} and {bad}");
    }
}

#[test]
fn j02_nothing_run_is_unmeasurable_and_keeps_its_note() {
    let notes = ["host not installed".to_string()];
    let cell = summary_of(Counts::default(), &[], &notes);
    assert_eq!(
        (cell.wide_conclusion.as_str(), cell.strict_conclusion.as_str()),
        ("测不了，no_data", "测不了，no_data")
    );
    assert_eq!((cell.shortfall, cell.reason.as_deref()), (Some(30), Some("host not installed")));
    assert_eq!(cell.boot_shortfall, None);
}

#[test]
fn j06_longest_run_of_failures() {
    let order = [
        rows(2, Old, CallOk, Target),
        // Longer than any row of failures.
        rows(5, Correct, CallOk, Target),
        rows(1, Old, CallOk, Target),
        // Neither of these says which language was typed, so they do not end a run.
        rows(1, Undecided, CallOk, Target),
        rows(1, Old, Rejected, Target),
        rows(2, Old, CallOk, NotTarget),
        rows(1, FirstKeyLeak, CallOk, Target),
        rows(2, Old, CallOk, Target),
    ];
    let cell = cell(&order, 0, 0);
    assert_eq!(cell.wide_longest, 3);
    assert_eq!(cell.strict_longest, 2);
}

#[test]
fn j06_longest_run_follows_time_and_goes_on_in_the_next_batch() {
    let mut outcomes = rows(4, Old, CallOk, Target);
    outcomes.extend(rows(1, Correct, CallOk, Target));
    for (index, time) in [5, 1, 9, 2, 3].into_iter().enumerate() {
        outcomes[index].attempt = format!("b{}-{index}", time / 9);
        outcomes[index].time = Stamp(time);
    }
    // In time order: old, old, correct, old, and in the second batch old.
    let mut cell = summary_of(Counts { started: 5, ended: 5, ..Counts::default() }, &outcomes, &[]);
    assert_eq!(cell.wide_longest, 2);
    outcomes[4].time = Stamp(6);
    cell = summary_of(Counts { started: 5, ended: 5, ..Counts::default() }, &outcomes, &[]);
    assert_eq!(cell.wide_longest, 3);
}

#[test]
fn j06_the_longest_run_may_be_the_one_that_crosses_two_batches() {
    // By time: one failure, a pass, one failure | two failures, a pass.
    let order =
        [(4, "b2", Old), (1, "b1", Old), (6, "b2", Correct), (3, "b1", Old), (2, "b1", Correct), (5, "b2", Old)];
    let outcomes = order.map(|(time, batch, text)| Outcome {
        attempt: format!("{batch}-{time}"),
        time: Stamp(time),
        ..rows(1, text, CallOk, Target).remove(0)
    });
    let cell = summary_of(Counts { started: 6, ended: 6, ..Counts::default() }, &outcomes, &[]);
    assert_eq!((cell.wide_longest, cell.strict_longest), (3, 3));
}

fn over_boots(per_boot: &[usize], text: TextResult) -> CellSummary {
    over_boots_under(&protocol(), per_boot, text)
}

fn over_boots_under(protocol: &Protocol, per_boot: &[usize], text: TextResult) -> CellSummary {
    let mut outcomes = Vec::new();
    for (boot, count) in per_boot.iter().enumerate() {
        for mut row in rows(*count, text, CallOk, Target) {
            row.attempt = format!("b{boot}-{}", outcomes.len());
            row.time = Stamp(outcomes.len() as i64);
            // The computed boot time wobbles by a minute.
            row.boot = Stamp((boot as i64 * 1440 + outcomes.len() as i64 % 2) * 60_000_000);
            outcomes.push(row);
        }
    }
    let ended = outcomes.len() as u32;
    summary_under(protocol, Counts { started: ended, ended, ..Counts::default() }, &outcomes, &[])
}

/// With the document that is going to be used. Its numbers are others than those of the test protocol.
#[test]
fn j07_the_upper_bound_of_the_document_needs_90_attempts_and_27_in_each_of_two_boots() {
    let document = Protocol::parse(include_str!("../PROTOCOL.md")).unwrap();
    let given = |per_boot: &[usize]| {
        let cell = over_boots_under(&document, per_boot, Correct);
        let percent = |bound: Option<lab::report::UpperBound>| {
            bound.map(|bound| {
                assert_eq!(bound.note, "assumes that attempts are independent of each other");
                bound.percent
            })
        };
        let wide = percent(cell.wide_upper_bound);
        assert_eq!(wide, percent(cell.strict_upper_bound));
        wide
    };
    // 1 - 0.05^(1/90) = 0.032738, rounded up.
    assert_eq!(given(&[63, 27]).as_deref(), Some("3.28"));
    assert_eq!(given(&[27, 63]).as_deref(), Some("3.28"));
    assert_eq!(given(&[27, 27, 36]).as_deref(), Some("3.28"), "three boots");
    assert_eq!(given(&[70, 30]).as_deref(), Some("2.96"), "from the attempts that are there");
    assert_eq!(given(&[62, 27]), None, "89 attempts");
    assert_eq!(given(&[64, 26]), None, "26 in the second boot");
    assert_eq!(given(&[74, 26]), None, "26 in the second boot, of 100");
    assert_eq!(given(&[90]), None, "one boot");
}

#[test]
fn j07_upper_bound_only_when_the_protocols_conditions_hold() {
    let given = over_boots(&[70, 30], Correct);
    let bound = given.wide_upper_bound.expect("100 attempts over two boots");
    // 1 - 0.05^(1/100) = 0.029513, rounded up.
    assert_eq!(bound.percent, "2.96");
    assert_eq!(bound.note, "assumes that attempts are independent of each other");
    assert_eq!(given.boots.len(), 2);
    assert!(given.strict_upper_bound.is_some());

    assert!(over_boots(&[69, 30], Correct).wide_upper_bound.is_none(), "99 attempts");
    assert!(over_boots(&[100], Correct).wide_upper_bound.is_none(), "one boot");
    assert!(over_boots(&[71, 29], Correct).wide_upper_bound.is_none(), "29 in the second boot");
}

/// Accepted attempts as (boot, how many, text, state), and how many were interrupted.
fn bounds(groups: &[(i64, usize, TextResult, StateResult)], interrupted: u32) -> (Option<String>, Option<String>) {
    let row = |&(boot, count, text, state): &(i64, usize, TextResult, StateResult)| {
        rows(count, text, CallOk, state)
            .into_iter()
            .map(move |row| Outcome { boot: Stamp(boot * 86_400_000_000), ..row })
    };
    let outcomes = groups.iter().flat_map(row).collect::<Vec<_>>();
    let ended = outcomes.len() as u32;
    let counts = Counts { started: ended + interrupted, interrupted, ended, ..Counts::default() };
    let cell = summary_of(counts, &outcomes, &[]);
    let percent = |bound: Option<lab::report::UpperBound>| {
        bound.map(|bound| {
            assert_eq!(bound.note, "assumes that attempts are independent of each other");
            bound.percent
        })
    };
    (percent(cell.wide_upper_bound), percent(cell.strict_upper_bound))
}

#[test]
fn j07_no_upper_bound_for_a_cell_that_lost_too_many() {
    let good = [(0, 70, Correct, Target), (1, 30, Correct, Target)];
    let given = Some("2.96".to_string());
    assert_eq!(bounds(&good, 25), (given.clone(), given));
    assert_eq!(bounds(&good, 26), (None, None));
}

#[test]
fn j07_the_strict_bound_stands_on_its_own_attempts() {
    let given = |percent: &str| Some(percent.to_string());
    let failure = |state| [(0, 70, Correct, Target), (1, 30, Correct, Target), (1, 1, Old, state)];
    assert_eq!(bounds(&failure(NotTarget), 0), (None, given("2.96")), "the failure is a wide one only");
    assert_eq!(bounds(&failure(Partial), 0), (None, None), "it may have been a strict one");
    let more = [(0, 70, Correct, Target), (1, 30, Correct, Target), (1, 30, Correct, NotTarget)];
    assert_eq!(bounds(&more, 0), (given("2.28"), given("2.96")), "130 attempts, and 100 of them");
    let one_short = [(0, 69, Correct, Target), (1, 30, Correct, Target), (0, 1, Correct, NotTarget)];
    assert_eq!(bounds(&one_short, 0), (given("2.96"), None), "99 strict attempts");
    let one_boot = [(0, 100, Correct, Target), (1, 29, Correct, Target), (1, 1, Correct, NotTarget)];
    assert_eq!(bounds(&one_boot, 0), (given("2.28"), None), "29 of them in the second boot");
}

#[test]
fn j07_no_upper_bound_after_a_failure() {
    let mut outcomes = Vec::new();
    for (index, mut row) in rows(120, Correct, CallOk, Target).into_iter().enumerate() {
        row.attempt = index.to_string();
        row.time = Stamp(index as i64);
        row.boot = Stamp((index as i64 / 60) * 86_400_000_000);
        outcomes.push(row);
    }
    outcomes[7].judged.text = Old;
    let counts = Counts { started: 120, ended: 120, ..Counts::default() };
    let cell = summary_of(counts, &outcomes, &[]);
    assert!(cell.wide_upper_bound.is_none());
}

#[test]
fn refusals_are_counted_whatever_the_text() {
    let cell = cell(&[rows(2, Invalid, Rejected, Partial), rows(3, Correct, Rejected, Target)], 0, 0);
    assert_eq!((cell.rejected, cell.decidable), (5, 3));
}

/// A failing main cell with so many decidable attempts in each boot.
fn expanded(per_boot: &[usize], no_reboot: Option<&NoReboot>) -> CellSummary {
    let protocol = protocol();
    let outcomes = per_boot.iter().enumerate().flat_map(|(boot, count)| {
        let row = move |index| Outcome {
            attempt: format!("{boot}-{index}"),
            boot: Stamp(boot as i64 * 86_400_000_000),
            ..rows(1, Old, CallOk, Target).remove(0)
        };
        (0..*count).map(row)
    });
    let outcomes = outcomes.collect::<Vec<_>>();
    let started = outcomes.len() as u32;
    let counts = Counts { started, ended: started, ..Counts::default() };
    let collected = Collected { counts, outcomes: &outcomes, no_reboot, ..Collected::default() };
    summarise(&protocol, protocol.cell("A-lab").unwrap(), collected).unwrap()
}

#[test]
fn an_expanded_cell_says_what_it_lacks_and_why() {
    let lacks = |cell: &CellSummary| (cell.shortfall, cell.boot_shortfall, cell.reason.is_some());
    assert_eq!(lacks(&expanded(&[70], None)), (Some(30), Some(1), true));
    assert_eq!(lacks(&expanded(&[100], None)), (None, Some(1), true));
    assert_eq!(lacks(&expanded(&[71, 29], None)), (None, Some(1), true));
    assert_eq!(lacks(&expanded(&[70, 30], None)), (None, None, false));

    let answer = NoReboot { reference: "Q1".into(), answer: "不重启".into() };
    let cell = expanded(&[100], Some(&answer));
    assert_eq!(lacks(&cell), (None, None, false));
    assert_eq!(cell.no_reboot.as_ref(), Some(&answer));
    assert_eq!(expanded(&[70, 30], Some(&answer)).no_reboot, None, "it was not needed");
}

#[test]
fn bad_attempts_in_a_row_are_counted_from_the_end() {
    let protocol = protocol();
    let row = |time: i64, text| Outcome { time: Stamp(time), ..rows(1, text, CallOk, Target).remove(0) };
    let at_the_end = |outcomes: &[Outcome], lost: &[Stamp]| {
        let ended = outcomes.len() as u32;
        let interrupted = lost.len() as u32;
        let counts = Counts { started: ended + interrupted, interrupted, ended, ..Counts::default() };
        let collected = Collected { counts, outcomes, lost, ..Collected::default() };
        summarise(&protocol, protocol.cell("A-lab").unwrap(), collected).unwrap().bad_in_a_row
    };
    let bad = [row(9, Undecided), row(2, Invalid), row(1, Correct), row(5, Invalid)];
    assert_eq!(at_the_end(&bad, &[]), 3);
    assert_eq!(at_the_end(&bad, &[Stamp(3)]), 2, "an attempt that was interrupted ends the row");
    assert_eq!(at_the_end(&bad, &[Stamp(10)]), 0);
    assert_eq!(at_the_end(&[row(1, Invalid), row(2, Other)], &[]), 0);
}

#[test]
fn j04_a_cell_that_was_given_up_says_so_even_when_the_run_could_not() {
    let reason = |bad: usize, notes: &[&str]| {
        let counts = Counts { started: bad as u32, ended: bad as u32, ..Counts::default() };
        let notes = notes.iter().map(|note| note.to_string()).collect::<Vec<_>>();
        summary_of(counts, &rows(bad, Invalid, CallOk, Target), &notes).reason.unwrap()
    };
    assert_eq!(reason(19, &[]), "not collected yet");
    assert_eq!(reason(20, &[]), "stopped after 20 invalid or undecided attempts in a row");
    let said = "stopped after 20 invalid or undecided attempts in a row, 30 short";
    assert_eq!(reason(20, &[said]), said);
    assert_eq!(reason(20, &["it was not there"]), format!("it was not there; {}", reason(20, &[])));
}

#[test]
fn j05_a_cell_whose_counts_do_not_add_up_is_refused() {
    let protocol = protocol();
    let outcomes = rows(3, Correct, CallOk, Target);
    let refused = |counts: Counts| {
        let collected = Collected { counts, outcomes: &outcomes, ..Collected::default() };
        summarise(&protocol, protocol.cell("A-lab").unwrap(), collected).is_err()
    };
    let right = Counts { started: 6, interrupted: 1, bad: 2, ended: 3 };
    assert!(!refused(right));
    assert!(refused(Counts { started: 7, ..right }));
    assert!(refused(Counts { interrupted: 0, ..right }));
    assert!(refused(Counts { bad: 3, ..right }));
    assert!(refused(Counts { ended: 4, started: 7, ..right }), "an end line that was not judged");
}
