//! The measuring protocol: what is run, how often, and what the keys should produce.
//!
//! PROTOCOL.md holds it as one block of JSON among the explanations.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::model::{Dims, Path, SourceKind, Start};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protocol {
    pub version: String,
    /// What changed since the version before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<String>,
    /// Versions that attempts were made with before, whole, so that a report can judge them again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<Protocol>,
    pub sources: BTreeMap<String, Source>,
    pub pairs: Vec<Pair>,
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
    pub expected_source: String,
    pub expected_target: String,
    /// null when a leaked first key cannot be told apart for this pair.
    pub leak: Option<Leak>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leak {
    /// What the first key alone puts into the document on the source.
    pub head: String,
    /// What the remaining keys produce on the target; null takes it from the self test.
    pub tail: Option<String>,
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

/// The second round: main cells that failed, and those of the listed hosts, get more attempts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expand {
    pub n: u32,
    pub min_boots: u32,
    pub per_boot: u32,
    /// Expanded whatever the first round shows.
    pub hosts: Vec<String>,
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
pub struct Cell {
    #[serde(flatten)]
    pub dims: Dims,
    pub direction: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub main: bool,
    /// The factors this cell is one step of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub factors: Vec<String>,
    /// Decidable attempts wanted in the first round.
    pub n: u32,
}

/// What a cell can be one step of, besides the main grid.
pub const FACTORS: [&str; 3] = ["delay", "state", "direction"];

/// The tool's own test window.
pub const OWN: &str = "lab";
pub const HOSTS: [&str; 5] = [OWN, "notepad", "chromium", "vscode", "terminal"];

/// How the text comes back from a host. A self test only holds for the way it was read.
pub fn readback(host: &str) -> &'static str {
    match host {
        OWN => "text of the control, asked inside its process",
        "notepad" | "chromium" => "text of the focused field through UI Automation",
        "vscode" => "file the editor saves after every change",
        "terminal" => "characters the terminal delivers to a console program",
        _ => "unknown",
    }
}

/// Whether the host can be asked if its text is committed. The others are sent an Enter key.
pub fn says_committed(host: &str) -> bool {
    matches!(host, OWN | "chromium" | "terminal")
}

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

impl Protocol {
    /// Takes the JSON itself, or a Markdown text with exactly one block of it.
    pub fn parse(text: &str) -> Result<Protocol, String> {
        // Git may have given the text the line ends of Windows.
        let text = text.replace("\r\n", "\n");
        let json = if text.trim_start().starts_with('{') { &text } else { only_block(&text)? };
        let protocol: Protocol = serde_json::from_str(json).map_err(|error| error.to_string())?;
        protocol.check()?;
        Ok(protocol)
    }

    /// This protocol or an earlier one.
    pub fn version(&self, version: &str) -> Option<&Protocol> {
        std::iter::once(self).chain(&self.earlier).find(|protocol| protocol.version == version)
    }

    pub fn cell(&self, id: &str) -> Option<&Cell> {
        self.cells.iter().find(|cell| cell.dims.id == id)
    }

    pub fn pair(&self, source: &str, target: &str) -> Option<&Pair> {
        self.pairs.iter().find(|pair| pair.source == source && pair.target == target)
    }

    /// The pair of a cell of this protocol, which the check made sure of.
    pub fn pair_of(&self, cell: &Cell) -> &Pair {
        let found = self.pair(&cell.dims.source, &cell.dims.target);
        found.unwrap_or_else(|| unreachable!("the protocol was checked: {}", cell.dims.id))
    }

    /// Whether the second round goes on with a cell.
    pub fn expands(&self, cell: &Cell, failed: bool) -> bool {
        cell.main && (failed || self.expand.hosts.contains(&cell.dims.host))
    }

    fn check(&self) -> Result<(), String> {
        for (id, source) in &self.sources {
            check_keys(&source.baseline_keys).map_err(|error| format!("source {id}: {error}"))?;
            if let Some(key) = &source.mode_key {
                check_keys(std::slice::from_ref(key)).map_err(|error| format!("source {id}: {error}"))?;
            }
        }
        let mut pairs = BTreeSet::new();
        for pair in &self.pairs {
            let name = format!("pair {}>{}", pair.source, pair.target);
            for end in [&pair.source, &pair.target] {
                if !self.sources.contains_key(end) {
                    return Err(format!("{name}: unknown source {end}"));
                }
            }
            if !pairs.insert((&pair.source, &pair.target)) {
                return Err(format!("{name} appears twice"));
            }
            check_keys(&pair.keys).map_err(|error| format!("{name}: {error}"))?;
            pair.check().map_err(|error| format!("{name}: {error}"))?;
        }
        let mut ids = BTreeSet::new();
        for cell in &self.cells {
            let id = &cell.dims.id;
            if !ids.insert(id) {
                return Err(format!("cell {id} appears twice"));
            }
            self.check_cell(cell).map_err(|error| format!("cell {id}: {error}"))?;
        }
        if let Some(host) = self.expand.hosts.iter().find(|host| !HOSTS.contains(&host.as_str())) {
            return Err(format!("expand: unknown host {host}"));
        }
        if self.settle.same_reads < 2 || self.block == 0 || self.stop_after_bad == 0 {
            return Err("settle.same_reads, block and stop_after_bad are too small".into());
        }
        if !self.earlier.is_empty() && self.changes.as_ref().is_none_or(|changes| changes.trim().is_empty()) {
            return Err("it does not say what changed since the version before".into());
        }
        self.earlier.iter().try_for_each(|protocol| {
            if protocol.version == self.version || !protocol.earlier.is_empty() {
                return Err(format!("version {} is not simply an earlier one", protocol.version));
            }
            protocol.check()
        })
    }

    fn check_cell(&self, cell: &Cell) -> Result<(), String> {
        let dims = &cell.dims;
        if dims.version != self.version {
            return Err(format!("it belongs to version {}", dims.version));
        }
        if self.pair(&dims.source, &dims.target).is_none() {
            return Err(format!("unknown pair {}>{}", dims.source, dims.target));
        }
        if !HOSTS.contains(&dims.host.as_str()) {
            return Err(format!("unknown host {}", dims.host));
        }
        if let Some(factor) = cell.factors.iter().find(|factor| !FACTORS.contains(&factor.as_str())) {
            return Err(format!("unknown factor {factor}"));
        }
        if matches!(dims.path, Path::Pretended | Path::Preset) {
            return Err("a self-test path is not a cell".into());
        }
        if dims.state != Start::Typed && dims.host != OWN {
            return Err("this start state needs the own window".into());
        }
        if dims.state == Start::LatinMode && self.sources[&dims.target].mode_key.is_none() {
            return Err("the target has no mode key".into());
        }
        Ok(())
    }
}

fn only_block(text: &str) -> Result<&str, String> {
    let mut blocks = text.split("\n```json\n").skip(1);
    let block = blocks.next().ok_or("there is no block of JSON")?;
    if blocks.next().is_some() {
        return Err("there is more than one block of JSON".into());
    }
    let end = block.find("\n```").ok_or("the block of JSON does not end")?;
    Ok(&block[..end])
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

impl Pair {
    /// The two sides, and a leaked first key, must be tellable apart by the text alone.
    fn check(&self) -> Result<(), String> {
        if self.expected_source.is_empty() || self.expected_target.is_empty() {
            return Err("an expectation is empty".into());
        }
        if self.expected_target == self.expected_source {
            return Err("source and target cannot be told apart".into());
        }
        if let Some(leak) = &self.leak {
            if leak.head.is_empty() {
                return Err("the leaked key is empty".into());
            }
            if let Some(tail) = &leak.tail
                && (tail.is_empty() || self.is_expected(&format!("{}{tail}", leak.head)))
            {
                return Err("a leaked first key cannot be told apart".into());
            }
        }
        Ok(())
    }

    pub fn is_expected(&self, text: &str) -> bool {
        text == self.expected_source || text == self.expected_target
    }

    /// The probe as it is written into every file.
    pub fn probe(&self) -> String {
        self.keys.join(" ")
    }

    pub fn scan_codes(&self) -> Vec<u16> {
        self.keys.iter().filter_map(|key| scan_code(key)).collect()
    }
}
