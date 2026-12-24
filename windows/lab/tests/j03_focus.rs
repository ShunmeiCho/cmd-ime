mod common;

use common::mock::{Event, Mock};
use common::protocol;
use lab::engine::{Halt, Trial, attempt};
use lab::judge::{Expect, judge};
use lab::model::{Path, Raw, TextResult};
use lab::protocol::{Protocol, Start};

fn trial(protocol: &Protocol, path: Path, start: Start) -> Trial<'_> {
    Trial { path, pair: &protocol.pairs["latin>zh"], start, interval_ms: 200, native_mode: Some("open,native".into()) }
}

fn verdict(protocol: &Protocol, trial: &Trial, raw: &Raw) -> TextResult {
    let expect = Expect::new(protocol, trial.path, trial.start, trial.pair, common::calibrated());
    judge(raw, &expect).text
}

fn starts() -> [(Path, Start); 5] {
    [
        (Path::C, Start::Typed),
        (Path::C, Start::Fresh),
        (Path::C, Start::LatinMode),
        (Path::NotSwitched, Start::Typed),
        (Path::Held, Start::Typed),
    ]
}

#[test]
fn j03_no_key_is_pressed_after_the_focus_changed_at_any_step() {
    let protocol = protocol();
    for (path, start) in starts() {
        let trial = trial(&protocol, path, start);
        let mut whole = Mock { document: "earlier".into(), source: "latin".into(), ..Mock::default() };
        attempt(&mut whole, &protocol, &trial).expect("nothing interferes");
        assert!(whole.checks > trial.pair.keys.len(), "{path:?} {start:?}: only {} checks", whole.checks);
        for at in 0..whole.checks {
            let mut desk = Mock { source: "latin".into(), lose_focus_at: Some(at), ..Mock::default() };
            let halted = attempt(&mut desk, &protocol, &trial);
            let Err(Halt::Focus(raw, why)) = halted else { panic!("{path:?} {start:?} check {at}: {halted:?}") };
            assert_eq!(why, "another window");
            assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Invalid);
            let lost = desk.log.iter().position(|event| *event == Event::Check(false)).unwrap();
            assert_eq!(desk.presses_after(lost), 0, "{path:?} {start:?} check {at}: {:?}", desk.log);
            assert_eq!(desk.checks, at + 1, "it stopped at the first failed check");
        }
    }
}

#[test]
fn j03_every_key_has_its_own_focus_check() {
    let protocol = protocol();
    for (path, start) in starts() {
        let mut desk = Mock { source: "latin".into(), ..Mock::default() };
        attempt(&mut desk, &protocol, &trial(&protocol, path, start)).unwrap();
        for (index, event) in desk.log.iter().enumerate() {
            if matches!(event, Event::Press(_)) {
                assert_eq!(desk.log[index - 1], Event::Check(true), "{path:?} {start:?}: {:?}", desk.log);
            }
        }
    }
}

#[test]
fn j03_no_key_is_pressed_after_somebody_intervened() {
    let protocol = protocol();
    for (path, start) in starts() {
        let trial = trial(&protocol, path, start);
        let mut whole = Mock { source: "latin".into(), ..Mock::default() };
        attempt(&mut whole, &protocol, &trial).unwrap();
        for at in 0..whole.asked_human {
            let mut desk = Mock { source: "latin".into(), human_at: Some(at), ..Mock::default() };
            let halted = attempt(&mut desk, &protocol, &trial);
            assert!(matches!(&halted, Err(Halt::Human(why)) if why == "the mouse moved"), "{halted:?}");
            assert_eq!(desk.asked_human, at + 1, "it stopped at once");
        }
    }
}

#[test]
fn an_attempt_reads_only_what_came_after_the_switch() {
    let protocol = protocol();
    let trial = trial(&protocol, Path::C, Start::Typed);
    let mut desk = Mock { document: "earlier".into(), source: "zh".into(), ..Mock::default() };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(raw.baseline.as_ref().unwrap().text.as_deref(), Some("\nabc"));
    assert_eq!(raw.reads.as_ref().unwrap().last().unwrap().text.as_deref(), Some("你好"));
    assert_eq!((raw.events_expected, raw.events_injected), (Some(12), Some(12)));
    assert_eq!(raw.keys.as_ref().unwrap().len(), 12);
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Correct);
    assert_eq!(desk.log.iter().filter(|event| matches!(event, Event::Switch(_))).count(), 1);
}

#[test]
fn an_attempt_keeps_only_the_composition_of_its_probe() {
    let protocol = protocol();
    let back = protocol.pairs["zh>latin"].clone();
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let trial = Trial { pair: &back, ..trial(&protocol, Path::NotSwitched, Start::Typed) };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(raw.composition.unwrap().len(), 1, "the baseline composed as well");
}

#[test]
fn a_switch_that_only_claims_to_work_reads_as_old() {
    let protocol = protocol();
    let trial = trial(&protocol, Path::C, Start::Typed);
    let mut desk = Mock { source: "zh".into(), broken: true, ..Mock::default() };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Old);
}

#[test]
fn the_first_key_waits_for_the_interval() {
    let protocol = protocol();
    for interval_ms in [0, 200, 500] {
        let mut trial = trial(&protocol, Path::C, Start::Typed);
        trial.interval_ms = interval_ms;
        let raw = attempt(&mut Mock { source: "zh".into(), ..Mock::default() }, &protocol, &trial).unwrap();
        let switched = raw.calls.unwrap().last().unwrap().done_us;
        let waited = raw.keys.unwrap()[0].at_us - switched;
        let wanted = u64::from(interval_ms) * 1000;
        assert!((wanted..wanted + 5_000).contains(&waited), "{interval_ms} ms: {waited} us");
    }
}

#[test]
fn an_untyped_start_types_nothing_before_the_probe() {
    let protocol = protocol();
    let trial = trial(&protocol, Path::C, Start::Fresh);
    let mut desk = Mock { document: "old text".into(), source: "zh".into(), ..Mock::default() };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(desk.presses_after(0), 6);
    assert_eq!(desk.log[1..3], [Event::Renew, Event::Select("latin".into())]);
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Correct);
}

#[test]
fn the_latin_mode_start_is_prepared_and_put_back() {
    let protocol = protocol();
    let trial = trial(&protocol, Path::C, Start::LatinMode);
    let mut desk = Mock { source: "latin".into(), ..Mock::default() };
    let raw = attempt(&mut desk, &protocol, &trial).unwrap();
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Old);
    assert_eq!(raw.state_before.unwrap().mode.as_deref(), Some("open,latin"));
    assert!(!desk.latin_mode, "the mode was put back");
}

#[test]
fn the_latin_mode_start_is_invalid_when_the_mode_does_not_move() {
    let protocol = protocol();
    let mut trial = trial(&protocol, Path::C, Start::LatinMode);
    trial.native_mode = None;
    let raw = attempt(&mut Mock { source: "latin".into(), ..Mock::default() }, &protocol, &trial).unwrap();
    assert_eq!(verdict(&protocol, &trial, &raw), TextResult::Invalid);
}
