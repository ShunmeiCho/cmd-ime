//! Text that is still being composed is not taken for committed: the application says so, or the
//! Enter key pressed after the text does not start a new line.

mod common;

use common::mock::{Event, Mock};
use common::*;
use lab::engine::{Trial, Unread, attempt};
use lab::judge::{Expect, judge, waits_for_commit};
use lab::model::{Path, Raw, Start, TextResult};
use lab::protocol::{HOSTS, Pair, Protocol, says_committed};
use serde_json::{Value, json};

const ENTER: u16 = 0x1c;

fn run(desk: &mut Mock, protocol: &Protocol, pair: &Pair) -> (Raw, TextResult) {
    let trial = Trial { path: Path::Both, pair, start: Start::Typed, delay_ms: 200, native_mode: None };
    let raw = attempt(desk, protocol, &trial).expect("nothing interferes");
    let host = if desk.silent { "notepad" } else { "lab" };
    let expect = Expect::new(protocol, trial.path, trial.start, host, pair, calibrated());
    let text = judge(&raw, &expect).text;
    (raw, text)
}

fn unsubmitted(pair: &Pair) -> Pair {
    let mut pair = pair.clone();
    pair.keys.pop();
    pair
}

#[test]
fn j01_a_new_line_after_the_text_proves_that_it_was_committed() {
    let protocol = protocol();
    let mut desk = Mock { silent: true, ..Mock::default() };
    let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
    assert_eq!(text, TextResult::Correct);
    assert_eq!(raw.after_enter.unwrap().text, "你好\n");
    assert_eq!((raw.committed, raw.expected_events), (Some(true), Some(12)), "the Enter key is not part of the probe");
    let old = run(&mut Mock { silent: true, broken: true, ..Mock::default() }, &protocol, pinyin_pair(&protocol));
    assert_eq!(old.1, TextResult::Old);
}

#[test]
fn j01_an_enter_key_that_only_ends_the_composition_proves_nothing() {
    let protocol = protocol();
    let mut desk = Mock { silent: true, ..Mock::default() };
    let (raw, text) = run(&mut desk, &protocol, &unsubmitted(pinyin_pair(&protocol)));
    assert_eq!(text, TextResult::Undecided);
    assert_eq!(raw.after_enter.unwrap().text, "nihao");
    assert_eq!((raw.stable, raw.committed), (Some(true), Some(false)));
}

#[test]
fn j01_an_application_that_says_so_is_not_sent_another_key() {
    let protocol = protocol();
    let mut desk = Mock::default();
    let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
    assert_eq!((&raw.after_enter, text), (&None, TextResult::Correct));
    assert_eq!(raw.reads.unwrap().len(), 5, "it was not read any longer than it takes to settle");
    // The baseline starts with one.
    assert_eq!(desk.log.iter().filter(|event| **event == Event::Press(ENTER)).count(), 1);
    let (raw, text) = run(&mut Mock::default(), &protocol, &unsubmitted(pinyin_pair(&protocol)));
    assert_eq!((raw.committed, text), (Some(false), TextResult::Undecided));
}

#[test]
fn j01_letters_that_are_held_back_do_not_run_into_the_next_attempt() {
    let protocol = protocol();
    let mut desk = Mock { holds_back: true, ..Mock::default() };
    let (raw, text) = run(&mut desk, &protocol, &unsubmitted(pinyin_pair(&protocol)));
    assert_eq!((raw.committed, text), (Some(false), TextResult::Empty), "no text, so none was committed");
    assert_eq!(run(&mut desk, &protocol, pinyin_pair(&protocol)).1, TextResult::Correct);
}

#[test]
fn j01_a_stored_confirmation_has_to_show_the_new_line() {
    let protocol = protocol();
    let judge = |value| judge(&raw(value), &Expect { host: "notepad", ..expect(&protocol, Path::Message) }).text;
    let judged = |after: Value| judge(with(confirmed(raw_json("你好")), "after_enter", after));
    assert_eq!(judged(read_at(700, "你好\r\n")), TextResult::Correct);
    assert_eq!(judged(json!(null)), TextResult::Undecided, "it was never asked for");
    let failed = with(read_at(700, "你好\n"), "ok", json!(false));
    for wrong in [read_at(700, "你好"), read_at(700, "你好\n\n"), read_at(700, "\n"), failed] {
        assert_eq!(judged(wrong.clone()), TextResult::Undecided, "{wrong}");
    }
    assert_eq!(judged(json!("你好\n")), TextResult::Undecided, "a field of the wrong type");

    // The text was last read 500 ms after the commit key; the new line may take three seconds.
    let timed = |enter: Value, read: i64| {
        judge(with(with(confirmed(raw_json("你好")), "enter_time", enter), "after_enter", read_at(read, "你好\n")))
    };
    assert_eq!(timed(after_commit(500), 500), TextResult::Correct);
    assert_eq!(timed(after_commit(500), 3500), TextResult::Correct);
    assert_eq!(timed(after_commit(500), 3501), TextResult::Undecided, "the time was up");
    assert_eq!(timed(after_commit(600), 599), TextResult::Undecided, "read before the key");
    assert_eq!(timed(after_commit(499), 700), TextResult::Undecided, "pressed before the text had settled");
    assert_eq!(timed(json!(null), 700), TextResult::Undecided, "nobody knows when it was pressed");
    for events in [json!(0), json!(1), json!(null)] {
        assert_eq!(judge(with(confirmed(raw_json("你好")), "enter_events", events)), TextResult::Undecided);
    }
}

/// The time for reading ends 3000 ms after the commit key. A read that came later says nothing about the text, and
/// so nothing about whether the Enter key was sent after the last look at it.
#[test]
fn j01_a_read_after_the_time_was_up_takes_nothing_away_from_the_enter_key() {
    let protocol = protocol();
    for host in ["notepad", "vscode"] {
        let expect = Expect { host, ..expect(&protocol, Path::Message) };
        let attempt = |text: &str, extra: &[Value], enter: i64, after: Value| {
            let reads = [2600, 2800, 3000].map(|ms| read_at(ms, text)).into_iter().chain(extra.iter().cloned());
            let row = with(confirmed(raw_json(text)), "reads", reads.collect());
            raw(with(with(row, "enter_time", after_commit(enter)), "after_enter", after))
        };
        for extra in [&[][..], &[read_at(3100, "你好")], &[read_at(3100, "nihao ")], &[failed_read_at(3100)]] {
            let judged = |enter| judge(&attempt("你好", extra, enter, read_at(3200, "你好\n")), &expect).text;
            assert_eq!(judged(3010), TextResult::Correct, "{host}, {extra:?}");
            assert_eq!(judged(2999), TextResult::Undecided, "{host}, {extra:?}: before the last read that counts");

            // The other use of the same key: the input method kept it for all of its time.
            let mut open = attempt("nihao", extra, 3010, read_at(6010, "nihao"));
            open.committed = Some(false);
            assert!(waits_for_commit(&open, &expect), "{host}, {extra:?}");
        }
    }
}

#[test]
fn j01_the_record_says_whether_the_enter_key_was_injected() {
    let protocol = protocol();
    for (swallows_enter, events, wanted) in [(false, 2, TextResult::Correct), (true, 0, TextResult::Undecided)] {
        let mut desk = Mock { silent: true, swallows_enter, ..Mock::default() };
        let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
        assert_eq!((&serde_json::to_value(&raw).unwrap()["enter_events"], text), (&json!(events), wanted));
        let mut desk = Mock { silent: true, swallows_enter, ..Mock::default() };
        let (raw, _) = run(&mut desk, &protocol, &unsubmitted(pinyin_pair(&protocol)));
        assert_eq!(serde_json::to_value(&raw).unwrap()["enter_events"], events);
    }
}

#[test]
fn j01_a_new_line_that_comes_too_late_proves_nothing() {
    let protocol = protocol();
    for (late_enter_us, wanted) in [(2_900_000, TextResult::Correct), (3_050_000, TextResult::Undecided)] {
        let mut desk = Mock { silent: true, late_enter_us, ..Mock::default() };
        let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
        assert_eq!((raw.committed, text), (Some(wanted == TextResult::Correct), wanted));
    }
}

#[test]
fn j01_text_that_comes_late_is_waited_for() {
    let protocol = protocol();
    for silent in [false, true] {
        let mut desk = Mock { silent, late_us: 1_500_000, ..Mock::default() };
        let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
        assert_eq!(raw.reads.unwrap()[5].text, "", "more reads than settle a text");
        assert_eq!(text, TextResult::Correct, "silent: {silent}");
    }
}

#[test]
fn j01_a_composition_that_stands_still_is_waited_for() {
    let protocol = protocol();
    let mut desk = Mock { late_submit_us: 1_500_000, ..Mock::default() };
    let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
    assert_eq!(raw.reads.unwrap()[5].text, "nihao", "it would count as settled");
    assert_eq!(text, TextResult::Correct);
}

#[test]
fn j01_an_application_that_gave_no_answer_is_asked_again() {
    let protocol = protocol();
    let mut whole = Mock::default();
    run(&mut whole, &protocol, pinyin_pair(&protocol));
    for at in 1..=whole.asked {
        let mut desk = Mock { no_answer_at: Some((at, Unread::Failed("busy".into()))), ..Mock::default() };
        let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
        // Nothing is typed into a document that could not be read at the start.
        let wanted = if at == 1 { ("not reached", TextResult::Invalid) } else { ("mock", TextResult::Correct) };
        assert_eq!((raw.commit_evidence.as_deref().unwrap(), text), wanted, "question {at}");
    }
}

#[test]
fn j01_text_that_never_stands_still_ends_with_the_time() {
    let protocol = protocol();
    for silent in [false, true] {
        let mut desk = Mock { silent, restless: true, ..Mock::default() };
        let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
        assert_eq!((raw.stable, raw.committed, text), (Some(false), Some(false), TextResult::Undecided));
    }
}

/// The time runs from the commit key in the record, however long it took to inject and to read.
#[test]
fn j01_reading_ends_with_the_first_read_when_the_time_is_up() {
    let protocol = protocol();
    let speeds = [(5_000, 3_300), (100_000, 0)];
    for (late_us, (press_us, read_us)) in
        (2_400_000..3_200_000).step_by(20_000).flat_map(|late_us| speeds.map(|speed| (late_us, speed)))
    {
        let mut desk = Mock { late_us, press_us, read_us, ..Mock::default() };
        let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
        let since = |at: &lab::model::ReadBack| at.time.since(raw.submit_time.unwrap());
        let reads = raw.reads.as_ref().unwrap();
        assert!(reads[..reads.len() - 1].iter().all(|read| since(read) < 3_000_000), "{late_us}");
        assert!(read_us > 0 || since(reads.last().unwrap()) <= 3_000_000, "one read comes just when the time is up");
        let shown = reads.iter().find(|read| read.text == "你好").map(since);
        let in_time = shown.is_some_and(|first| since(reads.last().unwrap()) - first >= 400_000);
        assert_eq!(text == TextResult::Correct, in_time, "{late_us}: {text:?}");
    }
}

#[test]
fn only_hosts_that_answer_are_asked() {
    assert_eq!(HOSTS.map(says_committed), [true, false, true, false, true]);
}

#[test]
fn j01_nothing_at_all_is_only_found_when_the_time_is_up() {
    let protocol = protocol();
    let mut desk = Mock { deaf_to: Some("zh".into()), ..Mock::default() };
    let (raw, text) = run(&mut desk, &protocol, pinyin_pair(&protocol));
    assert_eq!(text, TextResult::Empty);
    let waited = raw.reads.as_ref().unwrap().last().unwrap().time.since(raw.submit_time.unwrap());
    assert!((3_000_000..3_200_000).contains(&waited), "{waited}");
    let mut silent = Mock { silent: true, deaf_to: Some("zh".into()), ..Mock::default() };
    assert_eq!(run(&mut silent, &protocol, pinyin_pair(&protocol)).1, TextResult::Empty);
    assert_eq!(silent.log.iter().filter(|event| **event == Event::Press(ENTER)).count(), 1, "only the baseline's");
    let too_early = with(raw_json(""), "reads", json!([read_at(100, ""), read_at(300, ""), read_at(500, "")]));
    assert_eq!(judge(&common::raw(too_early), &expect(&protocol, Path::Message)).text, TextResult::Undecided);
}
