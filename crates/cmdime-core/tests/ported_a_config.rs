//! The settings file, ported from the Swift tests: one module per Swift suite, one test per Swift test.
//! What a test there checked of files (names of copies, bytes on disk, folders) stays with the
//! platform; here the file is the text the core reads and writes.

use cmdime_core::json::{self, Json, Unread};
use cmdime_core::matcher;
use cmdime_core::model::{Action, ActionType, Binding, CURRENT_VERSION, ColourStyle, Config, ContentStyle, Gesture, IndicatorBehaviour};
use cmdime_core::model::{InputSource, KeyTrigger, LEGACY_THEME, Modifier, PALETTE, Side, Slot, SlotId, SourcePreference};
use cmdime_core::rules::{RuleTarget, WebsiteRule};
use cmdime_core::shortcut;
use cmdime_core::store::{self, BackUp, Imported, Opened, Reloaded};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const ABC: &str = "com.apple.keylayout.ABC";
const KOTOERI: &str = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese";
const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";

fn key(text: &str) -> KeyTrigger {
    shortcut::parse(text).unwrap()
}

fn read<T: Json>(text: &str) -> json::ReadResult<T> {
    T::read(&json::parse(text)?)
}

fn config(text: &str) -> Config {
    read(text).unwrap()
}

fn round_trip(config: &Config) -> Config {
    let (read, unread_bindings) = store::read(json::pretty(&config.write()).as_bytes()).unwrap();
    assert_eq!(unread_bindings, 0, "every binding written reads back");
    read
}

/// The text a first save writes.
fn saved(config: &Config) -> String {
    store::save(config, None).0
}

/// A file that opens: its settings, the version it was migrated from and its unreadable bindings.
fn opened(text: &str) -> (Config, Option<i64>, usize) {
    match store::open(Some(text.as_bytes())) {
        Opened::Loaded { config, migrated_from, unread_bindings } => (config, migrated_from, unread_bindings),
        other => panic!("expected settings, got {other:?}"),
    }
}

fn after_setup(config: Config) -> Config {
    Config { has_completed_setup: true, ..config }
}

fn source(id: &str, name: &str, language: &str, is_selectable: bool) -> InputSource {
    InputSource { id: id.into(), name: name.into(), languages: vec![language.into()], is_selectable }
}

fn ids(slots: &[Slot]) -> Vec<&str> {
    slots.iter().map(|s| s.id.0.as_str()).collect()
}

mod config_store_tests {
    use super::*;

    // Deliberately includes obsolete UI data and cross-language preferred IDs.
    const LEGACY: &str = r##"{
  "version": 1,
  "showMenuBarIcon": false,
  "showSwitchIndicator": false,
  "switchIndicatorSize": "large",
  "switchIndicatorScale": 1.2,
  "switchIndicatorColorStyle": "custom",
  "switchIndicatorContentStyle": "textOnly",
  "switchIndicatorCustomColorHex": "#112233",
  "switchIndicatorCustomRoleColorHexes": {"chinese":"#ABCDEF"},
  "bindings": [
    {"trigger":{"kind":"oneShotModifier","keyCode":54,"keyName":"right-command","modifiers":[],"gesture":"doubleTap"},
     "action":{"type":"switchInputSource","role":"chinese"},"enabled":false},
    {"trigger":{"kind":"keyPress","keyCode":38,"keyName":"j","modifiers":["option"]},
     "action":{"type":"switchInputSource","role":"japanese"},"enabled":true},
    {"trigger":{"kind":"keyPress","keyCode":0,"keyName":"a","modifiers":[]},
     "action":{"type":"sendKey","output":{"kind":"keyPress","keyCode":11,"keyName":"b","modifiers":[]}},"enabled":true}
  ],
  "inputSources": {
    "english":{"preferredIDs":["com.apple.keylayout.ABC"],"languagePrefixes":["en"],"nameContains":["ABC"]},
    "chinese":{"preferredIDs":["com.apple.inputmethod.SCIM.ITABC","com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese","com.apple.keylayout.ABC"],"languagePrefixes":["zh"],"nameContains":["Pinyin","中文"]},
    "japanese":{"preferredIDs":["custom.missing"],"languagePrefixes":["ja"],"nameContains":["かな"]}
  }
}"##;

    #[test]
    fn default_config_contains_three_role_bindings() {
        let roles: BTreeSet<String> = Config::default().bindings.into_iter().filter_map(|b| b.action.role).map(|r| r.0).collect();
        assert_eq!(roles, ["english", "chinese", "japanese"].map(String::from).into());
    }

    #[test]
    fn config_round_trips_through_json() {
        assert_eq!(config(&saved(&Config::default())), Config::default());
    }

    #[test]
    fn legacy_config_defaults_switch_indicator_to_visible() {
        let config = config(r#"{ "version": 1, "bindings": [], "inputSources": {} }"#);
        assert!(config.shows_indicator);
        assert_eq!(config.indicator_size, Config::default().indicator_size);
        assert_eq!(config.indicator_colour_style, ColourStyle::Role);
        assert_eq!(config.indicator_content_style, ContentStyle::IconAndText);
        assert_eq!(config.indicator_custom_colour, "#2F7CF6");
        assert!(config.indicator_custom_slot_colours.is_empty());
    }

    #[test]
    fn switch_indicator_custom_role_colors_round_trip() {
        let colours = [("english", "#4D8CFF"), ("chinese", "#2FBA5A"), ("japanese", "#E9574F")];
        let mut config = Config::default();
        for (slot, colour) in colours {
            config.indicator_custom_slot_colours.insert(slot.into(), colour.into());
        }
        let loaded = round_trip(&config);
        for (slot, colour) in colours {
            assert_eq!(loaded.indicator_custom_slot_colours[slot], colour, "{slot}");
        }
    }

    #[test]
    fn one_shot_modifier_conflict_ignores_gesture() {
        let config = Config::default();
        let trigger = KeyTrigger::one_shot(54, "right-command").double_tap();
        assert_eq!(config.one_shot_conflict(&trigger, &"english".into()), Some("chinese".into()));
        let config = config.binding_slot(trigger.clone(), "chinese".into());
        assert_eq!(config.one_shot_conflict(&trigger, &"chinese".into()), None);
    }

    #[test]
    fn switch_indicator_scale_is_clamped_when_decoding() {
        let config =
            config(r#"{ "version": 1, "showSwitchIndicator": true, "switchIndicatorScale": 99, "bindings": [], "inputSources": {} }"#);
        // The legacy Scale was clamped to 1.3 before it multiplied a medium Size of 1.
        assert_eq!(config.indicator_size, 1.3);
    }

    #[test]
    fn load_or_recover_returns_default_when_file_absent() {
        let Opened::FirstRun(config) = store::open(None) else { panic!("no file is a first run") };
        assert_eq!(config, Config::default());
        assert_eq!(config.version, CURRENT_VERSION);
        assert_eq!(config.slots, Slot::legacy_defaults());
        assert_eq!(store::save(&config, None).1, None, "there is nothing to migrate");
    }

    #[test]
    fn load_or_recover_returns_saved_config() {
        assert_eq!(opened(&saved(&Config::default())), (Config::default(), None, 0));
    }

    #[test]
    fn load_or_recover_backs_up_corrupt_file_without_destroying_it() {
        let garbage = b"{ not valid json";
        let Opened::Unreadable { replacement, .. } = store::open(Some(garbage)) else { panic!("the file does not read") };
        assert_eq!(replacement, after_setup(Config::default()));
        assert_eq!(config(&saved(&replacement)), after_setup(Config::default()));
    }

    #[test]
    fn load_or_recover_creates_a_unique_backup_each_time() {
        for text in ["{ first", "{ second"] {
            assert!(matches!(store::open(Some(text.as_bytes())), Opened::Unreadable { .. }), "{text}");
        }
    }

    #[test]
    fn real_legacy_shape_decodes_without_changing_version_or_preferences() {
        let config = config(LEGACY);
        assert_eq!(config.version, 1);
        assert_eq!(config.slots, Slot::legacy_defaults());
        assert_eq!(ids(&config.slots), ["english", "chinese", "japanese"]);
        assert_eq!(config.preference(&"chinese".into()).preferred_ids, [PINYIN, KOTOERI, ABC]);
        assert_eq!(config.bindings.len(), 3);
        assert!(!config.bindings[0].enabled);
        assert_eq!(config.bindings[0].trigger.gesture, Gesture::DoubleTap);
        assert_eq!(config.bindings[2].action.kind, ActionType::SendKey);
        assert!(!config.shows_indicator);
        assert!((config.indicator_size - 1.22 * 1.2).abs() <= 0.0001, "{}", config.indicator_size);
        assert_eq!(config.indicator_custom_slot_colours, [("chinese".to_owned(), "#ABCDEF".to_owned())].into());

        let before: Value = serde_json::from_str(LEGACY).unwrap();
        assert_eq!(before["inputSources"], config.write()["inputSources"]);
        assert_eq!(config.preference(&"chinese".into()).fallback_language, None);
    }

    #[test]
    fn the_two_old_size_controls_fold_into_the_size_they_were_drawing() {
        // small times the switcher's floor scale: what the slider bottomed out at, where it read 110 %
        // because the number was a scale, not a size.
        let config = config(
            r#"{ "version": 2, "switchIndicatorSize": "small", "switchIndicatorScale": 1.0975609756097562,
                 "bindings": [], "inputSources": {} }"#,
        );
        assert!((config.indicator_size - 0.90).abs() <= 0.0001, "{}", config.indicator_size);
    }

    #[test]
    fn the_size_is_also_written_as_the_old_pair_so_older_builds_draw_it_the_same() {
        let written = Config { indicator_size: 0.75, ..Config::default() }.write();
        assert_eq!(written["switchIndicatorSizeFactor"].as_f64(), Some(0.75));
        // An older build multiplies these two; medium is 1, so it reaches the same size.
        assert_eq!(written["switchIndicatorSize"], "medium");
        assert_eq!(written["switchIndicatorScale"].as_f64(), Some(0.75));
    }

    #[test]
    fn load_migration_preserves_original_bytes_and_all_legacy_settings() {
        // The retired custom colour style: its per-slot colour moves into the slot tint.
        let expected = Config {
            version: CURRENT_VERSION,
            // The file predates the default theme changing, so it is pinned to the one it was showing.
            indicator_theme: Some(LEGACY_THEME.into()),
            indicator_colour_style: ColourStyle::Role,
            indicator_custom_slot_colours: Default::default(),
            ..config(LEGACY).tinting_slot(&"chinese".into(), "#ABCDEF").unwrap()
        };
        assert_eq!(opened(LEGACY), (expected, Some(1), 0));
        assert!(store::is_from_before_slots(LEGACY.as_bytes()));
        assert_eq!(config(LEGACY).version, 1);
    }

    #[test]
    fn current_version_without_slots_still_needs_backup_but_does_not_report_old_version() {
        let file = LEGACY.replace("\"version\": 1", &format!("\"version\": {CURRENT_VERSION}"));
        let (config, migrated_from, _) = opened(&file);
        assert_eq!(migrated_from, None);
        assert_eq!(ids(&config.slots), ["english", "chinese", "japanese"]);
        assert_eq!(config.slots.iter().map(|s| s.tint.as_str()).collect::<Vec<_>>(), ["#4D8CFF", "#ABCDEF", "#E3574A"]);
        assert!(store::is_from_before_slots(file.as_bytes()));
        assert_eq!(store::save(&config, Some(file.as_bytes())).1, Some(BackUp::BeforeSlots));
    }

    #[test]
    fn save_copies_every_legacy_state_to_independent_backup() {
        let (config, _, _) = opened(LEGACY);
        let (first, backup) = store::save(&config, Some(LEGACY.as_bytes()));
        assert_eq!(backup, Some(BackUp::BeforeSlots));
        assert!(!store::is_from_before_slots(first.as_bytes()));
        // An old build drops the slots again: that file needs its own copy.
        let second_legacy = r#"{"version":2,"bindings":[],"inputSources":{}}"#;
        let (second, backup) = store::save(&config, Some(second_legacy.as_bytes()));
        assert_eq!(backup, Some(BackUp::BeforeSlots));
        assert_eq!(super::config(&second), config);
        assert_eq!(store::save(&config, Some(second.as_bytes())).1, None);
    }

    #[test]
    fn empty_existing_migration_backup_does_not_skip_fresh_backup() {
        assert_eq!(store::save(&opened(LEGACY).0, Some(LEGACY.as_bytes())).1, Some(BackUp::BeforeSlots));
    }

    #[test]
    fn identical_legacy_bytes_still_get_independent_migration_backup() {
        let (config, _, _) = opened(LEGACY);
        for save in ["first", "second"] {
            assert_eq!(store::save(&config, Some(LEGACY.as_bytes())).1, Some(BackUp::BeforeSlots), "{save} save");
        }
    }

    #[test]
    fn save_version_two_creates_no_migration_backup() {
        let (text, backup) = store::save(&Config::default(), None);
        assert_eq!(backup, None);
        assert_eq!(store::save(&Config::default(), Some(text.as_bytes())).1, None);
    }

    #[test]
    fn version_two_round_trip_preserves_slot_order_names_tints_and_raw_role_strings() {
        let slots = vec![Slot::new("korean", "My Korean", "#123456"), Slot::new("english", "Work", "#FEDCBA")];
        let bindings = vec![Binding::new(KeyTrigger::one_shot(54, "right-command"), Action::switch("korean".into()))];
        let mut config = Config { slots, bindings, ..Config::default() };
        let korean =
            SourcePreference { preferred_ids: vec!["korean.source".into()], fallback_language: Some("ko".into()), ..Default::default() };
        config.input_sources.insert("korean".into(), korean);
        let (text, _) = store::save(&config, None);
        assert_eq!(super::config(&text), config);
        let (text, backup) = store::save(&config, Some(text.as_bytes()));
        assert_eq!(backup, None);
        assert!(!store::is_from_before_slots(text.as_bytes()));
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["bindings"][0]["action"]["role"], "korean");
        assert_eq!(written["inputSources"]["english"].get("fallbackLanguage"), None);
        assert_eq!(written["inputSources"]["korean"]["fallbackLanguage"], "ko");
    }

    fn reset_sources() -> Vec<InputSource> {
        vec![source("korean.source", "Korean", "ko", true)]
    }

    #[test]
    fn reset_backs_up_legacy_bytes_before_migration_and_saves_detected_slots_with_global_settings() {
        let (config, _, _) = opened(LEGACY);
        let result = config.rebuilding_slots(&reset_sources());
        let (text, backup) = store::save(&result, Some(LEGACY.as_bytes()));
        assert_eq!(backup, Some(BackUp::BeforeSlots));
        assert_eq!(super::config(&text), result);
        let detected = Config::detected(&reset_sources());
        assert_eq!(result.slots, detected.slots);
        assert_eq!(result.bindings, detected.bindings);
        assert_eq!(result.input_sources, detected.input_sources);
        assert!(result.indicator_custom_slot_colours.is_empty());
        assert_eq!(result.shows_indicator, config.shows_indicator);
        assert_eq!(result.indicator_size, config.indicator_size);
        assert_eq!(result.indicator_colour_style, config.indicator_colour_style);
        assert_eq!(result.indicator_content_style, config.indicator_content_style);
        assert_eq!(result.indicator_custom_colour, config.indicator_custom_colour);
    }

    #[test]
    fn repeated_resets_preserve_every_pre_reset_file() {
        let first = Config::default().rebuilding_slots(&reset_sources());
        assert_ne!(saved(&Config::default()), saved(&first));
    }

    #[test]
    fn reset_backup_directory_failure_leaves_disk_and_input_config_untouched() {
        let (config, _, _) = opened(LEGACY);
        assert_ne!(config.rebuilding_slots(&reset_sources()), config);
    }

    #[test]
    fn reset_without_existing_file_creates_no_backup() {
        let result = Config::default().rebuilding_slots(&reset_sources());
        assert_eq!(result, Config::detected(&reset_sources()));
        let (text, backup) = store::save(&result, None);
        assert_eq!(backup, None);
        assert_eq!(config(&text), result);
    }

    #[test]
    fn upsert_switch_binding_replaces_existing_role_binding() {
        let trigger = KeyTrigger::one_shot(58, "left-option");
        let config = Config::default().binding_slot(trigger.clone(), "japanese".into());
        let japanese: Vec<&KeyTrigger> = config.bindings.iter().filter(|b| b.switches_to(&"japanese".into())).map(|b| &b.trigger).collect();
        assert_eq!(japanese, [&trigger]);
    }

    fn preferring(mut config: Config, slot: &str, ids: &[&str]) -> Config {
        config.input_sources.get_mut(slot).unwrap().preferred_ids = ids.iter().map(|id| (*id).to_owned()).collect();
        config
    }

    #[test]
    fn sanitize_preferred_ids_removes_cross_role_selectable_sources() {
        let config = preferring(Config::default(), "english", &[ABC, KOTOERI, "custom.missing"]);
        let config = preferring(config, "chinese", &[PINYIN, KOTOERI, ABC, "com.apple.inputmethod.SCIM"]);
        let config = config.sanitizing_preferred_ids(&[
            source(ABC, "ABC", "en", true),
            source(KOTOERI, "Hiragana", "ja", true),
            source(PINYIN, "Pinyin - Simplified", "zh-Hans", true),
            source("com.apple.inputmethod.SCIM", "Chinese, Simplified", "zh-Hans", false),
        ]);
        assert_eq!(config.preference(&"english".into()).preferred_ids, [ABC, "custom.missing"]);
        assert_eq!(config.preference(&"chinese".into()).preferred_ids, [PINYIN, "com.apple.inputmethod.SCIM"]);
    }

    #[test]
    fn sanitize_preferred_ids_prevents_cross_role_best_match_when_primary_is_missing() {
        let sources = [source(ABC, "ABC", "en", true), source(KOTOERI, "Hiragana", "ja", true)];
        let config = preferring(Config::default(), "chinese", &[KOTOERI, ABC]).sanitizing_preferred_ids(&sources);
        assert_eq!(matcher::best(&"chinese".into(), &sources, &config), None);
    }
}

mod config_reload_tests {
    use super::*;

    const HALF_WRITTEN: &[u8] = br#"{"version": 3, "bind"#;

    #[test]
    fn own_write_is_unchanged() {
        let sources = [source(ABC, "ABC", "en", true), source(PINYIN, "Pinyin", "zh-Hans", true)];
        for (name, config) in [("default", Config::default()), ("detected", after_setup(Config::detected(&sources)))] {
            assert_eq!(store::reload(Some(saved(&config).as_bytes()), &config), Reloaded::Unchanged, "{name}");
        }
    }

    #[test]
    fn own_write_after_unreadable_binding_is_unchanged() {
        let mut applied = Config::default();
        applied.kept.bindings.0.push(Unread { after: 0, value: json!({ "action": { "type": "future" } }) });
        assert_eq!(store::reload(Some(saved(&applied).as_bytes()), &applied), Reloaded::Unchanged);
        assert_eq!(store::reload(Some(saved(&Config::default()).as_bytes()), &applied), Reloaded::Unchanged, "nothing unread on disk");
    }

    #[test]
    fn external_edit_applies() {
        let edited = Config { remembers_per_app: true, ..Config::default() };
        let decision = store::reload(Some(saved(&edited).as_bytes()), &Config::default());
        assert_eq!(decision, Reloaded::Apply { config: edited, unread_bindings: 0 });
    }

    #[test]
    fn half_written_file_is_unreadable() {
        let decision = store::reload(Some(HALF_WRITTEN), &Config::default());
        assert!(matches!(decision, Reloaded::Unreadable(_)), "{decision:?}");
    }

    #[test]
    fn missing_file_is_unchanged() {
        assert_eq!(store::reload(None, &Config::default()), Reloaded::Unchanged);
    }

    #[test]
    fn older_file_is_migrated() {
        let file = r#"{"version": 2, "bindings": [], "inputSources": {}}"#;
        let expected = config(file).migrated();
        let decision = store::reload(Some(file.as_bytes()), &Config::default());
        assert_eq!(decision, Reloaded::Apply { config: expected.clone(), unread_bindings: 0 });
        assert_eq!(store::reload(Some(file.as_bytes()), &expected), Reloaded::Unchanged);
    }

    #[test]
    fn save_keeps_unreadable_file() {
        let (text, backup) = store::save(&Config::default(), Some(HALF_WRITTEN));
        assert_eq!(backup, Some(BackUp::Unreadable));
        assert_eq!(config(&text), Config::default());
    }

    #[test]
    fn save_over_readable_file_makes_no_copy() {
        let text = saved(&Config::default());
        assert_eq!(store::save(&Config::default(), Some(text.as_bytes())).1, None);
    }
}

/// A file written by a newer build must not cost an older one everything: it costs one binding, not
/// the file.
mod config_survives_unknown_binding_tests {
    use super::*;

    fn with_trigger(trigger: &str) -> (Config, usize) {
        let file = format!(
            r#"{{"version":2,"bindings":[
              {{"trigger":{trigger},"action":{{"type":"switchInputSource","role":"japanese"}},"enabled":true}}
            ],"inputSources":{{}}}}"#
        );
        store::read(file.as_bytes()).unwrap()
    }

    #[test]
    fn config_without_modifier_sides_decodes_as_either_side() {
        let (config, unread) = with_trigger(r#"{"kind":"keyPress","keyCode":38,"keyName":"j","modifiers":["option"],"gesture":"tap"}"#);
        assert_eq!(config.bindings.len(), 1);
        assert_eq!(config.bindings[0].trigger, key("option+j"));
        assert_eq!(unread, 0);
    }

    #[test]
    fn empty_modifier_sides_are_omitted_without_changing_legacy_trigger_bytes() {
        let text = r#"{"gesture":"tap","keyCode":38,"keyName":"j","kind":"keyPress","modifiers":["shift","option"]}"#;
        assert_eq!(read::<KeyTrigger>(text).unwrap().write().to_string(), text);
    }

    #[test]
    fn modifier_sides_encode_as_raw_value_keyed_object() {
        let text = r#"{"kind":"keyPress","keyCode":38,"keyName":"j","modifiers":["option"],"modifierSides":{"option":"left"}}"#;
        let trigger: KeyTrigger = read(text).unwrap();
        let written = trigger.write();
        assert_eq!(written["modifierSides"], json!({ "option": "left" }));
        assert_eq!(KeyTrigger::read(&written).unwrap(), trigger);
    }

    #[test]
    fn unreadable_side_values_keep_binding_and_other_valid_sides() {
        for invalid in [r#""future-side""#, "42", "null", "[]", "{}"] {
            let (config, unread) = with_trigger(&format!(
                r#"{{"kind":"keyPress","keyCode":38,"keyName":"j","modifiers":["option","shift"],
                     "modifierSides":{{"option":{invalid},"shift":"right"}}}}"#
            ));
            assert_eq!(config.bindings.len(), 1, "{invalid}");
            assert_eq!(unread, 0, "{invalid}");
            assert_eq!(config.bindings[0].trigger.display_name(), "option+right-shift+j", "{invalid}");
        }
    }

    #[test]
    fn decoding_drops_unknown_and_inapplicable_modifier_sides() {
        let trigger: KeyTrigger = read(
            r#"{"kind":"keyPress","keyCode":38,"keyName":"j","modifiers":["option","fn","capsLock"],
                "modifierSides":{"option":"right","control":"left","fn":"left","capsLock":"right","future":"left"}}"#,
        )
        .unwrap();
        assert_eq!(trigger.sides, [(Modifier::Option, Side::Right)].into());
        let one_shot: KeyTrigger = read(
            r#"{"kind":"oneShotModifier","keyCode":55,"keyName":"left-command","modifiers":["command"],
                "modifierSides":{"command":"left"}}"#,
        )
        .unwrap();
        assert!(one_shot.sides.is_empty());
    }

    #[test]
    fn unreadable_modifier_sides_container_keeps_binding() {
        for invalid in ["42", "null", "[]", r#""invalid""#] {
            let (config, unread) = with_trigger(&format!(
                r#"{{"kind":"keyPress","keyCode":38,"keyName":"j","modifiers":["option"],"modifierSides":{invalid}}}"#
            ));
            assert_eq!(config.bindings.len(), 1, "{invalid}");
            assert_eq!(unread, 0, "{invalid}");
            assert_eq!(config.bindings[0].trigger, key("option+j"), "{invalid}");
        }
    }

    const LEFT_COMMAND: &str = r#"{"trigger":{"kind":"oneShotModifier","keyCode":55,"keyName":"left-command","modifiers":[],"gesture":"tap"},
      "action":{"type":"switchInputSource","role":"english"},"enabled":true}"#;

    fn roles(config: &Config) -> Vec<Option<SlotId>> {
        config.bindings.iter().map(|b| b.action.role.clone()).collect()
    }

    /// The exact shape that lost the file: a real binding beside one naming an unknown action.
    #[test]
    fn keeps_the_bindings_it_understands_and_counts_the_rest() {
        let (config, _, unread) = opened(&format!(
            r#"{{"version":2,"bindings":[{LEFT_COMMAND},
              {{"trigger":{{"kind":"oneShotModifier","keyCode":60,"keyName":"right-shift","modifiers":[],"gesture":"tap"}},
               "action":{{"type":"summonADragon","role":"chinese"}},"enabled":true}}
            ],"inputSources":{{}}}}"#
        ));
        assert_eq!(roles(&config), [Some("english".into())]);
        assert_eq!(unread, 1);
    }

    #[test]
    fn a_config_this_build_fully_understands_is_untouched() {
        let (config, _, unread) = opened(&format!(r#"{{"version":2,"bindings":[{LEFT_COMMAND}],"inputSources":{{}}}}"#));
        assert_eq!(config.bindings.len(), 1);
        assert_eq!(unread, 0);
    }

    /// Truly unreadable bytes still go aside, but settings that read have to take their place.
    #[test]
    fn recovery_leaves_a_usable_config_on_disk() {
        let Opened::Unreadable { replacement, .. } = store::open(Some(b"this is not json at all")) else {
            panic!("the file does not read")
        };
        assert!(store::read(saved(&replacement).as_bytes()).is_ok());
    }

    /// Pinyin recovery was removed after 0.8.3. A file that still binds it loses that binding and
    /// nothing else.
    #[test]
    fn a_removed_recovery_binding_is_dropped_alone() {
        let (config, _, unread) = opened(&format!(
            r#"{{"version":2,"bindings":[{LEFT_COMMAND},
              {{"trigger":{{"kind":"keyPress","keyCode":15,"keyName":"r","modifiers":["control","option"],"gesture":"tap"}},
               "action":{{"type":"recoverPinyin","role":"chinese"}},"enabled":true}}
            ],"inputSources":{{}}}}"#
        ));
        assert_eq!(roles(&config), [Some("english".into())]);
        assert_eq!(unread, 1);
    }

    /// Writes the Peek binding exactly as this build does, renames only the action to one no build
    /// knows, and checks the older build's view: one binding lost, not the file.
    #[test]
    fn a_peek_binding_costs_an_older_build_only_that_binding() {
        let written = Config::default().replacing_peek(Some(&key("option+p")), &[]).unwrap().write().to_string();
        assert!(written.contains(r#""type":"showIndicator""#));
        let (config, _, unread) = opened(&written.replace(r#""type":"showIndicator""#, r#""type":"notInThisBuild""#));
        assert_eq!(config.bindings, Config::default().bindings);
        assert_eq!(unread, 1);
    }
}

mod partial_config_decoding_tests {
    use super::*;

    #[test]
    fn slot_with_only_id_gets_stable_name_and_palette_tint() {
        let slot: Slot = read(r#"{"id":"korean"}"#).unwrap();
        assert_eq!(slot.id.0, "korean");
        assert_eq!(slot.name, "korean");
        assert_eq!(slot.tint, cmdime_core::model::next_colour(&slot.id, &[]));
        let legacy: Slot = read(r#"{"id":"chinese"}"#).unwrap();
        assert_eq!(legacy.name, "Chinese");
        assert_eq!(legacy.tint, "#33A854");
    }

    #[test]
    fn partial_slot_keeps_explicit_name_and_tint() {
        let named: Slot = read(r#"{"id":"korean","name":"Work"}"#).unwrap();
        assert_eq!(named.name, "Work");
        assert_eq!(named.tint, PALETTE[0]);
        let tinted: Slot = read(r##"{"id":"korean","tintHex":"#123456"}"##).unwrap();
        assert_eq!(tinted.name, "korean");
        assert_eq!(tinted.tint, "#123456");
    }

    #[test]
    fn new_preference_defaults_unused_arrays_to_empty() {
        let preference: SourcePreference = read(r#"{"preferredIDs":["ko.source"],"fallbackLanguage":"ko"}"#).unwrap();
        let expected =
            SourcePreference { preferred_ids: vec!["ko.source".into()], fallback_language: Some("ko".into()), ..Default::default() };
        assert_eq!(preference, expected);
        assert_eq!(read::<SourcePreference>("{}").unwrap(), SourcePreference::default());
        let legacy: SourcePreference = read(r#"{"languagePrefixes":["zh"],"nameContains":["Pinyin"]}"#).unwrap();
        assert!(legacy.preferred_ids.is_empty());
        assert_eq!(legacy.language_prefixes, ["zh"]);
        assert_eq!(legacy.name_contains, ["Pinyin"]);
        assert_eq!(legacy.fallback_language, None);
    }

    #[test]
    fn partial_config_loads_without_recovery_or_disk_changes() {
        let (config, _, _) = opened(
            r#"{"version":2,"slots":[{"id":"korean"}],"bindings":[],"inputSources":{"korean":{"preferredIDs":["ko.source"],"fallbackLanguage":"ko"}}}"#,
        );
        assert_eq!(ids(&config.slots), ["korean"]);
        assert_eq!(config.preference(&"korean".into()).preferred_ids, ["ko.source"]);
        assert_eq!(round_trip(&config), config);
    }

    #[test]
    fn defaults_do_not_hide_missing_ids_or_invalid_field_types() {
        assert!(read::<Slot>(r#"{"name":"Missing ID"}"#).is_err());
        assert!(read::<Slot>(r#"{"id":"korean","name":3}"#).is_err());
        assert!(read::<SourcePreference>(r#"{"preferredIDs":"ko.source"}"#).is_err());
    }
}

mod migration_version_tests {
    use super::*;

    #[test]
    fn migration_raises_older_versions_and_pins_the_theme_they_were_showing() {
        for version in [1, 2, 3, 4, 42] {
            let config = Config { version, indicator_theme: None, ..Config::default() };
            let migrated = config.migrated();
            assert_eq!(migrated.version, version.max(CURRENT_VERSION));
            // No theme means the default, and the default changed: a file older than that keeps the one
            // it was showing, a current one is left alone.
            let theme = (version < CURRENT_VERSION).then(|| LEGACY_THEME.to_owned());
            assert_eq!(migrated, Config { version: version.max(CURRENT_VERSION), indicator_theme: theme, ..config }, "version {version}");
        }
    }

    #[test]
    fn loading_future_version_does_not_downgrade_or_rewrite_it() {
        let future = Config { version: CURRENT_VERSION + 1, ..Config::default() };
        let (config, migrated_from, _) = opened(&saved(&future));
        assert_eq!(config.version, CURRENT_VERSION + 1);
        assert_eq!(config, future);
        assert_eq!(migrated_from, None);
    }
}

mod indicator_migration_tests {
    use super::*;

    fn custom(colours: &[(&str, &str)]) -> Config {
        Config {
            indicator_colour_style: ColourStyle::Custom,
            indicator_custom_colour: "#123456".into(),
            indicator_custom_slot_colours: colours.iter().map(|(slot, c)| ((*slot).to_owned(), (*c).to_owned())).collect(),
            ..Config::default()
        }
    }

    fn tint<'a>(config: &'a Config, slot: &str) -> &'a str {
        &config.slot(&slot.into()).unwrap().tint
    }

    #[test]
    fn custom_colours_move_into_slot_tints() {
        let migrated = custom(&[("english", "ff8800"), ("japanese", " #0a1e5c ")]).migrated();
        assert_eq!(tint(&migrated, "english"), "#FF8800");
        assert_eq!(tint(&migrated, "japanese"), "#0A1E5C");
        assert_eq!(tint(&migrated, "chinese"), "#33A854");
        assert_eq!(migrated.indicator_colour_style, ColourStyle::Role);
        assert!(migrated.indicator_custom_slot_colours.is_empty());
        assert_eq!(migrated.indicator_custom_colour, "#123456");
    }

    #[test]
    fn missing_slots_and_invalid_hex_are_ignored() {
        let migrated = custom(&[("korean", "#FF8800"), ("english", "orange")]).migrated();
        assert_eq!(migrated.slots, Config::default().slots);
        assert_eq!(migrated.indicator_colour_style, ColourStyle::Role);
        assert!(migrated.indicator_custom_slot_colours.is_empty());
    }

    #[test]
    fn other_styles_are_left_untouched() {
        for style in [ColourStyle::Role, ColourStyle::Accent, ColourStyle::Monochrome] {
            let config = Config { indicator_colour_style: style, ..custom(&[("english", "#FF8800")]) };
            assert_eq!(config.migrated(), config, "{style:?}");
        }
    }

    #[test]
    fn migrated_config_survives_a_save_and_load_without_a_backup() {
        let file = saved(&custom(&[("english", "#FF8800")]));
        let (loaded, migrated_from, _) = opened(&file);
        assert_eq!(migrated_from, None);
        let (text, backup) = store::save(&loaded, Some(file.as_bytes()));
        assert_eq!(backup, None);

        let (reloaded, _, _) = opened(&text);
        assert_eq!(reloaded, loaded);
        assert_eq!(tint(&reloaded, "english"), "#FF8800");
        assert!(text.contains(r#""switchIndicatorColorStyle" : "role""#));
        assert!(text.contains(r#""switchIndicatorCustomRoleColorHexes" : {"#));
    }

    #[test]
    fn files_without_the_new_keys_decode_with_nil_theme_and_symbol() {
        let written = Config::default().write();
        let text = written.to_string();
        assert!(!text.contains("switchIndicatorThemeID"));
        assert!(!text.contains("symbol"));

        let decoded = Config::read(&written).unwrap();
        assert_eq!(decoded.indicator_theme, None);
        assert!(decoded.slots.iter().all(|s| s.symbol.is_none()));
        assert_eq!(decoded.version, CURRENT_VERSION);
    }

    #[test]
    fn theme_id_round_trips_even_when_unknown() {
        let config = Config { indicator_theme: Some("a-theme-that-was-deleted".into()), ..Config::default() };
        assert_eq!(round_trip(&config), config);
    }
}

mod switch_indicator_behavior_tests {
    use super::*;

    #[test]
    fn missing_key_decodes_defaults() {
        let behaviour = config(r#"{"version": 3, "bindings": [], "inputSources": {}}"#).indicator_behaviour;
        assert_eq!(behaviour, IndicatorBehaviour::default());
        assert!(behaviour.shows_external_changes);
        assert!(!behaviour.shows_on_app_switch);
        assert_eq!(behaviour.hold_seconds, None);
    }

    #[test]
    fn round_trip() {
        let indicator_behaviour = IndicatorBehaviour {
            shows_external_changes: false,
            shows_on_app_switch: true,
            hidden_apps: vec!["com.apple.Terminal".into()],
            hold_seconds: Some(2.0),
            ..Default::default()
        };
        let original = Config { indicator_behaviour, ..Config::default() };
        assert_eq!(super::round_trip(&original).indicator_behaviour, original.indicator_behaviour);
    }

    #[test]
    fn partial_object() {
        let decoded: IndicatorBehaviour = read(r#"{"showsOnAppSwitch": true}"#).unwrap();
        assert_eq!(decoded, IndicatorBehaviour { shows_on_app_switch: true, ..Default::default() });
    }

    #[test]
    fn hold_clamp() {
        for (stored, held) in [("0.01", 0.3), ("99", 10.0), ("2", 2.0)] {
            let behaviour: IndicatorBehaviour = read(&format!(r#"{{"holdSeconds": {stored}}}"#)).unwrap();
            assert_eq!(behaviour.hold_seconds, Some(held), "{stored}");
        }
    }
}

mod settings_transfer_tests {
    use super::*;

    /// Imports the file an export copied, and gives back the settings the import writes.
    fn imported(exported: &Config) -> Config {
        match store::import(saved(exported).as_bytes()) {
            Imported::Ready { config, text, .. } => {
                assert_eq!(config, super::config(&text), "the settings handed back are the ones written");
                config
            }
            other => panic!("expected settings, got {other:?}"),
        }
    }

    #[test]
    fn import_replaces_and_backs_up() {
        let exported = Config { remembers_per_app: true, ..Config::default() };
        let result = imported(&exported);
        assert!(result.remembers_per_app);
        assert_eq!(result, after_setup(exported));
    }

    #[test]
    fn website_rules_survive_transfer() {
        let website_rules = vec![
            WebsiteRule::new("example.com", RuleTarget::Slot("japanese".into())).exact(),
            WebsiteRule::new("localhost", RuleTarget::KeepAsIs),
        ];
        let exported = Config { website_rules, ..Config::default() };
        assert_eq!(imported(&exported).website_rules, exported.website_rules);
    }

    #[test]
    fn import_refuses_newer_version() {
        let newer = CURRENT_VERSION + 1;
        let file = format!(r#"{{"version": {newer}, "bindings": [], "inputSources": {{}}}}"#);
        assert_eq!(store::import(file.as_bytes()), Imported::TooNew(newer));
        let answer = cmdime_core::api::call("config.import", &json!({}), Some(file.as_bytes()));
        assert_eq!(answer["ok"], json!({ "kind": "tooNew", "version": newer, "supported": CURRENT_VERSION }));
    }

    #[test]
    fn import_refuses_bad_folders() {
        assert!(matches!(store::import(b"not json"), Imported::Unreadable(_)));
    }

    #[test]
    fn import_into_empty_settings() {
        let exported = Config { has_completed_setup: false, ..Config::default() };
        assert!(imported(&exported).has_completed_setup);
    }
}
