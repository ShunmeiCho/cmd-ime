mod common;

use std::collections::BTreeSet;

use common::{protocol, protocol_json};
use lab::model::{Path, Start};
use lab::protocol::{Cell, HOSTS, OWN, Protocol};
use lab::report::MIN_N;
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
    // Git may check a text out with the line ends of Windows.
    assert!(parse(format!("# Protocol\n{block}").replace('\n', "\r\n")).is_ok());
}

/// The document that is going to be used, not an example.
const DOCUMENT: &str = include_str!("../PROTOCOL.md");

#[test]
fn the_document_plans_every_main_cell_and_every_step_of_the_series() {
    let protocol = Protocol::parse(DOCUMENT).unwrap();
    let main = protocol.cells.iter().filter(|cell| cell.main).collect::<Vec<_>>();
    let grid = main.iter().map(|cell| (cell.dims.path, cell.dims.host.as_str())).collect::<BTreeSet<_>>();
    let wanted = [Path::Message, Path::Profile, Path::Both].into_iter().flat_map(|path| HOSTS.map(|host| (path, host)));
    assert_eq!(grid, wanted.collect());
    assert_eq!(main.len(), 15);
    let same = |cell: &Cell| (cell.dims.source.clone(), cell.dims.target.clone(), cell.dims.state, cell.dims.delay);
    assert!(main.iter().all(|cell| same(cell) == same(main[0]) && cell.dims.state == Start::Typed));

    let varied = |factor: &str| {
        let cells = protocol.cells.iter().filter(|cell| cell.factors.iter().any(|varied| varied == factor));
        let cells = cells.collect::<Vec<_>>();
        assert!(cells.iter().all(|cell| cell.dims.host == OWN && cell.dims.path == Path::Both), "{factor}");
        cells
    };
    let delays = varied("delay").iter().map(|cell| cell.dims.delay).collect::<BTreeSet<_>>();
    assert_eq!(delays, BTreeSet::from([0, 50, 200, 500]));
    let states = varied("state").iter().map(|cell| cell.dims.state).collect::<BTreeSet<_>>();
    assert_eq!(states, BTreeSet::from([Start::Typed, Start::Fresh, Start::LatinMode]));
    let directions = varied("direction").iter().map(|cell| cell.direction.as_str()).collect::<BTreeSet<_>>();
    assert_eq!(directions, BTreeSet::from(["拉丁到中文", "中文到拉丁", "拉丁到日文", "拉丁到俄文"]));
    assert!(protocol.cells.iter().all(|cell| cell.n >= MIN_N));

    let single = protocol.cells.iter().filter(|cell| !cell.main && cell.factors.is_empty()).collect::<Vec<_>>();
    assert_eq!(single.iter().map(|cell| cell.dims.id.as_str()).collect::<Vec<_>>(), ["B-lab-zh-latin"]);
    let step = protocol.cell("C-lab-zh-latin").unwrap();
    assert_eq!((single[0].dims.path, &single[0].dims.host), (Path::Profile, &step.dims.host));
    assert_eq!((same(single[0]), &single[0].direction), (same(step), &step.direction), "only the path differs");
}

#[test]
fn the_document_leaves_out_what_needs_a_second_boot() {
    let protocol = Protocol::parse(DOCUMENT).unwrap();
    assert!(protocol.expand.hosts.is_empty());
    assert!(protocol.cells.iter().all(|cell| !protocol.expands(cell, false)));
}

#[test]
fn the_document_states_the_numbers_it_uses() {
    let protocol = serde_json::to_value(Protocol::parse(DOCUMENT).unwrap()).unwrap();
    let section = DOCUMENT.split("\n## Numbers in use\n").nth(1).unwrap().split("\n## ").next().unwrap();
    let rows = section.lines().filter_map(|line| line.strip_prefix("| `")?.split_once("` | "));
    let stated = rows.map(|(field, rest)| {
        let value = rest.split(" | ").next().unwrap().parse::<u64>().unwrap();
        assert_eq!(protocol.pointer(&format!("/{}", field.replace('.', "/"))), Some(&Value::from(value)), "{field}");
        field
    });
    let single = ["key_gap_ms", "stop_after_bad", "block"].map(str::to_string);
    let grouped = ["settle", "expand", "bound"].into_iter().flat_map(|group| {
        let fields = protocol[group].as_object().unwrap();
        let numbers = fields.iter().filter(|(_, value)| value.is_number());
        numbers.map(move |(key, _)| format!("{group}.{key}")).collect::<Vec<_>>()
    });
    let all = grouped.chain(single).collect::<BTreeSet<_>>();
    assert_eq!(stated.map(str::to_string).collect::<BTreeSet<_>>(), all);
}
