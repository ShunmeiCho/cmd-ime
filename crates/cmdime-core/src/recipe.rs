//! How a switch has to be made for an input method to become active in the focused app.
//!
//! Selecting a source from a background process changes the system's current source, but some Japanese
//! input methods stay detached from the focused app. The Kana key goes through the system's own
//! switching path and attaches them, but picks the last-used Japanese source, so the slot's source is
//! selected right after it.

use crate::json::{Fields, Json, ReadResult, Writer};
use crate::json_choice;
use crate::model::InputSource;
use crate::text;
use serde_json::Value;

json_choice! {
    pub enum Strategy {
        Select = "select",
        /// The Kana key first, then the slot's source.
        KanaThenSelect = "kanaThenSelect",
    }
}

/// Sources whose id starts with a prefix are entered with a strategy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub prefix: String,
    pub strategy: Strategy,
    /// Milliseconds between the Kana key and the selection.
    pub delay_ms: Option<i64>,
}

impl Recipe {
    pub fn new(prefix: impl Into<String>, strategy: Strategy) -> Self {
        Recipe { prefix: prefix.into(), strategy, delay_ms: None }
    }
}

impl Json for Recipe {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Recipe { prefix: f.need("sourceIDPrefix")?, strategy: f.need("strategy")?, delay_ms: f.maybe("delayMs")? })
    }
    fn write(&self) -> Value {
        Writer::default().put("sourceIDPrefix", &self.prefix).put("strategy", &self.strategy).put_some("delayMs", &self.delay_ms).done()
    }
}

/// Input methods measured to need more than a plain selection.
pub const BUILT_IN: [(&str, Strategy); 2] = [
    ("com.google.inputmethod.Japanese", Strategy::KanaThenSelect),
    // Keeps its own alphanumeric or kana mode across selections.
    ("dev.ensan.inputmethod.azooKeyMac", Strategy::KanaThenSelect),
];

/// 20 ms lost one switch in six on azooKey; 60 ms lost none on Google Japanese Input or azooKey.
pub const DEFAULT_DELAY_MS: i64 = 60;
pub const MAX_DELAY_MS: i64 = 500;
/// The Kana key on every macOS keyboard, not only Japanese ones.
pub const KANA_KEY_CODE: i64 = 104;

/// The user's recipes win over the built-in ones, so a plain-select recipe can switch one off.
pub fn recipe_for(target: &InputSource, user: &[Recipe]) -> Option<Recipe> {
    let own = user.iter().find(|r| text::starts_with(&target.id, &r.prefix)).cloned();
    own.or_else(|| BUILT_IN.iter().find(|(prefix, _)| target.id.starts_with(prefix)).map(|(prefix, s)| Recipe::new(*prefix, *s)))
}

pub fn strategy(target: &InputSource, user: &[Recipe]) -> Strategy {
    recipe_for(target, user).map_or(Strategy::Select, |r| r.strategy)
}

pub fn delay_ms(target: &InputSource, user: &[Recipe]) -> i64 {
    recipe_for(target, user).and_then(|r| r.delay_ms).map_or(DEFAULT_DELAY_MS, |ms| ms.clamp(0, MAX_DELAY_MS))
}

/// Whether the Kana key goes first. It only switches to Japanese sources, and inside Japanese the
/// system no longer switches on it: the app would get the key.
pub fn needs_kana(target: &InputSource, current: Option<&InputSource>, user: &[Recipe]) -> bool {
    let is_japanese = |s: &InputSource| s.primary_language().as_deref() == Some("ja");
    strategy(target, user) == Strategy::KanaThenSelect && is_japanese(target) && !current.is_some_and(is_japanese)
}

/// Why an entry of the recipe file was skipped; the number counts from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecipeProblem {
    InvalidFile,
    UnknownShape(usize),
    EmptyPrefix(usize),
}

/// Reads the recipe file entry by entry, so that one bad recipe does not discard the rest.
pub fn read_file(contents: &str) -> (Vec<Recipe>, Vec<RecipeProblem>) {
    let parsed = crate::loose_json::parse(contents);
    let Some(entries) = parsed.as_ref().and_then(|v| v.get("recipes")).and_then(Value::as_array) else {
        return (Vec::new(), vec![RecipeProblem::InvalidFile]);
    };
    let mut recipes = Vec::new();
    let mut problems = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match Recipe::read(entry) {
            Err(_) => problems.push(RecipeProblem::UnknownShape(index + 1)),
            // The old build passes each entry on as JSON again, and JSON holds no infinite number.
            Ok(_) if holds_infinity(entry) => problems.push(RecipeProblem::UnknownShape(index + 1)),
            // An empty prefix would match every input source.
            Ok(recipe) if recipe.prefix.trim_matches(|c: char| text::is_space(c) && !is_newline(c)).is_empty() => {
                problems.push(RecipeProblem::EmptyPrefix(index + 1));
            }
            Ok(recipe) => recipes.push(recipe),
        }
    }
    (recipes, problems)
}

fn holds_infinity(value: &Value) -> bool {
    match value {
        Value::Number(number) => number.as_f64().is_none_or(f64::is_infinite),
        Value::Array(items) => items.iter().any(holds_infinity),
        Value::Object(fields) => fields.values().any(holds_infinity),
        _ => false,
    }
}

fn is_newline(c: char) -> bool {
    matches!(c, '\u{0A}'..='\u{0D}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
