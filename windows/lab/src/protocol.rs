//! The measuring protocol: what is run, how often, and what the keys should produce.
//!
//! One JSON file per version, under protocol/. PROTOCOL.md explains it and shows the same table.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::model::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protocol {
    pub version: u32,
    pub sources: BTreeMap<String, Source>,
    pub pairs: BTreeMap<String, Pair>,
    pub settle: Settle,
    pub key_gap_ms: u32,
    pub expand: Expand,
    pub bound: Bound,
    /// A cell stops being sampled after this many invalid or undecided attempts in a row.
    pub stop_after_bad: u32,
    /// Attempts per cell before the next cell gets its turn.
    pub block: u32,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// A keyboard layout: only the HKL says which one is active.
    Layout,
    /// A text service: HKL, TSF identity and internal mode are three separate readings.
    Tip,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub kind: SourceKind,
    pub name: String,
    /// "0409:00000409" for a layout, "0804:{clsid}{profile}" for a text service.
    pub id: String,
    /// Keys typed while this source is active to prove that it is.
    pub baseline_keys: Vec<String>,
    pub baseline_text: String,
    /// The key that toggles the internal latin mode, for text services that have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub source: String,
    pub target: String,
    /// The same keys on both sides; the last one is the commit key.
    pub keys: Vec<String>,
    /// Everything the keys put into the document when the source is still active.
    pub expect_source: String,
    /// Any one of these counts as the target.
    pub expect_target: Vec<String>,
    /// null when a leaked first key cannot be told apart for this pair.
    pub leak: Option<Leak>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leak {
    /// What the first key alone puts into the document on the source.
    pub head: String,
    /// What the remaining keys produce on the target; null takes it from the self test.
    pub tail: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settle {
    pub poll_ms: u32,
    /// This many last reads must agree,
    pub same_reads: u32,
    /// and lie at least this far apart.
    pub span_ms: u32,
    pub timeout_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expand {
    pub n: u32,
    pub min_boots: u32,
    pub per_boot: u32,
    /// Expanded whatever the first round shows.
    pub always: Vec<String>,
}

/// When a 95% upper bound may be given at all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bound {
    pub min_n: u32,
    pub min_boots: u32,
    pub per_boot: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub id: String,
    pub tier: Tier,
    pub path: Path,
    pub host: String,
    pub pair: String,
    pub start: Start,
    pub interval_ms: u32,
    /// Decidable attempts wanted in the first round.
    pub n: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Main,
    Factor,
    Side,
    Product,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    /// The source's baseline keys were typed just before the switch.
    Typed,
    /// Nothing was typed since the text field was created.
    Fresh,
    /// As typed, and the target was left in its internal latin mode beforehand.
    LatinMode,
}

impl Start {
    pub fn name(self) -> &'static str {
        match self {
            Start::Typed => "typed",
            Start::Fresh => "fresh",
            Start::LatinMode => "latin_mode",
        }
    }
}

pub const HOSTS: [&str; 5] = ["own", "notepad", "chromium", "vscode", "terminal"];

/// Set 1 scan code of a key; 0xe0xx for the extended ones.
pub fn scan_code(key: &str) -> Option<u16> {
    const LETTERS: [u16; 26] = [
        0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13,
        0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c,
    ];
    if let [letter @ b'a'..=b'z'] = key.as_bytes() {
        return Some(LETTERS[usize::from(letter - b'a')]);
    }
    Some(match key {
        "space" => 0x39,
        "enter" => 0x1c,
        "esc" => 0x01,
        "lshift" => 0x2a,
        "lctrl" => 0x1d,
        "lalt" => 0x38,
        "lwin" => 0xe05b,
        _ => return None,
    })
}

pub fn scan_name(scan: u16) -> String {
    if scan > 0xff { format!("0x{scan:04x}") } else { format!("0x{scan:02x}") }
}

impl Protocol {
    pub fn parse(text: &str) -> Result<Protocol, String> {
        let protocol: Protocol = serde_json::from_str(text).map_err(|error| error.to_string())?;
        protocol.check()?;
        Ok(protocol)
    }

    pub fn cell(&self, id: &str) -> Option<&Cell> {
        self.cells.iter().find(|cell| cell.id == id)
    }

    fn check(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for (id, source) in &self.sources {
            check_keys(&source.baseline_keys).map_err(|error| format!("source {id}: {error}"))?;
            if let Some(key) = &source.mode_key {
                check_keys(std::slice::from_ref(key)).map_err(|error| format!("source {id}: {error}"))?;
            }
        }
        for (id, pair) in &self.pairs {
            for end in [&pair.source, &pair.target] {
                if !self.sources.contains_key(end) {
                    return Err(format!("pair {id}: unknown source {end}"));
                }
            }
            check_keys(&pair.keys).map_err(|error| format!("pair {id}: {error}"))?;
            pair.check().map_err(|error| format!("pair {id}: {error}"))?;
        }
        for cell in &self.cells {
            if !ids.insert(&cell.id) {
                return Err(format!("cell {} appears twice", cell.id));
            }
            if !self.pairs.contains_key(&cell.pair) {
                return Err(format!("cell {}: unknown pair {}", cell.id, cell.pair));
            }
            if !HOSTS.contains(&cell.host.as_str()) {
                return Err(format!("cell {}: unknown host {}", cell.id, cell.host));
            }
            if matches!(cell.path, Path::NotSwitched | Path::Held) {
                return Err(format!("cell {}: a self-test path is not a cell", cell.id));
            }
            if cell.start != Start::Typed && cell.host != "own" {
                return Err(format!("cell {}: this start state needs the own window", cell.id));
            }
            let target = &self.sources[&self.pairs[&cell.pair].target];
            if cell.start == Start::LatinMode && target.mode_key.is_none() {
                return Err(format!("cell {}: the target has no mode key", cell.id));
            }
        }
        for id in &self.expand.always {
            if !ids.contains(id) {
                return Err(format!("expand.always names unknown cell {id}"));
            }
        }
        if self.settle.same_reads < 2 || self.block == 0 || self.stop_after_bad == 0 {
            return Err("settle.same_reads, block and stop_after_bad are too small".into());
        }
        Ok(())
    }
}

fn check_keys(keys: &[String]) -> Result<(), String> {
    if keys.is_empty() {
        return Err("no keys".into());
    }
    match keys.iter().find(|key| scan_code(key).is_none()) {
        Some(key) => Err(format!("unknown key {key}")),
        None => Ok(()),
    }
}

/// The tables PROTOCOL.md shows, as Markdown.
pub fn table(protocol: &Protocol) -> String {
    let quoted = |texts: &[String]| texts.iter().map(|text| format!("{text:?}")).collect::<Vec<_>>().join(", ");
    let mut lines = vec![
        "| source | kind | name | id | baseline keys | baseline text |".to_string(),
        "|---|---|---|---|---|---|".into(),
    ];
    for (id, source) in &protocol.sources {
        let kind = if source.kind == SourceKind::Tip { "text service" } else { "layout" };
        lines.push(format!(
            "| {id} | {kind} | {} | {} | {} | {:?} |",
            source.name,
            source.id,
            source.baseline_keys.join(" "),
            source.baseline_text
        ));
    }
    lines.push(String::new());
    lines.push("| pair | from | to | probe keys | text on the source | text on the target | first key leaked |".into());
    lines.push("|---|---|---|---|---|---|---|".into());
    for (id, pair) in &protocol.pairs {
        let leak = match &pair.leak {
            None => "cannot be told apart".into(),
            Some(Leak { head, tail: None }) => format!("{head:?}, then what the self test saw"),
            Some(Leak { head, tail: Some(tail) }) => format!("{head:?}, then {}", quoted(tail)),
        };
        lines.push(format!(
            "| {id} | {} | {} | {} | {:?} | {} | {leak} |",
            pair.source,
            pair.target,
            pair.keys.join(" "),
            pair.expect_source,
            quoted(&pair.expect_target)
        ));
    }
    lines.push(String::new());
    lines.push("| cell | tier | path | host | pair | start | interval ms | decidable attempts |".into());
    lines.push("|---|---|---|---|---|---|---|---|".into());
    for cell in &protocol.cells {
        lines.push(format!(
            "| {} | {:?} | {:?} | {} | {} | {} | {} | {} |",
            cell.id,
            cell.tier,
            cell.path,
            cell.host,
            cell.pair,
            cell.start.name(),
            cell.interval_ms,
            cell.n
        ));
    }
    lines.join("\n") + "\n"
}

impl Pair {
    /// The two sides, and a leaked first key, must be tellable apart by the text alone.
    fn check(&self) -> Result<(), String> {
        if self.expect_source.is_empty() || self.expect_target.is_empty() {
            return Err("an expectation is empty".into());
        }
        if self.expect_target.iter().any(|text| text.is_empty() || *text == self.expect_source) {
            return Err("source and target cannot be told apart".into());
        }
        if let Some(leak) = &self.leak {
            if leak.head.is_empty() {
                return Err("the leaked key is empty".into());
            }
            for tail in leak.tail.iter().flatten() {
                if tail.is_empty() || self.is_expected(&format!("{}{tail}", leak.head)) {
                    return Err("a leaked first key cannot be told apart".into());
                }
            }
        }
        Ok(())
    }

    pub fn is_expected(&self, text: &str) -> bool {
        text == self.expect_source || self.expect_target.iter().any(|target| target == text)
    }
}
