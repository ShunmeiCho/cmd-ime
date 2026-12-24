//! An accented letter comes as one code point or as a letter and a mark, and Swift takes the two for the
//! same text. So does the core wherever it looks something up by a name, a domain or the start of an id.
//! Each test repeats the recorded cases it names.

use cmdime_core::api::call;
use cmdime_core::model::Config;
use cmdime_core::rules::{ProgramRule, RuleTarget, WebsiteRule};
use serde_json::{Value, json};

const COMPOSED: &str = "caf\u{e9}";
const DECOMPOSED: &str = "cafe\u{301}";

fn ok(name: &str, input: Value) -> Value {
    let mut answer = call(name, &input, None);
    assert!(answer.get("error").is_none(), "{name}: {answer}");
    answer["ok"].take()
}

/// How a source is reached, with one recipe of the user's: 30 ms after Kana.
fn plan(prefix: &str, target: &str) -> Value {
    let source =
        |id: &str, language: &str| json!({ "id": id, "localizedName": "Made up", "languages": [language], "isSelectCapable": true });
    ok(
        "recipe.plan",
        json!({
            "current": source("com.apple.keylayout.ABC", "en"),
            "target": source(&format!("{target}.im"), "ja"),
            "recipes": [{ "sourceIDPrefix": prefix, "strategy": "kanaThenSelect", "delayMs": 30 }],
        }),
    )
}

fn domain_for(host: &str, domain: &str) -> Value {
    ok("rules.forHost", json!({ "host": host, "rules": [{ "match": "domain", "domain": domain, "subdomains": true, "kind": "keepAsIs" }] }))
}

#[test]
fn a_recipe_with_a_mark_finds_a_source_with_the_letter() {
    assert_eq!(plan(DECOMPOSED, COMPOSED)["delayMs"], 30); // recipe-m-0024
}

#[test]
fn a_recipe_with_the_letter_finds_a_source_with_a_mark() {
    assert_eq!(plan(COMPOSED, DECOMPOSED)["delayMs"], 30); // recipe-m-0025
}

#[test]
fn a_recipe_without_the_accent_does_not_find_a_source_with_a_mark() {
    assert_eq!(plan("cafe", DECOMPOSED), json!({ "strategy": "select", "delayMs": 60, "needsKana": false })); // recipe-m-0026
}

#[test]
fn the_first_of_several_recipes_that_fits_wins_whichever_way_it_is_written() {
    // recipe-r-0095
    let plan = ok(
        "recipe.plan",
        json!({
            "current": { "id": "com.google.inputmethod.Japanese.base", "localizedName": "\u{3042}", "languages": ["_ja"], "isSelectCapable": true },
            "target": { "id": format!("{DECOMPOSED}.im"), "localizedName": "A", "languages": ["zh-Hant"], "isSelectCapable": true },
            "recipes": [
                { "sourceIDPrefix": COMPOSED, "strategy": "select", "delayMs": 499 },
                { "sourceIDPrefix": "", "strategy": "kanaThenSelect", "delayMs": -500 },
                { "sourceIDPrefix": "dev.ensa", "strategy": "select", "delayMs": 0 },
            ],
        }),
    );
    assert_eq!(plan, json!({ "strategy": "select", "delayMs": 499, "needsKana": false }));
}

#[test]
fn a_website_rule_covers_its_domain_whichever_way_it_is_written() {
    assert_eq!(domain_for(&format!("{COMPOSED}.com"), &format!("{DECOMPOSED}.com")), json!(format!("{DECOMPOSED}.com"))); // rules-m-0076
}

#[test]
fn a_website_rule_covers_a_subdomain_whichever_way_it_is_written() {
    assert_eq!(domain_for(&format!("x.{COMPOSED}.com"), &format!("{DECOMPOSED}.com")), json!(format!("{DECOMPOSED}.com"))); // rules-m-0077
}

#[test]
fn a_herdr_machine_is_known_by_its_host_and_this_one_left_out_whichever_way_it_is_written() {
    for (host, title) in BOTH_WAYS {
        let machines = json!([{ "id": "m7", "label": "x", "target": format!("me@{host}.local"), "isEnabled": true, "isSelected": false }]);
        assert_eq!(ok("herdr.machine", json!({ "name": title, "machines": machines })), "m7");
        assert_eq!(ok("herdr.machine", json!({ "name": title, "local": host, "machines": machines })), Value::Null);
    }
}

#[test]
fn a_herdr_machine_is_known_by_its_label_whichever_way_it_is_written() {
    // rules-m-0283
    let machines = json!([{ "id": "m7", "label": COMPOSED, "target": "x", "isEnabled": true, "isSelected": false }]);
    assert_eq!(ok("herdr.machine", json!({ "name": DECOMPOSED, "machines": machines })), "m7");
}

const BOTH_WAYS: [(&str, &str); 2] = [(COMPOSED, DECOMPOSED), (DECOMPOSED, COMPOSED)];

/// The default settings with one value in them set.
fn settings(place: &str, value: Value) -> Value {
    let mut config = ok("config.default", json!({}));
    let (parent, key) = place.rsplit_once('/').unwrap();
    config.pointer_mut(parent).unwrap_or_else(|| panic!("{place}"))[key] = value;
    config
}

/// How the Chinese slot, which goes by one fragment of a name, finds the only source there is.
fn tier(fragment: &str, name: &str) -> Value {
    let config = settings("/inputSources/chinese", json!({ "preferredIDs": [], "languagePrefixes": [], "nameContains": [fragment] }));
    let source = json!({ "id": "com.example.spelled", "localizedName": name, "languages": ["ja"], "isSelectCapable": true });
    ok("match.find", json!({ "config": config, "slot": "chinese", "sources": [source] }))["tier"].take()
}

#[test]
fn a_source_is_found_by_part_of_its_name_whichever_way_it_is_written() {
    assert_eq!(tier("\u{30ab}\u{3099}", "\u{30ac}"), "nameContains"); // slots-m-0203
    assert_eq!(tier("\u{30ac}", "\u{30ab}\u{3099}"), "nameContains"); // slots-m-0204
}

#[test]
fn part_of_a_letter_is_not_part_of_a_name() {
    assert_eq!(tier("\u{30ab}", "\u{30ab}\u{3099}\u{5165}\u{529b}"), "none"); // slots-m-0205
    assert_eq!(tier("cafe", DECOMPOSED), "none"); // slots-m-0206
}

#[test]
fn a_preferred_source_stays_with_the_slot_whose_name_rule_it_fits_whichever_way_it_is_written() {
    let rules = |ids: &[&str], fragment: &str| json!({ "preferredIDs": ids, "languagePrefixes": [], "nameContains": [fragment] });
    for (fragment, name) in BOTH_WAYS {
        let mut config = settings("/inputSources/chinese", rules(&["com.example.spelled"], fragment));
        config["inputSources"]["english"] = rules(&[], "made up");
        let source =
            json!({ "id": "com.example.spelled", "localizedName": format!("Made up {name}"), "languages": [], "isSelectCapable": true });
        let kept = ok("match.sanitize", json!({ "config": config, "sources": [source] }));
        let config = if kept["config"].is_null() { &kept } else { &kept["config"] };
        assert_eq!(config["inputSources"]["chinese"]["preferredIDs"], json!(["com.example.spelled"]), "{fragment:?}");
    }
}

#[test]
fn a_slot_name_is_taken_whichever_way_it_is_written() {
    let config = settings("/slots/0/name", json!(COMPOSED));
    let other = config["slots"][1]["id"].clone();
    for name in [DECOMPOSED, "CAFE\u{301}"] {
        // slots-m-0207, slots-m-0208
        let answer = call("slots.rename", &json!({ "config": config, "slot": other, "name": name }), None);
        assert_eq!(answer["error"], "duplicateName", "{name}");
    }
}

#[test]
fn a_slot_is_found_by_its_name_whichever_way_it_is_written() {
    // slots-m-0209
    let config = settings("/slots/0/name", json!(COMPOSED));
    assert_eq!(ok("slots.find", json!({ "config": config, "query": DECOMPOSED })), config["slots"][0]["id"]);
}

/// One list of rules after a change, empty when the settings leave it out.
fn rules_after(name: &str, input: Value, list: &str) -> Value {
    let mut answer = ok(name, input);
    let config = if answer["config"].is_null() { &mut answer } else { &mut answer["config"] };
    if config[list].is_null() { json!([]) } else { config[list].take() }
}

#[test]
fn a_program_rule_is_replaced_and_removed_whichever_way_it_is_written() {
    for (kept, given) in BOTH_WAYS {
        let config = settings("/programRules", json!([{ "name": kept, "kind": "slot", "slot": "english" }]));
        let rule = json!({ "name": given, "kind": "keep" });
        // rules-m-0289, rules-m-0292
        assert_eq!(rules_after("rules.setProgram", json!({ "config": config, "rule": rule }), "programRules"), json!([rule]));
        // rules-m-0290, rules-m-0293
        assert_eq!(rules_after("rules.removeProgram", json!({ "config": config, "name": given }), "programRules"), json!([]));
    }
}

#[test]
fn a_program_has_its_rule_whichever_way_it_is_written() {
    for (kept, running) in BOTH_WAYS {
        // rules-m-0291, rules-m-0294
        let rules = json!([{ "name": kept, "kind": "slot", "slot": "english" }]);
        let context = ok("rules.programContext", json!({ "program": running, "rules": rules }));
        assert_eq!(context, json!({ "kind": "rule", "key": running }));
    }
}

#[test]
fn a_website_rule_is_replaced_and_removed_whichever_way_it_is_written() {
    for (kept, given) in BOTH_WAYS.map(|(a, b)| (format!("{a}.com"), format!("{b}.com"))) {
        let rule = json!({ "match": "domain", "domain": kept, "subdomains": true, "kind": "slot", "slot": "english" });
        let config = settings("/websiteRules", json!([rule]));
        let rule = json!({ "match": "domain", "domain": given, "subdomains": true, "kind": "keepAsIs" });
        // rules-m-0295, rules-m-0297
        assert_eq!(rules_after("rules.setWebsite", json!({ "config": config, "rule": rule }), "websiteRules"), json!([rule]));
        // rules-m-0296, rules-m-0298
        assert_eq!(rules_after("rules.removeWebsite", json!({ "config": config, "domain": given }), "websiteRules"), json!([]));
    }
}

#[test]
fn a_settings_file_with_a_rule_written_both_ways_has_it_once() {
    for (first, second) in BOTH_WAYS {
        let mut config =
            settings("/programRules", json!([{ "name": first, "kind": "keep" }, { "name": second, "kind": "slot", "slot": "english" }]));
        let website =
            |name: &str, kind: &str| json!({ "match": "domain", "domain": format!("{name}.com"), "subdomains": true, "kind": kind });
        let mut later = website(second, "slot");
        later["slot"] = json!("english");
        config["websiteRules"] = json!([website(first, "keepAsIs"), later]);
        for list in ["programRules", "websiteRules"] {
            let last = json!([config[list][1]]);
            assert_eq!(rules_after("config.migrated", json!({ "config": config }), list), last);
        }
    }
}

#[test]
fn a_rule_is_looked_up_whichever_way_it_is_written() {
    for (kept, asked) in BOTH_WAYS {
        let config = Config::default()
            .setting_program_rule(ProgramRule::new(kept, RuleTarget::KeepAsIs))
            .setting_website_rule(WebsiteRule::new(kept, RuleTarget::KeepAsIs));
        assert!(config.program_rule(asked).is_some() && config.website_rule(asked).is_some());
    }
}

/// What is selected when the first look into an app finds something one of the user's rules is for.
fn restored(kind: &str, app: &str, rules: Value, key: &str) -> Value {
    let mut settings = json!({
        "programRules": [], "programRulesPaused": false, "readsHerdrMachinesOverSSH": false, "remembersPerApp": true,
        "restoresAfterPasswordField": true, "rules": [], "slotIDs": ["chinese", "english"], "websiteRules": [],
    });
    settings[if kind == "browser" { "websiteRules" } else { "programRules" }] = rules;
    let moment = json!({ "isOwnSwitchPending": false, "isRestorePending": false, "isSecureInputInFrontmostApp": false });
    let steps = json!([
        {
            "event": "appActivated", "app": app, "isRegular": true, "current": "com.example.layout", "moment": moment,
            "slotOfSource": {}, "surface": { "kind": kind, "pid": 7 },
        },
        {
            "event": "pageRead", "kind": kind, "current": "com.example.layout", "moment": moment, "slotOfSource": {},
            "reading": { "context": { "kind": "rule", "key": key }, "generation": 1, "pid": 7, "sequence": 1 },
        },
    ]);
    let input =
        json!({ "front": "com.example.before", "generation": 0, "ownApp": "dev.example.own", "settings": settings, "steps": steps });
    ok("memory.replay", input)[1]["restore"].take()
}

#[test]
fn the_page_in_front_has_its_rule_whichever_way_it_is_written() {
    // memory-m-0010
    for (kept, read) in BOTH_WAYS {
        let rule = json!({ "match": "domain", "domain": kept, "subdomains": true, "kind": "slot", "slot": "chinese" });
        assert_eq!(restored("browser", "com.apple.Safari", json!([rule]), read), json!({ "kind": "selectSlot", "slot": "chinese" }));
    }
}

#[test]
fn the_program_in_front_has_its_rule_whichever_way_it_is_written() {
    // memory-m-0011
    for (kept, read) in BOTH_WAYS {
        let rule = json!({ "name": kept, "kind": "slot", "slot": "english" });
        assert_eq!(restored("terminal", "com.mitchellh.ghostty", json!([rule]), read), json!({ "kind": "selectSlot", "slot": "english" }));
    }
}

#[test]
fn what_is_not_known_in_a_rule_stays_when_its_name_is_written_the_other_way() {
    // T2, which the Swift version did not have.
    for (kept, given) in BOTH_WAYS {
        let rules = |name: &str| {
            let website = json!([{ "match": "domain", "domain": format!("{name}.com"), "subdomains": true, "kind": "keepAsIs" }]);
            (website, json!([{ "name": name, "kind": "keep" }]))
        };
        let mut file = ok("config.default", json!({}));
        (file["websiteRules"], file["programRules"]) = rules(kept);
        file["websiteRules"][0]["future"] = json!("website");
        file["programRules"][0]["future"] = json!("program");
        let mut config = ok("config.default", json!({}));
        (config["websiteRules"], config["programRules"]) = rules(given);
        let saved = call("config.save", &json!({ "config": config }), Some(&serde_json::to_vec(&file).unwrap()));
        let written: Value = serde_json::from_str(saved["ok"]["text"].as_str().unwrap()).unwrap();
        for (list, key, name) in [("websiteRules", "domain", format!("{given}.com")), ("programRules", "name", given.to_owned())] {
            assert_eq!(written[list][0]["future"], file[list][0]["future"], "{list}");
            assert_eq!(written[list][0][key], json!(name), "{list}");
        }
    }
}
