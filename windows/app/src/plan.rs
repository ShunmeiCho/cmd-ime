//! What the settings and the input sources together come to.

use cmdime_core::model::{Binding, Config, SlotId};

use crate::keys;
use crate::settings;
use crate::sources::{self, Listing, Target};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub id: SlotId,
    pub name: String,
    /// The key that selects it, when a binding that works says so.
    pub key: Option<&'static str>,
    /// What a switch to it asks for, or why there can be none.
    pub target: Result<Target, String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// What the core is given: only bindings that can be carried out.
    pub bindings: Vec<Binding>,
    pub slots: Vec<Slot>,
    /// Everything that is off, one sentence each.
    pub problems: Vec<String>,
}

pub fn plan(config: &Config, listing: &Listing) -> Plan {
    let checked = settings::check(config);
    let usable: Vec<&Binding> = checked.usable.iter().map(|index| &config.bindings[*index]).collect();
    let key_of =
        |slot: &SlotId| usable.iter().find(|b| b.switches_to(slot)).and_then(|b| keys::name_of(b.trigger.key_code));
    let slots: Vec<Slot> = config
        .slots
        .iter()
        .map(|slot| Slot {
            id: slot.id.clone(),
            name: slot.name.clone(),
            key: key_of(&slot.id),
            target: sources::target(&sources::ids_of(config, &slot.id), listing),
        })
        .collect();
    let works = |binding: &&&Binding| slots.iter().any(|slot| slot.target.is_ok() && binding.switches_to(&slot.id));
    let bindings = usable.iter().filter(works).map(|binding| (*binding).clone()).collect();
    let off =
        slots.iter().filter_map(|slot| slot.target.as_ref().err().map(|why| format!("slot {}: {why}", slot.name)));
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
