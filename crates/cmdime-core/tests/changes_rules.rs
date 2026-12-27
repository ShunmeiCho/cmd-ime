//! What App Memory, the rules and the settings file do differently from the Swift code they replace.
//! Each test names the change it belongs to.

use cmdime_core::api::call;
use serde_json::{Value, json};

const RAYCAST: &str = "com.raycast.macos";
const SPOTLIGHT: &str = "com.apple.campo";
const WECHAT: &str = "com.tencent.xinWeChat";
const NOTES: &str = "com.apple.Notes";
const CHROME: &str = "com.google.Chrome";
const CHROME_PID: i64 = 802;
const ABC: &str = "com.apple.keylayout.ABC";
const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";
const KANA: &str = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese";
const SITE: &str = "example.jp";
const OTHER_SITE: &str = "example.cn";

fn ok(name: &str, input: Value) -> Value {
    let mut answer = call(name, &input, None);
    assert!(answer.get("error").is_none(), "{name}: {answer}");
    answer["ok"].take()
}

/// App Memory as the platform drives it: every step answers with what to select.
struct Apps {
    state: Value,
    view: Value,
    sequence: i64,
}

impl Apps {
    fn new(front: &str, settings: Value) -> Self {
        Self::reading(front, Value::Null, settings)
    }

    fn reading(front: &str, surface: Value, settings: Value) -> Self {
        let new = ok("memory.new", json!({ "ownApp": "com.shunmei.cmd-ime", "front": front, "surface": surface, "settings": settings }));
        Apps { state: new["state"].clone(), view: new["view"].clone(), sequence: 0 }
    }

    fn step(&mut self, event: &str, mut fields: Value) -> Value {
        fields["event"] = json!(event);
        fields["state"] = self.state.clone();
        fields["slotOfSource"] = json!({ ABC: "english", PINYIN: "chinese", KANA: "japanese" });
        let answer = ok("memory.step", fields);
        self.state = answer["state"].clone();
        self.view = answer["view"].clone();
        answer["restore"].clone()
    }

    fn activate(&mut self, app: &str, current: &str, moment: Value) -> Value {
        self.step("appActivated", json!({ "app": app, "current": current, "moment": moment }))
    }

    fn activate_chrome(&mut self, current: &str, moment: Value) -> Value {
        self.step("appActivated", json!({ "app": CHROME, "surface": chrome(), "current": current, "moment": moment }))
    }

    fn trigger(&mut self, source: &str, surface: Value) {
        let moment = json!({ "isOwnSwitchPending": true });
        self.step("triggerConfirmed", json!({ "source": source, "surface": surface, "moment": moment }));
    }

    /// A read of the page in front; focus outside a page (the address bar) reads as unknown.
    fn read(&mut self, context: Value, is_outside: bool, current: &str, moment: Value) -> Value {
        self.sequence += 1;
        let reading = json!({
            "pid": CHROME_PID, "generation": self.view["generation"], "sequence": self.sequence,
            "context": context, "isFocusOutsidePage": is_outside,
        });
        self.step("pageRead", json!({ "kind": "browser", "reading": reading, "current": current, "moment": moment }))
    }

    /// A panel opens over the app in front, and the switch to the launcher's slot lands.
    fn open_panel(&mut self, from: &str) {
        let expected = if from == ABC { none() } else { slot("english") };
        assert_eq!(self.activate(RAYCAST, from, json!({})), expected);
        self.step("switchConfirmed", json!({ "source": ABC, "moment": { "isOwnSwitchPending": true, "isRestorePending": true } }));
    }
}

fn chrome() -> Value {
    json!({ "kind": "browser", "pid": CHROME_PID })
}

fn none() -> Value {
    json!({ "kind": "none" })
}

fn slot(slot: &str) -> Value {
    json!({ "kind": "selectSlot", "slot": slot })
}

fn select(source: &str) -> Value {
    json!({ "kind": "select", "sourceID": source })
}

fn rule(key: &str) -> Value {
    json!({ "kind": "rule", "key": key })
}

fn secure() -> Value {
    json!({ "isSecureInputInFrontmostApp": true })
}

/// The settings of a first run, with some changed.
fn settings(changes: Value) -> Value {
    let mut settings = ok("rules.settings", json!({ "config": ok("config.default", json!({})) }));
    settings.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
    settings
}

/// One rule for an app: the slot it gets, or Keep as is without one.
fn app_rule(app: &str, slot: Option<&str>) -> Value {
    json!([match slot {
        Some(slot) => json!({ "app": app, "kind": "slot", "slot": slot }),
        None => json!({ "app": app, "kind": "keepAsIs" }),
    }])
}

fn website_rules(rules: &[(&str, &str)]) -> Value {
    rules.iter().map(|(domain, slot)| json!({ "domain": domain, "kind": "slot", "slot": slot })).collect()
}

// B5: the launcher's default alone

#[test]
fn b5_a_launcher_slot_alone_is_enough_to_follow_apps() {
    let is_on = |changes: Value| ok("rules.isAnythingOn", json!({ "settings": changes }));
    assert_eq!(is_on(json!({ "slotIDs": ["english"], "launcherSlot": "english" })), true);
    assert_eq!(is_on(json!({ "slotIDs": ["english"] })), false, "no launcher slot");
    assert_eq!(is_on(json!({ "slotIDs": ["chinese"], "launcherSlot": "english" })), false, "a deleted slot");
}

// B5b: a launcher panel closing

#[test]
fn b5b_closing_the_panel_gives_the_app_back_the_source_it_had() {
    let mut apps = Apps::new(WECHAT, settings(json!({})));
    apps.open_panel(PINYIN);
    assert_eq!(apps.activate(WECHAT, ABC, json!({})), select(PINYIN));
}

#[test]
fn b5b_a_trigger_pressed_in_the_panel_stays_in_the_panel() {
    let mut apps = Apps::new(WECHAT, settings(json!({})));
    apps.open_panel(PINYIN);
    apps.step("triggerConfirmed", json!({ "source": KANA, "seenApp": RAYCAST, "moment": { "isOwnSwitchPending": true } }));
    assert_eq!(apps.activate(WECHAT, KANA, json!({})), select(PINYIN));
}

#[test]
fn b5b_a_trigger_that_outruns_the_panels_notice_stays_in_the_panel() {
    let mut apps = Apps::new(WECHAT, settings(json!({})));
    apps.step("sourceChanged", json!({ "source": PINYIN }));
    apps.step("triggerConfirmed", json!({ "source": KANA, "seenApp": RAYCAST, "moment": { "isOwnSwitchPending": true } }));
    assert_eq!(apps.activate(WECHAT, KANA, json!({})), select(PINYIN));
}

#[test]
fn b5b_a_panel_that_changed_nothing_causes_no_switch() {
    let mut apps = Apps::new(WECHAT, settings(json!({})));
    apps.open_panel(ABC);
    assert_eq!(apps.activate(WECHAT, ABC, json!({})), none());
}

#[test]
fn b5b_a_password_field_under_the_panel_is_left_alone() {
    let mut apps = Apps::new(WECHAT, settings(json!({})));
    apps.open_panel(PINYIN);
    assert_eq!(apps.activate(WECHAT, ABC, secure()), none());
}

#[test]
fn b5b_a_keep_as_is_app_under_the_panel_is_left_alone() {
    let mut apps = Apps::new(WECHAT, settings(json!({ "rules": app_rule(WECHAT, None) })));
    apps.open_panel(PINYIN);
    assert_eq!(apps.activate(WECHAT, ABC, json!({})), none());
}

#[test]
fn b5b_an_app_with_a_target_of_its_own_still_gets_that_target() {
    let ruled = json!({ "rules": app_rule(WECHAT, Some("japanese")) });
    for changes in [ruled, json!({ "defaultSlot": "japanese" })] {
        let mut apps = Apps::new(WECHAT, settings(changes.clone()));
        apps.open_panel(PINYIN);
        assert_eq!(apps.activate(WECHAT, ABC, json!({})), slot("japanese"), "{changes}");
    }
}

#[test]
fn b5b_another_app_opened_from_the_panel_does_not_get_the_source() {
    let mut apps = Apps::new(WECHAT, settings(json!({})));
    apps.open_panel(PINYIN);
    assert_eq!(apps.activate(NOTES, ABC, json!({})), none());
    assert_eq!(apps.activate(WECHAT, ABC, json!({})), none(), "coming back later is not the panel closing");
}

#[test]
fn b5b_one_launcher_over_another_still_covers_the_same_app() {
    let mut apps = Apps::new(WECHAT, settings(json!({})));
    apps.open_panel(PINYIN);
    apps.activate(SPOTLIGHT, ABC, json!({}));
    assert_eq!(apps.activate(WECHAT, ABC, json!({})), select(PINYIN));
}

#[test]
fn b5b_a_page_without_a_rule_gets_the_source_back_once_it_is_read() {
    let mut apps = Apps::reading(CHROME, chrome(), settings(json!({ "websiteRules": website_rules(&[(SITE, "english")]) })));
    apps.open_panel(PINYIN);
    assert_eq!(apps.activate_chrome(ABC, json!({})), none(), "the page decides first");
    assert_eq!(apps.read(json!({ "kind": "noRule" }), false, ABC, json!({})), select(PINYIN));
}

// C1: a trigger pressed in the address bar

/// Chrome in front on a page without a rule.
fn on_a_page() -> Apps {
    let rules = website_rules(&[(SITE, "japanese"), (OTHER_SITE, "chinese")]);
    let mut apps = Apps::new(NOTES, settings(json!({ "websiteRules": rules })));
    apps.activate_chrome(PINYIN, json!({}));
    assert_eq!(apps.read(json!({ "kind": "noRule" }), false, PINYIN, json!({})), none());
    apps
}

#[test]
fn c1_a_trigger_in_the_address_bar_does_not_hold_back_the_rule_of_the_page_it_leads_to() {
    let unknown = json!({ "kind": "unknown" });
    let mut apps = on_a_page();
    apps.read(unknown.clone(), true, PINYIN, json!({}));
    apps.trigger(ABC, chrome());
    assert_eq!(apps.read(rule(SITE), false, ABC, json!({})), slot("japanese"), "a new tab, a trigger, the page");

    let mut apps = on_a_page();
    apps.trigger(ABC, chrome());
    apps.read(unknown.clone(), true, ABC, json!({}));
    assert_eq!(apps.read(rule(SITE), false, ABC, json!({})), slot("japanese"), "the trigger was quicker than the read");

    let mut apps = on_a_page();
    apps.read(unknown, true, PINYIN, json!({}));
    apps.trigger(ABC, chrome());
    assert_eq!(apps.read(json!({ "kind": "noRule" }), false, ABC, json!({})), none(), "without a rule the choice stands");
}

#[test]
fn c1_a_source_chosen_on_the_page_still_stands_against_its_rule() {
    let mut apps = on_a_page();
    assert_eq!(apps.read(rule(SITE), false, PINYIN, json!({})), slot("japanese"));
    apps.step("switchConfirmed", json!({ "source": KANA, "moment": { "isOwnSwitchPending": true, "isRestorePending": true } }));
    apps.trigger(ABC, chrome());
    assert_eq!(apps.read(rule(SITE), false, ABC, json!({})), none(), "read again");
    apps.read(json!({ "kind": "unknown" }), true, ABC, json!({}));
    assert_eq!(apps.read(rule(SITE), false, ABC, json!({})), none(), "back from the address bar");
    assert_eq!(apps.read(rule(OTHER_SITE), false, ABC, json!({})), slot("chinese"), "another page is another matter");

    // Not read yet when the trigger came: nothing says it was pressed anywhere but on that page.
    let mut apps = on_a_page();
    apps.activate(NOTES, PINYIN, json!({}));
    apps.activate_chrome(PINYIN, json!({}));
    apps.trigger(ABC, chrome());
    assert_eq!(apps.read(rule(SITE), false, ABC, json!({})), none(), "unread");
}

// C3: an app that comes to the front with a password field in focus

#[test]
fn c3_after_a_password_field_that_was_in_focus_from_the_start_the_app_gets_its_own_source_once() {
    let ruled = json!({ "rules": app_rule(WECHAT, Some("japanese")) });
    let default = json!({ "defaultSlot": "japanese" });
    for changes in [ruled, default] {
        let mut apps = Apps::new(NOTES, settings(changes.clone()));
        apps.activate(WECHAT, ABC, secure());
        assert_eq!(apps.view["awaitsSecureInputEnd"], true, "{changes}: the platform watches for the end");
        assert_eq!(apps.step("secureInputEnded", json!({ "current": ABC })), slot("japanese"), "{changes}");
        assert_eq!(apps.step("secureInputEnded", json!({ "current": ABC })), none(), "{changes}: once");
        assert_eq!(apps.view["awaitsSecureInputEnd"], false, "{changes}");
    }

    let mut apps = Apps::new(WECHAT, settings(json!({ "remembersPerApp": true })));
    apps.step("sourceChanged", json!({ "source": PINYIN }));
    apps.activate(NOTES, PINYIN, json!({}));
    apps.step("sourceChanged", json!({ "source": ABC }));
    apps.activate(WECHAT, ABC, secure());
    assert_eq!(apps.step("secureInputEnded", json!({ "current": ABC })), select(PINYIN), "remembered");

    // The system forced its source only after the app was in front.
    let mut apps = Apps::new(NOTES, settings(json!({ "restoresAfterPasswordField": true })));
    apps.activate(WECHAT, PINYIN, secure());
    apps.step("sourceChanged", json!({ "source": ABC, "moment": secure() }));
    assert_eq!(apps.step("secureInputEnded", json!({ "current": ABC })), select(PINYIN), "what the user came with");

    let rules = json!({ "websiteRules": website_rules(&[(SITE, "japanese")]), "defaultSlot": "chinese" });
    for (page, expected) in [(rule(SITE), "japanese"), (json!({ "kind": "noRule" }), "chinese")] {
        let mut apps = Apps::new(NOTES, settings(rules.clone()));
        apps.activate_chrome(ABC, secure());
        assert_eq!(apps.read(page.clone(), false, ABC, secure()), none(), "{page}");
        assert_eq!(apps.step("secureInputEnded", json!({ "current": ABC })), slot(expected), "{page}");
        let moment = json!({ "isOwnSwitchPending": true, "isRestorePending": true });
        assert_eq!(apps.read(page.clone(), false, ABC, moment), none(), "{page}: once");
    }
}

#[test]
fn c3_nothing_is_switched_in_the_password_field_or_against_a_choice_made_since() {
    let changes = json!({ "defaultSlot": "japanese", "restoresAfterPasswordField": true });
    let mut apps = Apps::new(NOTES, settings(changes.clone()));
    assert_eq!(apps.activate(WECHAT, ABC, secure()), none());
    assert_eq!(apps.step("sourceChanged", json!({ "source": ABC, "moment": secure() })), none());
    assert_eq!(apps.step("secureInputEnded", json!({ "current": ABC, "moment": secure() })), none(), "it is still in focus");

    let mut apps = Apps::new(NOTES, settings(changes.clone()));
    apps.activate(WECHAT, ABC, secure());
    apps.step("triggerConfirmed", json!({ "source": PINYIN, "moment": { "isOwnSwitchPending": true } }));
    assert_eq!(apps.step("secureInputEnded", json!({ "current": PINYIN })), none(), "a trigger");

    let mut apps = Apps::new(NOTES, settings(changes));
    apps.activate(WECHAT, ABC, secure());
    apps.activate(RAYCAST, ABC, json!({}));
    assert_eq!(apps.step("secureInputEnded", json!({ "current": ABC })), none(), "another app since");
}

// C4: a plain ssh tab

/// The machine whose panes are read for a window title, as the platform asks for it.
fn machine_shown(title: &str) -> Value {
    let machines = json!([
        { "id": "m1", "label": "box", "target": "me@box.lan", "isEnabled": true, "isSelected": true },
        { "id": "m2", "label": "other", "target": "other:2222", "isEnabled": true, "isSelected": false },
    ]);
    match ok("herdr.machineInTitle", json!({ "title": title })) {
        Value::Null => Value::Null,
        name => ok("herdr.machine", json!({ "name": name, "local": "mac", "machines": machines })),
    }
}

#[test]
fn c4_the_title_of_an_ssh_tab_names_no_machine() {
    assert_eq!(machine_shown("me@somewhere: ~"), Value::Null, "a host Herdr does not know");
    assert_eq!(machine_shown("me@box: ~/work"), Value::Null, "a host it does know, in a tab of its own");
}

#[test]
fn c4_a_title_drawn_by_herdr_is_still_recognised() {
    assert_eq!(machine_shown("other: editor"), "m2");
    assert_eq!(machine_shown("box: editor"), "m1");
    assert_eq!(machine_shown("renamed: editor"), "m1", "a name that fits none means the one selected");
    assert_eq!(machine_shown("mac: editor"), Value::Null, "this machine");
}

// C5: terminals that open web links

#[test]
fn c5_a_terminal_that_opens_web_links_is_not_a_browser() {
    let iterm = ok("catalog.app", json!({ "app": "com.googlecode.iterm2", "schemes": ["http", "https", "ftp", "ssh"] }));
    assert_eq!(iterm["isTerminal"], true);
    assert_eq!(iterm["isBrowser"], false);
}

#[test]
fn c5_a_browser_not_listed_is_still_read() {
    let browser = ok("catalog.app", json!({ "app": "com.example.browser", "schemes": ["http", "https"] }));
    assert_eq!(browser["isBrowser"], true);
    let editor = ok("catalog.app", json!({ "app": "com.example.editor", "schemes": ["editor"] }));
    assert_eq!(editor["isBrowser"], false);
}

// T2: what this version does not know

#[test]
fn t2_what_is_not_known_is_still_there_after_a_save() {
    let mut file = ok("config.default", json!({}));
    file["future"] = json!({ "a": [1, 2.50, null] });
    file["slots"][0]["future"] = json!("slot");
    file["bindings"][0]["future"] = json!(1);
    file["bindings"][1]["trigger"]["future"] = json!(true);
    file["inputSources"]["english"]["future"] = json!("preference");
    file["appRules"] = json!([{ "app": NOTES, "kind": "slot", "slot": "chinese", "future": "rule" }]);
    let unknown_binding = json!({ "enabled": true, "trigger": { "kind": "threeFingerTap" }, "action": { "type": "later" } });
    file["bindings"].as_array_mut().unwrap().push(unknown_binding.clone());
    let text = serde_json::to_vec(&file).unwrap();

    let mut opened = call("config.open", &json!({}), Some(&text));
    assert_eq!(opened["ok"]["kind"], "loaded");
    let mut config = opened["ok"]["config"].take();
    config["rememberInputSourcePerApp"] = json!(true);
    let saved = call("config.save", &json!({ "config": config }), Some(&text));
    let written: Value = serde_json::from_str(saved["ok"]["text"].as_str().unwrap()).unwrap();

    assert_eq!(written["rememberInputSourcePerApp"], true);
    for place in [
        "/future",
        "/slots/0/future",
        "/bindings/0/future",
        "/bindings/1/trigger/future",
        "/inputSources/english/future",
        "/appRules/0/future",
    ] {
        assert_eq!(written.pointer(place), file.pointer(place), "{place}");
    }
    assert!(written["bindings"].as_array().unwrap().contains(&unknown_binding), "a binding of a kind not known yet");
}

/// The Mac app's types have no place for an entry that does not read, so it asks for the settings
/// without them; its save goes over the file, and there they are again.
#[test]
fn t2_a_platform_may_ask_for_the_known_part_alone() {
    let mut file = ok("config.default", json!({}));
    let later = json!({ "enabled": true, "trigger": { "kind": "threeFingerTap" }, "action": { "type": "later" } });
    file["bindings"].as_array_mut().unwrap().insert(1, later.clone());
    file["bindings"][3]["trigger"]["modifierSides"] = json!({ "option": "middle" });
    file["bindings"][3]["action"] = json!({ "type": "sendKey", "output": {
        "kind": "keyPress", "gesture": "tap", "keyCode": 38, "keyName": "j", "modifiers": ["option"], "modifierSides": "both",
    } });
    file["appRules"] = json!([{ "app": NOTES, "kind": "later" }]);
    file["websiteRules"] = json!([7]);
    file["programRules"] = json!([{ "name": "vim", "kind": "later" }]);
    file["launcherDefault"] = json!({ "kind": "later" });
    let text = serde_json::to_vec(&file).unwrap();

    let known = json!({ "knownOnly": true, "applied": ok("config.default", json!({})), "config": file });
    for (name, count) in [("config.open", Some(1)), ("config.reload", Some(1)), ("config.import", Some(1)), ("config.read", Some(1))] {
        let answer = call(name, &known, Some(&text)).get("ok").cloned().unwrap();
        assert_eq!(answer.get("unreadableBindings").and_then(Value::as_i64), count, "{name}");
        let config = &answer["config"];
        assert_eq!(config["bindings"].as_array().unwrap().len(), 3, "{name}");
        assert_eq!(config["bindings"][2]["trigger"].get("modifierSides"), None, "{name}");
        assert_eq!(config["bindings"][2]["action"]["output"].get("modifierSides"), None, "{name}");
        for list in ["appRules", "websiteRules", "programRules"] {
            assert!(config.get(list).is_none_or(|l| l.as_array().unwrap().is_empty()), "{name} {list}");
        }
        assert_eq!(config.get("launcherDefault"), None, "{name}");
    }

    let opened = call("config.open", &known, Some(&text))["ok"]["config"].take();
    let saved = call("config.save", &json!({ "config": opened }), Some(&text));
    let written: Value = serde_json::from_str(saved["ok"]["text"].as_str().unwrap()).unwrap();
    assert_eq!(written["bindings"][1], later);
    for place in [
        "/bindings/3/trigger/modifierSides",
        "/bindings/3/action/output/modifierSides",
        "/appRules",
        "/websiteRules",
        "/programRules",
        "/launcherDefault",
    ] {
        assert_eq!(written.pointer(place), file.pointer(place), "{place}");
    }
}

#[test]
fn a_file_that_cannot_be_used_says_where() {
    for (text, reason) in [
        ("", "invalid JSON (the file is empty)"),
        ("{\"version\": 2,", "invalid JSON ("),
        ("{\"version\": \"two\"}", "version has the wrong shape (expected a whole number, found text)"),
        ("[]", "the top level has the wrong shape (expected an object, found a list)"),
        (
            "{\"bindings\": [], \"inputSources\": {\"english\": {\"nameContains\": [1]}}}",
            "inputSources.english.nameContains.0 has the wrong shape (",
        ),
    ] {
        let applied = ok("config.default", json!({}));
        for name in ["config.open", "config.reload", "config.import"] {
            let answer = call(name, &json!({ "applied": applied }), Some(text.as_bytes()));
            assert_eq!(answer["ok"]["kind"], "unreadable", "{name} {text}");
            assert!(answer["ok"]["reason"].as_str().unwrap().starts_with(reason), "{name} {}", answer["ok"]["reason"]);
        }
    }
}

/// A file holds one rule per domain, but a platform may ask about settings it put together itself. The
/// settings page of the Swift code took the first of two.
#[test]
fn of_two_rules_for_one_domain_the_settings_name_the_first() {
    let mut config = ok("config.default", json!({}));
    let rule = |slot: &str| json!({ "domain": SITE, "kind": "slot", "slot": slot });
    config["websiteRules"] = json!([{ "domain": OTHER_SITE, "kind": "keepAsIs" }, rule("english"), rule("japanese")]);
    let found = ok("rules.website", json!({ "config": config, "domain": SITE }));
    assert_eq!(found["slot"], "english");
}
