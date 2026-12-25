//! App Rules, Website Rules and Program Rules, and which of them decides.

use crate::catalog;
use crate::json::{Extra, Fields, Json, ReadResult, Writer};
use crate::json_choice;
use crate::model::{Config, SlotId};
use crate::text;
use crate::website;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// What a rule does when its app, page or program comes to the front.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RuleTarget {
    Slot(SlotId),
    /// Leave the input source alone, and keep the app out of App Memory.
    KeepAsIs,
}

fn read_target(f: Fields<'_>, keep: &str) -> ReadResult<RuleTarget> {
    let kind: String = f.need("kind")?;
    if kind == keep {
        Ok(RuleTarget::KeepAsIs)
    } else if kind == "slot" {
        Ok(RuleTarget::Slot(f.need("slot")?))
    } else {
        Err(crate::json::ReadError::new(format!("unknown value \"{kind}\"")).within("kind"))
    }
}

fn write_target(writer: Writer, target: &RuleTarget, keep: &str) -> Writer {
    match target {
        RuleTarget::Slot(slot) => writer.put("kind", &"slot".to_owned()).put("slot", slot),
        RuleTarget::KeepAsIs => writer.put("kind", &keep.to_owned()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRule {
    /// The bundle id, or the executable path for an app without one.
    pub app: String,
    /// The app's name when the rule was made, shown when the app is not installed any more.
    pub name: Option<String>,
    pub target: RuleTarget,
    /// Restore the source last used in the app, and use the rule only on a first visit.
    pub remembers_instead: bool,
    pub extra: Extra,
}

impl AppRule {
    pub fn new(app: impl Into<String>, target: RuleTarget) -> Self {
        AppRule { app: app.into(), name: None, target, remembers_instead: false, extra: Extra::default() }
    }

    pub fn remembering_instead(mut self) -> Self {
        self.remembers_instead = true;
        self
    }
}

impl Json for AppRule {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(AppRule {
            app: f.need("app")?,
            name: f.maybe("name")?,
            target: read_target(f, "keepAsIs")?,
            remembers_instead: f.or("rememberInstead", false)?,
            extra: f.rest(&["app", "name", "kind", "slot", "rememberInstead"]),
        })
    }

    fn write(&self) -> Value {
        write_target(Writer::default().put("app", &self.app).put_some("name", &self.name), &self.target, "keepAsIs")
            .put("rememberInstead", &self.remembers_instead)
            .extra(&self.extra)
            .done()
    }
}

json_choice! {
    /// What a website rule's domain is compared with.
    pub enum DomainMatch {
        Domain = "domain",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebsiteRule {
    pub matches: DomainMatch,
    /// A lowercase ASCII host: no scheme, port, path or trailing dot.
    pub domain: String,
    pub includes_subdomains: bool,
    pub target: RuleTarget,
    pub extra: Extra,
}

impl WebsiteRule {
    pub fn new(domain: impl Into<String>, target: RuleTarget) -> Self {
        WebsiteRule { matches: DomainMatch::Domain, domain: domain.into(), includes_subdomains: true, target, extra: Extra::default() }
    }

    pub fn exact(mut self) -> Self {
        self.includes_subdomains = false;
        self
    }
}

impl Json for WebsiteRule {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(WebsiteRule {
            matches: f.or("match", DomainMatch::Domain)?,
            domain: f.need("domain")?,
            includes_subdomains: f.or("subdomains", true)?,
            target: read_target(f, "keepAsIs")?,
            extra: f.rest(&["match", "domain", "subdomains", "kind", "slot"]),
        })
    }

    fn write(&self) -> Value {
        let writer = Writer::default().put("match", &self.matches).put("domain", &self.domain).put("subdomains", &self.includes_subdomains);
        write_target(writer, &self.target, "keepAsIs").extra(&self.extra).done()
    }
}

/// A rule for the program in front in a terminal pane, by its exact, case-sensitive name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramRule {
    pub name: String,
    pub target: RuleTarget,
    pub extra: Extra,
}

impl ProgramRule {
    pub fn new(name: impl Into<String>, target: RuleTarget) -> Self {
        ProgramRule { name: name.into(), target, extra: Extra::default() }
    }
}

impl Json for ProgramRule {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(ProgramRule { name: f.need("name")?, target: read_target(f, "keep")?, extra: f.rest(&["name", "kind", "slot"]) })
    }

    fn write(&self) -> Value {
        write_target(Writer::default().put("name", &self.name), &self.target, "keep").extra(&self.extra).done()
    }
}

/// Adds an entry, or replaces the one for the same thing where it stands.
fn set_by<T>(list: &mut Vec<T>, item: T, same: impl Fn(&T, &T) -> bool) {
    match list.iter().position(|existing| same(existing, &item)) {
        Some(index) => list[index] = item,
        None => list.push(item),
    }
}

/// A later duplicate replaces the earlier rule where it stood.
pub fn one_per_domain(rules: Vec<WebsiteRule>) -> Vec<WebsiteRule> {
    let mut result = Vec::new();
    for rule in rules {
        set_by(&mut result, rule, |a, b| text::same(&a.domain, &b.domain));
    }
    result
}

pub fn one_per_name(rules: Vec<ProgramRule>) -> Vec<ProgramRule> {
    let mut result = Vec::new();
    for rule in rules {
        set_by(&mut result, rule, |a, b| text::same(&a.name, &b.name));
    }
    result
}

/// The website rule covering a host. A rule matches its own domain, and with subdomains on any host
/// under it; an IP address matches only exactly. The longest matching domain wins.
pub fn website_rule_for<'a>(host: &str, rules: &'a [WebsiteRule]) -> Option<&'a WebsiteRule> {
    let is_address = website::is_ip_literal(host);
    let mut best: Option<&WebsiteRule> = None;
    for rule in rules.iter().filter(|r| !r.domain.is_empty()) {
        let is_under = || text::ends_with(host, &format!(".{}", rule.domain));
        let matches = text::same(host, &rule.domain) || (!is_address && rule.includes_subdomains && is_under());
        if matches && best.is_none_or(|b| text::visible_characters(&rule.domain) >= text::visible_characters(&b.domain)) {
            best = Some(rule);
        }
    }
    best
}

/// A command name, not a path or a command line. Case is significant.
pub fn program_name(input: &str) -> Option<String> {
    let name = text::trim(input);
    let is_valid =
        !name.is_empty() && text::visible_characters(name) <= 64 && !text::contains(name, "/") && !name.chars().any(char::is_whitespace);
    is_valid.then(|| name.to_owned())
}

pub fn program_rule_for<'a>(name: &str, rules: &'a [ProgramRule]) -> Option<&'a ProgramRule> {
    rules.iter().rev().find(|r| text::same(&r.name, name))
}

impl Config {
    pub fn app_rule(&self, app: &str) -> Option<&AppRule> {
        self.app_rules.iter().find(|r| text::same(&r.app, app))
    }

    pub fn setting_app_rule(mut self, rule: AppRule) -> Self {
        set_by(&mut self.app_rules, rule, |a, b| text::same(&a.app, &b.app));
        self
    }

    pub fn removing_app_rule(mut self, app: &str) -> Self {
        self.app_rules.retain(|r| !text::same(&r.app, app));
        self
    }

    pub fn website_rule(&self, domain: &str) -> Option<&WebsiteRule> {
        self.website_rules.iter().find(|r| text::same(&r.domain, domain))
    }

    pub fn setting_website_rule(mut self, rule: WebsiteRule) -> Self {
        set_by(&mut self.website_rules, rule, |a, b| text::same(&a.domain, &b.domain));
        self
    }

    pub fn removing_website_rule(mut self, domain: &str) -> Self {
        self.website_rules.retain(|r| !text::same(&r.domain, domain));
        self
    }

    pub fn program_rule(&self, name: &str) -> Option<&ProgramRule> {
        program_rule_for(name, &self.program_rules)
    }

    pub fn setting_program_rule(mut self, rule: ProgramRule) -> Self {
        set_by(&mut self.program_rules, rule, |a, b| text::same(&a.name, &b.name));
        self
    }

    pub fn removing_program_rule(mut self, name: &str) -> Self {
        self.program_rules.retain(|r| !text::same(&r.name, name));
        self
    }

    /// The slot a launcher with no rule and nothing remembered opens in; none leaves it to the
    /// default slot.
    pub fn launcher_slot(&self) -> Option<SlotId> {
        match &self.launcher_default {
            LauncherDefault::English => self.english_slot(),
            LauncherDefault::Slot(slot) if self.slot(slot).is_none() => self.english_slot(),
            LauncherDefault::Slot(slot) => Some(slot.clone()),
            LauncherDefault::SameAsOtherApps => None,
        }
    }

    /// The first slot whose language is English, by its fallback language or one of its prefixes.
    pub fn english_slot(&self) -> Option<SlotId> {
        let is_english = |l: &String| l == "en" || l.starts_with("en-") || l.starts_with("en_");
        self.slots
            .iter()
            .find(|slot| {
                self.input_sources.get(&slot.id.0).is_some_and(|p| p.fallback_language.iter().chain(&p.language_prefixes).any(is_english))
            })
            .map(|slot| slot.id.clone())
    }
}

/// What a launcher panel with no rule and nothing remembered opens in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LauncherDefault {
    /// The first slot whose language is English.
    English,
    /// This slot; one deleted since falls back to English.
    Slot(SlotId),
    /// Whatever other apps without a rule get.
    SameAsOtherApps,
}

impl Json for LauncherDefault {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let kind: String = f.need("kind")?;
        match kind.as_str() {
            "english" => Ok(LauncherDefault::English),
            "slot" => Ok(LauncherDefault::Slot(f.need("slot")?)),
            "apps" => Ok(LauncherDefault::SameAsOtherApps),
            _ => Err(crate::json::ReadError::new(format!("unknown value \"{kind}\"")).within("kind")),
        }
    }

    fn write(&self) -> Value {
        let kind = |k: &str| Writer::default().put("kind", &k.to_owned());
        match self {
            LauncherDefault::English => kind("english").done(),
            LauncherDefault::Slot(slot) => kind("slot").put("slot", slot).done(),
            LauncherDefault::SameAsOtherApps => kind("apps").done(),
        }
    }
}

/// What to select when an app comes to the front, before comparing with the source it arrived with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationTarget {
    None,
    /// A concrete source App Memory remembered.
    Source(String),
    Slot(SlotId),
}

/// The per-app settings the activation layer follows, taken from the config in one piece.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActivationSettings {
    pub remembers_per_app: bool,
    pub rules: BTreeMap<String, AppRule>,
    /// For an app with no rule and nothing remembered; none leaves the source unchanged.
    pub default_slot: Option<SlotId>,
    /// For a launcher panel with no rule and nothing remembered, before the default slot.
    pub launcher_slot: Option<SlotId>,
    pub restores_after_password: bool,
    /// Slots that exist: a rule or default naming a deleted slot does nothing.
    pub slots: BTreeSet<SlotId>,
    pub website_rules: Vec<WebsiteRule>,
    pub program_rules: Vec<ProgramRule>,
    pub program_rules_paused: bool,
    pub reads_herdr_over_ssh: bool,
}

/// Of two rules for one app the later one holds.
fn by_app(rules: Vec<AppRule>) -> BTreeMap<String, AppRule> {
    let mut result = BTreeMap::new();
    for rule in rules {
        text::set_entry(&mut result, rule.app.clone(), rule);
    }
    result
}

impl ActivationSettings {
    pub fn of(config: &Config) -> Self {
        ActivationSettings {
            remembers_per_app: config.remembers_per_app,
            rules: by_app(config.app_rules.clone()),
            default_slot: config.default_slot.clone(),
            launcher_slot: config.launcher_slot(),
            restores_after_password: config.restores_after_password,
            slots: config.slots.iter().map(|s| s.id.clone()).collect(),
            website_rules: config.website_rules.clone(),
            program_rules: config.program_rules.clone(),
            program_rules_paused: config.program_rules_paused,
            reads_herdr_over_ssh: config.reads_herdr_over_ssh,
        }
    }

    /// Whether anything needs to follow app activations at all.
    pub fn is_anything_on(&self) -> bool {
        self.remembers_per_app
            || !self.rules.is_empty()
            || self.default_slot.is_some()
            || self.restores_after_password
            || !self.website_rules.is_empty()
            || (!self.program_rules_paused && !self.program_rules.is_empty())
            || self.launcher_slot.as_ref().is_some_and(|slot| self.slots.contains(slot))
    }

    /// Whether the pages of this browser are read.
    pub fn watches_websites(&self, app: &str) -> bool {
        !self.website_rules.is_empty() && !self.leaves_source_alone(app)
    }

    /// Whether the programs in this terminal are read.
    pub fn watches_programs(&self, app: &str) -> bool {
        !self.program_rules_paused && !self.program_rules.is_empty() && !self.leaves_source_alone(app)
    }

    pub fn website_rule_target(&self, domain: &str) -> Option<&RuleTarget> {
        self.website_rules.iter().rev().find(|r| text::same(&r.domain, domain)).map(|r| &r.target)
    }

    pub fn program_rule_target(&self, name: &str) -> Option<&RuleTarget> {
        self.program_rules.iter().rev().find(|r| text::same(&r.name, name)).map(|r| &r.target)
    }

    /// What the website rule for this domain selects: nothing for a Keep as is site or a deleted slot.
    /// None when there is no such rule.
    pub fn website_target(&self, domain: &str) -> Option<ActivationTarget> {
        self.website_rule_target(domain).map(|t| self.existing(t))
    }

    pub fn program_target(&self, name: &str) -> Option<ActivationTarget> {
        if self.program_rules_paused {
            return None;
        }
        self.program_rule_target(name).map(|t| self.existing(t))
    }

    fn existing(&self, target: &RuleTarget) -> ActivationTarget {
        match target {
            RuleTarget::Slot(slot) if self.slots.contains(slot) => ActivationTarget::Slot(slot.clone()),
            _ => ActivationTarget::None,
        }
    }

    /// Keep as is: CmdIME never changes the input source in that app, Password Put-back included.
    pub fn leaves_source_alone(&self, app: &str) -> bool {
        text::entry(&self.rules, app).is_some_and(|r| r.target == RuleTarget::KeepAsIs)
    }

    /// Whether the source used in this app is recorded. A rule decides for its own app.
    pub fn uses_memory(&self, app: &str) -> bool {
        match text::entry(&self.rules, app) {
            None => self.remembers_per_app,
            Some(rule) => rule.target != RuleTarget::KeepAsIs && rule.remembers_instead,
        }
    }

    /// App Rule beats App Memory unless the rule says to remember instead; the default slot only
    /// covers an app with neither.
    pub fn target(&self, app: &str, remembered: Option<&str>) -> ActivationTarget {
        if self.uses_memory(app)
            && let Some(source) = remembered
        {
            return ActivationTarget::Source(source.to_owned());
        }
        if let Some(rule) = text::entry(&self.rules, app) {
            return self.existing(&rule.target);
        }
        let exists = |slot: &&SlotId| self.slots.contains(*slot);
        let launcher = self.launcher_slot.as_ref().filter(|_| catalog::is_launcher(app)).filter(exists);
        launcher.or(self.default_slot.as_ref().filter(exists)).map_or(ActivationTarget::None, |slot| ActivationTarget::Slot(slot.clone()))
    }
}

impl Json for ActivationSettings {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let rules: Vec<AppRule> = f.or("rules", Vec::new())?;
        Ok(ActivationSettings {
            remembers_per_app: f.or("remembersPerApp", false)?,
            rules: by_app(rules),
            default_slot: f.maybe("defaultSlot")?,
            launcher_slot: f.maybe("launcherSlot")?,
            restores_after_password: f.or("restoresAfterPasswordField", false)?,
            slots: f.or::<Vec<SlotId>>("slotIDs", Vec::new())?.into_iter().collect(),
            website_rules: f.or("websiteRules", Vec::new())?,
            program_rules: f.or("programRules", Vec::new())?,
            program_rules_paused: f.or("programRulesPaused", false)?,
            reads_herdr_over_ssh: f.or("readsHerdrMachinesOverSSH", false)?,
        })
    }

    fn write(&self) -> Value {
        Writer::default()
            .put("remembersPerApp", &self.remembers_per_app)
            .put("rules", &self.rules.values().cloned().collect::<Vec<_>>())
            .put_some("defaultSlot", &self.default_slot)
            .put_some("launcherSlot", &self.launcher_slot)
            .put("restoresAfterPasswordField", &self.restores_after_password)
            .put("slotIDs", &self.slots.iter().cloned().collect::<Vec<_>>())
            .put("websiteRules", &self.website_rules)
            .put("programRules", &self.program_rules)
            .put("programRulesPaused", &self.program_rules_paused)
            .put("readsHerdrMachinesOverSSH", &self.reads_herdr_over_ssh)
            .done()
    }
}
