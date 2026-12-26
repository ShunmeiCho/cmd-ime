//! What the command line and the slot board say about a slot's triggers.

use cmdime_core::model::*;
use cmdime_core::shortcut;

fn trigger(text: &str) -> KeyTrigger {
    shortcut::parse(text).unwrap()
}

fn switch(text: &str, slot: &str) -> Binding {
    Binding::new(trigger(text), Action::switch(slot.into()))
}

fn off(mut binding: Binding) -> Binding {
    binding.enabled = false;
    binding
}

fn toggle(text: &str, slots: &[&str]) -> Binding {
    let mut action = Action::toggle("english".into(), "chinese".into(), None);
    action.roles = Some(slots.iter().map(|&s| s.into()).collect());
    Binding::new(trigger(text), action)
}

fn with(bindings: Vec<Binding>) -> Config {
    Config { bindings, ..Config::default() }
}

#[test]
fn a_slot_lists_its_own_triggers_and_the_toggles() {
    let config = with(vec![
        switch("option+k", "english"),
        toggle("option+t", &["english", "chinese"]),
        switch("double-left-command", "english"),
        off(switch("option+e", "english")),
        Binding::new(trigger("option+z"), Action::send_key(trigger("escape"))),
        switch("option+j", "japanese"),
    ]);

    assert_eq!(config.trigger_texts(&"english".into()), ["option+k", "double-left-command", "toggle option+t"]);
    assert_eq!(config.trigger_texts(&"chinese".into()), ["toggle option+t"]);
    assert_eq!(config.trigger_texts(&"japanese".into()), ["option+j"]);
    assert_eq!(config.trigger_texts(&"gone".into()), [""; 0]);
}

/// 0.18.4 lists it too, and it is how the user finds which binding to mend.
#[test]
fn a_toggle_that_lost_a_slot_is_listed_though_it_reaches_none() {
    let config = with(vec![toggle("option+t", &["english"])]);

    assert_eq!(config.trigger_texts(&"english".into()), ["toggle option+t"]);
    assert_eq!(config.reaching_triggers(), []);
}

#[test]
fn a_bind_tells_which_slots_are_left_without_a_trigger() {
    let taken = trigger("option+j");
    let config = with(vec![
        switch("option+j", "japanese"),
        off(switch("option+j", "chinese")),
        off(switch("option+c", "chinese")),
        switch("option+j", "english"),
        switch("option+e", "english"),
        Binding::new(taken.clone(), Action::send_key(trigger("escape"))),
    ]);

    let left = |slot: &str| config.left_without_trigger(&taken, &slot.into()).into_iter().map(|s| s.0).collect::<Vec<_>>();
    assert_eq!(left("other"), ["chinese", "japanese"], "in the order of their ids, and English has another");
    assert_eq!(left("japanese"), ["chinese"], "the slot it goes to is not left without");
    assert_eq!(config.left_without_trigger(&trigger("option+q"), &"other".into()), []);
}

#[test]
fn unbinding_a_slot_takes_all_its_switch_triggers_and_nothing_else() {
    let kept = [
        toggle("option+t", &["english", "chinese"]),
        switch("option+j", "japanese"),
        Binding::new(trigger("option+z"), Action::send_key(trigger("escape"))),
    ];
    let mut bindings = kept.to_vec();
    bindings.insert(1, switch("option+e", "english"));
    bindings.push(off(switch("left-command", "english")));

    assert_eq!(with(bindings).unbinding_slot(&"english".into()).bindings, kept);
}

#[test]
fn a_side_counts_only_for_a_chords_own_modifier_that_has_two_keys() {
    let sides = || Sides::from([(Modifier::Command, Side::Left), (Modifier::Option, Side::Right), (Modifier::CapsLock, Side::Left)]);

    let kept = KeyTrigger::valid_sides(sides(), TriggerKind::KeyPress, &[Modifier::Command, Modifier::CapsLock]);
    assert_eq!(kept, Sides::from([(Modifier::Command, Side::Left)]));
    assert_eq!(KeyTrigger::valid_sides(sides(), TriggerKind::OneShotModifier, &[Modifier::Command]), Sides::new());
}
