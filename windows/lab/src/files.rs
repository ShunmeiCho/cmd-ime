//! Loads what the commands work on.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::calibration::SelfTest;
use crate::ingest::Intake;
use crate::protocol::Protocol;

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_text(path: &Path) -> Result<String, String> {
    String::from_utf8(read(path)?).map_err(|_| format!("{}: not UTF-8", path.display()))
}

pub fn protocol(path: &Path) -> Result<Protocol, String> {
    Protocol::parse(&read_text(path)?).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn self_test(path: &Path) -> Result<SelfTest, String> {
    serde_json::from_str(&read_text(path)?).map_err(|error| format!("{}: {error}", path.display()))
}

/// Reads raw attempts from files, or from every .jsonl file of a folder.
pub fn attempts(paths: &[PathBuf]) -> Result<Intake, String> {
    let mut files = Vec::new();
    for path in paths {
        if !path.is_dir() {
            files.push(path.clone());
            continue;
        }
        let entries = fs::read_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
        for entry in entries {
            let file = entry.map_err(|error| format!("{}: {error}", path.display()))?.path();
            if file.extension().is_some_and(|extension| extension == "jsonl") {
                files.push(file);
            }
        }
    }
    // The order a folder is listed in differs between systems; the report must not.
    files.sort();
    let mut intake = Intake::default();
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        intake.add_file(&name, &read(&file)?);
    }
    Ok(intake)
}

pub fn sha256(path: &Path) -> Result<String, String> {
    Ok(Sha256::digest(read(path)?).iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Writes a file so that a crash leaves either the old or the new one.
pub fn replace(path: &Path, content: &[u8]) -> Result<(), String> {
    let next = path.with_extension("next");
    fs::write(&next, content)
        .and_then(|()| fs::rename(&next, path))
        .map_err(|error| format!("{}: {error}", path.display()))
}
