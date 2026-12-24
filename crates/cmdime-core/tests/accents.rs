//! An accented letter comes as one code point or as a letter and a mark, and Swift takes the two for the
//! same text. Where a source id meets a recipe, a host a website rule and a title a Herdr machine, so does
//! the core. Each test repeats one recorded case.

use cmdime_core::api::call;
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
fn a_herdr_machine_is_known_by_its_label_whichever_way_it_is_written() {
    // rules-m-0283
    let machines = json!([{ "id": "m7", "label": COMPOSED, "target": "x", "isEnabled": true, "isSelected": false }]);
    assert_eq!(ok("herdr.machine", json!({ "name": DECOMPOSED, "machines": machines })), "m7");
}
