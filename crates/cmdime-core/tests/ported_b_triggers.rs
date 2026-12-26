//! A slot's triggers, Toggle, Peek and how a switch is made, ported from the Swift tests of the same
//! names: one module per Swift suite, one test per Swift test.

use cmdime_core::gesture::{DOUBLE_TAP_WINDOW, TapOutcome, TapState};
use cmdime_core::json::{self, Json};
use cmdime_core::model::*;
use cmdime_core::recipe::{self, Recipe, RecipeProblem, Strategy};
use cmdime_core::shortcut;
use cmdime_core::store::{self, Opened};
use cmdime_core::triggers::{self, Category, SystemChord, TriggerError};
use std::collections::BTreeSet;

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

/// What macOS answers to while its input source shortcuts are on.
fn system_chords() -> [SystemChord; 2] {
    [
        SystemChord { key_code: 49, modifiers: vec![Modifier::Control] },
        SystemChord { key_code: 49, modifiers: vec![Modifier::Control, Modifier::Option] },
    ]
}

fn with_toggle(config: &Config, text: &str, first: &str, second: &str) -> Result<Config, TriggerError> {
    config.replacing_toggle(Some(&trigger(text)), &id(first), &id(second), &[])
}

fn without_toggle(config: &Config) -> Config {
    config.replacing_toggle(None, &id("english"), &id("chinese"), &[]).unwrap()
}

fn with_peek(config: &Config, text: &str) -> Result<Config, TriggerError> {
    config.replacing_peek(Some(&trigger(text)), &[])
}

fn slot_bindings(config: &Config) -> Vec<Binding> {
    config.bindings.iter().filter(|b| b.action.kind == ActionType::SwitchInputSource).cloned().collect()
}

fn count(config: &Config, kind: ActionType) -> usize {
    config.bindings.iter().filter(|b| b.action.kind == kind).count()
}

mod slot_trigger_category_tests {
    use super::*;

    fn set(config: &Config, slot: &str, category: Category, text: &str) -> Result<Config, TriggerError> {
        config.replacing_trigger(&id(slot), category, Some(&trigger(text)))
    }

    fn clear(config: &Config, slot: &str, category: Category) -> Result<Config, TriggerError> {
        config.replacing_trigger(&id(slot), category, None)
    }

    fn binding<'a>(config: &'a Config, slot: &str, category: Category) -> Option<&'a Binding> {
        config.binding_in(&id(slot), category)
    }

    fn three_categories() -> Config {
        let with_double = set(&Config::default(), "english", Category::Double, "double-left-command").unwrap();
        set(&with_double, "english", Category::Shortcut, "command+k").unwrap()
    }

    fn opened(file: &str) -> Config {
        match store::open(Some(file.as_bytes())) {
            Opened::Loaded { config, unread_bindings: 0, .. } => config,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn test_three_categories_persist_and_independent_clear_survives_reload() {
        let original = three_categories();
        let (file, _) = store::save(&original, None);
        let loaded = opened(&file);
        assert_eq!(loaded, original);
        let cleared = clear(&loaded, "english", Category::Double).unwrap();
        let (file, _) = store::save(&cleared, Some(file.as_bytes()));
        let reloaded = opened(&file);
        assert_eq!(binding(&reloaded, "english", Category::Double), None);
        assert_eq!(binding(&reloaded, "english", Category::Single), binding(&original, "english", Category::Single));
        assert_eq!(binding(&reloaded, "english", Category::Shortcut), binding(&original, "english", Category::Shortcut));
    }

    #[test]
    fn test_runtime_shared_physical_key_still_waits_before_single_and_selects_double() {
        let single = trigger("left-command").key_code;
        let config = set(&Config::default(), "chinese", Category::Double, "double-left-command").unwrap();
        assert_eq!(binding(&config, "english", Category::Single).unwrap().trigger.key_code, single);
        assert_eq!(binding(&config, "chinese", Category::Double).unwrap().trigger.key_code, single);
        let mut state = TapState::default();
        state.modifier_down(single, 0.0);
        assert_eq!(state.modifier_up(single, true, 0.0), TapOutcome::Wait);
        assert_eq!(state.take_pending(), Some(single));
        state.modifier_down(single, 0.0);
        assert_eq!(state.modifier_up(single, true, 0.0), TapOutcome::Wait);
        state.modifier_down(single, 0.0);
        assert_eq!(state.modifier_up(single, true, 0.0), TapOutcome::DoubleTap(single));
        assert_eq!(DOUBLE_TAP_WINDOW, 0.22);
    }

    #[test]
    fn test_three_categories_coexist_and_round_trip_without_new_json_fields() {
        let config = three_categories();
        for &category in Category::ALL {
            assert!(binding(&config, "english", category).is_some(), "{category:?}");
        }
        let saved = json::parse(&json::pretty(&config.write())).unwrap();
        assert_eq!(Config::read_counting(&saved).unwrap(), (config.clone(), 0));
        let bindings = saved["bindings"].as_array().unwrap();
        assert_eq!(bindings.len(), config.bindings.len());
        for binding in bindings {
            let keys: BTreeSet<&str> = binding.as_object().unwrap().keys().map(String::as_str).collect();
            assert_eq!(keys, BTreeSet::from(["trigger", "action", "enabled"]), "{binding}");
        }
    }

    #[test]
    fn test_replace_and_clear_only_selected_category_preserving_other_data() {
        let mut config = three_categories();
        config.bindings.push(Binding { enabled: false, ..remap("option+l", "a") });
        config.bindings.push(remap("control+l", "b"));
        let snapshot = config.clone();
        for &category in Category::ALL {
            let replacement = match category {
                Category::Single => "left-option",
                Category::Double => "double-left-option",
                Category::Shortcut => "control+k",
            };
            let updated = set(&config, "english", category, replacement).unwrap();
            let mut expected = config.clone();
            let index = expected.bindings.iter().position(|b| b.action.role == Some(id("english")) && category.fits(&b.trigger)).unwrap();
            expected.bindings[index].trigger = trigger(replacement);
            assert_eq!(updated, expected, "{category:?}");
            expected.bindings.remove(index);
            assert_eq!(clear(&updated, "english", category).unwrap(), expected, "{category:?}");
        }
        assert_eq!(config, snapshot);
    }

    #[test]
    fn test_same_physical_key_different_gestures_across_roles_are_allowed_but_same_gesture_conflicts() {
        let original = Config::default();
        let updated = set(&original, "chinese", Category::Double, "double-left-command").unwrap();
        assert_eq!(binding(&updated, "english", Category::Single), Some(&original.bindings[0]));
        let chinese = binding(&updated, "chinese", Category::Double).unwrap();
        assert_eq!(chinese.trigger, trigger("double-left-command"));
        assert_eq!(set(&updated, "japanese", Category::Double, "double-left-command"), Err(TriggerError::Conflict(chinese.clone())));
        assert!(original.replacing_trigger(&id("chinese"), Category::Single, Some(&original.bindings[0].trigger)).is_err());
        assert_eq!(original, Config::default());
    }

    #[test]
    fn test_wrong_kind_and_gesture_and_unknown_slot_are_rejected() {
        let config = Config::default();
        for (category, text) in [
            (Category::Single, "command+k"),
            (Category::Single, "double-left-option"),
            (Category::Double, "left-option"),
            (Category::Shortcut, "left-option"),
            (Category::Shortcut, "a"),
        ] {
            assert_eq!(set(&config, "english", category, text), Err(TriggerError::Mismatched(category)), "{category:?} {text}");
        }
        assert_eq!(clear(&config, "missing", Category::Single), Err(TriggerError::UnknownSlot(id("missing"))));
    }

    #[test]
    fn test_explicit_replacement_enables_its_category_and_disabled_occupants_do_not_reserve_triggers() {
        let mut config = Config::default();
        config.bindings[0].enabled = false;
        assert_eq!(binding(&config, "english", Category::Single), None);
        let updated = set(&config, "english", Category::Single, "left-option").unwrap();
        assert!(updated.bindings[0].enabled);
        assert!(binding(&updated, "english", Category::Single).is_some());
        assert!(set(&config, "chinese", Category::Single, "left-command").is_ok());
    }

    #[test]
    fn test_remap_conflict_does_not_steal_binding_and_modifier_alias_is_rejected() {
        let mut config = Config::default();
        let remap = remap("command+k", "a");
        config.bindings.push(remap.clone());
        let snapshot = config.clone();
        assert_eq!(set(&config, "english", Category::Shortcut, "command+k"), Err(TriggerError::Conflict(remap)));
        let alias = KeyTrigger { key_code: 999, ..config.bindings[0].trigger.clone() };
        assert!(config.replacing_trigger(&id("chinese"), Category::Single, Some(&alias)).is_err());
        assert_eq!(config, snapshot);
    }

    #[test]
    fn test_legacy_duplicate_category_is_collapsed_without_removing_other_categories() {
        let mut config = three_categories();
        config.bindings.insert(0, Binding { enabled: false, ..switch("left-option", "english") });
        let updated = set(&config, "english", Category::Single, "left-control").unwrap();
        assert!(updated.bindings[0].enabled);
        assert_eq!(updated.bindings.iter().filter(|b| b.action.role == Some(id("english"))).count(), 3);
        assert_eq!(binding(&updated, "english", Category::Double), binding(&config, "english", Category::Double));
    }
}

mod toggle_binding_tests {
    use super::*;

    fn toggled(text: &str, first: &str, second: &str) -> Config {
        with_toggle(&Config::default(), text, first, second).unwrap()
    }

    fn bind(config: &Config, text: &str) -> (Config, Vec<Binding>) {
        config.binding_toggle(trigger(text), id("english"), id("chinese")).unwrap()
    }

    fn taken_from(config: &Config) -> Option<SlotId> {
        config.toggle().unwrap().action.taken_from.clone()
    }

    fn pair(first: &str, second: &str) -> Action {
        Action::toggle(id(first), id(second), None)
    }

    /// Whether the trigger switches to the slot, as it did before the toggle.
    fn has(config: &Config, text: &str, slot: &str) -> bool {
        config.bindings.iter().any(|b| b.trigger == trigger(text) && b.action == Action::switch(id(slot)))
    }

    #[test]
    fn sets_the_toggle() {
        let config = toggled("option+t", "english", "chinese");

        assert_eq!(config.toggle().unwrap().action, pair("english", "chinese"));
        assert_eq!(config.toggle_slots(), Some((id("english"), id("chinese"))));
        assert_eq!(slot_bindings(&config), Config::default().bindings);
    }

    #[test]
    fn replaces_and_removes() {
        let first = toggled("option+t", "english", "chinese");
        let second = with_toggle(&first, "double-right-option", "chinese", "japanese").unwrap();

        assert_eq!(count(&second, ActionType::ToggleSlots), 1);
        assert_eq!(second.toggle().unwrap().action, pair("chinese", "japanese"));
        assert_eq!(without_toggle(&second).toggle(), None);
    }

    #[test]
    fn takes_over_a_key_of_its_own_slots() {
        // The legacy defaults tap Left Command for English.
        let left_command = trigger("left-command");
        let defaults = Config::default();
        let taken = defaults.toggle_takeover(&left_command, &id("english"), &id("chinese")).unwrap();
        assert_eq!(taken.action.role, Some(id("english")));

        let config = toggled("left-command", "english", "chinese");

        assert_eq!(config.toggle().unwrap().trigger, left_command);
        assert!(!config.bindings.iter().any(|b| b.action.role == Some(id("english")) && b.trigger == left_command));
    }

    #[test]
    fn refusals() {
        let defaults = Config::default();
        // Right Command belongs to Chinese in the legacy defaults, which this toggle does not name.
        assert_eq!(defaults.toggle_takeover(&trigger("right-command"), &id("english"), &id("japanese")), None);
        assert_eq!(
            with_toggle(&defaults, "right-command", "english", "japanese"),
            Err(TriggerError::Conflict(switch("right-command", "chinese")))
        );
        assert_eq!(with_toggle(&defaults, "option+t", "english", "english"), Err(TriggerError::SameSlot));
        assert_eq!(with_toggle(&defaults, "option+t", "english", "korean"), Err(TriggerError::UnknownSlot(id("korean"))));
        let control_space = trigger("control+space");
        assert_eq!(
            defaults.replacing_toggle(Some(&control_space), &id("english"), &id("chinese"), &system_chords()),
            Err(TriggerError::ReservedBySystem(control_space))
        );
    }

    #[test]
    fn upsert_displaces() {
        let (config, displaced) = bind(&Config::default(), "left-command");

        assert_eq!(displaced.iter().map(|b| b.action.role.clone()).collect::<Vec<_>>(), [Some(id("english"))]);
        assert_eq!(config.toggle().unwrap().trigger, trigger("left-command"));
    }

    #[test]
    fn slot_removal() {
        let config = toggled("option+t", "english", "chinese");

        let (removed, receipt) = config.removing_slot(&id("chinese")).unwrap();
        assert_eq!(removed.toggle(), None);

        let (restored, skipped) = removed.restoring_slot(&receipt).unwrap();
        assert_eq!(skipped, []);
        assert_eq!(restored.toggle().unwrap().action, pair("english", "chinese"));
    }

    #[test]
    fn restore_without_the_other_slot() {
        let config = toggled("option+t", "english", "chinese");
        let (without_chinese, receipt) = config.removing_slot(&id("chinese")).unwrap();
        let (without_both, _) = without_chinese.removing_slot(&id("english")).unwrap();

        let (restored, skipped) = without_both.restoring_slot(&receipt).unwrap();

        assert_eq!(restored.toggle(), None);
        assert_eq!(skipped.iter().map(|s| s.binding.action.kind).collect::<Vec<_>>(), [ActionType::ToggleSlots]);
    }

    #[test]
    fn setup_guide_counts_toggle_slots() {
        let mut config = toggled("option+t", "english", "chinese");
        config.bindings.retain(|b| b.action.kind != ActionType::SwitchInputSource || b.action.role == Some(id("japanese")));

        let reaching = config.reaching_triggers();

        let reached: BTreeSet<&SlotId> = reaching.iter().map(|(slot, _)| slot).collect();
        assert_eq!(reached.len(), 3);
        assert_eq!(reached, config.slots.iter().map(|s| &s.id).collect());
        let english: Vec<&KeyTrigger> = reaching.iter().filter(|(slot, _)| *slot == id("english")).map(|(_, t)| t).collect();
        assert_eq!(english, [&trigger("option+t")]);
    }

    #[test]
    fn compatibility() {
        let action = Action::read(&json::parse(r#"{"type":"switchInputSource","role":"english"}"#).unwrap()).unwrap();
        assert_eq!(action, Action::switch(id("english")));
        assert!(!json::pretty(&action.write()).contains("roles"));
    }

    #[test]
    fn decision() {
        let pick = |current: Option<&str>, recent: &[&str]| {
            let recent: Vec<SlotId> = recent.iter().map(|s| id(s)).collect();
            triggers::toggle_target(&id("english"), &id("chinese"), current.map(id).as_ref(), &recent)
        };

        assert_eq!(pick(Some("english"), &[]), id("chinese"));
        assert_eq!(pick(Some("chinese"), &["english"]), id("english"));
        assert_eq!(pick(Some("japanese"), &["japanese", "chinese", "english"]), id("chinese"));
        assert_eq!(pick(None, &["english"]), id("english"));
        assert_eq!(pick(Some("japanese"), &[]), id("english"));
    }

    #[test]
    fn clear_gives_back() {
        let toggled = toggled("left-command", "english", "chinese");
        assert_eq!(taken_from(&toggled), Some(id("english")));
        assert_eq!(toggled.toggle_give_back(toggled.toggle()).map(|(slot, _)| slot), Some(id("english")));

        let cleared = without_toggle(&toggled);

        assert_eq!(cleared.toggle(), None);
        assert!(has(&cleared, "left-command", "english"));
    }

    #[test]
    fn pair_change_and_key_change() {
        let toggled = toggled("left-command", "english", "chinese");

        let other_pair = with_toggle(&toggled, "left-command", "chinese", "japanese").unwrap();
        assert_eq!(taken_from(&other_pair), Some(id("english")));

        let other_key = with_toggle(&other_pair, "option+t", "chinese", "japanese").unwrap();
        assert!(has(&other_key, "left-command", "english"));
        assert_eq!(taken_from(&other_key), None);
    }

    #[test]
    fn no_give_back() {
        let cleared = without_toggle(&toggled("option+t", "english", "chinese"));
        assert_eq!(cleared.bindings, Config::default().bindings);

        let older = json::parse(r#"{"type":"toggleSlots","roles":["english","chinese"]}"#).unwrap();
        assert_eq!(Action::read(&older).unwrap(), pair("english", "chinese"));
    }

    #[test]
    fn slot_removal_gives_back() {
        let toggled = toggled("left-command", "english", "chinese");

        let (removed, receipt) = toggled.removing_slot(&id("chinese")).unwrap();
        assert_eq!(removed.toggle(), None);
        assert!(has(&removed, "left-command", "english"));

        let (restored, skipped) = removed.restoring_slot(&receipt).unwrap();
        assert_eq!(skipped, []);
        assert_eq!(restored.toggle().unwrap().trigger, trigger("left-command"));
        assert!(!has(&restored, "left-command", "english"));
    }

    #[test]
    fn cli_gives_back() {
        let (config, _) = bind(&Config::default(), "left-command");
        assert_eq!(taken_from(&config), Some(id("english")));

        let (config, _) = bind(&config, "option+t");

        assert!(has(&config, "left-command", "english"));
        assert_eq!(taken_from(&config), None);
    }

    #[test]
    fn cli_third_slot() {
        // Option+J is Japanese in the legacy defaults.
        let (config, _) = bind(&Config::default(), "option+j");
        assert_eq!(taken_from(&config), Some(id("japanese")));

        assert!(has(&without_toggle(&config), "option+j", "japanese"));
    }

    #[test]
    fn undo_after_newer_toggle() {
        let toggled = toggled("left-command", "english", "chinese");
        let (removed, receipt) = toggled.removing_slot(&id("chinese")).unwrap();
        let newer = with_toggle(&removed, "right-shift", "english", "japanese").unwrap();

        let (restored, skipped) = newer.restoring_slot(&receipt).unwrap();

        assert_eq!(skipped.iter().map(|s| s.binding.action.kind).collect::<Vec<_>>(), [ActionType::ToggleSlots]);
        assert_eq!(restored.toggle().unwrap().trigger, trigger("right-shift"));
        assert!(has(&restored, "left-command", "english"));
    }

    #[test]
    fn cli_disabled_key() {
        let mut config = Config::default();
        config.bindings.iter_mut().filter(|b| b.trigger == trigger("option+j")).for_each(|b| b.enabled = false);
        assert_eq!(config.bindings.iter().filter(|b| !b.enabled).count(), 1);

        let (config, _) = bind(&config, "option+j");
        assert_eq!(taken_from(&config), None);
        assert!(!without_toggle(&config).bindings.iter().any(|b| b.trigger == trigger("option+j") && b.enabled));
    }
}

mod peek_binding_tests {
    use super::*;

    #[test]
    fn sets_the_peek_trigger() {
        let config = with_peek(&Config::default(), "option+p").unwrap();

        assert_eq!(config.peek().unwrap().trigger, trigger("option+p"));
        assert_eq!(config.peek().unwrap().action, Action::new(ActionType::ShowIndicator));
        assert_eq!(slot_bindings(&config), Config::default().bindings);
    }

    #[test]
    fn replaces_and_removes() {
        let first = with_peek(&Config::default(), "option+p").unwrap();
        let second = with_peek(&first, "double-right-option").unwrap();

        assert_eq!(count(&second, ActionType::ShowIndicator), 1);
        assert_eq!(second.peek().unwrap().trigger, trigger("double-right-option"));
        assert_eq!(second.replacing_peek(None, &[]).unwrap().peek(), None);
    }

    #[test]
    fn refuses_a_taken_trigger() {
        // The legacy defaults tap Left Command for English.
        assert_eq!(with_peek(&Config::default(), "left-command"), Err(TriggerError::Conflict(switch("left-command", "english"))));
    }

    #[test]
    fn double_tap_beside_a_single_tap_is_allowed() {
        let config = with_peek(&Config::default(), "double-left-command").unwrap();

        assert_eq!(config.peek().unwrap().trigger.gesture, Gesture::DoubleTap);
    }

    #[test]
    fn refuses_the_reserved_shortcut() {
        let control_space = trigger("control+space");
        assert_eq!(
            Config::default().replacing_peek(Some(&control_space), &system_chords()),
            Err(TriggerError::ReservedBySystem(control_space))
        );
    }

    #[test]
    fn upsert_displaces() {
        let (config, displaced) = Config::default().binding_peek(trigger("left-command"));

        assert_eq!(displaced.iter().map(|b| b.action.role.clone()).collect::<Vec<_>>(), [Some(id("english"))]);
        assert_eq!(config.peek().unwrap().trigger, trigger("left-command"));
        assert!(!config.bindings.iter().any(|b| b.action.role == Some(id("english"))));
    }

    #[test]
    fn round_trip() {
        let config = with_peek(&Config::default(), "option+p").unwrap();

        let (decoded, unread_bindings) = Config::read_counting(&json::parse(&json::pretty(&config.write())).unwrap()).unwrap();

        assert!(decoded.peek().is_some());
        assert_eq!(decoded.peek(), config.peek());
        assert_eq!(unread_bindings, 0);
    }
}

mod switch_activation_policy_tests {
    use super::*;

    fn source(id: &str, language: &str) -> InputSource {
        InputSource { id: id.into(), name: id.into(), languages: vec![language.into()], is_selectable: true }
    }

    fn abc() -> InputSource {
        source("com.apple.keylayout.ABC", "en")
    }

    fn google() -> InputSource {
        source("com.google.inputmethod.Japanese.base", "ja")
    }

    fn azookey() -> InputSource {
        source("dev.ensan.inputmethod.azooKeyMac.Japanese", "ja")
    }

    fn pinyin() -> InputSource {
        source("com.tencent.inputmethod.wetype.pinyin", "zh-Hans")
    }

    fn other() -> InputSource {
        source("com.example.inputmethod.Japanese", "ja")
    }

    fn recipe(prefix: &str, strategy: Strategy, delay_ms: Option<i64>) -> Recipe {
        Recipe { prefix: prefix.into(), strategy, delay_ms }
    }

    /// The milliseconds between the Kana key and the selection, or nothing when the source is
    /// selected at once.
    fn prelude(target: &InputSource, current: &InputSource, user: &[Recipe]) -> Option<i64> {
        recipe::needs_kana(target, Some(current), user).then(|| recipe::delay_ms(target, user))
    }

    #[test]
    fn test_kana_prelude_applies_only_when_entering_a_listed_input_method_from_another_language() {
        assert!(recipe::needs_kana(&google(), Some(&abc()), &[]));
        assert!(recipe::needs_kana(&google(), Some(&pinyin()), &[]));
        assert!(recipe::needs_kana(&azookey(), Some(&abc()), &[]));
        assert!(recipe::needs_kana(&azookey(), Some(&pinyin()), &[]));
        assert!(recipe::needs_kana(&google(), None, &[]));
        // Inside Japanese the system passes Kana to the app instead of switching.
        assert!(!recipe::needs_kana(&google(), Some(&azookey()), &[]));
        assert!(!recipe::needs_kana(&pinyin(), Some(&abc()), &[]));
        assert!(!recipe::needs_kana(&abc(), Some(&google()), &[]));
        assert!(!recipe::needs_kana(&source("com.apple.keylayout.Japanese", "ja"), Some(&abc()), &[]));
    }

    #[test]
    fn test_user_recipes_add_input_methods_and_can_switch_off_a_built_in_one() {
        let recipes = [
            recipe("com.example.inputmethod", Strategy::KanaThenSelect, Some(9000)),
            recipe("com.google.inputmethod.Japanese", Strategy::Select, None),
            recipe("com.tencent", Strategy::KanaThenSelect, None),
        ];

        assert!(recipe::needs_kana(&other(), None, &recipes));
        assert!(!recipe::needs_kana(&google(), None, &recipes));
        // Kana cannot enter a Chinese source, whatever a recipe says.
        assert!(!recipe::needs_kana(&pinyin(), None, &recipes));
        assert_eq!(recipe::delay_ms(&other(), &recipes), 500, "delays are clamped");
        assert_eq!(recipe::delay_ms(&google(), &[]), 60);
    }

    #[test]
    fn test_select_with_kana_prelude_posts_kana_then_selects_after_the_delay() {
        assert_eq!(prelude(&google(), &abc(), &[]), Some(60));
    }

    #[test]
    fn test_select_with_kana_prelude_selects_at_once_when_no_prelude_is_needed() {
        let kotoeri = source("com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", "ja");

        assert_eq!(prelude(&kotoeri, &abc(), &[]), None);
        assert_eq!(prelude(&google(), &azookey(), &[]), None, "already in Japanese");
        assert_eq!(prelude(&abc(), &google(), &[]), None);
    }

    #[test]
    fn test_select_with_kana_prelude_honours_user_recipes() {
        let recipes = [
            recipe("com.example.inputmethod", Strategy::KanaThenSelect, Some(120)),
            recipe("com.google.inputmethod.Japanese", Strategy::Select, None),
        ];

        assert_eq!(prelude(&other(), &abc(), &recipes), Some(120));
        assert_eq!(prelude(&google(), &abc(), &recipes), None);
    }

    #[test]
    fn test_recipe_store_keeps_good_entries_and_reports_bad_ones() {
        let (recipes, problems) = recipe::read_file(
            r#"{"recipes": [
              {"sourceIDPrefix": "com.example.inputmethod", "strategy": "kanaThenSelect", "delayMs": 80},
              {"sourceIDPrefix": "com.example.other", "strategy": "teleport"},
              {"sourceIDPrefix": " ", "strategy": "select"},
              "nonsense"
            ]}"#,
        );
        assert_eq!(recipes, [recipe("com.example.inputmethod", Strategy::KanaThenSelect, Some(80))]);
        assert_eq!(problems, [RecipeProblem::UnknownShape(2), RecipeProblem::EmptyPrefix(3), RecipeProblem::UnknownShape(4)]);

        assert_eq!(recipe::read_file("not json"), (vec![], vec![RecipeProblem::InvalidFile]));
    }
}
