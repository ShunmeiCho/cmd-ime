mod common;

use common::mock::{Event, Mock, Thief};
use common::{pinyin_pair, protocol};
use lab::clock::Stamp;
use lab::engine::{Halt, Trial, Unread, attempt, series};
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

/// Every start in every kind of application, and with everything that goes wrong on the way.
fn situations(protocol: &Protocol) -> Vec<(Mock, Trial<'_>)> {
    let desk = || Mock { source: "latin".into(), document: "earlier".into(), ..Mock::default() };
    let desks = [
        desk(),
        Mock { silent: true, ..desk() },
        Mock { holds_back: true, ..desk() },
        // The baseline cannot be typed.
        Mock { deaf_to: Some("latin".into()), ..desk() },
        // The probe produces nothing.
        Mock { deaf_to: Some("zh".into()), ..desk() },
        // The text never settles.
        Mock { restless: true, ..desk() },
        // The text is not committed in time.
        Mock { late_submit_us: 5_000_000, ..desk() },
        Mock { late_submit_us: 5_000_000, silent: true, ..desk() },
    ];
    let trials = starts().map(|(path, start)| trial(protocol, path, start));
    desks.iter().flat_map(|desk| trials.iter().map(|trial| (desk.clone(), trial.clone()))).collect()
}

/// The checks of a run that come next to anything but another one. In between nothing happens.
fn turning_points(log: &[Event]) -> Vec<usize> {
    let waiting = |event: Option<&Event>| matches!(event, Some(Event::Check(_)));
    let checks = log.iter().enumerate().filter(|(_, event)| matches!(event, Event::Check(_)));
    let turning =
        checks.enumerate().filter(|(_, (at, _))| !waiting(log.get(at.wrapping_sub(1))) || !waiting(log.get(at + 1)));
    turning.map(|(check, _)| check).collect()
}

#[test]
fn j03_no_key_is_pressed_after_the_focus_changed_at_any_step() {
    let protocol = protocol();
    for (desk, trial) in situations(&protocol) {
        let mut whole = desk.clone();
        attempt(&mut whole, &protocol, &trial).expect("nothing interferes");
        for thief in Thief::ALL {
            for at in turning_points(&whole.log) {
                let mut desk = Mock { lose_focus_at: Some(at), thief, ..desk.clone() };
                let halted = attempt(&mut desk, &protocol, &trial);
                let what = format!("{:?} {:?} {thief:?} check {at}: {:?}", trial.path, trial.start, desk.log);
                let lost = desk.log.iter().position(|event| *event == Event::Lost).unwrap();
                assert_eq!(desk.presses_after(lost), 0, "{what}");
                let Err(Halt::Focus(raw, why)) = halted else { panic!("it went on: {what}") };
                assert_eq!(why, format!("another {thief:?}"));
                assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Invalid);
                assert_eq!(desk.checks, at + 1, "it stopped at the first failed check: {what}");
            }
        }
    }
}

#[test]
fn j03_a_focus_that_was_away_only_while_the_document_was_asked_ends_the_run_too() {
    let protocol = protocol();
    for (desk, trial) in situations(&protocol) {
        let mut whole = desk.clone();
        attempt(&mut whole, &protocol, &trial).expect("nothing interferes");
        for at in 1..=whole.asked {
            let mut desk = Mock { no_answer_at: Some((at, Unread::Focus("another field".into()))), ..desk.clone() };
            let halted = attempt(&mut desk, &protocol, &trial);
            let lost = desk.log.iter().position(|event| *event == Event::Lost).unwrap();
            let what = format!("{:?} {:?} question {at}: {:?}", trial.path, trial.start, desk.log);
            assert_eq!(desk.presses_after(lost), 0, "{what}");
            let Err(Halt::Focus(raw, why)) = halted else { panic!("it went on: {what}") };
            assert_eq!(why, "another field");
            assert_eq!(raw.focus.as_ref().unwrap().last().unwrap().why.as_ref(), Some(&why));
            assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Invalid);
        }
    }
}

#[test]
fn j03_a_focus_that_was_away_for_a_moment_ends_the_run_whenever_that_was() {
    let protocol = protocol();
    for silent in [false, true] {
        for (path, start) in starts() {
            let desk = Mock { source: "latin".into(), silent, ..Mock::default() };
            let trial = trial(&protocol, path, start);
            let mut whole = desk.clone();
            attempt(&mut whole, &protocol, &trial).expect("nothing interferes");
            for (thief, from) in Thief::ALL.into_iter().cycle().zip((0..whole.now.0 as u64 - 10_000).step_by(3_000)) {
                let mut desk = Mock { away_from: Some(Stamp(0).after(from)), thief, ..desk.clone() };
                let halted = attempt(&mut desk, &protocol, &trial);
                let what = format!("{path:?} {start:?} {thief:?} away from {from} us: {:?}", desk.log);
                assert!(matches!(&halted, Err(Halt::Focus(..))), "it went on: {what}");
                let lost = desk.log.iter().position(|event| *event == Event::Lost).unwrap();
                assert_eq!(desk.presses_after(lost), 0, "{what}");
            }
        }
    }
}

/// The other window takes the focus and gives it back before the next look, for instance while the switch is
/// being called. The key that was on its way when that happened cannot be held back.
#[test]
fn j03_a_focus_that_only_the_window_noticed_losing_ends_the_run_at_the_next_key() {
    let protocol = protocol();
    let start = |(path, start)| (Mock { source: "latin".into(), ..Mock::default() }, trial(&protocol, path, start));
    for (desk, trial) in starts().map(start) {
        let mut whole = desk.clone();
        attempt(&mut whole, &protocol, &trial).expect("nothing interferes");
        for at in turning_points(&whole.log) {
            let mut desk = Mock { blip_after: Some(at + 1), ..desk.clone() };
            let mut halted = attempt(&mut desk, &protocol, &trial);
            let lost = desk.log.iter().position(|event| *event == Event::Lost).unwrap();
            let on_its_way = usize::from(matches!(desk.log.get(lost + 1), Some(Event::Press(_))));
            let after_it = halted.is_ok();
            if let Ok(raw) = &halted {
                // Nothing was pressed in this attempt any more. The next one says so before it does anything.
                assert!(raw.focus.as_ref().unwrap().iter().any(|check| check.step.as_deref() == Some("end")));
                halted = attempt(&mut desk, &protocol, &trial);
            }
            let what = format!("{:?} {:?} after check {at}: {:?}", trial.path, trial.start, desk.log);
            assert_eq!(desk.presses_after(lost), on_its_way, "{what}");
            let Err(Halt::Focus(raw, why)) = halted else { panic!("it went on: {what}") };
            assert_eq!(why, "the window lost the focus since the last check");
            assert!(!after_it || raw.focus.as_ref().unwrap().len() == 1, "not at the start: {what}");
            assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Invalid);
        }
    }
}

#[test]
fn j03_every_key_has_a_focus_check_of_its_own() {
    let protocol = protocol();
    for (mut desk, trial) in situations(&protocol) {
        let raw = attempt(&mut desk, &protocol, &trial).unwrap();
        let before = desk.log.windows(2).filter(|pair| matches!(pair[1], Event::Press(_))).map(|pair| &pair[0]);
        let before = before.collect::<Vec<_>>();
        assert_eq!(before.len(), desk.presses_after(0));
        assert!(before.iter().all(|event| **event == Event::Check(true)), "{:?}", desk.log);
        let steps = raw.focus.unwrap().into_iter().filter_map(|check| check.step).collect::<Vec<_>>();
        for key in 1..=raw.scancodes.unwrap().len() {
            assert!(steps.contains(&format!("key {key}")), "{steps:?}");
        }
        let has = |step: &str| steps.iter().any(|found| found == step);
        let typed = has("key 1");
        assert_eq!((has("switch"), has("end")), (typed, typed), "before the switch and after the last read: {steps:?}");
    }
}

#[test]
fn j03_a_target_that_is_active_from_the_start_is_selected_once() {
    let protocol = protocol();
    for (path, selections) in [(Path::Preset, 1), (Path::Pretended, 10)] {
        let mut desk = Mock { source: "latin".into(), ..Mock::default() };
        let raws = series(&mut desk, &protocol, &trial(&protocol, path, Start::Typed), 10).unwrap();
        assert_eq!(raws.len(), 10);
        let selected = desk.log.iter().filter(|event| matches!(event, Event::Select(_))).count();
        let switched = desk.log.iter().filter(|event| matches!(event, Event::Switch(_))).count();
        assert_eq!((selected, switched), (selections, 0), "{path:?}");
        let wanted = if path == Path::Preset { TextResult::Correct } else { TextResult::Old };
        for raw in &raws {
            assert_eq!(verdict(&protocol, &trial(&protocol, path, Start::Typed), raw), wanted);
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
fn what_a_failed_baseline_still_composes_does_not_run_into_the_next_attempt() {
    let mut json = common::protocol_json();
    json["sources"]["zh"]["baseline_keys"].as_array_mut().unwrap().pop();
    let protocol = Protocol::parse(&json.to_string()).unwrap();
    let back = protocol.pair("zh", "latin").unwrap().clone();
    let trial = Trial { pair: &back, ..trial(&protocol, Path::Both, Start::Typed) };
    let mut desk = Mock::default();
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!((raw.returns, desk.composing.as_str()), (Some(Vec::new()), ""), "nothing was switched");
}

#[test]
fn j03_no_key_is_pressed_after_somebody_intervened() {
    let protocol = protocol();
    for (desk, trial) in situations(&protocol) {
        let mut whole = desk.clone();
        attempt(&mut whole, &protocol, &trial).unwrap();
        // Before a check, and while the other program is asked for its field.
        for (at, during) in turning_points(&whole.log).into_iter().flat_map(|at| [(at, 0), (at, 1)]) {
            let mut desk = Mock { human_at: Some(2 * at + during), ..desk.clone() };
            let halted = attempt(&mut desk, &protocol, &trial);
            assert!(matches!(&halted, Err(Halt::Human(why)) if why == "the mouse moved"), "{halted:?}");
            assert_eq!((desk.asked_human, desk.checks), (2 * at + during + 1, at + during), "it stopped at once");
            assert!(during == 0 || matches!(desk.log.last(), Some(Event::Check(true))), "{:?}", desk.log);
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
        (&json!(false), &json!("another"), &json!("another Window"))
    );
}

#[test]
fn j03_the_record_says_what_had_the_focus_instead() {
    let protocol = protocol();
    for (thief, column) in [(Thief::Window, "window"), (Thief::Control, "control"), (Thief::Document, "document")] {
        let mut desk = Mock { source: "zh".into(), lose_focus_at: Some(3), thief, ..Mock::default() };
        let trial = trial(&protocol, Path::Both, Start::Typed);
        let Err(Halt::Focus(raw, _)) = attempt(&mut desk, &protocol, &trial) else { panic!("it went on") };
        let last = serde_json::to_value(raw.focus.unwrap().last().unwrap()).unwrap();
        for name in ["window", "control", "document"] {
            assert_eq!(last[name] == "another", name == column, "{thief:?}: {last}");
        }
    }
}
