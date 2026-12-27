//! One settings file serves two systems, and each keeps the ids of its own input sources in a field of its own. A
//! system reads and writes its field and leaves the other's as it is, whatever that holds.

use cmdime_core::json;
use cmdime_core::model::{Config, InputSource, Platform};
use cmdime_core::store::{self, BackUp, Reloaded, Unreadable};
use serde_json::{Value, json};
use std::path::Path;

/// A system, its field with an id of its own, and the other one's field.
struct Side {
    platform: Platform,
    own: &'static str,
    id: &'static str,
    others: &'static str,
}

const MAC: Side = Side { platform: Platform::Mac, own: "preferredIDs", id: "com.apple.keylayout.ABC", others: "windowsPreferredIDs" };
const WINDOWS: Side = Side { platform: Platform::Windows, own: "windowsPreferredIDs", id: "0409:00000409", others: "preferredIDs" };
const SIDES: [(Side, Side); 2] = [(MAC, WINDOWS), (WINDOWS, MAC)];

impl Side {
    fn try_read(&self, file: &Value) -> Result<(Config, usize), Unreadable> {
        store::read_for(self.platform, file.to_string().as_bytes())
    }

    fn read(&self, file: &Value) -> Config {
        self.try_read(file).unwrap_or_else(|why| panic!("{file}: {}", why.reason)).0
    }

    fn ids(&self, file: &Value) -> Vec<String> {
        self.read(file).preference(&"english".into()).preferred_ids
    }

    fn saved(&self, config: &Config, on_disk: Option<&Value>) -> Value {
        let on_disk = on_disk.map(|file| file.to_string());
        let (text, backup) = store::save_for(self.platform, config, on_disk.as_deref().map(str::as_bytes));
        assert_eq!(backup, None);
        serde_json::from_str(&text).unwrap()
    }

    fn reload(&self, file: &Value, applied: &Config) -> Reloaded {
        store::reload_for(self.platform, Some(file.to_string().as_bytes()), applied)
    }

    /// The settings of a file with another choice of this system's for a slot.
    fn choosing(&self, file: &Value, slot: &str, id: &str) -> Config {
        let mut config = self.read(file);
        config.input_sources.get_mut(slot).unwrap().preferred_ids = vec![id.to_owned()];
        config
    }
}

/// A file as this version writes it, with things in it that this version does not know.
fn settings() -> Value {
    let mut file = MAC.saved(&Config::empty(), None);
    file["slots"] = json!([
        { "id": "english", "name": "English", "tintHex": "#4D8CFF" },
        { "id": "japanese", "name": "Japanese", "tintHex": "#E3574A" }
    ]);
    file["bindings"] = json!([{ "future": 1 }]);
    file["future"] = json!({ "keep": [true, null] });
    file["inputSources"] = json!({
        "english": english(json!([MAC.id]), json!([WINDOWS.id])),
        "japanese": {
            "preferredIDs": ["com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"], "windowsPreferredIDs": ["0411:00000411"],
            "languagePrefixes": [], "nameContains": [], "fallbackLanguage": "ja"
        }
    });
    file
}

fn english(mac: Value, windows: Value) -> Value {
    json!({
        "preferredIDs": mac, "windowsPreferredIDs": windows, "languagePrefixes": [], "nameContains": [],
        "fallbackLanguage": "en", "futureField": { "keep": [5, "text"] }
    })
}

/// The file with a field of the English slot set, or taken out.
fn with(file: &Value, field: &str, value: Option<Value>) -> Value {
    let mut file = file.clone();
    let slot = file["inputSources"]["english"].as_object_mut().unwrap();
    match value {
        Some(value) => slot.insert(field.to_owned(), value),
        None => slot.remove(field),
    };
    file
}

/// What the field of the other system may hold: a list, no list, or something of a version to come.
fn foreign() -> [Option<Value>; 7] {
    [
        Some(json!(["theirs", "other", "theirs"])),
        Some(json!([])),
        Some(json!({ "next": 3 })),
        Some(json!("future")),
        Some(json!([1, null])),
        Some(json!(null)),
        None,
    ]
}

#[test]
fn a_system_reads_its_own_ids_and_never_the_others() {
    for (side, _) in &SIDES {
        for theirs in foreign() {
            for (own, expected) in [
                (Some(json!([side.id, "two"])), vec![side.id, "two"]),
                (Some(json!([])), vec![]),
                (Some(json!(null)), vec![]),
                (None, vec![]),
            ] {
                let file = with(&with(&settings(), side.others, theirs.clone()), side.own, own.clone());
                assert_eq!(side.ids(&file), expected, "{} {own:?} beside {theirs:?}", side.own);
            }
        }
    }
}

#[test]
fn a_save_writes_its_own_ids_and_keeps_everything_else_as_it_was() {
    for (side, _) in &SIDES {
        for theirs in foreign() {
            for own in [Some(json!([side.id, "two"])), Some(json!([])), Some(json!(null)), None] {
                let file = with(&with(&settings(), side.others, theirs.clone()), side.own, own.clone());
                // A list that is not there or null is written as the empty one it was read as.
                let expected = with(&file, side.own, own.clone().filter(|own| !own.is_null()).or(Some(json!([]))));
                let config = side.read(&file);
                for on_disk in [None, Some(&file)] {
                    let place = format!("{} {own:?} beside {theirs:?}, on disk {}", side.own, on_disk.is_some());
                    assert_eq!(side.saved(&config, on_disk), expected, "{place}");
                }
            }
        }
    }
}

#[test]
fn a_new_choice_changes_one_field_and_nothing_for_the_other_system() {
    for (side, other) in &SIDES {
        let file = settings();
        let config = side.choosing(&file, "english", "chosen");
        for on_disk in [None, Some(&file)] {
            let next = side.saved(&config, on_disk);
            assert_eq!(next, with(&file, side.own, Some(json!(["chosen"]))), "{}", side.own);
            assert_eq!(other.read(&next), other.read(&file), "{}", side.own);
        }
    }
}

#[test]
fn two_slots_that_exchange_their_sources_keep_the_ids_of_the_other_system() {
    let source =
        |id: &str, language: &str| InputSource { id: id.into(), name: id.into(), languages: vec![language.into()], is_selectable: true };
    let file = settings();
    for (side, _) in &SIDES {
        let config = side.read(&file);
        let of = |slot: &str| config.preference(&slot.into()).preferred_ids[0].clone();
        let sources = [source(&of("english"), "en"), source(&of("japanese"), "ja")];
        let next = side.saved(&config.swapping_sources(&"english".into(), &"japanese".into(), &sources).unwrap(), None);
        for (slot, others) in [("english", "japanese"), ("japanese", "english")] {
            let (before, after) = (&file["inputSources"], &next["inputSources"]);
            assert_eq!(after[slot][side.own], before[others][side.own], "{slot} {}", side.own);
            assert_eq!(after[slot][side.others], before[slot][side.others], "{slot} {}", side.others);
        }
    }
}

/// The settings in memory are from before the other system changed its list.
#[test]
fn a_save_takes_the_others_ids_from_the_file_as_it_is_now() {
    for (side, _) in &SIDES {
        for before in foreign() {
            let file = with(&settings(), side.others, before.clone());
            let config = side.choosing(&file, "english", "chosen");
            for now in foreign() {
                let on_disk = with(&file, side.others, now.clone());
                let expected = with(&on_disk, side.own, Some(json!(["chosen"])));
                assert_eq!(side.saved(&config, Some(&on_disk)), expected, "{} from {before:?} to {now:?}", side.others);
            }
        }
    }
}

#[test]
fn both_systems_change_the_file_in_either_order_and_neither_loses_a_choice() {
    let file = settings();
    let expected = with(&with(&file, MAC.own, Some(json!(["mac"]))), WINDOWS.own, Some(json!(["windows"])));
    // Each has the settings from before the other's change.
    let mac = MAC.choosing(&file, "english", "mac");
    let windows = WINDOWS.choosing(&file, "english", "windows");
    assert_eq!(WINDOWS.saved(&windows, Some(&MAC.saved(&mac, Some(&file)))), expected);
    assert_eq!(MAC.saved(&mac, Some(&WINDOWS.saved(&windows, Some(&file)))), expected);
}

#[test]
fn a_reload_applies_a_change_of_its_own_ids() {
    for (side, _) in &SIDES {
        let lists = [
            (Some(json!([side.id])), vec![side.id.to_owned()]),
            (Some(json!(["chosen", side.id])), vec!["chosen".to_owned(), side.id.to_owned()]),
            (Some(json!([])), vec![]),
            (Some(json!(null)), vec![]),
            (None, vec![]),
        ];
        for (before, held) in &lists {
            let applied = side.read(&with(&settings(), side.own, before.clone()));
            for (now, expected) in &lists {
                let file = with(&settings(), side.own, now.clone());
                let place = format!("{} from {before:?} to {now:?}", side.own);
                match side.reload(&file, &applied) {
                    Reloaded::Unchanged => assert_eq!(held, expected, "{place}"),
                    Reloaded::Apply { config, unread_bindings } => {
                        assert_ne!(held, expected, "{place}");
                        assert_eq!(config.preference(&"english".into()).preferred_ids, *expected, "{place}");
                        assert_eq!(unread_bindings, 1, "{place}");
                    }
                    Reloaded::Unreadable(why) => panic!("{place}: {}", why.reason),
                }
            }
        }
    }
}

#[test]
fn a_reload_passes_over_a_change_of_the_others_ids_and_its_own_save() {
    for (side, other) in &SIDES {
        let file = settings();
        let applied = side.read(&file);
        for theirs in foreign() {
            let now = with(&file, side.others, theirs.clone());
            assert_eq!(side.reload(&now, &applied), Reloaded::Unchanged, "{} {theirs:?}", side.others);
        }
        let by_the_other = other.saved(&other.choosing(&file, "english", "chosen"), Some(&file));
        assert_eq!(side.reload(&by_the_other, &applied), Reloaded::Unchanged, "saved with {}", other.own);

        let config = side.choosing(&file, "english", "chosen");
        assert_eq!(side.reload(&side.saved(&config, Some(&file)), &config), Reloaded::Unchanged, "{}", side.own);
        assert_eq!(store::reload_for(side.platform, None, &applied), Reloaded::Unchanged);
    }
}

/// The reason goes into issues, so it names the field and gives nothing of what is in it.
#[test]
fn ids_that_do_not_read_are_told_by_their_own_field_and_without_their_value() {
    for (side, other) in &SIDES {
        for (own, below, problem, missing) in [
            (json!("marker"), "", "expected a list, found text", false),
            (json!({ "marker": "marker" }), "", "expected a list, found an object", false),
            (json!(["marker", 7, "marker"]), ".1", "expected text, found a number", false),
            (json!([null]), ".0", "expected text, found null", true),
        ] {
            let file = with(&settings(), side.own, Some(own));
            let reason = format!("inputSources.english.{}{below} has the wrong shape ({problem})", side.own);
            let why = Unreadable { reason, missing };
            assert_eq!(side.try_read(&file).unwrap_err(), why);

            let applied = side.read(&settings());
            assert_eq!(side.reload(&file, &applied), Reloaded::Unreadable(why));
            let (text, backup) = store::save_for(side.platform, &applied, Some(file.to_string().as_bytes()));
            assert_eq!(backup, Some(BackUp::Unreadable), "{file}");
            assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), settings());

            // To the other system it is a file like any other.
            assert_eq!(other.read(&file), other.read(&settings()), "{file}");
        }
    }
}

#[test]
fn what_is_wrong_outside_the_ids_is_told_the_same_on_both_systems() {
    let mut broken = Vec::new();
    for value in [json!(null), json!("marker"), json!([1]), json!({ "english": 1 }), json!({ "english": null })] {
        let mut file = settings();
        file["inputSources"] = value;
        broken.push(file);
    }
    for field in ["languagePrefixes", "nameContains", "fallbackLanguage"] {
        broken.push(with(&settings(), field, Some(json!(5))));
    }
    for file in broken {
        let why = store::read(file.to_string().as_bytes()).unwrap_err();
        assert!(!why.reason.contains("marker"), "{}", why.reason);
        for (side, _) in &SIDES {
            assert_eq!(side.try_read(&file).unwrap_err(), why, "{file}");
        }
    }
}

/// The settings files the Swift implementation was asked about: with a system named, macOS reads and writes them as
/// it does without, and Windows differs in nothing but whose ids it takes. So one whose macOS ids are no list is a
/// good file there.
#[test]
fn the_sample_files_differ_between_the_systems_only_in_the_ids() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/config");
    let (mut on_both, mut on_windows_only) = (0, 0);
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy();
        let file = std::fs::read(&path).unwrap();
        let mac = store::read(&file);
        assert_eq!(store::read_for(Platform::Mac, &file), mac, "{name}");
        let windows = store::read_for(Platform::Windows, &file);
        let (mac, unread) = match mac {
            Ok(mac) => mac,
            Err(why) if why.reason.contains(".preferredIDs") => {
                assert!(windows.is_ok(), "{name}: {windows:?}");
                on_windows_only += 1;
                continue;
            }
            Err(why) => {
                assert_eq!(windows, Err(why), "{name}");
                continue;
            }
        };
        on_both += 1;
        assert_eq!(store::save_for(Platform::Mac, &mac, Some(&file)), store::save(&mac, Some(&file)), "{name}");
        let other = Config { shows_caps_lock: !mac.shows_caps_lock, ..mac.clone() };
        for applied in [&mac, &mac.migrated(), &other] {
            let decision = store::reload(Some(&file), applied);
            assert_eq!(store::reload_for(Platform::Mac, Some(&file), applied), decision, "{name}");
        }

        let (windows, unread_on_windows) = windows.unwrap_or_else(|why| panic!("{name}: {}", why.reason));
        assert_eq!(unread_on_windows, unread, "{name}");
        let (text, backup) = store::save_for(Platform::Windows, &windows, Some(&file));
        let (expected, expected_backup) = store::save(&mac, Some(&file));
        assert_eq!(backup, expected_backup, "{name}");
        let mut written: Value = serde_json::from_str(&text).unwrap();
        let mut expected: Value = serde_json::from_str(&expected).unwrap();
        let stored = json::parse(&json::text_of(&file).unwrap()).unwrap();
        for (slot, preference) in written["inputSources"].as_object_mut().unwrap() {
            let preference = preference.as_object_mut().unwrap();
            assert_eq!(preference.remove("windowsPreferredIDs"), Some(json!([])), "{name} {slot}");
            let ids = preference.remove("preferredIDs");
            assert_eq!(ids.as_ref(), stored["inputSources"][slot].get("preferredIDs"), "{name} {slot}");
            expected["inputSources"][slot].as_object_mut().unwrap().remove("preferredIDs");
        }
        assert_eq!(written, expected, "{name}");
    }
    assert!(on_both > 0 && on_windows_only > 0, "{on_both} {on_windows_only}");
}
