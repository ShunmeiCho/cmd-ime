//! What to do with the settings file: what opening it gives, what saving it writes, and what a change
//! made by someone else means. The caller reads and writes the bytes.

use crate::json::{self, Extra, Json, ReadResult};
use crate::model::{Binding, CURRENT_VERSION, Config, KeptLauncher, KeyTrigger, Platform, Slot, SourcePreference};
use crate::rules::{AppRule, ProgramRule, WebsiteRule};
use crate::text;
use serde_json::Value;
use std::fmt;

fn value_of(bytes: &[u8]) -> ReadResult<Value> {
    json::parse(&json::text_of(bytes)?)
}

/// Why a file cannot be used.
#[derive(Debug, Clone, PartialEq)]
pub struct Unreadable {
    /// Where and what, on one short line, for the person who edited the file. It gives nothing of the file but the
    /// names of its keys: people paste it into issues.
    pub reason: String,
    /// Something that has to be there is not, rather than being of another kind.
    pub missing: bool,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for Unreadable {}

/// A file as it is, before any migration, with the number of bindings it holds that this build
/// cannot read, or why it cannot be used. For macOS, as `save`, `reload`, `open` and `import` are.
pub fn read(bytes: &[u8]) -> Result<(Config, usize), Unreadable> {
    read_for(Platform::Mac, bytes)
}

/// `read` for a platform: its own field gives the ids the slots prefer, and where that one is not there, is null or
/// is empty there are none, whatever another platform's holds. Settings go back through `save_for` and `reload_for` with
/// the platform they were read for: in memory nothing says whose ids they are.
pub fn read_for(platform: Platform, bytes: &[u8]) -> Result<(Config, usize), Unreadable> {
    let value = value_of(bytes).map_err(|e| Unreadable { reason: e.problem, missing: e.missing })?;
    Config::read_counting_for(platform, &value).map_err(|error| {
        let place = if error.path.is_empty() { "the top level".to_owned() } else { error.place() };
        Unreadable { reason: format!("{place} has the wrong shape ({})", error.problem), missing: error.missing }
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Opened {
    FirstRun(Config),
    Loaded {
        config: Config,
        migrated_from: Option<i64>,
        unread_bindings: usize,
    },
    /// The caller moves the file aside and writes this configuration instead. A file was there, so
    /// this is no first run and the setup guide stays finished.
    Unreadable {
        why: Unreadable,
        replacement: Config,
    },
}

pub fn open(file: Option<&[u8]>) -> Opened {
    let Some(bytes) = file else { return Opened::FirstRun(Config::default()) };
    match read(bytes) {
        Ok((config, unread_bindings)) => Opened::Loaded {
            migrated_from: (config.version < CURRENT_VERSION).then_some(config.version),
            config: config.migrated(),
            unread_bindings,
        },
        Err(why) => Opened::Unreadable { why, replacement: Config { has_completed_setup: true, ..Config::default() } },
    }
}

/// Why the file on disk has to be copied aside before it is written over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackUp {
    /// It is from before slots were stored.
    BeforeSlots,
    /// It does not read, often because someone is halfway through an edit.
    Unreadable,
}

/// Whether a file is from before slots were stored. Its shape says so, not its version: an old build
/// can drop the slots.
pub fn is_from_before_slots(file: &[u8]) -> bool {
    value_of(file).is_ok_and(|v| v.as_object().is_some_and(|o| !o.contains_key("slots")))
}

/// The text to save, and whether the file it replaces needs a copy first. Whatever that file holds
/// and this build does not know stays in the text.
pub fn save(config: &Config, on_disk: Option<&[u8]>) -> (String, Option<BackUp>) {
    save_for(Platform::Mac, config, on_disk)
}

/// `save` for the platform the settings were read for. The ids another platform prefers stay as the file has them.
pub fn save_for(platform: Platform, config: &Config, on_disk: Option<&[u8]>) -> (String, Option<BackUp>) {
    let current = on_disk.map(|file| read_for(platform, file));
    let backup = match (&current, on_disk) {
        (Some(_), Some(file)) if is_from_before_slots(file) => Some(BackUp::BeforeSlots),
        (Some(Err(_)), _) => Some(BackUp::Unreadable),
        _ => None,
    };
    let settings = match current {
        Some(Ok((current, _))) => config.clone().with_unknown_of(current),
        _ => config.clone(),
    };
    (json::pretty(&settings.write_for(platform)), backup)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reloaded {
    /// The settings already applied (the app's own save), or no file, which the next save writes.
    Unchanged,
    Apply {
        config: Config,
        unread_bindings: usize,
    },
    /// The app keeps its settings and leaves the file where it is.
    Unreadable(Unreadable),
}

pub fn reload(file: Option<&[u8]>, applied: &Config) -> Reloaded {
    reload_for(Platform::Mac, file, applied)
}

/// `reload` for the platform the settings were read for. Another choice of ids for another platform is no change.
pub fn reload_for(platform: Platform, file: Option<&[u8]>, applied: &Config) -> Reloaded {
    match file.map(|file| read_for(platform, file)) {
        None => Reloaded::Unchanged,
        Some(Err(why)) => Reloaded::Unreadable(why),
        Some(Ok((config, unread_bindings))) => {
            let config = config.migrated();
            // A save keeps the bindings that do not read, so how many there are is no change either.
            let same = Config { kept: applied.kept.clone(), ..config.clone() } == *applied;
            if same { Reloaded::Unchanged } else { Reloaded::Apply { config, unread_bindings } }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Imported {
    /// From a newer CmdIME. Refused before it is read, because it could read here and lose things.
    TooNew(i64),
    Unreadable(Unreadable),
    /// The settings, and the text to write for them.
    Ready {
        config: Config,
        text: String,
        unread_bindings: usize,
    },
}

pub fn import(file: &[u8]) -> Imported {
    let version = value_of(file).ok().and_then(|v| i64::read(v.get("version")?).ok());
    if let Some(version) = version.filter(|v| *v > CURRENT_VERSION) {
        return Imported::TooNew(version);
    }
    match read(file) {
        Err(why) => Imported::Unreadable(why),
        Ok((config, unread_bindings)) => {
            let imported = Config { has_completed_setup: true, ..config.migrated() };
            Imported::Ready { text: json::pretty(&imported.write()), config: imported, unread_bindings }
        }
    }
}

/// One entry of a list of settings, as a save sees it.
trait Entry: PartialEq {
    /// Whether the other one is for the same slot, trigger, app, domain or program.
    fn has_the_key_of(&self, other: &Self) -> bool;
    /// What this build does not know about the entry becomes what the file has there: nothing, for an
    /// entry that is not in the file.
    fn take_unknown_of(&mut self, theirs: Option<&Self>);
}

fn unknown_of(theirs: Option<&Extra>) -> Extra {
    theirs.cloned().unwrap_or_default()
}

/// The one rule for which entry of the file each entry of the settings continues, and with it for whose
/// unknown content goes where. A list can hold several entries for one trigger or app. So those that say
/// the same, as far as this build reads them, go together first, and then those with the same key, both
/// times in the order they stand in; an entry of the file goes to one entry of the settings at most.
fn take_unknown<T: Entry>(mine: &mut [T], theirs: &[T]) {
    let mut is_free = vec![true; theirs.len()];
    let mut place = vec![None; mine.len()];
    let rounds: [fn(&T, &T) -> bool; 2] = [T::eq, T::has_the_key_of];
    for is_continued_by in rounds {
        for (entry, place) in mine.iter().zip(&mut place).filter(|(_, place)| place.is_none()) {
            *place = (0..theirs.len()).find(|&at| is_free[at] && is_continued_by(entry, &theirs[at]));
            if let Some(at) = *place {
                is_free[at] = false;
            }
        }
    }
    for (entry, place) in mine.iter_mut().zip(place) {
        entry.take_unknown_of(place.map(|at| &theirs[at]));
    }
}

impl Entry for Slot {
    fn has_the_key_of(&self, other: &Self) -> bool {
        self.id == other.id
    }
    fn take_unknown_of(&mut self, theirs: Option<&Self>) {
        self.extra = unknown_of(theirs.map(|t| &t.extra));
    }
}

impl Entry for AppRule {
    fn has_the_key_of(&self, other: &Self) -> bool {
        text::same(&self.app, &other.app)
    }
    fn take_unknown_of(&mut self, theirs: Option<&Self>) {
        self.extra = unknown_of(theirs.map(|t| &t.extra));
    }
}

impl Entry for WebsiteRule {
    fn has_the_key_of(&self, other: &Self) -> bool {
        text::same(&self.domain, &other.domain)
    }
    fn take_unknown_of(&mut self, theirs: Option<&Self>) {
        self.extra = unknown_of(theirs.map(|t| &t.extra));
    }
}

impl Entry for ProgramRule {
    fn has_the_key_of(&self, other: &Self) -> bool {
        text::same(&self.name, &other.name)
    }
    fn take_unknown_of(&mut self, theirs: Option<&Self>) {
        self.extra = unknown_of(theirs.map(|t| &t.extra));
    }
}

/// A slot and how it finds its source.
impl Entry for (&String, &mut SourcePreference) {
    fn has_the_key_of(&self, other: &Self) -> bool {
        self.0 == other.0
    }
    fn take_unknown_of(&mut self, theirs: Option<&Self>) {
        self.1.extra = unknown_of(theirs.map(|t| &t.1.extra));
    }
}

impl Entry for Binding {
    fn has_the_key_of(&self, other: &Self) -> bool {
        self.trigger == other.trigger
    }
    /// An action of another kind or another key to send is a new one, with nothing unknown about it.
    fn take_unknown_of(&mut self, theirs: Option<&Self>) {
        self.extra = unknown_of(theirs.map(|t| &t.extra));
        take_unknown_of_trigger(&mut self.trigger, theirs.map(|t| &t.trigger));
        let action = theirs.map(|t| &t.action).filter(|a| a.kind == self.action.kind);
        self.action.extra = unknown_of(action.map(|a| &a.extra));
        if let Some(output) = &mut self.action.output {
            let theirs = action.and_then(|a| a.output.as_ref()).filter(|theirs| **theirs == *output);
            take_unknown_of_trigger(output, theirs);
        }
    }
}

fn take_unknown_of_trigger(mine: &mut KeyTrigger, theirs: Option<&KeyTrigger>) {
    mine.extra = unknown_of(theirs.map(|t| &t.extra));
    mine.extra_sides = unknown_of(theirs.map(|t| &t.extra_sides));
}

impl Config {
    /// These settings with what the file about to be replaced holds beyond this build's understanding, and
    /// with nothing else of that kind: what they brought along from an earlier look at the file may have
    /// been taken out of it since.
    pub fn with_unknown_of(mut self, mut file: Config) -> Config {
        take_unknown(&mut self.slots, &file.slots);
        take_unknown(&mut self.bindings, &file.bindings);
        take_unknown(&mut self.app_rules, &file.app_rules);
        take_unknown(&mut self.website_rules, &file.website_rules);
        take_unknown(&mut self.program_rules, &file.program_rules);
        let mut mine: Vec<_> = self.input_sources.iter_mut().collect();
        take_unknown(&mut mine, &file.input_sources.iter_mut().collect::<Vec<_>>());
        self.indicator_behaviour.extra = file.indicator_behaviour.extra;
        // A launcher setting changed here is a new one.
        if self.launcher_default != file.launcher_default {
            file.kept.launcher = KeptLauncher::Nothing;
        }
        self.kept = file.kept;
        self
    }
}
