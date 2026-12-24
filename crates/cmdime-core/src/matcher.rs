//! Which input source a slot stands for.

use crate::json_choice;
use crate::model::{Config, InputSource, SlotId, SourcePreference};
use crate::text;

json_choice! {
    /// Which rule produced a match.
    pub enum MatchTier {
        FallbackLanguage = "fallbackLanguage",
        PreferredId = "preferredID",
        LanguagePrefix = "languagePrefix",
        NameContains = "nameContains",
        None = "none",
    }
}

/// The source that matched, the rule that matched it and the configured value responsible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match<'a> {
    pub source: Option<&'a InputSource>,
    pub tier: MatchTier,
    pub value: Option<String>,
}

/// macOS Dictation registers as a selectable English source under this code name. It types nothing.
const DICTATION: &str = "com.apple.inputmethod.ironwood";

pub fn is_auxiliary(source: &InputSource) -> bool {
    let id = text::lower(&source.id);
    let name = text::lower(&source.name);
    id == DICTATION
        || ["palette", "pressandhold", "dictation"].iter().any(|part| id.contains(part))
        || ["palette", "emoji", "symbols", "dictation"].iter().any(|part| name.contains(part))
}

pub fn is_eligible(source: &InputSource) -> bool {
    source.is_selectable && !is_auxiliary(source)
}

pub fn selectable(sources: &[InputSource]) -> Vec<&InputSource> {
    sources.iter().filter(|s| is_eligible(s)).collect()
}

/// Keeps the first source for each id: the system can list one source twice.
pub fn one_per_id(sources: Vec<InputSource>) -> Vec<InputSource> {
    let mut result: Vec<InputSource> = Vec::new();
    for source in sources {
        if !result.iter().any(|s| s.id == source.id) {
            result.push(source);
        }
    }
    result
}

/// Selectable sources that were not there before, in the current order.
pub fn new_selectable<'a>(previous: &[InputSource], current: &'a [InputSource]) -> Vec<&'a InputSource> {
    selectable(current).into_iter().filter(|s| !previous.iter().any(|p| p.id == s.id)).collect()
}

fn normalized_language(language: &str) -> String {
    text::lower(language).replace('_', "-")
}

pub fn find<'a>(slot: &SlotId, sources: &'a [InputSource], config: &Config) -> Match<'a> {
    match config.input_sources.get(&slot.0) {
        Some(preference) => find_preferred(preference, sources),
        None => find_preferred(&SourcePreference::default(), sources),
    }
}

pub fn find_preferred<'a>(preference: &SourcePreference, sources: &'a [InputSource]) -> Match<'a> {
    let eligible = || sources.iter().filter(|s| is_eligible(s));
    let found = |source, tier, value: &str| Match { source: Some(source), tier, value: Some(value.to_owned()) };

    for id in &preference.preferred_ids {
        if let Some(source) = eligible().find(|s| s.id == *id) {
            return found(source, MatchTier::PreferredId, id);
        }
    }
    if let Some(language) = &preference.fallback_language
        && let Some(source) = eligible().find(|s| s.primary_language().as_ref() == Some(language))
    {
        return found(source, MatchTier::FallbackLanguage, language);
    }
    // The first source that matches any prefix wins, whatever the order of the prefixes.
    let prefixes: Vec<String> = preference.language_prefixes.iter().map(|p| text::lower(p)).collect();
    for source in eligible() {
        let matched = source.languages.iter().find_map(|l| {
            let language = normalized_language(l);
            prefixes.iter().find(|p| language.starts_with(p.as_str()))
        });
        if let Some(prefix) = matched {
            return found(source, MatchTier::LanguagePrefix, prefix);
        }
    }
    let fragments: Vec<String> = preference.name_contains.iter().map(|n| text::lower(n)).collect();
    for source in eligible() {
        let name = text::lower(&source.name);
        // An empty fragment is in no name: Foundation's search never finds one.
        if let Some(fragment) = fragments.iter().find(|f| !f.is_empty() && name.contains(f.as_str())) {
            return found(source, MatchTier::NameContains, fragment);
        }
    }
    Match { source: None, tier: MatchTier::None, value: None }
}

pub fn best<'a>(slot: &SlotId, sources: &'a [InputSource], config: &Config) -> Option<&'a InputSource> {
    find(slot, sources, config).source
}

/// The first slot, in slot order, whose source is the selected one, fallback matches included.
pub fn slot_of(selected: Option<&str>, sources: &[InputSource], config: &Config) -> Option<SlotId> {
    let selected = selected?;
    config.slots.iter().find(|s| best(&s.id, sources, config).is_some_and(|b| b.id == selected)).map(|s| s.id.clone())
}

/// Explains a match relative to the slot's first preferred source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Explanation<'a> {
    Pinned,
    UnavailablePreferred { preferred: String, using: &'a InputSource },
    Automatic(&'a InputSource),
    Unmatched,
}

pub fn explain<'a>(slot: &SlotId, sources: &'a [InputSource], config: &Config) -> Explanation<'a> {
    let result = find(slot, sources, config);
    let Some(source) = result.source else { return Explanation::Unmatched };
    if let Some(preferred) = config.preference(slot).preferred_ids.first() {
        if result.tier == MatchTier::PreferredId && source.id == *preferred {
            return Explanation::Pinned;
        }
        // Later preferred ids are alternatives, not the designated one.
        if source.id != *preferred {
            return Explanation::UnavailablePreferred { preferred: preferred.clone(), using: source };
        }
    }
    Explanation::Automatic(source)
}

/// Whether a source fits a preference's own language and name rules.
fn fits(source: &InputSource, preference: &SourcePreference) -> bool {
    let name = text::lower(&source.name);
    preference.language_prefixes.iter().any(|p| {
        let prefix = text::lower(p);
        source.languages.iter().any(|l| normalized_language(l).starts_with(&prefix))
    }) || preference.name_contains.iter().any(|n| !n.is_empty() && name.contains(&text::lower(n)))
}

impl Config {
    /// Drops a preferred source that fits another slot's rules and not its own.
    pub fn sanitizing_preferred_ids(mut self, sources: &[InputSource]) -> Self {
        let eligible = one_per_id(selectable(sources).into_iter().cloned().collect());
        let slots: Vec<SlotId> = self.slots.iter().map(|s| s.id.clone()).collect();
        for slot in &slots {
            let mut preference = self.preference(slot);
            if preference.language_prefixes.is_empty() && preference.name_contains.is_empty() {
                continue;
            }
            let own = preference.clone();
            preference.preferred_ids.retain(|id| {
                let Some(source) = eligible.iter().find(|s| s.id == *id) else { return true };
                fits(source, &own) || !slots.iter().any(|other| other != slot && fits(source, &self.preference(other)))
            });
            self.input_sources.insert(slot.0.clone(), preference);
        }
        self
    }

    /// Puts a source first in the slot's list of preferred ones.
    pub fn pinning(mut self, source: &str, slot: &SlotId) -> Self {
        let preference = self.input_sources.entry(slot.0.clone()).or_default();
        preference.preferred_ids.retain(|id| id != source);
        preference.preferred_ids.insert(0, source.to_owned());
        self
    }
}
