//! What keeps the tool from doing harm: who is at the machine, which folder it may delete, and which
//! input source it has to put back.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::clock::Stamp;

type Point = (i32, i32);

/// Watches for a person. One who was noticed once stays noticed, also when the mouse is back where
/// it was.
#[derive(Debug)]
pub struct Vigil {
    mouse: Point,
    noticed: Option<String>,
}

impl Vigil {
    /// Begins with the mouse where it is. Without that a movement could not be noticed later.
    pub fn begin(mouse: Option<Point>) -> Result<Vigil, String> {
        let mouse = mouse.ok_or("the position of the mouse cannot be read, so nobody could stop the run")?;
        Ok(Vigil { mouse, noticed: None })
    }

    /// Why the run has to stop, given where the mouse is now and what real input came in.
    pub fn look(&mut self, mouse: Option<Point>, input: Option<String>) -> Option<String> {
        let moved = || (mouse != Some(self.mouse)).then(|| "the mouse moved".to_string());
        if self.noticed.is_none() {
            self.noticed = input.or_else(moved);
        }
        self.noticed.clone()
    }
}

/// Which of the things that say where the next key would go are still those of the test document.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    pub window: bool,
    pub control: bool,
    pub document: bool,
    /// Not looked at by the cheap check.
    pub field: Option<bool>,
}

impl Held {
    /// Why no key may be pressed now.
    pub fn problem(self) -> Option<&'static str> {
        match self {
            Held { window: false, .. } => Some("another window is in front"),
            Held { control: false, .. } => Some("another control has the focus"),
            Held { document: false, .. } => Some("the window shows another document"),
            Held { field: Some(false), .. } => Some("another field has the focus"),
            _ => None,
        }
    }
}

/// The program file of a process and when it was started.
#[derive(Clone, Debug, PartialEq)]
pub struct Started {
    pub program: String,
    pub time: Stamp,
}

impl Started {
    /// Only a program of this name that was started after that moment can be one the tool started.
    /// Windows of any other are left alone, their titles included.
    pub fn may_be_ours(&self, program: &str, after: Stamp) -> bool {
        // The start of a process is recorded by a clock that ticks 64 times in a second.
        self.program.eq_ignore_ascii_case(program) && self.time.after(100_000) >= after
    }
}

/// How the folder of every run is called.
pub const RUN: &str = "cmdime-run-";

/// The folder for the files and profiles of one run. Only the process that made it deletes it.
#[derive(Debug)]
pub struct RunFolder {
    path: PathBuf,
    made_here: bool,
}

impl RunFolder {
    /// Makes a folder that was not there before.
    pub fn create(parent: &Path, name: &str) -> Result<RunFolder, String> {
        let path = parent.join(name);
        fs::create_dir(&path).map_err(|error| format!("no folder for the test documents: {error}"))?;
        Ok(RunFolder { path, made_here: true })
    }

    /// Takes part in the run of another process of this tool.
    pub fn borrow(parent: &Path, path: PathBuf) -> Result<RunFolder, String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.parent() != Some(parent) || !name.starts_with(RUN) || !path.is_dir() {
            return Err("the folder is not one of a run of this tool".into());
        }
        Ok(RunFolder { path, made_here: false })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn remove(&self) -> std::io::Result<()> {
        if self.made_here { fs::remove_dir_all(&self.path) } else { Ok(()) }
    }
}

/// The user's input source and the internal modes, as they were before the run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub source: Option<String>,
    pub hkl: Option<String>,
    /// Raw mode readings of the text services the protocol uses, by profile id.
    pub modes: BTreeMap<String, Value>,
}

/// What tells input sources apart.
pub trait Source {
    fn id(&self) -> &str;
    fn hkl(&self) -> Option<String>;
    /// It is a text service, which shares its layout with others.
    fn is_service(&self) -> bool;
}

impl Snapshot {
    /// The input source to go back to. A guess would be put in place of what the user had, so a
    /// recorded identity has to be found again, and a layout alone never stands for a text service.
    pub fn before<'a, S: Source>(&self, sources: &'a [S]) -> Result<&'a S, String> {
        let (found, what) = match (&self.source, &self.hkl) {
            (Some(id), _) => (sources.iter().find(|source| source.id().eq_ignore_ascii_case(id)), id),
            (None, Some(hkl)) => {
                let same = |source: &&S| !source.is_service() && source.hkl().as_ref() == Some(hkl);
                (sources.iter().find(same), hkl)
            }
            (None, None) => return Err("the input source from before the run is not known".into()),
        };
        found.ok_or_else(|| format!("the input source from before the run is not to be found: {what}"))
    }
}
