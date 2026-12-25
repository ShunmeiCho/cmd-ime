//! Loads what the commands work on, and keeps the raw files readable.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::calibration::SelfTest;
use crate::clock::Stamp;
use crate::ingest::{self, Intake, Line, parse_line};
use crate::model::{BAD_LINE, BadRow};
use crate::protocol::Protocol;

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_text(path: &Path) -> Result<String, String> {
    String::from_utf8(read(path)?).map_err(|_| format!("{}: not UTF-8", path.display()))
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// The files of a folder with this ending. Systems list a folder in different orders; the report
/// must not.
fn folder(path: &Path, extension: &str) -> Result<Vec<PathBuf>, String> {
    let failed = |error: std::io::Error| format!("{}: {error}", path.display());
    let entries = fs::read_dir(path).map_err(failed)?.collect::<Result<Vec<_>, _>>().map_err(failed)?;
    let mut files = entries.into_iter().map(|entry| entry.path()).collect::<Vec<_>>();
    files.retain(|file| file.extension().is_some_and(|found| found == extension));
    files.sort();
    Ok(files)
}

pub fn protocol(path: &Path) -> Result<Protocol, String> {
    Protocol::parse(&read_text(path)?).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn self_test(path: &Path) -> Result<SelfTest, String> {
    serde_json::from_str(&read_text(path)?).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn self_test_path(folder: &Path, exe_sha256: &str) -> PathBuf {
    folder.join(format!("selftest-{}.json", &exe_sha256[..8]))
}

/// Every self test of a folder.
pub fn self_tests(path: &Path) -> Result<Vec<SelfTest>, String> {
    let files = folder(path, "json")?;
    files.iter().filter(|file| name_of(file).starts_with("selftest-")).map(|file| self_test(file)).collect()
}

/// Every raw attempt of a folder, and the remarks beside them.
pub fn attempts(path: &Path) -> Result<Intake, String> {
    let mut intake = Intake::default();
    for file in folder(path, "jsonl")? {
        intake.add_file(&name_of(&file), &read(&file)?);
    }
    for file in folder(path, "log")? {
        intake.add_log(&read(&file)?);
    }
    Ok(intake)
}

pub fn cases(path: &Path) -> Result<(Protocol, Vec<SelfTest>, Intake), String> {
    ingest::read_cases(&name_of(path), &read(path)?)
}

/// One line of a raw file. Three characters that JSON may hold as they are end a line for some
/// readers, so they are escaped.
pub fn line_of(row: &Value) -> String {
    let text = row.to_string();
    text.replace('\u{85}', "\\u0085").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029") + "\n"
}

/// Replaces every torn end line by one that says so, and moves its bytes to a file in the folder
/// "bad" beside this one. Returns what was moved. A torn start line cannot be put right this way:
/// nothing says which attempt it was.
pub fn quarantine(folder_path: &Path) -> Result<Vec<String>, String> {
    let bad = folder_path.parent().ok_or("the folder of the attempts has no parent")?.join("bad");
    let mut moved = Vec::new();
    for path in folder(folder_path, "jsonl")? {
        let bytes = read(&path)?;
        let mut whole = Vec::new();
        let mut open: Option<String> = None;
        let mut changed = false;
        for (index, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
            if line.trim_ascii().is_empty() {
                continue;
            }
            match parse_line(line) {
                Line::Start(start) => open = Some(start.attempt),
                Line::End(_) | Line::Bad(_) => open = None,
                Line::Unreadable => {
                    let place = format!("{}:{}", name_of(&path), index + 1);
                    let attempt = open.take().ok_or(format!("{place}: unreadable, and no attempt is open there"))?;
                    // Not after the attempt: its name came out of the file and could be a path.
                    let sha256 = digest(line);
                    let file = format!("{sha256}.raw");
                    fs::create_dir_all(&bad).map_err(|error| error.to_string())?;
                    replace(&bad.join(&file), line)?;
                    let row = BadRow {
                        event: BAD_LINE.into(),
                        attempt,
                        time: Stamp::now(),
                        file,
                        sha256,
                        reason: "torn end line".into(),
                    };
                    let row = serde_json::to_value(row).map_err(|error| error.to_string())?;
                    whole.extend_from_slice(line_of(&row).as_bytes());
                    moved.push(place);
                    changed = true;
                    continue;
                }
            }
            whole.extend_from_slice(line);
            whole.push(b'\n');
        }
        if changed {
            replace(&path, &whole)?;
        }
    }
    Ok(moved)
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn sha256(path: &Path) -> Result<String, String> {
    Ok(digest(&read(path)?))
}

/// Writes a file so that a crash leaves either the old or the new one.
pub fn replace(path: &Path, content: &[u8]) -> Result<(), String> {
    let next = path.with_extension("next");
    // On the disk before it takes the old one's name, or a power cut could leave an empty file.
    let written = File::create(&next).and_then(|mut file| {
        file.write_all(content)?;
        file.sync_all()
    });
    written.and_then(|()| fs::rename(&next, path)).map_err(|error| format!("{}: {error}", path.display()))
}
