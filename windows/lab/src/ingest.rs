//! Reads the raw attempt files. Every line that was written is accounted for.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use crate::model::{Judged, Raw, StartRow};

/// Protocol version and cell.
pub type CellKey = (u32, String);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub launched: u32,
    /// Started, never ended.
    pub interrupted: u32,
    /// Started, and one of its lines cannot be read.
    pub bad_lines: u32,
    /// End lines read.
    pub ended: u32,
}

#[derive(Clone, Debug)]
pub struct Attempt {
    pub start: StartRow,
    pub raw: Raw,
    /// The cell the end line names; it has to be the start line's.
    pub end_cell: CellKey,
    pub ended_at: String,
    /// The verdict stored when it was measured.
    pub stored: Option<Judged>,
}

#[derive(Clone, Debug, Default)]
pub struct Intake {
    pub attempts: Vec<Attempt>,
    pub counts: BTreeMap<CellKey, Counts>,
    /// Why a cell was not run, or was given up.
    pub notes: BTreeMap<CellKey, Vec<String>>,
    /// Bad lines that cannot be tied to one attempt, as file:line. Each is charged to every cell
    /// of its file.
    pub unattributed: Vec<String>,
}

enum Line {
    Start(Box<StartRow>),
    End(Box<EndLine>),
    Note(Option<(CellKey, String)>),
    Bad,
}

struct EndLine {
    attempt: String,
    cell: CellKey,
    at: String,
    raw: Raw,
    stored: Option<Judged>,
}

/// Lines that carry no attempt. Those with a cell explain why it was not run.
const NOTES: [&str; 6] = ["batch", "skip", "stop", "stop_cell", "restore", "note"];

fn parse_line(line: &[u8]) -> Line {
    let Ok(value) = serde_json::from_slice::<Value>(line) else { return Line::Bad };
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let cell = || {
        let protocol = value.get("protocol").and_then(Value::as_u64)?;
        Some((u32::try_from(protocol).ok()?, text("cell")?))
    };
    match text("kind").as_deref() {
        Some("start") => match serde_json::from_value::<StartRow>(value) {
            Ok(start) => Line::Start(Box::new(start)),
            Err(_) => Line::Bad,
        },
        Some("end") => {
            let (Some(attempt), Some(cell), Some(at)) = (text("attempt"), cell(), text("at")) else {
                return Line::Bad;
            };
            let stored = value.get("judged").and_then(|judged| Judged::deserialize(judged).ok());
            match serde_json::from_value::<Raw>(value) {
                Ok(raw) => Line::End(Box::new(EndLine { attempt, cell, at, raw, stored })),
                Err(_) => Line::Bad,
            }
        }
        Some(kind) if NOTES.contains(&kind) => Line::Note(cell().zip(text("reason"))),
        _ => Line::Bad,
    }
}

impl Intake {
    /// Lines come in pairs, start then end, in the order they were written. A line that cannot be
    /// read is charged to the attempt it stands in the place of.
    pub fn add_file(&mut self, name: &str, bytes: &[u8]) {
        let mut open: Option<Box<StartRow>> = None;
        let mut bad: Vec<usize> = Vec::new();
        let mut nobodys: Vec<usize> = Vec::new();
        let mut cells: BTreeSet<CellKey> = BTreeSet::new();

        for (index, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
            let number = index + 1;
            if line.trim_ascii().is_empty() {
                continue;
            }
            match parse_line(line) {
                Line::Bad => bad.push(number),
                Line::Note(note) => {
                    if let Some((cell, reason)) = note {
                        self.notes.entry(cell).or_default().push(reason);
                    }
                }
                Line::Start(start) => {
                    self.close(open.take(), &mut bad);
                    nobodys.append(&mut bad);
                    let cell = (start.protocol, start.cell.clone());
                    cells.insert(cell.clone());
                    self.counts.entry(cell).or_default().launched += 1;
                    open = Some(start);
                }
                Line::End(end) => {
                    cells.insert(end.cell.clone());
                    let matches = open.as_ref().is_some_and(|start| start.attempt == end.attempt);
                    if matches {
                        self.end(open.take(), *end);
                    } else {
                        // Its start line is missing: either it is the bad line just before, or
                        // it was never written, and then the counts will not add up.
                        let torn_start = bad.pop().is_some();
                        self.close(open.take(), &mut Vec::new());
                        let counts = self.counts.entry(end.cell.clone()).or_default();
                        if torn_start {
                            counts.launched += 1;
                            counts.bad_lines += 1;
                        } else {
                            counts.ended += 1;
                        }
                    }
                    nobodys.append(&mut bad);
                }
            }
        }
        self.close(open.take(), &mut bad);
        nobodys.append(&mut bad);
        for number in nobodys {
            self.unattributed.push(format!("{name}:{number}"));
            for cell in &cells {
                let counts = self.counts.entry(cell.clone()).or_default();
                counts.launched += 1;
                counts.bad_lines += 1;
            }
        }
    }

    /// An attempt without an end line: a bad line in its place means it was written and lost.
    fn close(&mut self, open: Option<Box<StartRow>>, bad: &mut Vec<usize>) {
        let Some(start) = open else { return };
        let counts = self.counts.entry((start.protocol, start.cell)).or_default();
        if bad.is_empty() {
            counts.interrupted += 1;
        } else {
            bad.remove(0);
            counts.bad_lines += 1;
        }
    }

    fn end(&mut self, open: Option<Box<StartRow>>, end: EndLine) {
        let Some(start) = open else { return };
        self.counts.entry((start.protocol, start.cell.clone())).or_default().ended += 1;
        self.attempts.push(Attempt {
            start: *start,
            raw: end.raw,
            end_cell: end.cell,
            ended_at: end.at,
            stored: end.stored,
        });
    }
}
