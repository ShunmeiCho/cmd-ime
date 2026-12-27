//! The core by function name, with JSON in and out: what the Mac app calls for everything that is not
//! a key press, and what the recorded cases are replayed through.

use crate::attempt::Plan;
use crate::auto_space::{self, Before, Direction};
use crate::catalog::{self, LauncherPresence, LauncherRead};
use crate::clock::Time;
use crate::gesture::{self, Arbiter, EventKind, Fate, Fired, KeyEvent};
use crate::herdr::{self, Machine};
use crate::json::{self, Exact, Fields, Json, Object, ReadError, ReadResult, Unreadable, Writer};
use crate::lab;
use crate::language_names;
use crate::layout::{self, Anchor, Archetype, Badge, Drawn, Look, Mark, Metrics, Rect, Size, Symbol};
use crate::matcher::{self, Explanation};
use crate::memory::{Activation, Moment, Reading, Restore, Seen, Surface, SurfaceKind, Tracker};
use crate::model::*;
use crate::recipe::{self, Recipe, RecipeProblem};
use crate::rules::{self, ActivationSettings, ActivationTarget, AppRule, ProgramRule, WebsiteRule};
use crate::shortcut::{self, ShortcutError};
use crate::slots::{RemovedBinding, RemovedSlot, SlotError, SourceSelection, SourceUsage};
use crate::source_command::{self, Request, Step};
use crate::store::{self, BackUp, Imported, Opened, Reloaded};
use crate::triggers::{self, Category, SystemChord, TriggerError};
use crate::website::{self, Address};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Why a call has no result: a name for the program and what it is about.
#[derive(Debug, Clone, PartialEq)]
pub struct Fail {
    pub kind: &'static str,
    pub about: Value,
}

impl From<ReadError> for Fail {
    fn from(error: ReadError) -> Self {
        Fail { kind: "unreadableInput", about: Value::String(error.to_string()) }
    }
}

impl From<SlotError> for Fail {
    fn from(error: SlotError) -> Self {
        let (kind, about) = match error {
            SlotError::SourceAlreadyUsed => ("sourceAlreadyUsed", Value::Null),
            SlotError::LastSlot => ("lastSlot", Value::Null),
            SlotError::InvalidName => ("invalidName", Value::Null),
            SlotError::DuplicateName => ("duplicateName", Value::Null),
            SlotError::InvalidTint(tint) => ("invalidTint", tint.write()),
            SlotError::UnknownSlot(slot) => ("unknownSlot", slot.write()),
            SlotError::SlotAlreadyExists(slot) => ("slotAlreadyExists", slot.write()),
            SlotError::InvalidSource => ("invalidSource", Value::Null),
            SlotError::InvalidSymbol(symbol) => ("invalidSymbol", symbol.write()),
        };
        Fail { kind, about }
    }
}

impl From<TriggerError> for Fail {
    fn from(error: TriggerError) -> Self {
        let (kind, about) = match error {
            TriggerError::ReservedBySystem(trigger) => ("reservedBySystem", trigger.write()),
            TriggerError::Conflict(binding) => ("conflict", binding.write()),
            TriggerError::Mismatched(category) => ("mismatched", category.write()),
            TriggerError::SameSlot => ("sameSlot", Value::Null),
            TriggerError::UnknownSlot(slot) => ("unknownSlot", slot.write()),
        };
        Fail { kind, about }
    }
}

impl From<ShortcutError> for Fail {
    fn from(error: ShortcutError) -> Self {
        let (kind, about) = match error {
            ShortcutError::Empty => ("empty", Value::Null),
            ShortcutError::UnknownKey(key) => ("unknownKey", key.write()),
            ShortcutError::MissingKey(text) => ("missingKey", text.write()),
            ShortcutError::DuplicateModifier(key) => ("duplicateModifier", key.write()),
        };
        Fail { kind, about }
    }
}

type Answer = Result<Value, Fail>;

struct Call<'a> {
    fields: Fields<'a>,
    /// A file's bytes, for the calls that read one.
    raw: Option<&'a [u8]>,
}

impl Call<'_> {
    fn need<T: Json>(&self, key: &str) -> ReadResult<T> {
        self.fields.need(key)
    }
    fn maybe<T: Json>(&self, key: &str) -> ReadResult<Option<T>> {
        self.fields.maybe(key)
    }
    fn list<T: Json>(&self, key: &str) -> ReadResult<Vec<T>> {
        self.fields.or(key, Vec::new())
    }
    fn config(&self) -> ReadResult<Config> {
        self.need("config")
    }
    fn slot(&self) -> ReadResult<SlotId> {
        self.need("slot")
    }
    fn text(&self, key: &str) -> ReadResult<String> {
        self.need(key)
    }
    fn number(&self, key: &str) -> ReadResult<f64> {
        Ok(self.need::<Exact>(key)?.0)
    }
    fn archetype(&self) -> ReadResult<Archetype> {
        self.need("archetype")
    }
    fn trigger(&self) -> ReadResult<KeyTrigger> {
        self.need("trigger")
    }
    fn sides(&self) -> ReadResult<Sides> {
        let sides: BTreeMap<String, Side> = self.need("sides")?;
        Ok(sides.into_iter().filter_map(|(m, s)| Some((Modifier::from_text(&m)?, s))).collect())
    }
    fn sources(&self) -> ReadResult<Vec<InputSource>> {
        self.list("sources")
    }
    /// A source given in full, or by its id in the list of sources.
    fn source(&self) -> ReadResult<InputSource> {
        self.need("source")
    }
}

/// The settings as they came from a file: with everything the file holds, or, for a platform that has no
/// place for what this build cannot read, without that (`knownOnly`).
fn settings(call: &Call<'_>, config: Config) -> ReadResult<Value> {
    Ok(if call.fields.or("knownOnly", false)? { config.known_only() } else { config }.write())
}

fn unreadable(why: &store::Unreadable) -> Value {
    json!({ "kind": "unreadable", "reason": why.reason, "missing": why.missing })
}

fn changed(config: Config) -> Answer {
    Ok(json!({ "config": config.write() }))
}

fn pairs(list: Vec<(SlotId, KeyTrigger)>) -> Value {
    list.into_iter().map(|(slot, trigger)| json!({ "slot": slot.0, "trigger": trigger.write() })).collect()
}

fn activation(target: ActivationTarget) -> Value {
    match target {
        ActivationTarget::None => json!({ "kind": "none" }),
        ActivationTarget::Source(source) => json!({ "kind": "source", "source": source }),
        ActivationTarget::Slot(slot) => json!({ "kind": "slot", "slot": slot.0 }),
    }
}

fn number(value: f64) -> Answer {
    Ok(Exact(value).write())
}

fn found(source: Option<&InputSource>) -> Value {
    source.map_or(Value::Null, |s| Value::String(s.id.clone()))
}

fn ids<'a>(sources: impl IntoIterator<Item = &'a InputSource>) -> Value {
    sources.into_iter().map(|s| Value::String(s.id.clone())).collect()
}

type Function = fn(&Call<'_>) -> Answer;

const FUNCTIONS: &[(&str, Function)] = &[
    // Shortcuts
    ("shortcut.parse", |c| Ok(shortcut::parse(&c.text("text")?)?.write())),
    ("shortcut.text", |c| {
        let trigger = c.trigger()?;
        Ok(json!({ "text": trigger.display_name(), "modifiers": trigger.modifier_key_names() }))
    }),
    ("shortcut.oneShot", |c| Ok(shortcut::one_shot_for(c.need("keyCode")?).write())),
    ("shortcut.requiringSides", |c| Ok(c.trigger()?.requiring_sides(c.sides()?).write())),
    ("shortcut.validSides", |c| {
        let sides = KeyTrigger::valid_sides(c.sides()?, c.need("kind")?, &c.need::<Vec<Modifier>>("modifiers")?);
        Ok(sides.into_iter().map(|(m, s)| (m.text().to_owned(), s.write())).collect())
    }),
    ("shortcut.tables", |_| {
        let named = |list: &[(&str, i64, &str)]| -> Value {
            list.iter().map(|(alias, code, name)| json!({ "alias": alias, "keyCode": code, "keyName": name })).collect()
        };
        let modifiers: Value = shortcut::MODIFIER_NAMES.iter().map(|(alias, m)| json!({ "alias": alias, "modifier": m.text() })).collect();
        Ok(json!({ "oneShot": named(shortcut::ONE_SHOT_NAMES), "modifiers": modifiers, "keys": named(shortcut::KEY_NAMES) }))
    }),
    ("language.name", |c| Ok(language_names::english_name(&c.text("code")?).map(str::to_owned).write())),
    // The settings file
    ("config.default", |_| Ok(Config::default().write())),
    ("config.read", |c| {
        let (config, unread) = match c.raw {
            Some(file) => store::read(file).map_err(|why| Fail { kind: "unreadableFile", about: unreadable(&why) })?,
            None => Config::read_counting(&c.need("config")?)?,
        };
        Ok(json!({ "config": settings(c, config)?, "unreadableBindings": unread }))
    }),
    ("config.migrated", |c| changed(c.config()?.migrated())),
    ("config.open", |c| {
        Ok(match store::open(c.raw) {
            Opened::FirstRun(config) => json!({ "kind": "firstRun", "config": config.write() }),
            Opened::Loaded { config, migrated_from, unread_bindings } => json!({
                "kind": "loaded",
                "config": settings(c, config)?,
                "migratedFrom": migrated_from.write(),
                "unreadableBindings": unread_bindings,
            }),
            Opened::Unreadable { why, replacement } => {
                let mut answer = unreadable(&why);
                answer["config"] = replacement.write();
                answer
            }
        })
    }),
    ("config.save", |c| {
        let (text, backup) = store::save(&c.config()?, c.raw);
        let backup = backup.map(|b| match b {
            BackUp::BeforeSlots => "beforeSlots",
            BackUp::Unreadable => "unreadable",
        });
        Ok(json!({ "text": text, "backup": backup }))
    }),
    ("config.reload", |c| {
        Ok(match store::reload(c.raw, &c.need("applied")?) {
            Reloaded::Unchanged => json!({ "kind": "unchanged" }),
            Reloaded::Apply { config, unread_bindings } => {
                json!({ "kind": "apply", "config": settings(c, config)?, "unreadableBindings": unread_bindings })
            }
            Reloaded::Unreadable(why) => unreadable(&why),
        })
    }),
    ("config.import", |c| {
        Ok(match store::import(c.raw.unwrap_or_default()) {
            Imported::TooNew(version) => json!({ "kind": "tooNew", "version": version, "supported": CURRENT_VERSION }),
            Imported::Unreadable(why) => unreadable(&why),
            Imported::Ready { config, text, unread_bindings } => {
                json!({ "kind": "ready", "config": settings(c, config)?, "text": text, "unreadableBindings": unread_bindings })
            }
        })
    }),
    // Slots
    ("slots.palette", |_| Ok(json!(PALETTE))),
    ("slots.detected", |c| changed(Config::detected(&c.sources()?))),
    ("slots.rebuild", |c| changed(c.config()?.rebuilding_slots(&c.sources()?))),
    ("slots.find", |c| Ok(c.config()?.slot_matching(&c.text("query")?).map(|s| s.id.clone()).write())),
    ("slots.name", |c| Ok(Value::String(c.config()?.slot_name(&c.slot()?)))),
    ("slots.unassigned", |c| Ok(ids(c.config()?.unassigned_sources(&c.sources()?)))),
    ("slots.duplicates", |c| Ok(c.config()?.duplicate_slots(&c.slot()?, &c.sources()?).write())),
    ("slots.status", |c| Ok(c.config()?.source_status(&c.slot()?, &c.sources()?).write())),
    ("slots.nextFreeOneShot", |c| Ok(c.config()?.next_free_one_shot().write())),
    ("slots.add", |c| {
        let (config, slot) = c.config()?.adding_slot(&c.source()?, c.maybe::<String>("name")?.as_deref(), c.maybe("index")?)?;
        Ok(json!({ "config": config.write(), "slot": slot.write() }))
    }),
    ("slots.assign", |c| changed(c.config()?.assigning_source(&c.source()?, &c.slot()?)?)),
    ("slots.remove", |c| {
        let (config, removed) = c.config()?.removing_slot(&c.slot()?)?;
        Ok(json!({ "config": config.write(), "removed": removed.write() }))
    }),
    ("slots.restore", |c| {
        let (config, skipped) = c.config()?.restoring_slot(&c.need::<RemovedSlot>("removed")?)?;
        Ok(json!({ "config": config.write(), "skipped": skipped.iter().map(RemovedBinding::write).collect::<Value>() }))
    }),
    ("slots.moveTo", |c| changed(c.config()?.moving_slot_to(c.need("from")?, c.need("to")?))),
    ("slots.moveBy", |c| changed(c.config()?.moving_slot_by(&c.slot()?, c.need("offset")?))),
    ("slots.rename", |c| changed(c.config()?.renaming_slot(&c.slot()?, &c.text("name")?)?)),
    ("slots.tint", |c| changed(c.config()?.tinting_slot(&c.slot()?, &c.text("tint")?)?)),
    ("slots.symbol", |c| changed(c.config()?.setting_symbol(&c.slot()?, c.maybe::<String>("symbol")?.as_deref())?)),
    ("slots.validSymbol", |c| Ok(valid_symbol(&c.text("symbol")?).write())),
    ("slots.usage", |c| {
        Ok(match c.config()?.source_usage(&c.source()?, &c.sources()?) {
            SourceUsage::Available => json!({ "kind": "available" }),
            SourceUsage::Owned(slot) => json!({ "kind": "owned", "slot": slot.0 }),
            SourceUsage::Resolved(slot, tier) => json!({ "kind": "resolved", "slot": slot.0, "tier": tier.text() }),
        })
    }),
    ("slots.selection", |c| {
        Ok(match c.config()?.source_selection(&c.source()?, &c.slot()?, &c.sources()?) {
            SourceSelection::Unchanged => json!({ "kind": "unchanged" }),
            SourceSelection::Assign => json!({ "kind": "assign" }),
            SourceSelection::Swap(slot) => json!({ "kind": "swap", "slot": slot.0 }),
            SourceSelection::UsedBy(slot) => json!({ "kind": "usedBy", "slot": slot.0 }),
            SourceSelection::Unavailable => json!({ "kind": "unavailable" }),
        })
    }),
    ("slots.select", |c| changed(c.config()?.selecting_source(&c.source()?, &c.slot()?, &c.sources()?)?)),
    ("slots.swap", |c| changed(c.config()?.swapping_sources(&c.need("first")?, &c.need("second")?, &c.sources()?)?)),
    // Matching
    ("match.find", |c| {
        let (slot, sources, config) = (c.slot()?, c.sources()?, c.config()?);
        let result = matcher::find(&slot, &sources, &config);
        Ok(json!({ "source": found(result.source), "tier": result.tier.text(), "value": result.value }))
    }),
    ("match.slotOf", |c| Ok(matcher::slot_of(c.maybe::<String>("source")?.as_deref(), &c.sources()?, &c.config()?).write())),
    ("match.all", |c| {
        let (sources, config) = (c.sources()?, c.config()?);
        let best = |slot: &Slot| Some((slot.id.0.clone(), Value::String(matcher::best(&slot.id, &sources, &config)?.id.clone())));
        Ok(Value::Object(config.slots.iter().filter_map(best).collect::<Object>()))
    }),
    ("match.explain", |c| {
        let (slot, sources, config) = (c.slot()?, c.sources()?, c.config()?);
        Ok(match matcher::explain(&slot, &sources, &config) {
            Explanation::Pinned => json!({ "kind": "pinned" }),
            Explanation::UnavailablePreferred { preferred, using } => {
                json!({ "kind": "unavailablePreferred", "preferred": preferred, "source": using.id })
            }
            Explanation::Automatic(source) => json!({ "kind": "automatic", "source": source.id }),
            Explanation::Unmatched => json!({ "kind": "unmatched" }),
        })
    }),
    ("match.selectable", |c| Ok(ids(matcher::selectable(&c.sources()?)))),
    ("match.onePerID", |c| Ok(matcher::one_per_id(c.sources()?).write())),
    ("match.added", |c| Ok(ids(matcher::new_selectable(&c.list("previous")?, &c.sources()?)))),
    ("match.sanitize", |c| changed(c.config()?.sanitizing_preferred_ids(&c.sources()?))),
    ("match.pin", |c| changed(c.config()?.pinning(&c.text("source")?, &c.slot()?))),
    ("match.primaryLanguage", |c| Ok(c.source()?.primary_language().write())),
    // Triggers
    ("triggers.collide", |c| Ok(Value::Bool(triggers::collide(&c.need("existing")?, &c.need("candidate")?)))),
    ("triggers.fits", |c| Ok(Value::Bool(c.need::<Category>("category")?.fits(&c.trigger()?)))),
    ("triggers.reserved", |c| Ok(Value::Bool(triggers::is_reserved(&c.trigger()?, &c.list::<SystemChord>("reserved")?)))),
    ("triggers.conflict", |c| Ok(c.config()?.conflicting_binding(&c.trigger()?, &c.slot()?).cloned().write())),
    ("triggers.oneShotConflict", |c| Ok(c.config()?.one_shot_conflict(&c.trigger()?, &c.slot()?).write())),
    ("triggers.inCategory", |c| Ok(c.config()?.binding_in(&c.slot()?, c.need("category")?).cloned().write())),
    ("triggers.replace", |c| {
        let trigger: Option<KeyTrigger> = c.maybe("trigger")?;
        changed(c.config()?.replacing_trigger(&c.slot()?, c.need("category")?, trigger.as_ref())?)
    }),
    ("triggers.bindSlot", |c| changed(c.config()?.binding_slot(c.trigger()?, c.slot()?))),
    ("triggers.leftWithout", |c| Ok(c.config()?.left_without_trigger(&c.trigger()?, &c.slot()?).write())),
    ("triggers.unbindSlot", |c| changed(c.config()?.unbinding_slot(&c.slot()?))),
    ("triggers.remap", |c| changed(c.config()?.remapping(c.trigger()?, c.need("output")?))),
    ("triggers.peek", |c| Ok(c.config()?.peek().cloned().write())),
    ("triggers.replacePeek", |c| {
        let trigger: Option<KeyTrigger> = c.maybe("trigger")?;
        changed(c.config()?.replacing_peek(trigger.as_ref(), &c.list::<SystemChord>("reserved")?)?)
    }),
    ("triggers.bindPeek", |c| {
        let (config, displaced) = c.config()?.binding_peek(c.trigger()?);
        Ok(json!({ "config": config.write(), "displaced": displaced.write() }))
    }),
    ("triggers.toggle", |c| {
        let config = c.config()?;
        let slots = config.toggle_slots().map(|(a, b)| vec![a, b]);
        Ok(json!({ "binding": config.toggle().cloned().write(), "slots": slots.write() }))
    }),
    ("triggers.toggleTakeover", |c| Ok(c.config()?.toggle_takeover(&c.trigger()?, &c.need("first")?, &c.need("second")?).cloned().write())),
    ("triggers.replaceToggle", |c| {
        let trigger: Option<KeyTrigger> = c.maybe("trigger")?;
        let reserved: Vec<SystemChord> = c.list("reserved")?;
        changed(c.config()?.replacing_toggle(trigger.as_ref(), &c.need("first")?, &c.need("second")?, &reserved)?)
    }),
    ("triggers.toggleGiveBack", |c| {
        let config = c.config()?;
        let toggle: Option<Binding> = c.maybe("toggle")?;
        let given = config.toggle_give_back(toggle.as_ref().or(config.toggle()));
        Ok(given.map_or(Value::Null, |(slot, trigger)| json!({ "slot": slot.0, "trigger": trigger.write() })))
    }),
    ("triggers.bindToggle", |c| {
        let (config, displaced) = c.config()?.binding_toggle(c.trigger()?, c.need("first")?, c.need("second")?)?;
        Ok(json!({ "config": config.write(), "displaced": displaced.write() }))
    }),
    ("triggers.toggleTarget", |c| {
        let current: Option<SlotId> = c.maybe("current")?;
        Ok(triggers::toggle_target(&c.need("first")?, &c.need("second")?, current.as_ref(), &c.list("recent")?).write())
    }),
    ("triggers.startsEpoch", |c| Ok(Value::Bool(c.config()?.starts_epoch(&c.need("next")?)))),
    ("triggers.ofSlots", |c| Ok(pairs(c.config()?.slot_triggers()))),
    ("triggers.texts", |c| Ok(c.config()?.trigger_texts(&c.slot()?).write())),
    ("triggers.chords", |c| Ok(pairs(c.config()?.chord_triggers()))),
    ("triggers.reaching", |c| Ok(pairs(c.config()?.reaching_triggers()))),
    ("triggers.slotOnKey", |c| Ok(c.config()?.slot_on_key(&c.text("keyName")?).write())),
    // Rules
    ("rules.settings", |c| Ok(ActivationSettings::of(&c.config()?).write())),
    ("rules.isAnythingOn", |c| Ok(Value::Bool(c.need::<ActivationSettings>("settings")?.is_anything_on()))),
    ("rules.ofApp", |c| {
        let (settings, app) = (c.need::<ActivationSettings>("settings")?, c.text("app")?);
        Ok(json!({
            "target": activation(settings.target(&app, c.maybe::<String>("remembered")?.as_deref())),
            "usesMemory": settings.uses_memory(&app),
            "leavesSourceAlone": settings.leaves_source_alone(&app),
            "watchesWebsites": settings.watches_websites(&app),
            "watchesPrograms": settings.watches_programs(&app),
        }))
    }),
    ("rules.ofPage", |c| {
        let (settings, key) = (c.need::<ActivationSettings>("settings")?, c.text("key")?);
        let target = match c.need("kind")? {
            SurfaceKind::Browser => settings.website_target(&key),
            SurfaceKind::Terminal => settings.program_target(&key),
        };
        Ok(target.map_or(Value::Null, activation))
    }),
    ("rules.launcherSlot", |c| Ok(c.config()?.launcher_slot().write())),
    ("rules.englishSlot", |c| Ok(c.config()?.english_slot().write())),
    ("rules.app", |c| Ok(c.config()?.app_rule(&c.text("app")?).cloned().write())),
    // Reading settings leaves one rule per domain, the last. Settings a platform put together itself may
    // have two, and then the first is the one in the list.
    ("rules.website", |c| {
        let mut config = c.config()?;
        let given = c.fields.raw("config").and_then(|given| given.get("websiteRules"));
        config.website_rules = Unreadable::split(given.filter(|rules| !rules.is_null()))?.0;
        Ok(config.website_rule(&c.text("domain")?).cloned().write())
    }),
    ("rules.program", |c| Ok(rules::program_rule_for(&c.text("name")?, &c.list::<ProgramRule>("rules")?).cloned().write())),
    ("rules.onePerDomain", |c| Ok(rules::one_per_domain(c.list("rules")?).write())),
    ("rules.onePerName", |c| Ok(rules::one_per_name(c.list("rules")?).write())),
    ("rules.setApp", |c| changed(c.config()?.setting_app_rule(c.need::<AppRule>("rule")?))),
    ("rules.removeApp", |c| changed(c.config()?.removing_app_rule(&c.text("app")?))),
    ("rules.setWebsite", |c| changed(c.config()?.setting_website_rule(c.need::<WebsiteRule>("rule")?))),
    ("rules.removeWebsite", |c| changed(c.config()?.removing_website_rule(&c.text("domain")?))),
    ("rules.setProgram", |c| changed(c.config()?.setting_program_rule(c.need::<ProgramRule>("rule")?))),
    ("rules.removeProgram", |c| changed(c.config()?.removing_program_rule(&c.text("name")?))),
    ("rules.forHost", |c| {
        Ok(rules::website_rule_for(&c.text("host")?, &c.list::<WebsiteRule>("rules")?).map(|r| r.domain.clone()).write())
    }),
    ("rules.matching", |c| Ok(rules::website_rule_for(&c.text("host")?, &c.list::<WebsiteRule>("rules")?).cloned().write())),
    ("rules.programName", |c| Ok(rules::program_name(&c.text("text")?).write())),
    ("rules.programContext", |c| {
        Ok(herdr::program_context(c.maybe::<String>("program")?.as_deref(), &c.list::<ProgramRule>("rules")?).write())
    }),
    // Addresses. The platform parses them, so that an international name reads as the system reads it.
    ("website.toParse", |c| Ok(website::addresses_to_parse(&c.text("text")?).write())),
    ("website.domain", |c| {
        let parsed: BTreeMap<String, Address> = c.need("parsed")?;
        let domain = website::normalized(&c.text("text")?, &|address| parsed.get(address).cloned());
        Ok(domain.map_or(Value::Null, |d| json!({ "domain": d.domain, "includesSubdomains": d.includes_subdomains })))
    }),
    ("website.host", |c| Ok(website::host_of(&c.need("address")?).write())),
    // Apps
    ("catalog.tables", |_| {
        let browsers: Value = catalog::BROWSERS
            .iter()
            .map(|(id, engine, is_measured)| json!({ "id": id, "engine": engine.text(), "isMeasured": is_measured }))
            .collect();
        Ok(json!({ "browsers": browsers, "launchers": catalog::LAUNCHERS, "terminals": catalog::TERMINALS }))
    }),
    ("catalog.app", |c| {
        let app = c.text("app")?;
        Ok(json!({
            "isBrowser": catalog::reads_as_browser(&app, &c.list("schemes")?),
            "isLauncher": catalog::is_launcher(&app),
            "isTerminal": catalog::is_terminal(&app),
            "name": catalog::launcher_display_name(&app),
        }))
    }),
    ("catalog.countsAsApp", |c| Ok(Value::Bool(catalog::counts_as_app(c.maybe::<String>("app")?.as_deref(), c.need("isRegular")?)))),
    ("launcher.maximumLookDelay", |_| Ok(json!(catalog::MAXIMUM_LOOK_DELAY))),
    ("launcher.step", |c| {
        let mut presence: LauncherPresence = c.maybe("state")?.unwrap_or_default();
        let answer = launcher_step(&mut presence, c.fields)?;
        Ok(json!({ "state": presence.write(), "answer": answer }))
    }),
    ("launcher.replay", |c| {
        let mut presence = LauncherPresence::default();
        c.list::<Value>("steps")?.iter().map(|s| launcher_step(&mut presence, Fields::of(s)?)).collect()
    }),
    ("herdr.machineInTitle", |c| Ok(herdr::machine_in_title(&c.text("title")?).map(str::to_owned).write())),
    ("herdr.machine", |c| {
        let machines: Vec<Machine> = c.list("machines")?;
        let machine = herdr::machine_for(&c.text("name")?, c.maybe::<String>("local")?.as_deref(), &machines);
        Ok(machine.map(|m| m.id.clone()).write())
    }),
    // Recipes
    ("recipe.plan", |c| {
        let target: InputSource = c.need("target")?;
        let current: Option<InputSource> = c.maybe("current")?;
        let user: Vec<Recipe> = c.list("recipes")?;
        Ok(json!({
            "strategy": recipe::strategy(&target, &user).text(),
            "delayMs": recipe::delay_ms(&target, &user),
            "needsKana": recipe::needs_kana(&target, current.as_ref(), &user),
        }))
    }),
    ("recipe.builtIn", |_| Ok(recipe::BUILT_IN.iter().map(|(prefix, strategy)| Recipe::new(*prefix, *strategy).write()).collect())),
    ("recipe.readFile", |c| {
        // Bytes that are no text are no JSON either.
        let text = match c.raw {
            // One byte order mark is part of the encoding; a second one is a character JSON has no place for.
            Some(file) => json::text_of(file).ok().filter(|text| !text.starts_with('\u{FEFF}')).unwrap_or_default(),
            None => c.text("text")?,
        };
        let (recipes, problems) = recipe::read_file(&text);
        let problem = |p: &RecipeProblem| match p {
            RecipeProblem::InvalidFile => json!({ "kind": "invalidFile" }),
            RecipeProblem::UnknownShape(entry) => json!({ "kind": "unknownShape", "entry": entry }),
            RecipeProblem::EmptyPrefix(entry) => json!({ "kind": "emptyPrefix", "entry": entry }),
        };
        Ok(json!({ "recipes": recipes.write(), "problems": problems.iter().map(problem).collect::<Value>() }))
    }),
    // Auto space
    ("autoSpace.before", |c| Ok(auto_space::classify(c.maybe::<String>("text")?.as_deref()).write())),
    ("autoSpace.crossing", |c| {
        let previous: Option<InputSource> = c.maybe("previous")?;
        Ok(auto_space::crossing(previous.as_ref(), &c.need("target")?).write())
    }),
    ("autoSpace.needsSpace", |c| {
        let (direction, before): (Direction, Before) = (c.need("direction")?, c.need("before")?);
        let (typed, chord): (String, Option<bool>) = (c.need("typed")?, c.maybe("chord")?);
        Ok(Value::Bool(
            auto_space::needs_space(direction, before)
                && auto_space::qualifies(direction, auto_space::only_character(&typed), chord == Some(true)),
        ))
    }),
    // App memory
    ("memory.isTriggerPending", |c| Ok(Value::Bool(c.need::<Moment>("moment")?.is_trigger_pending()))),
    ("memory.new", |c| {
        let tracker =
            Tracker::new(c.maybe("ownApp")?, c.maybe("front")?, c.maybe("surface")?, c.fields.or("generation", 0)?, c.need("settings")?);
        Ok(json!({ "state": held(&tracker), "view": view(&tracker), "comparedSources": tracker.compared_sources() }))
    }),
    ("memory.step", |c| {
        let mut tracker = Tracker::read(&json::parse(&c.text("state")?)?)?;
        let restore = step(&mut tracker, c.fields)?;
        Ok(json!({
            "state": held(&tracker),
            "restore": restore.write(),
            "view": view(&tracker),
            "comparedSources": tracker.compared_sources(),
        }))
    }),
    ("memory.replay", |c| {
        let mut tracker =
            Tracker::new(c.maybe("ownApp")?, c.maybe("front")?, c.maybe("surface")?, c.fields.or("generation", 0)?, c.need("settings")?);
        let mut answers = Vec::new();
        for event in c.list::<Value>("steps")? {
            let restore = step(&mut tracker, Fields::of(&event)?)?;
            answers.push(json!({ "restore": restore.write(), "view": view(&tracker) }));
        }
        Ok(Value::Array(answers))
    }),
    // Gestures
    ("gesture.timings", |_| {
        Ok(json!({
            "doubleTapWindow": gesture::DOUBLE_TAP_WINDOW,
            "doubleTapOnlyWindow": gesture::DOUBLE_TAP_ONLY_WINDOW,
            "maximumTapHold": gesture::MAXIMUM_TAP_HOLD,
        }))
    }),
    ("gesture.postedKeys", |c| {
        let posted = |b: &Binding| gesture::posted_key(b).map(|key| json!({ "keyCode": key.key_code, "flags": key.flags }));
        Ok(c.list::<Binding>("bindings")?.iter().map(posted).map(|key| key.unwrap_or(Value::Null)).collect())
    }),
    ("gesture.replay", |c| {
        let mut arbiter = Arbiter::new(c.list("bindings")?);
        c.list::<Value>("steps")?.iter().map(|s| gesture_step(&mut arbiter, Fields::of(s)?)).collect()
    }),
    // The reliability lab
    ("lab.tables", |_| {
        Ok(json!({
            "space": lab::SPACE,
            "return": lab::RETURN,
            "pinyin": lab::Expectation::pinyin().write(),
            "japanese": lab::Expectation::japanese().write(),
            "korean": lab::Expectation::korean().write(),
            "keyboardLayout": lab::Expectation::keyboard_layout().write(),
            "latinModeOfJapanese": lab::LatinMode::JAPANESE.write(),
            "latinModeOfPinyin": lab::LatinMode::PINYIN.write(),
            "probeKeyCodes": lab::LatinMode::PROBE_KEYS,
        }))
    }),
    ("lab.expectation", |c| Ok(lab::expectation_for(&c.text("source")?).write())),
    ("lab.accepts", |c| Ok(Value::Bool(c.need::<lab::Expectation>("expectation")?.accepts(&c.text("text")?)))),
    ("lab.latinMode", |c| Ok(lab::LatinMode::of(&c.text("source")?).write())),
    ("lab.isLatinMode", |c| Ok(Value::Bool(lab::LatinMode::holds(&c.text("probe")?)))),
    ("lab.judge", |c| {
        let seen = lab::Observation { before: c.text("before")?, baseline: c.text("baseline")?, text: c.text("text")? };
        Ok(lab::judge(&seen, c.maybe("expectation")?.as_ref()).write())
    }),
    ("lab.failureMessage", |c| Ok(c.need::<lab::Failure>("failure")?.message().into())),
    ("lab.knownIssue", |c| Ok(lab::known_issue(&c.text("source")?, c.need("failure")?).map(|issue| issue.note.to_owned()).write())),
    ("lab.runShape", |c| {
        let outcomes: Vec<bool> = c.list::<lab::Outcome>("outcomes")?.into_iter().filter_map(lab::Outcome::passed).collect();
        let shape = lab::RunShape::of(&outcomes);
        Ok(json!({
            "attempts": shape.attempts,
            "failures": shape.failures,
            "longestFailureStreak": shape.longest_failure_streak,
            "longestPassStreak": shape.longest_pass_streak,
            "clustering": shape.clustering.write(),
            "failureRate": Exact(shape.failure_rate()).write(),
            "summary": shape.summary(),
        }))
    }),
    ("lab.clusteringSummary", |c| Ok(c.need::<lab::Clustering>("clustering")?.summary().write())),
    // What a modifier key held on its own puts in the flags of an event.
    ("lab.modifierFlags", |c| Ok(gesture::modifier_key(c.need("keyCode")?).map_or(0, |(modifier, _)| gesture::flags::of(modifier)).into())),
    ("lab.plan", |c| {
        let (selects_itself, selects_again) = (c.fields.or("selectsItself", false)?, c.fields.or("selectsAgain", false)?);
        Ok(Plan::new(&c.slot()?, &c.config()?, &c.sources()?, selects_itself, selects_again).write())
    }),
    ("lab.outcome", |c| {
        let plan: Plan = c.need("plan")?;
        let typed = c.text("text")?;
        let verdict = plan.judge(&c.text("before")?, c.maybe::<String>("baseline")?.as_deref(), &typed);
        let is_match = plan.matches(&typed);
        Ok(json!({
            "verdict": verdict.write(),
            "matched": is_match,
            "expectedText": if is_match { &typed } else { &plan.expected_text },
        }))
    }),
    // keyboardctl source
    ("source.tables", |_| {
        Ok(json!({
            "verbs": source_command::VERBS,
            "flags": source_command::FLAGS,
            "selectOnly": source_command::SELECT_ONLY,
        }))
    }),
    ("source.parse", |c| {
        Ok(match source_command::parse(&c.list::<String>("arguments")?) {
            Request::Read => json!({ "kind": "read" }),
            Request::Select { source, wait_ms } => {
                Writer::default().put("kind", &"select".to_owned()).put("source", &source).put_some("waitMs", &wait_ms).done()
            }
        })
    }),
    ("source.selectOnlyArguments", |c| Ok(json!(source_command::select_only_arguments(&c.text("source")?)))),
    ("source.looksLikeID", |c| Ok(Value::Bool(source_command::looks_like_source(&c.text("word")?, &c.list::<String>("commands")?)))),
    ("source.rejection", |c| {
        let (selectable, keyboard): (Vec<String>, Vec<String>) = (c.list("selectable")?, c.list("keyboardSources")?);
        Ok(source_command::rejection(&c.text("source")?, &selectable, &keyboard, c.need("isInstalled")?).write())
    }),
    ("source.rejectionMessage", |c| Ok(c.need::<source_command::Rejection>("rejection")?.message(&c.text("source")?).write())),
    ("source.step", |c| {
        let (target, current): (InputSource, Option<InputSource>) = (c.need("target")?, c.maybe("current")?);
        let (recipes, arguments): (Vec<Recipe>, Vec<String>) = (c.list("recipes")?, c.list("arguments")?);
        Ok(match source_command::step(&target, current.as_ref(), &recipes, c.need("canPostKeys")?, &arguments) {
            Step::AlreadyCurrent => json!({ "kind": "alreadyCurrent" }),
            Step::NeedsAccessibility => json!({ "kind": "needsAccessibility" }),
            Step::Select { posts_kana } => json!({ "kind": "select", "postsKana": posts_kana }),
        })
    }),
    ("source.shouldRetry", |c| {
        let (current, previous): (Option<String>, Option<String>) = (c.maybe("current")?, c.maybe("previous")?);
        Ok(Value::Bool(source_command::should_retry(current.as_deref(), &c.text("target")?, previous.as_deref())))
    }),
    // The bubble's lengths and places
    ("layout.tables", |_| {
        Ok(json!({
            "badge": layout::BADGE.write(),
            "badgeInk": layout::BADGE_INK.write(),
            "mark": layout::MARK.write(),
            "switcherMinimumFactor": layout::SWITCHER_MINIMUM_FACTOR,
            "badgeMinimumFactor": layout::BADGE_MINIMUM_FACTOR,
            "markMinimumFactor": layout::MARK_MINIMUM_FACTOR,
            "sizeSliderStep": layout::SIZE_SLIDER_STEP,
            "springResponse": layout::SPRING_RESPONSE,
            "settleThreshold": layout::SETTLE_THRESHOLD,
            "staggerDelay": layout::STAGGER_DELAY,
            "revealDuration": layout::REVEAL_DURATION,
            "revealStartScale": layout::REVEAL_START_SCALE,
            "caretOffsetX": layout::CARET_OFFSET_X,
            "caretOffsetY": layout::CARET_OFFSET_Y,
            "screenMargin": layout::SCREEN_MARGIN,
            "maximumFieldHeight": layout::MAXIMUM_FIELD_HEIGHT,
            "maximumLineHeight": layout::MAXIMUM_LINE_HEIGHT,
            "blankCheckMaximumLength": layout::BLANK_CHECK_MAXIMUM_LENGTH,
        }))
    }),
    ("layout.isAdaptive", |c| Ok(Value::Bool(layout::is_adaptive(c.archetype()?, c.need("expandsWhileSwitching")?)))),
    ("layout.archetype", |c| Ok(layout::archetype_for(c.archetype()?, c.need("expandsWhileSwitching")?, c.need("occasion")?).write())),
    ("layout.displays", |c| Ok(c.archetype()?.supported_displays().to_vec().write())),
    ("layout.display", |c| Ok(c.archetype()?.effective_display(c.need("stored")?).write())),
    ("layout.minimumFactor", |c| number(c.archetype()?.minimum_factor())),
    ("layout.effectiveFactor", |c| number(layout::effective_factor(c.number("factor")?, c.archetype()?))),
    ("layout.sliderRange", |c| {
        let (lower, upper) = layout::slider_range(c.archetype()?);
        Ok(json!({ "lower": Exact(lower).write(), "upper": Exact(upper).write() }))
    }),
    ("layout.snappedFactor", |c| number(layout::snapped_factor(c.number("factor")?))),
    ("layout.factorFromSlider", |c| {
        Ok(layout::factor_from_slider(c.number("value")?, c.number("stored")?, c.archetype()?).map(Exact).write())
    }),
    ("layout.metrics", |c| Ok(Metrics::new(c.number("sizeFactor")?, c.number("textScale")?, &c.need::<Look>("look")?).write())),
    ("layout.badge", |c| {
        let symbols: Vec<Symbol> = c.list("symbols")?;
        let of = Drawn {
            size_factor: c.number("sizeFactor")?,
            title_size: c.number("titleSize")?,
            max_bubble_width: c.number("maxBubbleWidth")?,
        };
        Ok(Badge::new(of, &symbols, c.need("activeIndex")?, c.maybe("previousIndex")?).write())
    }),
    ("layout.badgeGlyphSize", |c| number(layout::badge_glyph_size(c.number("textFactor")?, c.need("isDouble")?))),
    ("layout.badgeCellHeight", |c| number(layout::badge_cell_height(c.number("factor")?, c.number("textFactor")?))),
    ("layout.badgeBubbleHeight", |c| number(layout::badge_bubble_height(c.number("factor")?, c.number("textFactor")?))),
    ("layout.badgeGlyphUnits", |c| number(layout::badge_glyph_units(&c.list::<Symbol>("symbols")?))),
    ("layout.mark", |c| Ok(Mark::new(c.number("sizeFactor")?, c.number("titleSize")?, &c.need("symbol")?).write())),
    ("layout.markGlyphSize", |c| number(layout::mark_glyph_size(c.number("textFactor")?))),
    ("layout.markBubbleHeight", |c| number(layout::mark_bubble_height(c.number("factor")?, c.number("textFactor")?))),
    ("layout.markContentUnits", |c| number(layout::mark_content_units(&c.need("symbol")?))),
    ("layout.arrangement", |c| {
        let row: layout::Row = c.need("row")?;
        Ok(layout::Arrangement::new(c.need("slotCount")?, c.need("activeIndex")?, c.maybe("previousIndex")?, &row).write())
    }),
    ("layout.growthProgress", |c| number(layout::growth_progress(c.number("time")?, c.number("response")?))),
    ("layout.settleTime", |c| number(layout::settle_time(c.number("response")?))),
    ("layout.reveal", |c| number(layout::reveal(c.number("time")?, c.need("distance")?))),
    ("layout.revealScale", |c| number(layout::reveal_scale(c.number("reveal")?))),
    ("layout.isGrowthFinished", |c| Ok(Value::Bool(layout::is_growth_finished(c.number("time")?, c.need("maxDistance")?)))),
    // Flat, so that a caller on a frame's budget can read it without a JSON library.
    ("layout.growthMoment", |c| {
        let moment = layout::growth_moment(c.number("time")?, c.need("maxDistance")?);
        let mut answer = Writer::default().put("isFinished", &moment.is_finished).put("progress", &Exact(moment.progress));
        for (distance, (reveal, scale)) in moment.arrivals.iter().enumerate() {
            answer = answer.put(&format!("reveal{distance}"), &Exact(*reveal)).put(&format!("scale{distance}"), &Exact(*scale));
        }
        Ok(answer.done())
    }),
    ("layout.reservedSize", |c| Ok(layout::reserved_size(c.need("compact")?, c.need("expanded")?).write())),
    ("layout.pillSize", |c| Ok(layout::pill_size(c.need("compact")?, c.need("expanded")?, c.number("progress")?).write())),
    // The pill with its corner for either anchor, for a caller that needs both on every frame. The leading edge
    // is the same for both.
    ("layout.pill", |c| {
        let (compact, expanded): (Size, Size) = (c.need("compact")?, c.need("expanded")?);
        let pill = layout::pill_size(compact, expanded, c.number("progress")?);
        let corner = |anchor| layout::pill_origin(pill, layout::reserved_size(compact, expanded), anchor);
        let ((x, bottom_leading), (_, top_leading)) = (corner(Anchor::BottomLeading), corner(Anchor::TopLeading));
        let numbers =
            [("width", pill.width), ("height", pill.height), ("x", x), ("bottomLeading", bottom_leading), ("topLeading", top_leading)];
        Ok(numbers.into_iter().map(|(name, value)| (name.to_owned(), Exact(value).write())).collect::<Object>().into())
    }),
    ("layout.pillOrigin", |c| {
        let (x, y) = layout::pill_origin(c.need("pill")?, c.need("reserved")?, c.need("anchor")?);
        Ok(json!({ "x": Exact(x).write(), "y": Exact(y).write() }))
    }),
    ("layout.rowOffset", |c| number(layout::row_offset(c.number("progress")?, c.number("markGlyphCenter")?, c.number("cellCenter")?))),
    ("layout.cellCenter", |c| {
        let slots: Vec<i64> = c.list("slots")?;
        Ok(layout::cell_centre(c.need("variant")?, &slots, c.need("cells")?, c.need("slot")?).map(Exact).write())
    }),
    ("layout.fromAccessibility", |c| Ok(layout::flipped(c.need("rect")?, c.number("primaryDisplayHeight")?).write())),
    ("layout.place", |c| {
        let pointer = (c.number("pointerX")?, c.number("pointerY")?);
        let placement = layout::place(c.maybe("caret")?, pointer, c.need::<Size>("bubble")?, c.need("visible")?);
        Ok(json!({ "x": Exact(placement.x).write(), "y": Exact(placement.y).write(), "anchor": placement.anchor.write() }))
    }),
    ("layout.resize", |c| Ok(layout::resized(c.need("old")?, c.need("anchor")?, c.need("size")?, c.need("visible")?).write())),
    ("layout.caretCandidates", |c| {
        let candidates = layout::caret_candidates(c.need("caret")?);
        Ok(candidates.into_iter().map(|(location, side)| (side.text().to_owned(), Value::from(location))).collect::<Object>().into())
    }),
    ("layout.caretBeside", |c| Ok(layout::caret_beside(c.need("rect")?, c.need("side")?).write())),
    ("layout.caretBetween", |c| Ok(layout::caret_between(&c.need("before")?, &c.need("after")?).write())),
    ("layout.caretInField", |c| Ok(layout::caret_in_field(c.need::<Rect>("field")?).write())),
    ("layout.caretFromMarker", |c| Ok(layout::caret_from_marker(c.need::<Rect>("bounds")?).write())),
    ("layout.isBlank", |c| Ok(Value::Bool(c.maybe::<String>("text")?.is_some_and(|text| layout::is_blank(&text))))),
];

/// App Memory between two calls, as one piece of text: the caller hands it back unread, and taking apart all
/// the settings in it would cost it more than the step itself.
fn held(tracker: &Tracker) -> Value {
    Value::String(tracker.write().to_string())
}

/// What the platform follows between events.
fn view(tracker: &Tracker) -> Value {
    let watch = |kind| tracker.watch(kind).map_or(Value::Null, |(pid, generation)| json!({ "pid": pid, "generation": generation }));
    json!({
        "front": tracker.front(),
        "generation": tracker.generation(),
        "remembered": tracker.remembered(),
        "website": watch(SurfaceKind::Browser),
        "program": watch(SurfaceKind::Terminal),
        "isHolding": tracker.is_holding(),
        "awaitsSecureInputEnd": tracker.awaits_secure_input_end(),
        "panelOpenedAfter": tracker.panel_opened_after(),
    })
}

/// One thing that happened, under its event name, applied to the tracker.
fn step(tracker: &mut Tracker, f: Fields<'_>) -> Result<Restore, Fail> {
    let event: String = f.need("event")?;
    let moment: Moment = f.or("moment", Moment::default())?;
    let current: Option<String> = f.maybe("current")?;
    let current = current.as_deref();
    let Time(at) = f.or("at", Time(0.0))?;
    let seen = Seen { app: f.maybe("seenApp")?, pid: f.maybe("seenPID")? };
    let slots: BTreeMap<String, SlotId> = f.or("slotOfSource", BTreeMap::new())?;
    let slot_of = |source: &str| slots.get(source).cloned();
    let surface: Option<Surface> = f.maybe("surface")?;
    match event.as_str() {
        "settings" => return Ok(tracker.update(f.need("settings")?, moment)),
        "sourceChanged" => tracker.source_changed(&f.need::<String>("source")?, moment, at),
        "switchConfirmed" => tracker.switch_confirmed(&f.need::<String>("source")?, moment),
        "triggerConfirmed" => {
            let source: String = f.need("source")?;
            tracker.trigger_confirmed(&source, seen.app.as_deref(), f.or("isRegular", true)?, surface, moment, at);
        }
        "secureInputEnded" => return Ok(tracker.secure_input_ended(current, moment, &slot_of)),
        "appActivated" => {
            let activation = Activation {
                app: f.need("app")?,
                is_regular: f.or("isRegular", true)?,
                actual: seen.app,
                surface,
                panel_changed_after: f.maybe::<Time>("panelChangedAfter")?.map(|time| time.0),
            };
            return Ok(tracker.app_activated(&activation, current, moment, &slot_of));
        }
        "pageRead" => {
            let reading: Reading = f.need("reading")?;
            return Ok(tracker.page_read(f.need("kind")?, &reading, &seen, current, moment, &slot_of));
        }
        "holdExpired" => {
            return Ok(tracker.hold_expired(f.need("kind")?, f.need("generation")?, &seen, current, moment, &slot_of));
        }
        "paneFocused" => tracker.pane_focused(f.need("pid")?, &f.need::<String>("pane")?, at, &seen),
        "forget" => tracker.forget(&f.need::<String>("app")?),
        "forgetAll" => tracker.forget_all(),
        _ => return Err(Fail { kind: "unknownEvent", about: Value::String(event) }),
    }
    Ok(Restore::None)
}

/// One read of the focused application, timed or made for a trigger, applied to the launcher presence.
fn launcher_step(presence: &mut LauncherPresence, f: Fields<'_>) -> Answer {
    let step: String = f.need("step")?;
    let read: LauncherRead = f.need("read")?;
    let time = |key: &str| f.need::<Time>(key).map(|time| time.0);
    let changed = match step.as_str() {
        "read" => presence.record(read, time("at")?, f.raw("endedAt").map(|_| time("endedAt")).transpose()?),
        "look" => presence.record_look(read, time("pressedAt")?, time("begunAt")?, time("endedAt")?),
        _ => return Err(Fail { kind: "unknownStep", about: Value::String(step) }),
    };
    Ok(json!({ "changed": changed, "launcher": presence.launcher, "changedAfter": presence.changed_after }))
}

/// One step of a recorded key sequence. A key event answers with its verdict, everything else with
/// what it set off.
fn gesture_step(arbiter: &mut Arbiter, f: Fields<'_>) -> Answer {
    let mut fired: Vec<Fired> = Vec::new();
    let mut fate = Fate::Pass;
    let mut caps_lock = None;
    let mut pressed_at = None;
    let step: String = f.need("step")?;
    let kind = match step.as_str() {
        "down" => Some(EventKind::KeyDown),
        "up" => Some(EventKind::KeyUp),
        "flags" => Some(EventKind::FlagsChanged),
        _ => None,
    };
    if let Some(kind) = kind {
        let arrived_at = f.need("at")?;
        let typed: String = f.or("typed", String::new())?;
        let verdict = arbiter.handle(&KeyEvent {
            kind,
            key_code: f.need("key")?,
            flags: f.or::<i64>("flags", 0)? as u64,
            is_repeat: f.or("repeat", false)?,
            is_own: f.or("own", false)?,
            typed: auto_space::only_character(&typed),
            happened_at: f.or("happened", arrived_at)?,
            arrived_at,
        });
        fired.extend(verdict.fired());
        fate = verdict.fate;
        caps_lock = verdict.caps_lock;
        pressed_at = verdict.pressed_at;
    } else {
        match step.as_str() {
            // The timer goes off at the time given, or without one just when it should.
            "settle" => {
                if let Some(deadline) = arbiter.deadline() {
                    fired.extend(arbiter.wait_over(f.or("at", deadline)?));
                }
            }
            "capture" => arbiter.set_capturing(f.need("on")?),
            "bindings" => arbiter.set_bindings(f.need("bindings")?, f.or("startsEpoch", true)?),
            "click" => arbiter.pointer_used(true),
            "scroll" => arbiter.pointer_used(false),
            "dropWaitingTap" => arbiter.drop_waiting_tap(f.need("madeSince")?, f.need("before")?),
            "tapReenabled" | "wake" | "unlock" => arbiter.interrupted(),
            "stop" => arbiter.stop(),
            "armSpace" => {
                let generation = arbiter.auto_space.arm(f.need("direction")?);
                if let Some(before) = f.maybe("before")? {
                    arbiter.auto_space.read(before, generation);
                }
            }
            _ => return Err(Fail { kind: "unknownStep", about: Value::String(step) }),
        }
    }
    // A look at the indicator proves nothing about its trigger, so no epoch goes with it.
    // Only a switch is told when its trigger was pressed.
    let of = |f: &Fired| arbiter.bindings()[f.binding].action.kind;
    let epoch = |f: &Fired| f.epoch.filter(|_| of(f) != ActionType::ShowIndicator);
    let pressed = |f: &Fired| matches!(of(f), ActionType::SwitchInputSource | ActionType::ToggleSlots).then_some(f.pressed_at);
    let fired: Value = fired.iter().map(|f| json!({ "binding": f.binding, "epoch": epoch(f), "pressedAt": pressed(f) })).collect();
    let mut answer = json!({ "fired": fired, "press": pressed_at });
    if kind.is_some() {
        answer["fate"] = Value::from(match fate {
            Fate::Pass => "pass",
            Fate::Swallow => "swallow",
            Fate::SpaceFirst => "spaceFirst",
        });
    }
    if let Some(is_on) = caps_lock {
        answer["capsLock"] = Value::Bool(is_on);
    }
    Ok(answer)
}

/// Every function there is.
pub fn names() -> impl Iterator<Item = &'static str> {
    FUNCTIONS.iter().map(|(name, _)| *name)
}

/// Calls a function by name. The answer has either ok with the result, or error with a name for what
/// went wrong and about with what it is about.
pub fn call(name: &str, input: &Value, raw: Option<&[u8]>) -> Value {
    let answer = match FUNCTIONS.iter().find(|(known, _)| *known == name) {
        None => Err(Fail { kind: "unknownFunction", about: Value::String(name.to_owned()) }),
        Some((_, function)) => Fields::of(input).map_err(Fail::from).and_then(|fields| function(&Call { fields, raw })),
    };
    match answer {
        Ok(value) => json!({ "ok": value }),
        Err(fail) => json!({ "error": fail.kind, "about": fail.about }),
    }
}
