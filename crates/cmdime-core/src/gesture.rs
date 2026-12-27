//! The arbiter: key events in, what to do out. It keeps no clock and reads nothing from the system;
//! every event carries its own times, and the platform calls back when a wait it was given runs out.

use crate::auto_space::{AutoSpace, Phase};
use crate::clock;
use crate::model::{ActionType, Binding, Gesture, KeyTrigger, Modifier, Side, TriggerKind};
use crate::shortcut;

/// How long a single tap waits for a second one.
pub const DOUBLE_TAP_WINDOW: f64 = 0.22;
/// The same wait on a key whose only binding is a double tap: nothing is held back there, so a slower
/// second tap costs nothing.
pub const DOUBLE_TAP_ONLY_WINDOW: f64 = 0.35;
/// A modifier held longer than this is held for something else, not tapped.
pub const MAXIMUM_TAP_HOLD: f64 = 0.8;
/// A wait reported over later than this was held up, and so were the events of that time.
const LATE: f64 = 0.03;
/// How much longer a wait lasts for the events queued behind its end to be handled.
const GRACE: f64 = 0.02;

pub fn second_tap_window(has_single_tap: bool) -> f64 {
    if has_single_tap { DOUBLE_TAP_WINDOW } else { DOUBLE_TAP_ONLY_WINDOW }
}

/// Modifier flags as macOS puts them on an event: one bit per modifier, and one per physical key.
pub mod flags {
    use super::{Modifier, Side};

    pub const CAPS_LOCK: u64 = 0x1_0000;
    pub const SHIFT: u64 = 0x2_0000;
    pub const CONTROL: u64 = 0x4_0000;
    pub const OPTION: u64 = 0x8_0000;
    pub const COMMAND: u64 = 0x10_0000;
    pub const FN: u64 = 0x80_0000;

    pub fn of(modifier: Modifier) -> u64 {
        match modifier {
            Modifier::Command => COMMAND,
            Modifier::Option => OPTION,
            Modifier::Control => CONTROL,
            Modifier::Shift => SHIFT,
            Modifier::Fn => FN,
            Modifier::CapsLock => CAPS_LOCK,
        }
    }

    /// The bit of one physical key; none for a modifier with a single key.
    pub fn of_side(modifier: Modifier, side: Side) -> u64 {
        match (modifier, side) {
            (Modifier::Control, Side::Left) => 0x1,
            (Modifier::Shift, Side::Left) => 0x2,
            (Modifier::Shift, Side::Right) => 0x4,
            (Modifier::Command, Side::Left) => 0x8,
            (Modifier::Command, Side::Right) => 0x10,
            (Modifier::Option, Side::Left) => 0x20,
            (Modifier::Option, Side::Right) => 0x40,
            (Modifier::Control, Side::Right) => 0x2000,
            (Modifier::Fn | Modifier::CapsLock, _) => 0,
        }
    }

    pub fn of_sides(modifier: Modifier) -> u64 {
        of_side(modifier, Side::Left) | of_side(modifier, Side::Right)
    }
}

pub const CAPS_LOCK_KEY: i64 = 57;

/// The macOS key codes of the keys that can be tapped on their own.
const MODIFIER_KEYS: [(i64, Modifier, Side); 8] = [
    (54, Modifier::Command, Side::Right),
    (55, Modifier::Command, Side::Left),
    (58, Modifier::Option, Side::Left),
    (61, Modifier::Option, Side::Right),
    (59, Modifier::Control, Side::Left),
    (62, Modifier::Control, Side::Right),
    (56, Modifier::Shift, Side::Left),
    (60, Modifier::Shift, Side::Right),
];

/// Which modifier a key is, none for a key that cannot be tapped on its own.
pub fn modifier_key(key_code: i64) -> Option<(Modifier, Side)> {
    MODIFIER_KEYS.iter().find(|(key, ..)| *key == key_code).map(|(_, modifier, side)| (*modifier, *side))
}

/// Whether the modifiers held match a chord's exactly. A lock (Caps Lock, Fn) counts only when the
/// chord asks for it.
pub fn holds(event_flags: u64, trigger: &KeyTrigger) -> bool {
    let is_same = Modifier::ALL.iter().all(|m| {
        let is_expected = trigger.modifiers.contains(m);
        let is_held = event_flags & flags::of(*m) != 0;
        is_held == is_expected || (m.is_latching() && !is_expected)
    });
    is_same
        && trigger.sides.iter().all(|(modifier, side)| {
            let both = flags::of_sides(*modifier);
            let held = event_flags & both;
            // Synthesized events may carry neither key's bit; the modifier alone counts then.
            both != 0 && (held == 0 || held == flags::of_side(*modifier, *side))
        })
}

/// The flags a posted key carries. A sided modifier has its key's bit, so whoever receives it reads
/// that side.
pub fn output_flags(trigger: &KeyTrigger) -> u64 {
    let modifiers = trigger.modifiers.iter().fold(0, |bits, m| bits | flags::of(*m));
    trigger.sides.iter().fold(modifiers, |bits, (m, side)| bits | flags::of_side(*m, *side))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    KeyDown,
    KeyUp,
    FlagsChanged,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KeyEvent {
    pub kind: EventKind,
    pub key_code: i64,
    pub flags: u64,
    pub is_repeat: bool,
    /// Posted by CmdIME itself.
    pub is_own: bool,
    /// The one character the key types, for auto space.
    pub typed: Option<char>,
    /// When the key moved, by the event's own stamp, in seconds of the same clock as arrived_at.
    pub happened_at: f64,
    /// When the event reached the arbiter.
    pub arrived_at: f64,
}

/// A binding to carry out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fired {
    /// Its place in the list of bindings the arbiter was given.
    pub binding: usize,
    /// The epoch the whole gesture belongs to, none when the settings changed halfway through it.
    pub epoch: Option<u64>,
    /// When its trigger was pressed. A tap that waited for a second one was made before this event.
    pub pressed_at: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fate {
    #[default]
    Pass,
    Swallow,
    /// Swallow the key, post a space and then the key again.
    SpaceFirst,
}

/// What an event asks for, in this order: carry out what fired, then let the event go its way.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Verdict {
    pub fired: [Option<Fired>; 2],
    pub fate: Fate,
    /// Caps Lock turned on or off.
    pub caps_lock: Option<bool>,
    /// A trigger was just pressed that switches, or may once its wait is over. The platform looks at
    /// once whether a launcher panel has the keyboard, so that every later change of that has a look
    /// before it.
    pub pressed_at: Option<f64>,
}

impl Verdict {
    fn fire(&mut self, fired: Option<Fired>) {
        if let Some(fired) = fired
            && let Some(slot) = self.fired.iter_mut().find(|f| f.is_none())
        {
            *slot = Some(fired);
        }
    }

    pub fn fired(&self) -> impl Iterator<Item = Fired> + '_ {
        self.fired.iter().filter_map(|f| *f)
    }
}

/// What a modifier key does when it is tapped, tapped twice, held or used in a chord.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TapState {
    active: Option<i64>,
    saw_other_key: bool,
    pending: Option<i64>,
    pressed_at: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapOutcome {
    Wait,
    Tap(i64),
    DoubleTap(i64),
}

fn within_tap_limit(down: f64, up: f64) -> bool {
    if up - down <= MAXIMUM_TAP_HOLD {
        return true;
    }
    // The Windows queue counts whole microseconds. In seconds even 15.8 - 15.0 is just over 0.8.
    // Recover an exact tie only if both stamps round-trip, so a finer clock still detects a longer hold.
    let start = (down * 1e6).round();
    let end = (up * 1e6).round();
    end - start == MAXIMUM_TAP_HOLD * 1e6 && start / 1e6 == down && end / 1e6 == up
}

impl TapState {
    pub fn modifier_down(&mut self, key_code: i64, at: f64) {
        if self.active.is_some_and(|a| a != key_code) {
            self.saw_other_key = true;
            return;
        }
        self.active = Some(key_code);
        self.saw_other_key = false;
        self.pressed_at = at;
    }

    pub fn key_down(&mut self, key_code: i64) {
        if self.active.is_some_and(|a| a != key_code) {
            self.saw_other_key = true;
        }
    }

    pub fn modifier_up(&mut self, key_code: i64, has_double_tap: bool, at: f64) -> TapOutcome {
        let is_tap = self.active == Some(key_code) && !self.saw_other_key && within_tap_limit(self.pressed_at, at);
        self.active = None;
        self.saw_other_key = false;
        let pending = self.pending.take();
        if !is_tap {
            return TapOutcome::Wait;
        }
        if !has_double_tap {
            return TapOutcome::Tap(key_code);
        }
        if pending == Some(key_code) {
            return TapOutcome::DoubleTap(key_code);
        }
        self.pending = Some(key_code);
        TapOutcome::Wait
    }

    pub fn cancel(&mut self) {
        self.active = None;
        self.saw_other_key = false;
        self.pending = None;
    }

    /// This key is up though its release was never seen.
    pub fn forget(&mut self, key_code: i64) {
        if self.active == Some(key_code) {
            self.active = None;
            self.saw_other_key = false;
        }
    }

    /// The modifier that is down and was used for nothing yet.
    pub fn possible_tap(&self) -> Option<i64> {
        self.active.filter(|_| !self.saw_other_key)
    }

    pub fn take_pending(&mut self) -> Option<i64> {
        self.pending.take()
    }

    pub fn pending(&self) -> Option<i64> {
        self.pending
    }
}

/// Turns the Caps Lock bit of successive Caps Lock key events into real changes. A key event does not
/// always change it, and the first reading only says what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CapsLock(pub Option<bool>);

impl CapsLock {
    pub fn observe(&mut self, is_on: bool) -> Option<bool> {
        let before = self.0.replace(is_on);
        (before.is_some_and(|b| b != is_on)).then_some(is_on)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Arbiter {
    bindings: Vec<Binding>,
    taps: TapState,
    caps_lock: CapsLock,
    is_capturing: bool,
    /// Keys whose press was swallowed: their release is swallowed too.
    swallowed: Vec<i64>,
    /// Modifier keys physically held, each side on its own.
    held: Vec<i64>,
    /// Counts up whenever the bindings, slots or sources change.
    epoch: u64,
    epoch_at_press: Vec<(i64, u64)>,
    pending_epoch: Option<u64>,
    /// When the wait for a second tap runs out, on the clock of arrived_at.
    deadline: Option<f64>,
    is_deadline_extended: bool,
    /// When the tap that waits ended, and how long it may wait.
    pending_since: f64,
    pending_window: f64,
    /// The time of the last event.
    last_time: f64,
    pub auto_space: AutoSpace,
}

impl Arbiter {
    pub fn new(bindings: Vec<Binding>) -> Self {
        Arbiter { bindings, ..Default::default() }
    }

    /// New bindings. A gesture begun under the old ones still ends, but no longer counts as proof
    /// that a trigger works when starts_epoch says that what it leads to may have changed.
    pub fn set_bindings(&mut self, bindings: Vec<Binding>, starts_epoch: bool) {
        self.bindings = bindings;
        if starts_epoch {
            self.epoch += 1;
        }
    }

    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn seed_caps_lock(&mut self, is_on: bool) {
        self.caps_lock = CapsLock(Some(is_on));
    }

    /// The settings window records a shortcut: nothing is recognised meanwhile, and no half of a
    /// gesture crosses either end.
    pub fn set_capturing(&mut self, is_capturing: bool) {
        if self.is_capturing == is_capturing {
            return;
        }
        self.is_capturing = is_capturing;
        self.auto_space.cancel();
        self.taps.cancel();
        self.deadline = None;
        self.epoch_at_press.clear();
        self.pending_epoch = None;
    }

    pub fn is_capturing(&self) -> bool {
        self.is_capturing
    }

    /// What a listener that was stopped dropped before there was a core. A space to come outlived it, so a
    /// listener that may be started again calls interrupted.
    pub fn stop(&mut self) {
        self.taps.cancel();
        self.deadline = None;
        self.swallowed.clear();
        self.held.clear();
        self.epoch_at_press.clear();
        self.pending_epoch = None;
    }

    /// Events may have gone by unseen: the listener was stopped, the system had turned the tap off, the
    /// machine slept or the screen was locked. Nothing begun before counts any more.
    pub fn interrupted(&mut self) {
        self.stop();
        self.auto_space.cancel();
    }

    /// A mouse button went down or the user scrolled. Either cancels a tap in progress; a click can
    /// also move the caret, so auto space forgets what was before it.
    pub fn pointer_used(&mut self, is_click: bool) {
        self.taps.cancel();
        if is_click {
            self.auto_space.cancel();
        }
    }

    /// Drops a tap that waits for a second one when it was made in a launcher panel that has closed
    /// since: seen last without the panel at opened_after, and last with it at closed_after. A modifier
    /// that is down is not part of it, and still acts when it is released.
    pub fn drop_waiting_tap(&mut self, opened_after: f64, closed_after: f64) {
        let (Some(opened_after), Some(closed_after)) = (clock::known(opened_after), clock::known(closed_after)) else { return };
        if self.deadline.is_some() && (opened_after..closed_after).contains(&self.pending_since) {
            self.taps.take_pending();
            self.deadline = None;
            self.pending_epoch = None;
        }
    }

    /// Until when pointer_used would cancel anything, as things stand at this time; none when nothing is
    /// there to cancel. A tap that waits and a space to come have no end of their own here. A modifier
    /// that is down and does something when it is tapped counts until it is held too long for that.
    pub fn watches_pointer_until(&self, now: f64) -> Option<f64> {
        if self.taps.pending.is_some() || self.auto_space.phase != Phase::Idle {
            return Some(f64::INFINITY);
        }
        self.taps.possible_tap().filter(|key_code| self.has_tap_binding(*key_code))?;
        // A click made in time may still be on its way.
        let until = self.taps.pressed_at + MAXIMUM_TAP_HOLD + GRACE;
        clock::known(now).is_none_or(|now| now < until).then_some(until)
    }

    /// When to call wait_over, none when nothing is waiting.
    pub fn deadline(&self) -> Option<f64> {
        self.deadline
    }

    pub fn has_pending_tap(&self) -> bool {
        self.taps.pending().is_some()
    }

    /// The platform's timer for the deadline went off, at this time on the clock of arrived_at. Read
    /// the deadline again afterwards. A timer that is late was held up together with the events
    /// queued behind it, and one of them may be the second tap: the wait then lasts a little longer.
    pub fn wait_over(&mut self, now: f64) -> Option<Fired> {
        let deadline = self.deadline?;
        let now = clock::known(now).unwrap_or(deadline);
        if now < deadline {
            return None;
        }
        if now - deadline > LATE && !self.is_deadline_extended {
            self.is_deadline_extended = true;
            self.deadline = Some(now + GRACE);
            return None;
        }
        self.end_wait()
    }

    /// The tap that waits gets no second one.
    fn end_wait(&mut self) -> Option<Fired> {
        self.deadline = None;
        if self.is_capturing {
            return None;
        }
        let epoch = self.pending_epoch.take();
        let key_code = self.taps.take_pending()?;
        self.tapped(key_code, Gesture::Tap, epoch, self.pending_since)
    }

    /// Another key went down or another modifier moved while a tap waits for a second one. It was a
    /// single tap after all, and comes before whatever that key does; on a key bound to a double tap
    /// alone it was nothing.
    fn another_key(&mut self, key_code: i64, verdict: &mut Verdict) {
        if self.taps.pending().is_some_and(|pending| pending != key_code) {
            verdict.fire(self.end_wait());
        }
    }

    /// When an event happened: by its own stamp, which does not count the time it was queued, unless
    /// that stamp cannot be right. With no time of arrival either it is the time of the last event.
    fn time_of(&mut self, event: &KeyEvent) -> f64 {
        let arrived_at = clock::known(event.arrived_at);
        let is_plausible = |at: &f64| *at > 0.0 && *at >= self.last_time && arrived_at.is_none_or(|arrived_at| *at <= arrived_at);
        let stamp = clock::known(event.happened_at).filter(is_plausible);
        self.last_time = stamp.or(arrived_at).unwrap_or(self.last_time);
        self.last_time
    }

    /// Carries out what a tap is bound to. A switch on its way ends the last switch's chance of a
    /// space.
    fn tapped(&mut self, key_code: i64, gesture: Gesture, epoch: Option<u64>, pressed_at: f64) -> Option<Fired> {
        let binding = self.tap_binding(key_code, gesture)?;
        if self.switches(binding) {
            self.auto_space.cancel();
        }
        Some(Fired { binding, epoch, pressed_at })
    }

    fn switches(&self, binding: usize) -> bool {
        matches!(self.bindings[binding].action.kind, ActionType::SwitchInputSource | ActionType::ToggleSlots)
    }

    /// Carries out what a trigger pressed just now is bound to.
    fn fire_now(&self, fired: Option<Fired>, verdict: &mut Verdict) {
        if let Some(fired) = fired {
            if self.switches(fired.binding) {
                verdict.pressed_at = Some(fired.pressed_at);
            }
            verdict.fire(Some(fired));
        }
    }

    fn tap_binding(&self, key_code: i64, gesture: Gesture) -> Option<usize> {
        let trigger = shortcut::one_shot_for(key_code)?;
        self.bindings.iter().position(|b| {
            b.enabled
                && b.trigger.kind == TriggerKind::OneShotModifier
                && b.trigger.key_code == key_code
                && b.trigger.gesture == gesture
                && b.trigger.key_name == trigger.key_name
                && b.trigger.modifiers.is_empty()
        })
    }

    fn has_tap_binding(&self, key_code: i64) -> bool {
        self.bindings.iter().any(|b| b.enabled && b.trigger.kind == TriggerKind::OneShotModifier && b.trigger.key_code == key_code)
    }

    /// The chord this key completes; the one that asks for the most sides wins, then the first.
    fn chord_binding(&self, key_code: i64, event_flags: u64) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (index, binding) in self.bindings.iter().enumerate() {
            let trigger = &binding.trigger;
            let fits =
                binding.enabled && trigger.kind == TriggerKind::KeyPress && trigger.key_code == key_code && holds(event_flags, trigger);
            if fits && best.is_none_or(|b| trigger.sides.len() > self.bindings[b].trigger.sides.len()) {
                best = Some(index);
            }
        }
        best
    }

    pub fn handle(&mut self, event: &KeyEvent) -> Verdict {
        if event.is_own {
            return Verdict::default();
        }
        let now = self.time_of(event);
        self.catch_up(event);
        match event.kind {
            EventKind::FlagsChanged => self.modifier_changed(event, now),
            EventKind::KeyDown => self.key_down(event, now),
            EventKind::KeyUp => self.key_up(event),
        }
    }

    /// Whether the flags of an event say that a modifier key is down. A modifier's own flag stays
    /// set while either of its keys is held; the bit of the key decides then. None when a synthesized
    /// event carries neither key's bit.
    fn is_down(modifier: Modifier, side: Side, event_flags: u64) -> Option<bool> {
        let sides = event_flags & flags::of_sides(modifier);
        match (event_flags & flags::of(modifier) != 0, sides != 0) {
            (false, _) => Some(false),
            (true, true) => Some(sides & flags::of_side(modifier, side) != 0),
            (true, false) => None,
        }
    }

    /// Every event says which modifiers are held, so a press or a release that went by unseen shows
    /// in the next one. A tap whose release was missed is no tap.
    fn catch_up(&mut self, event: &KeyEvent) {
        for (key_code, modifier, side) in MODIFIER_KEYS {
            let is_moving = event.kind == EventKind::FlagsChanged && event.key_code == key_code;
            let is_held = self.held.contains(&key_code);
            match Self::is_down(modifier, side, event.flags) {
                Some(true) if !is_moving && !is_held => self.held.push(key_code),
                Some(false) if !is_moving && is_held => {
                    self.held.retain(|k| *k != key_code);
                    self.epoch_at_press.retain(|(k, _)| *k != key_code);
                    self.taps.forget(key_code);
                }
                _ => {}
            }
        }
    }

    /// Records a modifier event and says whether it is a press.
    fn is_press(&mut self, key_code: i64, modifier: Modifier, side: Side, event_flags: u64) -> bool {
        let was_held = self.held.contains(&key_code);
        self.held.retain(|k| *k != key_code);
        // A key already held that goes down again was let go unseen.
        let is_press = Self::is_down(modifier, side, event_flags).unwrap_or(!was_held);
        if is_press {
            self.held.push(key_code);
        }
        is_press
    }

    fn modifier_changed(&mut self, event: &KeyEvent, now: f64) -> Verdict {
        let mut verdict = Verdict::default();
        let key_code = event.key_code;
        if key_code == CAPS_LOCK_KEY {
            verdict.caps_lock = self.caps_lock.observe(event.flags & flags::CAPS_LOCK != 0);
        }
        self.another_key(key_code, &mut verdict);
        let Some((modifier, side)) = modifier_key(key_code) else { return verdict };
        let is_press = self.is_press(key_code, modifier, side, event.flags);
        // Which keys are held stays current while recording, but nothing is recognised.
        if self.is_capturing {
            return verdict;
        }
        // The second tap came too late, whether or not the timer said so yet.
        if self.taps.pending() == Some(key_code) && now - self.pending_since > self.pending_window {
            verdict.fire(self.end_wait());
        }
        if is_press {
            self.epoch_at_press.retain(|(k, _)| *k != key_code);
            self.epoch_at_press.push((key_code, self.epoch));
            self.taps.modifier_down(key_code, now);
            // Pressed while another modifier is held: a chord, not a tap.
            if let Some(other) = self.held.iter().find(|k| **k != key_code) {
                self.taps.key_down(*other);
            }
            return verdict;
        }
        let epoch = self.epoch_at_press.iter().position(|(k, _)| *k == key_code).map(|i| self.epoch_at_press.remove(i).1);
        let has_double_tap = self.tap_binding(key_code, Gesture::DoubleTap).is_some();
        let outcome = self.taps.modifier_up(key_code, has_double_tap, now);
        if !self.has_tap_binding(key_code) {
            return verdict;
        }
        match outcome {
            TapOutcome::Tap(key) => {
                self.pending_epoch = None;
                self.deadline = None;
                let fired = self.tapped(key, Gesture::Tap, epoch, now);
                self.fire_now(fired, &mut verdict);
            }
            TapOutcome::DoubleTap(key) => {
                let epoch = if self.pending_epoch == epoch { epoch } else { None };
                self.pending_epoch = None;
                self.deadline = None;
                let fired = self.tapped(key, Gesture::DoubleTap, epoch, now);
                self.fire_now(fired, &mut verdict);
            }
            TapOutcome::Wait => {
                let has_single_tap = self.tap_binding(key_code, Gesture::Tap).is_some();
                if has_single_tap || has_double_tap {
                    self.pending_epoch = epoch;
                    self.pending_since = now;
                    self.pending_window = second_tap_window(has_single_tap);
                    self.deadline = Some(now + self.pending_window);
                    self.is_deadline_extended = false;
                    verdict.pressed_at = Some(now);
                }
            }
        }
        verdict
    }

    fn key_down(&mut self, event: &KeyEvent, now: f64) -> Verdict {
        let mut verdict = Verdict::default();
        let key_code = event.key_code;
        self.taps.key_down(key_code);
        if self.is_capturing {
            // A repeat may belong to a key pressed before recording began.
            self.swallowed.retain(|k| *k != key_code);
            return verdict;
        }
        self.another_key(key_code, &mut verdict);
        let Some(binding) = self.chord_binding(key_code, event.flags) else {
            // A repeat of a swallowed press stays swallowed though the modifiers changed since: its
            // release is swallowed, so the app would get a key that never comes up.
            if self.swallowed.contains(&key_code) && event.is_repeat {
                verdict.fate = Fate::Swallow;
            } else if self.auto_space.phase != Phase::Idle {
                let chord = event.flags & (flags::COMMAND | flags::CONTROL | flags::OPTION) != 0;
                if self.auto_space.key_down(event.typed, chord || event.is_repeat) {
                    verdict.fate = Fate::SpaceFirst;
                }
            }
            return verdict;
        };
        self.auto_space.cancel();
        // Holding the chord asks for one switch or one look at the indicator. A remapped key repeats
        // like the key it stands for.
        if !event.is_repeat || self.bindings[binding].action.kind == ActionType::SendKey {
            self.fire_now(Some(Fired { binding, epoch: Some(self.epoch), pressed_at: now }), &mut verdict);
        }
        verdict.fate = Fate::Swallow;
        // A repeat that is the first to match (the modifier came while the key was held) follows a
        // press the app received, so the app gets the release too.
        if !event.is_repeat && !self.swallowed.contains(&key_code) {
            self.swallowed.push(key_code);
        }
        verdict
    }

    fn key_up(&mut self, event: &KeyEvent) -> Verdict {
        let mut verdict = Verdict::default();
        if let Some(index) = self.swallowed.iter().position(|k| *k == event.key_code) {
            self.swallowed.remove(index);
            verdict.fate = Fate::Swallow;
        }
        verdict
    }
}

/// How a remapped key is posted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostedKey {
    pub key_code: i64,
    pub flags: u64,
    /// The events carry CmdIME's own mark, which the arbiter lets through untouched: two keys that
    /// stand for each other do not go round, and no remap sets off another trigger.
    pub is_marked: bool,
}

/// The key a binding posts, none when it posts nothing.
pub fn posted_key(binding: &Binding) -> Option<PostedKey> {
    let output = binding.action.output.as_ref().filter(|_| binding.action.kind == ActionType::SendKey)?;
    (output.kind == TriggerKind::KeyPress).then(|| PostedKey { key_code: output.key_code, flags: output_flags(output), is_marked: true })
}
