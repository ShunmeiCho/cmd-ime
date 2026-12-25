//! App Memory and the rules, as one state machine: the source last used in each app, what to select
//! when an app, a page or a terminal pane comes to the front, and the source to put back after a
//! password field. It observes nothing itself; the platform tells it what happened and what was true
//! at that moment, and carries out what it answers.

use crate::catalog;
use crate::clock::{self, Time};
use crate::json::{Fields, Json, ReadResult, Writer};
use crate::json_choice;
use crate::model::SlotId;
use crate::rules::{ActivationSettings, ActivationTarget, RuleTarget};
use crate::text;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// What was true when something happened.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Moment {
    /// A switch CmdIME asked for is not confirmed or given up yet. Changes seen meanwhile are its
    /// intermediate steps, not the user's choice.
    pub is_own_switch_pending: bool,
    /// That switch is a restore the tracker asked for, not a trigger the user pressed.
    pub is_restore_pending: bool,
    /// The app in front holds secure input, so the system may have forced an ASCII source.
    pub is_secure_input: bool,
    /// When the trigger behind the pending switch was pressed, on the platform's monotonic clock; none
    /// for a restore.
    pub trigger_pressed_at: Option<f64>,
}

impl Moment {
    /// A switch the user asked for with a trigger is in flight. No automatic switch may supersede it.
    pub fn is_trigger_pending(self) -> bool {
        self.is_own_switch_pending && !self.is_restore_pending
    }

    fn pressed_at(self) -> Option<f64> {
        self.trigger_pressed_at.and_then(clock::known)
    }
}

impl Json for Moment {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Moment {
            is_own_switch_pending: f.or("isOwnSwitchPending", false)?,
            is_restore_pending: f.or("isRestorePending", false)?,
            is_secure_input: f.or("isSecureInputInFrontmostApp", false)?,
            trigger_pressed_at: f.maybe::<Time>("triggerPressedAt")?.map(|time| time.0),
        })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put("isOwnSwitchPending", &self.is_own_switch_pending)
            .put("isRestorePending", &self.is_restore_pending)
            .put("isSecureInputInFrontmostApp", &self.is_secure_input)
            .put_some("triggerPressedAt", &self.trigger_pressed_at)
            .done()
    }
}

/// What to do about the input source.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Restore {
    #[default]
    None,
    /// A concrete source: remembered, or replaced by a password field.
    Select(String),
    /// The slot a rule or the default names.
    SelectSlot(SlotId),
    /// A restore for something already left is still on its way: put back what was there before it,
    /// silently.
    PutBack(String),
}

impl Json for Restore {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let kind: String = f.need("kind")?;
        match kind.as_str() {
            "none" => Ok(Restore::None),
            "select" => Ok(Restore::Select(f.need("sourceID")?)),
            "selectSlot" => Ok(Restore::SelectSlot(f.need("slot")?)),
            "putBack" => Ok(Restore::PutBack(f.need("sourceID")?)),
            _ => Err(crate::json::ReadError::new(format!("unknown value \"{kind}\"")).within("kind")),
        }
    }
    fn write(&self) -> Value {
        let kind = |k: &str| Writer::default().put("kind", &k.to_owned());
        match self {
            Restore::None => kind("none").done(),
            Restore::Select(source) => kind("select").put("sourceID", source).done(),
            Restore::SelectSlot(slot) => kind("selectSlot").put("slot", slot).done(),
            Restore::PutBack(source) => kind("putBack").put("sourceID", source).done(),
        }
    }
}

/// What is in front inside an app, as far as the rules care: a browser's page or the program in a
/// terminal's focused pane. The address itself never comes this far, only the domain of the rule
/// that matched it.
#[derive(Debug, Clone)]
pub enum PageContext {
    /// It could not be read, or the focus is outside a page.
    Unknown,
    NoRule,
    /// The domain or the program name of the matching rule.
    Rule(String),
}

/// Two reads of one page or program are the same whichever way its name is written.
impl PartialEq for PageContext {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (PageContext::Rule(a), PageContext::Rule(b)) => text::same(a, b),
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

impl Eq for PageContext {}

impl Json for PageContext {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let kind: String = f.need("kind")?;
        match kind.as_str() {
            "unknown" => Ok(PageContext::Unknown),
            "noRule" => Ok(PageContext::NoRule),
            "rule" => Ok(PageContext::Rule(f.need("key")?)),
            _ => Err(crate::json::ReadError::new(format!("unknown value \"{kind}\"")).within("kind")),
        }
    }
    fn write(&self) -> Value {
        let kind = |k: &str| Writer::default().put("kind", &k.to_owned());
        match self {
            PageContext::Unknown => kind("unknown").done(),
            PageContext::NoRule => kind("noRule").done(),
            PageContext::Rule(key) => kind("rule").put("key", key).done(),
        }
    }
}

json_choice! {
    pub enum SurfaceKind {
        Browser = "browser",
        Terminal = "terminal",
    }
}

/// An app the platform can read into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Surface {
    pub kind: SurfaceKind,
    pub pid: i64,
}

impl Json for Surface {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Surface { kind: f.need("kind")?, pid: f.need("pid")? })
    }
    fn write(&self) -> Value {
        Writer::default().put("kind", &self.kind).put("pid", &self.pid).done()
    }
}

/// One read of a page or a program, stamped so that a late one can be told from a current one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub pid: i64,
    /// Tracker::generation when the reader was pointed at this app.
    pub generation: i64,
    /// Counts up per reader; an older read never overrides a newer one.
    pub sequence: i64,
    pub context: PageContext,
    /// For a terminal, the pane that was read, when it has a name.
    pub pane: Option<String>,
    /// The context is unknown because the focus was seen to be outside a page, in the address bar or
    /// among the tabs, and not because the page could not be read.
    pub is_focus_outside_page: bool,
}

impl Json for Reading {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Reading {
            pid: f.need("pid")?,
            generation: f.need("generation")?,
            sequence: f.need("sequence")?,
            context: f.need("context")?,
            pane: f.maybe("paneID")?,
            is_focus_outside_page: f.or("isFocusOutsidePage", false)?,
        })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put("pid", &self.pid)
            .put("generation", &self.generation)
            .put("sequence", &self.sequence)
            .put("context", &self.context)
            .put_some("paneID", &self.pane)
            .put("isFocusOutsidePage", &self.is_focus_outside_page)
            .done()
    }
}

/// A source in one app.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Placed {
    app: String,
    source: String,
}

impl Json for Placed {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Placed { app: f.need("app")?, source: f.need("source")? })
    }
    fn write(&self) -> Value {
        Writer::default().put("app", &self.app).put("source", &self.source).done()
    }
}

/// A target that waits for the first read of what is in front.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hold {
    /// What the user arrived with; none for a pane that came into focus.
    arrival: Option<String>,
    /// The app came to the front: without a rule for the page or program, its own target applies.
    falls_back_to_app: bool,
    /// What the app gets back when nothing else says what it should have: its source from before
    /// the launcher panel, or the password field, that it comes from.
    gives_back: Option<String>,
}

impl Json for Hold {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Hold { arrival: f.maybe("arrival")?, falls_back_to_app: f.need("fallsBackToApp")?, gives_back: f.maybe("givesBack")? })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put_some("arrival", &self.arrival)
            .put("fallsBackToApp", &self.falls_back_to_app)
            .put_some("givesBack", &self.gives_back)
            .done()
    }
}

/// The app a launcher panel opened over, and the source it had then.
#[derive(Debug, Clone, PartialEq)]
struct UnderPanel {
    app: String,
    surface: Option<Surface>,
    /// None when that is not known.
    source: Option<String>,
    /// The last time the panel was seen not to be there yet; none when that is not known.
    opened_after: Option<f64>,
}

impl Json for UnderPanel {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(UnderPanel {
            app: f.need("app")?,
            surface: f.maybe("surface")?,
            source: f.maybe("source")?,
            opened_after: f.maybe("openedAfter")?,
        })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put("app", &self.app)
            .put_some("surface", &self.surface)
            .put_some("source", &self.source)
            .put_some("openedAfter", &self.opened_after)
            .done()
    }
}

/// The last trigger confirmed since the app in front came there. A panel is noticed a moment late, so
/// a trigger pressed in one can be confirmed for the app underneath.
#[derive(Debug, Clone, PartialEq)]
struct TriggerPress {
    at: f64,
    /// The settled source it replaces.
    source_before: Option<String>,
}

impl Json for TriggerPress {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(TriggerPress { at: f.need("at")?, source_before: f.maybe("sourceBefore")? })
    }
    fn write(&self) -> Value {
        Writer::default().put("at", &self.at).put_some("sourceBefore", &self.source_before).done()
    }
}

/// Which app the platform sees in front at the moment it reports something. A notice is a prompt to
/// look, not a record: notices queue up behind other work.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    pub app: Option<String>,
    pub pid: Option<i64>,
}

impl Seen {
    fn is_still(&self, app: &str, pid: i64) -> bool {
        self.app.as_ref().is_none_or(|a| text::same(a, app)) && self.pid.is_none_or(|p| p == pid)
    }
}

/// An app coming to the front.
#[derive(Debug, Clone, PartialEq)]
pub struct Activation {
    /// The app the notice names.
    pub app: String,
    /// Whether the app in front is one the user types in; a menu bar agent or a system alert is not.
    pub is_regular: bool,
    pub actual: Option<String>,
    pub surface: Option<Surface>,
    /// For a launcher panel that opened or closed: the last time it was seen not to have yet. A trigger
    /// pressed since then was pressed in this app and not in the one being left, even when it was
    /// confirmed before this. That holds because the platform looks at the panel as each trigger is
    /// pressed: whatever changed later has that look before it.
    pub panel_changed_after: Option<f64>,
}

/// Names the slot a source belongs to.
pub type SlotOf<'a> = &'a dyn Fn(&str) -> Option<SlotId>;

#[derive(Debug, Clone, PartialEq)]
pub struct Tracker {
    /// CmdIME's own id: its settings window is never an app to remember or restore.
    own_app: Option<String>,
    front: Option<String>,
    settings: ActivationSettings,
    remembered: BTreeMap<String, String>,
    /// The source the system forced on the app in front while secure input was on. It stays current
    /// after the password field and must not become that app's memory.
    forced: Option<Placed>,
    /// What was current in the app in front just before that.
    before_forced: Option<Placed>,
    before_forced_at: f64,
    /// The forced source is only what was current when the app came to the front under secure input,
    /// not what the system put in its place.
    is_forced_by_arrival: bool,
    last_source: Option<String>,
    /// The last source that was neither a step of a switch on its way nor forced by a password field.
    settled_source: Option<String>,
    under_panel: Option<UnderPanel>,
    last_trigger: Option<TriggerPress>,
    /// What was current before the restore now pending.
    before_restore: Option<String>,
    /// Counts every change of the app in front, of its rules and of the user's choice, so that a
    /// late read is told apart.
    generation: i64,
    surface: Option<Surface>,
    /// The page or program in front, once read; Unknown never replaces a known one.
    page: Option<PageContext>,
    hold: Option<Hold>,
    /// The app came to the front with a password field in focus, where nothing is selected: this is
    /// settled when secure input ends.
    deferred: Option<Hold>,
    last_sequence: Option<i64>,
    /// The generation that began with the user's own choice: its first read only records the page.
    record_only: Option<i64>,
    /// The last read found the focus outside a page.
    is_outside_page: bool,
    /// The user chose there: the choice is for what they type there, and a page entered next still
    /// gets its rule.
    chose_outside_page: bool,
    /// The rules changed, or another pane is in focus: the next read decides afresh.
    is_page_stale: bool,
    /// The switch on its way was asked for by a page or program rule.
    is_rule_switch_in_flight: bool,
    /// The page was read under a password field, where nothing is decided.
    is_decision_deferred: bool,
    pane: Option<String>,
    /// When the user last chose, on the platform's monotonic clock.
    chosen_at: f64,
    /// What was current before a rule's switch that was on its way when focus left its pane.
    before_retired: Option<String>,
    /// The pane a read moved focus to while a trigger's first read was still to come.
    unjudged_pane: Option<String>,
}

impl Tracker {
    /// The app already in front when following starts is read, but nothing waits or is selected for it.
    pub fn new(
        own_app: Option<String>,
        front: Option<String>,
        surface: Option<Surface>,
        generation: i64,
        settings: ActivationSettings,
    ) -> Self {
        Tracker {
            surface: surface.filter(|_| front.is_some()),
            own_app,
            front,
            settings,
            remembered: BTreeMap::new(),
            forced: None,
            before_forced: None,
            before_forced_at: 0.0,
            is_forced_by_arrival: false,
            last_source: None,
            settled_source: None,
            under_panel: None,
            last_trigger: None,
            before_restore: None,
            generation,
            page: None,
            hold: None,
            deferred: None,
            last_sequence: None,
            record_only: None,
            is_outside_page: false,
            chose_outside_page: false,
            is_page_stale: false,
            is_rule_switch_in_flight: false,
            is_decision_deferred: false,
            pane: None,
            chosen_at: 0.0,
            before_retired: None,
            unjudged_pane: None,
        }
    }

    pub fn front(&self) -> Option<&str> {
        self.front.as_deref()
    }

    pub fn generation(&self) -> i64 {
        self.generation
    }

    pub fn settings(&self) -> &ActivationSettings {
        &self.settings
    }

    /// Every app with a remembered source.
    pub fn remembered(&self) -> &BTreeMap<String, String> {
        &self.remembered
    }

    /// The sources whose slot the next step may ask for, besides the one selected when it comes.
    pub fn compared_sources(&self) -> BTreeSet<&str> {
        let arrivals = self.hold.iter().chain(&self.deferred).filter_map(|hold| hold.arrival.as_deref());
        arrivals.chain(self.before_restore.as_deref()).chain(self.settled_source.as_deref()).collect()
    }

    /// Something is to be selected when secure input ends: the platform watches for the end of it
    /// and calls secure_input_ended for as long as this holds.
    pub fn awaits_secure_input_end(&self) -> bool {
        self.deferred.is_some() || self.settings.restores_after_password && self.before_forced.is_some()
    }

    /// The pid to read now, with the generation to stamp reads with, for this kind of app.
    pub fn watch(&self, kind: SurfaceKind) -> Option<(i64, i64)> {
        let surface = self.surface.filter(|s| s.kind == kind)?;
        let app = self.front.as_deref().filter(|app| !self.is_own_app(app))?;
        let is_read = match kind {
            SurfaceKind::Browser => self.settings.watches_websites(app),
            SurfaceKind::Terminal => self.settings.watches_programs(app),
        };
        is_read.then_some((surface.pid, self.generation))
    }

    fn any_watch(&self) -> Option<(i64, i64)> {
        self.watch(SurfaceKind::Browser).or_else(|| self.watch(SurfaceKind::Terminal))
    }

    /// While a launcher panel is in front: the last time it was seen not to be there yet, if known.
    pub fn panel_opened_after(&self) -> Option<f64> {
        self.under_panel.as_ref()?.opened_after
    }

    fn is_own_app(&self, app: &str) -> bool {
        self.own_app.as_deref().is_some_and(|own| text::same(own, app))
    }

    fn is_terminal(&self) -> bool {
        self.surface.is_some_and(|s| s.kind == SurfaceKind::Terminal)
    }

    /// Whether a target waits for the first read. The platform ends the wait with hold_expired when
    /// none arrives in time.
    pub fn is_holding(&self) -> bool {
        self.hold.is_some()
    }

    /// New settings. Memory of an app that no longer uses it is dropped.
    pub fn update(&mut self, settings: ActivationSettings, at: Moment) -> Restore {
        let page_target = self.page_target();
        if self.changes_rules_in_front(&settings) {
            self.is_page_stale = true;
            // The user's choice still waits for its first read, in the new generation.
            if self.record_only == Some(self.generation) {
                self.record_only = Some(self.generation + 1);
            }
            self.generation += 1;
        }
        self.settings = settings;
        let settings = &self.settings;
        self.remembered.retain(|app, _| settings.uses_memory(app));
        if self.any_watch().is_none() {
            self.hold = None;
        }
        // A rule's switch still on its way that the new settings no longer ask for is put back.
        let is_wanted = self.any_watch().is_some() && self.page_target() == page_target;
        if !self.is_rule_switch_in_flight || is_wanted {
            return Restore::None;
        }
        self.is_rule_switch_in_flight = false;
        if !at.is_restore_pending {
            return Restore::None;
        }
        self.before_restore.take().map_or(Restore::None, Restore::PutBack)
    }

    /// The selected source changed while the app in front stayed there.
    pub fn source_changed(&mut self, source: &str, moment: Moment, at: f64) {
        let at = clock::known_or_long_ago(at);
        let previous = self.last_source.replace(source.to_owned());
        // Before the pending check: a source forced while CmdIME's own restore is on its way must
        // still be marked.
        if moment.is_secure_input {
            self.mark_forced(source, previous.as_deref(), at);
            return;
        }
        if moment.is_own_switch_pending {
            return;
        }
        self.settled_source = Some(source.to_owned());
        // The system repeats the current source on focus changes; the forced one repeated is no choice.
        if self.is_forced(source) {
            return;
        }
        self.forced = None;
        self.before_forced = None;
        if !previous.is_some_and(|p| text::same(&p, source)) {
            self.deferred = None;
            // A multiplexer selects ASCII for its prefix key and puts the source back around a pane
            // switch, which looks like a switch by hand. In a terminal only a trigger is a choice.
            if self.is_terminal() {
                self.before_retired = None;
            } else {
                self.user_chose(at);
            }
        }
        self.remember_in_front(source);
    }

    /// A switch CmdIME made was confirmed.
    pub fn switch_confirmed(&mut self, source: &str, moment: Moment) {
        self.last_source = Some(source.to_owned());
        let was_asked_by_rule = std::mem::take(&mut self.is_rule_switch_in_flight);
        if moment.is_secure_input {
            return;
        }
        self.settled_source = Some(source.to_owned());
        self.forced = None;
        self.before_forced = None;
        if !was_asked_by_rule {
            self.remember_in_front(source);
        }
    }

    /// A switch the user asked for with a trigger was confirmed. The notice that the app in front
    /// changed can still be on its way: that change is taken here first, so that the late notice
    /// finds the app already in front and does not restore over the user's choice.
    pub fn trigger_confirmed(
        &mut self,
        source: &str,
        actual: Option<&str>,
        is_regular: bool,
        surface: Option<Surface>,
        moment: Moment,
        at: f64,
    ) {
        let at = clock::known_or_long_ago(at);
        if let Some(actual) = actual
            && !self.is_in_front(actual, surface)
            && (is_regular || self.is_own_app(actual))
        {
            let settled = self.settled_source.clone();
            self.panel_moved(actual, surface, settled, None);
            self.front_changed(actual, surface);
            self.forced = None;
            self.before_forced = None;
            self.before_restore = None;
        }
        // Pressed before the panel in front opened: the choice was for the app underneath.
        if let (Some(pressed_at), Some(under)) = (moment.pressed_at(), &mut self.under_panel)
            && under.opened_after.is_some_and(|opened_after| pressed_at < opened_after)
        {
            under.source = Some(source.to_owned());
        }
        self.deferred = None;
        self.user_chose(at);
        self.is_rule_switch_in_flight = false;
        self.last_trigger = moment.pressed_at().map(|at| TriggerPress { at, source_before: self.settled_source.clone() });
        self.switch_confirmed(source, moment);
    }

    /// Secure input ended with the same app in front. An app that came to the front under it gets
    /// what it would have got then. Otherwise, if the source is still the forced one, the one it
    /// replaced comes back; a pane whose program has a slot rule gets that slot instead.
    pub fn secure_input_ended(&mut self, current: Option<&str>, moment: Moment, slot_of: SlotOf<'_>) -> Restore {
        if self.deferred.is_some() {
            return self.settle_deferred(current, moment, slot_of);
        }
        let Some(forced) = self.forced.clone() else { return Restore::None };
        let Some(before) = self.before_forced.take() else { return Restore::None };
        let Some(current) = current else { return Restore::None };
        let is_due = self.settings.restores_after_password
            && !self.is_on_kept_page()
            && !moment.is_secure_input
            && !moment.is_own_switch_pending
            && self.front.as_deref() == Some(&before.app)
            && self.front.as_deref() == Some(&forced.app)
            && text::same(current, &forced.source)
            && !text::same(&before.source, current);
        if !is_due {
            return Restore::None;
        }
        self.hold = None;
        self.before_retired = None;
        self.is_decision_deferred = false;
        if self.is_terminal()
            && !self.is_page_stale
            && let Some(ActivationTarget::Slot(slot)) = self.page_target()
        {
            if slot_of(current).as_ref() == Some(&slot) {
                return Restore::None;
            }
            self.is_rule_switch_in_flight = true;
            return Restore::SelectSlot(slot);
        }
        Restore::Select(before.source)
    }

    fn settle_deferred(&mut self, current: Option<&str>, moment: Moment, slot_of: SlotOf<'_>) -> Restore {
        // Asked too early: it is kept, and awaits_secure_input_end stays true.
        if moment.is_secure_input || moment.is_own_switch_pending {
            return Restore::None;
        }
        let Some(app) = self.front.clone() else { return Restore::None };
        let Some(hold) = self.take_deferred(current) else { return Restore::None };
        let page = if self.any_watch().is_none() {
            PageContext::Unknown
        } else if let Some(page) = self.page.clone().filter(|_| !self.is_page_stale) {
            page
        } else {
            // Nothing was read under the password field: the first read decides, or hold_expired.
            self.hold = Some(hold);
            return Restore::None;
        };
        self.hold = None;
        self.is_decision_deferred = false;
        self.decide(&page, &app, hold, current, moment, slot_of)
    }

    /// The source the system replaced belongs to the same decision, so it is not put back later.
    fn take_deferred(&mut self, current: Option<&str>) -> Option<Hold> {
        let mut hold = self.deferred.take()?;
        let before = self.before_forced.take();
        if self.settings.restores_after_password && current.is_some_and(|c| self.is_forced(c)) {
            hold.gives_back = hold.gives_back.or(before.map(|b| b.source));
        }
        Some(hold)
    }

    /// An app came to the front.
    pub fn app_activated(&mut self, activation: &Activation, current: Option<&str>, moment: Moment, slot_of: SlotOf<'_>) -> Restore {
        let app = activation.actual.as_deref().unwrap_or(&activation.app);
        let is_own = self.is_own_app(app);
        // A second instance of the same browser is an activation like any other, so the pid counts.
        if !(activation.is_regular || is_own) || self.is_in_front(app, activation.surface) {
            return Restore::None;
        }
        if !moment.is_restore_pending {
            self.before_restore = None;
        }
        let changed_after = activation.panel_changed_after.and_then(clock::known);
        let retires_trigger = self.is_panel_trigger_in_flight(app, changed_after, moment);
        if retires_trigger {
            self.before_restore = self.settled_source.clone().or_else(|| current.map(str::to_owned));
        }
        let trigger_here = self.trigger_pressed_after(changed_after, moment);
        let on_leaving = trigger_here.as_ref().map_or_else(|| current.map(str::to_owned), |t| t.source_before.clone());
        // A change notice can come late or not at all, so the app being left is recorded here too.
        if !moment.is_own_switch_pending
            && !moment.is_secure_input
            && let Some(source) = &on_leaving
            && !self.is_forced(source)
        {
            self.remember_in_front(source);
        }
        // Under a trigger in flight or a password field the current source is not what the app had.
        let is_settled = !moment.is_trigger_pending() && !moment.is_secure_input;
        let is_known = is_settled || trigger_here.is_some() && !moment.is_secure_input;
        let had = self.before_restore.clone().or(on_leaving).filter(|_| is_known);
        let before_panel = self.panel_moved(app, activation.surface, had, changed_after);
        self.front_changed(app, activation.surface);
        if let Some(current) = current {
            self.last_source = Some(current.to_owned());
            if is_settled && !moment.is_restore_pending {
                self.settled_source = Some(current.to_owned());
            }
        }
        self.before_forced = None;
        self.forced = current.filter(|_| moment.is_secure_input).map(|c| Placed { app: app.to_owned(), source: c.to_owned() });
        self.is_forced_by_arrival = self.forced.is_some();
        // While a restore is pending the current source is its intermediate step.
        let pending = self.before_restore.clone().filter(|_| moment.is_restore_pending || retires_trigger);
        let arrival = pending.clone().or_else(|| current.map(str::to_owned));
        // A trigger in flight, or pressed here, is the user's choice.
        let is_triggers_choice = moment.is_trigger_pending() && !retires_trigger || trigger_here.is_some();
        let can_restore = !is_own && !moment.is_secure_input && !is_triggers_choice;
        let is_read = self.any_watch().is_some();
        let mut target = ActivationTarget::None;
        if can_restore && is_read {
            self.hold = Some(Hold { arrival: arrival.clone(), falls_back_to_app: true, gives_back: before_panel });
        } else if can_restore {
            target = self.own_target(app, before_panel);
        } else if is_triggers_choice {
            if is_read {
                self.record_only = Some(self.generation);
                if let Some(trigger) = trigger_here {
                    self.chosen_at = trigger.at;
                }
            }
        } else if !is_own && (is_read || self.own_target(app, before_panel.clone()) != ActivationTarget::None) {
            self.deferred = Some(Hold { arrival: None, falls_back_to_app: true, gives_back: before_panel });
        }
        if let Some(restore) = self.toward(target, arrival.as_deref(), current, slot_of) {
            return restore;
        }
        pending.map_or(Restore::None, Restore::PutBack)
    }

    /// The trigger in flight, or else the last one confirmed, when it was pressed after this time.
    fn trigger_pressed_after(&self, time: Option<f64>, moment: Moment) -> Option<TriggerPress> {
        let latest = if moment.is_trigger_pending() {
            moment.pressed_at().map(|at| TriggerPress { at, source_before: self.settled_source.clone() })
        } else {
            self.last_trigger.clone()
        };
        latest.filter(|trigger| time.is_some_and(|time| trigger.at >= time))
    }

    /// A trigger pressed in a launcher panel is still in flight as the panel closes over this app. It was
    /// for the panel, so it is retired like a restore meant for an app already left. Where nothing may
    /// switch it runs on instead: stopping it takes a switch too.
    fn is_panel_trigger_in_flight(&self, app: &str, closed_after: Option<f64>, moment: Moment) -> bool {
        let (Some(closed_after), Some(opened_after), Some(pressed_at)) = (closed_after, self.panel_opened_after(), moment.pressed_at())
        else {
            return false;
        };
        moment.is_trigger_pending()
            && !moment.is_secure_input
            && (opened_after..closed_after).contains(&pressed_at)
            && !catalog::is_launcher(app)
            && !self.is_own_app(app)
            && !self.settings.leaves_source_alone(app)
    }

    /// Call before the app in front changes to this one. A launcher opening notes the app underneath and
    /// the source it had, none when that is not known; one launcher over another still covers the same
    /// app. Any other app ends the panel, and gets that source back when it is the one underneath.
    fn panel_moved(&mut self, app: &str, surface: Option<Surface>, had: Option<String>, changed_after: Option<f64>) -> Option<String> {
        if catalog::is_launcher(app) {
            if self.under_panel.is_none()
                && let Some(front) = self.front.clone().filter(|front| !catalog::is_launcher(front))
            {
                self.under_panel = Some(UnderPanel { app: front, surface: self.surface, source: had, opened_after: changed_after });
            }
            return None;
        }
        let under = self.under_panel.take().filter(|under| text::same(&under.app, app) && under.surface == surface)?;
        // Nobody can say whether the last trigger was pressed in the panel or on either side of it: the
        // source stays as it is rather than being taken back from under the user.
        let is_dated = under.opened_after.is_some() && changed_after.is_some();
        under.source.filter(|_| self.last_trigger.is_none() || is_dated)
    }

    /// What an app gets as it comes to the front. One without a rule, memory or default slot has no
    /// target of its own, so nothing would undo what a launcher panel switched to: it gets the
    /// source from before the panel. Keep as is is left alone here too.
    fn own_target(&self, app: &str, before_panel: Option<String>) -> ActivationTarget {
        match (self.settings.target(app, text::entry(&self.remembered, app).map(String::as_str)), before_panel) {
            (ActivationTarget::None, Some(source)) if !self.settings.leaves_source_alone(app) => ActivationTarget::Source(source),
            (own, _) => own,
        }
    }

    pub fn forget(&mut self, app: &str) {
        self.remembered.retain(|remembered, _| !text::same(remembered, app));
    }

    pub fn forget_all(&mut self) {
        self.remembered.clear();
        self.forced = None;
        self.before_forced = None;
        self.before_restore = None;
        self.under_panel = None;
        self.last_trigger = None;
    }

    /// Selects a target unless the user already arrived with it.
    fn toward(&mut self, target: ActivationTarget, arrival: Option<&str>, current: Option<&str>, slot_of: SlotOf<'_>) -> Option<Restore> {
        let restore = match target {
            ActivationTarget::Source(source) if !arrival.is_some_and(|a| text::same(a, &source)) => Restore::Select(source),
            ActivationTarget::Slot(slot) if arrival.and_then(slot_of).as_ref() != Some(&slot) => Restore::SelectSlot(slot),
            _ => return None,
        };
        if self.before_restore.is_none() {
            self.before_restore = current.map(str::to_owned);
        }
        Some(restore)
    }

    fn mark_forced(&mut self, source: &str, previous: Option<&str>, at: f64) {
        let Some(app) = self.front.clone() else {
            self.forced = None;
            return;
        };
        if self.settings.leaves_source_alone(&app) || self.is_on_kept_page() {
            self.before_forced = None;
        } else if self.is_forced_by_arrival || self.forced.as_ref().is_none_or(|f| f.app != app) {
            // Only the first forced change in this app knows what the user had.
            let is_same = previous.is_some_and(|p| text::same(p, source));
            self.is_forced_by_arrival &= is_same;
            self.before_forced = previous.filter(|_| !is_same).map(|p| Placed { app: app.clone(), source: p.to_owned() });
            self.before_forced_at = at;
        }
        self.forced = Some(Placed { app, source: source.to_owned() });
    }

    fn is_forced(&self, source: &str) -> bool {
        self.forced.as_ref().is_some_and(|f| Some(&f.app) == self.front.as_ref() && f.source == source)
    }

    fn is_in_front(&self, app: &str, surface: Option<Surface>) -> bool {
        self.front.as_deref().is_some_and(|front| text::same(front, app)) && (surface.is_none() || surface == self.surface)
    }

    fn front_changed(&mut self, app: &str, surface: Option<Surface>) {
        self.front = Some(app.to_owned());
        self.generation += 1;
        self.surface = surface;
        self.page = None;
        self.is_page_stale = false;
        self.hold = None;
        self.deferred = None;
        self.is_forced_by_arrival = false;
        self.record_only = None;
        self.is_outside_page = false;
        self.chose_outside_page = false;
        self.pane = None;
        self.before_retired = None;
        self.unjudged_pane = None;
        self.is_decision_deferred = false;
        self.last_trigger = None;
        self.last_sequence = None;
    }

    /// The user chose a source while a browser or terminal is in front: a new generation starts, so
    /// every read on its way is stale and the choice stands until the page changes.
    fn user_chose(&mut self, at: f64) {
        if self.surface.is_none() {
            return;
        }
        self.chosen_at = at;
        self.before_retired = None;
        self.unjudged_pane = None;
        self.is_decision_deferred = false;
        self.hold = None;
        self.chose_outside_page = self.is_outside_page;
        self.generation += 1;
        self.record_only = Some(self.generation);
    }

    /// Records the source for the app in front, unless it is under a page or program rule, or may be.
    fn remember_in_front(&mut self, source: &str) {
        if self.is_on_ruled_page() || self.is_program_undecided() {
            return;
        }
        if let Some(app) = &self.front
            && !self.is_own_app(app)
            && self.settings.uses_memory(app)
        {
            text::set_entry(&mut self.remembered, app.clone(), source.to_owned());
        }
    }

    /// A read of the page or program in front came back. A late one, or one for something no longer
    /// in front, is dropped. The first one after the app came to the front decides what it waited
    /// for; later ones switch only when the page moves to another rule, to none or from none to one.
    pub fn page_read(
        &mut self,
        kind: SurfaceKind,
        reading: &Reading,
        seen: &Seen,
        current: Option<&str>,
        moment: Moment,
        slot_of: SlotOf<'_>,
    ) -> Restore {
        let Some((pid, generation)) = self.watch(kind) else { return Restore::None };
        let Some(app) = self.front.clone() else { return Restore::None };
        let is_current = reading.pid == pid
            && reading.generation == generation
            && self.last_sequence.is_none_or(|last| reading.sequence > last)
            && seen.is_still(&app, pid);
        if !is_current {
            return Restore::None;
        }
        self.last_sequence = Some(reading.sequence);
        // A read that names another pane is how a focus change shows when no notice said so.
        if self.is_terminal()
            && let Some(pane) = &reading.pane
            && self.pane.as_ref() != Some(pane)
        {
            if self.pane.is_none() {
                self.pane = Some(pane.clone());
            } else {
                self.pane_changed(pane, None);
                if self.record_only == Some(self.generation) {
                    self.unjudged_pane = Some(pane.clone());
                }
            }
        }
        let page = match &reading.context {
            PageContext::Rule(key) if self.rule_target(key).is_none() => PageContext::NoRule,
            other => other.clone(),
        };
        let is_known = page != PageContext::Unknown;
        // The page the user chose on is left. It is known, so the next one is compared with it.
        self.is_outside_page = reading.is_focus_outside_page && !is_known;
        if self.is_outside_page && !self.chose_outside_page && self.page.is_some() {
            self.record_only = None;
        }
        let enters_rule = self.chose_outside_page && matches!(page, PageContext::Rule(_));
        if is_known {
            self.chose_outside_page = false;
        }
        if enters_rule {
            self.record_only = None;
        }
        let previous = if self.is_page_stale || self.is_decision_deferred { None } else { self.page.clone() };
        let is_new = enters_rule || previous.as_ref() != Some(&page);
        let hold = self.hold.take();
        if is_known {
            self.page = Some(page.clone());
            self.is_page_stale = false;
        }
        if Some(reading.generation) == self.record_only {
            if is_known {
                self.record_only = None;
            }
            return Restore::None;
        }
        // Under a password field nothing is decided: the first read after it decides instead.
        if moment.is_secure_input {
            self.hold = hold;
            if is_known && is_new {
                self.is_decision_deferred = true;
            }
            return Restore::None;
        }
        let hold = self.take_deferred(current).or(hold);
        if is_known {
            self.is_decision_deferred = false;
        }
        if moment.is_trigger_pending() {
            return Restore::None;
        }
        // A switch retired when focus left the last pane is settled now: a pane without a rule gets
        // back what was there before it.
        let retired = if is_known { self.before_retired.take() } else { self.before_retired.clone() };
        if page == PageContext::NoRule
            && !hold.as_ref().is_some_and(|h| h.falls_back_to_app)
            && let Some(retired) = retired
            && Some(retired.as_str()) != current
        {
            self.is_rule_switch_in_flight = false;
            self.before_restore = None;
            return Restore::PutBack(retired);
        }
        if let Some(hold) = hold {
            return self.decide(&page, &app, hold, current, moment, slot_of);
        }
        if !is_known || !is_new || (previous.is_none() && page == PageContext::NoRule) {
            return Restore::None;
        }
        // A page that lost its rule gets the browser's own target; a program without a rule changes
        // nothing.
        let hold = Hold { arrival: None, falls_back_to_app: !self.is_terminal(), gives_back: None };
        self.decide(&page, &app, hold, current, moment, slot_of)
    }

    /// No read arrived in time after the app came to the front: its own target applies.
    pub fn hold_expired(
        &mut self,
        kind: SurfaceKind,
        generation: i64,
        seen: &Seen,
        current: Option<&str>,
        moment: Moment,
        slot_of: SlotOf<'_>,
    ) -> Restore {
        let Some(surface) = self.surface.filter(|s| s.kind == kind && generation == self.generation) else { return Restore::None };
        let Some(app) = self.front.clone() else { return Restore::None };
        // Under a password field the wait is kept for the first read after it.
        if moment.is_secure_input {
            return Restore::None;
        }
        let Some(hold) = self.hold.take() else { return Restore::None };
        if !seen.is_still(&app, surface.pid) || moment.is_trigger_pending() {
            return Restore::None;
        }
        self.decide(&PageContext::Unknown, &app, hold, current, moment, slot_of)
    }

    /// Focus moved to another pane of the terminal in front. The notice was received at a time that
    /// can be well before it is handled. A rule applies again every time a pane comes into focus; a
    /// trigger still waiting for its first read stands only when it was confirmed in the new pane.
    pub fn pane_focused(&mut self, pid: i64, pane: &str, at: f64, seen: &Seen) {
        let at = clock::known_or_long_ago(at);
        let Some((watched, _)) = self.watch(SurfaceKind::Terminal) else { return };
        let is_in_front = self.front.as_ref().is_some_and(|app| seen.is_still(app, watched));
        if pid != watched || !is_in_front {
            return;
        }
        if self.pane.as_deref() == Some(pane) {
            // A read moved focus here first and kept a trigger it could not date; the notice does.
            let kept_a_trigger = self.unjudged_pane.take().as_deref() == Some(pane);
            if kept_a_trigger && self.chosen_at < at {
                self.pane_changed(pane, Some(at));
                self.generation += 1;
                self.record_only = None;
            }
            return;
        }
        let was_chosen_here = self.record_only == Some(self.generation) && self.chosen_at >= at;
        self.pane_changed(pane, Some(at));
        self.generation += 1;
        self.record_only = was_chosen_here.then_some(self.generation);
    }

    /// Another pane is in focus. What the last one showed stays known until this one is read.
    fn pane_changed(&mut self, pane: &str, noticed_at: Option<f64>) {
        self.pane = Some(pane.to_owned());
        self.unjudged_pane = None;
        self.is_decision_deferred = false;
        self.is_page_stale = true;
        if self.is_rule_switch_in_flight && self.before_retired.is_none() {
            self.before_retired = self.before_restore.clone();
        }
        if noticed_at.is_some_and(|at| self.before_forced_at < at) {
            self.before_forced = None;
        }
        if self.hold.is_none() {
            self.hold = Some(Hold { arrival: None, falls_back_to_app: false, gives_back: None });
        }
    }

    /// The rule of the page or program when it has one, else the app's own target.
    fn decide(&mut self, page: &PageContext, app: &str, hold: Hold, current: Option<&str>, moment: Moment, slot_of: SlotOf<'_>) -> Restore {
        // What to put back belongs to the restore still on its way; from a finished one it is stale.
        if !moment.is_restore_pending {
            self.before_restore = None;
        }
        let pending = self.before_restore.clone();
        let arrival = pending.clone().or(hold.arrival).or_else(|| current.map(str::to_owned));
        let rule = match page {
            PageContext::Rule(key) => self.rule_target(key),
            _ => None,
        };
        let is_ruled = rule.is_some();
        let target =
            rule.unwrap_or_else(|| if hold.falls_back_to_app { self.own_target(app, hold.gives_back) } else { ActivationTarget::None });
        if let Some(restore) = self.toward(target, arrival.as_deref(), current, slot_of) {
            self.is_rule_switch_in_flight = is_ruled;
            return restore;
        }
        match pending {
            Some(source) => {
                self.is_rule_switch_in_flight = false;
                Restore::PutBack(source)
            }
            None => Restore::None,
        }
    }

    /// Whether new settings change the rules the app in front is read against. Rules of the other
    /// kind must not make it be decided again.
    fn changes_rules_in_front(&self, next: &ActivationSettings) -> bool {
        match self.surface.map(|s| s.kind) {
            Some(SurfaceKind::Browser) => next.website_rules != self.settings.website_rules,
            Some(SurfaceKind::Terminal) => {
                next.program_rules != self.settings.program_rules || next.program_rules_paused != self.settings.program_rules_paused
            }
            None => false,
        }
    }

    fn rule_target(&self, key: &str) -> Option<ActivationTarget> {
        if self.is_terminal() { self.settings.program_target(key) } else { self.settings.website_target(key) }
    }

    /// The rule the page in front was last read under.
    fn page_rule(&self) -> Option<&str> {
        match &self.page {
            Some(PageContext::Rule(key)) if self.any_watch().is_some() => Some(key),
            _ => None,
        }
    }

    fn page_target(&self) -> Option<ActivationTarget> {
        self.rule_target(self.page_rule()?)
    }

    fn is_on_ruled_page(&self) -> bool {
        self.page_target().is_some()
    }

    fn is_on_kept_page(&self) -> bool {
        self.page_rule().is_some_and(|key| {
            let target = if self.is_terminal() { self.settings.program_rule_target(key) } else { self.settings.website_rule_target(key) };
            target == Some(&RuleTarget::KeepAsIs)
        })
    }

    fn is_program_undecided(&self) -> bool {
        self.watch(SurfaceKind::Terminal).is_some() && (self.page.is_none() || self.is_page_stale)
    }
}

/// The whole state as a value, so that the caller holds it and passes it back.
impl Json for Tracker {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Tracker {
            own_app: f.maybe("ownApp")?,
            front: f.maybe("front")?,
            settings: f.need("settings")?,
            remembered: f.or("remembered", BTreeMap::new())?,
            forced: f.maybe("forced")?,
            before_forced: f.maybe("beforeForced")?,
            before_forced_at: f.or("beforeForcedAt", 0.0)?,
            is_forced_by_arrival: f.or("isForcedByArrival", false)?,
            last_source: f.maybe("lastSource")?,
            settled_source: f.maybe("settledSource")?,
            under_panel: f.maybe("underPanel")?,
            last_trigger: f.maybe("lastTrigger")?,
            before_restore: f.maybe("beforeRestore")?,
            generation: f.or("generation", 0)?,
            surface: f.maybe("surface")?,
            page: f.maybe("page")?,
            hold: f.maybe("hold")?,
            deferred: f.maybe("deferred")?,
            last_sequence: f.maybe("lastSequence")?,
            record_only: f.maybe("recordOnly")?,
            is_outside_page: f.or("isOutsidePage", false)?,
            chose_outside_page: f.or("choseOutsidePage", false)?,
            is_page_stale: f.or("isPageStale", false)?,
            is_rule_switch_in_flight: f.or("isRuleSwitchInFlight", false)?,
            is_decision_deferred: f.or("isDecisionDeferred", false)?,
            pane: f.maybe("pane")?,
            chosen_at: f.or("chosenAt", 0.0)?,
            before_retired: f.maybe("beforeRetired")?,
            unjudged_pane: f.maybe("unjudgedPane")?,
        })
    }

    fn write(&self) -> Value {
        Writer::default()
            .put_some("ownApp", &self.own_app)
            .put_some("front", &self.front)
            .put("settings", &self.settings)
            .put("remembered", &self.remembered)
            .put_some("forced", &self.forced)
            .put_some("beforeForced", &self.before_forced)
            .put("beforeForcedAt", &self.before_forced_at)
            .put("isForcedByArrival", &self.is_forced_by_arrival)
            .put_some("lastSource", &self.last_source)
            .put_some("settledSource", &self.settled_source)
            .put_some("underPanel", &self.under_panel)
            .put_some("lastTrigger", &self.last_trigger)
            .put_some("beforeRestore", &self.before_restore)
            .put("generation", &self.generation)
            .put_some("surface", &self.surface)
            .put_some("page", &self.page)
            .put_some("hold", &self.hold)
            .put_some("deferred", &self.deferred)
            .put_some("lastSequence", &self.last_sequence)
            .put_some("recordOnly", &self.record_only)
            .put("isOutsidePage", &self.is_outside_page)
            .put("choseOutsidePage", &self.chose_outside_page)
            .put("isPageStale", &self.is_page_stale)
            .put("isRuleSwitchInFlight", &self.is_rule_switch_in_flight)
            .put("isDecisionDeferred", &self.is_decision_deferred)
            .put_some("pane", &self.pane)
            .put("chosenAt", &self.chosen_at)
            .put_some("beforeRetired", &self.before_retired)
            .put_some("unjudgedPane", &self.unjudged_pane)
            .done()
    }
}
