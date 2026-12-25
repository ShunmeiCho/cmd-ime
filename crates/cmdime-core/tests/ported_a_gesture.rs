//! Key presses, taps, chords and auto space, ported from the Swift tests: one module per Swift suite, one
//! test per Swift test. What a test there checked of timers, event monitors and the switch itself
//! stays with the platform.

use cmdime_core::auto_space::{self, AutoSpace, Before, Direction, Phase};
use cmdime_core::gesture::{self, Arbiter, CapsLock, EventKind, Fate, Fired, KeyEvent, TapOutcome, TapState, flags};
use cmdime_core::json::{self, Json};
use cmdime_core::matcher;
use cmdime_core::model::{Action, ActionType, Binding, Config, Gesture, InputSource, KeyTrigger, Modifier, Side, Slot, TriggerKind};
use cmdime_core::model::{SlotId, SourcePreference};
use cmdime_core::shortcut::{self, ShortcutError};
use cmdime_core::store;
use cmdime_core::triggers::{self, SystemChord};
use serde_json::json;

const LEFT_COMMAND: i64 = 55;
const RIGHT_COMMAND: i64 = 54;
const LEFT_OPTION: i64 = 58;
const RIGHT_OPTION: i64 = 61;
const LEFT_SHIFT: i64 = 56;
const CAPS_LOCK: i64 = 57;
const A: i64 = 0;
const J: i64 = 38;
const T: i64 = 17;

const ABC: &str = "com.apple.keylayout.ABC";
const KOTOERI: &str = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese";
const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";

fn key(text: &str) -> KeyTrigger {
    shortcut::parse(text).unwrap()
}

fn source(id: &str, name: &str, language: &str) -> InputSource {
    InputSource { id: id.into(), name: name.into(), languages: vec![language.into()], is_selectable: true }
}

fn switch_sources() -> Vec<InputSource> {
    vec![source(ABC, "ABC", "en"), source(KOTOERI, "Hiragana", "ja"), source(PINYIN, "Pinyin - Simplified", "zh-Hans")]
}

fn mac_chords() -> [SystemChord; 2] {
    [
        SystemChord { key_code: 49, modifiers: vec![Modifier::Control] },
        SystemChord { key_code: 49, modifiers: vec![Modifier::Control, Modifier::Option] },
    ]
}

fn round_trip(config: &Config) -> Config {
    let (read, unread_bindings) = store::read(json::pretty(&config.write()).as_bytes()).unwrap();
    assert_eq!(unread_bindings, 0, "every binding written reads back");
    read
}

mod event_tap_monitor_tests {
    use super::*;

    /// An arbiter, the settings it runs under and what it has asked for since the last delivery.
    struct Keyboard {
        arbiter: Arbiter,
        config: Config,
        sources: Vec<InputSource>,
        now: f64,
        asked: Vec<(Binding, Option<u64>)>,
        /// When the triggers of everything asked for were pressed.
        pressed_at: Vec<f64>,
        /// When the arbiter told of a press, and what the clock said then.
        told: Vec<(f64, f64)>,
        caps_lock: Vec<bool>,
    }

    impl Keyboard {
        fn new(config: Config) -> Self {
            Keyboard {
                arbiter: Arbiter::new(config.bindings.clone()),
                config,
                sources: switch_sources(),
                now: 100.0,
                asked: Vec::new(),
                pressed_at: Vec::new(),
                told: Vec::new(),
                caps_lock: Vec::new(),
            }
        }

        fn with_bindings<const N: usize>(bindings: [&Binding; N]) -> Self {
            Self::new(Config { bindings: bindings.map(Clone::clone).to_vec(), ..Config::empty() })
        }

        fn send(&mut self, event: KeyEvent) -> Fate {
            let verdict = self.arbiter.handle(&event);
            for fired in verdict.fired() {
                self.ask(fired);
            }
            self.told.extend(verdict.pressed_at.map(|at| (at, self.now)));
            self.caps_lock.extend(verdict.caps_lock);
            verdict.fate
        }

        fn event(&self, kind: EventKind, key_code: i64, flags: u64) -> KeyEvent {
            KeyEvent { kind, key_code, flags, is_repeat: false, is_own: false, typed: None, happened_at: self.now, arrived_at: self.now }
        }

        fn modifier(&mut self, key_code: i64, flags: u64) {
            assert_eq!(self.send(self.event(EventKind::FlagsChanged, key_code, flags)), Fate::Pass);
        }

        fn down(&mut self, key_code: i64, flags: u64) -> Fate {
            self.send(self.event(EventKind::KeyDown, key_code, flags))
        }

        fn repeat(&mut self, key_code: i64, flags: u64) -> Fate {
            self.send(KeyEvent { is_repeat: true, ..self.event(EventKind::KeyDown, key_code, flags) })
        }

        fn types(&mut self, key_code: i64, flags: u64, typed: char) -> Fate {
            self.send(KeyEvent { typed: Some(typed), ..self.event(EventKind::KeyDown, key_code, flags) })
        }

        fn up(&mut self, key_code: i64, flags: u64) -> Fate {
            self.send(self.event(EventKind::KeyUp, key_code, flags))
        }

        fn tap(&mut self, key_code: i64, flag: u64) {
            self.modifier(key_code, flag);
            self.modifier(key_code, 0);
        }

        fn tap_left_command(&mut self) {
            self.tap(LEFT_COMMAND, flags::COMMAND);
        }

        /// Long enough passes for the wait for a second tap to run out.
        fn settle(&mut self) {
            let Some(deadline) = self.arbiter.deadline() else { return };
            self.now = self.now.max(deadline);
            if let Some(fired) = self.arbiter.wait_over(self.now) {
                self.ask(fired);
            }
        }

        fn ask(&mut self, fired: Fired) {
            self.asked.push((self.arbiter.bindings()[fired.binding].clone(), fired.epoch));
            self.pressed_at.push(fired.pressed_at);
        }

        fn update(&mut self, config: Config) {
            self.arbiter.set_bindings(config.bindings.clone(), self.config.starts_epoch(&config));
            self.config = config;
        }

        /// The slots switched to so far.
        fn slots(&self) -> Vec<&str> {
            let is_switch = |b: &&Binding| b.action.kind == ActionType::SwitchInputSource;
            self.asked.iter().map(|(b, _)| b).filter(is_switch).map(|b| b.action.role.as_ref().unwrap().0.as_str()).collect()
        }

        /// The source each of those slots stands for.
        fn selected(&self) -> Vec<&str> {
            let best = |slot: &str| matcher::best(&slot.into(), &self.sources, &self.config);
            self.slots().into_iter().map(|slot| best(slot).unwrap().id.as_str()).collect()
        }

        fn peeks(&self) -> usize {
            self.asked.iter().filter(|(b, _)| b.action.kind == ActionType::ShowIndicator).count()
        }

        /// Hands over what was asked: how many bindings, and how many of them prove that their trigger
        /// works under the settings of this moment.
        fn deliver(&mut self) -> (usize, usize) {
            let epoch = Some(self.arbiter.epoch());
            let asked = std::mem::take(&mut self.asked);
            (asked.len(), asked.iter().filter(|(_, e)| *e == epoch).count())
        }

        /// The modifier keys the arbiter takes to be held, which it shows only in its debug text.
        fn held(&self) -> Vec<i64> {
            let text = format!("{:?}", self.arbiter);
            let list = text.split_once(" held: [").unwrap().1.split_once(']').unwrap().0;
            let mut keys: Vec<i64> = list.split(", ").filter(|k| !k.is_empty()).map(|k| k.parse().unwrap()).collect();
            keys.sort();
            keys
        }
    }

    const SIDED: [(&str, u64, u64, u64); 4] = [
        ("control", flags::CONTROL, 0x1, 0x2000),
        ("shift", flags::SHIFT, 0x2, 0x4),
        ("command", flags::COMMAND, 0x8, 0x10),
        ("option", flags::OPTION, 0x20, 0x40),
    ];

    fn sided_chord(modifier: &str, side: &str) -> KeyTrigger {
        let stored = json!({
            "kind": "keyPress", "keyCode": 38, "keyName": "j", "modifiers": [modifier], "modifierSides": { modifier: side },
        });
        KeyTrigger::read(&stored).unwrap()
    }

    fn disable(trigger: KeyTrigger) -> Binding {
        Binding::new(trigger, Action::new(ActionType::Disable))
    }

    fn peek(trigger: KeyTrigger) -> Binding {
        Binding::new(trigger, Action::new(ActionType::ShowIndicator))
    }

    fn switch(trigger: KeyTrigger, slot: &str) -> Binding {
        Binding::new(trigger, Action::switch(slot.into()))
    }

    fn default_and(trigger: &str, slot: &str) -> Config {
        let mut config = Config::default();
        config.bindings.push(switch(key(trigger), slot));
        config
    }

    fn is_consumed(trigger: KeyTrigger, flags: u64) -> bool {
        Keyboard::with_bindings([&disable(trigger)]).down(J, flags) == Fate::Swallow
    }

    #[test]
    fn sided_chord_matches_only_left_with_left_device_bit() {
        for (name, flag, left, _) in SIDED {
            assert!(is_consumed(sided_chord(name, "left"), flag | left), "{name}");
            assert!(!is_consumed(sided_chord(name, "right"), flag | left), "{name}");
        }
    }

    #[test]
    fn sided_chord_matches_only_right_with_right_device_bit() {
        for (name, flag, _, right) in SIDED {
            assert!(is_consumed(sided_chord(name, "right"), flag | right), "{name}");
            assert!(!is_consumed(sided_chord(name, "left"), flag | right), "{name}");
        }
    }

    #[test]
    fn sided_chord_rejects_both_device_bits() {
        for (name, flag, left, right) in SIDED {
            for side in ["left", "right"] {
                assert!(!is_consumed(sided_chord(name, side), flag | left | right), "{side} {name}");
            }
        }
    }

    #[test]
    fn sided_chord_falls_back_to_either_side_without_device_bits() {
        for (name, flag, _, _) in SIDED {
            for side in ["left", "right"] {
                assert!(is_consumed(sided_chord(name, side), flag), "{side} {name}");
            }
        }
    }

    #[test]
    fn either_side_chord_accepts_every_device_bit_combination() {
        for (name, flag, left, right) in SIDED {
            for bits in [0, left, right, left | right] {
                assert!(is_consumed(key(&format!("{name}+j")), flag | bits), "{name} {bits:#x}");
            }
        }
    }

    #[test]
    fn sided_chord_keeps_aggregate_and_latching_rules() {
        let trigger = || sided_chord("option", "left");
        let left_option = flags::OPTION | 0x20;
        assert!(is_consumed(trigger(), left_option | flags::CAPS_LOCK | flags::FN));
        assert!(!is_consumed(trigger(), left_option | flags::COMMAND));
        assert!(!is_consumed(trigger(), 0x20));
    }

    #[test]
    fn sided_binding_beats_either_side_regardless_of_order() {
        let generic = disable(key("option+j"));
        let specific = peek(sided_chord("option", "left"));
        for (order, bindings) in [[&generic, &specific], [&specific, &generic]].into_iter().enumerate() {
            let mut keys = Keyboard::with_bindings(bindings);
            assert_eq!(keys.down(J, flags::OPTION | 0x20), Fate::Swallow, "order {order}");
            assert_eq!(keys.peeks(), 1, "order {order}");
        }
    }

    #[test]
    fn more_sided_modifiers_beat_less_specific_binding() {
        let less = disable(key("left-option+shift+j"));
        let more = peek(key("left-option+right-shift+j"));
        for (order, bindings) in [[&less, &more], [&more, &less]].into_iter().enumerate() {
            let mut keys = Keyboard::with_bindings(bindings);
            assert_eq!(keys.down(J, flags::OPTION | flags::SHIFT | 0x20 | 0x4), Fate::Swallow, "order {order}");
            assert_eq!(keys.peeks(), 1, "order {order}");
        }
    }

    #[test]
    fn equal_specificity_keeps_first_matching_binding_for_synthetic_event() {
        let first = peek(sided_chord("option", "left"));
        let second = disable(sided_chord("option", "right"));
        for (bindings, peeks) in [([&first, &second], 1), ([&second, &first], 0)] {
            let mut keys = Keyboard::with_bindings(bindings);
            assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow, "{peeks} peeks");
            assert_eq!(keys.peeks(), peeks);
        }
    }

    #[test]
    fn repeat_of_a_consumed_sided_chord_stays_consumed_when_the_other_side_is_added() {
        let mut keys = Keyboard::with_bindings([&disable(sided_chord("shift", "left"))]);
        let left_only = flags::SHIFT | 0x2;
        let both_sides = flags::SHIFT | 0x2 | 0x4;
        assert_eq!(keys.down(J, left_only), Fate::Swallow);
        assert_eq!(keys.repeat(J, both_sides), Fate::Swallow);
        assert_eq!(keys.up(J, both_sides), Fate::Swallow);
        // A fresh press with both sides held is still no match.
        assert_eq!(keys.down(J, both_sides), Fate::Pass);
    }

    #[test]
    fn remap_output_carries_the_device_bit_of_its_side() {
        assert_eq!(gesture::output_flags(&key("right-option+k")), flags::OPTION | 0x40);
        assert_eq!(gesture::output_flags(&key("option+k")), flags::OPTION);
    }

    #[test]
    fn disabled_sided_binding_does_not_beat_either_side() {
        let generic = peek(key("option+j"));
        let specific = Binding { enabled: false, ..disable(sided_chord("option", "left")) };
        let mut keys = Keyboard::with_bindings([&specific, &generic]);
        assert_eq!(keys.down(J, flags::OPTION | 0x20), Fate::Swallow);
        assert_eq!(keys.peeks(), 1);
    }

    fn without_english(config: &Config) -> Config {
        config.removing_slot(&"english".into()).unwrap().0
    }

    #[test]
    fn triggered_switch_rejects_pending_single_tap_evidence_after_recreation() {
        let config = default_and("double-left-command", "english");
        let mut keys = Keyboard::new(config.clone());
        keys.tap_left_command();
        keys.update(without_english(&config));
        keys.update(config);
        keys.settle();
        assert_eq!(keys.slots(), ["english"]);
        assert_eq!(keys.deliver(), (1, 0));
        keys.tap_left_command();
        keys.settle();
        assert_eq!(keys.deliver(), (1, 1));
    }

    #[test]
    fn triggered_switch_rejects_held_modifier_evidence_after_recreation() {
        let config = Config::default();
        let mut keys = Keyboard::new(config.clone());
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.update(without_english(&config));
        keys.update(config);
        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!(keys.slots(), ["english"]);
        assert_eq!(keys.deliver(), (1, 0));
        keys.tap_left_command();
        assert_eq!(keys.deliver(), (1, 1));
    }

    #[test]
    fn triggered_switch_rejects_queued_evidence_after_slot_recreation_but_keeps_legacy_delivery() {
        let config = Config::default();
        let mut keys = Keyboard::new(config.clone());
        keys.tap_left_command();
        keys.update(without_english(&config));
        keys.update(config.clone());
        assert_eq!(keys.slots(), ["english"]);
        assert_eq!(keys.deliver(), (1, 0));

        keys.tap_left_command();
        let mut restyled = config;
        restyled.slots[0].tint = "#123456".into();
        restyled.shows_indicator = !restyled.shows_indicator;
        keys.update(restyled);
        assert_eq!(keys.slots(), ["english"]);
        assert_eq!(keys.deliver(), (1, 1));
    }

    #[test]
    fn triggered_switch_reports_actual_single_tap_after_confirmation() {
        let mut keys = Keyboard::new(Config::default());
        keys.tap_left_command();
        assert_eq!(keys.asked, [(switch(key("left-command"), "english"), Some(keys.arbiter.epoch()))]);
        assert_eq!(keys.selected(), [ABC]);
    }

    #[test]
    fn triggered_switch_reports_actual_double_tap() {
        let mut keys = Keyboard::new(default_and("double-left-command", "english"));
        keys.tap_left_command();
        keys.tap_left_command();
        assert_eq!(keys.asked, [(switch(key("double-left-command"), "english"), Some(keys.arbiter.epoch()))]);
    }

    #[test]
    fn triggered_switch_reports_actual_chord_when_slot_has_other_bindings() {
        let chord = key("option+j");
        let mut config = Config::default();
        // A first-binding lookup would incorrectly report Left Command for English.
        config.bindings.retain(|b| b.trigger != chord);
        config.bindings.push(switch(chord.clone(), "english"));
        let mut keys = Keyboard::new(config);
        assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow);
        assert_eq!(keys.up(J, 0), Fate::Swallow);
        assert_eq!(keys.asked, [(switch(chord, "english"), Some(keys.arbiter.epoch()))]);
        assert_eq!(keys.selected(), [ABC]);
    }

    #[test]
    fn triggered_switch_does_not_report_during_recording() {
        let mut keys = Keyboard::new(default_and("double-left-command", "english"));
        keys.arbiter.set_capturing(true);
        keys.tap_left_command();
        keys.tap_left_command();
        assert_eq!(keys.down(J, flags::OPTION), Fate::Pass);
        keys.settle();
        assert_eq!(keys.asked, []);
        keys.arbiter.set_capturing(false);
        keys.settle();
        assert_eq!(keys.asked, []);
    }

    #[test]
    fn shortcut_capture_suppresses_modifier_tap_and_resumes_first_tap() {
        let mut keys = Keyboard::new(Config::default());
        keys.arbiter.set_capturing(true);
        keys.tap_left_command();
        assert_eq!(keys.asked, []);

        keys.arbiter.set_capturing(false);
        keys.tap_left_command();
        assert_eq!(keys.slots(), ["english"]);
        assert_eq!(keys.selected(), [ABC]);
    }

    #[test]
    fn shortcut_capture_suppresses_double_tap_and_does_not_carry_pending_tap_across_exit() {
        let mut keys = Keyboard::new(default_and("double-left-command", "chinese"));
        keys.arbiter.set_capturing(true);
        keys.tap_left_command();
        keys.tap_left_command();
        keys.settle();
        assert_eq!(keys.asked, []);

        // A final recorded tap must not become the first half of a runtime double tap.
        keys.tap_left_command();
        keys.arbiter.set_capturing(false);
        keys.tap_left_command();
        keys.settle();
        assert_eq!(keys.slots(), ["english"]);
        keys.tap_left_command();
        keys.tap_left_command();
        assert_eq!(keys.slots(), ["english", "chinese"]);
    }

    #[test]
    fn modifier_pressed_before_capture_and_released_during_capture_does_not_switch() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.arbiter.set_capturing(true);
        keys.modifier(LEFT_COMMAND, 0);
        keys.arbiter.set_capturing(false);
        assert_eq!(keys.asked, []);
        assert_eq!(keys.held(), [0; 0]);
        keys.tap_left_command();
        assert_eq!(keys.selected(), [ABC]);
    }

    #[test]
    fn modifier_pressed_during_capture_and_released_after_capture_does_not_switch() {
        let mut keys = Keyboard::new(Config::default());
        keys.arbiter.set_capturing(true);
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        assert_eq!(keys.held(), [LEFT_COMMAND]);
        keys.arbiter.set_capturing(false);
        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!(keys.asked, []);
        assert_eq!(keys.held(), [0; 0]);
        keys.tap_left_command();
        assert_eq!(keys.selected(), [ABC]);
    }

    #[test]
    fn shortcut_capture_cancels_single_tap_timer_pending_before_entry() {
        for ends_before_the_wait in [false, true] {
            let mut keys = Keyboard::new(default_and("double-left-command", "chinese"));
            keys.tap_left_command();
            keys.arbiter.set_capturing(true);
            if ends_before_the_wait {
                keys.arbiter.set_capturing(false);
            }
            keys.settle();
            // The wait the tap began may still be running on the platform's side.
            assert_eq!(keys.arbiter.wait_over(keys.now), None, "ends before the wait: {ends_before_the_wait}");
            assert_eq!(keys.asked, [], "ends before the wait: {ends_before_the_wait}");
            keys.arbiter.set_capturing(false);
            keys.tap_left_command();
            keys.settle();
            assert_eq!(keys.selected(), [ABC], "ends before the wait: {ends_before_the_wait}");
        }
    }

    #[test]
    fn shortcut_capture_retires_switch_queued_before_entry() {
        let mut keys = Keyboard::new(Config::default());
        keys.tap_left_command();
        keys.deliver();
        keys.arbiter.set_capturing(true);
        keys.arbiter.set_capturing(false);
        keys.tap_left_command();
        assert_eq!(keys.selected(), [ABC]);
    }

    #[test]
    fn shortcut_capture_preserves_physical_sides_across_boundary() {
        let mut keys = Keyboard::new(Config::default());
        keys.arbiter.set_capturing(true);
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.modifier(RIGHT_COMMAND, flags::COMMAND);
        keys.arbiter.set_capturing(false);
        keys.modifier(RIGHT_COMMAND, flags::COMMAND);
        assert_eq!(keys.held(), [LEFT_COMMAND]);
        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!(keys.asked, []);
        keys.tap_left_command();
        assert_eq!(keys.selected(), [ABC]);
    }

    #[test]
    fn own_synthetic_kana_key_passes_through_the_tap_untouched() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        let kana = KeyEvent { is_own: true, ..keys.event(EventKind::KeyDown, 104, 0) };
        assert_eq!(keys.send(kana), Fate::Pass);
        // An ordinary key would have cancelled the pending Command tap.
        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!(keys.asked, [(switch(key("left-command"), "english"), Some(keys.arbiter.epoch()))]);
    }

    fn trigger_japanese(keys: &mut Keyboard) {
        assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow);
        assert_eq!(keys.up(J, 0), Fate::Swallow);
    }

    #[test]
    fn cached_fallback_recovers_preferred_source_without_refreshing_other_slots() {
        let [english, preferred, _] = switch_sources().try_into().unwrap();
        let fallback = source("fallback.japanese", "Fallback Japanese", "ja");
        let mut keys = Keyboard::new(Config::default());
        keys.sources = vec![english.clone(), fallback.clone()];
        trigger_japanese(&mut keys);
        assert_eq!(keys.selected(), [fallback.id.as_str()]);
        keys.deliver();

        keys.sources = vec![InputSource { name: "Renamed English".into(), ..english }, fallback, preferred];
        trigger_japanese(&mut keys);
        assert_eq!(keys.selected(), [KOTOERI]);
    }

    #[test]
    fn accepted_snapshot_overrides_stale_in_process_enumeration() {
        let fallback = source("fallback.japanese", "Fallback Japanese", "ja");
        let mut keys = Keyboard::new(Config::default());
        keys.sources = vec![switch_sources().remove(0), fallback.clone()];
        trigger_japanese(&mut keys);
        trigger_japanese(&mut keys);
        assert_eq!(keys.selected(), [fallback.id.as_str(), fallback.id.as_str()]);
    }

    #[test]
    fn cached_first_preferred_id_does_not_relist_sources() {
        let mut keys = Keyboard::new(Config::default());
        trigger_japanese(&mut keys);
        trigger_japanese(&mut keys);
        assert_eq!(keys.selected(), [KOTOERI, KOTOERI]);
    }

    #[test]
    fn cached_secondary_preferred_id_keeps_static_matcher_result() {
        let fallback = "com.apple.inputmethod.Kotoeri.RomajiTyping";
        let mut keys = Keyboard::new(Config::default());
        keys.sources = vec![source(fallback, "Japanese", "ja")];
        trigger_japanese(&mut keys);
        trigger_japanese(&mut keys);
        assert_eq!(keys.selected(), [fallback, fallback]);
    }

    #[test]
    fn shortcut_capture_passes_bound_chord_and_key_up_then_resumes_consumption() {
        let mut keys = Keyboard::new(Config::default());
        keys.arbiter.set_capturing(true);
        keys.modifier(LEFT_OPTION, flags::OPTION);
        assert_eq!(keys.down(J, flags::OPTION), Fate::Pass);
        // Committing a recording can end capture before the physical key is released.
        keys.arbiter.set_capturing(false);
        assert_eq!(keys.up(J, 0), Fate::Pass);
        keys.modifier(LEFT_OPTION, 0);
        assert_eq!(keys.asked, []);

        assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow);
        assert_eq!(keys.up(J, 0), Fate::Swallow);
        assert_eq!(keys.slots(), ["japanese"]);
        assert_eq!(keys.selected(), [KOTOERI]);
    }

    #[test]
    fn shortcut_capture_still_cancels_one_shot_and_passes_remap() {
        let mut keys = Keyboard::new(Config::default().remapping(key("command+k"), key("a")));
        keys.arbiter.set_capturing(true);
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        assert_eq!(keys.down(40, flags::COMMAND), Fate::Pass);
        assert_eq!(keys.up(40, 0), Fate::Pass);
        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!(keys.asked, []);
    }

    #[test]
    fn shortcut_capture_passes_release_of_previously_consumed_repeating_key() {
        let mut keys = Keyboard::new(Config::default());
        assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow);
        keys.arbiter.set_capturing(true);
        assert_eq!(keys.repeat(J, flags::OPTION), Fate::Pass);
        keys.arbiter.set_capturing(false);
        assert_eq!(keys.up(J, 0), Fate::Pass);
    }

    #[test]
    fn custom_slot_switch_and_duplicate_ids_remain_safe() {
        let korean = source("custom.korean", "Korean", "ko");
        let (mut config, slot) = Config { slots: Slot::legacy_defaults(), ..Config::empty() }.adding_slot(&korean, None, None).unwrap();
        config.slots.push(slot.clone());
        let mut keys = Keyboard::new(config);
        keys.sources = vec![korean];
        keys.tap_left_command();
        assert_eq!(keys.selected(), ["custom.korean"]);
        assert_eq!(keys.slots(), [slot.id.0.as_str()]);
    }

    /// A tap with something done halfway through it, twice over.
    fn tap_interrupted_by(what: impl Fn(&mut Arbiter)) {
        let mut keys = Keyboard::new(Config::default());
        for round in 0..2 {
            keys.modifier(LEFT_COMMAND, flags::COMMAND);
            what(&mut keys.arbiter);
            keys.modifier(LEFT_COMMAND, 0);
            assert_eq!(keys.asked, [], "round {round}");
        }
    }

    #[test]
    fn mouse_down_monitors_cancel_pending_one_shot_modifier() {
        tap_interrupted_by(|arbiter| arbiter.pointer_used(true));
    }

    #[test]
    fn scroll_cancels_pending_one_shot_modifier() {
        tap_interrupted_by(|arbiter| arbiter.pointer_used(false));
    }

    #[test]
    fn modifier_held_past_the_hold_cap_does_not_switch() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.now += gesture::MAXIMUM_TAP_HOLD + 0.1;
        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!(keys.slots(), [""; 0]);

        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.now += 0.1;
        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!(keys.slots(), ["english"]);
    }

    fn double_tap_only() -> Config {
        let mut config = Config::default();
        config.bindings.retain(|b| b.trigger.kind != TriggerKind::OneShotModifier || b.trigger.key_code != LEFT_COMMAND);
        config.bindings.push(switch(key("double-left-command"), "japanese"));
        config
    }

    /// A restore is no trigger: the platform asks for it itself, and it has no time of its own.
    #[test]
    fn a_triggers_switch_says_when_it_was_pressed_and_a_restore_does_not() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.now = 100.1;
        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!((keys.slots(), &keys.pressed_at), (vec!["english"], &vec![100.1]));
    }

    /// Whoever looks at what is in front when a trigger is pressed looks at the press, not at the
    /// switch, which a tap that waits for a second one asks for only later.
    #[test]
    fn a_press_is_told_at_once_and_dates_the_switch_that_follows() {
        let mut keys = Keyboard::new(default_and("double-left-command", "japanese"));
        // Right Command has no double tap: its switch is asked for at the press.
        for (key_code, time) in [(RIGHT_COMMAND, 100.1), (LEFT_COMMAND, 200.1)] {
            keys.now = time - 0.1;
            keys.modifier(key_code, flags::COMMAND);
            keys.now = time;
            keys.modifier(key_code, 0);
            assert_eq!(keys.told.last(), Some(&(time, time)));
            keys.settle();
        }
        assert_eq!(keys.told, [(100.1, 100.1), (200.1, 200.1)]);
        assert_eq!((keys.slots(), &keys.pressed_at), (vec!["chinese", "english"], &vec![100.1, 200.1]));
    }

    /// The panel a tap was made in closed before the wait for a second tap ended.
    #[test]
    fn a_waiting_tap_is_dropped_only_when_it_was_made_in_the_panel_that_closed() {
        for (opened_after, closed_after, is_dropped) in [(99.9, 100.2, true), (99.9, 100.1, false), (100.2, 100.3, false)] {
            let mut keys = Keyboard::new(default_and("double-left-command", "japanese"));
            keys.modifier(LEFT_COMMAND, flags::COMMAND);
            keys.now = 100.1;
            keys.modifier(LEFT_COMMAND, 0);
            keys.arbiter.drop_waiting_tap(opened_after, closed_after);
            keys.settle();
            let expected = if is_dropped { vec![] } else { vec!["english"] };
            assert_eq!(keys.slots(), expected, "{opened_after} to {closed_after}");
        }
    }

    /// Left Command, which has a single and a double tap, is tapped in a launcher panel. The panel
    /// closes, this key goes down in the app underneath, and only then does the panel's closing drop the
    /// tap. Answers with the slots switched to and when their triggers were pressed.
    fn switches_when_a_tap_is_dropped_while_holding(key_code: i64) -> Vec<(String, f64)> {
        let mut keys = Keyboard::new(default_and("double-left-command", "japanese"));
        keys.now = 99.95;
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.now = 100.0;
        keys.modifier(LEFT_COMMAND, 0);
        keys.now = 100.13;
        keys.modifier(key_code, flags::COMMAND);
        keys.now = 100.2;
        keys.arbiter.drop_waiting_tap(99.9, 100.12);
        keys.now = 100.21;
        keys.modifier(key_code, 0);
        keys.settle();
        keys.slots().into_iter().map(String::from).zip(keys.pressed_at.clone()).collect()
    }

    /// Only the tap made in the panel goes when the panel closes. A modifier pressed since then belongs
    /// to the app underneath, and acts when it is released. That press also says that the tap was a
    /// single one, before anyone knows that the panel is gone: the switch it asks for carries the time
    /// of the tap, and App Memory takes it back when it hears of the panel.
    #[test]
    fn a_modifier_held_as_a_waiting_tap_is_dropped_still_acts_once() {
        let expected = [("english".to_owned(), 100.0), ("chinese".to_owned(), 100.21)];
        assert_eq!(switches_when_a_tap_is_dropped_while_holding(RIGHT_COMMAND), expected);
    }

    #[test]
    fn the_key_of_a_dropped_tap_starts_over_with_a_single_tap() {
        assert_eq!(switches_when_a_tap_is_dropped_while_holding(LEFT_COMMAND), [("english".to_owned(), 100.21)]);
    }

    #[test]
    fn double_tap_only_key_waits_longer_for_the_second_tap_than_a_shared_key() {
        let shared = default_and("double-left-command", "japanese");
        for (config, window) in [(double_tap_only(), gesture::DOUBLE_TAP_ONLY_WINDOW), (shared, gesture::DOUBLE_TAP_WINDOW)] {
            let mut keys = Keyboard::new(config);
            keys.tap_left_command();
            assert_eq!(keys.arbiter.deadline(), Some(keys.now + window), "a window of {window}");
        }
    }

    #[test]
    fn double_tap_only_key_accepts_a_second_tap_after_the_shared_window() {
        let mut keys = Keyboard::new(double_tap_only());
        keys.tap_left_command();
        keys.now += gesture::DOUBLE_TAP_WINDOW + 0.05;
        assert!(keys.arbiter.deadline().unwrap() > keys.now);
        keys.tap_left_command();
        assert_eq!(keys.slots(), ["japanese"]);
    }

    #[test]
    fn unbound_modifier_shortcut_does_not_poison_next_one_shot_modifier() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(LEFT_OPTION, flags::OPTION);
        assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow);
        assert_eq!(keys.up(J, 0), Fate::Swallow);
        keys.modifier(LEFT_OPTION, 0);
        keys.tap_left_command();
        assert_eq!(keys.slots(), ["japanese", "english"]);
        assert_eq!(keys.selected(), [KOTOERI, ABC]);
    }

    #[test]
    fn right_unbound_modifier_shortcut_does_not_poison_next_one_shot_modifier() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(RIGHT_OPTION, flags::OPTION);
        assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow);
        assert_eq!(keys.up(J, 0), Fate::Swallow);
        keys.modifier(RIGHT_OPTION, 0);
        keys.tap(RIGHT_COMMAND, flags::COMMAND);
        assert_eq!(keys.slots(), ["japanese", "chinese"]);
        assert_eq!(keys.selected(), [KOTOERI, PINYIN]);
    }

    #[test]
    fn modifier_chord_still_cancels_one_shot_after_unbound_modifier_shortcut() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(LEFT_OPTION, flags::OPTION);
        assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow);
        assert_eq!(keys.up(J, 0), Fate::Swallow);
        keys.modifier(LEFT_OPTION, 0);

        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.down(8, flags::COMMAND);
        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!(keys.slots(), ["japanese"]);
        assert_eq!(keys.selected(), [KOTOERI]);
    }

    #[test]
    fn right_command_release_while_left_command_held_is_tracked_as_release() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.modifier(RIGHT_COMMAND, flags::COMMAND);
        assert_eq!(keys.held(), [RIGHT_COMMAND, LEFT_COMMAND]);

        // The Command flag stays set because left Command is still held.
        keys.modifier(RIGHT_COMMAND, flags::COMMAND);
        assert_eq!(keys.held(), [LEFT_COMMAND]);

        keys.modifier(LEFT_COMMAND, 0);
        assert_eq!(keys.held(), [0; 0]);
        assert_eq!(keys.asked, []);

        keys.tap(RIGHT_COMMAND, flags::COMMAND);
        assert_eq!(keys.slots(), ["chinese"]);
        assert_eq!(keys.selected(), [PINYIN]);
    }

    #[test]
    fn tap_while_opposite_command_physically_held_is_chord() {
        let mut keys = Keyboard::new(Config::default());
        // Right Command held, a click cancels its tap, then left Command is tapped while right Command
        // is still down.
        keys.modifier(RIGHT_COMMAND, flags::COMMAND);
        keys.arbiter.pointer_used(true);
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.modifier(RIGHT_COMMAND, 0);
        assert_eq!(keys.asked, []);
        assert_eq!(keys.held(), [0; 0]);
    }

    #[test]
    fn cleared_aggregate_flag_resyncs_both_sides_of_modifier() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(LEFT_COMMAND, flags::COMMAND);
        keys.modifier(RIGHT_COMMAND, flags::COMMAND);
        keys.modifier(LEFT_OPTION, flags::COMMAND | flags::OPTION);
        // A missed left Command release: the next Command event arrives with the flag cleared.
        keys.modifier(RIGHT_COMMAND, flags::OPTION);
        assert_eq!(keys.held(), [LEFT_OPTION]);
    }

    #[test]
    fn peek_chord_is_consumed_and_reported_without_switching() {
        let mut keys = Keyboard::new(Config::default().replacing_peek(Some(&key("option+p")), &mac_chords()).unwrap());
        assert_eq!(keys.down(35, flags::OPTION), Fate::Swallow);
        assert_eq!(keys.peeks(), 1);
        assert_eq!(keys.slots(), [""; 0]);
    }

    #[test]
    fn a_held_switch_chord_switches_once() {
        let mut keys = Keyboard::new(Config::default());
        assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow);
        for _ in 0..5 {
            assert_eq!(keys.repeat(J, flags::OPTION), Fate::Swallow);
        }
        assert_eq!(keys.slots(), ["japanese"]);
    }

    #[test]
    fn a_held_toggle_chord_switches_once() {
        let mut keys = Keyboard::new(toggle_of_english_and_chinese());
        assert_eq!(keys.down(T, flags::OPTION), Fate::Swallow);
        for _ in 0..5 {
            assert_eq!(keys.repeat(T, flags::OPTION), Fate::Swallow);
        }
        assert_eq!(keys.asked.len(), 1);
        assert_eq!(keys.asked[0].0.action.kind, ActionType::ToggleSlots);
    }

    #[test]
    fn a_held_peek_chord_peeks_once() {
        let mut keys = Keyboard::new(Config::default().replacing_peek(Some(&key("option+p")), &mac_chords()).unwrap());
        assert_eq!(keys.down(35, flags::OPTION), Fate::Swallow);
        for _ in 0..5 {
            assert_eq!(keys.repeat(35, flags::OPTION), Fate::Swallow);
        }
        assert_eq!(keys.peeks(), 1);
    }

    /// The letter went to the app before the modifier made it a trigger, so its release must too.
    #[test]
    fn adding_the_modifier_to_a_held_letter_neither_switches_nor_keeps_the_release() {
        let mut keys = Keyboard::new(Config::default());
        assert_eq!(keys.down(J, 0), Fate::Pass);
        for _ in 0..3 {
            assert_eq!(keys.repeat(J, flags::OPTION), Fate::Swallow);
        }
        assert_eq!(keys.asked, []);
        assert_eq!(keys.up(J, 0), Fate::Pass);
    }

    #[test]
    fn a_held_remapped_key_keeps_repeating() {
        let escape = key("escape");
        let mut keys = Keyboard::with_bindings([&Binding::new(key("option+j"), Action::send_key(escape.clone()))]);
        assert_eq!(keys.down(J, flags::OPTION), Fate::Swallow);
        for _ in 0..5 {
            assert_eq!(keys.repeat(J, flags::OPTION), Fate::Swallow);
        }
        let sent: Vec<&KeyTrigger> = keys.asked.iter().map(|(b, _)| b.action.output.as_ref().unwrap()).collect();
        assert_eq!(sent, [&escape; 6]);
        assert_eq!(keys.up(J, 0), Fate::Swallow);
    }

    #[test]
    fn a_chord_fires_again_after_its_release() {
        let mut keys = Keyboard::new(toggle_of_english_and_chinese());
        let mut in_front: Option<String> = None;
        let mut slots: Vec<SlotId> = Vec::new();
        for _ in 0..2 {
            let slot = toggle(&mut keys, in_front.as_deref(), &slots);
            assert_eq!(keys.repeat(T, flags::OPTION), Fate::Swallow);
            assert_eq!(keys.up(T, flags::OPTION), Fate::Swallow);
            assert_eq!(keys.asked, [], "the repeat asks for nothing");
            in_front = Some(matcher::best(&slot, &keys.sources, &keys.config).unwrap().id.clone());
            slots.insert(0, slot);
        }
        assert_eq!(slots, ["chinese".into(), "english".into()], "the last one first");
    }

    fn toggle_of_english_and_chinese() -> Config {
        Config::default().replacing_toggle(Some(&key("option+t")), &"english".into(), &"chinese".into(), &mac_chords()).unwrap()
    }

    /// Presses the Toggle's chord and says where it goes from the source in front.
    fn toggle(keys: &mut Keyboard, in_front: Option<&str>, recent: &[SlotId]) -> SlotId {
        assert_eq!(keys.down(T, flags::OPTION), Fate::Swallow);
        let (binding, _) = keys.asked.pop().unwrap();
        assert_eq!(binding.action.kind, ActionType::ToggleSlots);
        let [first, second] = binding.action.roles.unwrap().try_into().unwrap();
        let current = matcher::slot_of(in_front, &keys.sources, &keys.config);
        triggers::toggle_target(&first, &second, current.as_ref(), recent)
    }

    #[test]
    fn toggle_switches_between_its_two_slots() {
        let mut keys = Keyboard::new(toggle_of_english_and_chinese());
        let mut in_front: Option<String> = None;
        let mut recent: Vec<SlotId> = Vec::new();
        for (press, expected) in ["english", "chinese", "english"].into_iter().enumerate() {
            let slot = toggle(&mut keys, in_front.as_deref(), &recent);
            assert_eq!(slot.0, expected, "press {press}");
            in_front = Some(matcher::best(&slot, &keys.sources, &keys.config).unwrap().id.clone());
            recent.retain(|s| *s != slot);
            recent.insert(0, slot);
        }
    }

    #[test]
    fn toggle_from_a_third_source_goes_to_the_slot_used_last() {
        let mut keys = Keyboard::new(toggle_of_english_and_chinese());
        assert_eq!(toggle(&mut keys, Some(KOTOERI), &["japanese".into(), "chinese".into()]).0, "chinese");
    }

    #[test]
    fn toggle_counts_a_source_an_earlier_slot_falls_back_to_as_that_slots() {
        // An earlier slot whose own source is gone falls back to ABC, so ABC belongs to it, not to the
        // Toggle's English: from there the Toggle goes to the one used last.
        let mut config = toggle_of_english_and_chinese();
        config.slots.insert(0, Slot::new("other-english", "Other", "#888888"));
        config.input_sources.insert(
            "other-english".into(),
            SourcePreference {
                preferred_ids: vec!["com.example.missing".into()],
                fallback_language: Some("en".into()),
                ..Default::default()
            },
        );
        let mut keys = Keyboard::new(config);
        let slot = toggle(&mut keys, Some(ABC), &["english".into()]);
        assert_eq!(slot.0, "english");
        assert_eq!(matcher::best(&slot, &keys.sources, &keys.config).unwrap().id, ABC);
    }

    /// A trigger switch from one source to the slot's own, and the read of what is before the caret.
    fn arm(keys: &mut Keyboard, from: &str, before: &str) {
        let (binding, _) = keys.asked.pop().unwrap();
        let target = matcher::best(&binding.action.role.unwrap(), &keys.sources, &keys.config).unwrap();
        let previous = keys.sources.iter().find(|s| s.id == from);
        if let Some(direction) = auto_space::crossing(previous, target) {
            let generation = keys.arbiter.auto_space.arm(direction);
            keys.arbiter.auto_space.read(auto_space::classify(Some(before)), generation);
        }
    }

    #[test]
    fn auto_space_posts_a_space_before_the_first_letter_after_han() {
        let mut keys = Keyboard::new(Config::default());
        keys.tap_left_command();
        arm(&mut keys, PINYIN, "中");
        assert_eq!(keys.types(A, 0, 'a'), Fate::SpaceFirst);
        assert_eq!(keys.types(A, 0, 'a'), Fate::Pass, "only the first key gets a space");
    }

    #[test]
    fn auto_space_going_into_chinese_posts_a_space_before_the_first_pinyin_letter_after_english() {
        let mut keys = Keyboard::new(Config::default());
        keys.tap(RIGHT_COMMAND, flags::COMMAND);
        arm(&mut keys, ABC, "s");
        assert_eq!(keys.types(45, 0, 'n'), Fate::SpaceFirst);
    }

    #[test]
    fn auto_space_stays_off_when_the_setting_is_off_or_the_caret_follows_no_han() {
        for before in ["a", "，"] {
            let mut keys = Keyboard::new(Config::default());
            keys.tap_left_command();
            arm(&mut keys, PINYIN, before);
            assert_eq!(keys.types(A, 0, 'a'), Fate::Pass, "after {before}");
        }
    }

    #[test]
    fn auto_space_is_dropped_by_a_click_or_an_app_switch() {
        let click = |arbiter: &mut Arbiter| arbiter.pointer_used(true);
        let app_switch = |arbiter: &mut Arbiter| arbiter.auto_space.cancel();
        for (name, what) in [("click", &click as &dyn Fn(&mut Arbiter)), ("app switch", &app_switch)] {
            let mut keys = Keyboard::new(Config::default());
            keys.tap_left_command();
            arm(&mut keys, PINYIN, "中");
            what(&mut keys.arbiter);
            assert_eq!(keys.types(A, 0, 'a'), Fate::Pass, "{name}");
        }
    }

    #[test]
    fn auto_space_never_takes_a_key_a_binding_answers_to() {
        let mut keys = Keyboard::new(default_and("shift+a", "chinese"));
        keys.tap_left_command();
        arm(&mut keys, PINYIN, "中");
        assert_eq!(keys.types(A, flags::SHIFT, 'A'), Fate::Swallow);
        assert_eq!(keys.selected(), [PINYIN]);
        assert_ne!(keys.arbiter.auto_space.phase, Phase::SpaceBeforeNextKey(Direction::IntoLatin));
    }

    #[test]
    fn auto_space_ends_when_the_setting_turns_off_recording_starts_or_another_switch_is_requested() {
        let record = |arbiter: &mut Arbiter| arbiter.set_capturing(true);
        let cancel = |arbiter: &mut Arbiter| arbiter.auto_space.cancel();
        for (name, what) in [("recording", &record as &dyn Fn(&mut Arbiter)), ("setting off or another switch", &cancel)] {
            let mut keys = Keyboard::new(Config::default());
            keys.tap_left_command();
            arm(&mut keys, PINYIN, "中");
            assert_eq!(keys.arbiter.auto_space.phase, Phase::SpaceBeforeNextKey(Direction::IntoLatin), "{name}");
            what(&mut keys.arbiter);
            assert_eq!(keys.arbiter.auto_space.phase, Phase::Idle, "{name}");
        }
    }

    #[test]
    fn auto_space_does_not_arm_when_the_trigger_reselects_the_source_in_front() {
        // A Chinese trigger pressed while Chinese is in front: the character before the caret can be
        // marked pinyin, and a space would commit its candidate.
        let mut keys = Keyboard::new(Config::default());
        keys.tap(RIGHT_COMMAND, flags::COMMAND);
        arm(&mut keys, PINYIN, "i");
        assert_eq!(keys.types(4, 0, 'h'), Fate::Pass);
    }

    #[test]
    fn peek_on_a_one_shot_modifier_fires_on_the_tap() {
        let mut keys = Keyboard::new(Config::default().replacing_peek(Some(&key("right-option")), &mac_chords()).unwrap());
        keys.tap(RIGHT_OPTION, flags::OPTION);
        assert_eq!(keys.peeks(), 1);
    }

    #[test]
    fn caps_lock_key_reports_only_real_toggles() {
        let mut keys = Keyboard::new(Config::default());
        keys.modifier(CAPS_LOCK, flags::CAPS_LOCK);
        keys.modifier(CAPS_LOCK, 0);
        keys.modifier(CAPS_LOCK, 0);
        keys.modifier(CAPS_LOCK, flags::CAPS_LOCK);
        // Another key's event without the lock bit says nothing about the lock.
        keys.modifier(LEFT_SHIFT, flags::SHIFT);
        assert_eq!(keys.caps_lock, [false, true], "the first reading only says what it is");
    }

    fn holds(event_flags: u64, modifiers: &[Modifier]) -> bool {
        gesture::holds(event_flags, &KeyTrigger::key_press(J, "j", modifiers))
    }

    #[test]
    fn key_press_flags_ignore_unexpected_caps_lock_and_fn() {
        assert!(holds(flags::OPTION | flags::CAPS_LOCK, &[Modifier::Option]));
        assert!(holds(flags::OPTION | flags::FN, &[Modifier::Option]));
        assert!(!holds(flags::OPTION | flags::COMMAND, &[Modifier::Option]));
    }

    #[test]
    fn key_press_flags_can_require_caps_lock_or_fn_when_configured() {
        assert!(holds(flags::OPTION | flags::CAPS_LOCK, &[Modifier::Option, Modifier::CapsLock]));
        assert!(holds(flags::OPTION | flags::FN, &[Modifier::Option, Modifier::Fn]));
        assert!(!holds(flags::OPTION, &[Modifier::Option, Modifier::Fn]));
    }
}

mod one_shot_modifier_state_tests {
    use super::*;

    #[test]
    fn single_modifier_tap_triggers_on_release() {
        let mut state = TapState::default();
        state.modifier_down(LEFT_COMMAND, 0.0);
        assert_eq!(state.modifier_up(LEFT_COMMAND, false, 0.0), TapOutcome::Tap(LEFT_COMMAND));
    }

    #[test]
    fn modifier_chord_does_not_trigger_on_release() {
        let mut state = TapState::default();
        state.modifier_down(LEFT_COMMAND, 0.0);
        state.key_down(8);
        assert_eq!(state.modifier_up(LEFT_COMMAND, false, 0.0), TapOutcome::Wait);
    }

    #[test]
    fn any_chord_key_cancels_one_shot_modifier() {
        for modifier in [LEFT_COMMAND, RIGHT_COMMAND, LEFT_OPTION, RIGHT_OPTION, 59] {
            for chord_key in [0, 8, 9, 38, 49] {
                let mut state = TapState::default();
                state.modifier_down(modifier, 0.0);
                state.key_down(chord_key);
                assert_eq!(state.modifier_up(modifier, false, 0.0), TapOutcome::Wait, "{modifier}+{chord_key}");
            }
        }
    }

    #[test]
    fn second_modifier_key_cancels_one_shot_modifier() {
        let mut state = TapState::default();
        state.modifier_down(LEFT_COMMAND, 0.0);
        state.modifier_down(RIGHT_COMMAND, 0.0);
        assert_eq!(state.modifier_up(LEFT_COMMAND, false, 0.0), TapOutcome::Wait);
    }

    #[test]
    fn cancel_clears_pending_modifier() {
        let mut state = TapState::default();
        state.modifier_down(LEFT_COMMAND, 0.0);
        state.cancel();
        assert_eq!(state.modifier_up(LEFT_COMMAND, false, 0.0), TapOutcome::Wait);
    }

    #[test]
    fn double_tap_modifier_triggers_double_tap_gesture() {
        let mut state = TapState::default();
        state.modifier_down(LEFT_COMMAND, 0.0);
        assert_eq!(state.modifier_up(LEFT_COMMAND, true, 0.0), TapOutcome::Wait);
        state.modifier_down(LEFT_COMMAND, 0.0);
        assert_eq!(state.modifier_up(LEFT_COMMAND, true, 0.0), TapOutcome::DoubleTap(LEFT_COMMAND));
    }

    #[test]
    fn single_tap_flushes_when_waiting_for_possible_double_tap() {
        let mut state = TapState::default();
        state.modifier_down(LEFT_COMMAND, 0.0);
        assert_eq!(state.modifier_up(LEFT_COMMAND, true, 0.0), TapOutcome::Wait);
        assert_eq!(state.take_pending(), Some(LEFT_COMMAND));
    }

    #[test]
    fn modifier_held_past_the_hold_cap_does_not_trigger() {
        let mut state = TapState::default();
        state.modifier_down(LEFT_COMMAND, 10.0);
        assert_eq!(state.modifier_up(LEFT_COMMAND, false, 10.0 + gesture::MAXIMUM_TAP_HOLD + 0.05), TapOutcome::Wait);
    }

    #[test]
    fn modifier_released_within_the_hold_cap_triggers() {
        let mut state = TapState::default();
        state.modifier_down(LEFT_COMMAND, 10.0);
        let released_at = 10.0 + gesture::MAXIMUM_TAP_HOLD - 0.05;
        assert_eq!(state.modifier_up(LEFT_COMMAND, false, released_at), TapOutcome::Tap(LEFT_COMMAND));
    }

    #[test]
    fn long_hold_drops_a_pending_first_tap() {
        let mut state = TapState::default();
        state.modifier_down(LEFT_COMMAND, 10.0);
        assert_eq!(state.modifier_up(LEFT_COMMAND, true, 10.05), TapOutcome::Wait);
        state.modifier_down(LEFT_COMMAND, 10.1);
        assert_eq!(state.modifier_up(LEFT_COMMAND, true, 11.5), TapOutcome::Wait);
        assert_eq!(state.take_pending(), None);
    }

    #[test]
    fn double_tap_only_keys_wait_longer_for_the_second_tap() {
        assert_eq!(gesture::second_tap_window(true), gesture::DOUBLE_TAP_WINDOW);
        assert_eq!(gesture::second_tap_window(false), gesture::DOUBLE_TAP_ONLY_WINDOW);
        assert!(gesture::second_tap_window(false) > gesture::second_tap_window(true));
    }
}

mod auto_space_tests {
    use super::*;
    use Direction::{IntoChinese, IntoLatin};

    fn qualifies(to: Direction, typed: &str, has_command_control_or_option: bool) -> bool {
        auto_space::qualifies(to, auto_space::only_character(typed), has_command_control_or_option)
    }

    fn key_down(state: &mut AutoSpace, typed: &str) -> bool {
        state.key_down(auto_space::only_character(typed), false)
    }

    fn armed(direction: Direction, before: Before) -> AutoSpace {
        let mut state = AutoSpace::default();
        let generation = state.arm(direction);
        state.read(before, generation);
        state
    }

    #[test]
    fn classify() {
        for (text, expected) in [
            ("中", Before::Han),
            ("文字", Before::Han),
            ("𠀀", Before::Han),
            ("a", Before::AsciiLetterOrDigit),
            ("Z", Before::AsciiLetterOrDigit),
            ("7", Before::AsciiLetterOrDigit),
            (" ", Before::NoSpaceNeeded),
            ("，", Before::NoSpaceNeeded),
            ("。", Before::NoSpaceNeeded),
            (".", Before::NoSpaceNeeded),
            ("あ", Before::NoSpaceNeeded),
            ("é", Before::NoSpaceNeeded),
            ("\n", Before::NoSpaceNeeded),
        ] {
            assert_eq!(auto_space::classify(Some(text)), expected, "{text:?}");
        }
    }

    #[test]
    fn unknown() {
        assert_eq!(auto_space::classify(None), Before::Unknown);
        assert_eq!(auto_space::classify(Some("")), Before::Unknown);
    }

    #[test]
    fn direction() {
        for (language, expected) in
            [("en", Some(IntoLatin)), ("zh-Hans", Some(IntoChinese)), ("zh-Hant", Some(IntoChinese)), ("ja", None), ("ko", None)]
        {
            assert_eq!(auto_space::direction(&source(language, language, language)), expected, "{language}");
        }
    }

    #[test]
    fn needs_space() {
        assert!(auto_space::needs_space(IntoLatin, Before::Han));
        assert!(!auto_space::needs_space(IntoLatin, Before::AsciiLetterOrDigit));
        assert!(auto_space::needs_space(IntoChinese, Before::AsciiLetterOrDigit));
        assert!(!auto_space::needs_space(IntoChinese, Before::Han));
        assert!(!auto_space::needs_space(IntoChinese, Before::NoSpaceNeeded));
        assert!(!auto_space::needs_space(IntoLatin, Before::Unknown));
    }

    #[test]
    fn qualifies_by_side() {
        assert!(qualifies(IntoLatin, "a", false));
        assert!(qualifies(IntoLatin, "7", false));
        assert!(qualifies(IntoChinese, "n", false));
        assert!(!qualifies(IntoChinese, "7", false));
        assert!(!qualifies(IntoLatin, "a", true));
        assert!(!qualifies(IntoLatin, " ", false));
        assert!(!qualifies(IntoChinese, "(", false));
        assert!(!qualifies(IntoLatin, "", false));
    }

    #[test]
    fn spends_once() {
        let mut state = armed(IntoLatin, Before::Han);
        assert!(key_down(&mut state, "E"));
        assert!(!key_down(&mut state, "n"));
    }

    #[test]
    fn into_chinese() {
        assert!(key_down(&mut armed(IntoChinese, Before::AsciiLetterOrDigit), "n"));
    }

    #[test]
    fn other_key_ends() {
        let mut state = armed(IntoLatin, Before::Han);
        assert!(!key_down(&mut state, " "));
        assert!(!key_down(&mut state, "a"));
    }

    #[test]
    fn key_before_read() {
        let mut state = AutoSpace::default();
        let generation = state.arm(IntoLatin);
        assert!(!key_down(&mut state, "a"));
        state.read(Before::Han, generation);
        assert_eq!(state.phase, Phase::Idle);
    }

    #[test]
    fn stale_read_and_cancel() {
        let mut state = AutoSpace::default();
        let old = state.arm(IntoLatin);
        let current = state.arm(IntoChinese);
        state.read(Before::Han, old);
        assert_eq!(state.phase, Phase::Reading { generation: current, direction: IntoChinese });

        state.read(Before::AsciiLetterOrDigit, current);
        state.cancel();
        assert!(!key_down(&mut state, "a"));
    }

    #[test]
    fn no_space() {
        for (direction, before) in [
            (IntoLatin, Before::NoSpaceNeeded),
            (IntoLatin, Before::Unknown),
            (IntoLatin, Before::AsciiLetterOrDigit),
            (IntoChinese, Before::Han),
            (IntoChinese, Before::NoSpaceNeeded),
        ] {
            assert!(!key_down(&mut armed(direction, before), "a"), "{direction:?} {before:?}");
        }
    }

    #[test]
    fn config_key() {
        assert!(!Config::default().auto_space);
        assert!(!Config::default().write().to_string().contains("autoSpace"));
        assert!(round_trip(&Config { auto_space: true, ..Config::default() }).auto_space);
    }

    #[test]
    fn crossing() {
        let abc = source("abc", "abc", "en");
        let pinyin = source("pinyin", "pinyin", "zh-Hans");
        let doubao = source("doubao", "doubao", "zh-Hans");
        let kana = source("kana", "kana", "ja");
        assert_eq!(auto_space::crossing(Some(&pinyin), &abc), Some(IntoLatin));
        assert_eq!(auto_space::crossing(Some(&abc), &pinyin), Some(IntoChinese));
        assert_eq!(auto_space::crossing(Some(&kana), &pinyin), Some(IntoChinese));
        assert_eq!(auto_space::crossing(Some(&pinyin), &pinyin), None);
        assert_eq!(auto_space::crossing(Some(&doubao), &pinyin), None);
        assert_eq!(auto_space::crossing(None, &abc), None);
        assert_eq!(auto_space::crossing(Some(&abc), &kana), None);
    }
}

mod caps_lock_indicator_tests {
    use super::*;

    #[test]
    fn first_reading_seeds() {
        let mut lock = CapsLock::default();
        assert_eq!(lock.observe(true), None);
        assert_eq!(lock.0, Some(true));
    }

    #[test]
    fn unchanged_reports_nothing() {
        assert_eq!(CapsLock(Some(false)).observe(false), None);
    }

    #[test]
    fn toggles_are_reported() {
        let mut lock = CapsLock(Some(false));
        assert_eq!(lock.observe(true), Some(true));
        assert_eq!(lock.observe(true), None);
        assert_eq!(lock.observe(false), Some(false));
    }

    #[test]
    fn config_key() {
        let old = json!({ "version": 3, "bindings": [], "inputSources": {} });
        assert!(!Config::read(&old).unwrap().shows_caps_lock);
        assert!(!Config::default().shows_caps_lock);
        assert!(round_trip(&Config { shows_caps_lock: true, ..Config::default() }).shows_caps_lock);
    }
}

mod shortcut_parser_tests {
    use super::*;

    #[test]
    fn parses_one_shot_left_command() {
        let trigger = key("left-command");
        assert_eq!(trigger.kind, TriggerKind::OneShotModifier);
        assert_eq!(trigger.key_code, 55);
        assert_eq!(trigger.key_name, "left-command");
        assert_eq!(trigger.modifiers, []);
    }

    #[test]
    fn parses_side_prefixed_chord_modifiers() {
        for modifier in ["command", "option", "control", "shift"] {
            for side in ["left", "right"] {
                let name = format!("{side}-{modifier}+j");
                let trigger = key(&name);
                assert_eq!(trigger.kind, TriggerKind::KeyPress, "{name}");
                assert_eq!(trigger.display_name(), name);
            }
        }
    }

    #[test]
    fn parses_side_prefixed_modifier_aliases() {
        for (alias, modifier) in
            [("cmd", "command"), ("meta", "command"), ("opt", "option"), ("alt", "option"), ("ctrl", "control"), ("ctl", "control")]
        {
            for side in ["left", "right"] {
                assert_eq!(key(&format!("{side}-{alias}+j")).display_name(), format!("{side}-{modifier}+j"));
            }
        }
        assert_eq!(key("right-cmd+shift+k").display_name(), "right-command+shift+k");
    }

    #[test]
    fn sided_chord_display_name_round_trips() {
        let trigger = key("right-shift+left-option+right-cmd+k");
        assert_eq!(trigger.display_name(), "right-command+left-option+right-shift+k");
        assert_eq!(key(&trigger.display_name()), trigger);
    }

    #[test]
    fn rejects_opposite_sides_of_duplicate_modifier() {
        for (text, token) in [("left-option+right-option+j", "right-option"), ("right-alt+option+j", "option")] {
            assert_eq!(shortcut::parse(text), Err(ShortcutError::DuplicateModifier(token.into())), "{text}");
        }
    }

    #[test]
    fn sided_and_either_side_chords_have_distinct_equality_and_hashing() {
        let triggers = ["left-option+j", "right-option+j", "option+j"].map(key);
        assert!(triggers[0] != triggers[1] && triggers[1] != triggers[2] && triggers[0] != triggers[2]);
        let slots = ["english", "chinese", "japanese"];
        let mut config = Config::default();
        for (trigger, slot) in triggers.iter().zip(slots) {
            config = config.binding_slot(trigger.clone(), slot.into());
        }
        for (trigger, slot) in triggers.iter().zip(slots) {
            let found = config.bindings.iter().find(|b| b.trigger == *trigger).unwrap();
            assert_eq!(found.action.role, Some(slot.into()), "{}", trigger.display_name());
        }
    }

    #[test]
    fn rejects_sides_on_latching_modifiers() {
        for (text, token) in [("left-fn+j", "left-fn"), ("right-caps-lock+j", "right-caps-lock")] {
            assert_eq!(shortcut::parse(text), Err(ShortcutError::UnknownKey(token.into())), "{text}");
        }
    }

    #[test]
    fn side_prefixed_lone_modifiers_keep_one_shot_parsing() {
        for name in ["left-command", "right-cmd", "left-option", "right-alt", "left-control", "right-ctrl", "left-shift", "right-shift"] {
            let trigger = key(name);
            assert_eq!(trigger.kind, TriggerKind::OneShotModifier, "{name}");
            assert_eq!(trigger.modifiers, [], "{name}");
            assert_eq!(key(&trigger.display_name()), trigger, "{name}");
        }
    }

    #[test]
    fn trigger_initializer_drops_invalid_modifier_sides() {
        let trigger = KeyTrigger::key_press(38, "j", &[Modifier::Option, Modifier::Fn, Modifier::CapsLock]).requiring_sides(
            [
                (Modifier::Option, Side::Left),
                (Modifier::Command, Side::Right),
                (Modifier::Fn, Side::Left),
                (Modifier::CapsLock, Side::Right),
            ]
            .into(),
        );
        assert_eq!(trigger.sides, [(Modifier::Option, Side::Left)].into());
        let one_shot = KeyTrigger { modifiers: vec![Modifier::Command], ..KeyTrigger::one_shot(55, "left-command") };
        assert!(one_shot.requiring_sides([(Modifier::Command, Side::Left)].into()).sides.is_empty());
    }

    #[test]
    fn either_side_chord_has_empty_modifier_sides() {
        assert!(key("option+j").sides.is_empty());
    }

    #[test]
    fn parses_option_j_shortcut() {
        let trigger = key("option+j");
        assert_eq!(trigger.kind, TriggerKind::KeyPress);
        assert_eq!(trigger.key_code, 38);
        assert_eq!(trigger.key_name, "j");
        assert_eq!(trigger.modifiers, [Modifier::Option]);
    }

    #[test]
    fn parses_double_tap_modifier_shortcut() {
        let trigger = key("double-left-command");
        assert_eq!(trigger.kind, TriggerKind::OneShotModifier);
        assert_eq!(trigger.gesture, Gesture::DoubleTap);
        assert_eq!(trigger.key_code, 55);
    }

    #[test]
    fn parses_side_specific_shift_one_shot_shortcut() {
        let trigger = key("right-shift");
        assert_eq!(trigger.kind, TriggerKind::OneShotModifier);
        assert_eq!(trigger.key_code, 60);
        assert_eq!(trigger.key_name, "right-shift");
    }

    #[test]
    fn parses_command_shift_space_shortcut() {
        let trigger = key("cmd+shift+space");
        assert_eq!(trigger.key_code, 49);
        assert_eq!(trigger.modifiers, [Modifier::Command, Modifier::Shift]);
    }

    #[test]
    fn flags_mac_input_source_shortcuts_as_reserved() {
        assert!(triggers::is_reserved(&key("control+space"), &mac_chords()));
        assert!(triggers::is_reserved(&key("control+option+space"), &mac_chords()));
        assert!(!triggers::is_reserved(&key("command+shift+space"), &mac_chords()));
    }

    #[test]
    fn rejects_modifier_only_shortcut_without_side() {
        assert_eq!(shortcut::parse("command"), Err(ShortcutError::MissingKey("command".into())));
    }

    #[test]
    fn caps_lock_is_no_longer_a_one_shot_trigger() {
        // Caps Lock is a latch, not a momentary press, so on its own it is a chord with no key.
        assert_eq!(shortcut::parse("caps-lock"), Err(ShortcutError::MissingKey("caps-lock".into())));
    }
}
