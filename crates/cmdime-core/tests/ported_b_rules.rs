//! App Rules and Program Rules, ported from the Swift tests of the same names: one module per Swift
//! suite, one test per Swift test.

use cmdime_core::json::{self, Json};
use cmdime_core::memory::{Activation, Moment, Restore, Tracker};
use cmdime_core::model::{CURRENT_VERSION, Config, SlotId};
use cmdime_core::rules::RuleTarget::KeepAsIs;
use cmdime_core::rules::{self, ActivationSettings, ActivationTarget, AppRule, ProgramRule, RuleTarget};
use cmdime_core::store;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const OWN: &str = "com.shunmei.cmd-ime";
const TERMINAL: &str = "com.apple.Terminal";
const WECHAT: &str = "com.tencent.xinWeChat";
const RDP: &str = "com.microsoft.rdc.macos";
const ABC: &str = "com.apple.keylayout.ABC";
const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";

const QUIET: Moment = Moment { is_own_switch_pending: false, is_restore_pending: false, is_secure_input: false, trigger_pressed_at: None };
const OWN_PENDING: Moment = Moment { is_own_switch_pending: true, ..QUIET };
const RESTORE_PENDING: Moment = Moment { is_own_switch_pending: true, is_restore_pending: true, ..QUIET };
const SECURE: Moment = Moment { is_secure_input: true, ..QUIET };

fn slots() -> BTreeSet<SlotId> {
    slot_ids(["english", "chinese"])
}

fn slot_ids<const N: usize>(ids: [&str; N]) -> BTreeSet<SlotId> {
    ids.map(SlotId::from).into()
}

fn slot_of(source: &str) -> Option<SlotId> {
    match source {
        ABC => Some("english".into()),
        PINYIN => Some("chinese".into()),
        _ => None,
    }
}

/// A caller that does not say which slot a source belongs to.
fn no_slots(_: &str) -> Option<SlotId> {
    None
}

fn app_rules<const N: usize>(rules: [AppRule; N]) -> BTreeMap<String, AppRule> {
    rules.map(|r| (r.app.clone(), r)).into()
}

fn to_slot(slot: &str) -> RuleTarget {
    RuleTarget::Slot(slot.into())
}

fn slot_target(slot: &str) -> ActivationTarget {
    ActivationTarget::Slot(slot.into())
}

fn source_target(source: &str) -> ActivationTarget {
    ActivationTarget::Source(source.into())
}

fn read_config(file: &str) -> Config {
    Config::read(&json::parse(file).unwrap()).unwrap()
}

fn saved_and_reloaded(config: &Config) -> Config {
    let (read, unread_bindings) = store::read(json::pretty(&config.write()).as_bytes()).unwrap();
    assert_eq!(unread_bindings, 0, "every binding written reads back");
    read
}

fn select(source: &str) -> Restore {
    Restore::Select(source.into())
}

fn select_slot(slot: &str) -> Restore {
    Restore::SelectSlot(slot.into())
}

fn put_back(source: &str) -> Restore {
    Restore::PutBack(source.into())
}

fn to(app: &str) -> Activation {
    Activation { app: app.into(), is_regular: true, actual: None, surface: None, panel_changed_after: None }
}

fn tracker(front: &str, settings: ActivationSettings) -> Tracker {
    Tracker::new(Some(OWN.into()), Some(front.into()), None, 0, settings)
}

fn remembered<'a>(tracker: &'a Tracker, app: &str) -> Option<&'a str> {
    tracker.remembered().get(app).map(String::as_str)
}

mod app_activation_settings_tests {
    use super::*;

    #[test]
    fn rule_beats_memory() {
        let settings = ActivationSettings {
            remembers_per_app: true,
            rules: app_rules([AppRule::new(TERMINAL, to_slot("english"))]),
            slots: slots(),
            ..Default::default()
        };

        assert_eq!(settings.target(TERMINAL, Some(PINYIN)), slot_target("english"));
        assert!(!settings.uses_memory(TERMINAL));
    }

    #[test]
    fn remember_instead_override() {
        let settings = ActivationSettings {
            remembers_per_app: false,
            rules: app_rules([AppRule::new(WECHAT, to_slot("chinese")).remembering_instead()]),
            slots: slots(),
            ..Default::default()
        };

        assert!(settings.uses_memory(WECHAT));
        assert_eq!(settings.target(WECHAT, Some(ABC)), source_target(ABC));
        assert_eq!(settings.target(WECHAT, None), slot_target("chinese"));
    }

    #[test]
    fn keep_as_is() {
        let settings = ActivationSettings {
            remembers_per_app: true,
            rules: app_rules([AppRule::new(RDP, KeepAsIs).remembering_instead()]),
            default_slot: Some("english".into()),
            slots: slots(),
            ..Default::default()
        };

        assert_eq!(settings.target(RDP, Some(PINYIN)), ActivationTarget::None);
        assert!(!settings.uses_memory(RDP));
    }

    #[test]
    fn deleted_slot_is_inert() {
        let settings = ActivationSettings {
            rules: app_rules([AppRule::new(TERMINAL, to_slot("korean"))]),
            default_slot: Some("korean".into()),
            slots: slots(),
            ..Default::default()
        };

        assert_eq!(settings.target(TERMINAL, None), ActivationTarget::None);
        assert_eq!(settings.target(WECHAT, None), ActivationTarget::None);
    }

    #[test]
    fn default_slot() {
        let settings =
            ActivationSettings { remembers_per_app: true, default_slot: Some("english".into()), slots: slots(), ..Default::default() };

        assert_eq!(settings.target(WECHAT, None), slot_target("english"));
        assert_eq!(settings.target(WECHAT, Some(PINYIN)), source_target(PINYIN));
    }

    #[test]
    fn anything_on() {
        assert!(!ActivationSettings::default().is_anything_on());
        assert!(ActivationSettings { restores_after_password: true, ..Default::default() }.is_anything_on());
        assert!(ActivationSettings { rules: app_rules([AppRule::new(RDP, KeepAsIs)]), ..Default::default() }.is_anything_on());
    }
}

mod app_rule_config_tests {
    use super::*;

    fn apps(config: &Config) -> Vec<&str> {
        config.app_rules.iter().map(|r| r.app.as_str()).collect()
    }

    #[test]
    fn missing_keys_decode_defaults() {
        let config = read_config(r#"{"version": 3, "bindings": [], "inputSources": {}}"#);

        assert!(config.app_rules.is_empty());
        assert_eq!(config.default_slot, None);
        assert!(config.restores_after_password);
    }

    #[test]
    fn round_trip() {
        let config = Config {
            app_rules: vec![
                AppRule { name: Some("Terminal".into()), ..AppRule::new(TERMINAL, to_slot("english")) },
                AppRule::new(RDP, KeepAsIs),
                AppRule::new(WECHAT, to_slot("chinese")).remembering_instead(),
            ],
            default_slot: Some("english".into()),
            restores_after_password: false,
            ..Config::default()
        };

        let decoded = saved_and_reloaded(&config);

        assert_eq!(decoded.app_rules, config.app_rules);
        assert_eq!(decoded.default_slot, Some("english".into()));
        assert!(!decoded.restores_after_password);
    }

    #[test]
    fn unreadable_rule_is_dropped() {
        let config = read_config(
            r#"{"version": 3, "bindings": [], "inputSources": {},
            "appRules": [{"app": "a", "kind": "website"}, {"app": "b", "kind": "keepAsIs"}]}"#,
        );

        assert_eq!(config.app_rules, [AppRule::new("b", KeepAsIs)]);
    }

    #[test]
    fn setting_replaces() {
        let config = Config { app_rules: vec![AppRule::new(TERMINAL, KeepAsIs), AppRule::new(RDP, KeepAsIs)], ..Config::default() };

        let next = config.setting_app_rule(AppRule::new(TERMINAL, to_slot("english")));

        assert_eq!(apps(&next), [TERMINAL, RDP]);
        assert_eq!(next.app_rule(TERMINAL).map(|r| &r.target), Some(&to_slot("english")));
        assert_eq!(apps(&next.removing_app_rule(TERMINAL)), [RDP]);
    }
}

mod app_rule_tracker_tests {
    use super::*;

    /// WeChat is left with Pinyin; Terminal has a Chinese rule; the user taps English in Terminal and the
    /// trigger is confirmed before Terminal's activation notice is handled.
    fn tracker_after_early_trigger() -> Tracker {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings {
                remembers_per_app: true,
                rules: app_rules([AppRule::new(TERMINAL, to_slot("chinese"))]),
                slots: slots(),
                ..Default::default()
            },
        );
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.trigger_confirmed(ABC, Some(TERMINAL), true, None, OWN_PENDING, 0.0);
        tracker
    }

    #[test]
    fn rule_selects_slot() {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings { rules: app_rules([AppRule::new(TERMINAL, to_slot("english"))]), slots: slots(), ..Default::default() },
        );

        assert_eq!(tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &slot_of), select_slot("english"));
        tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &slot_of);
        assert_eq!(tracker.app_activated(&to(TERMINAL), Some(ABC), QUIET, &slot_of), Restore::None);
    }

    #[test]
    fn ruled_apps_are_not_recorded() {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings {
                remembers_per_app: true,
                rules: app_rules([AppRule::new(RDP, KeepAsIs)]),
                slots: slots(),
                ..Default::default()
            },
        );
        tracker.app_activated(&to(RDP), Some(PINYIN), QUIET, &no_slots);

        tracker.source_changed(ABC, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(ABC), QUIET, &no_slots);

        assert_eq!(remembered(&tracker, RDP), None);
        assert_eq!(*tracker.remembered(), BTreeMap::from([(WECHAT.into(), PINYIN.into())]));
    }

    #[test]
    fn settings_and_forget() {
        let mut tracker = tracker(WECHAT, ActivationSettings { remembers_per_app: true, slots: slots(), ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);
        tracker.app_activated(&to(RDP), Some(ABC), QUIET, &no_slots);

        tracker.update(
            ActivationSettings {
                remembers_per_app: true,
                rules: app_rules([AppRule::new(WECHAT, KeepAsIs)]),
                slots: slots(),
                ..Default::default()
            },
            QUIET,
        );
        tracker.forget(TERMINAL);

        assert!(tracker.remembered().is_empty());
    }

    #[test]
    fn trigger_in_flight_blocks_automatic_switches() {
        let trigger = OWN_PENDING;
        let mut ruled = tracker(
            WECHAT,
            ActivationSettings { rules: app_rules([AppRule::new(TERMINAL, to_slot("english"))]), slots: slots(), ..Default::default() },
        );
        let mut defaulted =
            tracker(WECHAT, ActivationSettings { default_slot: Some("chinese".into()), slots: slots(), ..Default::default() });
        let mut remembering = tracker(WECHAT, ActivationSettings { remembers_per_app: true, slots: slots(), ..Default::default() });
        remembering.source_changed(PINYIN, QUIET, 0.0);
        remembering.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &no_slots);
        remembering.source_changed(ABC, QUIET, 0.0);
        remembering.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots);

        assert_eq!(ruled.app_activated(&to(TERMINAL), Some(PINYIN), trigger, &slot_of), Restore::None);
        assert_eq!(defaulted.app_activated(&to(TERMINAL), Some(ABC), trigger, &slot_of), Restore::None);
        assert_eq!(remembering.app_activated(&to(TERMINAL), Some(PINYIN), trigger, &no_slots), Restore::None);
        assert_eq!(ruled.front(), Some(TERMINAL));
    }

    #[test]
    fn trigger_in_flight_is_not_recorded() {
        let mut tracker = tracker(WECHAT, ActivationSettings { remembers_per_app: true, slots: slots(), ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);

        let trigger = OWN_PENDING;
        tracker.app_activated(&to(TERMINAL), Some(ABC), trigger, &no_slots);

        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn activation_before_trigger_still_switches() {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings { rules: app_rules([AppRule::new(TERMINAL, to_slot("english"))]), slots: slots(), ..Default::default() },
        );

        // The monitor then retires this switch when the trigger arrives
        // (EventTapMonitorTests.testTriggerSupersedesAPendingSourceSwitch).
        assert_eq!(tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &slot_of), select_slot("english"));
    }

    #[test]
    fn trigger_confirmed_before_late_activation() {
        let mut tracker = tracker_after_early_trigger();

        assert_eq!(tracker.app_activated(&to(TERMINAL), Some(ABC), QUIET, &slot_of), Restore::None);
        assert_eq!(tracker.front(), Some(TERMINAL));
        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn stale_activation_of_another_app_is_ignored() {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings {
                remembers_per_app: true,
                rules: app_rules([AppRule::new(TERMINAL, to_slot("chinese")), AppRule::new(RDP, to_slot("chinese"))]),
                slots: slots(),
                ..Default::default()
            },
        );
        tracker.source_changed(PINYIN, QUIET, 0.0);
        // In front: wechat -> rdp -> terminal; neither notice handled yet. The trigger is confirmed in terminal.
        let confirming = OWN_PENDING;
        tracker.trigger_confirmed(ABC, Some(TERMINAL), true, None, confirming, 0.0);

        let stale_rdp = tracker.app_activated(&Activation { actual: Some(TERMINAL.into()), ..to(RDP) }, Some(ABC), QUIET, &slot_of);
        let late_terminal =
            tracker.app_activated(&Activation { actual: Some(TERMINAL.into()), ..to(TERMINAL) }, Some(ABC), QUIET, &slot_of);

        assert_eq!(stale_rdp, Restore::None);
        assert_eq!(late_terminal, Restore::None);
        assert_eq!(tracker.front(), Some(TERMINAL));
        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn late_notices_reconcile_to_the_app_underneath() {
        let mut tracker = tracker(WECHAT, ActivationSettings { remembers_per_app: true, slots: slots(), ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);
        // In front: wechat -> rdp -> a system alert over rdp; both notices handled while rdp owns the menu bar.
        tracker.app_activated(&Activation { actual: Some(RDP.into()), ..to(RDP) }, Some(PINYIN), QUIET, &slot_of);
        tracker.app_activated(
            &Activation { actual: Some(RDP.into()), ..to("com.apple.UserNotificationCenter") },
            Some(PINYIN),
            QUIET,
            &slot_of,
        );
        tracker.source_changed(ABC, QUIET, 0.0);
        tracker.app_activated(&Activation { actual: Some(WECHAT.into()), ..to(WECHAT) }, Some(ABC), QUIET, &slot_of);

        assert_eq!(remembered(&tracker, RDP), Some(ABC));
        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn unseen_round_trip_is_not_a_return() {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings { rules: app_rules([AppRule::new(WECHAT, to_slot("chinese"))]), slots: slots(), ..Default::default() },
        );
        // wechat -> rdp -> wechat, both notices handled once wechat is back in front.
        let stale_rdp = tracker.app_activated(&Activation { actual: Some(WECHAT.into()), ..to(RDP) }, Some(ABC), QUIET, &slot_of);
        let late_wechat = tracker.app_activated(&Activation { actual: Some(WECHAT.into()), ..to(WECHAT) }, Some(ABC), QUIET, &slot_of);

        assert_eq!(stale_rdp, Restore::None);
        assert_eq!(late_wechat, Restore::None);
        assert_eq!(tracker.front(), Some(WECHAT));
    }

    #[test]
    fn next_activation_after_early_trigger_restores() {
        let mut tracker = tracker_after_early_trigger();
        tracker.app_activated(&to(TERMINAL), Some(ABC), QUIET, &slot_of);

        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &slot_of), select(PINYIN));
    }

    #[test]
    fn pending_rule_switch_is_put_back() {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings { rules: app_rules([AppRule::new(TERMINAL, to_slot("english"))]), slots: slots(), ..Default::default() },
        );
        tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &slot_of);

        let pending = RESTORE_PENDING;
        assert_eq!(tracker.app_activated(&to(WECHAT), Some(PINYIN), pending, &slot_of), put_back(PINYIN));
    }
}

mod password_field_put_back_tests {
    use super::*;

    fn tracker_in_wechat_typing_pinyin(put_back: bool) -> Tracker {
        let mut tracker = tracker(WECHAT, ActivationSettings { restores_after_password: put_back, ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker
    }

    #[test]
    fn puts_back_the_replaced_source() {
        let mut tracker = tracker_in_wechat_typing_pinyin(true);

        tracker.source_changed(ABC, SECURE, 0.0);
        tracker.source_changed(ABC, SECURE, 0.0);

        assert!(tracker.awaits_secure_input_end());
        assert_eq!(tracker.secure_input_ended(Some(ABC), QUIET, &no_slots), select(PINYIN));
        assert!(!tracker.awaits_secure_input_end());
    }

    #[test]
    fn user_choice_wins() {
        let mut tracker = tracker_in_wechat_typing_pinyin(true);
        tracker.source_changed(ABC, SECURE, 0.0);

        assert_eq!(tracker.secure_input_ended(Some("com.apple.keylayout.US"), QUIET, &no_slots), Restore::None);
    }

    #[test]
    fn setting_off() {
        let mut tracker = tracker_in_wechat_typing_pinyin(false);
        tracker.source_changed(ABC, SECURE, 0.0);

        assert!(!tracker.awaits_secure_input_end());
        assert_eq!(tracker.secure_input_ended(Some(ABC), QUIET, &no_slots), Restore::None);
    }

    #[test]
    fn keep_as_is_app_is_left_alone() {
        let mut tracker = tracker(
            RDP,
            ActivationSettings { rules: app_rules([AppRule::new(RDP, KeepAsIs)]), restores_after_password: true, ..Default::default() },
        );
        tracker.source_changed(PINYIN, QUIET, 0.0);

        tracker.source_changed(ABC, SECURE, 0.0);

        assert!(!tracker.awaits_secure_input_end());
        assert_eq!(tracker.secure_input_ended(Some(ABC), QUIET, &no_slots), Restore::None);
    }

    #[test]
    fn app_switch_drops() {
        let mut tracker = tracker_in_wechat_typing_pinyin(true);
        tracker.source_changed(ABC, SECURE, 0.0);

        tracker.app_activated(&to(TERMINAL), Some(ABC), QUIET, &no_slots);

        assert!(!tracker.awaits_secure_input_end());
    }

    #[test]
    fn already_ascii() {
        let mut tracker = tracker_in_wechat_typing_pinyin(true);
        tracker.source_changed(ABC, QUIET, 0.0);

        tracker.source_changed(ABC, SECURE, 0.0);

        assert!(!tracker.awaits_secure_input_end());
    }
}

mod program_rule_coding_tests {
    use super::*;

    fn program_config(rules: &str, paused: &str) -> Config {
        read_config(&format!(r#"{{"version":3,"bindings":[],"inputSources":{{}},"programRules":{rules},"programRulesPaused":{paused}}}"#))
    }

    #[test]
    fn config_preserves_program_keys() {
        let config = program_config(r#"[{"name":"claude","kind":"slot","slot":"chinese"}]"#, "true");
        let object = config.write();
        assert_eq!(object["programRules"][0]["name"], "claude");
        assert_eq!(object["programRulesPaused"], true);
    }

    #[test]
    fn rule_round_trip() {
        let rules = vec![ProgramRule::new("claude", to_slot("chinese")), ProgramRule::new("vim", KeepAsIs)];
        let written = json::parse(&json::pretty(&rules.write())).unwrap();
        assert_eq!(Vec::<ProgramRule>::read(&written).unwrap(), rules);
        assert_eq!(
            written,
            json!([
                { "name": "claude", "kind": "slot", "slot": "chinese" },
                { "name": "vim", "kind": "keep" },
            ])
        );
    }

    #[test]
    fn drops_only_unreadable_rules() {
        let config = program_config(
            r#"[{"name":"claude","kind":"slot","slot":"chinese"},
            {"name":"future","kind":"unknown"}, {"name":"missing-slot","kind":"slot"},
            {"kind":"keep"}, {"name":12,"kind":"keep"}, null, 7, "bad",
            {"name":"vim","kind":"keep"}]"#,
            "false",
        );
        assert_eq!(config.program_rules, [ProgramRule::new("claude", to_slot("chinese")), ProgramRule::new("vim", KeepAsIs)]);
    }

    #[test]
    fn duplicate_names() {
        let config = program_config(
            r#"[{"name":"claude","kind":"keep"}, {"name":"Claude","kind":"keep"},
            {"name":"claude","kind":"slot","slot":"chinese"}]"#,
            "false",
        );
        assert_eq!(config.program_rules, [ProgramRule::new("claude", to_slot("chinese")), ProgramRule::new("Claude", KeepAsIs)]);
    }

    #[test]
    fn missing_keys() {
        for file in
            [r#"{"bindings":[],"inputSources":{}}"#, r#"{"bindings":[],"inputSources":{},"programRules":null,"programRulesPaused":null}"#]
        {
            let config = read_config(file);
            assert!(config.program_rules.is_empty(), "{file}");
            assert!(!config.program_rules_paused, "{file}");
        }
    }

    #[test]
    fn omits_defaults() {
        let config = Config::default();
        let object = config.write();
        assert_eq!(object.get("programRules"), None);
        assert_eq!(object.get("programRulesPaused"), None);
        assert_eq!(CURRENT_VERSION, 3);
        assert_eq!(config.version, 3);
    }

    #[test]
    fn baseline_bytes_unchanged() {
        // What the store wrote before Program Rules existed.
        let original = r##"{
  "appRules" : [

  ],
  "bindings" : [

  ],
  "hasCompletedSetup" : true,
  "inputSources" : {

  },
  "rememberInputSourcePerApp" : false,
  "restoreAfterPasswordField" : true,
  "showCapsLockIndicator" : false,
  "showSwitchIndicator" : true,
  "slots" : [
    {
      "id" : "english",
      "name" : "English",
      "tintHex" : "#4D8CFF"
    },
    {
      "id" : "chinese",
      "name" : "Chinese",
      "tintHex" : "#33A854"
    },
    {
      "id" : "japanese",
      "name" : "Japanese",
      "tintHex" : "#E3574A"
    }
  ],
  "switchIndicatorBehavior" : {
    "hiddenAppIDs" : [

    ],
    "showsExternalChanges" : true,
    "showsOnAppSwitch" : false
  },
  "switchIndicatorColorStyle" : "role",
  "switchIndicatorContentStyle" : "iconAndText",
  "switchIndicatorCustomColorHex" : "#2F7CF6",
  "switchIndicatorCustomRoleColorHexes" : {

  },
  "switchIndicatorScale" : 1,
  "switchIndicatorSize" : "medium",
  "switchIndicatorSizeFactor" : 1,
  "version" : 3,
  "websiteRules" : [

  ]
}"##;
        assert_eq!(json::pretty(&read_config(original).write()), original);
    }

    #[test]
    fn config_round_trip() {
        let mut config = Config::default()
            .setting_program_rule(ProgramRule::new("claude", to_slot("chinese")))
            .setting_program_rule(ProgramRule::new("vim", KeepAsIs));
        config.program_rules_paused = true;
        assert_eq!(saved_and_reloaded(&config), config);
    }
}

mod program_rule_config_tests {
    use super::*;

    fn names(config: &Config) -> Vec<&str> {
        config.program_rules.iter().map(|r| r.name.as_str()).collect()
    }

    fn target<'a>(config: &'a Config, name: &str) -> Option<&'a RuleTarget> {
        config.program_rule(name).map(|r| &r.target)
    }

    #[test]
    fn setting_replaces_by_name() {
        let config = Config::default()
            .setting_program_rule(ProgramRule::new("claude", KeepAsIs))
            .setting_program_rule(ProgramRule::new("zsh", to_slot("english")));
        let next = config.clone().setting_program_rule(ProgramRule::new("claude", to_slot("chinese")));
        assert_eq!(names(&next), ["claude", "zsh"]);
        assert_eq!(target(&next, "claude"), Some(&to_slot("chinese")));
        assert_eq!(target(&config, "claude"), Some(&KeepAsIs));
    }

    #[test]
    fn setting_appends() {
        let config = Config::default()
            .setting_program_rule(ProgramRule::new("claude", KeepAsIs))
            .setting_program_rule(ProgramRule::new("Claude", to_slot("chinese")));
        assert_eq!(names(&config), ["claude", "Claude"]);
    }

    #[test]
    fn removing_exact_name() {
        let config = Config::default()
            .setting_program_rule(ProgramRule::new("claude", KeepAsIs))
            .setting_program_rule(ProgramRule::new("Claude", to_slot("chinese")));
        assert_eq!(names(&config.clone().removing_program_rule("claude")), ["Claude"]);
        assert_eq!(config.clone().removing_program_rule("missing"), config);
        assert_eq!(config.program_rule("CLAUDE"), None);
    }

    #[test]
    fn setting_paused() {
        let config = Config::default().setting_program_rule(ProgramRule::new("claude", to_slot("chinese")));
        let with_pause = |config: &Config, is_paused: bool| {
            let mut file = config.write();
            file["programRulesPaused"] = is_paused.into();
            Config::read(&file).unwrap()
        };
        let paused = with_pause(&config, true);
        assert!(paused.program_rules_paused);
        assert_eq!(paused.program_rules, config.program_rules);
        assert_eq!(with_pause(&paused, false), config);
    }
}

mod program_name_tests {
    use super::*;

    #[test]
    fn trims_and_keeps_case() {
        assert_eq!(rules::program_name(" \tClaude\n").as_deref(), Some("Claude"));
        assert_eq!(rules::program_name("zsh").as_deref(), Some("zsh"));
    }

    #[test]
    fn rejects_invalid_names() {
        for input in ["", " \t\n", "/bin/zsh", "bin/zsh", "claude --help", "cl\taude", "cl\naude", "cl\u{00A0}aude"] {
            assert_eq!(rules::program_name(input), None, "{input:?}");
        }
    }

    #[test]
    fn length_boundary() {
        assert_ne!(rules::program_name(&format!(" {} ", "a".repeat(64))), None);
        assert_eq!(rules::program_name(&"a".repeat(65)), None);
    }
}

mod program_rule_matcher_tests {
    use super::*;

    #[test]
    fn exact_case_sensitive_match() {
        let rules = [ProgramRule::new("claude", to_slot("chinese"))];
        assert_eq!(rules::program_rule_for("claude", &rules), Some(&rules[0]));
        assert_eq!(rules::program_rule_for("Claude", &rules), None);
        assert_eq!(rules::program_rule_for("claude-code", &rules), None);
        assert_eq!(rules::program_rule_for("/bin/claude", &rules), None);
        assert_eq!(rules::program_rule_for("claude", &[]), None);
    }
}

mod program_activation_settings_tests {
    use super::*;

    /// What every program name with a rule resolves to.
    fn program_targets(settings: &ActivationSettings) -> BTreeMap<&str, &RuleTarget> {
        settings.program_rules.iter().map(|r| (r.name.as_str(), settings.program_rule_target(&r.name).unwrap())).collect()
    }

    #[test]
    fn settings_from_config() {
        let config =
            Config { program_rules_paused: true, ..Config::default() }.setting_program_rule(ProgramRule::new("claude", to_slot("chinese")));
        let settings = ActivationSettings::of(&config);
        assert_eq!(settings.program_rules, config.program_rules);
        assert!(settings.program_rules_paused);
        assert_eq!(program_targets(&settings), BTreeMap::from([("claude", &to_slot("chinese"))]));
    }

    #[test]
    fn later_target_wins() {
        let settings = ActivationSettings {
            program_rules: vec![ProgramRule::new("claude", KeepAsIs), ProgramRule::new("claude", to_slot("chinese"))],
            ..Default::default()
        };
        assert_eq!(program_targets(&settings), BTreeMap::from([("claude", &to_slot("chinese"))]));
    }

    #[test]
    fn watching_conditions() {
        let mut settings = ActivationSettings::default();
        assert!(!settings.watches_programs("terminal"));
        settings.program_rules = vec![ProgramRule::new("claude", to_slot("chinese"))];
        assert!(settings.watches_programs("terminal"));
        settings.program_rules_paused = true;
        assert!(!settings.watches_programs("terminal"));
        settings.program_rules_paused = false;
        settings.rules.insert("terminal".into(), AppRule::new("terminal", KeepAsIs));
        assert!(!settings.watches_programs("terminal"));
        assert!(settings.watches_programs("other-terminal"));
        settings.rules.insert("terminal".into(), AppRule::new("terminal", to_slot("english")));
        assert!(settings.watches_programs("terminal"));
    }

    #[test]
    fn is_anything_on_respects_pause() {
        let mut settings = ActivationSettings::default();
        assert!(!settings.is_anything_on());
        settings.program_rules = vec![ProgramRule::new("vim", KeepAsIs)];
        assert!(settings.is_anything_on());
        settings.program_rules_paused = true;
        assert!(!settings.is_anything_on());
        settings.remembers_per_app = true;
        assert!(settings.is_anything_on());
    }

    #[test]
    fn resolves_targets() {
        let settings = ActivationSettings {
            slots: slot_ids(["chinese"]),
            program_rules: vec![
                ProgramRule::new("claude", to_slot("chinese")),
                ProgramRule::new("zsh", to_slot("english")),
                ProgramRule::new("vim", KeepAsIs),
            ],
            ..Default::default()
        };
        assert_eq!(settings.program_target("claude"), Some(slot_target("chinese")));
        assert_eq!(settings.program_target("zsh"), Some(ActivationTarget::None));
        assert_eq!(settings.program_target("vim"), Some(ActivationTarget::None));
        assert_eq!(settings.program_target("Claude"), None);
        assert_eq!(settings.program_target("unknown"), None);
    }

    #[test]
    fn paused_has_no_target() {
        let settings = ActivationSettings {
            slots: slot_ids(["chinese"]),
            program_rules: vec![ProgramRule::new("claude", to_slot("chinese"))],
            program_rules_paused: true,
            ..Default::default()
        };
        assert_eq!(settings.program_target("claude"), None);
    }
}
