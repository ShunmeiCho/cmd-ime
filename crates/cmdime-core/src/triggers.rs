//! Which binding answers to which trigger: conflicts, a slot's trigger per category, Peek and Toggle.

use crate::json::{Fields, Json, ReadResult, Writer};
use crate::json_choice;
use crate::model::*;
use crate::slots::SlotError;
use serde_json::Value;
use std::collections::BTreeSet;

/// A key chord macOS keeps for itself: one key plus an exact set of modifiers, either side of each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemChord {
    pub key_code: i64,
    pub modifiers: Vec<Modifier>,
}

impl SystemChord {
    fn takes(&self, trigger: &KeyTrigger) -> bool {
        trigger.kind == TriggerKind::KeyPress
            && trigger.key_code == self.key_code
            && Modifier::ALL.iter().all(|m| self.modifiers.contains(m) == trigger.modifiers.contains(m))
    }
}

impl Json for SystemChord {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(SystemChord { key_code: f.need("keyCode")?, modifiers: f.need("modifiers")? })
    }
    fn write(&self) -> Value {
        Writer::default().put("keyCode", &self.key_code).put("modifiers", &self.modifiers).done()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TriggerError {
    ReservedBySystem(KeyTrigger),
    Conflict(Binding),
    Mismatched(Category),
    SameSlot,
    UnknownSlot(SlotId),
}

impl From<SlotError> for TriggerError {
    fn from(error: SlotError) -> Self {
        match error {
            SlotError::UnknownSlot(slot) => TriggerError::UnknownSlot(slot),
            _ => TriggerError::SameSlot,
        }
    }
}

json_choice! {
    /// The three kinds of trigger a slot's card offers.
    pub enum Category {
        Single = "single",
        Double = "double",
        Shortcut = "shortcut",
    }
}

impl Category {
    pub fn fits(self, trigger: &KeyTrigger) -> bool {
        match self {
            Category::Single => trigger.kind == TriggerKind::OneShotModifier && trigger.gesture == Gesture::Tap,
            Category::Double => trigger.kind == TriggerKind::OneShotModifier && trigger.gesture == Gesture::DoubleTap,
            Category::Shortcut => {
                trigger.kind == TriggerKind::KeyPress
                    && trigger.gesture == Gesture::Tap
                    && trigger.modifiers.iter().any(|m| !m.is_latching())
            }
        }
    }
}

/// Whether two triggers cannot both be used: a single and a double tap of one modifier key are
/// different triggers, anything else on that key is not.
pub fn collide(existing: &KeyTrigger, candidate: &KeyTrigger) -> bool {
    if existing.key_code != candidate.key_code {
        return false;
    }
    match (existing.kind, candidate.kind) {
        (TriggerKind::OneShotModifier, TriggerKind::OneShotModifier) => existing.gesture == candidate.gesture,
        (TriggerKind::KeyPress, TriggerKind::KeyPress) => same_chord(existing, candidate),
        _ => true,
    }
}

/// Chords that differ only in a required side are different triggers: the sided one wins.
fn same_chord(a: &KeyTrigger, b: &KeyTrigger) -> bool {
    a.gesture == b.gesture && a.same_modifiers(b) && a.sides == b.sides
}

pub fn is_reserved(trigger: &KeyTrigger, chords: &[SystemChord]) -> bool {
    chords.iter().any(|c| c.takes(trigger))
}

/// Which slot a Toggle goes to: from one of the two, the other; from anywhere else, the one of the
/// two switched to last, the first when neither has been yet. Recent slots are most recent first.
pub fn toggle_target(first: &SlotId, second: &SlotId, current: Option<&SlotId>, recent: &[SlotId]) -> SlotId {
    if current == Some(first) {
        return second.clone();
    }
    if current == Some(second) {
        return first.clone();
    }
    recent.iter().find(|s| *s == first || *s == second).unwrap_or(first).clone()
}

impl Config {
    /// Whether a trigger pressed under these settings proves nothing about the next ones: it may be
    /// gone, or lead to another slot or source.
    pub fn starts_epoch(&self, next: &Config) -> bool {
        let slots = |config: &Config| -> BTreeSet<SlotId> { config.slots.iter().map(|s| s.id.clone()).collect() };
        slots(self) != slots(next) || self.bindings != next.bindings || self.input_sources != next.input_sources
    }

    /// The other slot whose trigger is on the same modifier key.
    pub fn one_shot_conflict(&self, trigger: &KeyTrigger, except: &SlotId) -> Option<SlotId> {
        if trigger.kind != TriggerKind::OneShotModifier {
            return None;
        }
        self.bindings
            .iter()
            .find(|b| {
                b.enabled
                    && b.action.kind == ActionType::SwitchInputSource
                    && b.action.role.as_ref() != Some(except)
                    && b.trigger.kind == TriggerKind::OneShotModifier
                    && (b.trigger.key_code == trigger.key_code || b.trigger.key_name == trigger.key_name)
            })
            .and_then(|b| b.action.role.clone())
    }

    /// Any enabled binding that already answers to this trigger, other than the slot's own.
    pub fn conflicting_binding(&self, trigger: &KeyTrigger, except: &SlotId) -> Option<&Binding> {
        self.bindings.iter().find(|b| {
            b.enabled
                && !b.switches_to(except)
                && b.trigger.key_code == trigger.key_code
                && (trigger.kind == TriggerKind::OneShotModifier
                    || b.trigger.kind == TriggerKind::OneShotModifier
                    || same_chord(&b.trigger, trigger))
        })
    }

    pub fn binding_in(&self, slot: &SlotId, category: Category) -> Option<&Binding> {
        self.bindings.iter().find(|b| b.enabled && b.switches_to(slot) && category.fits(&b.trigger))
    }

    /// Replaces the slot's trigger in one category, or clears it. Other categories, other slots and
    /// remaps stay.
    pub fn replacing_trigger(&self, slot: &SlotId, category: Category, trigger: Option<&KeyTrigger>) -> Result<Config, TriggerError> {
        if self.slot(slot).is_none() {
            return Err(TriggerError::UnknownSlot(slot.clone()));
        }
        if trigger.is_some_and(|t| !category.fits(t)) {
            return Err(TriggerError::Mismatched(category));
        }
        let is_replaced = |b: &Binding| b.switches_to(slot) && category.fits(&b.trigger);
        let first = self.bindings.iter().position(is_replaced);
        let mut result = self.clone();
        result.bindings.retain(|b| !is_replaced(b));
        let Some(trigger) = trigger else { return Ok(result) };
        // A single and a double tap may share a key; nothing else may.
        let is_taken = |b: &&Binding| {
            if !b.enabled {
                return false;
            }
            let both_taps = trigger.kind == TriggerKind::OneShotModifier && b.trigger.kind == TriggerKind::OneShotModifier;
            if both_taps && trigger.gesture != b.trigger.gesture {
                return false;
            }
            let shares_name = both_taps
                && b.action.kind == ActionType::SwitchInputSource
                && !b.switches_to(slot)
                && b.trigger.key_name == trigger.key_name;
            let shares_key = b.trigger.key_code == trigger.key_code
                && (trigger.kind == TriggerKind::OneShotModifier
                    || b.trigger.kind == TriggerKind::OneShotModifier
                    || same_chord(&b.trigger, trigger));
            shares_key || shares_name
        };
        if let Some(occupant) = result.bindings.iter().find(is_taken) {
            return Err(TriggerError::Conflict(occupant.clone()));
        }
        let at = first.unwrap_or(result.bindings.len());
        result.bindings.insert(at, Binding::new(trigger.clone(), Action::switch(slot.clone())));
        Ok(result)
    }

    /// The command line's bind for a slot: takes the trigger from whatever had it, and the slot's
    /// other switch triggers go.
    pub fn binding_slot(mut self, trigger: KeyTrigger, slot: SlotId) -> Self {
        self.bindings.retain(|b| b.trigger != trigger && !b.switches_to(&slot));
        self.bindings.push(Binding::new(trigger, Action::switch(slot)));
        self
    }

    /// The slots that have no trigger left once `trigger` is bound to `slot`, which the command line tells of.
    pub fn left_without_trigger(&self, trigger: &KeyTrigger, slot: &SlotId) -> Vec<SlotId> {
        let next = self.clone().binding_slot(trigger.clone(), slot.clone());
        let is_left = |s: &SlotId| !next.bindings.iter().any(|b| b.enabled && b.switches_to(s));
        let lost = self.bindings.iter().filter(|b| b.trigger == *trigger && b.action.kind == ActionType::SwitchInputSource);
        let slots: BTreeSet<SlotId> = lost.filter_map(|b| b.action.role.clone()).filter(|s| s != slot && is_left(s)).collect();
        slots.into_iter().collect()
    }

    /// The slot's switch triggers all go, those that are off included.
    pub fn unbinding_slot(mut self, slot: &SlotId) -> Self {
        self.bindings.retain(|b| !b.switches_to(slot));
        self
    }

    /// The command line's remap: one key stands for another.
    pub fn remapping(mut self, trigger: KeyTrigger, output: KeyTrigger) -> Self {
        let binding = Binding::new(trigger, Action::send_key(output));
        match self.bindings.iter().position(|b| b.trigger == binding.trigger) {
            Some(index) => self.bindings[index] = binding,
            None => self.bindings.push(binding),
        }
        self
    }

    pub fn peek(&self) -> Option<&Binding> {
        self.bindings.iter().find(|b| b.enabled && b.action.kind == ActionType::ShowIndicator)
    }

    pub fn replacing_peek(&self, trigger: Option<&KeyTrigger>, reserved: &[SystemChord]) -> Result<Config, TriggerError> {
        let mut result = self.clone();
        result.bindings.retain(|b| b.action.kind != ActionType::ShowIndicator);
        let Some(trigger) = trigger else { return Ok(result) };
        result.refuse_taken(trigger, reserved)?;
        result.bindings.push(Binding::new(trigger.clone(), Action::new(ActionType::ShowIndicator)));
        Ok(result)
    }

    fn refuse_taken(&self, trigger: &KeyTrigger, reserved: &[SystemChord]) -> Result<(), TriggerError> {
        if is_reserved(trigger, reserved) {
            return Err(TriggerError::ReservedBySystem(trigger.clone()));
        }
        match self.bindings.iter().find(|b| b.enabled && collide(&b.trigger, trigger)) {
            Some(occupant) => Err(TriggerError::Conflict(occupant.clone())),
            None => Ok(()),
        }
    }

    /// The command line's bind for Peek. Returns the bindings it displaced.
    pub fn binding_peek(mut self, trigger: KeyTrigger) -> (Self, Vec<Binding>) {
        let displaced =
            self.bindings.iter().filter(|b| b.trigger == trigger && b.action.kind != ActionType::ShowIndicator).cloned().collect();
        self.bindings.retain(|b| b.trigger != trigger && b.action.kind != ActionType::ShowIndicator);
        self.bindings.push(Binding::new(trigger, Action::new(ActionType::ShowIndicator)));
        (self, displaced)
    }

    pub fn toggle(&self) -> Option<&Binding> {
        self.bindings.iter().find(|b| b.enabled && b.action.kind == ActionType::ToggleSlots)
    }

    /// The two slots the Toggle switches between, when it names two slots that exist.
    pub fn toggle_slots(&self) -> Option<(SlotId, SlotId)> {
        match self.toggle()?.action.roles.as_deref()? {
            [first, second] if first != second && self.slot(first).is_some() && self.slot(second).is_some() => {
                Some((first.clone(), second.clone()))
            }
            _ => None,
        }
    }

    /// The binding a Toggle on this trigger takes over: a trigger of one of its own two slots, which
    /// the Toggle reaches anyway.
    pub fn toggle_takeover(&self, trigger: &KeyTrigger, first: &SlotId, second: &SlotId) -> Option<&Binding> {
        self.bindings.iter().find(|b| b.enabled && (b.switches_to(first) || b.switches_to(second)) && collide(&b.trigger, trigger))
    }

    /// Replaces the Toggle, or removes it. A trigger of one of its two slots is taken from that slot;
    /// one anything else answers to is refused. A trigger the old Toggle took goes back to its slot
    /// once the Toggle no longer uses it.
    pub fn replacing_toggle(
        &self,
        trigger: Option<&KeyTrigger>,
        first: &SlotId,
        second: &SlotId,
        reserved: &[SystemChord],
    ) -> Result<Config, TriggerError> {
        let mut result = self.clone();
        let previous = self.toggle();
        result.bindings.retain(|b| b.action.kind != ActionType::ToggleSlots);
        let Some(trigger) = trigger else { return Ok(result.giving_back(previous)) };
        self.validate_toggle(first, second)?;
        if is_reserved(trigger, reserved) {
            return Err(TriggerError::ReservedBySystem(trigger.clone()));
        }
        // The same key as before keeps the slot it came from; a key taken now records its slot.
        let keeps_key = previous.is_some_and(|p| p.trigger == *trigger);
        let mut taken_from = previous.filter(|_| keeps_key).and_then(|p| p.action.taken_from.clone());
        while let Some(taken) = result.toggle_takeover(trigger, first, second).cloned() {
            taken_from = taken_from.or_else(|| taken.action.role.clone());
            result.bindings.retain(|b| *b != taken);
        }
        result.refuse_taken(trigger, &[])?;
        if !keeps_key {
            result = result.giving_back(previous);
        }
        result.bindings.push(Binding::new(trigger.clone(), Action::toggle(first.clone(), second.clone(), taken_from)));
        Ok(result)
    }

    /// The slot and trigger a Toggle would hand back if it let go of its key now.
    pub fn toggle_give_back(&self, toggle: Option<&Binding>) -> Option<(SlotId, KeyTrigger)> {
        let toggle = toggle?;
        let slot = toggle.action.taken_from.as_ref().filter(|s| self.slot(s).is_some())?;
        let is_taken = self.bindings.iter().any(|b| b.enabled && b != toggle && collide(&b.trigger, &toggle.trigger));
        (!is_taken).then(|| (slot.clone(), toggle.trigger.clone()))
    }

    pub(crate) fn giving_back(mut self, toggle: Option<&Binding>) -> Self {
        if let Some((slot, trigger)) = self.toggle_give_back(toggle) {
            self.bindings.push(Binding::new(trigger, Action::switch(slot)));
        }
        self
    }

    /// The command line's bind for a Toggle: takes the trigger from any slot, which gets it back
    /// later. Returns the bindings it displaced.
    pub fn binding_toggle(&self, trigger: KeyTrigger, first: SlotId, second: SlotId) -> Result<(Config, Vec<Binding>), TriggerError> {
        self.validate_toggle(&first, &second)?;
        let previous = self.toggle();
        let keeps_key = previous.is_some_and(|p| p.trigger == trigger);
        let displaced: Vec<Binding> =
            self.bindings.iter().filter(|b| b.trigger == trigger && b.action.kind != ActionType::ToggleSlots).cloned().collect();
        // Only an enabled key is remembered: giving a disabled one back would turn it on.
        let taken_from = match displaced.iter().find(|b| b.enabled && b.action.kind == ActionType::SwitchInputSource) {
            Some(taken) if taken.action.role.is_some() => taken.action.role.clone(),
            _ => previous.filter(|_| keeps_key).and_then(|p| p.action.taken_from.clone()),
        };
        let mut result = self.clone();
        result.bindings.retain(|b| b.trigger != trigger && b.action.kind != ActionType::ToggleSlots);
        if !keeps_key {
            result = result.giving_back(previous);
        }
        result.bindings.push(Binding::new(trigger, Action::toggle(first, second, taken_from)));
        Ok((result, displaced))
    }

    fn validate_toggle(&self, first: &SlotId, second: &SlotId) -> Result<(), TriggerError> {
        if first == second {
            return Err(TriggerError::SameSlot);
        }
        match [first, second].into_iter().find(|s| self.slot(s).is_none()) {
            Some(unknown) => Err(TriggerError::UnknownSlot(unknown.clone())),
            None => Ok(()),
        }
    }

    /// Every enabled switch trigger of an existing slot, in slot order.
    pub fn slot_triggers(&self) -> Vec<(SlotId, KeyTrigger)> {
        let of = |slot: &Slot| -> Vec<(SlotId, KeyTrigger)> {
            self.bindings.iter().filter(|b| b.enabled && b.switches_to(&slot.id)).map(|b| (slot.id.clone(), b.trigger.clone())).collect()
        };
        self.slots.iter().flat_map(of).collect()
    }

    /// What `keyboardctl slots` lists as a slot's triggers. A Toggle counts by the slots its binding names,
    /// so that one whose other slot is gone, which switches nothing, still shows where it is.
    pub fn trigger_texts(&self, slot: &SlotId) -> Vec<String> {
        let own = self.bindings.iter().filter(|b| b.enabled && b.switches_to(slot)).map(|b| b.trigger.display_name());
        let toggle = self.toggle().filter(|b| b.action.roles.as_ref().is_some_and(|roles| roles.contains(slot)));
        own.chain(toggle.map(|b| format!("toggle {}", b.trigger.display_name()))).collect()
    }

    pub fn chord_triggers(&self) -> Vec<(SlotId, KeyTrigger)> {
        self.slot_triggers().into_iter().filter(|(_, t)| t.kind == TriggerKind::KeyPress).collect()
    }

    /// The slot whose tap or double tap uses this modifier key.
    pub fn slot_on_key(&self, key_name: &str) -> Option<SlotId> {
        self.slot_triggers().into_iter().find(|(_, t)| t.kind == TriggerKind::OneShotModifier && t.key_name == key_name).map(|(s, _)| s)
    }

    /// The slots' own triggers plus the Toggle's for each of its two slots, in slot order.
    pub fn reaching_triggers(&self) -> Vec<(SlotId, KeyTrigger)> {
        let own = self.slot_triggers();
        let toggle = self.toggle().zip(self.toggle_slots());
        let mut result = Vec::new();
        for slot in &self.slots {
            result.extend(own.iter().filter(|(s, _)| *s == slot.id).cloned());
            if let Some((binding, (first, second))) = &toggle
                && (slot.id == *first || slot.id == *second)
            {
                result.push((slot.id.clone(), binding.trigger.clone()));
            }
        }
        result
    }
}
