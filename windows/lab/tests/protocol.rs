mod common;

use common::{protocol, protocol_json};
use lab::protocol::Protocol;
use serde_json::{Value, json};

fn refused(edit: impl Fn(&mut Value)) -> String {
    let mut value = protocol_json();
    edit(&mut value);
    Protocol::parse(&value.to_string()).expect_err("it must be refused")
}

#[test]
fn a_protocol_whose_two_sides_look_alike_is_refused() {
    assert!(refused(|p| p["pairs"][0]["expected_target"] = json!("nihao ")).contains("told apart"));
    assert!(refused(|p| p["pairs"][0]["expected_target"] = json!("")).contains("empty"));
    assert!(refused(|p| p["pairs"][0]["expected_source"] = json!("")).contains("empty"));
    assert!(refused(|p| p["pairs"][0]["leak"]["tail"] = json!("ihao ")).contains("told apart"));
    assert!(refused(|p| p["pairs"][0]["leak"]["head"] = json!("")).contains("empty"));
}

#[test]
fn a_protocol_that_names_something_unknown_is_refused() {
    assert!(refused(|p| p["pairs"][0]["target"] = json!("ja")).contains("unknown source"));
    assert!(refused(|p| p["pairs"][0]["keys"] = json!(["ni"])).contains("unknown key"));
    assert!(refused(|p| p["pairs"][0]["keys"] = json!([])).contains("no keys"));
    assert!(refused(|p| p["pairs"][1]["target"] = json!("zh")).contains("twice"));
    assert!(refused(|p| p["cells"][0]["target"] = json!("ja")).contains("unknown pair"));
    assert!(refused(|p| p["cells"][0]["host"] = json!("word")).contains("unknown host"));
    assert!(refused(|p| p["expand"]["hosts"] = json!(["word"])).contains("unknown host"));
    assert!(refused(|p| p["cells"][1]["id"] = json!("A-lab")).contains("twice"));
    assert!(refused(|p| p["cells"][0]["version"] = json!("6")).contains("belongs to version 6"));
    assert!(refused(|p| p["cells"][0]["factors"] = json!(["weather"])).contains("unknown factor"));
    assert!(refused(|p| p["settle"]["surprise"] = json!(1)).contains("unknown field"));
}

#[test]
fn a_protocol_that_cannot_be_run_is_refused() {
    assert!(refused(|p| p["cells"][0]["path"] = json!("预切")).contains("self-test path"));
    // Only the tool's own window can hand out an untouched field and report an internal mode.
    assert!(refused(|p| p["cells"][3]["state"] = json!("没打过")).contains("own window"));
    assert!(refused(|p| p["cells"][3]["state"] = json!("输入法停在内部英文模式")).contains("own window"));
    assert!(refused(|p| p["cells"][4]["state"] = json!("输入法停在内部英文模式")).contains("mode key"));
    assert!(refused(|p| p["block"] = json!(0)).contains("too small"));
}

#[test]
fn a_version_that_replaces_another_says_what_changed() {
    let with_earlier = |p: &mut Value| {
        let earlier = p.clone();
        p["version"] = json!("8");
        for cell in p["cells"].as_array_mut().unwrap() {
            cell["version"] = json!("8");
        }
        p["earlier"] = json!([earlier]);
    };
    assert!(refused(with_earlier).contains("what changed"));
    let mut value = protocol_json();
    with_earlier(&mut value);
    value["changes"] = json!("nothing");
    let protocol = Protocol::parse(&value.to_string()).unwrap();
    assert_eq!(protocol.version("7").unwrap().cells.len(), 6);
    assert!(protocol.version("6").is_none());
    let itself = |p: &mut Value| {
        p["changes"] = json!("nothing");
        p["earlier"] = json!([protocol_json()]);
    };
    assert!(refused(itself).contains("not simply an earlier one"));
}

#[test]
fn the_protocol_is_the_one_block_of_json_in_a_text() {
    let block = format!("\n```json\n{:#}\n```\n", protocol_json());
    let parse = |text: String| Protocol::parse(&text);
    assert_eq!(parse(format!("# Protocol\n{block}\nWhy: ...\n")).unwrap().version, protocol().version);
    assert!(parse("# Protocol\n".into()).unwrap_err().contains("no block"));
    assert!(parse(format!("# Protocol\n{block}{block}")).unwrap_err().contains("more than one"));
    assert!(parse("# Protocol\n\n```json\n{}\n".into()).unwrap_err().contains("does not end"));
}
