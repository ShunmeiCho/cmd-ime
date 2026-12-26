//! What the settings and the input sources together come to.

use cmdime_core::model::{Binding, Config, SlotId};

use crate::keys;
use crate::settings;
use crate::sources::{self, Listing, Target};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub id: SlotId,
    pub name: String,
    /// The keys that select it, by the bindings that work.
    pub keys: Vec<&'static str>,
    /// What a switch to it asks for, or why there can be none.
    pub target: Result<Target, String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// What the core is given: the bindings this version takes. One whose slot has no target leads nowhere.
    pub bindings: Vec<Binding>,
    pub slots: Vec<Slot>,
    /// Everything that is off, one sentence each.
    pub problems: Vec<String>,
}

impl Slot {
    /// Such as "left Ctrl and right Ctrl", or "no key".
    pub fn key_text(&self) -> String {
        if self.keys.is_empty() { "no key".into() } else { self.keys.join(" and ") }
    }
}

pub fn plan(config: &Config, listing: &Listing) -> Plan {
    let checked = settings::check(config);
    let usable: Vec<&Binding> = checked.usable.iter().map(|index| &config.bindings[*index]).collect();
    let keys_of = |slot: &SlotId| {
        usable.iter().filter(|b| b.switches_to(slot)).filter_map(|b| keys::name_of(b.trigger.key_code)).collect()
    };
    let slots: Vec<Slot> = config
        .slots
        .iter()
        .map(|slot| Slot {
            id: slot.id.clone(),
            name: slot.name.clone(),
            keys: keys_of(&slot.id),
            target: sources::target(&sources::ids_of(config, &slot.id), listing),
        })
        .collect();
    let bindings = usable.into_iter().cloned().collect();
    let off = slots.iter().filter_map(|slot| {
        let why = slot.target.as_ref().err()?;
        Some(format!("slot {} ({}): {why}", slot.name, slot.key_text()))
    });
    let problems = checked.refused.into_iter().chain(off).collect();
    Plan { bindings, slots, problems }
}

/// What `winimectl list` prints: every enabled source with its layout, the slots that name it, or why no slot can.
pub fn listing_text(plan: &Plan, listing: &Listing) -> String {
    let sources = match listing {
        Ok(sources) => sources,
        Err(error) => return format!("the input sources could not be listed: {error}\n"),
    };
    let mut text = String::new();
    for source in sources.iter().filter(|source| source.is_enabled) {
        let layout = source.layout.map_or("no layout".into(), sources::layout_text);
        let slots: Vec<&str> =
            plan.slots.iter().filter(|slot| is_target(slot, source)).map(|slot| slot.id.0.as_str()).collect();
        let use_ = match sources::selectable(source, sources) {
            Err(why) => why,
            Ok(_) if slots.is_empty() => "no slot".into(),
            Ok(_) => format!("slot {}", slots.join(", ")),
        };
        text += &format!("{layout}  {}  {}  {use_}\n", source.name, source.id);
    }
    for problem in &plan.problems {
        text += &format!("off: {problem}\n");
    }
    text
}

fn is_target(slot: &Slot, source: &sources::Source) -> bool {
    slot.target.as_ref().is_ok_and(|target| Some(target.layout) == source.layout)
}
