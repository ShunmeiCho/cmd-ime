//! What keeps the tool from doing harm: who is at the machine, which folder it may delete, and which
//! input source it has to put back.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::files;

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
    /// None where a window has one field only, or is not in front.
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

/// What a program shows after the text of the document it was given, or None when it shows something else.
/// Somebody may already have typed into a decoy, and in front of its text too. That is still the document,
/// and nothing but the line end a program adds may be taken for its own.
pub fn added_at_the_end(shown: &str, text: &str, decoy: bool) -> Option<String> {
    let adds = |letter: char| if decoy { matches!(letter, '\r' | '\n') } else { letter.is_whitespace() };
    match shown.strip_prefix(text) {
        Some(rest) if rest.chars().all(adds) => Some(rest.into()),
        _ => (decoy && shown.contains(text)).then(String::new),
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

    /// Where the documents for Notepad go.
    pub fn for_notepad(&self) -> PathBuf {
        self.path.join("notepad")
    }

    /// The names of all of them, those of the processes that took part included. Notepad may keep them as tabs,
    /// and only a person can close those.
    pub fn tabs(&self) -> Vec<String> {
        if !self.made_here {
            return Vec::new();
        }
        let files = fs::read_dir(self.for_notepad()).into_iter().flatten().flatten();
        let mut names = files.map(|file| file.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
        names.sort();
        names
    }

    pub fn remove(&self) -> std::io::Result<()> {
        if self.made_here { fs::remove_dir_all(&self.path) } else { Ok(()) }
    }
}

/// The file with the input state from before a run, there from the first switch until the state has been
/// put back. There is one for all runs, wherever their data goes, so that none can take what an earlier
/// one left behind for the state of the user.
pub struct Kept(PathBuf);

impl Kept {
    pub fn new(folder: &Path) -> Kept {
        Kept(folder.join("cmdime-before-run.json"))
    }

    /// What a run did not put back, if there is anything.
    pub fn left(&self) -> Result<Option<Snapshot>, String> {
        let text = match fs::read(&self.0) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            read => read.map_err(|error| error.to_string()),
        };
        let snapshot = text.and_then(|text| serde_json::from_slice(&text).map_err(|error| error.to_string()));
        snapshot.map(Some).map_err(|error| format!("{}: {error}", self.0.display()))
    }

    /// Nothing may begin before that has been put back.
    pub fn check(&self) -> Result<(), String> {
        match self.left()? {
            None => Ok(()),
            Some(_) => Err("an earlier run did not put the input source back; lab restore does it".into()),
        }
    }

    pub fn keep(&self, snapshot: &Snapshot) -> Result<(), String> {
        files::replace(&self.0, &serde_json::to_vec_pretty(snapshot).map_err(|error| error.to_string())?)
    }

    /// The state was put back.
    pub fn done(&self) -> Result<(), String> {
        match fs::remove_file(&self.0) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(format!("{}: {error}", self.0.display())),
            _ => Ok(()),
        }
    }
}

/// The user's input source and the internal modes, as they were before the run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub source: Option<String>,
    /// Raw mode readings of the text services the protocol uses, by profile id.
    pub modes: BTreeMap<String, Value>,
}

impl Snapshot {
    /// The input source to go back to. One that could not be named, or is not to be found again, would
    /// have to be guessed, and the guess would take the place of what the user had.
    pub fn before<'a, S>(&self, sources: &'a [S], id: impl Fn(&S) -> &str) -> Result<&'a S, String> {
        let before = self.source.as_ref().ok_or("the input source from before the run cannot be named")?;
        let found = sources.iter().find(|source| id(source).eq_ignore_ascii_case(before));
        found.ok_or_else(|| format!("the input source from before the run is not to be found: {before}"))
    }
}
