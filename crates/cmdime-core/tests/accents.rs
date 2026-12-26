//! An accented letter comes as one code point or as a letter and a mark, and Swift takes the two for the
//! same text. So does the core wherever it looks something up by a name, a domain or an id.
//! Each test repeats the recorded cases it names.

use cmdime_core::api::call;
use cmdime_core::model::Config;
use cmdime_core::rules::{AppRule, ProgramRule, RuleTarget, WebsiteRule};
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
            .setting_app_rule(AppRule::new(kept, RuleTarget::KeepAsIs))
            .setting_program_rule(ProgramRule::new(kept, RuleTarget::KeepAsIs))
            .setting_website_rule(WebsiteRule::new(kept, RuleTarget::KeepAsIs));
        assert!(config.app_rule(asked).is_some() && config.program_rule(asked).is_some() && config.website_rule(asked).is_some());
    }
}

/// App Memory after each step, with these settings: what it restores and what it says of itself.
fn replays(changed: Value, mut steps: Vec<Value>) -> Value {
    let mut settings = json!({
        "programRules": [], "programRulesPaused": false, "readsHerdrMachinesOverSSH": false, "remembersPerApp": true,
        "restoresAfterPasswordField": true, "rules": [], "slotIDs": ["chinese", "english"], "websiteRules": [],
    });
    settings.as_object_mut().unwrap().extend(changed.as_object().unwrap().clone());
    for step in &mut steps {
        if step["moment"].is_null() {
            step["moment"] = json!({ "isOwnSwitchPending": false, "isRestorePending": false, "isSecureInputInFrontmostApp": false });
        }
        step["slotOfSource"] = json!({});
    }
    let input =
        json!({ "front": "com.example.before", "generation": 0, "ownApp": "dev.example.own", "settings": settings, "steps": steps });
    ok("memory.replay", input)
}

/// What App Memory restores after each step, with one kind of rule set.
fn restores(list: &str, rules: Value, steps: Vec<Value>) -> Vec<Value> {
    replays(json!({ list: rules }), steps).as_array_mut().unwrap().iter_mut().map(|answer| answer["restore"].take()).collect()
}

fn in_a_password_field(mut step: Value) -> Value {
    step["moment"] = json!({ "isOwnSwitchPending": false, "isRestorePending": false, "isSecureInputInFrontmostApp": true });
    step
}

fn the_password_field_ends(current: &str) -> Value {
    json!({ "event": "secureInputEnded", "current": current })
}

fn comes_to_front(app: &str, current: &str) -> Value {
    json!({ "event": "appActivated", "app": app, "isRegular": true, "current": current })
}

fn is_changed_by_hand(source: &str, at: f64) -> Value {
    json!({ "event": "sourceChanged", "source": source, "at": at })
}

/// A look into the app in front finds something a rule of this name is for.
fn is_read(kind: &str, key: &str, generation: i64, sequence: i64) -> Value {
    let reading = json!({ "context": { "kind": "rule", "key": key }, "generation": generation, "pid": 7, "sequence": sequence });
    json!({ "event": "pageRead", "kind": kind, "current": "com.example.layout", "reading": reading })
}

fn has_surface(mut activation: Value, kind: &str) -> Value {
    activation["surface"] = json!({ "kind": kind, "pid": 7 });
    activation
}

/// What is selected when the first look into an app finds something one of the user's rules is for.
fn restored(kind: &str, app: &str, rules: Value, key: &str) -> Value {
    let list = if kind == "browser" { "websiteRules" } else { "programRules" };
    let steps = vec![has_surface(comes_to_front(app, "com.example.layout"), kind), is_read(kind, key, 1, 1)];
    restores(list, rules, steps)[1].take()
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
fn a_page_or_program_is_the_same_one_whichever_way_it_is_written() {
    let nothing = json!({ "kind": "none" });
    for (first, second) in BOTH_WAYS {
        // memory-m-0018: a choice by hand starts a new generation, whose first read only records the page.
        let rules = json!([{ "match": "domain", "domain": first, "subdomains": true, "kind": "slot", "slot": "chinese" }]);
        let steps = vec![
            has_surface(comes_to_front("com.apple.Safari", "com.example.layout"), "browser"),
            is_read("browser", first, 1, 1),
            is_changed_by_hand("com.example.other", 2.0),
            is_read("browser", first, 2, 2),
            is_read("browser", second, 2, 3),
        ];
        let restores_there = restores("websiteRules", rules, steps);
        assert_eq!((&restores_there[1]["slot"], &restores_there[4]), (&json!("chinese"), &nothing), "{first:?}");
        // memory-m-0013
        let rules = json!([{ "name": first, "kind": "slot", "slot": "english" }]);
        let steps = vec![
            has_surface(comes_to_front("com.mitchellh.ghostty", "com.example.layout"), "terminal"),
            is_read("terminal", first, 1, 1),
            is_changed_by_hand("com.example.other", 2.0),
            is_read("terminal", second, 1, 2),
        ];
        let restores_there = restores("programRules", rules, steps);
        assert_eq!((&restores_there[1]["slot"], &restores_there[3]), (&json!("english"), &nothing), "{first:?}");
    }
}

/// An app's own identifier, written these ways.
fn apps() -> [(String, String); 2] {
    BOTH_WAYS.map(|(a, b)| (format!("com.example.{a}"), format!("com.example.{b}")))
}

#[test]
fn an_app_rule_is_replaced_and_removed_whichever_way_the_app_is_written() {
    for (kept, given) in apps() {
        let config = settings("/appRules", json!([{ "app": kept, "kind": "slot", "slot": "english", "rememberInstead": false }]));
        let rule = json!({ "app": given, "kind": "keepAsIs", "rememberInstead": false });
        // rules-m-0301, rules-m-0304
        assert_eq!(rules_after("rules.setApp", json!({ "config": config, "rule": rule }), "appRules"), json!([rule]));
        // rules-m-0302, rules-m-0305
        assert_eq!(rules_after("rules.removeApp", json!({ "config": config, "app": given }), "appRules"), json!([]));
    }
}

#[test]
fn an_app_has_its_rule_whichever_way_it_is_written() {
    for (kept, running) in apps() {
        let rule = |app: &str, slot: &str| json!({ "app": app, "kind": "slot", "slot": slot, "rememberInstead": false });
        // memory-m-0014
        let steps = vec![comes_to_front(&running, "com.example.layout")];
        assert_eq!(restores("rules", json!([rule(&kept, "chinese")]), steps)[0], json!({ "kind": "selectSlot", "slot": "chinese" }));
        // rules-m-0303, rules-m-0306, and of two rules for one app the later one.
        let rules = json!([rule(&running, "chinese"), rule(&kept, "english")]);
        let settings = json!({ "rules": rules, "remembersPerApp": true, "slotIDs": ["chinese", "english"] });
        let answer = ok("rules.ofApp", json!({ "app": running, "settings": settings }));
        assert_eq!((&answer["target"]["slot"], &answer["usesMemory"]), (&json!("english"), &json!(false)));
    }
}

#[test]
fn what_an_app_used_is_remembered_whichever_way_the_app_is_written() {
    for (first, second) in apps() {
        // memory-m-0015
        let mut steps = vec![
            comes_to_front(&first, "com.example.layout"),
            is_changed_by_hand("com.example.other", 1.0),
            comes_to_front("com.example.chat", "com.example.other"),
            is_changed_by_hand("com.example.layout", 2.0),
            comes_to_front(&second, "com.example.layout"),
        ];
        let put_back = json!({ "kind": "select", "sourceID": "com.example.other" });
        assert_eq!(restores("rules", json!([]), steps.clone())[4], put_back);
        // Once forgotten under either name, it has nothing to go back to.
        let mut forgotten = steps.clone();
        forgotten.insert(4, json!({ "event": "forget", "app": second }));
        assert_eq!(restores("rules", json!([]), forgotten)[5], json!({ "kind": "none" }));
        // What it used last counts, however the app was written that time.
        steps.extend([
            is_changed_by_hand("com.example.third", 3.0),
            comes_to_front("com.example.chat", "com.example.third"),
            is_changed_by_hand("com.example.layout", 4.0),
            comes_to_front(&first, "com.example.layout"),
        ]);
        assert_eq!(restores("rules", json!([]), steps)[8]["sourceID"], "com.example.third");
    }
}

#[test]
fn a_chosen_source_is_found_whichever_way_it_is_written() {
    for (chosen, listed) in apps() {
        let config = settings("/inputSources/chinese", json!({ "preferredIDs": [chosen], "languagePrefixes": [], "nameContains": [] }));
        let sources = json!([{ "id": listed, "localizedName": "Cafe", "languages": ["fr"], "isSelectCapable": true }]);
        let input = json!({ "config": config, "slot": "chinese", "sources": sources, "source": chosen });
        // slots-m-0222
        assert_eq!(ok("match.find", input.clone()), json!({ "source": listed, "tier": "preferredID", "value": chosen }));
        // slots-m-0223
        assert_eq!(ok("match.slotOf", input.clone()), "chinese");
        assert_eq!(ok("match.explain", input), json!({ "kind": "pinned" }));
        // slots-m-0224
        let pinned = ok("match.pin", json!({ "config": config, "slot": "chinese", "source": listed }));
        let config = if pinned["config"].is_null() { &pinned } else { &pinned["config"] };
        assert_eq!(config["inputSources"]["chinese"]["preferredIDs"], json!([listed]));
    }
}

#[test]
fn a_word_with_a_mark_on_its_last_letter_is_another_word() {
    // slots-m-0226: a source called Emoji is not one to type with, this one is.
    let named = |name: &str| json!({ "id": "com.example.made", "localizedName": name, "languages": ["en"], "isSelectCapable": true });
    assert_eq!(ok("match.selectable", json!({ "sources": [named("Emoji\u{301}")] })), json!(["com.example.made"]));
    assert_eq!(ok("match.selectable", json!({ "sources": [named("Emoji")] })), json!([]));
}

fn source(id: &str, name: &str, language: &str) -> Value {
    json!({ "id": id, "localizedName": name, "languages": [language], "isSelectCapable": true })
}

#[test]
fn a_source_listed_both_ways_is_one_source() {
    for (first, second) in apps() {
        let (one, other) = (source(&first, "First", "fr"), source(&second, "Second", "fr"));
        // slots-m-0227
        assert_eq!(ok("match.onePerID", json!({ "sources": [one, other] })), json!([one]));
        // slots-m-0228
        assert_eq!(ok("match.added", json!({ "previous": [one], "sources": [other] })), json!([]));
    }
}

#[test]
fn a_word_in_an_id_with_a_mark_on_its_last_letter_is_another_word() {
    // slots-m-0231, slots-m-0232, slots-m-0233
    for word in ["palette", "pressandhold", "dictation"] {
        for (id, is_left_out) in [(format!("com.example.{word}"), true), (format!("com.example.{word}\u{301}"), false)] {
            let expected = if is_left_out { json!([]) } else { json!([id]) };
            assert_eq!(ok("match.selectable", json!({ "sources": [source(&id, "Plain", "en")] })), expected, "{id}");
        }
    }
}

#[test]
fn a_language_with_a_mark_on_its_last_letter_is_another_language() {
    // slots-m-0235
    let config = settings("/inputSources/chinese", json!({ "preferredIDs": [], "languagePrefixes": ["zh"], "nameContains": [] }));
    for (language, tier) in [("zh-Hans", "languagePrefix"), ("zh\u{301}", "none")] {
        let sources = [source("com.example.spoken", "Spoken", language)];
        assert_eq!(ok("match.find", json!({ "config": config, "slot": "chinese", "sources": sources }))["tier"], tier);
    }
}

#[test]
fn a_source_another_slot_has_chosen_is_taken_whichever_way_it_is_written() {
    for (chosen, listed) in apps() {
        let config = settings("/inputSources/chinese", json!({ "preferredIDs": [chosen], "languagePrefixes": [], "nameContains": [] }));
        let picked = source(&listed, "Cafe", "fr");
        let sources = json!([source("com.apple.keylayout.ABC", "ABC", "en"), picked]);
        let input = json!({ "config": config, "slot": "japanese", "source": picked, "sources": sources });
        // slots-m-0237, slots-m-0238
        for name in ["slots.assign", "slots.select"] {
            assert_eq!(call(name, &input, None)["error"], "sourceAlreadyUsed", "{name}");
        }
        // slots-m-0240, slots-m-0241
        assert_eq!(ok("slots.usage", input.clone()), json!({ "kind": "owned", "slot": "chinese" }));
        assert_eq!(ok("slots.selection", input), json!({ "kind": "usedBy", "slot": "chinese" }));
    }
}

#[test]
fn a_slot_has_the_source_it_chose_whichever_way_it_is_written() {
    // slots-m-0243
    for (chosen, listed) in apps() {
        let config = settings("/inputSources/chinese", json!({ "preferredIDs": [chosen], "languagePrefixes": [], "nameContains": [] }));
        let sources = [source("com.apple.keylayout.ABC", "ABC", "en"), source(&listed, "Cafe", "fr")];
        assert_eq!(ok("slots.status", json!({ "config": config, "slot": "chinese", "sources": sources })), "ok");
    }
}

#[test]
fn this_app_is_left_out_of_app_memory_whichever_way_it_is_written() {
    // memory-m-0286
    for (own, front) in apps() {
        let moment = json!({ "isOwnSwitchPending": false, "isRestorePending": false, "isSecureInputInFrontmostApp": false });
        let mut steps = [
            is_changed_by_hand("com.example.other", 0.0),
            comes_to_front(&front, "com.example.other"),
            is_changed_by_hand("com.example.layout", 0.0),
            comes_to_front("com.example.editor", "com.example.layout"),
        ];
        for step in &mut steps {
            (step["moment"], step["slotOfSource"]) = (moment.clone(), json!({}));
        }
        let settings = json!({
            "programRules": [], "programRulesPaused": false, "readsHerdrMachinesOverSSH": false, "remembersPerApp": true,
            "restoresAfterPasswordField": true, "rules": [], "slotIDs": ["chinese", "english"], "websiteRules": [],
        });
        let input = json!({ "front": "com.example.editor", "generation": 0, "ownApp": own, "settings": settings, "steps": steps });
        let views = ok("memory.replay", input);
        assert_eq!(views[2]["view"]["remembered"], json!({ "com.example.editor": "com.example.other" }));
        assert_eq!(views[3]["restore"], json!({ "kind": "select", "sourceID": "com.example.other" }));
    }
}

#[test]
fn what_is_read_in_a_browser_counts_whichever_way_the_browser_is_written() {
    // memory-m-0290
    for (front, seen) in apps() {
        let mut read = is_read("browser", "example.com", 1, 1);
        (read["seenApp"], read["seenPID"]) = (json!(seen), json!(7));
        let rule = json!({ "match": "domain", "domain": "example.com", "subdomains": true, "kind": "slot", "slot": "chinese" });
        let steps = vec![has_surface(comes_to_front(&front, "com.example.layout"), "browser"), read];
        assert_eq!(restores("websiteRules", json!([rule]), steps)[1], json!({ "kind": "selectSlot", "slot": "chinese" }));
    }
}

#[test]
fn an_app_under_a_launcher_panel_gets_its_source_back_whichever_way_it_is_written() {
    // memory-m-0291
    for (under, back) in apps() {
        let mut panel = comes_to_front("com.raycast.macos", "com.example.other");
        panel["panelChangedAfter"] = json!(1);
        let steps = vec![
            comes_to_front(&under, "com.example.layout"),
            is_changed_by_hand("com.example.other", 0.0),
            panel,
            json!({ "event": "switchConfirmed", "source": "com.example.layout" }),
            comes_to_front(&back, "com.example.layout"),
        ];
        let answers = replays(json!({ "remembersPerApp": false, "launcherSlot": "english" }), steps);
        assert_eq!(answers[4]["restore"], json!({ "kind": "select", "sourceID": "com.example.other" }));
    }
}

#[test]
fn an_app_noticed_again_is_the_one_in_front_whichever_way_it_is_written() {
    // memory-m-0292
    for (first, again) in apps() {
        let rule = json!({ "app": first, "kind": "slot", "slot": "english", "rememberInstead": false });
        let steps = vec![
            comes_to_front(&first, "com.example.layout"),
            is_changed_by_hand("com.example.other", 0.0),
            comes_to_front(&again, "com.example.other"),
        ];
        let answers = replays(json!({ "rules": [rule] }), steps);
        assert_eq!(answers[0]["restore"], json!({ "kind": "selectSlot", "slot": "english" }));
        assert_eq!(answers[2]["restore"], json!({ "kind": "none" }));
        assert_eq!(answers[2]["view"], answers[1]["view"]);
    }
}

#[test]
fn what_a_password_field_put_in_is_known_whichever_way_it_is_written() {
    for (first, second) in apps() {
        // memory-m-0293
        let steps = vec![
            is_changed_by_hand("com.example.layout", 0.0),
            in_a_password_field(is_changed_by_hand(&first, 0.0)),
            the_password_field_ends(&second),
        ];
        assert_eq!(replays(json!({}), steps)[2]["restore"], json!({ "kind": "select", "sourceID": "com.example.layout" }));
        // Back on the user's own source by itself: there is nothing left to give back.
        let steps = vec![
            is_changed_by_hand(&first, 0.0),
            in_a_password_field(is_changed_by_hand("com.example.layout", 0.0)),
            in_a_password_field(is_changed_by_hand(&second, 0.0)),
            the_password_field_ends(&second),
        ];
        assert_eq!(replays(json!({}), steps)[3]["restore"], json!({ "kind": "none" }));
    }
}

#[test]
fn a_password_field_that_leaves_the_source_as_it_was_takes_nothing_whichever_way_it_is_written() {
    // memory-m-0294
    for (own, reported) in apps() {
        let steps = vec![
            is_changed_by_hand(&own, 0.0),
            in_a_password_field(is_changed_by_hand(&reported, 0.0)),
            the_password_field_ends(&reported),
        ];
        let answers = replays(json!({}), steps);
        assert_eq!(answers[1]["view"]["awaitsSecureInputEnd"], false);
        assert_eq!(answers[2]["restore"], json!({ "kind": "none" }));
    }
}

#[test]
fn an_app_that_arrives_with_its_source_keeps_it_whichever_way_it_is_written() {
    // memory-m-0295
    for (used, current) in apps() {
        let steps = vec![
            is_changed_by_hand(&used, 0.0),
            comes_to_front("com.example.chat", &used),
            is_changed_by_hand(&current, 0.0),
            comes_to_front("com.example.before", &current),
        ];
        assert_eq!(replays(json!({}), steps)[3]["restore"], json!({ "kind": "none" }));
    }
}

#[test]
fn a_source_reported_again_is_no_new_choice_whichever_way_it_is_written() {
    // memory-m-0296: in a browser waiting for its first look, a choice starts a new count.
    for (chosen, again) in apps() {
        let rule = json!({ "match": "domain", "domain": "example.com", "subdomains": true, "kind": "slot", "slot": "chinese" });
        let steps = vec![
            has_surface(comes_to_front("com.google.Chrome", "com.example.layout"), "browser"),
            is_changed_by_hand(&chosen, 0.0),
            is_changed_by_hand(&again, 0.0),
        ];
        let answers = replays(json!({ "websiteRules": [rule] }), steps);
        assert_eq!([&answers[1]["view"]["generation"], &answers[2]["view"]["generation"]], [2, 2]);
        assert_eq!(answers[2]["view"]["remembered"]["com.google.Chrome"], again);
    }
}

/// The default settings with what these slots go by set.
fn slots_going_by(preferences: Value) -> Value {
    let mut config = ok("config.default", json!({}));
    for (slot, preference) in preferences.as_object().unwrap() {
        let mut whole = json!({ "preferredIDs": [], "languagePrefixes": [], "nameContains": [] });
        whole.as_object_mut().unwrap().extend(preference.as_object().unwrap().clone());
        config["inputSources"][slot] = whole;
    }
    config
}

#[test]
fn a_source_asked_about_is_the_listed_one_whichever_way_it_is_written() {
    for (asked, listed) in apps() {
        let sources = json!([source("com.apple.keylayout.ABC", "ABC", "en"), source(&listed, "Cafe", "fr")]);
        let asked = source(&asked, "Cafe", "fr");
        // slots-m-0244
        let config = slots_going_by(json!({ "japanese": { "nameContains": ["Cafe"] } }));
        let usage = ok("slots.usage", json!({ "config": config, "source": asked, "sources": sources }));
        assert_eq!(usage, json!({ "kind": "resolved", "slot": "japanese", "tier": "nameContains" }));
        // slots-m-0245
        let input = json!({ "config": slots_going_by(json!({})), "source": asked, "slot": "japanese", "sources": sources });
        assert_eq!(ok("slots.selection", input), json!({ "kind": "assign" }));
    }
}

#[test]
fn slots_that_chose_the_same_source_do_not_swap_it_whichever_way_it_is_written() {
    // slots-m-0246
    for (one, other) in apps() {
        let config = slots_going_by(json!({ "chinese": { "preferredIDs": [one] }, "japanese": { "preferredIDs": [other] } }));
        let sources = [source("com.apple.keylayout.ABC", "ABC", "en"), source(&other, "Cafe", "fr")];
        let input = json!({ "config": config, "first": "chinese", "second": "japanese", "sources": sources });
        assert_eq!(call("slots.swap", &input, None)["error"], "sourceAlreadyUsed");
    }
}

#[test]
fn a_chosen_source_that_fits_another_slot_is_dropped_whichever_way_it_is_written() {
    // slots-m-0250
    for (chosen, listed) in apps() {
        let going_by =
            json!({ "chinese": { "preferredIDs": [chosen], "languagePrefixes": ["zh"] }, "japanese": { "nameContains": ["Cafe"] } });
        let cleaned = ok("match.sanitize", json!({ "config": slots_going_by(going_by), "sources": [source(&listed, "Cafe", "fr")] }));
        assert_eq!(cleaned["config"]["inputSources"]["chinese"]["preferredIDs"], json!([]));
    }
}

#[test]
fn two_slots_on_one_source_are_on_the_same_one_whichever_way_it_is_written() {
    for (one, other) in apps() {
        // slots-m-0251
        let going_by = json!({ "chinese": { "preferredIDs": [one] }, "japanese": { "fallbackLanguage": "de" } });
        let sources = json!([source(&one, "Cafe", "fr"), source(&other, "Cafe", "de")]);
        let input = json!({ "config": slots_going_by(going_by), "slot": "chinese", "sources": sources });
        assert_eq!(ok("slots.duplicates", input), json!(["japanese"]));
        // slots-m-0252
        let config = slots_going_by(json!({ "chinese": { "preferredIDs": [one] } }));
        assert_eq!(ok("slots.unassigned", json!({ "config": config, "sources": sources })), json!([]));
    }
}

#[test]
fn a_slash_with_a_mark_on_it_is_not_a_slash() {
    // No recorded case: the Swift version, run on these two names, gave the same answers.
    assert_eq!(ok("rules.programName", json!({ "text": "a/\u{301}b" })), "a/\u{301}b");
    assert_eq!(ok("rules.programName", json!({ "text": "a/b" })), Value::Null);
}

#[test]
fn what_is_not_known_in_a_rule_stays_when_its_name_is_written_the_other_way() {
    // T2, which the Swift version did not have.
    for (kept, given) in BOTH_WAYS {
        let rules = |name: &str| {
            let website = json!([{ "match": "domain", "domain": format!("{name}.com"), "subdomains": true, "kind": "keepAsIs" }]);
            (website, json!([{ "name": name, "kind": "keep" }]), json!([{ "app": name, "kind": "keepAsIs" }]))
        };
        let mut file = ok("config.default", json!({}));
        (file["websiteRules"], file["programRules"], file["appRules"]) = rules(kept);
        file["websiteRules"][0]["future"] = json!("website");
        file["programRules"][0]["future"] = json!("program");
        file["appRules"][0]["future"] = json!("app");
        let mut config = ok("config.default", json!({}));
        (config["websiteRules"], config["programRules"], config["appRules"]) = rules(given);
        let saved = call("config.save", &json!({ "config": config }), Some(&serde_json::to_vec(&file).unwrap()));
        let written: Value = serde_json::from_str(saved["ok"]["text"].as_str().unwrap()).unwrap();
        let names =
            [("websiteRules", "domain", format!("{given}.com")), ("programRules", "name", given.into()), ("appRules", "app", given.into())];
        for (list, key, name) in names {
            assert_eq!(written[list][0]["future"], file[list][0]["future"], "{list}");
            assert_eq!(written[list][0][key], json!(name), "{list}");
        }
    }
}
