//! The settings: what config.json holds, version 3.

use crate::json::{Extra, Fields, Json, Object, ReadError, ReadResult, Unreadable, Writer};
use crate::json_choice;
use crate::rules::{AppRule, LauncherDefault, ProgramRule, WebsiteRule};
use crate::text;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;

/// Names a slot. The ids english, chinese and japanese are the ones older files use.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SlotId(pub String);

impl SlotId {
    pub fn new(id: impl Into<String>) -> Self {
        SlotId(id.into())
    }

    pub fn is_legacy(&self) -> bool {
        matches!(self.0.as_str(), "english" | "chinese" | "japanese")
    }
}

impl fmt::Display for SlotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for SlotId {
    fn from(id: &str) -> Self {
        SlotId(id.to_owned())
    }
}

impl Json for SlotId {
    fn read(value: &Value) -> ReadResult<Self> {
        String::read(value).map(SlotId)
    }
    fn write(&self) -> Value {
        self.0.write()
    }
}

json_choice! {
    pub enum TriggerKind {
        /// A modifier key pressed and released on its own.
        OneShotModifier = "oneShotModifier",
        KeyPress = "keyPress",
    }
}

json_choice! {
    pub enum Gesture {
        Tap = "tap",
        DoubleTap = "doubleTap",
    }
}

json_choice! {
    pub enum Modifier {
        Command = "command",
        Option = "option",
        Control = "control",
        Shift = "shift",
        Fn = "fn",
        CapsLock = "capsLock",
    }
}

impl Modifier {
    /// Its flag is a lock that is on or off, not a key held down, so a chord ignores it unless it
    /// asks for it.
    pub fn is_latching(self) -> bool {
        matches!(self, Modifier::CapsLock | Modifier::Fn)
    }
}

json_choice! {
    pub enum Side {
        Left = "left",
        Right = "right",
    }
}

pub type Sides = BTreeMap<Modifier, Side>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyTrigger {
    pub kind: TriggerKind,
    pub gesture: Gesture,
    /// The macOS virtual key code of the key, on every platform: they share the file, and one whose system numbers its
    /// keys otherwise translates.
    pub key_code: i64,
    pub key_name: String,
    /// Sorted when made here, kept as written when read from a file.
    pub modifiers: Vec<Modifier>,
    pub sides: Sides,
    pub extra: Extra,
    /// Entries of modifierSides this build cannot read.
    pub extra_sides: Extra,
}

impl KeyTrigger {
    pub fn new(kind: TriggerKind, key_code: i64, key_name: impl Into<String>) -> Self {
        KeyTrigger {
            kind,
            gesture: Gesture::Tap,
            key_code,
            key_name: key_name.into(),
            modifiers: Vec::new(),
            sides: Sides::new(),
            extra: Extra::default(),
            extra_sides: Extra::default(),
        }
    }

    pub fn one_shot(key_code: i64, key_name: impl Into<String>) -> Self {
        Self::new(TriggerKind::OneShotModifier, key_code, key_name)
    }

    pub fn key_press(key_code: i64, key_name: impl Into<String>, modifiers: &[Modifier]) -> Self {
        let mut trigger = Self::new(TriggerKind::KeyPress, key_code, key_name);
        trigger.modifiers = modifiers.to_vec();
        trigger.modifiers.sort();
        trigger
    }

    pub fn double_tap(mut self) -> Self {
        self.gesture = Gesture::DoubleTap;
        self
    }

    /// The same chord requiring these sides (none for either side).
    pub fn requiring_sides(mut self, sides: Sides) -> Self {
        self.modifiers.sort();
        self.sides = Self::valid_sides(sides, self.kind, &self.modifiers);
        self
    }

    pub fn valid_sides(sides: Sides, kind: TriggerKind, modifiers: &[Modifier]) -> Sides {
        sides.into_iter().filter(|(m, _)| kind == TriggerKind::KeyPress && modifiers.contains(m) && !m.is_latching()).collect()
    }

    pub fn display_name(&self) -> String {
        if self.kind == TriggerKind::OneShotModifier {
            return match self.gesture {
                Gesture::DoubleTap => format!("double-{}", self.key_name),
                Gesture::Tap => self.key_name.clone(),
            };
        }
        let mut parts = self.modifier_key_names();
        parts.push(self.key_name.clone());
        parts.join("+")
    }

    /// The chord's modifiers as key names: left-option where a side is required, else option.
    pub fn modifier_key_names(&self) -> Vec<String> {
        self.modifiers
            .iter()
            .map(|m| match self.sides.get(m) {
                Some(side) => format!("{}-{}", side.text(), m.text()),
                None => m.text().to_owned(),
            })
            .collect()
    }

    /// The same set of modifiers, whatever order they are written in.
    pub fn same_modifiers(&self, other: &KeyTrigger) -> bool {
        self.modifiers.iter().all(|m| other.modifiers.contains(m)) && other.modifiers.iter().all(|m| self.modifiers.contains(m))
    }
}

impl Json for KeyTrigger {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let kind = f.need("kind")?;
        let modifiers: Vec<Modifier> = f.need("modifiers")?;
        let mut sides = Sides::new();
        let mut extra_sides = Extra::default();
        if let Some(Value::Object(stored)) = f.raw("modifierSides") {
            for (key, side) in stored {
                match (Modifier::from_text(key), Side::read(side)) {
                    (Some(modifier), Ok(side)) => {
                        sides.insert(modifier, side);
                    }
                    _ => {
                        extra_sides.0.insert(key.clone(), side.clone());
                    }
                }
            }
        }
        let mut extra = f.rest(&["kind", "gesture", "keyCode", "keyName", "modifiers", "modifierSides"]);
        // A modifierSides that is no object at all: the binding works without it, and it is kept.
        if let Some(stored) = f.raw("modifierSides").filter(|v| !v.is_object()) {
            extra.0.insert("modifierSides".into(), stored.clone());
        }
        Ok(KeyTrigger {
            kind,
            gesture: f.or("gesture", Gesture::Tap)?,
            key_code: f.need("keyCode")?,
            key_name: f.need("keyName")?,
            sides: Self::valid_sides(sides, kind, &modifiers),
            modifiers,
            extra,
            extra_sides,
        })
    }

    fn write(&self) -> Value {
        let mut sides: Object = self.sides.iter().map(|(m, s)| (m.text().to_owned(), s.write())).collect();
        self.extra_sides.add_to(&mut sides);
        Writer::default()
            .put("kind", &self.kind)
            .put("gesture", &self.gesture)
            .put("keyCode", &self.key_code)
            .put("keyName", &self.key_name)
            .put("modifiers", &self.modifiers)
            .put_if(!sides.is_empty(), "modifierSides", &Value::Object(sides))
            .extra(&self.extra)
            .done()
    }
}

json_choice! {
    pub enum ActionType {
        SwitchInputSource = "switchInputSource",
        SendKey = "sendKey",
        Disable = "disable",
        /// Peek: show the bubble for the current input source without switching.
        ShowIndicator = "showIndicator",
        /// Toggle: switch between the two slots in roles.
        ToggleSlots = "toggleSlots",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub kind: ActionType,
    pub role: Option<SlotId>,
    pub output: Option<KeyTrigger>,
    /// The two slots of a Toggle.
    pub roles: Option<Vec<SlotId>>,
    /// For a Toggle: the slot its trigger was taken from, which gets it back when the Toggle lets go.
    pub taken_from: Option<SlotId>,
    pub extra: Extra,
}

impl Action {
    pub fn new(kind: ActionType) -> Self {
        Action { kind, role: None, output: None, roles: None, taken_from: None, extra: Extra::default() }
    }

    pub fn switch(slot: SlotId) -> Self {
        Action { role: Some(slot), ..Self::new(ActionType::SwitchInputSource) }
    }

    pub fn send_key(output: KeyTrigger) -> Self {
        Action { output: Some(output), ..Self::new(ActionType::SendKey) }
    }

    pub fn toggle(first: SlotId, second: SlotId, taken_from: Option<SlotId>) -> Self {
        Action { roles: Some(vec![first, second]), taken_from, ..Self::new(ActionType::ToggleSlots) }
    }

    /// Whether removing the slot leaves this action pointing at nothing.
    pub fn names(&self, slot: &SlotId) -> bool {
        match self.kind {
            ActionType::SwitchInputSource => self.role.as_ref() == Some(slot),
            ActionType::ToggleSlots => self.roles.as_ref().is_some_and(|r| r.contains(slot)),
            _ => false,
        }
    }
}

impl Json for Action {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Action {
            kind: f.need("type")?,
            role: f.maybe("role")?,
            output: f.maybe("output")?,
            roles: f.maybe("roles")?,
            taken_from: f.maybe("takenFrom")?,
            extra: f.rest(&["type", "role", "output", "roles", "takenFrom"]),
        })
    }

    fn write(&self) -> Value {
        Writer::default()
            .put("type", &self.kind)
            .put_some("role", &self.role)
            .put_some("output", &self.output)
            .put_some("roles", &self.roles)
            .put_some("takenFrom", &self.taken_from)
            .extra(&self.extra)
            .done()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub trigger: KeyTrigger,
    pub action: Action,
    pub enabled: bool,
    pub extra: Extra,
}

impl Binding {
    pub fn new(trigger: KeyTrigger, action: Action) -> Self {
        Binding { trigger, action, enabled: true, extra: Extra::default() }
    }

    pub fn switches_to(&self, slot: &SlotId) -> bool {
        self.action.kind == ActionType::SwitchInputSource && self.action.role.as_ref() == Some(slot)
    }
}

impl Json for Binding {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Binding {
            trigger: f.need("trigger")?,
            action: f.need("action")?,
            enabled: f.need("enabled")?,
            extra: f.rest(&["trigger", "action", "enabled"]),
        })
    }

    fn write(&self) -> Value {
        Writer::default().put("trigger", &self.trigger).put("action", &self.action).put("enabled", &self.enabled).extra(&self.extra).done()
    }
}

/// A system whose input sources the settings name. One file serves them all, and as no id of one means anything to
/// another, each has a field of its own there for the ids a slot prefers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
}

impl Platform {
    fn preferred_ids_field(self) -> &'static str {
        match self {
            Platform::Mac => "preferredIDs",
            Platform::Windows => "windowsPreferredIDs",
        }
    }
}

/// How a slot finds its input source.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourcePreference {
    /// Those of the platform the settings were read for. Another one's are in `extra`, under their own name.
    pub preferred_ids: Vec<String>,
    pub language_prefixes: Vec<String>,
    pub name_contains: Vec<String>,
    pub fallback_language: Option<String>,
    pub extra: Extra,
}

impl SourcePreference {
    /// An older file's own matching rules, which a new choice of source must not throw away.
    pub fn has_legacy_rules(&self, slot: &SlotId) -> bool {
        self.fallback_language.is_none() && (slot.is_legacy() || !self.language_prefixes.is_empty() || !self.name_contains.is_empty())
    }
}

impl SourcePreference {
    /// The ids of another platform are not looked into: what they may be is for that one to say, and here they are kept
    /// like any field this build does not know.
    fn read_for(platform: Platform, value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let ids = platform.preferred_ids_field();
        Ok(SourcePreference {
            preferred_ids: f.or(ids, Vec::new())?,
            language_prefixes: f.or("languagePrefixes", Vec::new())?,
            name_contains: f.or("nameContains", Vec::new())?,
            fallback_language: f.maybe("fallbackLanguage")?,
            extra: f.rest(&[ids, "languagePrefixes", "nameContains", "fallbackLanguage"]),
        })
    }

    fn write_for(&self, platform: Platform) -> Value {
        Writer::default()
            .put(platform.preferred_ids_field(), &self.preferred_ids)
            .put("languagePrefixes", &self.language_prefixes)
            .put("nameContains", &self.name_contains)
            .put_some("fallbackLanguage", &self.fallback_language)
            .extra(&self.extra)
            .done()
    }
}

fn read_sources(platform: Platform, stored: &Value) -> ReadResult<BTreeMap<String, SourcePreference>> {
    let read = |(slot, stored): (&String, &Value)| {
        let preference = SourcePreference::read_for(platform, stored).map_err(|e| e.within(slot))?;
        Ok((slot.clone(), preference))
    };
    Fields::of(stored)?.0.iter().map(read).collect()
}

impl Json for SourcePreference {
    fn read(value: &Value) -> ReadResult<Self> {
        Self::read_for(Platform::Mac, value)
    }

    fn write(&self) -> Value {
        self.write_for(Platform::Mac)
    }
}

/// An input source as the platform lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputSource {
    pub id: String,
    pub name: String,
    pub languages: Vec<String>,
    pub is_selectable: bool,
}

impl InputSource {
    pub fn primary_language(&self) -> Option<String> {
        let first = text::lower(text::trim(self.languages.first()?)).replace('_', "-");
        let primary = first.split('-').next().unwrap_or("");
        (!primary.is_empty()).then(|| primary.to_owned())
    }
}

impl Json for InputSource {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(InputSource {
            id: f.need("id")?,
            name: f.need("localizedName")?,
            languages: f.need("languages")?,
            is_selectable: f.need("isSelectCapable")?,
        })
    }

    fn write(&self) -> Value {
        Writer::default()
            .put("id", &self.id)
            .put("localizedName", &self.name)
            .put("languages", &self.languages)
            .put("isSelectCapable", &self.is_selectable)
            .done()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub id: SlotId,
    pub name: String,
    pub tint: String,
    /// One or two characters shown instead of the automatic symbol.
    pub symbol: Option<String>,
    pub extra: Extra,
}

pub const LEGACY_SLOTS: [(&str, &str, &str); 3] =
    [("english", "English", "#4D8CFF"), ("chinese", "Chinese", "#33A854"), ("japanese", "Japanese", "#E3574A")];

pub const PALETTE: [&str; 8] = ["#4D8CFF", "#33A854", "#E3574A", "#9664D8", "#E49B35", "#32A6A8", "#D65B99", "#788697"];

/// The colour a new slot gets: its old default when free, else the first free one, then around again.
pub fn next_colour(id: &SlotId, used: &[String]) -> String {
    let taken: Vec<String> = used.iter().map(|c| text::upper(c)).collect();
    let is_free = |colour: &str| !taken.iter().any(|t| t == colour);
    if let Some((_, _, tint)) = LEGACY_SLOTS.iter().find(|(legacy, _, _)| *legacy == id.0)
        && is_free(tint)
    {
        return (*tint).to_owned();
    }
    PALETTE.iter().find(|c| is_free(c)).unwrap_or(&PALETTE[used.len() % PALETTE.len()]).to_string()
}

/// The trimmed symbol when it is one or two visible characters, else none.
pub fn valid_symbol(raw: &str) -> Option<String> {
    let trimmed = text::trim(raw);
    let has_control = trimmed.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') || is_format(c));
    ((1..=2).contains(&text::visible_characters(trimmed)) && !has_control).then(|| trimmed.to_owned())
}

/// Format characters, which Foundation counts as control characters.
fn is_format(c: char) -> bool {
    matches!(c as u32, 0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E
        | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE0001 | 0xE0020..=0xE007F)
}

impl Slot {
    pub fn new(id: impl Into<SlotId>, name: impl Into<String>, tint: impl Into<String>) -> Self {
        Slot { id: id.into(), name: name.into(), tint: tint.into(), symbol: None, extra: Extra::default() }
    }

    pub fn legacy_defaults() -> Vec<Slot> {
        LEGACY_SLOTS.iter().map(|(id, name, tint)| Slot::new(*id, *name, *tint)).collect()
    }
}

impl Json for Slot {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let id: SlotId = f.need("id")?;
        let legacy_name = LEGACY_SLOTS.iter().find(|(legacy, _, _)| *legacy == id.0).map(|(_, name, _)| (*name).to_owned());
        Ok(Slot {
            name: f.maybe("name")?.or(legacy_name).unwrap_or_else(|| id.0.clone()),
            tint: f.maybe("tintHex")?.unwrap_or_else(|| next_colour(&id, &[])),
            // A stored value that is not a valid symbol is dropped so the file still loads.
            symbol: f.maybe::<String>("symbol").ok().flatten().and_then(|s| valid_symbol(&s)),
            extra: f.rest(&["id", "name", "tintHex", "symbol"]),
            id,
        })
    }

    fn write(&self) -> Value {
        Writer::default()
            .put("id", &self.id)
            .put("name", &self.name)
            .put("tintHex", &self.tint)
            .put_some("symbol", &self.symbol)
            .extra(&self.extra)
            .done()
    }
}

json_choice! {
    pub enum IndicatorSize {
        Small = "small",
        Medium = "medium",
        Large = "large",
    }
}

json_choice! {
    pub enum ColourStyle {
        Role = "role",
        Accent = "accent",
        Monochrome = "monochrome",
        /// Still read, and retired by the migration.
        Custom = "custom",
    }
}

json_choice! {
    pub enum ContentStyle {
        IconAndText = "iconAndText",
        IconOnly = "iconOnly",
        TextOnly = "textOnly",
    }
}

/// When the indicator appears beyond CmdIME's own switches, and how long it stays.
#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorBehaviour {
    pub shows_external_changes: bool,
    pub shows_on_app_switch: bool,
    pub hidden_apps: Vec<String>,
    pub hold_seconds: Option<f64>,
    pub extra: Extra,
}

impl Default for IndicatorBehaviour {
    fn default() -> Self {
        IndicatorBehaviour {
            shows_external_changes: true,
            shows_on_app_switch: false,
            hidden_apps: Vec::new(),
            hold_seconds: None,
            extra: Extra::default(),
        }
    }
}

impl Json for IndicatorBehaviour {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(IndicatorBehaviour {
            shows_external_changes: f.or("showsExternalChanges", true)?,
            shows_on_app_switch: f.or("showsOnAppSwitch", false)?,
            hidden_apps: f.or("hiddenAppIDs", Vec::new())?,
            hold_seconds: f.maybe::<f64>("holdSeconds")?.map(|s| s.clamp(0.3, 10.0)),
            extra: f.rest(&["showsExternalChanges", "showsOnAppSwitch", "hiddenAppIDs", "holdSeconds"]),
        })
    }

    fn write(&self) -> Value {
        Writer::default()
            .put("showsExternalChanges", &self.shows_external_changes)
            .put("showsOnAppSwitch", &self.shows_on_app_switch)
            .put("hiddenAppIDs", &self.hidden_apps)
            .put_some("holdSeconds", &self.hold_seconds)
            .extra(&self.extra)
            .done()
    }
}

pub const CURRENT_VERSION: i64 = 3;
pub const DEFAULT_CUSTOM_COLOUR: &str = "#2F7CF6";
/// The theme a file from before version 3 was showing when it named none.
pub const LEGACY_THEME: &str = "builtin.glass";

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub version: i64,
    /// False only while the first-run guide is pending.
    pub has_completed_setup: bool,
    pub last_seen_whats_new: Option<String>,
    pub slots: Vec<Slot>,
    pub shows_indicator: bool,
    /// The whole size of the indicator, 1.0 being its designed size.
    pub indicator_size: f64,
    pub indicator_colour_style: ColourStyle,
    pub indicator_content_style: ContentStyle,
    pub indicator_custom_colour: String,
    pub indicator_custom_slot_colours: BTreeMap<String, String>,
    pub indicator_theme: Option<String>,
    pub indicator_behaviour: IndicatorBehaviour,
    pub remembers_per_app: bool,
    pub app_rules: Vec<AppRule>,
    pub website_rules: Vec<WebsiteRule>,
    pub program_rules: Vec<ProgramRule>,
    pub program_rules_paused: bool,
    pub reads_herdr_over_ssh: bool,
    pub default_slot: Option<SlotId>,
    pub launcher_default: LauncherDefault,
    pub restores_after_password: bool,
    pub shows_caps_lock: bool,
    pub auto_space: bool,
    pub bindings: Vec<Binding>,
    pub input_sources: BTreeMap<String, SourcePreference>,
    pub kept: Kept,
}

/// What the file holds beyond this build's understanding.
#[derive(Debug, Clone, Default)]
pub struct Kept {
    pub fields: Extra,
    pub bindings: Unreadable,
    pub app_rules: Unreadable,
    pub website_rules: Unreadable,
    pub program_rules: Unreadable,
    pub launcher: KeptLauncher,
}

/// What the file says of the launcher's setting beyond this build's understanding.
#[derive(Debug, Clone, Default)]
pub enum KeptLauncher {
    #[default]
    Nothing,
    /// It reads, and has fields of its own.
    Fields(Extra),
    /// It does not read, and this is all of it.
    Unread(Value),
}

/// None of it makes other settings, but for how many bindings do not read: the app tells the user of those.
impl PartialEq for Kept {
    fn eq(&self, other: &Self) -> bool {
        self.bindings.0.len() == other.bindings.0.len()
    }
}

const KNOWN_FIELDS: [&str; 27] = [
    "version",
    "hasCompletedSetup",
    "lastSeenWhatsNewVersion",
    "slots",
    "showSwitchIndicator",
    "switchIndicatorSizeFactor",
    "switchIndicatorSize",
    "switchIndicatorScale",
    "switchIndicatorColorStyle",
    "switchIndicatorContentStyle",
    "switchIndicatorCustomColorHex",
    "switchIndicatorCustomRoleColorHexes",
    "switchIndicatorThemeID",
    "switchIndicatorBehavior",
    "rememberInputSourcePerApp",
    "appRules",
    "websiteRules",
    "programRules",
    "programRulesPaused",
    "herdrMachinesOverSSH",
    "appDefaultSlot",
    "launcherDefault",
    "restoreAfterPasswordField",
    "showCapsLockIndicator",
    "autoSpaceBetweenChineseAndEnglish",
    "bindings",
    "inputSources",
];

pub fn clamped_indicator_size(value: f64) -> f64 {
    if value.is_finite() { value.clamp(0.33, 1.60) } else { 1.0 }
}

impl Config {
    /// An empty configuration: no slots, no triggers.
    pub fn empty() -> Self {
        Config {
            version: CURRENT_VERSION,
            has_completed_setup: false,
            last_seen_whats_new: None,
            slots: Vec::new(),
            shows_indicator: true,
            indicator_size: 1.0,
            indicator_colour_style: ColourStyle::Role,
            indicator_content_style: ContentStyle::IconAndText,
            indicator_custom_colour: DEFAULT_CUSTOM_COLOUR.into(),
            indicator_custom_slot_colours: BTreeMap::new(),
            indicator_theme: None,
            indicator_behaviour: IndicatorBehaviour::default(),
            remembers_per_app: false,
            app_rules: Vec::new(),
            website_rules: Vec::new(),
            program_rules: Vec::new(),
            program_rules_paused: false,
            reads_herdr_over_ssh: false,
            default_slot: None,
            launcher_default: LauncherDefault::English,
            restores_after_password: true,
            shows_caps_lock: false,
            auto_space: false,
            bindings: Vec::new(),
            input_sources: BTreeMap::new(),
            kept: Kept::default(),
        }
    }

    pub fn preference(&self, slot: &SlotId) -> SourcePreference {
        self.input_sources.get(&slot.0).cloned().unwrap_or_default()
    }

    pub fn slot(&self, id: &SlotId) -> Option<&Slot> {
        self.slots.iter().find(|s| s.id == *id)
    }

    /// In-memory migration to the current version; it reaches the disk with the next save.
    pub fn migrated(&self) -> Config {
        let mut result = self.clone();
        // A file that names no theme gets the one it was showing, not today's default.
        if self.version < CURRENT_VERSION && self.indicator_theme.is_none() {
            result.indicator_theme = Some(LEGACY_THEME.into());
        }
        result.version = self.version.max(CURRENT_VERSION);
        if result.indicator_colour_style == ColourStyle::Custom {
            for slot in &mut result.slots {
                let stored = self.indicator_custom_slot_colours.get(&slot.id.0);
                if let Some(colour) = stored.and_then(|c| normalized_colour(c)) {
                    slot.tint = colour;
                }
            }
            result.indicator_colour_style = ColourStyle::Role;
            result.indicator_custom_slot_colours.clear();
        }
        result
    }

    /// Reads the settings of a file without migrating them, and says how many bindings did not read.
    /// Every slot a binding switches to is in the list afterwards.
    pub fn read_counting(value: &Value) -> ReadResult<(Config, usize)> {
        Self::read_counting_for(Platform::Mac, value)
    }

    pub(crate) fn read_counting_for(platform: Platform, value: &Value) -> ReadResult<(Config, usize)> {
        let mut config = Self::read_as_given(platform, value)?;
        config.slots = normalized_slots(config.slots, &config.bindings);
        let unread = config.kept.bindings.0.len();
        Ok((config, unread))
    }

    /// A binding or rule this build does not know is set aside in kept; anything else of the wrong
    /// shape fails the whole of it.
    fn read_as_given(platform: Platform, value: &Value) -> ReadResult<Config> {
        let f = Fields::of(value)?;
        let version = f.or("version", 1)?;
        let stored_size: Option<f64> = f.maybe("switchIndicatorSizeFactor")?;
        let indicator_size = match stored_size {
            Some(size) if version >= 3 => clamped_indicator_size(size),
            // Two controls that multiplied, from before they were one.
            _ => {
                let factor = match f.or("switchIndicatorSize", IndicatorSize::Medium)? {
                    IndicatorSize::Small => 0.82,
                    IndicatorSize::Medium => 1.0,
                    IndicatorSize::Large => 1.22,
                };
                clamped_indicator_size(factor * f.or("switchIndicatorScale", 1.0)?.clamp(0.4, 1.3))
            }
        };
        let (app_rules, unread_app_rules) = Unreadable::split(f.raw("appRules")).map_err(|e| e.within("appRules"))?;
        let (website_rules, unread_website_rules) =
            Unreadable::split::<WebsiteRule>(f.raw("websiteRules")).map_err(|e| e.within("websiteRules"))?;
        let (program_rules, unread_program_rules) =
            Unreadable::split::<ProgramRule>(f.raw("programRules")).map_err(|e| e.within("programRules"))?;
        let Some(stored_bindings) = f.raw("bindings") else { return Err(ReadError::missing("bindings")) };
        let (bindings, unread_bindings) = Unreadable::split::<Binding>(Some(stored_bindings)).map_err(|e| e.within("bindings"))?;
        let slots = f.maybe("slots")?.unwrap_or_else(Slot::legacy_defaults);
        let (launcher_default, launcher) = match f.raw("launcherDefault") {
            None => (LauncherDefault::English, KeptLauncher::Nothing),
            Some(stored) => match LauncherDefault::read(stored) {
                Ok(setting) => {
                    let extra = Fields::of(stored).map(|f| f.rest(&["kind", "slot"])).unwrap_or_default();
                    (setting, if extra.is_empty() { KeptLauncher::Nothing } else { KeptLauncher::Fields(extra) })
                }
                Err(_) => (LauncherDefault::English, KeptLauncher::Unread(stored.clone())),
            },
        };
        Ok(Config {
            version,
            has_completed_setup: f.or("hasCompletedSetup", true)?,
            last_seen_whats_new: f.maybe("lastSeenWhatsNewVersion")?,
            slots,
            shows_indicator: f.or("showSwitchIndicator", true)?,
            indicator_size,
            indicator_colour_style: f.or("switchIndicatorColorStyle", ColourStyle::Role)?,
            indicator_content_style: f.or("switchIndicatorContentStyle", ContentStyle::IconAndText)?,
            indicator_custom_colour: f.or("switchIndicatorCustomColorHex", DEFAULT_CUSTOM_COLOUR.to_owned())?,
            indicator_custom_slot_colours: f.or("switchIndicatorCustomRoleColorHexes", BTreeMap::new())?,
            indicator_theme: f.maybe("switchIndicatorThemeID")?,
            indicator_behaviour: f.or("switchIndicatorBehavior", IndicatorBehaviour::default())?,
            remembers_per_app: f.or("rememberInputSourcePerApp", false)?,
            app_rules,
            website_rules: crate::rules::one_per_domain(website_rules),
            program_rules: crate::rules::one_per_name(program_rules),
            program_rules_paused: f.or("programRulesPaused", false)?,
            reads_herdr_over_ssh: f.or("herdrMachinesOverSSH", false)?,
            default_slot: f.maybe("appDefaultSlot")?,
            launcher_default,
            restores_after_password: f.or("restoreAfterPasswordField", true)?,
            shows_caps_lock: f.or("showCapsLockIndicator", false)?,
            auto_space: f.or("autoSpaceBetweenChineseAndEnglish", false)?,
            bindings,
            input_sources: match f.raw("inputSources") {
                Some(stored) => read_sources(platform, stored).map_err(|e| e.within("inputSources"))?,
                None => return Err(ReadError::missing("inputSources")),
            },
            kept: Kept {
                fields: f.rest(&KNOWN_FIELDS),
                bindings: unread_bindings,
                app_rules: unread_app_rules,
                website_rules: unread_website_rules,
                program_rules: unread_program_rules,
                launcher,
            },
        })
    }

    /// Without the entries and values this build cannot read, for a platform whose own types have no
    /// place for them. They are still in the file, and saving with the file at hand keeps them.
    pub fn known_only(self) -> Config {
        let nothing = Config { bindings: Vec::new(), ..Config::default() };
        self.with_unknown_of(nothing)
    }
}

/// Uppercase #RRGGBB, or none when the text is not a six-digit colour.
pub fn normalized_colour(input: &str) -> Option<String> {
    let trimmed = text::trim(input);
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", hex.to_ascii_uppercase()))
}

/// One slot per id, plus one for every slot a binding switches to that the list does not have.
pub fn normalized_slots(slots: Vec<Slot>, bindings: &[Binding]) -> Vec<Slot> {
    let mut result: Vec<Slot> = Vec::new();
    for slot in if slots.is_empty() { Slot::legacy_defaults() } else { slots } {
        if !result.iter().any(|s| s.id == slot.id) {
            result.push(slot);
        }
    }
    for binding in bindings.iter().filter(|b| b.action.kind == ActionType::SwitchInputSource) {
        let Some(id) = &binding.action.role else { continue };
        if result.iter().any(|s| s.id == *id) {
            continue;
        }
        let name = LEGACY_SLOTS.iter().find(|(legacy, _, _)| *legacy == id.0).map_or(id.0.as_str(), |(_, name, _)| name);
        let used: Vec<String> = result.iter().map(|s| s.tint.clone()).collect();
        result.push(Slot::new(id.clone(), name, next_colour(id, &used)));
    }
    result
}

impl Json for Config {
    /// Settings from the program itself, which come as they are.
    fn read(value: &Value) -> ReadResult<Self> {
        Self::read_as_given(Platform::Mac, value)
    }

    fn write(&self) -> Value {
        self.write_for(Platform::Mac)
    }
}

impl Config {
    pub(crate) fn write_for(&self, platform: Platform) -> Value {
        let launcher = match (&self.launcher_default, &self.kept.launcher) {
            // Unreadable and never set to anything else here: as it was written.
            (LauncherDefault::English, KeptLauncher::Unread(kept)) => Some(kept.clone()),
            (setting, KeptLauncher::Fields(kept)) => {
                let mut object = setting.write().as_object().cloned().unwrap_or_default();
                kept.add_to(&mut object);
                Some(Value::Object(object))
            }
            // Written only when changed, so a file that never had it stays as it was.
            (LauncherDefault::English, _) => None,
            (setting, _) => Some(setting.write()),
        };
        let source = |(slot, preference): (&String, &SourcePreference)| (slot.clone(), preference.write_for(platform));
        let mut file = Writer::default()
            .put("version", &self.version)
            .put("hasCompletedSetup", &self.has_completed_setup)
            .put_some("lastSeenWhatsNewVersion", &self.last_seen_whats_new)
            .put("slots", &self.slots)
            .put("showSwitchIndicator", &self.shows_indicator)
            .put("switchIndicatorSizeFactor", &self.indicator_size)
            // The pair an older build multiplies together, so that it draws this same size.
            .put("switchIndicatorSize", &IndicatorSize::Medium)
            .put("switchIndicatorScale", &self.indicator_size)
            .put("switchIndicatorColorStyle", &self.indicator_colour_style)
            .put("switchIndicatorContentStyle", &self.indicator_content_style)
            .put("switchIndicatorCustomColorHex", &self.indicator_custom_colour)
            .put("switchIndicatorCustomRoleColorHexes", &self.indicator_custom_slot_colours)
            .put_some("switchIndicatorThemeID", &self.indicator_theme)
            .put("switchIndicatorBehavior", &self.indicator_behaviour)
            .put("rememberInputSourcePerApp", &self.remembers_per_app)
            .put("appRules", &self.kept.app_rules.merge(&self.app_rules))
            .put("websiteRules", &self.kept.website_rules.merge(&self.website_rules))
            .put_if(
                !self.program_rules.is_empty() || !self.kept.program_rules.0.is_empty(),
                "programRules",
                &self.kept.program_rules.merge(&self.program_rules),
            )
            .put_if(self.program_rules_paused, "programRulesPaused", &true)
            .put_if(self.reads_herdr_over_ssh, "herdrMachinesOverSSH", &true)
            .put_some("appDefaultSlot", &self.default_slot)
            .put_some("launcherDefault", &launcher)
            .put("restoreAfterPasswordField", &self.restores_after_password)
            .put("showCapsLockIndicator", &self.shows_caps_lock)
            .put_if(self.auto_space, "autoSpaceBetweenChineseAndEnglish", &true)
            .put("bindings", &self.kept.bindings.merge(&self.bindings));
        file.0.insert("inputSources".to_owned(), self.input_sources.iter().map(source).collect());
        file.extra(&self.kept.fields).done()
    }
}

impl Default for Config {
    /// What a first run starts with on macOS: left Command, right Command and Option+J.
    fn default() -> Self {
        let preference = |ids: [&str; 2], prefix: &str, names: &[&str]| SourcePreference {
            preferred_ids: ids.map(str::to_owned).to_vec(),
            language_prefixes: vec![prefix.to_owned()],
            name_contains: names.iter().map(|n| (*n).to_owned()).collect(),
            ..Default::default()
        };
        Config {
            slots: Slot::legacy_defaults(),
            bindings: vec![
                Binding::new(KeyTrigger::one_shot(55, "left-command"), Action::switch("english".into())),
                Binding::new(KeyTrigger::one_shot(54, "right-command"), Action::switch("chinese".into())),
                Binding::new(KeyTrigger::key_press(38, "j", &[Modifier::Option]), Action::switch("japanese".into())),
            ],
            input_sources: BTreeMap::from([
                ("english".to_owned(), preference(["com.apple.keylayout.ABC", "com.apple.keylayout.US"], "en", &["ABC", "U.S.", "US"])),
                (
                    "chinese".to_owned(),
                    preference(
                        ["com.apple.inputmethod.SCIM.ITABC", "com.apple.inputmethod.SCIM"],
                        "zh",
                        &["Pinyin", "Chinese", "Simplified", "中文", "拼音"],
                    ),
                ),
                (
                    "japanese".to_owned(),
                    preference(
                        ["com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", "com.apple.inputmethod.Kotoeri.RomajiTyping"],
                        "ja",
                        &["Hiragana", "Japanese", "Kotoeri", "かな", "日本語"],
                    ),
                ),
            ]),
            ..Config::empty()
        }
    }
}
