mod common;

use common::{protocol, protocol_json};
use lab::protocol::{Protocol, table};
use serde_json::{Value, json};

fn refused(edit: impl Fn(&mut Value)) -> String {
    let mut value = protocol_json();
    edit(&mut value);
    Protocol::parse(&value.to_string()).expect_err("it must be refused")
}

#[test]
fn a_protocol_whose_two_sides_look_alike_is_refused() {
    let pair = "latin>zh";
    assert!(refused(|p| p["pairs"][pair]["expect_target"] = json!(["nihao "])).contains("told apart"));
    assert!(refused(|p| p["pairs"][pair]["expect_target"] = json!([])).contains("empty"));
    assert!(refused(|p| p["pairs"][pair]["expect_source"] = json!("")).contains("empty"));
    assert!(refused(|p| p["pairs"][pair]["leak"]["tail"] = json!(["ihao "])).contains("told apart"));
}

#[test]
fn a_protocol_that_names_something_unknown_is_refused() {
    assert!(refused(|p| p["pairs"]["latin>zh"]["target"] = json!("ja")).contains("unknown source"));
    assert!(refused(|p| p["pairs"]["latin>zh"]["keys"] = json!(["ni"])).contains("unknown key"));
    assert!(refused(|p| p["pairs"]["latin>zh"]["keys"] = json!([])).contains("no keys"));
    assert!(refused(|p| p["cells"][0]["pair"] = json!("latin>ja")).contains("unknown pair"));
    assert!(refused(|p| p["cells"][0]["host"] = json!("word")).contains("unknown host"));
    assert!(refused(|p| p["expand"]["always"] = json!(["X"])).contains("unknown cell"));
    assert!(refused(|p| p["cells"][1]["id"] = json!("A-own")).contains("twice"));
    assert!(refused(|p| p["cells"][0]["surprise"] = json!(1)).contains("unknown field"));
}

#[test]
fn a_protocol_that_cannot_be_run_is_refused() {
    assert!(refused(|p| p["cells"][0]["path"] = json!("held")).contains("self-test path"));
    // Only the tool's own window can hand out an untouched field and report an internal mode.
    assert!(refused(|p| p["cells"][3]["start"] = json!("fresh")).contains("own window"));
    assert!(refused(|p| p["cells"][3]["start"] = json!("latin_mode")).contains("own window"));
    assert!(refused(|p| p["cells"][4]["start"] = json!("latin_mode")).contains("mode key"));
    assert!(refused(|p| p["block"] = json!(0)).contains("too small"));
}

#[test]
fn the_table_shows_every_cell_pair_and_source() {
    let table = table(&protocol());
    for id in ["A-own", "B-own", "C-own", "A-notepad", "ru-own", "back-own"] {
        assert_eq!(table.lines().filter(|line| line.starts_with(&format!("| {id} |"))).count(), 1, "{id}");
    }
    assert!(table.contains("| latin>zh | latin | zh | n i h a o space | \"nihao \" | \"你好\", \"拟好\" |"), "{table}");
    assert!(table.contains("| latin | layout | US | 0409:00000409 | enter a b c | \"\\nabc\" |"), "{table}");
}
