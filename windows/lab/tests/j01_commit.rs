//! In a host that does not say whether its text is committed, the tool's own window has to have
//! seen the same text committed.

mod common;

use common::*;
use lab::calibration::{Calibration, Committed};
use serde_json::{Value, json};

fn composed(preedits: &[&str]) -> Value {
    preedits.iter().map(|text| json!({"kind": "composition", "preedit": text, "result": null})).collect()
}

fn calibration(host: &str, preedits: &[&str]) -> Calibration {
    let old = raw_json("nihao ");
    let held = with(raw_json("你好"), "composition", composed(preedits));
    let tail = with(raw_json("爱好"), "composition", composed(&["i", "i'hao"]));
    serde_json::from_value(json!({
        "host": host, "pair": "latin>zh", "probe": protocol_json()["pairs"]["latin>zh"],
        "finished": "2027-01-01T00:00:00.000Z",
        "not_switched": [old], "held": [held], "tail": [tail]
    }))
    .expect("a calibration")
}

fn learned(host: &str, preedits: &[&str]) -> Committed {
    let mut committed = Committed::default();
    committed.learn(&calibration(host, preedits), &protocol());
    committed
}

#[test]
fn j01_a_text_the_own_window_saw_committed_is_accepted() {
    let committed = learned("own", &["n", "ni'hao"]);
    for text in ["nihao ", "你好", "爱好", "n爱好"] {
        assert!(committed.covers(text), "{text}");
    }
}

#[test]
fn j01_an_unknown_text_or_one_seen_during_composition_is_not_accepted() {
    let committed = learned("own", &["n", "ni'hao", "你好"]);
    for text in ["", "你好", "n你好", "拟好", "nihao", "nihao你好"] {
        assert!(!committed.covers(text), "{text}");
    }
}

#[test]
fn j01_other_hosts_and_unconfirmed_texts_teach_nothing() {
    assert!(!learned("notepad", &[]).covers("你好"));
    let mut calibration = calibration("own", &[]);
    calibration.held[0].commit.as_mut().unwrap().confirmed = false;
    let mut committed = Committed::default();
    committed.learn(&calibration, &protocol());
    assert!(!committed.covers("你好"));
    assert!(committed.covers("nihao "));
}
