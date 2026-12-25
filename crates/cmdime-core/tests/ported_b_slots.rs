//! Slots and matching, ported from the Swift tests of the same names: one module per Swift suite, one
//! test per Swift test.

use cmdime_core::json::{self, Json};
use cmdime_core::matcher::{self, Explanation, MatchTier};
use cmdime_core::model::*;
use cmdime_core::shortcut;
use cmdime_core::slots::{SlotError, SourceSelection, SourceStatus, SourceUsage};
use cmdime_core::store;
use serde_json::Value;
use std::collections::BTreeMap;

const LEGACY: [&str; 3] = ["english", "chinese", "japanese"];

fn id(slot: &str) -> SlotId {
    slot.into()
}

fn trigger(text: &str) -> KeyTrigger {
    shortcut::parse(text).unwrap()
}

fn switch(text: &str, slot: &str) -> Binding {
    Binding::new(trigger(text), Action::switch(id(slot)))
}

fn remap(text: &str, output: &str) -> Binding {
    Binding::new(trigger(text), Action::send_key(trigger(output)))
}

fn disabled(binding: Binding) -> Binding {
    Binding { enabled: false, ..binding }
}

fn input_source(id: &str, name: &str, languages: &[&str]) -> InputSource {
    InputSource { id: id.into(), name: name.into(), languages: strings(languages), is_selectable: true }
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|t| (*t).to_owned()).collect()
}

fn prefers(ids: &[&str]) -> SourcePreference {
    SourcePreference { preferred_ids: strings(ids), ..Default::default() }
}

fn falls_back_to(language: &str) -> SourcePreference {
    SourcePreference { fallback_language: Some(language.into()), ..Default::default() }
}

fn starts_with(prefixes: &[&str]) -> SourcePreference {
    SourcePreference { language_prefixes: strings(prefixes), ..Default::default() }
}

fn contains(names: &[&str]) -> SourcePreference {
    SourcePreference { name_contains: strings(names), ..Default::default() }
}

fn preference(config: &Config, slot: &str) -> SourcePreference {
    config.preference(&id(slot))
}

fn set_preference(config: &mut Config, slot: &str, preference: SourcePreference) {
    config.input_sources.insert(slot.into(), preference);
}

fn preference_mut<'a>(config: &'a mut Config, slot: &str) -> &'a mut SourcePreference {
    config.input_sources.get_mut(slot).unwrap()
}

fn slot_ids(config: &Config) -> Vec<&str> {
    config.slots.iter().map(|s| s.id.0.as_str()).collect()
}

fn slot_names(config: &Config) -> Vec<&str> {
    config.slots.iter().map(|s| s.name.as_str()).collect()
}

fn tints(config: &Config) -> Vec<&str> {
    config.slots.iter().map(|s| s.tint.as_str()).collect()
}

fn key_names(config: &Config) -> Vec<&str> {
    config.bindings.iter().map(|b| b.trigger.key_name.as_str()).collect()
}

fn source_ids<'a>(sources: impl IntoIterator<Item = &'a InputSource>) -> Vec<&'a str> {
    sources.into_iter().map(|s| s.id.as_str()).collect()
}

fn best_id<'a>(slot: &str, sources: &'a [InputSource], config: &Config) -> Option<&'a str> {
    matcher::best(&id(slot), sources, config).map(|s| s.id.as_str())
}

fn saved_and_reloaded(config: &Config) -> Config {
    let (read, unread_bindings) = store::read(json::pretty(&config.write()).as_bytes()).unwrap();
    assert_eq!(unread_bindings, 0, "every binding written reads back");
    read
}

mod switch_slots_tests {
    use super::*;

    fn source_in(id: &str, language: &str) -> InputSource {
        input_source(id, &format!("Source {id}"), &[language])
    }

    fn korean() -> InputSource {
        source_in("ko.one", "ko")
    }

    fn unselectable(source: InputSource) -> InputSource {
        InputSource { is_selectable: false, ..source }
    }

    fn tint<'a>(config: &'a Config, slot: &str) -> Option<&'a str> {
        config.slot(&id(slot)).map(|s| s.tint.as_str())
    }

    /// Whether any binding still switches to the slot.
    fn is_switched_to(config: &Config, slot: &str) -> bool {
        config.bindings.iter().any(|b| b.action.kind == ActionType::SwitchInputSource && b.action.role == Some(id(slot)))
    }

    fn bindings_without(config: &Config, slot: &str) -> Vec<Binding> {
        config.bindings.iter().filter(|b| b.action.role != Some(id(slot))).cloned().collect()
    }

    #[test]
    fn test_setting_slot_tint_normalizes_accepted_hex_forms() {
        for input in ["#A1B2CF", "#a1b2cf", "#a1B2cF", "A1B2CF", "a1b2cf", " \t#a1B2cF\n", "\n a1b2cf \t"] {
            let updated = Config::default().tinting_slot(&id("chinese"), input).unwrap();
            assert_eq!(tint(&updated, "chinese"), Some("#A1B2CF"), "input={input:?}");
        }
        for (input, expected) in [("000000", "#000000"), ("ffffff", "#FFFFFF")] {
            let updated = Config::default().tinting_slot(&id("english"), input).unwrap();
            assert_eq!(tint(&updated, "english"), Some(expected), "input={input:?}");
        }
    }

    #[test]
    fn test_setting_slot_tint_rejects_invalid_forms_and_preserves_original_input() {
        let original = Config::default();
        let invalid = [
            "#ABC",
            "abc",
            "#11223344",
            "11223344",
            "#GG0000",
            "12x456",
            "",
            " \t\n",
            "#12345",
            "#1234567",
            "##123456",
            "0x123456",
            "#12 456",
            "#１２３４５６",
            "#aßcde",
        ];
        for input in invalid {
            assert_eq!(original.tinting_slot(&id("english"), input), Err(SlotError::InvalidTint(input.into())), "input={input:?}");
        }
        assert_eq!(original, Config::default());
    }

    #[test]
    fn test_setting_slot_tint_rejects_unknown_slot_before_validating_color() {
        for input in ["#123456", ""] {
            assert_eq!(
                Config::default().tinting_slot(&id("missing"), input),
                Err(SlotError::UnknownSlot(id("missing"))),
                "input={input:?}"
            );
        }
    }

    #[test]
    fn test_setting_slot_tint_changes_only_target_tint_and_leaves_original_untouched() {
        let (config, slot) = Config::default().adding_slot(&korean(), None, None).unwrap();
        let mut original = config.moving_slot_by(&slot.id, -2);
        original.indicator_custom_slot_colours.insert(slot.id.0.clone(), "#ABCDEF".into());
        original.indicator_custom_colour = "#654321".into();
        original.bindings.push(remap("command+k", "a"));
        let snapshot = original.clone();
        let mut expected = snapshot.clone();
        expected.slots.iter_mut().find(|s| s.id == slot.id).unwrap().tint = "#12AB34".into();

        let updated = original.tinting_slot(&slot.id, " 12ab34 ").unwrap();
        assert_eq!(updated, expected);
        assert_eq!(original, snapshot);
    }

    #[test]
    fn test_setting_same_slot_tint_returns_equal_config() {
        let original = Config::default();
        assert_eq!(original.tinting_slot(&id("english"), "#4D8CFF").unwrap(), original);
        assert_eq!(original.tinting_slot(&id("english"), " 4d8cff\n").unwrap(), original);
    }

    #[test]
    fn test_slot_tint_survives_config_encoding_round_trip() {
        let updated = Config::default().tinting_slot(&id("japanese"), " #1a2b3c ").unwrap();
        let decoded = saved_and_reloaded(&updated);
        assert_eq!(tint(&decoded, "japanese"), Some("#1A2B3C"));
        assert_eq!(decoded, updated);
    }

    #[test]
    fn test_moving_every_source_to_every_final_index_matches_remove_then_insert() {
        for count in 1..=6 {
            let slots = (0..count).map(|n| Slot::new(format!("slot-{n}").as_str(), format!("Slot {n}"), "#123456")).collect();
            let config = Config { slots, ..Config::default() };
            let snapshot = config.clone();
            for source in 0..count {
                for destination in 0..count {
                    let mut expected = snapshot.clone();
                    let moved = expected.slots.remove(source);
                    expected.slots.insert(destination, moved);
                    assert_eq!(
                        config.moving_slot_to(source as i64, destination as i64),
                        expected,
                        "count={count}, source={source}, destination={destination}"
                    );
                }
            }
            assert_eq!(config, snapshot, "count={count}");
        }
    }

    #[test]
    fn test_moving_slot_by_offset_clamps_and_preserves_metadata() {
        let config = Config::default();
        for (offset, destination) in [(i64::MIN, 0), (-10, 0), (-1, 0), (0, 1), (1, 2), (10, 2), (i64::MAX, 2)] {
            assert_eq!(config.moving_slot_by(&id("chinese"), offset), config.moving_slot_to(1, destination), "offset={offset}");
        }
        assert_eq!(config.moving_slot_by(&id("english"), -1), config);
        assert_eq!(config.moving_slot_by(&id("japanese"), 1), config);
        assert_eq!(config.moving_slot_by(&id("missing"), i64::MAX), config);
        let single = Config { slots: vec![config.slots[0].clone()], ..config.clone() };
        assert_eq!(single.moving_slot_by(&id("english"), i64::MAX), single);
        assert_eq!(single.moving_slot_by(&id("english"), i64::MIN), single);
        let empty = Config { slots: Vec::new(), ..config };
        assert_eq!(empty.moving_slot_by(&id("english"), 1), empty);
    }

    #[test]
    fn test_renaming_rejects_case_insensitive_duplicate_names_after_trimming() {
        let mut config = Config::default();
        config.slots[1].name = "  Work Desk \n".into();
        let snapshot = config.clone();
        for name in ["Work Desk", "work desk", "WORK DESK", "\n  wOrK dEsK  "] {
            assert_eq!(config.renaming_slot(&id("english"), name), Err(SlotError::DuplicateName), "name={name:?}");
        }
        assert_eq!(config, snapshot);
    }

    #[test]
    fn test_renaming_allows_own_name_and_case_change_without_changing_other_data() {
        let config = Config::default();
        assert_eq!(config.renaming_slot(&id("english"), " \nEnglish ").unwrap(), config);
        let mut expected = config.clone();
        expected.slots[0].name = "ENGLISH".into();
        assert_eq!(config.renaming_slot(&id("english"), " ENGLISH\n").unwrap(), expected);
        assert_eq!(config.renaming_slot(&id("english"), " \n"), Err(SlotError::InvalidName));
        assert_eq!(config.renaming_slot(&id("missing"), "English"), Err(SlotError::UnknownSlot(id("missing"))));
    }

    #[test]
    fn test_removal_receipt_round_trips_slot_order_binding_offsets_preferences_and_colors() {
        let mut config = Config::default();
        config.slots[1].name = "Work".into();
        config.slots[1].tint = "#123456".into();
        config.shows_indicator = false;
        config.indicator_custom_colour = "#ABCDEF".into();
        config.indicator_custom_slot_colours = BTreeMap::from([("chinese".into(), "#654321".into()), ("english".into(), "#FEDCBA".into())]);
        config.bindings.insert(2, remap("command+k", "a"));
        config.bindings.insert(4, disabled(switch("option+l", "chinese")));
        config.bindings.push(switch("control+j", "chinese"));
        let stored = SourcePreference {
            preferred_ids: strings(&["missing.first", "history"]),
            language_prefixes: strings(&["zh"]),
            name_contains: strings(&["Chinese"]),
            fallback_language: Some("zh".into()),
            ..Default::default()
        };
        set_preference(&mut config, "chinese", stored.clone());
        let snapshot = config.clone();

        let (without, removed) = config.removing_slot(&id("chinese")).unwrap();
        assert_eq!(removed.slot, config.slots[1]);
        assert_eq!(removed.index, 1);
        assert_eq!(removed.bindings.iter().map(|b| b.offset).collect::<Vec<_>>(), [1, 4, 5]);
        let bindings: Vec<&Binding> = removed.bindings.iter().map(|b| &b.binding).collect();
        assert_eq!(bindings, [&config.bindings[1], &config.bindings[4], &config.bindings[5]]);
        assert_eq!(removed.preference, Some(stored));
        assert_eq!(removed.custom_colour.as_deref(), Some("#654321"));
        let (restored, skipped) = without.restoring_slot(&removed).unwrap();
        assert_eq!(restored, snapshot);
        assert_eq!(skipped, []);
        assert_eq!(config, snapshot);
    }

    #[test]
    fn test_undo_restores_a_left_chord_beside_the_right_chord_of_another_slot() {
        let config =
            Config::default().binding_slot(trigger("left-option+j"), id("chinese")).binding_slot(trigger("right-option+j"), id("japanese"));

        let (without, removed) = config.removing_slot(&id("chinese")).unwrap();
        let (restored, skipped) = without.restoring_slot(&removed).unwrap();

        assert_eq!(skipped, []);
        assert_eq!(restored, config);
        assert_ne!(config.conflicting_binding(&trigger("left-option+j"), &id("japanese")), None);
    }

    #[test]
    fn test_removal_receipt_preserves_absent_preference_color_and_bindings() {
        let mut config = Config::default();
        config.input_sources.remove("japanese");
        config.bindings.retain(|b| b.action.role != Some(id("japanese")));
        config.indicator_custom_colour = "#123456".into();
        let (without, removed) = config.removing_slot(&id("japanese")).unwrap();
        assert_eq!(removed.preference, None);
        assert_eq!(removed.custom_colour, None);
        assert_eq!(removed.bindings, []);
        let (restored, _) = without.restoring_slot(&removed).unwrap();
        assert_eq!(restored, config);
        assert_eq!(restored.input_sources.get("japanese"), None);
        assert_eq!(restored.indicator_custom_slot_colours.get("japanese"), None);
    }

    #[test]
    fn test_removal_receipt_rejects_unknown_and_last_slot() {
        assert_eq!(Config::default().removing_slot(&id("missing")).unwrap_err(), SlotError::UnknownSlot(id("missing")));
        let (two, _) = Config::default().removing_slot(&id("japanese")).unwrap();
        let (only_english, _) = two.removing_slot(&id("chinese")).unwrap();
        assert_eq!(only_english.removing_slot(&id("english")).unwrap_err(), SlotError::LastSlot);
    }

    #[test]
    fn test_restoring_rejects_reused_slot_id_without_changing_config() {
        let original = Config::default();
        let (_, removed) = original.removing_slot(&id("chinese")).unwrap();
        assert_eq!(original.restoring_slot(&removed).unwrap_err(), SlotError::SlotAlreadyExists(id("chinese")));
        assert_eq!(original, Config::default());
    }

    #[test]
    fn test_restoring_rejects_preferred_source_owned_by_another_slot() {
        let (without, removed) = Config::default().removing_slot(&id("chinese")).unwrap();
        let preferred = removed.preference.as_ref().unwrap().preferred_ids[0].clone();
        let changed = without.pinning(&preferred, &id("english"));
        let snapshot = changed.clone();
        assert_eq!(changed.restoring_slot(&removed).unwrap_err(), SlotError::SourceAlreadyUsed);
        assert_eq!(changed, snapshot);
    }

    #[test]
    fn test_restoring_allows_preferred_source_in_another_slots_legacy_history() {
        let original = Config::default();
        let (mut changed, removed) = original.removing_slot(&id("chinese")).unwrap();
        let preferred = removed.preference.as_ref().unwrap().preferred_ids[0].clone();
        preference_mut(&mut changed, "english").preferred_ids.push(preferred);
        let (restored, skipped) = changed.restoring_slot(&removed).unwrap();
        assert_eq!(preference(&restored, "chinese"), preference(&original, "chinese"));
        assert_eq!(preference(&restored, "english"), preference(&changed, "english"));
        assert_eq!(skipped, []);
    }

    #[test]
    fn test_restoring_skips_occupied_trigger_but_restores_slot_and_other_bindings() {
        let mut original = Config::default();
        original.indicator_custom_slot_colours.insert("chinese".into(), "#123456".into());
        original.bindings.push(switch("command+k", "chinese"));
        original.bindings.push(disabled(switch("option+l", "chinese")));
        let (mut changed, removed) = original.removing_slot(&id("chinese")).unwrap();
        let occupant = remap("double-right-command", "a");
        changed.bindings.push(occupant.clone());
        let snapshot = changed.clone();

        let (restored, skipped) = changed.restoring_slot(&removed).unwrap();
        assert_eq!(restored.slots, original.slots);
        assert_eq!(restored.input_sources, original.input_sources);
        assert_eq!(restored.indicator_custom_slot_colours, original.indicator_custom_slot_colours);
        assert_eq!(skipped, [removed.bindings[0].clone()]);
        let [first, _, third, fourth, fifth] = original.bindings.as_slice() else { panic!("five bindings") };
        assert_eq!(restored.bindings.iter().collect::<Vec<_>>(), [first, third, fourth, fifth, &occupant]);
        assert_eq!(changed, snapshot);
    }

    #[test]
    fn test_restoring_skips_chord_occupied_by_slot_or_remap() {
        let chord = trigger("command+option+k");
        let original = Config::default().binding_slot(chord.clone(), id("chinese"));
        let (without, removed) = original.removing_slot(&id("chinese")).unwrap();
        for action in [Action::switch(id("english")), Action::send_key(trigger("a"))] {
            let mut changed = without.clone();
            let mut reordered = chord.clone();
            reordered.modifiers.reverse();
            changed.bindings.push(Binding::new(reordered, action.clone()));
            let (restored, skipped) = changed.restoring_slot(&removed).unwrap();
            assert_eq!(restored.slots, original.slots, "{action:?}");
            assert_eq!(restored.bindings, changed.bindings, "{action:?}");
            assert_eq!(skipped, removed.bindings, "{action:?}");
        }
    }

    #[test]
    fn test_restoring_preserves_disabled_bindings_and_ignores_disabled_occupants() {
        for removed_enabled in [false, true] {
            let mut original = Config::default();
            original.bindings[1].enabled = removed_enabled;
            let (mut changed, removed) = original.removing_slot(&id("chinese")).unwrap();
            let occupant =
                Binding { enabled: !removed_enabled, ..Binding::new(original.bindings[1].trigger.clone(), Action::send_key(trigger("a"))) };
            changed.bindings.push(occupant.clone());
            let (restored, skipped) = changed.restoring_slot(&removed).unwrap();
            assert_eq!(skipped, [], "removed_enabled={removed_enabled}");
            assert_eq!(restored.bindings, [original.bindings, vec![occupant]].concat(), "removed_enabled={removed_enabled}");
        }
    }

    #[test]
    fn test_restoring_clamps_saved_positions_after_intervening_removals() {
        let original = Config::default();
        let (without, removed) = original.removing_slot(&id("japanese")).unwrap();
        let (changed, _) = without.removing_slot(&id("chinese")).unwrap();
        let (restored, skipped) = changed.restoring_slot(&removed).unwrap();
        assert_eq!(slot_ids(&restored), ["english", "japanese"]);
        assert_eq!(restored.bindings, [original.bindings[0].clone(), original.bindings[2].clone()]);
        assert_eq!(skipped, []);
    }

    #[test]
    fn test_adding_generates_identity_preference_color_and_trigger() {
        let (config, slot) = Config::default().adding_slot(&korean(), None, None).unwrap();
        assert_eq!(slot.id, id("korean"));
        assert_eq!(slot.name, "Korean");
        assert_eq!(slot.tint, PALETTE[3]);
        assert_eq!(config.preference(&slot.id), SourcePreference { preferred_ids: strings(&["ko.one"]), ..falls_back_to("ko") });
        assert_eq!(config.bindings.last().unwrap().trigger.key_name, "left-option");
        let (config, second) = config.adding_slot(&source_in("ko.two", "ko"), None, None).unwrap();
        assert_eq!(second.id, id("korean-2"));
        assert_eq!(second.name, "Source ko.two");
        assert_eq!(config.adding_slot(&korean(), None, None).unwrap_err(), SlotError::SourceAlreadyUsed);
    }

    #[test]
    fn test_insertion_movement_and_renaming_are_pure() {
        let (config, slot) = Config::default().adding_slot(&korean(), None, Some(-10)).unwrap();
        assert_eq!(config.slots.first().unwrap().id, slot.id);
        let moved = config.moving_slot_to(0, 100);
        assert_eq!(moved.slots.last().unwrap().id, slot.id);
        assert_eq!(moved.moving_slot_to(-1, 0), moved);
        let renamed = moved.renaming_slot(&slot.id, "  Work  \n").unwrap();
        assert_eq!(renamed.slots.last().unwrap().name, "Work");
        assert_eq!(renamed.slots.last().unwrap().id, slot.id);
        assert!(moved.renaming_slot(&slot.id, " \n").is_err());
        assert!(moved.renaming_slot(&id("missing"), "X").is_err());
        assert_eq!(moved.bindings, config.bindings);
        assert_eq!(moved.input_sources, config.input_sources);
        assert_eq!(renamed.bindings, moved.bindings);
        assert_eq!(renamed.input_sources, moved.input_sources);
        assert_eq!(tints(&renamed), tints(&moved));
    }

    #[test]
    fn test_normalization_deduplicates_and_restores_disabled_orphans() {
        let first = Config::default().slots[0].clone();
        let duplicate = Slot { name: "Discard this duplicate".into(), tint: "#000000".into(), ..first.clone() };
        let config = Config {
            version: 1,
            slots: vec![first.clone(), duplicate],
            bindings: vec![disabled(switch("left-option", "orphan"))],
            ..Config::default()
        };
        let decoded = saved_and_reloaded(&config);
        assert_eq!(slot_ids(&decoded), ["english", "orphan"]);
        assert_eq!(decoded.slots.first(), Some(&first));
        assert_eq!(decoded.version, 1);
        assert_eq!(decoded.migrated().version, CURRENT_VERSION);
        assert_eq!(normalized_slots(Vec::new(), &[]), Slot::legacy_defaults());
    }

    #[test]
    fn test_removal_cleans_only_slot_owned_data_and_rejects_last_and_unknown() {
        let mut config = Config::default();
        let remap = remap("left-option", "a");
        config.bindings.push(remap.clone());
        config.indicator_custom_slot_colours.insert("chinese".into(), "#123456".into());
        let (removed, _) = config.removing_slot(&id("chinese")).unwrap();
        assert_eq!(removed.slot(&id("chinese")), None);
        assert_eq!(removed.input_sources.get("chinese"), None);
        assert_eq!(removed.indicator_custom_slot_colours.get("chinese"), None);
        assert!(removed.bindings.contains(&remap));
        assert!(!is_switched_to(&removed, "chinese"));
        assert_eq!(removed.bindings, bindings_without(&config, "chinese"));
        let reloaded = saved_and_reloaded(&removed);
        assert_eq!(slot_ids(&reloaded), ["english", "japanese"]);
        assert_eq!(reloaded.bindings, removed.bindings);
        assert!(removed.removing_slot(&id("chinese")).is_err());
        let (last, _) = removed.removing_slot(&id("japanese")).unwrap();
        assert!(last.removing_slot(&id("english")).is_err());
    }

    #[test]
    fn test_removal_of_disabled_binding_survives_round_trip() {
        let mut config = Config::default();
        config.bindings.iter_mut().find(|b| b.action.role == Some(id("chinese"))).unwrap().enabled = false;
        let (removed, _) = config.removing_slot(&id("chinese")).unwrap();
        assert!(!is_switched_to(&removed, "chinese"));
        let reloaded = saved_and_reloaded(&removed);
        assert_eq!(slot_ids(&reloaded), ["english", "japanese"]);
        assert_eq!(reloaded.bindings, bindings_without(&config, "chinese"));
    }

    #[test]
    fn test_preferred_assignment_uniqueness_uses_only_other_first_ids() {
        let mut config = Config::default();
        preference_mut(&mut config, "chinese").preferred_ids.push("allowed".into());
        assert!(config.adding_slot(&source_in("allowed", "ko"), None, None).is_ok());
        assert_eq!(config.assigning_source(&source_in("com.apple.keylayout.ABC", "ko"), &id("chinese")), Err(SlotError::SourceAlreadyUsed));
        let assigned = config.assigning_source(&source_in("allowed", "ko"), &id("chinese")).unwrap();
        assert_eq!(preference(&assigned, "chinese").preferred_ids[0], "allowed");
        assert_eq!(preference(&assigned, "chinese").language_prefixes, ["zh"]);
        assert_eq!(preference(&assigned, "chinese").fallback_language, None);
        let (added, slot) = config.adding_slot(&korean(), None, None).unwrap();
        let changed = added.assigning_source(&source_in("de.one", "de"), &slot.id).unwrap();
        assert_eq!(changed.preference(&slot.id).fallback_language.as_deref(), Some("de"));
    }

    #[test]
    fn test_duplicate_resolution_is_allowed_and_reported_in_slot_order() {
        let mut config = Config::default();
        let abc = [source_in("com.apple.keylayout.ABC", "en")];
        preference_mut(&mut config, "chinese").preferred_ids.push(abc[0].id.clone());
        preference_mut(&mut config, "japanese").preferred_ids.push(abc[0].id.clone());
        config.slots.reverse();
        assert_eq!(slot_ids(&config), ["japanese", "chinese", "english"]);
        for slot in LEGACY {
            assert_eq!(matcher::best(&id(slot), &abc, &config), Some(&abc[0]), "{slot}");
        }
        assert_eq!(config.duplicate_slots(&id("english"), &abc), [id("japanese"), id("chinese")]);
        assert_eq!(config.duplicate_slots(&id("chinese"), &abc), [id("japanese"), id("english")]);
        assert_eq!(config.duplicate_slots(&id("japanese"), &abc), [id("chinese"), id("english")]);
        assert_eq!(Config::default().duplicate_slots(&id("japanese"), &abc), []);
        assert_eq!(Config::default().duplicate_slots(&id("english"), &abc), []);
    }

    #[test]
    fn test_trigger_suggestions_skip_remaps_double_taps_and_stop_after_five() {
        let mut config = Config { bindings: Vec::new(), input_sources: BTreeMap::new(), ..Config::default() };
        for name in ["left-command", "right-command", "left-option", "right-option", "left-control"] {
            assert_eq!(config.next_free_one_shot().unwrap().key_name, name);
            config.bindings.push(remap(&format!("double-{name}"), "a"));
        }
        assert_eq!(config.next_free_one_shot(), None);
        assert_ne!(config.conflicting_binding(&trigger("left-command"), &id("english")), None);
        config.bindings = vec![switch("command+k", "chinese")];
        assert_ne!(config.conflicting_binding(&trigger("command+k"), &id("english")), None);
        assert_eq!(config.conflicting_binding(&trigger("command+k"), &id("chinese")), None);
    }

    #[test]
    fn test_chord_conflict_identifies_other_slot_and_remap_without_changing_bindings() {
        let chord = trigger("command+option+k");
        let to_chinese = switch("command+option+k", "chinese");
        let mut config = Config::default();
        config.bindings.push(to_chinese.clone());
        let original = config.clone();

        assert_eq!(config.conflicting_binding(&chord, &id("english")), Some(&to_chinese));
        assert_eq!(config.conflicting_binding(&chord, &id("chinese")), None);
        assert_eq!(config, original);

        let remap = remap("command+option+k", "a");
        config.bindings = vec![remap.clone()];
        assert_eq!(config.conflicting_binding(&chord, &id("english")), Some(&remap));
        assert_eq!(config.conflicting_binding(&chord, &id("chinese")), Some(&remap));
        assert_eq!(config.conflicting_binding(&trigger("command+k"), &id("english")), None);
        config.bindings[0].enabled = false;
        assert_eq!(config.conflicting_binding(&chord, &id("english")), None);
    }

    #[test]
    fn test_lookup_exact_id_precedes_ambiguous_names_and_case_insensitive_requires_unique() {
        let mut config = Config::default();
        config.slots[1].name = "english".into();
        assert_eq!(config.slot_matching("english").map(|s| &s.id), Some(&id("english")));
        assert_eq!(config.slot_matching("ENGLISH"), None);
        assert_eq!(config.slot_name(&id("chinese")), "english");
        assert_eq!(config.slot_name(&id("missing")), "missing");
    }

    #[test]
    fn test_clamped_insertion_and_final_destination_movement_preserve_metadata() {
        let (config, slot) = Config::default().adding_slot(&korean(), Some("  Work  "), Some(999)).unwrap();
        assert_eq!(config.slots.last(), Some(&slot));
        assert_eq!(slot.name, "Work");
        let moved = config.moving_slot_to(3, 1);
        assert_eq!(slot_ids(&moved), ["english", slot.id.0.as_str(), "chinese", "japanese"]);
        assert_eq!(moved.slots[1], slot);
        assert_eq!(moved.bindings, config.bindings);
        assert_eq!(moved.moving_slot_to(1, -999).slots.first(), Some(&slot));
    }

    #[test]
    fn test_palette_prefers_available_legacy_color_and_does_not_recolor_survivors() {
        let (config, _) = Config::default().removing_slot(&id("chinese")).unwrap();
        let (added, slot) = config.adding_slot(&source_in("zh.new", "zh"), None, None).unwrap();
        assert_eq!(slot.id, id("chinese"));
        assert_eq!(slot.tint, "#33A854");
        assert_eq!(tint(&added, "japanese"), Some("#E3574A"));
        assert_eq!(PALETTE.len(), 8);
    }

    #[test]
    fn test_palette_cycles_once_every_color_is_taken() {
        let mut used: Vec<String> = Vec::new();
        for ordinal in 1..=17 {
            let colour = next_colour(&SlotId(format!("slot-{ordinal}")), &used);
            if [9, 10, 17].contains(&ordinal) {
                assert_eq!(colour, PALETTE[(ordinal - 1) % PALETTE.len()], "slot {ordinal}");
            }
            used.push(colour);
        }
        assert_eq!(used[..8], PALETTE);
    }

    #[test]
    fn test_disabled_bindings_do_not_reserve_triggers_and_invalid_assignment_fails() {
        let mut config = Config::default();
        config.bindings[0].enabled = false;
        assert_eq!(config.next_free_one_shot().unwrap().key_name, "left-command");
        assert_eq!(config.conflicting_binding(&trigger("left-command"), &id("chinese")), None);
        assert_eq!(config.assigning_source(&korean(), &id("missing")), Err(SlotError::UnknownSlot(id("missing"))));
        assert_eq!(config.assigning_source(&unselectable(korean()), &id("english")), Err(SlotError::InvalidSource));
        assert!(config.adding_slot(&korean(), Some("  "), None).is_err());
    }

    #[test]
    fn test_lookup_language_badges_slug_and_unassigned_sources() {
        let config = Config::default();
        assert_eq!(config.slot_matching("ENGLISH").map(|s| &s.id), Some(&id("english")));
        assert_eq!(config.slot_matching("missing"), None);
        for (language, primary) in [("zh-Hans", "zh"), ("hi_Latn", "hi"), ("ko", "ko"), ("en", "en"), ("ja", "ja")] {
            assert_eq!(source_in("x", language).primary_language().as_deref(), Some(primary), "{language}");
        }
        let unknown = input_source("x", "输入", &[""]);
        assert_eq!(unknown.primary_language(), None);
        assert_eq!(config.adding_slot(&unknown, None, None).unwrap().1.id, id("slot"));
        let emoji = input_source("emoji", "Emoji", &[]);
        let sources = [source_in("com.apple.keylayout.ABC", "en"), korean(), emoji.clone()];
        assert_eq!(config.unassigned_sources(&sources), [&korean()]);
        assert!(config.adding_slot(&emoji, None, None).is_err());
    }

    #[test]
    fn test_detection_of_english_and_korean_does_not_seed_legacy_slots() {
        let sources = [source_in("com.apple.keylayout.ABC", "en"), korean()];
        let config = Config::detected(&sources);
        assert_eq!(slot_ids(&config), ["english", "korean"]);
        assert_eq!(slot_names(&config), ["English", "Korean"]);
        assert_eq!(tints(&config), PALETTE[..2]);
        assert_eq!(config.slot(&id("chinese")), None);
        assert_eq!(config.input_sources.get("chinese"), None);
        assert_eq!(preference(&config, "english"), SourcePreference { preferred_ids: vec![sources[0].id.clone()], ..falls_back_to("en") });
        assert_eq!(preference(&config, "korean"), SourcePreference { preferred_ids: vec![sources[1].id.clone()], ..falls_back_to("ko") });
        assert_eq!(key_names(&config), ["left-command", "right-command"]);
        assert_eq!(config.version, CURRENT_VERSION);
    }

    #[test]
    fn test_detection_of_english_german_and_russian_in_system_order() {
        let mut sources = [source_in("com.apple.keylayout.ABC", "en"), source_in("de.one", "de"), source_in("ru.one", "ru")];
        let config = Config::detected(&sources);
        assert_eq!(slot_ids(&config), ["english", "german", "russian"]);
        assert_eq!(slot_names(&config), ["English", "German", "Russian"]);
        assert_eq!(key_names(&config), ["left-command", "right-command", "left-option"]);
        sources.reverse();
        assert_eq!(slot_ids(&Config::detected(&sources)), ["russian", "german", "english"]);
    }

    #[test]
    fn test_detection_assigns_five_one_shots_and_leaves_sixth_unbound() {
        let sources = ["en", "de", "ru", "ko", "ja", "zh"].map(|l| source_in(&format!("source.{l}"), l));
        for count in [5, 6] {
            let config = Config::detected(&sources[..count]);
            assert_eq!(config.slots.len(), count);
            assert_eq!(config.input_sources.len(), count);
            assert_eq!(
                key_names(&config),
                ["left-command", "right-command", "left-option", "right-option", "left-control"],
                "count={count}"
            );
            assert!(config.bindings.iter().all(|b| b.enabled && b.trigger.kind == TriggerKind::OneShotModifier), "count={count}");
            let targets: Vec<Option<&SlotId>> = config.bindings.iter().map(|b| b.action.role.as_ref()).collect();
            assert_eq!(targets, config.slots[..5].iter().map(|s| Some(&s.id)).collect::<Vec<_>>(), "count={count}");
        }
    }

    #[test]
    fn test_detection_keeps_first_source_per_primary_language_including_chinese_variants() {
        let config = Config::detected(&[
            input_source("first", "Source first", &["de-DE", "en"]),
            source_in("de.second", "de"),
            source_in("zh.first", "zh_Hant"),
            source_in("zh.second", "zh-Hans"),
            source_in("en.first", "en-US"),
            source_in("en.second", "en"),
        ]);
        assert_eq!(slot_ids(&config), ["german", "chinese", "english"]);
        let preferred: Vec<Vec<String>> = config.slots.iter().map(|s| config.preference(&s.id).preferred_ids).collect();
        assert_eq!(preferred, [["first"], ["zh.first"], ["en.first"]]);
        assert_eq!(preference(&config, "chinese").fallback_language.as_deref(), Some("zh"));
    }

    #[test]
    fn test_detection_skips_auxiliary_nonselectable_and_invalid_sources() {
        let nonselectable = unselectable(source_in("disabled", "en"));
        let config = Config::detected(&[
            source_in("com.apple.CharacterPaletteIM", "en"),
            source_in("com.apple.PressAndHold", "en"),
            source_in("com.apple.dictation", "en"),
            nonselectable.clone(),
            source_in("  ", "en"),
            source_in("valid", "en"),
        ]);
        assert_eq!(slot_ids(&config), ["english"]);
        assert_eq!(preference(&config, "english").preferred_ids, ["valid"]);
        assert_eq!(Config::detected(&[nonselectable]), Config::default());
    }

    #[test]
    fn test_detection_falls_back_to_default_for_empty_or_missing_primary_languages() {
        assert_eq!(Config::detected(&[]), Config::default());
        let no_languages = input_source("none", "Source none", &[]);
        let empty_first = input_source("empty", "Source empty", &["  ", "en"]);
        assert_eq!(Config::detected(&[no_languages.clone(), empty_first.clone()]), Config::default());
        assert_eq!(slot_ids(&Config::detected(&[no_languages, empty_first, korean()])), ["korean"]);
    }

    #[test]
    fn test_detection_with_real_shaped_english_chinese_japanese_fixture() {
        let sources = [
            input_source("com.apple.keylayout.ABC", "ABC", &["en", "de"]),
            input_source("com.tencent.inputmethod.wetype.pinyin", "微信输入法", &["zh-Hans"]),
            input_source("dev.ensan.inputmethod.azooKeyMac.Japanese", "azooKey (日本語)", &["ja"]),
            input_source("com.apple.CharacterPaletteIM", "Emoji & Symbols", &[]),
        ];
        let config = Config::detected(&sources);
        assert_eq!(config.slots, Slot::legacy_defaults());
        let preferences: Vec<SourcePreference> = config.slots.iter().map(|s| config.preference(&s.id)).collect();
        let preferred: Vec<&[String]> = preferences.iter().map(|p| p.preferred_ids.as_slice()).collect();
        assert_eq!(preferred, [[sources[0].id.clone()], [sources[1].id.clone()], [sources[2].id.clone()]]);
        let languages: Vec<Option<&str>> = preferences.iter().map(|p| p.fallback_language.as_deref()).collect();
        assert_eq!(languages, [Some("en"), Some("zh"), Some("ja")]);
        assert_eq!(key_names(&config), ["left-command", "right-command", "left-option"]);
        // The system can list Japanese before Chinese; detection keeps its order.
        let [abc, chinese, japanese, palette] = sources;
        assert_eq!(slot_ids(&Config::detected(&[abc, japanese, chinese, palette])), ["english", "japanese", "chinese"]);
    }

    #[test]
    fn test_rebuilding_replaces_all_slot_data_preserves_global_settings_and_is_pure() {
        let (mut original, _) = Config::default().adding_slot(&source_in("old.ko", "ko"), None, None).unwrap();
        original.shows_indicator = false;
        original.indicator_size = 1.23;
        original.indicator_colour_style = ColourStyle::Custom;
        original.indicator_content_style = ContentStyle::TextOnly;
        original.indicator_custom_colour = "#123456".into();
        original.indicator_custom_slot_colours =
            BTreeMap::from([("english".into(), "#ABCDEF".into()), ("korean".into(), "#654321".into())]);
        set_preference(&mut original, "orphan", prefers(&["old.orphan"]));
        original.bindings.push(remap("right-option", "a"));
        let snapshot = original.clone();
        for sources in [vec![source_in("new.en", "en"), source_in("new.de", "de")], vec![]] {
            let detected = Config::detected(&sources);
            let expected = Config {
                slots: detected.slots,
                bindings: detected.bindings,
                input_sources: detected.input_sources,
                indicator_custom_slot_colours: BTreeMap::new(),
                version: CURRENT_VERSION,
                ..snapshot.clone()
            };
            assert_eq!(original.rebuilding_slots(&sources), expected, "{} sources", sources.len());
            assert_eq!(original, snapshot);
        }
    }

    #[test]
    fn test_live_keys_follow_real_bindings_instead_of_defaults() {
        let config = Config::default().binding_slot(KeyTrigger::one_shot(60, "right-shift"), id("japanese"));

        assert_eq!(config.slot_on_key("left-command"), Some(id("english")));
        assert_eq!(config.slot_on_key("right-command"), Some(id("chinese")));
        assert_eq!(config.slot_on_key("right-shift"), Some(id("japanese")));
        assert_eq!(config.slot_on_key("left-option"), None);
        assert!(config.chord_triggers().is_empty());
    }

    #[test]
    fn test_live_keys_list_chords_and_ignore_disabled_or_orphaned_bindings() {
        let config = Config::default();
        let chords = config.chord_triggers();
        assert_eq!(chords.iter().map(|(slot, _)| slot).collect::<Vec<_>>(), [&id("japanese")]);
        assert_eq!(chords[0].1.display_name(), "option+j");

        let mut config = config.binding_slot(KeyTrigger::one_shot(58, "left-option").double_tap(), id("japanese"));
        assert_eq!(config.slot_on_key("left-option"), Some(id("japanese")));

        for binding in config.bindings.iter_mut().filter(|b| b.action.role == Some(id("english"))) {
            binding.enabled = false;
        }
        assert_eq!(config.slot_on_key("left-command"), None);

        let (removed, _) = config.removing_slot(&id("chinese")).unwrap();
        assert_eq!(removed.slot_on_key("right-command"), None);
    }

    #[test]
    fn test_slot_that_lost_its_source_is_missing_and_the_slot_it_landed_on_is_not_a_duplicate() {
        let abc = source_in("com.apple.keylayout.ABC", "en");
        let azookey = source_in("dev.ensan.inputmethod.azooKeyMac.Japanese", "ja");
        let google = source_in("com.google.inputmethod.Japanese.base", "ja");
        let on_azookey = SourcePreference { preferred_ids: vec![azookey.id.clone()], ..falls_back_to("ja") };
        let mut config = Config::default();
        set_preference(&mut config, "japanese", on_azookey.clone());
        let (mut config, slot) = config.adding_slot(&google, Some("Hiragana (Google)"), None).unwrap();
        let japanese = id("japanese");

        let all = [abc.clone(), azookey.clone(), google];
        assert_eq!(config.source_status(&japanese, &all), SourceStatus::Ok);
        assert_eq!(config.source_status(&slot.id, &all), SourceStatus::Ok);
        // Google Japanese Input was uninstalled: its slot falls back to azooKey by language.
        let left = [abc, azookey];
        assert_eq!(config.source_status(&slot.id, &left), SourceStatus::SourceMissing);
        assert_eq!(config.source_status(&japanese, &left), SourceStatus::Ok);

        // Two slots that both name the same source are still duplicates of each other.
        set_preference(&mut config, &slot.id.0, on_azookey);
        assert_eq!(config.source_status(&japanese, &left), SourceStatus::Duplicate);
        assert_eq!(config.source_status(&slot.id, &left), SourceStatus::Duplicate);
    }

    #[test]
    fn test_dictation_under_its_code_name_is_never_a_listed_source_or_a_fallback() {
        let sources = [
            input_source("com.apple.inputmethod.ironwood", "听写", &["en"]),
            input_source("com.apple.inputmethod.SCIM.ITABC", "Pinyin", &["zh-Hans"]),
        ];

        assert_eq!(source_ids(matcher::selectable(&sources)), ["com.apple.inputmethod.SCIM.ITABC"]);
        // English's ABC is gone: the language fallback must not land on Dictation.
        assert_eq!(matcher::best(&id("english"), &sources, &Config::default()), None);
    }
}

mod slot_source_assignment_tests {
    use super::*;

    fn sources() -> Vec<InputSource> {
        vec![
            input_source("en.one", "English", &["en"]),
            input_source("zh.one", "Chinese", &["zh"]),
            input_source("ja.one", "Japanese", &["ja"]),
        ]
    }

    fn with(mut sources: Vec<InputSource>, more: &[&InputSource]) -> Vec<InputSource> {
        sources.extend(more.iter().map(|s| (*s).clone()));
        sources
    }

    fn pinned() -> Config {
        LEGACY.iter().zip(sources()).fold(Config::default(), |config, (slot, source)| config.pinning(&source.id, &id(slot)))
    }

    fn preferred(config: &Config, slot: &str) -> Option<String> {
        preference(config, slot).preferred_ids.first().cloned()
    }

    fn owned(slot: &str) -> SourceUsage {
        SourceUsage::Owned(id(slot))
    }

    fn resolved(slot: &str, tier: MatchTier) -> SourceUsage {
        SourceUsage::Resolved(id(slot), tier)
    }

    #[test]
    fn test_three_pinned_slots_all_permutations_preserve_identity_triggers_and_legacy_rules() {
        let sources = sources();
        let original = pinned();
        for permutation in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            let mut config = original.clone();
            for (slot, index) in LEGACY.iter().zip(permutation) {
                config = config.selecting_source(&sources[index], &id(slot), &sources).unwrap();
            }
            assert_eq!(config.slots, original.slots, "{permutation:?}");
            assert_eq!(config.bindings, original.bindings, "{permutation:?}");
            assert_eq!(config.indicator_custom_slot_colours, original.indicator_custom_slot_colours, "{permutation:?}");
            for (slot, index) in LEGACY.iter().zip(permutation) {
                let (now, before) = (preference(&config, slot), preference(&original, slot));
                assert_eq!(now.preferred_ids.first(), Some(&sources[index].id), "{permutation:?} {slot}");
                assert_eq!(best_id(slot, &sources, &config), Some(sources[index].id.as_str()), "{permutation:?} {slot}");
                assert_eq!(now.language_prefixes, before.language_prefixes, "{permutation:?} {slot}");
                assert_eq!(now.name_contains, before.name_contains, "{permutation:?} {slot}");
                assert!(before.preferred_ids.iter().all(|p| now.preferred_ids.contains(p)), "{permutation:?} {slot}");
                assert_eq!(now.fallback_language, None, "{permutation:?} {slot}");
            }
        }
        assert_eq!(original, pinned());
    }

    #[test]
    fn test_two_sources_three_slots_disable_owned_choices_only_for_unmatched_slot() {
        let config = pinned();
        let available = &sources()[..2];
        assert_eq!(matcher::best(&id("japanese"), available, &config), None);
        for (source, owner) in available.iter().zip(LEGACY) {
            assert_eq!(config.source_selection(source, &id("japanese"), available), SourceSelection::UsedBy(id(owner)), "{owner}");
            assert!(config.selecting_source(source, &id("japanese"), available).is_err(), "{owner}");
        }
        assert_eq!(config.source_selection(&available[1], &id("english"), available), SourceSelection::Swap(id("chinese")));
        let swapped = config.selecting_source(&available[1], &id("english"), available).unwrap();
        assert_eq!(preferred(&swapped, "english"), Some(available[1].id.clone()));
        assert_eq!(preferred(&swapped, "chinese"), Some(available[0].id.clone()));
        assert_eq!(preference(&swapped, "japanese"), preference(&config, "japanese"));
    }

    #[test]
    fn test_dynamic_fallback_language_follows_incoming_source() {
        let sources = sources();
        let config = Config::detected(&sources);
        let swapped = config.swapping_sources(&id("english"), &id("japanese"), &sources).unwrap();
        assert_eq!(preference(&swapped, "english").fallback_language.as_deref(), Some("ja"));
        assert_eq!(preference(&swapped, "japanese").fallback_language.as_deref(), Some("en"));
        assert_eq!(swapped.slots, config.slots);
        assert_eq!(swapped.bindings, config.bindings);
        let fallbacks: Vec<InputSource> =
            sources.into_iter().map(|s| InputSource { id: format!("{}.fallback", s.id), is_selectable: true, ..s }).collect();
        assert_eq!(best_id("english", &fallbacks, &swapped), Some("ja.one.fallback"));
        assert_eq!(best_id("japanese", &fallbacks, &swapped), Some("en.one.fallback"));
    }

    #[test]
    fn test_missing_preferred_id_transfers_and_restores_instead_of_pinning_fallback() {
        let sources = sources();
        let config = Config::detected(&sources);
        let available = vec![input_source("en.fallback", "Fallback", &["en"]), sources[1].clone(), sources[2].clone()];
        assert_eq!(config.source_selection(&sources[1], &id("english"), &available), SourceSelection::Swap(id("chinese")));
        let swapped = config.selecting_source(&sources[1], &id("english"), &available).unwrap();
        assert_eq!(preference(&swapped, "chinese").preferred_ids, ["en.one"]);
        assert_eq!(preference(&swapped, "chinese").fallback_language.as_deref(), Some("en"));
        assert_eq!(best_id("chinese", &available, &swapped), Some("en.fallback"));
        assert_eq!(best_id("chinese", &with(available, &[&sources[0]]), &swapped), Some("en.one"));
    }

    #[test]
    fn test_third_owner_collisions_reject_both_incoming_and_outgoing_ids() {
        let sources = sources();
        for duplicate in &sources[..2] {
            let config = pinned().pinning(&duplicate.id, &id("japanese"));
            assert_eq!(
                config.swapping_sources(&id("english"), &id("chinese"), &sources),
                Err(SlotError::SourceAlreadyUsed),
                "{}",
                duplicate.id
            );
            let selection = config.source_selection(&sources[1], &id("english"), &sources);
            assert_eq!(selection, SourceSelection::UsedBy(id("chinese")), "{}", duplicate.id);
            assert!(config.selecting_source(&sources[1], &id("english"), &sources).is_err(), "{}", duplicate.id);
        }
    }

    #[test]
    fn test_same_slot_unknown_unmatched_and_unowned_selection() {
        let sources = sources();
        let config = pinned();
        assert_eq!(config.swapping_sources(&id("english"), &id("english"), &[]).unwrap(), config);
        assert_eq!(config.selecting_source(&sources[0], &id("english"), &sources).unwrap(), config);
        assert!(config.swapping_sources(&id("english"), &id("unknown"), &sources).is_err());
        assert!(config.swapping_sources(&id("english"), &id("chinese"), &[]).is_err());
        let unowned = [input_source("ko.one", "Korean", &["ko"])];
        assert_eq!(config.source_selection(&unowned[0], &id("japanese"), &unowned), SourceSelection::Assign);
        assert_eq!(
            config.selecting_source(&unowned[0], &id("japanese"), &unowned).unwrap(),
            config.assigning_source(&unowned[0], &id("japanese")).unwrap()
        );
        assert_eq!(config.source_selection(&unowned[0], &id("english"), &[]), SourceSelection::Unavailable);
    }

    #[test]
    fn test_rule_only_slot_uses_resolved_source_without_moving_rules() {
        let sources = sources();
        let mut config = pinned();
        set_preference(&mut config, "english", SourcePreference { name_contains: strings(&["English"]), ..starts_with(&["en"]) });
        let swapped = config.selecting_source(&sources[1], &id("english"), &sources).unwrap();
        assert_eq!(preferred(&swapped, "chinese").as_deref(), Some("en.one"));
        assert_eq!(preference(&swapped, "english").preferred_ids, ["zh.one"]);
        assert_eq!(preference(&swapped, "english").language_prefixes, ["en"]);
        assert_eq!(preference(&swapped, "english").name_contains, ["English"]);
    }

    #[test]
    fn test_source_usage_reports_owned_resolved_and_available_states() {
        let mut config = pinned();
        set_preference(&mut config, "chinese", starts_with(&["ko"]));
        let fallback = input_source("ko.one", "Korean", &["ko"]);
        let unused = input_source("fr.one", "French", &["fr"]);
        let installed = with(sources(), &[&fallback, &unused]);

        assert_eq!(config.source_usage(&installed[0], &installed), owned("english"));
        assert_eq!(config.source_usage(&fallback, &installed), resolved("chinese", MatchTier::LanguagePrefix));
        assert_eq!(config.source_usage(&unused, &installed), SourceUsage::Available);
    }

    #[test]
    fn test_source_usage_uses_first_slot_in_order_for_duplicate_first_preferences() {
        let sources = sources();
        let config = pinned().pinning(&sources[0].id, &id("chinese"));

        assert_eq!(config.source_usage(&sources[0], &sources), owned("english"));
    }

    #[test]
    fn test_source_usage_prefers_later_declared_owner_over_earlier_fallback_resolution() {
        let shared = input_source("ko.one", "Korean", &["ko"]);
        let mut config = pinned();
        set_preference(&mut config, "english", starts_with(&["ko"]));
        let config = config.pinning(&shared.id, &id("chinese"));

        assert_eq!(config.source_usage(&shared, &with(sources(), &[&shared])), owned("chinese"));
    }

    #[test]
    fn test_source_usage_uses_slot_order_when_multiple_slots_resolve_same_source() {
        let shared = input_source("ko.one", "Korean", &["ko"]);
        let mut config = pinned();
        set_preference(&mut config, "english", starts_with(&["ko"]));
        set_preference(&mut config, "chinese", starts_with(&["ko"]));
        let installed = with(sources(), &[&shared]);

        assert_eq!(config.source_usage(&shared, &installed), resolved("english", MatchTier::LanguagePrefix));
        config.slots.swap(0, 1);
        assert_eq!(config.source_usage(&shared, &installed), resolved("chinese", MatchTier::LanguagePrefix));
    }

    #[test]
    fn test_source_usage_treats_later_legacy_preferred_id_as_resolved() {
        let later = input_source("legacy.later", "Later", &["en"]);
        let mut config = pinned();
        set_preference(&mut config, "english", prefers(&["missing", &later.id]));

        assert_eq!(config.source_usage(&later, &with(sources(), &[&later])), resolved("english", MatchTier::PreferredId));
    }

    #[test]
    fn test_source_usage_reports_fallback_language_tier() {
        let fallback = input_source("ko.one", "Korean", &["ko"]);
        let mut config = pinned();
        set_preference(&mut config, "chinese", falls_back_to("ko"));

        assert_eq!(config.source_usage(&fallback, &with(sources(), &[&fallback])), resolved("chinese", MatchTier::FallbackLanguage));
    }

    #[test]
    fn test_available_source_usage_matches_unassigned_sources_for_selectable_sources() {
        let mut config = pinned();
        config.slots.push(Slot::new("german", "German", "#123456"));
        set_preference(&mut config, "chinese", falls_back_to("ko"));
        set_preference(&mut config, "japanese", prefers(&["missing", "legacy.later"]));
        set_preference(&mut config, "german", falls_back_to("de"));
        let installed = with(
            sources(),
            &[
                &input_source("ko.one", "Korean", &["ko"]),
                &input_source("legacy.later", "Later", &["ja"]),
                &input_source("de.one", "German", &["de"]),
                &input_source("fr.one", "French", &["fr"]),
                &input_source("emoji.palette", "Emoji", &["en"]),
                &InputSource { is_selectable: false, ..input_source("disabled", "Disabled", &["de"]) },
            ],
        );

        let available =
            matcher::selectable(&installed).into_iter().filter(|s| config.source_usage(s, &installed) == SourceUsage::Available);
        assert_eq!(source_ids(available), source_ids(config.unassigned_sources(&installed)));
    }
}

mod slot_match_explanation_tests {
    use super::*;

    const SLOT: &str = "custom-slot";

    fn first() -> InputSource {
        input_source("first", "First", &["en"])
    }

    fn second() -> InputSource {
        input_source("second", "Alternative", &["ja"])
    }

    fn unavailable<'a>(preferred: &str, using: &'a InputSource) -> Explanation<'a> {
        Explanation::UnavailablePreferred { preferred: preferred.into(), using }
    }

    #[track_caller]
    fn assert_explanation(expected: Explanation, tier: MatchTier, sources: &[InputSource], preference: &SourcePreference) {
        let input_sources = BTreeMap::from([(SLOT.to_owned(), preference.clone())]);
        let config = Config { bindings: Vec::new(), input_sources, ..Config::default() };
        assert_eq!(matcher::find(&id(SLOT), sources, &config).tier, tier, "{preference:?}");
        assert_eq!(matcher::explain(&id(SLOT), sources, &config), expected, "{preference:?}");
    }

    #[test]
    fn test_first_preferred_is_pinned_regardless_of_scan_order_and_other_rules() {
        assert_explanation(
            Explanation::Pinned,
            MatchTier::PreferredId,
            &[second(), first()],
            &SourcePreference {
                preferred_ids: strings(&["first", "second"]),
                language_prefixes: strings(&["ja"]),
                name_contains: strings(&["Alternative"]),
                ..falls_back_to("ja")
            },
        );
    }

    #[test]
    fn test_secondary_preferred_explains_unavailable_first_preference() {
        assert_explanation(unavailable("first", &second()), MatchTier::PreferredId, &[second()], &prefers(&["first", "second"]));
    }

    #[test]
    fn test_unselectable_first_preference_is_unavailable() {
        let sources = [InputSource { is_selectable: false, ..first() }, second()];
        assert_explanation(unavailable("first", &second()), MatchTier::PreferredId, &sources, &prefers(&["first", "second"]));
    }

    #[test]
    fn test_auxiliary_preferred_source_is_not_pinned() {
        let sources = [input_source("palette", "Palette", &["ja"]), second()];
        assert_explanation(
            unavailable("palette", &second()),
            MatchTier::FallbackLanguage,
            &sources,
            &SourcePreference { preferred_ids: strings(&["palette"]), ..falls_back_to("ja") },
        );
    }

    #[test]
    fn test_every_automatic_tier_with_and_without_unavailable_preference() {
        for (tier, preference) in [
            (MatchTier::FallbackLanguage, falls_back_to("ja")),
            (MatchTier::LanguagePrefix, starts_with(&["JA"])),
            (MatchTier::NameContains, contains(&["ALTERNATIVE"])),
        ] {
            assert_explanation(Explanation::Automatic(&second()), tier, &[second()], &preference);
            let pinned = SourcePreference { preferred_ids: strings(&["first"]), ..preference };
            assert_explanation(unavailable("first", &second()), tier, &[second()], &pinned);
        }
    }

    #[test]
    fn test_fallback_language_wins_over_legacy_language_and_name_rules() {
        assert_explanation(
            Explanation::Automatic(&second()),
            MatchTier::FallbackLanguage,
            &[first(), second()],
            &SourcePreference { language_prefixes: strings(&["en"]), name_contains: strings(&["First"]), ..falls_back_to("ja") },
        );
    }

    #[test]
    fn test_legacy_language_rules_keep_source_first_tie_breaking() {
        assert_explanation(Explanation::Automatic(&first()), MatchTier::LanguagePrefix, &[first(), second()], &starts_with(&["ja", "en"]));
    }

    #[test]
    fn test_no_match_with_or_without_preferred_id() {
        for preference in [prefers(&[]), prefers(&["first"])] {
            assert_explanation(Explanation::Unmatched, MatchTier::None, &[], &preference);
            assert_explanation(Explanation::Unmatched, MatchTier::None, &[second()], &preference);
        }
    }

    #[test]
    fn test_missing_role_preference_does_not_infer_language() {
        assert_eq!(matcher::explain(&id(SLOT), &[first()], &Config::default()), Explanation::Unmatched);
    }

    #[test]
    fn test_legacy_default_secondary_id_is_not_reported_as_pinned() {
        let us = [input_source("com.apple.keylayout.US", "U.S.", &["en"])];
        assert_eq!(matcher::explain(&id("english"), &us, &Config::default()), unavailable("com.apple.keylayout.ABC", &us[0]));
    }
}

mod slot_symbol_tests {
    use super::*;

    fn symbol<'a>(config: &'a Config, slot: &str) -> Option<&'a str> {
        config.slot(&id(slot)).unwrap().symbol.as_deref()
    }

    fn read_slot(text: &str) -> Slot {
        Slot::read(&json::parse(text).unwrap()).unwrap()
    }

    #[test]
    fn test_override_validation() {
        assert_eq!(valid_symbol("中").as_deref(), Some("中"));
        assert_eq!(valid_symbol("e\u{301}n").as_deref(), Some("e\u{301}n"));
        assert_eq!(valid_symbol("ABC"), None);
        assert_eq!(valid_symbol("  "), None);
        assert_eq!(valid_symbol("A\u{7}"), None);
        let config = Config::default().setting_symbol(&id("english"), Some("EN")).unwrap();
        assert_eq!(symbol(&config.setting_symbol(&id("english"), None).unwrap(), "english"), None);
    }

    #[test]
    fn test_setting_slot_symbol_validates_and_clears() {
        let config = Config::default();
        let updated = config.setting_symbol(&id("english"), Some("EN")).unwrap();
        assert_eq!(symbol(&updated, "english"), Some("EN"));
        assert_eq!(symbol(&config, "english"), None);
        assert_eq!(symbol(&updated.setting_symbol(&id("english"), Some("")).unwrap(), "english"), None);
        assert_eq!(config.setting_symbol(&id("english"), Some("ABC")), Err(SlotError::InvalidSymbol("ABC".into())));
        assert_eq!(config.setting_symbol(&id("missing"), Some("A")), Err(SlotError::UnknownSlot(id("missing"))));
    }

    #[test]
    fn test_symbol_codec_keeps_old_files_loading_and_drops_invalid_values() {
        assert_eq!(read_slot(r##"{"id":"english","name":"English","tintHex":"#4D8CFF"}"##).symbol, None);
        assert!(!json::pretty(&Slot::legacy_defaults()[0].write()).contains("symbol"));

        assert_eq!(read_slot(r##"{"id":"english","name":"English","tintHex":"#4D8CFF","symbol":"ABCD"}"##).symbol, None);

        let slot = Slot { symbol: Some("En".into()), ..Slot::new("english", "English", "#4D8CFF") };
        assert_eq!(read_slot(&json::pretty(&slot.write())), slot);
    }
}

mod input_source_matcher_tests {
    use super::*;

    fn source(id: &str) -> InputSource {
        input_source(id, id, &["en"])
    }

    fn unselectable(id: &str) -> InputSource {
        InputSource { is_selectable: false, ..source(id) }
    }

    /// The list a scan prints, read the way the platform reads it: one source per id.
    fn read_scan(text: &str) -> json::ReadResult<Vec<InputSource>> {
        json::parse(text).and_then(|list: Value| Vec::read(&list)).map(matcher::one_per_id)
    }

    fn slot_of(selected: Option<&str>, sources: &[InputSource], config: &Config) -> Option<String> {
        matcher::slot_of(selected, sources, config).map(|s| s.0)
    }

    #[test]
    fn test_scan_json_preserves_source_fields_and_order() {
        let decoded = read_scan(
            r#"[{"id":"z","localizedName":"First","languages":["ko"],"isSelectCapable":true},{"id":"a","localizedName":"Second","languages":["en","de"],"isSelectCapable":false}]"#,
        );
        assert_eq!(
            decoded.unwrap(),
            [input_source("z", "First", &["ko"]), InputSource { is_selectable: false, ..input_source("a", "Second", &["en", "de"]) },]
        );
    }

    #[test]
    fn test_scan_json_keeps_the_first_source_for_a_repeated_id() {
        let decoded = read_scan(
            r#"[{"id":"sogou","localizedName":"First","languages":["zh-Hans"],"isSelectCapable":true},{"id":"abc","localizedName":"ABC","languages":["en"],"isSelectCapable":true},{"id":"sogou","localizedName":"Again","languages":["zh-Hans"],"isSelectCapable":true}]"#,
        )
        .unwrap();
        assert_eq!(source_ids(&decoded), ["sogou", "abc"]);
        assert_eq!(decoded[0].name, "First");
    }

    #[test]
    fn test_unique_by_id_preserves_order_of_first_occurrences() {
        let sources = vec![source("b"), source("a"), unselectable("b"), source("c"), source("a")];
        assert_eq!(matcher::one_per_id(sources), [source("b"), source("a"), source("c")]);
    }

    #[test]
    fn test_scan_json_accepts_empty_list() {
        assert_eq!(read_scan("[]\n").unwrap(), []);
    }

    #[test]
    fn test_scan_json_rejects_malformed_and_incomplete_output() {
        for text in ["", "scanner failed", "{}", r#"[{"id":"missing-fields"}]"#, "notice\n[]"] {
            assert!(read_scan(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn test_disabled_source_is_removed_even_when_enumeration_still_contains_its_id() {
        let korean = input_source("com.apple.inputmethod.Korean.2SetKorean", "2-Set Korean", &["ko"]);
        let english = source("com.apple.keylayout.ABC");
        let mut config = Config::default();
        set_preference(&mut config, "english", prefers(&[&korean.id, &english.id]));

        let before = [korean.clone(), english.clone()];
        let after = [english.clone()];
        assert_eq!(best_id("english", &before, &config), Some(korean.id.as_str()));
        assert_eq!(best_id("english", &after, &config), Some(english.id.as_str()));
        assert!(matcher::new_selectable(&before, &after).is_empty());
        assert_eq!(matcher::new_selectable(&after, &before), [&korean]);
    }

    #[test]
    fn test_selected_source_slot_matches_preferred_source() {
        let preferred = [source("preferred")];
        let mut config = Config::default().pinning("preferred", &id("chinese"));
        assert_eq!(slot_of(Some("preferred"), &preferred, &config).as_deref(), Some("english"));
        // Explicitly select a source that no earlier slot resolves to.
        set_preference(&mut config, "english", SourcePreference::default());
        assert_eq!(slot_of(Some("preferred"), &preferred, &config).as_deref(), Some("chinese"));
    }

    #[test]
    fn test_selected_source_slot_matches_fallback_through_existing_matcher_tiers() {
        let fallback = [source("chosen.english")];
        for preference in [
            SourcePreference { preferred_ids: strings(&["missing"]), ..falls_back_to("en") },
            prefers(&["missing", "chosen.english"]),
            starts_with(&["en"]),
            contains(&["chosen"]),
        ] {
            let mut config = Config::default();
            set_preference(&mut config, "english", preference.clone());
            assert_eq!(slot_of(Some("chosen.english"), &fallback, &config).as_deref(), Some("english"), "{preference:?}");
        }
    }

    #[test]
    fn test_selected_source_slot_returns_nil_for_unmatched_or_unavailable_selection() {
        let mut config = Config::default();
        set_preference(&mut config, "english", prefers(&["preferred"]));
        let sources = [source("preferred"), source("other")];
        assert_eq!(slot_of(Some("other"), &sources, &config), None);
        assert_eq!(slot_of(Some("missing"), &sources, &config), None);
        assert_eq!(slot_of(None, &sources, &config), None);
        assert_eq!(slot_of(Some("preferred"), &[], &config), None);
        assert_eq!(slot_of(Some("preferred"), &[unselectable("preferred")], &config), None);
    }

    #[test]
    fn test_selected_source_slot_chooses_first_resolved_slot_in_config_order() {
        let shared = [source("shared")];
        let mut config = Config::default();
        set_preference(&mut config, "english", falls_back_to("en"));
        set_preference(&mut config, "chinese", prefers(&["shared"]));
        assert_eq!(config.duplicate_slots(&id("english"), &shared), [id("chinese")]);
        assert_eq!(slot_of(Some("shared"), &shared, &config).as_deref(), Some("english"));
        config.slots.swap(0, 1);
        assert_eq!(slot_of(Some("shared"), &shared, &config).as_deref(), Some("chinese"));
    }

    #[test]
    fn test_selected_source_slot_returns_nil_for_empty_config() {
        assert_eq!(slot_of(Some("selected"), &[source("selected")], &Config::empty()), None);
    }

    #[test]
    fn test_new_selectable_sources_ignores_existing_ids_and_metadata_changes() {
        let existing = [source("existing")];
        assert!(matcher::new_selectable(&existing, &existing).is_empty());
        let renamed = [InputSource { name: "New display name".into(), ..source("existing") }];
        assert!(matcher::new_selectable(&existing, &renamed).is_empty());
        assert!(matcher::new_selectable(&[], &[]).is_empty());
    }

    #[test]
    fn test_new_selectable_sources_returns_added_source() {
        let added = source("added");
        assert_eq!(matcher::new_selectable(&[source("existing")], &[source("existing"), added.clone()]), [&added]);
        assert_eq!(matcher::new_selectable(&[], std::slice::from_ref(&added)), [&added]);
    }

    #[test]
    fn test_new_selectable_sources_excludes_nonselectable_and_auxiliary_additions() {
        let current = [source("existing"), unselectable("unavailable"), source("com.apple.CharacterPaletteIM")];
        assert!(matcher::new_selectable(&[source("existing")], &current).is_empty());
    }

    #[test]
    fn test_new_selectable_sources_does_not_report_removed_sources() {
        let kept = [source("kept")];
        assert!(matcher::new_selectable(&[source("kept"), source("removed")], &kept).is_empty());
        assert!(matcher::new_selectable(&kept, &[]).is_empty());
    }

    #[test]
    fn test_new_selectable_sources_preserves_current_order() {
        let current = [source("z-first"), source("existing"), unselectable("hidden"), source("a-second")];
        assert_eq!(matcher::new_selectable(&[source("existing")], &current), [&current[0], &current[3]]);
    }

    #[test]
    fn test_dynamic_fallback_uses_primary_language_and_preferred_id_wins() {
        let mut config = Config::default();
        config.slots.push(Slot::new("german", "German", "#123456"));
        set_preference(&mut config, "german", SourcePreference { preferred_ids: strings(&["preferred"]), ..falls_back_to("de") });
        let abc = input_source("com.apple.keylayout.ABC", "ABC", &["en", "de", "es", "fr"]);
        let german = input_source("german", "German", &["de-DE"]);
        assert_eq!(matcher::find(&id("german"), std::slice::from_ref(&abc), &config).tier, MatchTier::None);
        let both = [abc, german.clone()];
        let fallback = matcher::find(&id("german"), &both, &config);
        assert_eq!(fallback.source, Some(&german));
        assert_eq!(fallback.tier, MatchTier::FallbackLanguage);
        assert_eq!(fallback.value.as_deref(), Some("de"));
        let with_preferred = [german, input_source("preferred", "Preferred", &["de"])];
        assert_eq!(matcher::find(&id("german"), &with_preferred, &config).tier, MatchTier::PreferredId);
        assert_eq!(matcher::find(&id("unknown"), &both, &config).tier, MatchTier::None);
    }

    #[test]
    fn test_german_slot_does_not_fallback_to_multilingual_abc() {
        // Captured on macOS: ABC advertises German among many secondary languages, but its primary
        // language is English.
        let languages = [
            "en", "acf", "af", "asa", "bem", "bez", "ca", "ceb", "cgg", "co", "da", "dav", "de", "es", "eu", "fil", "fr", "fur", "ga",
            "gcf", "gd", "gl", "gsw", "guz", "gv", "hi_Latn", "ht", "ia", "id", "ie", "io", "isc", "it", "jbo", "jmc", "jv", "kaj", "kde",
            "kea", "kl", "kln", "ksb", "kw", "lb", "lij", "lmo", "luo", "luy", "mfe", "mgh", "ms", "nb", "nd", "nds", "nl", "nn", "no",
            "nr", "nyn", "oc", "om", "pms", "pqm", "pt", "rej", "rm", "rn", "rof", "rw", "rwk", "saq", "sbp", "sc", "seh", "sg", "shp",
            "sn", "so", "sq", "ss", "st", "su", "su_Latn", "sv", "sw", "teo", "tn", "tok", "trv", "ts", "vec", "vmw", "vun", "wa", "xh",
            "xog", "za", "zu",
        ];
        let abc = [input_source("com.apple.keylayout.ABC", "ABC", &languages)];
        let (config, slot) = Config::default().adding_slot(&input_source("missing.german", "German", &["de"]), None, None).unwrap();
        assert_eq!(matcher::best(&slot.id, &abc, &config), None);
    }

    #[test]
    fn test_preferred_id_beats_language_fallback() {
        let config = Config::default().pinning("custom.zh", &id("chinese"));
        let sources = [input_source("first.zh", "Chinese", &["zh-Hans"]), input_source("custom.zh", "My Pinyin", &["zh-Hans"])];

        assert_eq!(best_id("chinese", &sources, &config), Some("custom.zh"));
    }

    fn emoji_and_hiragana() -> [InputSource; 2] {
        [InputSource { is_selectable: false, ..input_source("emoji", "Emoji", &["en"]) }, input_source("jp", "Hiragana", &["ja"])]
    }

    #[test]
    fn test_language_fallback_finds_japanese() {
        assert_eq!(best_id("japanese", &emoji_and_hiragana(), &Config::default()), Some("jp"));
    }

    #[test]
    fn test_japanese_palette_does_not_beat_real_input_method() {
        let config = Config::default().pinning("com.apple.50onPaletteIM", &id("japanese"));
        let sources = [
            input_source("com.apple.50onPaletteIM", "Japanese Kana Palette", &["ja"]),
            input_source("com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", "Hiragana", &["ja"]),
        ];

        assert_eq!(best_id("japanese", &sources, &config), Some("com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"));
    }

    #[test]
    fn test_selectable_sources_exclude_auxiliary_input_sources() {
        let sources = [
            input_source("com.apple.keylayout.ABC", "ABC", &["en"]),
            input_source("com.apple.50onPaletteIM", "Japanese Kana Palette", &["ja"]),
            input_source("com.apple.CharacterPaletteIM", "Emoji & Symbols", &["en"]),
        ];

        assert_eq!(source_ids(matcher::selectable(&sources)), ["com.apple.keylayout.ABC"]);
    }

    #[test]
    fn test_match_reports_preferred_id_tier() {
        let config = Config::default().pinning("custom.zh", &id("chinese"));
        let sources = [input_source("first.zh", "Chinese", &["zh-Hans"]), input_source("custom.zh", "My Pinyin", &["zh-Hans"])];

        let result = matcher::find(&id("chinese"), &sources, &config);

        assert_eq!(result.source, Some(&sources[1]));
        assert_eq!(result.tier, MatchTier::PreferredId);
        assert_eq!(result.value.as_deref(), Some("custom.zh"));
    }

    #[test]
    fn test_match_reports_language_prefix_tier() {
        let sources = emoji_and_hiragana();

        let result = matcher::find(&id("japanese"), &sources, &Config::default());

        assert_eq!(result.source, Some(&sources[1]));
        assert_eq!(result.tier, MatchTier::LanguagePrefix);
        assert_eq!(result.value.as_deref(), Some("ja"));
    }

    #[test]
    fn test_match_reports_name_contains_tier() {
        let mut config = Config::default();
        set_preference(&mut config, "chinese", contains(&["Pinyin"]));
        let sources = [input_source("custom.pinyin", "My Pinyin Method", &[])];

        let result = matcher::find(&id("chinese"), &sources, &config);

        assert_eq!(result.source, Some(&sources[0]));
        assert_eq!(result.tier, MatchTier::NameContains);
        assert_eq!(result.value.as_deref(), Some("pinyin"));
    }

    #[test]
    fn test_match_reports_none_tier_when_nothing_matches() {
        let mut config = Config::default();
        set_preference(&mut config, "japanese", SourcePreference::default());
        let sources = [input_source("custom.zh", "My Pinyin", &["zh-Hans"])];

        let result = matcher::find(&id("japanese"), &sources, &config);

        assert_eq!(result.source, None);
        assert_eq!(result.tier, MatchTier::None);
        assert_eq!(result.value, None);
    }
}
