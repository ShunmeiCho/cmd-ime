//! What to do with the settings file: what opening it gives, what saving it writes, and what a change
//! made by someone else means. The caller reads and writes the bytes.

use crate::json::{self, Json, ReadResult};
use crate::model::{CURRENT_VERSION, Config, Kept};
use crate::text;
use serde_json::Value;

fn value_of(bytes: &[u8]) -> ReadResult<Value> {
    json::parse(&json::text_of(bytes)?)
}

/// A file as it is, before any migration, with the number of bindings it holds that this build
/// cannot read, or why it cannot be used, in words for the person who edited it.
pub fn read(bytes: &[u8]) -> Result<(Config, usize), String> {
    let value = value_of(bytes).map_err(|e| e.problem)?;
    Config::read_counting(&value).map_err(|error| {
        let place = if error.path.is_empty() { "the top level".to_owned() } else { error.path.join(".") };
        format!("{place} has the wrong shape ({})", error.problem)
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
        reason: String,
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
        Err(reason) => Opened::Unreadable { reason, replacement: Config { has_completed_setup: true, ..Config::default() } },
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
    let current = on_disk.map(read);
    let backup = match (&current, on_disk) {
        (Some(_), Some(file)) if is_from_before_slots(file) => Some(BackUp::BeforeSlots),
        (Some(Err(_)), _) => Some(BackUp::Unreadable),
        _ => None,
    };
    let text = match &current {
        Some(Ok((current, _))) => json::pretty(&config.clone().keeping_unknown_of(current).write()),
        _ => json::pretty(&config.write()),
    };
    (text, backup)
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
    Unreadable(String),
}

pub fn reload(file: Option<&[u8]>, applied: &Config) -> Reloaded {
    match file.map(read) {
        None => Reloaded::Unchanged,
        Some(Err(reason)) => Reloaded::Unreadable(reason),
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
    Unreadable(String),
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
        Err(reason) => Imported::Unreadable(reason),
        Ok((config, unread_bindings)) => {
            let imported = Config { has_completed_setup: true, ..config.migrated() };
            Imported::Ready { text: json::pretty(&imported.write()), config: imported, unread_bindings }
        }
    }
}

impl Config {
    /// Holds, beyond this build's understanding, what another configuration holds, which was read from
    /// the file about to be replaced: what someone added there stays and what someone took out does
    /// not come back. A slot is the same by its id, a binding by its trigger, a rule by what it is
    /// for; one that is not in the file keeps what it has.
    pub fn keeping_unknown_of(mut self, file: &Config) -> Config {
        let launcher = if self.launcher_default == file.launcher_default { &file.kept.launcher } else { &self.kept.launcher };
        self.kept = Kept { launcher: launcher.clone(), ..file.kept.clone() };
        self.indicator_behaviour.extra.clone_from(&file.indicator_behaviour.extra);
        for slot in &mut self.slots {
            if let Some(theirs) = file.slot(&slot.id) {
                slot.extra.clone_from(&theirs.extra);
            }
        }
        for binding in &mut self.bindings {
            let Some(theirs) = file.bindings.iter().find(|b| b.trigger == binding.trigger) else { continue };
            binding.extra.clone_from(&theirs.extra);
            binding.trigger.extra.clone_from(&theirs.trigger.extra);
            binding.trigger.extra_sides.clone_from(&theirs.trigger.extra_sides);
            if binding.action.kind == theirs.action.kind {
                binding.action.extra.clone_from(&theirs.action.extra);
            }
            if let (Some(mine), Some(theirs)) = (&mut binding.action.output, &theirs.action.output)
                && *mine == *theirs
            {
                mine.extra.clone_from(&theirs.extra);
                mine.extra_sides.clone_from(&theirs.extra_sides);
            }
        }
        for rule in &mut self.app_rules {
            if let Some(theirs) = file.app_rules.iter().find(|r| text::same(&r.app, &rule.app)) {
                rule.extra.clone_from(&theirs.extra);
            }
        }
        for rule in &mut self.website_rules {
            if let Some(theirs) = file.website_rules.iter().find(|r| text::same(&r.domain, &rule.domain)) {
                rule.extra.clone_from(&theirs.extra);
            }
        }
        for rule in &mut self.program_rules {
            if let Some(theirs) = file.program_rules.iter().find(|r| text::same(&r.name, &rule.name)) {
                rule.extra.clone_from(&theirs.extra);
            }
        }
        for (slot, preference) in &mut self.input_sources {
            if let Some(theirs) = file.input_sources.get(slot) {
                preference.extra.clone_from(&theirs.extra);
            }
        }
        self
    }
}
