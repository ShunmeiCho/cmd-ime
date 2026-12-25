//! One attempt of the reliability lab: which gesture it sends, which source it starts from, what it types, and
//! what may be said once the text is read back. A pass has to mean that the running app made the switch, so an
//! attempt passes only where text that is right could not have come out without it.

use crate::gesture::{flags, modifier_key};
use crate::json::{Fields, Json, ReadResult, Writer};
use crate::json_choice;
use crate::lab::{self, Expectation, Failure, LatinMode, Observation, Verdict, expectation_for};
use crate::matcher;
use crate::model::{Config, Gesture, InputSource, KeyTrigger, Modifier, Side, SlotId, TriggerKind};
use crate::text;
use serde_json::Value;

/// One key going down or up in the gesture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stroke {
    pub key_code: i64,
    pub is_down: bool,
    /// What is held once the key has moved.
    pub flags: u64,
    /// A modifier travels as a change of flags.
    pub is_modifier: bool,
    /// How long to leave it before the next one.
    pub wait_ms: i64,
}

json_choice! {
    /// Who made the switch.
    pub enum Route {
        /// The running app, which saw the slot's own trigger.
        App = "app",
        /// The lab, which selected the source itself.
        Direct = "direct",
    }
}

/// Where an attempt starts, and the keys that show the source has the client before the switch.
#[derive(Debug, Clone, PartialEq)]
pub struct Start {
    pub source: InputSource,
    pub key_codes: Vec<i64>,
    pub commit_key: Option<i64>,
    /// What those keys have to give; none for a layout that only has to give something other than Latin letters.
    pub expectation: Option<Expectation>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub target: InputSource,
    pub route: Route,
    /// The trigger as the settings name it, for the report.
    pub trigger: String,
    /// The physical keys pressed, a second tap named again; none when the attempt presses none.
    pub gesture: Option<String>,
    pub strokes: Vec<Stroke>,
    pub start: Start,
    pub starts_from_target: bool,
    /// Whether the text can tell a switch from none at all.
    pub is_telling: bool,
    pub expectation: Option<Expectation>,
    /// Typed after the switch.
    pub key_codes: Vec<i64>,
    pub commit_key: Option<i64>,
    /// What the client should hold, by way of example: several texts are right.
    pub expected_text: String,
}

const PLAIN_LAYOUT: &str = "com.apple.keylayout.ABC";
/// n, which every Latin layout gives one Latin letter for.
const BASELINE_KEYS: [i64; 1] = [45];
/// 1 picks the first candidate of an input method that is still composing, and is one more character in a plain
/// layout. The letters alone would read the same in both.
const DIGIT_ONE: i64 = 18;

/// The timings of a tap and of the second tap, inside the window of a double tap.
const TAP_MS: i64 = 60;
const BETWEEN_TAPS_MS: i64 = 80;
const CHORD_MS: i64 = 30;

const FN_KEY: i64 = 63;

/// The key that holds a modifier down: the required side, else the left one. None for Caps Lock, which is a lock
/// that is on or off and is left as it is.
fn key_for(modifier: Modifier, side: Side) -> Option<i64> {
    if modifier == Modifier::Fn {
        return Some(FN_KEY);
    }
    (54..=62).find(|key| modifier_key(*key) == Some((modifier, side)))
}

fn physical_name(modifier: Modifier, side: Side) -> String {
    if modifier.is_latching() { modifier.text().to_owned() } else { format!("{}-{}", side.text(), modifier.text()) }
}

fn tap(trigger: &KeyTrigger) -> (String, Vec<Stroke>) {
    let (name, held) = match modifier_key(trigger.key_code) {
        Some((modifier, side)) => (physical_name(modifier, side), flags::of(modifier) | flags::of_side(modifier, side)),
        None => (trigger.key_name.clone(), 0),
    };
    let tap = |wait_ms| {
        let stroke = |is_down, flags, wait_ms| Stroke { key_code: trigger.key_code, is_down, flags, is_modifier: true, wait_ms };
        [stroke(true, held, TAP_MS), stroke(false, 0, wait_ms)]
    };
    match trigger.gesture {
        Gesture::Tap => (name, tap(0).to_vec()),
        Gesture::DoubleTap => (format!("{name} {name}"), [tap(BETWEEN_TAPS_MS), tap(0)].concat()),
    }
}

/// The modifiers go down one by one and come up the other way round, as on a real keyboard.
fn chord(trigger: &KeyTrigger) -> (String, Vec<Stroke>) {
    let sided: Vec<(Modifier, Side)> =
        trigger.modifiers.iter().map(|m| (*m, trigger.sides.get(m).copied().unwrap_or(Side::Left))).collect();
    let mut held = sided.iter().filter(|(m, side)| key_for(*m, *side).is_none()).fold(0, |bits, (m, _)| bits | flags::of(*m));
    let stroke = |key_code, is_down, flags, is_modifier| Stroke { key_code, is_down, flags, is_modifier, wait_ms: CHORD_MS };
    let (mut strokes, mut releases) = (Vec::new(), Vec::new());
    for (modifier, side) in &sided {
        let Some(key) = key_for(*modifier, *side) else { continue };
        releases.push(stroke(key, false, held, true));
        held |= flags::of(*modifier) | flags::of_side(*modifier, *side);
        strokes.push(stroke(key, true, held, true));
    }
    strokes.extend([true, false].map(|is_down| stroke(trigger.key_code, is_down, held, false)));
    strokes.extend(releases.into_iter().rev());
    let mut names: Vec<String> = sided.iter().map(|(m, side)| physical_name(*m, *side)).collect();
    names.push(trigger.key_name.clone());
    (names.join("+"), strokes)
}

/// The keys to send for a trigger, by name and one by one.
pub fn gesture_for(trigger: &KeyTrigger) -> (String, Vec<Stroke>) {
    match trigger.kind {
        TriggerKind::OneShotModifier => tap(trigger),
        TriggerKind::KeyPress => chord(trigger),
    }
}

/// The slot's own trigger: a modifier alone before a chord.
fn trigger_of<'a>(slot: &SlotId, config: &'a Config) -> Option<&'a KeyTrigger> {
    let own = |kind| move |t: &&'a KeyTrigger| t.kind == kind;
    let triggers = || config.bindings.iter().filter(|b| b.enabled && b.switches_to(slot)).map(|b| &b.trigger);
    triggers().find(own(TriggerKind::OneShotModifier)).or_else(|| triggers().find(own(TriggerKind::KeyPress)))
}

/// The lab's usual start, whether or not the system lists it.
fn plain_start(sources: &[InputSource]) -> Start {
    let listed = sources.iter().find(|s| text::same(&s.id, PLAIN_LAYOUT)).cloned();
    let source = listed.unwrap_or_else(|| InputSource {
        id: PLAIN_LAYOUT.to_owned(),
        name: "ABC".to_owned(),
        languages: vec!["en".to_owned()],
        is_selectable: true,
    });
    Start { source, key_codes: BASELINE_KEYS.to_vec(), commit_key: None, expectation: Some(Expectation::keyboard_layout()) }
}

/// Another slot's source to start from where the target types Latin letters: from ABC those letters would come out
/// whether or not anything switched. An input method the lab knows comes first, then a layout of another script. An
/// input method it does not know is left out, for nothing would tell that it had the client, and so is one the
/// trigger itself would put in its Latin mode.
fn other_start(
    slot: &SlotId,
    target: &InputSource,
    trigger: Option<&KeyTrigger>,
    config: &Config,
    sources: &[InputSource],
) -> Option<Start> {
    let modifier_of = |key_code| modifier_key(key_code).map(|(modifier, _)| modifier);
    let tapped = trigger.filter(|t| t.kind == TriggerKind::OneShotModifier).and_then(|t| modifier_of(t.key_code));
    let turns_latin = |source: &InputSource| {
        LatinMode::of(&source.id).is_some_and(|mode| mode.is_modifier && tapped.is_some() && modifier_of(mode.key_code) == tapped)
    };
    let others = config.slots.iter().filter(|s| s.id != *slot).filter_map(|s| matcher::best(&s.id, sources, config));
    let candidates = others.filter(|source| !text::same(&source.id, &target.id) && !turns_latin(source)).filter_map(|source| {
        let expectation = expectation_for(&source.id);
        let rank = match &expectation {
            Some(e) if e.gives_latin() => return None,
            Some(e) => i32::from(!e.is_verified),
            None if lab::is_keyboard_layout(&source.id) => 2,
            None => return None,
        };
        let (key_codes, commit_key) =
            expectation.as_ref().map_or_else(|| (BASELINE_KEYS.to_vec(), None), |e| (e.key_codes.clone(), e.commit_key));
        Some((rank, Start { source: source.clone(), key_codes, commit_key, expectation }))
    });
    candidates.min_by_key(|(rank, _)| *rank).map(|(_, start)| start)
}

impl Plan {
    /// None when no installed source stands for the slot. selects_itself is a run told to make the switch
    /// without the trigger, selects_again one told to select the source once more after it.
    pub fn new(slot: &SlotId, config: &Config, sources: &[InputSource], selects_itself: bool, selects_again: bool) -> Option<Plan> {
        let target = matcher::best(slot, sources, config)?.clone();
        let trigger = trigger_of(slot, config).filter(|_| !selects_itself);
        let (gesture, strokes) = trigger.map(gesture_for).unzip();
        let expectation = expectation_for(&target.id);
        let is_latin = expectation.as_ref().is_some_and(Expectation::gives_latin);
        let other = if is_latin { other_start(slot, &target, trigger, config, sources) } else { None };
        let is_telling = !is_latin || other.is_some();
        let start = other.unwrap_or_else(|| plain_start(sources));
        let mut key_codes = expectation.as_ref().map(|e| e.key_codes.clone()).unwrap_or_default();
        key_codes.extend(is_latin.then_some(DIGIT_ONE));
        Some(Plan {
            route: if trigger.is_some() && !selects_again { Route::App } else { Route::Direct },
            trigger: trigger.map_or_else(|| "direct selection".to_owned(), KeyTrigger::display_name),
            gesture,
            strokes: strokes.unwrap_or_default(),
            starts_from_target: text::same(&start.source.id, &target.id),
            start,
            is_telling,
            key_codes,
            commit_key: expectation.as_ref().and_then(|e| e.commit_key),
            expected_text: expectation.as_ref().map(|e| e.example().to_owned()).unwrap_or_default(),
            expectation,
            target,
        })
    }

    /// Why the text is not what the target gives; none when it is.
    fn text_problem(&self, expectation: &Expectation, typed: &str) -> Option<Failure> {
        let typed = text::trim(typed);
        let problem = expectation.problem(typed);
        if problem.is_some() || !expectation.gives_latin() {
            return problem;
        }
        if typed.chars().any(lab::is_letter_of_another_script) {
            return Some(Failure::ProducedWrongScript);
        }
        // A plain layout gives one character for every key. Letters an input method is still composing are fewer,
        // or spaced out.
        let is_whole =
            typed.chars().count() == self.key_codes.len() && !typed.chars().any(|c| text::is_space(c) || matches!(c, '\'' | '’'));
        (!is_whole).then_some(Failure::LeftComposing)
    }

    /// Whether the client holds what the target gives, whoever made the switch.
    pub fn matches(&self, typed: &str) -> bool {
        self.expectation.as_ref().is_some_and(|expectation| self.text_problem(expectation, typed).is_none())
    }

    /// Why the attempt says nothing: its start did not have the client.
    fn start_problem(&self, baseline: &str) -> Option<&'static str> {
        let typed = text::trim(baseline);
        match &self.start.expectation {
            Some(expectation) if expectation.gives_latin() => None,
            _ if typed.is_empty() => Some("the source the attempt starts from produced nothing"),
            Some(expectation) if expectation.accepts(typed) => None,
            None if !typed.chars().any(|c| c.is_ascii_alphabetic()) => None,
            _ => Some("the source the attempt starts from did not produce its own script"),
        }
    }

    /// From the text before anything was typed, what the start gave (none when that was not looked at), and the
    /// text at the end.
    pub fn judge(&self, before: &str, baseline: Option<&str>, typed: &str) -> Verdict {
        if before.is_empty()
            && let Some(problem) = baseline.and_then(|baseline| self.start_problem(baseline))
        {
            return Verdict::Void(problem);
        }
        // The check in lab::judge is for a start in a plain layout.
        let is_plain = self.start.expectation.as_ref().is_some_and(Expectation::gives_latin);
        let baseline = baseline.filter(|_| is_plain).unwrap_or("n");
        let seen = Observation { before: before.to_owned(), baseline: baseline.to_owned(), text: typed.to_owned() };
        match (lab::judge(&seen, self.expectation.as_ref()), &self.expectation) {
            (Verdict::Void(reason), _) => Verdict::Void(reason),
            _ if self.route == Route::Direct => Verdict::NotThroughApp("the lab selected the source itself"),
            (Verdict::Pass | Verdict::Fail(_), _) if !self.is_telling => {
                Verdict::Unjudged("no other slot has a source the lab can start from, so the same text comes out without a switch")
            }
            (Verdict::Pass, Some(expectation)) => self.text_problem(expectation, typed).map_or(Verdict::Pass, Verdict::Fail),
            (verdict, _) => verdict,
        }
    }
}

impl Json for Stroke {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Stroke {
            key_code: f.need("keyCode")?,
            is_down: f.need("isDown")?,
            flags: f.need::<i64>("flags")?.cast_unsigned(),
            is_modifier: f.need("isModifier")?,
            wait_ms: f.need("waitMs")?,
        })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put("keyCode", &self.key_code)
            .put("isDown", &self.is_down)
            .put("flags", &self.flags.cast_signed())
            .put("isModifier", &self.is_modifier)
            .put("waitMs", &self.wait_ms)
            .done()
    }
}

impl Json for Start {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Start {
            source: f.need("source")?,
            key_codes: f.need("keyCodes")?,
            commit_key: f.maybe("commitKeyCode")?,
            expectation: f.maybe("expectation")?,
        })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put("source", &self.source)
            .put("keyCodes", &self.key_codes)
            .put_some("commitKeyCode", &self.commit_key)
            .put_some("expectation", &self.expectation)
            .done()
    }
}

impl Json for Plan {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Plan {
            target: f.need("target")?,
            route: f.need("route")?,
            trigger: f.need("trigger")?,
            gesture: f.maybe("gesture")?,
            strokes: f.need("strokes")?,
            start: f.need("start")?,
            starts_from_target: f.need("startsFromTarget")?,
            is_telling: f.need("isTelling")?,
            expectation: f.maybe("expectation")?,
            key_codes: f.need("keyCodes")?,
            commit_key: f.maybe("commitKeyCode")?,
            expected_text: f.need("expectedText")?,
        })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put("target", &self.target)
            .put("route", &self.route)
            .put("trigger", &self.trigger)
            .put_some("gesture", &self.gesture)
            .put("strokes", &self.strokes)
            .put("start", &self.start)
            .put("startsFromTarget", &self.starts_from_target)
            .put("isTelling", &self.is_telling)
            .put_some("expectation", &self.expectation)
            .put("keyCodes", &self.key_codes)
            .put_some("commitKeyCode", &self.commit_key)
            .put("expectedText", &self.expected_text)
            .done()
    }
}
