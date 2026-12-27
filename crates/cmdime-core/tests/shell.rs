//! What the Mac app asks beside the recorded calls: lookups, single facts, and App Memory one step at a time.

use cmdime_core::api::call;
use serde_json::{Value, json};

const NOTES: &str = "com.apple.Notes";
const ABC: &str = "com.apple.keylayout.ABC";
const KANA: &str = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese";
const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";

fn ok(name: &str, input: Value) -> Value {
    let mut answer = call(name, &input, None);
    assert!(answer.get("error").is_none(), "{name}: {answer}");
    answer["ok"].take()
}

#[test]
fn a_rule_is_found_by_what_it_is_for() {
    let app = json!({ "app": NOTES, "kind": "slot", "slot": "chinese", "rememberInstead": false });
    let website = json!({ "match": "domain", "domain": "example.jp", "subdomains": true, "kind": "keepAsIs" });
    let mut config = ok("config.default", json!({}));
    config["appRules"] = json!([app]);
    config["websiteRules"] = json!([website]);
    assert_eq!(ok("rules.app", json!({ "config": config, "app": NOTES })), app);
    assert_eq!(ok("rules.app", json!({ "config": config, "app": "com.apple.mail" })), Value::Null);
    assert_eq!(ok("rules.website", json!({ "config": config, "domain": "example.jp" })), website);
    assert_eq!(ok("rules.website", json!({ "config": config, "domain": "sub.example.jp" })), Value::Null, "the rule, not its hosts");

    let rules = json!([{ "name": "vim", "kind": "keep" }, { "name": "vim", "kind": "slot", "slot": "english" }]);
    assert_eq!(ok("rules.program", json!({ "rules": rules, "name": "vim" })), rules[1], "the later one holds");
    assert_eq!(ok("rules.program", json!({ "rules": rules, "name": "Vim" })), Value::Null);
}

#[test]
fn a_host_finds_the_rule_that_covers_it_not_another_of_the_same_domain() {
    let rules = json!([
        { "match": "domain", "domain": "example.jp", "subdomains": true, "kind": "slot", "slot": "english" },
        { "match": "domain", "domain": "example.jp", "subdomains": false, "kind": "keepAsIs" },
    ]);
    let covering = |host: &str| ok("rules.matching", json!({ "host": host, "rules": rules }));
    assert_eq!(covering("www.example.jp"), rules[0], "the later one has no subdomains");
    assert_eq!(covering("example.jp"), rules[1]);
    assert_eq!(covering("example.com"), Value::Null);
}

#[test]
fn a_later_rule_for_the_same_thing_takes_the_place_of_the_first() {
    let website =
        |domain: &str, subdomains: bool| json!({ "match": "domain", "domain": domain, "subdomains": subdomains, "kind": "keepAsIs" });
    let rules = json!([website("a.example", false), website("b.example", true), website("a.example", true)]);
    assert_eq!(ok("rules.onePerDomain", json!({ "rules": rules })), json!([website("a.example", true), website("b.example", true)]));

    let program = |name: &str, slot: &str| json!({ "name": name, "kind": "slot", "slot": slot });
    let rules = json!([program("vim", "english"), program("zsh", "english"), program("vim", "chinese")]);
    assert_eq!(ok("rules.onePerName", json!({ "rules": rules })), json!([program("vim", "chinese"), program("zsh", "english")]));
}

#[test]
fn a_page_or_program_rule_says_what_it_selects() {
    let settings = json!({
        "slotIDs": ["chinese"],
        "websiteRules": [{ "domain": "example.cn", "kind": "slot", "slot": "chinese" }],
        "programRules": [{ "name": "vim", "kind": "keep" }, { "name": "zsh", "kind": "slot", "slot": "deleted" }],
    });
    let of = |settings: &Value, kind: &str, key: &str| ok("rules.ofPage", json!({ "settings": settings, "kind": kind, "key": key }));
    assert_eq!(of(&settings, "browser", "example.cn"), json!({ "kind": "slot", "slot": "chinese" }));
    assert_eq!(of(&settings, "browser", "vim"), Value::Null, "a program's rule is not a page's");
    assert_eq!(of(&settings, "terminal", "vim"), json!({ "kind": "none" }));
    assert_eq!(of(&settings, "terminal", "zsh"), json!({ "kind": "none" }), "the slot is gone");
    let mut paused = settings;
    paused["programRulesPaused"] = json!(true);
    assert_eq!(of(&paused, "terminal", "vim"), Value::Null);
}

#[test]
fn a_launcher_counts_as_an_app_though_it_is_not_a_regular_one() {
    let counts = |app: Value, is_regular: bool| ok("catalog.countsAsApp", json!({ "app": app, "isRegular": is_regular }));
    assert_eq!(counts(json!("com.raycast.macos"), false), true);
    assert_eq!(counts(json!(NOTES), true), true);
    assert_eq!(counts(json!("com.apple.controlcenter"), false), false);
    assert_eq!(counts(Value::Null, false), false);
}

#[test]
fn a_look_later_than_the_longest_delay_does_not_date_the_change_it_finds() {
    let longest = ok("launcher.maximumLookDelay", json!({})).as_f64().unwrap();
    let changed_after = |delay: f64| {
        let steps = json!([
            { "step": "read", "read": { "kind": "other" }, "at": 1.0 },
            { "step": "look", "read": { "kind": "launcher", "pid": 29 }, "pressedAt": 2.0, "begunAt": 2.0, "endedAt": 2.0 + delay },
        ]);
        ok("launcher.replay", json!({ "steps": steps }))[1]["changedAfter"].clone()
    };
    assert_eq!(changed_after(longest / 2.0), 1.0);
    assert_eq!(changed_after(longest * 2.0), Value::Null);
}

#[test]
fn the_recipe_file_is_read_from_its_bytes() {
    let text = r#"{"recipes": [{"sourceIDPrefix": "com.example.im", "strategy": "select"}, 7]}"#;
    let from_text = ok("recipe.readFile", json!({ "text": text }));
    let read = |bytes: &[u8]| call("recipe.readFile", &json!({}), Some(bytes))["ok"].take();
    assert_eq!(read(text.as_bytes()), from_text);
    let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    assert_eq!(read(&utf16), from_text);
    for bytes in [&b""[..], b"not json", b"\xC3\x28", b"\xEF\xBB\xBF\xEF\xBB\xBF{\"recipes\": []}"] {
        assert_eq!(read(bytes), json!({ "recipes": [], "problems": [{ "kind": "invalidFile" }] }), "{bytes:?}");
    }
}

#[test]
fn a_restore_on_its_way_is_not_a_trigger() {
    let is_pending = |moment: Value| ok("memory.isTriggerPending", json!({ "moment": moment }));
    assert_eq!(is_pending(json!({})), false);
    assert_eq!(is_pending(json!({ "isOwnSwitchPending": true })), true);
    assert_eq!(is_pending(json!({ "isOwnSwitchPending": true, "isRestorePending": true })), false);
}

/// One step of App Memory, with only the slots a caller names: of the sources the last answer said and of
/// the one selected now.
fn step(held: &Value, event: &str, mut fields: Value) -> Value {
    let slot = |source: &str| match source {
        ABC => "english",
        PINYIN => "chinese",
        KANA => "japanese",
        _ => panic!("a slot of {source}"),
    };
    let compared = held["comparedSources"].as_array().unwrap().iter().chain(fields.get("current")).filter_map(Value::as_str);
    fields["slotOfSource"] = compared.map(|source| (source.to_owned(), json!(slot(source)))).collect();
    fields["event"] = json!(event);
    fields["state"] = held["state"].clone();
    ok("memory.step", fields)
}

/// Each of these is under a rule for the slot of the source it is compared by, so nothing is selected.
#[test]
fn the_sources_a_step_compares_are_named_before_it() {
    let rule = |app: &str, slot: &str| json!({ "app": app, "kind": "slot", "slot": slot });
    let new = |mut settings: Value| {
        settings["slotIDs"] = json!(["english", "chinese", "japanese"]);
        ok("memory.new", json!({ "ownApp": "own", "front": NOTES, "settings": settings }))
    };

    // A program read after a prefix key changed the source, by the source the terminal came forward with.
    let held = new(json!({ "programRules": [{ "name": "vim", "kind": "slot", "slot": "chinese" }] }));
    let held = step(&held, "appActivated", json!({ "app": "t", "surface": { "kind": "terminal", "pid": 7 }, "current": PINYIN }));
    let held = step(&held, "sourceChanged", json!({ "source": ABC }));
    let program = json!({ "pid": 7, "generation": 1, "sequence": 1, "context": { "kind": "rule", "key": "vim" } });
    let read = step(&held, "pageRead", json!({ "kind": "terminal", "reading": program, "current": ABC }));
    assert_eq!(read["restore"], json!({ "kind": "none" }));

    // An app that comes forward while a restore is on its way, by the source from before that restore.
    let put_back = json!({ "kind": "putBack", "sourceID": PINYIN });
    let held = new(json!({ "rules": [rule("a", "japanese"), rule("b", "chinese")] }));
    let held = step(&held, "appActivated", json!({ "app": "a", "current": PINYIN }));
    let restoring = json!({ "isOwnSwitchPending": true, "isRestorePending": true });
    let held = step(&held, "switchConfirmed", json!({ "source": KANA, "moment": restoring }));
    assert_eq!(step(&held, "appActivated", json!({ "app": "b", "current": KANA, "moment": restoring }))["restore"], put_back);

    // An app whose launcher panel closes over a trigger pressed in it, by the last source that was settled.
    let held = new(json!({ "rules": [rule(NOTES, "chinese")] }));
    let held = step(&held, "sourceChanged", json!({ "source": PINYIN }));
    let held = step(&held, "appActivated", json!({ "app": "com.raycast.macos", "current": PINYIN, "panelChangedAfter": 1.0 }));
    let trigger = json!({ "isOwnSwitchPending": true, "triggerPressedAt": 2.0 });
    let closed = json!({ "app": NOTES, "current": ABC, "moment": trigger, "panelChangedAfter": 3.0 });
    assert_eq!(step(&held, "appActivated", closed)["restore"], put_back);
}
