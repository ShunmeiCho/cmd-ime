//! Website rules, terminals and the lists of known apps, ported from the Swift tests: one module per
//! Swift suite, one test per Swift test.

use cmdime_core::json::Json;
use cmdime_core::model::Config;
use cmdime_core::rules::{RuleTarget, WebsiteRule, website_rule_for};
use cmdime_core::store;
use cmdime_core::website::{self, Address, Domain};
use serde_json::json;

fn to_slot(slot: &str) -> RuleTarget {
    RuleTarget::Slot(slot.into())
}

fn keep(domain: &str) -> WebsiteRule {
    WebsiteRule::new(domain, RuleTarget::KeepAsIs)
}

/// Splits an address the way the platform's parser does, for the addresses these tests use.
fn split(address: &str) -> Option<Address> {
    let (scheme, rest) = address.split_once(':')?;
    let host = rest.strip_prefix("//").and_then(|rest| {
        let authority = rest.split(['/', '?', '#']).next()?;
        let place = authority.rsplit_once('@').map_or(authority, |(_, place)| place);
        let (host, port) = match place.strip_prefix('[') {
            Some(literal) => literal.split_once(']')?,
            None => place.split_at(place.find(':').unwrap_or(place.len())),
        };
        let is_port = port.is_empty() || port.strip_prefix(':').is_some_and(|p| p.bytes().all(|b| b.is_ascii_digit()));
        (is_port && !host.is_empty()).then(|| host.to_owned())
    });
    Some(Address { scheme: scheme.into(), host })
}

fn host(address: &str) -> Option<String> {
    website::host_of(&split(address)?)
}

fn typed(input: &str) -> Option<Domain> {
    website::normalized(input, &split)
}

fn domain(input: &str) -> Option<String> {
    typed(input).map(|d| d.domain)
}

mod website_rule_coding_tests {
    use super::*;

    fn website_rules(rules: &str) -> Vec<WebsiteRule> {
        let file = format!(r#"{{"version": 3, "bindings": [], "inputSources": {{}}, "websiteRules": {rules}}}"#);
        store::read(file.as_bytes()).unwrap().0.website_rules
    }

    #[test]
    fn round_trip_writes_match() {
        let rules = vec![WebsiteRule::new("example.com", to_slot("japanese")).exact(), keep("localhost")];
        let written = rules.write();
        assert_eq!(Vec::<WebsiteRule>::read(&written).unwrap(), rules);
        assert_eq!(written[0]["match"], "domain");
        assert_eq!(written[0]["subdomains"], false);
        assert_eq!(written[0]["kind"], "slot");
        assert_eq!(written[0]["slot"], "japanese");
        assert_eq!(written[1]["kind"], "keepAsIs");
    }

    #[test]
    fn missing_match_is_domain() {
        let rules = website_rules(r#"[{"domain": "example.com", "subdomains": false, "kind": "keepAsIs"}]"#);
        assert_eq!(rules, [keep("example.com").exact()]);
    }

    #[test]
    fn missing_subdomains_is_true() {
        let rules = website_rules(r#"[{"match": "domain", "domain": "example.com", "kind": "slot", "slot": "japanese"}]"#);
        assert_eq!(rules, [WebsiteRule::new("example.com", to_slot("japanese"))]);
        assert!(rules[0].includes_subdomains);
    }

    #[test]
    fn unknown_match_or_kind_drops_only_that_rule() {
        let rules = website_rules(
            r#"[{"match": "regex", "domain": "^https://a", "kind": "keepAsIs"},
                {"match": "domain", "domain": "b.example", "kind": "remember"},
                {"match": "domain", "domain": "c.example", "kind": "keepAsIs"}]"#,
        );
        assert_eq!(rules, [keep("c.example")]);
    }

    #[test]
    fn later_duplicate_wins() {
        let rules = website_rules(
            r#"[{"domain": "example.com", "subdomains": false, "kind": "keepAsIs"},
                {"domain": "other.example", "kind": "keepAsIs"},
                {"domain": "example.com", "subdomains": true, "kind": "slot", "slot": "japanese"}]"#,
        );
        assert_eq!(rules, [WebsiteRule::new("example.com", to_slot("japanese")), keep("other.example")]);
    }

    #[test]
    fn missing_key_is_empty() {
        assert_eq!(Config::read(&json!({ "version": 3, "bindings": [], "inputSources": {} })).unwrap().website_rules, []);
    }

    #[test]
    fn config_round_trip() {
        let website_rules = vec![WebsiteRule::new("example.com", to_slot("japanese")).exact(), keep("127.0.0.1").exact()];
        let config = Config { website_rules, ..Config::default() };
        assert_eq!(Config::read(&config.write()).unwrap().website_rules, config.website_rules);
    }
}

mod website_rule_config_tests {
    use super::*;

    #[test]
    fn setting_replaces_by_domain() {
        let website_rules = vec![keep("example.com").exact(), keep("other.example")];
        let config = Config { website_rules, ..Config::default() };
        let next = config.setting_website_rule(WebsiteRule::new("example.com", to_slot("japanese")));
        assert_eq!(next.website_rules, [WebsiteRule::new("example.com", to_slot("japanese")), keep("other.example")]);
        assert_eq!(next.website_rule("example.com").unwrap().target, to_slot("japanese"));
    }

    #[test]
    fn setting_appends_and_removing_removes() {
        let config = Config::default()
            .setting_website_rule(keep("example.com"))
            .setting_website_rule(WebsiteRule::new("other.example", to_slot("english")));
        let domains = |config: &Config| config.website_rules.iter().map(|r| r.domain.clone()).collect::<Vec<_>>();
        assert_eq!(domains(&config), ["example.com", "other.example"]);
        assert_eq!(domains(&config.removing_website_rule("example.com")), ["other.example"]);
    }
}

mod website_host_tests {
    use super::*;

    #[test]
    fn other_schemes_have_no_host() {
        for address in ["file:///Users/someone/page.html", "about:blank", "chrome://newtab/", "favorites://", "ftp://example.com/"] {
            assert_eq!(host(address), None, "{address}");
        }
    }

    #[test]
    fn host_is_canonical() {
        for (address, expected) in [
            ("https://Mail.Example.COM:8443/inbox?q=1#top", "mail.example.com"),
            ("HTTP://example.com./", "example.com"),
            ("https://user:secret@example.com/", "example.com"),
        ] {
            assert_eq!(host(address).as_deref(), Some(expected), "{address}");
        }
    }

    #[test]
    fn address_hosts() {
        assert_eq!(host("http://127.0.0.1:8765/a.html").as_deref(), Some("127.0.0.1"));
        assert_eq!(host("http://[2001:DB8::1]:8080/").as_deref(), Some("2001:db8::1"));
    }

    #[test]
    fn plain_domain() {
        assert_eq!(typed("  Example.com \n"), Some(Domain { domain: "example.com".into(), includes_subdomains: true }));
        assert_eq!(domain("www.example.com").as_deref(), Some("www.example.com"));
        assert_eq!(domain("localhost").as_deref(), Some("localhost"));
    }

    #[test]
    fn wildcard() {
        assert_eq!(typed("*.example.com"), Some(Domain { domain: "example.com".into(), includes_subdomains: true }));
    }

    #[test]
    fn pasted_address() {
        for input in
            ["https://mail.example.com:8443/inbox?q=1#top", "http://Mail.Example.com./", "mail.example.com/inbox", "mail.example.com:8443"]
        {
            assert_eq!(domain(input).as_deref(), Some("mail.example.com"), "{input}");
        }
    }

    #[test]
    fn address_input() {
        for (input, expected) in [
            ("127.0.0.1", "127.0.0.1"),
            ("http://127.0.0.1:8765/a.html", "127.0.0.1"),
            ("::1", "::1"),
            ("[2001:DB8::1]", "2001:db8::1"),
            ("http://[::1]:8765/", "::1"),
        ] {
            assert_eq!(typed(input), Some(Domain { domain: expected.into(), includes_subdomains: false }), "{input}");
        }
    }

    #[test]
    fn international_name() {
        // The platform's parser gives the punycode host, no host, or the name as it stands.
        let parsed_as = |host: Option<&str>| {
            let parse = |address: &str| {
                assert_eq!(address, "https://BÜCHER.example", "the parser gets the name as it was typed");
                Some(Address { scheme: "https".into(), host: host.map(str::to_owned) })
            };
            website::normalized("BÜCHER.example", &parse).map(|d| d.domain)
        };
        assert_eq!(parsed_as(Some("xn--bcher-kva.example")).as_deref(), Some("xn--bcher-kva.example"));
        assert_eq!(parsed_as(None), None);
        assert_eq!(parsed_as(Some("BÜCHER.example")), None);
        assert_eq!(domain("xn--bcher-kva.example").as_deref(), Some("xn--bcher-kva.example"));
    }

    #[test]
    fn refused_input() {
        for input in [
            "",
            "   ",
            "exa mple.com",
            "example..com",
            ".com",
            "*.",
            "a,b.com",
            "file:///Users/someone/page.html",
            "about:blank",
            "256.1.1.1",
            "1.2.3",
            "https://",
        ] {
            assert_eq!(typed(input), None, "{input:?}");
        }
    }
}

mod website_rule_matcher_tests {
    use super::*;

    #[test]
    fn dot_anchored_suffix() {
        let rules = [keep("example.com")];
        assert_eq!(website_rule_for("example.com", &rules), Some(&rules[0]));
        assert_eq!(website_rule_for("mail.example.com", &rules), Some(&rules[0]));
        assert_eq!(website_rule_for("xexample.com", &rules), None);
        assert_eq!(website_rule_for("example.com.evil.test", &rules), None);
    }

    #[test]
    fn exact_only() {
        let rules = [keep("example.com").exact()];
        assert_eq!(website_rule_for("example.com", &rules), Some(&rules[0]));
        assert_eq!(website_rule_for("mail.example.com", &rules), None);
    }

    #[test]
    fn longest_wins() {
        let wide = WebsiteRule::new("example.com", to_slot("english"));
        let narrow = WebsiteRule::new("mail.example.com", to_slot("japanese"));
        for rules in [[wide.clone(), narrow.clone()], [narrow.clone(), wide.clone()]] {
            let first = &rules[0].domain;
            assert_eq!(website_rule_for("inbox.mail.example.com", &rules), Some(&narrow), "{first} first");
            assert_eq!(website_rule_for("docs.example.com", &rules), Some(&wide), "{first} first");
        }
    }

    #[test]
    fn address_matches_exactly() {
        let rules = [keep("0.0.1"), keep("127.0.0.1"), keep("::1")];
        assert_eq!(website_rule_for("127.0.0.1", &rules), Some(&rules[1]));
        assert_eq!(website_rule_for("10.0.0.1", &rules), None);
        assert_eq!(website_rule_for("::1", &rules), Some(&rules[2]));
        assert_eq!(website_rule_for("fe80::1", &rules), None);
    }
}

mod website_host_ipv6_tests {
    use super::*;

    #[test]
    fn canonical_spelling() {
        let expected = Domain { domain: "2001:db8::1".into(), includes_subdomains: false };
        assert_eq!(typed("[2001:0db8:0:0:0:0:0:1]"), Some(expected));
        assert_eq!(host("http://[2001:DB8::1]:8080/x").as_deref(), Some("2001:db8::1"));
    }

    #[test]
    fn invalid_address() {
        assert_eq!(typed(":::"), None);
        assert_eq!(typed("[1:2:3]"), None);
        assert_eq!(split("http://[1:2:3]/").unwrap().host.as_deref(), Some("1:2:3"));
        assert_eq!(host("http://[1:2:3]/"), None);
    }
}

mod herdr_remote_tests {
    use cmdime_core::herdr::{Machine, machine_for};

    const HERE: Option<&str> = Some("laptop");

    fn machine(label: &str) -> Machine {
        Machine { id: format!("id-{label}"), label: label.into(), target: label.into(), is_enabled: true, is_selected: false }
    }

    fn selected(label: &str) -> Machine {
        Machine { is_selected: true, ..machine(label) }
    }

    fn label<'a>(title: &str, machines: &'a [Machine]) -> Option<&'a str> {
        machine_for(title, HERE, machines).map(|m| m.label.as_str())
    }

    #[test]
    fn title_matches_label_or_host() {
        let machines = [machine("atlas"), Machine { target: "me@gpu01.lab.example:2222".into(), ..machine("box") }];
        assert_eq!(label("atlas", &machines), Some("atlas"));
        assert_eq!(label("gpu01", &machines), Some("box"));
    }

    #[test]
    fn local_title_is_not_remote() {
        assert_eq!(label("laptop", &[selected("laptop")]), None);
    }

    #[test]
    fn unnamed_host_uses_selection() {
        assert_eq!(label("node-7", &[machine("atlas"), selected("lab")]), Some("lab"));
        assert_eq!(label("node-7", &[machine("atlas"), machine("lab")]), None);
    }

    #[test]
    fn disabled_machine_is_skipped() {
        let machines = [Machine { is_enabled: false, ..selected("atlas") }];
        assert_eq!(label("atlas", &machines), None);
        assert_eq!(label("other", &machines), None);
    }

    #[test]
    fn ambiguous_name_is_nil() {
        let machines = [selected("atlas"), Machine { target: "atlas".into(), ..machine("atlas2") }];
        assert_eq!(label("atlas", &machines), None);
    }
}

mod terminal_surface_tests {
    use super::*;
    use cmdime_core::catalog::is_terminal;
    use cmdime_core::herdr;
    use cmdime_core::memory::PageContext;
    use cmdime_core::rules::ProgramRule;

    #[test]
    fn machine_in_title() {
        for (title, machine) in [("laptop: keyboard", "laptop"), ("atlas: ~", "atlas"), ("atlas: a: b", "atlas")] {
            assert_eq!(herdr::machine_in_title(title), Some(machine), "{title}");
        }
    }

    #[test]
    fn no_machine_in_other_titles() {
        for title in ["", "~/workspace", "vim notes.txt", "ssh host: retry", ": x", "laptop:keyboard"] {
            assert_eq!(herdr::machine_in_title(title), None, "{title:?}");
        }
    }

    #[test]
    fn program_context() {
        let rules = [ProgramRule::new("claude", to_slot("chinese"))];
        assert_eq!(herdr::program_context(Some("claude"), &rules), PageContext::Rule("claude".into()));
        assert_eq!(herdr::program_context(Some("Claude"), &rules), PageContext::NoRule);
        assert_eq!(herdr::program_context(Some("zsh"), &rules), PageContext::NoRule);
        assert_eq!(herdr::program_context(None, &rules), PageContext::Unknown);
    }

    #[test]
    fn terminals() {
        assert!(is_terminal("com.mitchellh.ghostty"));
        assert!(!is_terminal("com.apple.Safari"));
    }
}

mod launcher_catalog_tests {
    use cmdime_core::catalog::{counts_as_app, is_launcher};

    #[test]
    fn knows_the_launchers() {
        for id in ["com.raycast.macos", "com.apple.campo", "com.apple.Spotlight", "com.runningwithcrayons.Alfred"] {
            assert!(is_launcher(id), "{id}");
        }
        assert!(!is_launcher("com.apple.controlcenter"));
    }

    #[test]
    fn launcher_counts_as_app() {
        assert!(counts_as_app(Some("com.raycast.macos"), false));
        assert!(counts_as_app(Some("com.apple.Safari"), true));
        assert!(!counts_as_app(Some("com.apple.controlcenter"), false));
        assert!(!counts_as_app(None, false));
    }
}

mod launcher_presence_tests {
    use cmdime_core::catalog::{LauncherPresence, LauncherRead};

    fn showing() -> LauncherPresence {
        let mut presence = LauncherPresence::default();
        presence.record(LauncherRead::Launcher(29), 0.0, None);
        presence
    }

    #[test]
    fn shows_and_hides() {
        let mut presence = LauncherPresence::default();
        assert!(presence.record(LauncherRead::Launcher(29), 0.0, None));
        assert!(!presence.record(LauncherRead::Launcher(29), 1.0, None));
        assert_eq!(presence.launcher, Some(29));
        assert!(presence.record(LauncherRead::Other, 2.0, None));
        assert_eq!(presence.launcher, None);
    }

    #[test]
    fn one_failure_does_not_flap() {
        let mut presence = showing();
        assert!(!presence.record(LauncherRead::Failed, 0.0, None));
        assert_eq!(presence.launcher, Some(29));
        assert!(presence.record(LauncherRead::Failed, 1.0, None));
        assert_eq!(presence.launcher, None);
    }

    #[test]
    fn good_read_resets_failures() {
        let mut presence = showing();
        presence.record(LauncherRead::Failed, 0.0, None);
        presence.record(LauncherRead::Launcher(29), 1.0, None);
        assert!(!presence.record(LauncherRead::Failed, 2.0, None));
        assert_eq!(presence.launcher, Some(29));
    }

    #[test]
    fn dates_a_change() {
        let mut presence = LauncherPresence::default();
        presence.record(LauncherRead::Other, 1.0, None);
        presence.record(LauncherRead::Other, 2.0, None);
        presence.record(LauncherRead::Failed, 3.0, None);
        presence.record(LauncherRead::Launcher(29), 4.0, None);
        assert_eq!(presence.changed_after, Some(2.0));

        presence.record(LauncherRead::Launcher(29), 5.0, None);
        assert_eq!(presence.changed_after, Some(2.0), "nothing changed");
        presence.record(LauncherRead::Failed, 6.0, None);
        presence.record(LauncherRead::Failed, 7.0, None);
        assert_eq!(presence.launcher, None);
        assert_eq!(presence.changed_after, Some(5.0));
    }

    #[test]
    fn looks_at_a_press() {
        let after_a_look =
            [(LauncherRead::Other, 1.055, Some(1.051)), (LauncherRead::Failed, 1.055, None), (LauncherRead::Other, 1.075, Some(1.051))];
        for (read, ended_at, expected) in after_a_look {
            let mut presence = LauncherPresence::default();
            presence.record(LauncherRead::Other, 1.0, None);
            assert!(!presence.record_look(read, 1.05, 1.051, ended_at));
            presence.record(LauncherRead::Launcher(29), 1.1, None);
            assert_eq!(presence.launcher, Some(29));
            assert_eq!(presence.changed_after, expected, "{read:?} that ended at {ended_at}");
        }

        for (ended_at, expected) in [(1.055, Some(1.0)), (1.075, None)] {
            let mut presence = LauncherPresence::default();
            presence.record(LauncherRead::Other, 1.0, None);
            assert!(presence.record_look(LauncherRead::Launcher(29), 1.05, 1.051, ended_at));
            assert_eq!(presence.changed_after, expected, "the look itself saw the change");
        }
    }

    #[test]
    fn slow_reads() {
        let mut presence = LauncherPresence::default();
        presence.record(LauncherRead::Other, 1.0, Some(1.001));
        presence.record(LauncherRead::Launcher(29), 1.1, Some(1.19));
        assert_eq!(presence.launcher, Some(29));
        assert_eq!(presence.changed_after, None);
        presence.record(LauncherRead::Other, 1.2, Some(1.201));
        assert_eq!(presence.changed_after, Some(1.1));
    }

    #[test]
    fn failed_looks_hide_nothing() {
        let mut presence = LauncherPresence::default();
        presence.record(LauncherRead::Launcher(29), 1.0, None);
        for time in [1.01, 1.02, 1.03] {
            presence.record_look(LauncherRead::Failed, time, time, time);
        }
        assert_eq!(presence.launcher, Some(29));
    }

    #[test]
    fn first_read_has_no_earlier_one() {
        let mut presence = LauncherPresence::default();
        presence.record(LauncherRead::Launcher(29), 1.0, None);
        assert_eq!(presence.changed_after, None);
    }

    #[test]
    fn switches_launchers() {
        let mut presence = showing();
        assert!(presence.record(LauncherRead::Launcher(719), 0.0, None));
        assert_eq!(presence.launcher, Some(719));
    }
}

mod launcher_default_tests {
    use super::*;
    use cmdime_core::catalog::launcher_display_name;
    use cmdime_core::rules::{ActivationSettings, ActivationTarget, LauncherDefault};

    fn opening_in(launcher_default: LauncherDefault) -> Config {
        Config { launcher_default, ..Config::default() }
    }

    #[test]
    fn missing_key_is_english() {
        let written = Config::default().write();
        assert_eq!(Config::read(&written).unwrap().launcher_default, LauncherDefault::English);
        assert!(!written.to_string().contains("launcherDefault"));
    }

    #[test]
    fn round_trips() {
        for value in [LauncherDefault::Slot("chinese".into()), LauncherDefault::SameAsOtherApps] {
            assert_eq!(Config::read(&opening_in(value.clone()).write()).unwrap().launcher_default, value);
        }
    }

    #[test]
    fn unknown_kind_is_english() {
        let written = opening_in(LauncherDefault::SameAsOtherApps).write().to_string();
        let newer = written.replace("\"apps\"", "\"future\"");
        assert_ne!(newer, written);
        assert_eq!(store::read(newer.as_bytes()).unwrap().0.launcher_default, LauncherDefault::English);
    }

    #[test]
    fn resolves_the_slot() {
        for (choice, slot) in [
            (LauncherDefault::Slot("japanese".into()), Some("japanese")),
            (LauncherDefault::Slot("gone".into()), Some("english")),
            (LauncherDefault::SameAsOtherApps, None),
        ] {
            let settings = ActivationSettings::of(&opening_in(choice.clone()));
            assert_eq!(settings.launcher_slot, slot.map(Into::into), "{choice:?}");
        }
    }

    #[test]
    fn same_as_other_apps_uses_default_slot() {
        let config = Config { default_slot: Some("chinese".into()), ..opening_in(LauncherDefault::SameAsOtherApps) };
        let settings = ActivationSettings::of(&config);
        assert_eq!(settings.target("com.raycast.macos", None), ActivationTarget::Slot("chinese".into()));
    }

    #[test]
    fn spotlight_display_name() {
        assert_eq!(launcher_display_name("com.apple.campo"), Some("Spotlight (Siri AI)"));
        assert_eq!(launcher_display_name("com.raycast.macos"), None);
    }
}

mod browser_catalog_tests {
    use cmdime_core::catalog::BrowserEngine::{Chromium, Gecko, Webkit};
    use cmdime_core::catalog::{BROWSERS, browser_engine, declares_web_schemes, is_measured_browser, reads_as_browser};
    use std::collections::BTreeSet;

    #[test]
    fn listed_browser() {
        for (id, engine) in [
            ("com.apple.Safari", Webkit),
            ("com.apple.SafariTechnologyPreview", Webkit),
            ("com.google.Chrome", Chromium),
            ("org.chromium.Chromium", Chromium),
            ("company.thebrowser.Browser", Chromium),
            ("com.microsoft.edgemac", Chromium),
            ("com.brave.Browser", Chromium),
            ("com.brave.Browser.beta", Chromium),
            ("com.brave.Browser.nightly", Chromium),
            ("com.vivaldi.Vivaldi", Chromium),
            ("com.operasoftware.Opera", Chromium),
            ("org.chromium.Thorium", Chromium),
            ("org.mozilla.firefox", Gecko),
            ("org.mozilla.firefoxdeveloperedition", Gecko),
            ("org.mozilla.nightly", Gecko),
            ("app.zen-browser.zen", Gecko),
            ("company.thebrowser.dia", Chromium),
            ("net.imput.helium", Chromium),
        ] {
            assert_eq!(browser_engine(id), Some(engine), "{id}");
            assert!(reads_as_browser(id, &[]), "{id}");
        }
    }

    #[test]
    fn catalog_size() {
        assert_eq!(BROWSERS.iter().map(|(id, _, _)| *id).collect::<BTreeSet<_>>().len(), 19);
        assert_eq!(browser_engine("at.studio.AsideBrowser"), Some(Chromium));
    }

    #[test]
    fn other_app() {
        for id in ["com.apple.Terminal", "com.openai.atlas", "com.apple.safari", ""] {
            assert_eq!(browser_engine(id), None, "{id:?}");
            assert!(!reads_as_browser(id, &[]), "{id:?}");
            assert!(!is_measured_browser(id), "{id:?}");
        }
    }

    #[test]
    fn declared_web_schemes() {
        assert!(declares_web_schemes(&["HTTP", "https", "file"].map(String::from)));
        assert!(!declares_web_schemes(&["mailto".into()]));
        assert!(!declares_web_schemes(&[]));
    }

    #[test]
    fn measured_browsers() {
        let measured: BTreeSet<&str> = BROWSERS.iter().map(|(id, _, _)| *id).filter(|id| is_measured_browser(id)).collect();
        assert_eq!(measured, ["com.apple.Safari", "com.google.Chrome", "at.studio.AsideBrowser"].into());
    }
}
