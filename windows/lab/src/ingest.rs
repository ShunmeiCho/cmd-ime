//! Reads the raw attempt files. Every line that was written is accounted for.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::calibration::SelfTest;
use crate::clock::Stamp;
use crate::model::{BAD_LINE, BadRow, Dims, END, Judged, Raw, START, StartRow};
use crate::protocol::Protocol;

/// Protocol version and cell.
pub type CellKey = (String, String);

pub fn key_of(cell: &Dims) -> CellKey {
    (cell.version.clone(), cell.id.clone())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub started: u32,
    /// Started, never ended.
    pub interrupted: u32,
    /// Started, and one of its lines cannot be read.
    pub bad: u32,
    /// End lines read.
    pub ended: u32,
}

#[derive(Clone, Debug)]
pub struct Attempt {
    pub start: StartRow,
    pub end: End,
}

/// An end line as it is found, which may lack anything that was measured.
#[derive(Clone, Debug, Deserialize)]
pub struct End {
    pub attempt: String,
    pub id: String,
    pub version: String,
    pub time: Stamp,
    typing: Option<Value>,
    call: Option<Value>,
    pre_state: Option<Value>,
    #[serde(flatten)]
    pub raw: Raw,
}

impl End {
    /// The verdict stored when it was measured is this one.
    pub fn stores(&self, judged: &Judged) -> bool {
        let wanted = serde_json::to_value(judged).unwrap_or_default();
        self.stored().into_iter().all(|(key, value)| value.as_ref() == Some(&wanted[key]))
    }

    pub fn stores_nothing(&self) -> bool {
        self.stored().into_iter().all(|(_, value)| value.is_none())
    }

    fn stored(&self) -> [(&'static str, &Option<Value>); 3] {
        [("typing", &self.typing), ("call", &self.call), ("pre_state", &self.pre_state)]
    }
}

/// What the owner of the machine said when asked to restart it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoReboot {
    pub reference: String,
    pub answer: String,
}

#[derive(Clone, Debug, Default)]
pub struct Intake {
    pub attempts: Vec<Attempt>,
    pub counts: BTreeMap<CellKey, Counts>,
    /// When the attempts began that have no end line to read.
    pub lost: BTreeMap<CellKey, Vec<Stamp>>,
    /// Why a cell was not run, or was given up.
    pub notes: BTreeMap<CellKey, Vec<String>>,
    pub no_reboot: Option<NoReboot>,
    /// Lines nobody can read and that cannot be tied to one attempt, as file:line. Each is charged
    /// to every cell of its file.
    pub unattributed: Vec<String>,
    /// Every machine an attempt was started on.
    pub machines: BTreeSet<String>,
    /// What cannot be true of a file this tool wrote.
    pub errors: Vec<String>,
    /// The end lines may leave out the verdict. True for hand-written cases only.
    pub verdict_optional: bool,
    seen: BTreeSet<String>,
}

pub enum Line {
    Start(Box<StartRow>),
    End(Box<End>),
    Bad(BadRow),
    Unreadable,
}

pub fn parse_line(line: &[u8]) -> Line {
    let Ok(value) = serde_json::from_slice::<Value>(line) else { return Line::Unreadable };
    let row = match value["event"].as_str() {
        Some(START) => serde_json::from_value(value).map(|start| Line::Start(Box::new(start))),
        Some(END) => serde_json::from_value(value).map(|end| Line::End(Box::new(end))),
        Some(BAD_LINE) => serde_json::from_value(value).map(Line::Bad),
        _ => return Line::Unreadable,
    };
    row.unwrap_or(Line::Unreadable)
}

/// The attempts of one file that have begun and not ended yet, while it is read.
#[derive(Default)]
struct Open {
    starts: Vec<StartRow>,
    /// Unreadable lines since the last readable one.
    unreadable: Vec<usize>,
    /// The start line read last.
    latest: String,
}

impl Open {
    fn take(&mut self, attempt: &str) -> Option<StartRow> {
        let index = self.starts.iter().position(|start| start.attempt == attempt)?;
        Some(self.starts.remove(index))
    }
}

impl Intake {
    /// An attempt writes its start line, then its end line. A line that cannot be read is charged to
    /// the attempt it stands in the place of.
    pub fn add_file(&mut self, name: &str, bytes: &[u8]) {
        let mut open = Open::default();
        let mut nobodys: Vec<usize> = Vec::new();
        let mut cells: BTreeSet<CellKey> = BTreeSet::new();

        for (index, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
            let number = index + 1;
            if line.trim_ascii().is_empty() {
                continue;
            }
            match parse_line(line) {
                Line::Unreadable => open.unreadable.push(number),
                Line::Start(start) => {
                    self.charge(&mut open);
                    nobodys.append(&mut open.unreadable);
                    if !self.seen.insert(start.attempt.clone()) {
                        self.errors.push(format!("{name}:{number}: attempt {} is started twice", start.attempt));
                        continue;
                    }
                    cells.insert(key_of(&start.cell));
                    self.machines.insert(start.machine.clone());
                    self.count(key_of(&start.cell)).started += 1;
                    open.latest.clone_from(&start.attempt);
                    open.starts.push(*start);
                }
                Line::End(end) => {
                    let cell = (end.version.clone(), end.id.clone());
                    cells.insert(cell.clone());
                    if let Some(start) = open.take(&end.attempt) {
                        self.count(key_of(&start.cell)).ended += 1;
                        self.attempts.push(Attempt { start, end: *end });
                    } else if self.seen.insert(end.attempt.clone()) && open.unreadable.pop().is_some() {
                        // Its start line is the unreadable one just before it.
                        self.count(cell.clone()).started += 1;
                        self.lose(cell, end.time);
                        self.charge(&mut open);
                    } else {
                        self.errors.push(format!("{name}:{number}: attempt {} ends without a start", end.attempt));
                    }
                    nobodys.append(&mut open.unreadable);
                }
                Line::Bad(bad) => {
                    match open.take(&bad.attempt) {
                        Some(start) => self.lose(key_of(&start.cell), start.time),
                        None => {
                            self.errors.push(format!("{name}:{number}: attempt {} ends without a start", bad.attempt));
                        }
                    }
                    nobodys.append(&mut open.unreadable);
                }
            }
        }
        self.charge(&mut open);
        nobodys.append(&mut open.unreadable);
        for start in open.starts {
            let cell = key_of(&start.cell);
            self.count(cell.clone()).interrupted += 1;
            self.lost.entry(cell).or_default().push(start.time);
        }
        for number in nobodys {
            if cells.is_empty() {
                self.errors.push(format!("{name}:{number}: unreadable, and no line of the file names a cell"));
            }
            self.unattributed.push(format!("{name}:{number}"));
            for cell in &cells {
                let counts = self.count(cell.clone());
                counts.started += 1;
                counts.bad += 1;
            }
        }
    }

    fn count(&mut self, cell: CellKey) -> &mut Counts {
        self.counts.entry(cell).or_default()
    }

    fn lose(&mut self, cell: CellKey, time: Stamp) {
        self.count(cell.clone()).bad += 1;
        self.lost.entry(cell).or_default().push(time);
    }

    /// An unreadable line right after a start line stands where its end line would be.
    fn charge(&mut self, open: &mut Open) {
        if open.unreadable.is_empty() {
            return;
        }
        let latest = open.latest.clone();
        if let Some(start) = open.take(&latest) {
            open.unreadable.remove(0);
            self.lose(key_of(&start.cell), start.time);
        }
    }

    /// Reads what the runs wrote down beside the attempts. Nothing here is counted, so a torn line
    /// costs no more than the remark in it.
    pub fn add_log(&mut self, bytes: &[u8]) {
        for line in bytes.split(|byte| *byte == b'\n') {
            let Ok(note) = serde_json::from_slice::<Value>(line) else { continue };
            let text = |key: &str| note[key].as_str().map(str::to_string);
            if note["kind"] == "no_reboot" {
                self.no_reboot = NoReboot::deserialize(&note).ok().or(self.no_reboot.take());
            } else if let (Some(version), Some(id), Some(reason)) = (text("version"), text("id"), text("reason")) {
                let reasons = self.notes.entry((version, id)).or_default();
                if !reasons.contains(&reason) {
                    reasons.push(reason);
                }
            }
        }
    }
}

pub const PROTOCOL: &str = "协议";
pub const SELF_TEST: &str = "自检";

/// One file with everything in it: lines with the protocol and the self tests, and between them the
/// lines of the attempts. Written by hand to check the judgement.
pub fn read_cases(name: &str, bytes: &[u8]) -> Result<(Protocol, Vec<SelfTest>, Intake), String> {
    let mut protocol = None;
    let mut tests = Vec::new();
    let mut attempts = Vec::new();
    for (index, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
        let at = |error: String| format!("{name}:{}: {error}", index + 1);
        let mut value = serde_json::from_slice::<Value>(line).unwrap_or_default();
        let event = value["event"].as_str().unwrap_or_default().to_string();
        if event == PROTOCOL || event == SELF_TEST {
            value.as_object_mut().map(|row| row.remove("event"));
        }
        if event == PROTOCOL {
            if protocol.replace(Protocol::parse(&value.to_string()).map_err(at)?).is_some() {
                return Err(at("a second protocol".into()));
            }
        } else if event == SELF_TEST {
            tests.push(serde_json::from_value(value).map_err(|error| at(error.to_string()))?);
        } else {
            attempts.extend_from_slice(line);
        }
        attempts.push(b'\n');
    }
    let mut intake = Intake { verdict_optional: true, ..Intake::default() };
    intake.add_file(name, &attempts);
    Ok((protocol.ok_or_else(|| format!("{name}: no line holds the protocol"))?, tests, intake))
}
