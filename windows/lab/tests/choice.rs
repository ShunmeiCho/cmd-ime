mod common;

use common::{protocol, protocol_json};
use lab::batch::{Choice, EXTRA, MAIN};
use lab::calibration::{Ends, wanted};
use lab::clock::Stamp;
use lab::protocol::Protocol;
use serde_json::json;

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn a_choice_the_protocol_has_no_cell_for_is_refused() {
    let mut json = protocol_json();
    json["cells"][1]["main"] = json!(false);
    json["cells"][1]["factors"] = json!(["delay"]);
    let protocol = Protocol::parse(&json.to_string()).unwrap();
    let check = |groups: &[&str], hosts: &[&str], cells: &[&str]| {
        let choice =
            Choice { groups: names(groups), hosts: names(hosts), cells: names(cells), expand: false, boot: Stamp(0) };
        choice.check(&protocol)
    };
    for (groups, hosts, cells) in [
        (&[MAIN][..], &[][..], &[][..]),
        (&[MAIN, "delay"], &[], &["A-lab", "B-lab"]),
        (&[MAIN], &["lab", "notepad"], &[]),
    ] {
        assert_eq!(check(groups, hosts, cells), Ok(()), "{groups:?} {hosts:?} {cells:?}");
    }
    for (groups, hosts, cells, unused) in [
        (&["mian"][..], &[][..], &[][..], "mian"),
        (&[MAIN, EXTRA], &[], &[], "extra"),
        (&[MAIN], &["notpad"], &[], "main, notpad"),
        (&[MAIN], &["lab", "vscode"], &[], "vscode"),
        (&[MAIN], &[], &["A-lab", "A-labb"], "A-labb"),
        (&[MAIN], &["notepad"], &["A-lab"], "main, notepad, A-lab"),
        (&[MAIN], &["lab"], &["A-lab", "A-notepad"], "A-notepad"),
        (&[MAIN], &[], &["B-lab"], "main, B-lab"),
    ] {
        let why = format!("no cell to be measured belongs to {unused}");
        assert_eq!(check(groups, hosts, cells), Err(why));
    }
}

#[test]
fn j04_a_self_test_of_nothing_is_refused_before_it_begins() {
    let protocol = protocol();
    let pair = |source: &str, target: &str| -> Ends { (source.into(), target.into()) };
    let tested = |hosts: &[&str], pairs: &[Ends]| {
        let tests = wanted(&protocol, &names(hosts), pairs)?;
        let count = |(host, pairs): &(&'static str, Vec<_>)| (*host, pairs.len());
        Ok::<_, String>(tests.iter().map(count).collect::<Vec<_>>())
    };
    assert_eq!(tested(&[], &[]).unwrap(), [("lab", 3), ("notepad", 1)], "the own window comes first");
    assert_eq!(tested(&["notepad"], &[pair("latin", "zh")]).unwrap(), [("notepad", 1)]);
    // The protocol has this pair and this host, but not together.
    assert!(tested(&["notepad"], &[pair("latin", "ru")]).unwrap_err().contains("notepad"));
    assert!(tested(&["lab", "notepad"], &[pair("latin", "ru")]).unwrap_err().contains("notepad"));
    assert!(tested(&["notepad"], &[pair("latin", "zh"), pair("latin", "ru")]).unwrap_err().contains("latin>ru"));
    assert!(tested(&["notpad"], &[]).unwrap_err().contains("notpad"));
    assert!(tested(&[], &[pair("latin", "ja")]).unwrap_err().contains("latin>ja"));
}
