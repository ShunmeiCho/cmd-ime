mod common;

use common::mock::{Event, Mock};
use common::{pinyin_pair, protocol};
use lab::engine::{Depth, Halt, Trial, attempt};
use lab::judge::{Expect, judge};
use lab::model::{Path, Raw, Start, TextResult};
use lab::protocol::Protocol;
use serde_json::json;

fn trial(protocol: &Protocol, path: Path, start: Start) -> Trial<'_> {
    Trial { path, pair: pinyin_pair(protocol), start, delay_ms: 200, native_mode: Some("open,native".into()) }
}

fn verdict(protocol: &Protocol, trial: &Trial, raw: &Raw) -> TextResult {
    let expect = Expect::new(protocol, trial.path, trial.start, "lab", trial.pair, common::calibrated());
    judge(raw, &expect).text
}

fn starts() -> [(Path, Start); 5] {
    [
        (Path::Both, Start::Typed),
        (Path::Both, Start::Fresh),
        (Path::Both, Start::LatinMode),
        (Path::Pretended, Start::Typed),
        (Path::Preset, Start::Typed),
    ]
}

/// Every start, in an application that says what is committed and in one that has to be asked.
fn both_ways() -> impl Iterator<Item = (bool, Path, Start)> {
    [false, true].into_iter().flat_map(|silent| starts().map(|(path, start)| (silent, path, start)))
}

#[test]
fn j03_no_key_is_pressed_after_the_focus_changed_at_any_step() {
    let protocol = protocol();
    for (silent, path, start) in both_ways() {
        let trial = trial(&protocol, path, start);
        let mut whole = Mock { silent, document: "earlier".into(), source: "latin".into(), ..Mock::default() };
        attempt(&mut whole, &protocol, &trial).expect("nothing interferes");
        assert!(whole.checks > trial.pair.keys.len(), "{path:?} {start:?}: only {} checks", whole.checks);
        for at in 0..whole.checks {
            let mut desk = Mock { silent, source: "latin".into(), lose_focus_at: Some(at), ..Mock::default() };
            let halted = attempt(&mut desk, &protocol, &trial);
            let Err(Halt::Focus(raw, why)) = halted else { panic!("{path:?} {start:?} check {at}: {halted:?}") };
            assert_eq!(why, "another window");
            assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Invalid);
            let lost = desk.log.iter().position(|event| matches!(event, Event::Check(false, _))).unwrap();
            assert_eq!(desk.presses_after(lost), 0, "{path:?} {start:?} check {at}: {:?}", desk.log);
            assert_eq!(desk.checks, at + 1, "it stopped at the first failed check");
        }
    }
}

#[test]
fn j03_every_key_has_its_own_focus_check() {
    let protocol = protocol();
    for (silent, path, start) in both_ways() {
        let mut desk = Mock { silent, source: "latin".into(), ..Mock::default() };
        let raw = attempt(&mut desk, &protocol, &trial(&protocol, path, start)).unwrap();
        let checks = desk.log.windows(2).filter(|pair| matches!(pair[1], Event::Press(_))).map(|pair| &pair[0]);
        let checks = checks.collect::<Vec<_>>();
        // Only the first key of the probe gets the cheap check, because the delay is being measured.
        let cheap = checks.iter().filter(|check| ***check == Event::Check(true, Depth::Quick)).count();
        let whole = checks.iter().filter(|check| ***check == Event::Check(true, Depth::Full)).count();
        assert_eq!((cheap, whole), (1, checks.len() - 1), "{path:?} {start:?}: {:?}", desk.log);
        let steps = raw.focus.unwrap().into_iter().map(|check| check.step).collect::<Vec<_>>();
        for key in 1..=6 {
            assert!(steps.contains(&format!("key {key}")), "{steps:?}");
        }
    }
}

#[test]
fn what_is_still_being_composed_does_not_run_into_the_next_attempt() {
    let protocol = protocol();
    let mut open = pinyin_pair(&protocol).clone();
    open.keys.pop();
    let trial = Trial { pair: &open, ..trial(&protocol, Path::Both, Start::Typed) };
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!((raw.stable, raw.committed), (Some(true), Some(false)));
    assert_eq!(desk.composing, "");
}

#[test]
fn j03_no_key_is_pressed_after_somebody_intervened() {
    let protocol = protocol();
    for (silent, path, start) in both_ways() {
        let trial = trial(&protocol, path, start);
        let mut whole = Mock { silent, source: "latin".into(), ..Mock::default() };
        attempt(&mut whole, &protocol, &trial).unwrap();
        for at in 0..whole.asked_human {
            let mut desk = Mock { silent, source: "latin".into(), human_at: Some(at), ..Mock::default() };
            let halted = attempt(&mut desk, &protocol, &trial);
            assert!(matches!(&halted, Err(Halt::Human(why)) if why == "the mouse moved"), "{halted:?}");
            assert_eq!(desk.asked_human, at + 1, "it stopped at once");
        }
    }
}

#[test]
fn an_attempt_reads_only_what_came_after_the_switch() {
    let protocol = protocol();
    let trial = trial(&protocol, Path::Both, Start::Typed);
    let mut desk = Mock { document: "earlier".into(), source: "zh".into(), ..Mock::default() };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(raw.baseline_text.as_deref(), Some("\nabc"));
    assert_eq!(raw.reads.as_ref().unwrap().last().unwrap().text, "你好");
    assert_eq!((raw.expected_events, raw.injected_events), (Some(12), Some(12)));
    assert_eq!(raw.scancodes, Some(vec![0x31, 0x17, 0x23, 0x1e, 0x18, 0x39]));
    assert_eq!(raw.returns, Some(vec!["0x00000000".into(), "0x1".into()]));
    assert_eq!(raw.mode_numbers.as_ref().unwrap().len(), 2, "before and after typing");
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Correct);
    assert_eq!(desk.log.iter().filter(|event| matches!(event, Event::Switch(_))).count(), 1);
}

#[test]
fn an_attempt_keeps_only_the_composition_of_its_probe() {
    let protocol = protocol();
    let back = protocol.pair("zh", "latin").unwrap().clone();
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let trial = Trial { pair: &back, ..trial(&protocol, Path::Pretended, Start::Typed) };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(raw.composition.unwrap().len(), 1, "the baseline composed as well");
}

#[test]
fn a_switch_that_only_claims_to_work_reads_as_old() {
    let protocol = protocol();
    let trial = trial(&protocol, Path::Both, Start::Typed);
    let mut desk = Mock { source: "zh".into(), broken: true, ..Mock::default() };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Old);
}

#[test]
fn the_first_key_waits_for_the_delay() {
    let protocol = protocol();
    for delay_ms in [0, 200, 500] {
        let mut trial = trial(&protocol, Path::Both, Start::Typed);
        trial.delay_ms = delay_ms;
        let raw = attempt(&mut Mock { source: "zh".into(), ..Mock::default() }, &protocol, &trial).unwrap();
        let switched = raw.calls.unwrap().last().unwrap().done;
        let waited = raw.key_times.unwrap()[0].since(switched);
        let wanted = u64::from(delay_ms) * 1000;
        assert!((wanted..wanted + 5_000).contains(&waited), "{delay_ms} ms: {waited} us");
    }
}

#[test]
fn an_untyped_start_types_nothing_before_the_probe() {
    let protocol = protocol();
    let trial = trial(&protocol, Path::Both, Start::Fresh);
    let mut desk = Mock { document: "old text".into(), source: "zh".into(), ..Mock::default() };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(desk.presses_after(0), 6);
    assert_eq!(desk.log[1..3], [Event::Renew, Event::Select("latin".into())]);
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Correct);
}

#[test]
fn the_latin_mode_start_is_prepared_and_put_back() {
    let protocol = protocol();
    let trial = trial(&protocol, Path::Both, Start::LatinMode);
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Old);
    assert_eq!(raw.pre.unwrap()["mode"], "open,latin");
    assert!(!desk.latin_mode, "the mode was put back");
}

#[test]
fn the_latin_mode_start_is_invalid_when_the_mode_does_not_move() {
    let protocol = protocol();
    let mut trial = trial(&protocol, Path::Both, Start::LatinMode);
    trial.native_mode = None;
    let raw = attempt(&mut Mock { source: "latin".into(), ..Mock::default() }, &protocol, &trial).unwrap();
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Invalid);
}

#[test]
fn what_an_attempt_did_not_reach_is_recorded_as_not_reached() {
    let protocol = protocol();
    let trial = trial(&protocol, Path::Both, Start::Typed);
    let mut desk = Mock { source: "zh".into(), lose_focus_at: Some(3), ..Mock::default() };
    let Err(Halt::Focus(raw, _)) = attempt(&mut desk, &protocol, &trial) else { panic!("it went on") };
    let row = serde_json::to_value(&raw).unwrap();
    assert_eq!((&row["returns"], &row["scancodes"], &row["reads"]), (&json!([]), &json!([]), &json!([])));
    assert_eq!((&row["pre"], &row["post"]), (&common::unread(), &common::unread()));
    assert_eq!((&row["expected_events"], &row["injected_events"]), (&json!(12), &json!(0)));
    assert_eq!((&row["submit_time"], &row["commit_evidence"]), (&json!(null), &json!("not reached")));
    assert_eq!((&row["baseline_text"], &row["permission"]), (&json!(""), &json!("target not above tool")));
    assert_eq!((&row["composition"], &row["stable"], &row["committed"]), (&json!([]), &json!(false), &json!(false)));
    let last = row["focus"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&last["ok"], &last["window"], &last["why"]),
        (&json!(false), &json!("another"), &json!("another window"))
    );
}
