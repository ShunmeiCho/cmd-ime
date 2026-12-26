//! The settings file: the first one, and the bindings in it that this version cannot carry out.

use cmdime_core::json::Json;
use cmdime_core::model::{Action, ActionType, Binding, Config, Gesture, KeyTrigger, Slot, TriggerKind};
use cmdime_core::shortcut;

use crate::keys::{self, LEFT_CTRL, RIGHT_CTRL};
use crate::sources::{self, PINYIN, US};

/// What a first run starts with: left Ctrl for the US keyboard, right Ctrl for Pinyin. The default of the core has
/// the keys and the input sources of a Mac.
pub fn first() -> Config {
    let mut config = Config { has_completed_setup: true, ..Config::empty() };
    for (id, name, tint, source, key) in
        [("english", "English", "#4D8CFF", US, LEFT_CTRL), ("chinese", "Chinese", "#33A854", PINYIN, RIGHT_CTRL)]
    {
        config.slots.push(Slot::new(id, name, tint));
        config.input_sources.insert(id.into(), sources::naming(source));
        let trigger = shortcut::one_shot_for(key).expect("the core knows both Ctrl keys");
        config.bindings.push(Binding::new(trigger, Action::switch(id.into())));
    }
    config
}

/// The bindings of a file, sorted into those that can be carried out and those that cannot, with the reason.
#[derive(Debug, Default)]
pub struct Checked {
    /// Places in the list of bindings the core read.
    pub usable: Vec<usize>,
    /// One sentence each, with the number of the binding as somebody counts them in the file.
    pub refused: Vec<String>,
}

pub fn check(config: &Config) -> Checked {
    let mut checked = Checked::default();
    let unread = &config.kept.bindings.0;
    let number_of = |index: usize| index + 1 + unread.iter().filter(|entry| entry.after <= index).count();
    let enabled: Vec<(usize, &Binding)> =
        config.bindings.iter().enumerate().filter(|(_, binding)| binding.enabled).collect();
    for (index, Binding { trigger, action, .. }) in &enabled {
        let number = number_of(*index);
        // Those the core finds as well when this key is tapped, once or twice.
        let same_key = enabled.iter().filter(|(other, it)| {
            other != index && it.trigger.key_code == trigger.key_code && refusal_of_key(&it.trigger).is_none()
        });
        let double = same_key.clone().find(|(_, other)| other.trigger.gesture == Gesture::DoubleTap);
        let earlier = same_key.clone().find(|(other, _)| other < index);
        let reason = refusal_of_key(trigger)
            .or_else(|| (trigger.gesture == Gesture::DoubleTap).then(|| format!("{ONLY}, and no double tap")))
            // A tap may be the first half of it. The core waits for the second one, and this version does not.
            .or_else(|| {
                double.map(|(double, _)| format!("binding {} wants a double tap of this key", number_of(*double)))
            })
            // The core carries out the first one and says nothing, whatever that one does.
            .or_else(|| earlier.map(|(earlier, _)| format!("binding {} already has this key", number_of(*earlier))))
            .or_else(|| refusal_of_action(action));
        match reason {
            Some(reason) => {
                checked.refused.push(format!("binding {number} ({}): {reason}", trigger_name(trigger)));
            }
            None => checked.usable.push(*index),
        }
    }
    for (place, entry) in unread.iter().enumerate() {
        let error = Binding::read(&entry.value).err().map(|error| error.to_string()).unwrap_or_default();
        let trigger = &entry.value["trigger"];
        // As far as the key can be made out.
        let name = trigger["keyCode"].as_i64().and_then(keys::name_of).or(trigger["keyName"].as_str());
        let key = name.unwrap_or("no key that is known");
        checked.refused.push(format!("binding {} ({key}): it does not read: {error}", entry.after + place + 1));
    }
    checked
}

const ONLY: &str = "this version takes a single tap of the left or the right Ctrl key";

/// Why this version does not take a key that the core would, or why the core does not find it.
fn refusal_of_key(trigger: &KeyTrigger) -> Option<String> {
    if trigger.kind != TriggerKind::OneShotModifier || !trigger.modifiers.is_empty() {
        return Some(format!("{ONLY}, and no keys pressed together"));
    }
    if ![LEFT_CTRL, RIGHT_CTRL].contains(&trigger.key_code) {
        let why = match keys::name_of(trigger.key_code) {
            Some("left Shift" | "right Shift") => ", and Pinyin uses Shift for its Chinese and English modes",
            Some("left Win" | "right Win") => ", and the Win key opens the start menu",
            Some("left Alt" | "right Alt") => ", and the Alt key opens the menu bar",
            _ => "",
        };
        return Some(format!("{ONLY}{why}"));
    }
    // The core goes by the code and the name and carries out nothing when they differ.
    let named = shortcut::one_shot_for(trigger.key_code).map(|known| known.key_name).unwrap_or_default();
    (named != trigger.key_name)
        .then(|| format!("keyCode {} is {named}, but keyName says {}", trigger.key_code, trigger.key_name))
}

fn refusal_of_action(action: &Action) -> Option<String> {
    if action.kind != ActionType::SwitchInputSource {
        return Some("this version only switches to a slot".into());
    }
    // A slot that is named here and defined nowhere exists all the same: the core adds it, without a source.
    action.role.is_none().then(|| "it names no slot".into())
}

fn trigger_name(trigger: &KeyTrigger) -> String {
    match keys::name_of(trigger.key_code) {
        Some(name) if trigger.kind == TriggerKind::OneShotModifier => match trigger.gesture {
            Gesture::Tap => name.into(),
            Gesture::DoubleTap => format!("double {name}"),
        },
        _ => trigger.display_name(),
    }
}
