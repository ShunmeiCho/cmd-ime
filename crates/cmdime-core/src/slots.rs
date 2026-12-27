//! Editing slots: adding, removing, renaming, moving, assigning a source. Every edit takes a
//! configuration and gives back a new one, or says why it cannot be done.

use crate::json::{Fields, Json, ReadResult, Writer};
use crate::json_choice;
use crate::language_names;
use crate::matcher::{self, MatchTier};
use crate::model::*;
use crate::shortcut;
use crate::text;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotError {
    SourceAlreadyUsed,
    LastSlot,
    InvalidName,
    DuplicateName,
    InvalidTint(String),
    UnknownSlot(SlotId),
    SlotAlreadyExists(SlotId),
    /// The source has an empty id, is not selectable, or is an auxiliary one.
    InvalidSource,
    InvalidSymbol(String),
}

type Edit<T> = Result<T, SlotError>;

/// What a removed slot took with it, so that undo can put it back. Offsets are into the
/// configuration before the removal.
#[derive(Debug, Clone, PartialEq)]
pub struct RemovedSlot {
    pub slot: Slot,
    pub index: usize,
    pub bindings: Vec<RemovedBinding>,
    pub preference: Option<SourcePreference>,
    pub custom_colour: Option<String>,
    /// The key a removed Toggle handed back to the slot it came from; undo takes it away again.
    pub given_back: Option<Binding>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemovedBinding {
    pub offset: usize,
    pub binding: Binding,
}

impl Json for RemovedBinding {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(RemovedBinding { offset: f.need::<i64>("offset")?.max(0) as usize, binding: f.need("binding")? })
    }
    fn write(&self) -> Value {
        Writer::default().put("offset", &(self.offset as i64)).put("binding", &self.binding).done()
    }
}

impl Json for RemovedSlot {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(RemovedSlot {
            slot: f.need("slot")?,
            index: f.need::<i64>("index")?.max(0) as usize,
            bindings: f.or("bindings", Vec::new())?,
            preference: f.maybe("preference")?,
            custom_colour: f.maybe("customIndicatorColorHex")?,
            given_back: f.maybe("givenBack")?,
        })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put("slot", &self.slot)
            .put("index", &(self.index as i64))
            .put("bindings", &self.bindings)
            .put_some("preference", &self.preference)
            .put_some("customIndicatorColorHex", &self.custom_colour)
            .put_some("givenBack", &self.given_back)
            .done()
    }
}

json_choice! {
    /// What a slot's card says about its source.
    pub enum SourceStatus {
        Ok = "ok",
        /// Another slot names the same source on purpose.
        Duplicate = "duplicate",
        /// The source this slot names is not installed, so it fell back to another one.
        SourceMissing = "sourceMissing",
    }
}

/// How a source currently takes part in the slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceUsage {
    Available,
    /// The slot's first preferred source.
    Owned(SlotId),
    Resolved(SlotId, MatchTier),
}

/// What choosing a source for a slot would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceSelection {
    Unchanged,
    Assign,
    Swap(SlotId),
    UsedBy(SlotId),
    Unavailable,
}

fn slug(name: &str) -> String {
    let lowered = text::lower(name);
    let words: Vec<&str> = lowered.split(|c: char| !matches!(c, 'a'..='z' | '0'..='9')).filter(|w| !w.is_empty()).collect();
    if words.is_empty() { "slot".into() } else { words.join("-") }
}

impl Config {
    /// One slot per primary language, from the first eligible source in system order; the default
    /// configuration when none can be detected.
    pub fn detected(sources: &[InputSource]) -> Config {
        let mut result = Config::empty();
        let mut languages: Vec<String> = Vec::new();
        for source in matcher::selectable(sources) {
            let Some(language) = source.primary_language() else { continue };
            if languages.contains(&language) {
                continue;
            }
            if let Ok((config, _)) = result.adding_slot(source, None, None) {
                result = config;
                languages.push(language);
            }
        }
        if result.slots.is_empty() { Config::default() } else { result }
    }

    /// Replaces everything the slots own, keeping the global settings.
    pub fn rebuilding_slots(&self, sources: &[InputSource]) -> Config {
        let detected = Config::detected(sources);
        Config {
            version: CURRENT_VERSION,
            slots: detected.slots,
            bindings: detected.bindings,
            input_sources: detected.input_sources,
            indicator_custom_slot_colours: Default::default(),
            ..self.clone()
        }
    }

    /// The slot a person names: its exact id, or its id or name in any case when only one fits.
    pub fn slot_matching(&self, query: &str) -> Option<&Slot> {
        if let Some(exact) = self.slot(&query.into()) {
            return Some(exact);
        }
        let mut fits = self.slots.iter().filter(|s| text::same_ignoring_case(&s.id.0, query) || text::same_ignoring_case(&s.name, query));
        let first = fits.next()?;
        fits.next().is_none().then_some(first)
    }

    pub fn slot_name(&self, slot: &SlotId) -> String {
        self.slot(slot).map_or_else(|| slot.0.clone(), |s| s.name.clone())
    }

    pub fn unassigned_sources<'a>(&self, sources: &'a [InputSource]) -> Vec<&'a InputSource> {
        let resolved: Vec<&str> = self.slots.iter().filter_map(|s| matcher::best(&s.id, sources, self)).map(|s| s.id.as_str()).collect();
        matcher::selectable(sources).into_iter().filter(|s| !resolved.iter().any(|r| text::same(r, &s.id))).collect()
    }

    /// The other slots that end up on the same source.
    pub fn duplicate_slots(&self, slot: &SlotId, sources: &[InputSource]) -> Vec<SlotId> {
        if self.slot(slot).is_none() {
            return Vec::new();
        }
        let Some(source) = matcher::best(slot, sources, self) else { return Vec::new() };
        let mut seen = vec![slot.clone()];
        let mut result = Vec::new();
        for other in &self.slots {
            if seen.contains(&other.id) {
                continue;
            }
            seen.push(other.id.clone());
            if matcher::best(&other.id, sources, self).is_some_and(|s| text::same(&s.id, &source.id)) {
                result.push(other.id.clone());
            }
        }
        result
    }

    /// A slot that fell back onto another slot's source is the one with the problem; the slot it
    /// landed on is not blamed as a duplicate.
    pub fn source_status(&self, slot: &SlotId, sources: &[InputSource]) -> SourceStatus {
        if self.is_missing_its_source(slot, sources) {
            return SourceStatus::SourceMissing;
        }
        let is_deliberate = |other: &SlotId| !self.is_missing_its_source(other, sources);
        if self.duplicate_slots(slot, sources).iter().any(is_deliberate) { SourceStatus::Duplicate } else { SourceStatus::Ok }
    }

    fn is_missing_its_source(&self, slot: &SlotId, sources: &[InputSource]) -> bool {
        let preferred = self.preference(slot).preferred_ids;
        // A slot that names no source (language only) is not missing anything.
        !preferred.is_empty() && matcher::best(slot, sources, self).is_some_and(|s| !preferred.iter().any(|p| text::same(p, &s.id)))
    }

    pub fn next_free_one_shot(&self) -> Option<KeyTrigger> {
        ["left-command", "right-command", "left-option", "right-option", "left-control"]
            .iter()
            .filter_map(|name| shortcut::parse(name).ok())
            .find(|t| !self.bindings.iter().any(|b| b.enabled && b.trigger.key_code == t.key_code))
    }

    /// Adds a slot for a source, with the next free modifier key as its trigger.
    pub fn adding_slot(&self, source: &InputSource, name: Option<&str>, at: Option<i64>) -> Edit<(Config, Slot)> {
        self.validate_source(source, None)?;
        let language = source.primary_language();
        let language_name = language.as_deref().and_then(language_names::english_name);
        let base = slug(language_name.unwrap_or(&source.name));
        let id = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .map(SlotId)
            .find(|id| self.slot(id).is_none())
            .expect("an endless series of names has a free one");
        let has_same_language = language.as_ref().is_some_and(|language| {
            self.slots.iter().any(|slot| {
                let preference = self.preference(&slot.id);
                match &preference.fallback_language {
                    Some(fallback) => fallback == language,
                    None => preference.language_prefixes.contains(language),
                }
            })
        });
        let automatic = if has_same_language { &source.name } else { language_name.unwrap_or(&source.name) };
        let trimmed = text::trim(name.unwrap_or(automatic));
        if trimmed.is_empty() {
            return Err(SlotError::InvalidName);
        }
        let used: Vec<String> = self.slots.iter().map(|s| s.tint.clone()).collect();
        let slot = Slot::new(id.clone(), trimmed, next_colour(&id, &used));
        let mut result = self.clone();
        let count = self.slots.len() as i64;
        result.slots.insert(at.unwrap_or(count).clamp(0, count) as usize, slot.clone());
        result.input_sources.insert(
            id.0.clone(),
            SourcePreference { preferred_ids: vec![source.id.clone()], fallback_language: language, ..Default::default() },
        );
        if let Some(trigger) = self.next_free_one_shot() {
            result.bindings.push(Binding::new(trigger, Action::switch(id)));
        }
        Ok((result, slot))
    }

    pub fn assigning_source(&self, source: &InputSource, slot: &SlotId) -> Edit<Config> {
        self.need_slot(slot)?;
        self.validate_source(source, Some(slot))?;
        Ok(self.clone().preferring(&source.id, source.primary_language(), slot))
    }

    /// Makes a source the slot's choice. A slot with an older file's rules keeps them and its list of
    /// earlier choices; any other slot holds exactly one source and its language.
    fn preferring(self, source: &str, language: Option<String>, slot: &SlotId) -> Config {
        let mut preference = self.preference(slot);
        if preference.has_legacy_rules(slot) {
            return self.pinning(source, slot);
        }
        preference.preferred_ids = vec![source.to_owned()];
        preference.fallback_language = language;
        let mut result = self;
        result.input_sources.insert(slot.0.clone(), preference);
        result
    }

    pub fn removing_slot(&self, slot: &SlotId) -> Edit<(Config, RemovedSlot)> {
        let Some(index) = self.slots.iter().position(|s| s.id == *slot) else { return Err(SlotError::UnknownSlot(slot.clone())) };
        if self.slots.iter().all(|s| s.id == *slot) {
            return Err(SlotError::LastSlot);
        }
        let toggle = self.toggle().filter(|t| t.action.names(slot)).cloned();
        let mut result = self.clone();
        result.slots.retain(|s| s.id != *slot);
        result.bindings.retain(|b| !b.action.names(slot));
        result.input_sources.remove(&slot.0);
        result.indicator_custom_slot_colours.remove(&slot.0);
        let before = result.bindings.len();
        result = result.giving_back(toggle.as_ref());
        let given_back = (result.bindings.len() > before).then(|| result.bindings[before].clone());
        let removed = RemovedSlot {
            slot: self.slots[index].clone(),
            index,
            bindings: self
                .bindings
                .iter()
                .enumerate()
                .filter(|(_, b)| b.action.names(slot))
                .map(|(offset, binding)| RemovedBinding { offset, binding: binding.clone() })
                .collect(),
            preference: self.input_sources.get(&slot.0).cloned(),
            custom_colour: self.indicator_custom_slot_colours.get(&slot.0).cloned(),
            given_back,
        };
        Ok((result, removed))
    }

    /// Puts a removed slot back where it was. A trigger something else has taken since is left out
    /// and returned.
    pub fn restoring_slot(&self, removed: &RemovedSlot) -> Edit<(Config, Vec<RemovedBinding>)> {
        let id = &removed.slot.id;
        if self.slot(id).is_some() {
            return Err(SlotError::SlotAlreadyExists(id.clone()));
        }
        if let Some(source) = removed.preference.as_ref().and_then(|p| p.preferred_ids.first())
            && self.owner_of(source, None).is_some()
        {
            return Err(SlotError::SourceAlreadyUsed);
        }
        let mut result = self.clone();
        result.slots.insert(removed.index.min(result.slots.len()), removed.slot.clone());
        // The key the Toggle handed back is the Toggle's again, but only when that Toggle comes back.
        if let Some(given_back) = &removed.given_back
            && let Some(toggle) = removed.bindings.iter().find(|b| b.binding.action.kind == ActionType::ToggleSlots)
            && result.can_restore(&toggle.binding)
            && let Some(at) = result.bindings.iter().position(|b| b == given_back)
        {
            result.bindings.remove(at);
        }
        match &removed.preference {
            Some(preference) => result.input_sources.insert(id.0.clone(), preference.clone()),
            None => result.input_sources.remove(&id.0),
        };
        match &removed.custom_colour {
            Some(colour) => result.indicator_custom_slot_colours.insert(id.0.clone(), colour.clone()),
            None => result.indicator_custom_slot_colours.remove(&id.0),
        };
        let mut skipped: Vec<RemovedBinding> = Vec::new();
        for entry in &removed.bindings {
            let is_taken = entry.binding.enabled && result.conflicting_binding(&entry.binding.trigger, id).is_some();
            if !result.can_restore(&entry.binding) || is_taken {
                skipped.push(entry.clone());
                continue;
            }
            let index = entry.offset.saturating_sub(skipped.len()).min(result.bindings.len());
            result.bindings.insert(index, entry.binding.clone());
        }
        Ok((result, skipped))
    }

    /// A Toggle comes back only while its other slot still exists and no other Toggle took its place.
    fn can_restore(&self, binding: &Binding) -> bool {
        binding.action.kind != ActionType::ToggleSlots
            || (binding.action.roles.iter().flatten().all(|r| self.slot(r).is_some()) && self.toggle().is_none())
    }

    /// Moves a slot to a final position.
    pub fn moving_slot_to(&self, from: i64, to: i64) -> Config {
        let mut result = self.clone();
        if (0..self.slots.len() as i64).contains(&from) {
            let slot = result.slots.remove(from as usize);
            let last = result.slots.len() as i64;
            result.slots.insert(to.clamp(0, last) as usize, slot);
        }
        result
    }

    pub fn moving_slot_by(&self, slot: &SlotId, offset: i64) -> Config {
        let Some(index) = self.slots.iter().position(|s| s.id == *slot) else { return self.clone() };
        let index = index as i64;
        let step = offset.max(-index).min(self.slots.len() as i64 - 1 - index);
        self.moving_slot_to(index, index + step)
    }

    pub fn renaming_slot(&self, slot: &SlotId, name: &str) -> Edit<Config> {
        let index = self.need_slot(slot)?;
        let trimmed = text::trim(name);
        if trimmed.is_empty() {
            return Err(SlotError::InvalidName);
        }
        if self.slots.iter().any(|s| s.id != *slot && text::same_ignoring_case(text::trim(&s.name), trimmed)) {
            return Err(SlotError::DuplicateName);
        }
        let mut result = self.clone();
        result.slots[index].name = trimmed.to_owned();
        Ok(result)
    }

    pub fn tinting_slot(&self, slot: &SlotId, colour: &str) -> Edit<Config> {
        let index = self.need_slot(slot)?;
        let colour = normalized_colour(colour).ok_or_else(|| SlotError::InvalidTint(colour.to_owned()))?;
        let mut result = self.clone();
        result.slots[index].tint = colour;
        Ok(result)
    }

    /// Sets the slot's symbol, or clears it when there is none or it is blank.
    pub fn setting_symbol(&self, slot: &SlotId, symbol: Option<&str>) -> Edit<Config> {
        let index = self.need_slot(slot)?;
        let is_blank = symbol.is_none_or(|s| text::trim(s).is_empty());
        let valid = symbol.and_then(valid_symbol);
        if !is_blank && valid.is_none() {
            return Err(SlotError::InvalidSymbol(symbol.unwrap_or("").to_owned()));
        }
        let mut result = self.clone();
        result.slots[index].symbol = valid;
        Ok(result)
    }

    fn need_slot(&self, slot: &SlotId) -> Edit<usize> {
        self.slots.iter().position(|s| s.id == *slot).ok_or_else(|| SlotError::UnknownSlot(slot.clone()))
    }

    /// Whether this source is the slot's own choice, the first one it prefers.
    fn has_chosen(&self, slot: &SlotId, source: &str) -> bool {
        self.input_sources.get(&slot.0).and_then(|p| p.preferred_ids.first()).is_some_and(|p| text::same(p, source))
    }

    /// The first slot whose own choice is this source.
    fn owner_of(&self, source: &str, except: Option<&SlotId>) -> Option<&SlotId> {
        self.slots.iter().map(|s| &s.id).find(|id| Some(*id) != except && self.has_chosen(id, source))
    }

    fn validate_source(&self, source: &InputSource, except: Option<&SlotId>) -> Edit<()> {
        if text::trim(&source.id).is_empty() || !matcher::is_eligible(source) {
            return Err(SlotError::InvalidSource);
        }
        if self.owner_of(&source.id, except).is_some() {
            return Err(SlotError::SourceAlreadyUsed);
        }
        Ok(())
    }

    /// A source's first use: a slot's own choice wins; otherwise the first slot that ends up on it.
    pub fn source_usage(&self, source: &InputSource, sources: &[InputSource]) -> SourceUsage {
        if let Some(owner) = self.owner_of(&source.id, None) {
            return SourceUsage::Owned(owner.clone());
        }
        for slot in &self.slots {
            let result = matcher::find(&slot.id, sources, self);
            if result.source.is_some_and(|s| text::same(&s.id, &source.id)) {
                return SourceUsage::Resolved(slot.id.clone(), result.tier);
            }
        }
        SourceUsage::Available
    }

    pub fn source_selection(&self, source: &InputSource, slot: &SlotId, sources: &[InputSource]) -> SourceSelection {
        let is_listed = matcher::selectable(sources).iter().any(|s| text::same(&s.id, &source.id));
        if self.slot(slot).is_none() || text::trim(&source.id).is_empty() || !is_listed {
            return SourceSelection::Unavailable;
        }
        let owners: Vec<&SlotId> = self.slots.iter().map(|s| &s.id).filter(|id| *id != slot && self.has_chosen(id, &source.id)).collect();
        if let Some(owner) = owners.first() {
            return if owners.len() == 1 && self.swapping_sources(slot, owner, sources).is_ok() {
                SourceSelection::Swap((*owner).clone())
            } else {
                SourceSelection::UsedBy((*owner).clone())
            };
        }
        if self.has_chosen(slot, &source.id) { SourceSelection::Unchanged } else { SourceSelection::Assign }
    }

    pub fn selecting_source(&self, source: &InputSource, slot: &SlotId, sources: &[InputSource]) -> Edit<Config> {
        self.need_slot(slot)?;
        match self.source_selection(source, slot, sources) {
            SourceSelection::Unchanged => Ok(self.clone()),
            SourceSelection::Assign => self.assigning_source(source, slot),
            SourceSelection::Swap(other) => self.swapping_sources(slot, &other, sources),
            SourceSelection::UsedBy(_) => Err(SlotError::SourceAlreadyUsed),
            SourceSelection::Unavailable => Err(SlotError::InvalidSource),
        }
    }

    /// Exchanges what two slots prefer, leaving names, triggers and older matching rules where they
    /// are. A preferred source that is missing keeps its id and language through the exchange, so the
    /// other slot finds it again when it is reinstalled.
    pub fn swapping_sources(&self, first: &SlotId, second: &SlotId, sources: &[InputSource]) -> Edit<Config> {
        self.need_slot(first)?;
        self.need_slot(second)?;
        if first == second {
            return Ok(self.clone());
        }
        let (Some(first_match), Some(second_match)) = (matcher::best(first, sources, self), matcher::best(second, sources, self)) else {
            return Err(SlotError::InvalidSource);
        };
        let first_preference = self.preference(first);
        let second_preference = self.preference(second);
        let first_id = first_preference.preferred_ids.first().unwrap_or(&first_match.id).clone();
        let second_id = second_preference.preferred_ids.first().unwrap_or(&second_match.id).clone();
        if text::trim(&first_id).is_empty() || text::trim(&second_id).is_empty() {
            return Err(SlotError::InvalidSource);
        }
        let mut others = self.slots.iter().map(|s| &s.id).filter(|id| *id != first && *id != second);
        let is_elsewhere = others.any(|id| self.has_chosen(id, &first_id) || self.has_chosen(id, &second_id));
        if text::same(&first_id, &second_id) || is_elsewhere {
            return Err(SlotError::SourceAlreadyUsed);
        }
        let language = |id: &str, preference: &SourcePreference, matched: &InputSource| match matcher::selectable(sources)
            .into_iter()
            .find(|s| s.id == id)
        {
            Some(installed) => installed.primary_language(),
            None => preference.fallback_language.clone().or_else(|| matched.primary_language()),
        };
        let first_language = language(&first_id, &first_preference, first_match);
        let second_language = language(&second_id, &second_preference, second_match);
        Ok(self.clone().preferring(&second_id, second_language, first).preferring(&first_id, first_language, second))
    }
}
