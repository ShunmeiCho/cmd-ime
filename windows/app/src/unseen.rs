//! Whether input went by unseen while a Ctrl key was held. A key that another program keeps for itself before the hook of this
//! one is told leaves a single trace: Windows still notes when the last input came. So that time is looked at again and again
//! while Ctrl is down, and one that none of the hooks was told of belongs to a key somebody else took.
//!
//! The time goes in steps of about 16 ms, and Windows does not promise that it only grows. So times are held against each
//! other as they are, and never by which is later: two inputs in one step cannot be told apart, and a time from before that
//! comes back is nothing new.

use cmdime_core::gesture::MAXIMUM_TAP_HOLD;

use crate::keys::{CtrlKeys, Held, Key, LEFT_CTRL, RIGHT_CTRL};
use crate::queue::{Queue, Seen};

/// Of so many inputs the times are kept. Windows notes a movement of the mouse only when the hooks are through with it, so
/// what it says can be one behind what they were told.
const SEEN: usize = 8;
/// So many times that nobody was told of are kept apart. A key can be noted before its own hook is called, but only one.
const OPEN: usize = 4;
/// Held for longer than that, in microseconds, Ctrl is no tap whatever else happened.
const LONGEST: u64 = (MAXIMUM_TAP_HOLD * 1e6) as u64;
/// It is looked for so much longer, because the last look comes some time after the key that it is for.
const LOOK_LONGER: u64 = 50_000;

/// What the hook is told of a key.
#[derive(Clone, Copy, Debug)]
pub struct Told {
    pub key: Key,
    pub is_down: bool,
    /// What Windows calls held before it.
    pub before: Held,
    /// The time it brings, by the clock of Windows.
    pub time: u32,
    /// By the clock of this program, in microseconds.
    pub happened_at: u64,
    /// Whether this program takes a Ctrl key to be down. Any thread may say that it does not any more.
    pub is_followed: bool,
    /// Whether it does not because something may have gone by unseen, and no Ctrl key went down or up since.
    pub has_missed: bool,
    /// Whether a program sent it, with whatever rights that has. Everything else counts as pressed by hand.
    pub is_sent: bool,
}

/// Why the release of a Ctrl key ends no tap although nothing else says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spoilt {
    /// Input came that no hook was told of.
    Unseen,
    /// A hand pressed it and a program let go of it, or the other way round, and nothing but that is against a tap.
    Halved,
}

#[derive(Clone, Copy, Debug)]
pub struct Unseen {
    /// Whether a Ctrl key is down and the hook for the mouse in place.
    is_on: bool,
    /// The only place that knows of the Ctrl keys that another program keeps. Every key comes by here, in the order in which it
    /// happened, and what is found goes with the key to the worker: whatever is lost on the way, it is not that.
    ctrl: CtrlKeys,
    /// Until when what was pressed last can be a tap, by the clock of the program.
    until: u64,
    /// Whether a program pressed the Ctrl key that a tap can come of, by the press that began the hold. The repeats of a key
    /// that a program let go of and pressed again come from the keyboard, so they do not count.
    is_sent: bool,
    /// Nothing was looked at yet since then.
    is_first: bool,
    seen: [u32; SEEN],
    next: usize,
    open: [Option<u32>; OPEN],
}

impl Unseen {
    #[expect(clippy::new_without_default, reason = "it is made once, as a static")]
    pub const fn new() -> Unseen {
        Unseen {
            is_on: false,
            ctrl: CtrlKeys::NONE,
            until: 0,
            is_sent: false,
            is_first: false,
            seen: [0; SEEN],
            next: 0,
            open: [None; OPEN],
        }
    }

    /// A Ctrl key is down, and from now on the hooks are told of the mouse as well. May be said twice of one press.
    pub fn begin(&mut self) {
        self.is_first |= !self.is_on;
        self.is_on = true;
    }

    /// No Ctrl key is down any more, or what was begun does not count anyway.
    pub fn end(&mut self) {
        self.is_on = false;
        self.until = 0;
        self.open = [None; OPEN];
    }

    /// Whether to look now. Not for as long as Ctrl is down, but only for as long as a tap can come of it: the release may go to
    /// a window with more rights, or to a program that keeps it, and then nobody tells that Ctrl is up.
    pub fn is_wanted(&self, now: u64) -> bool {
        self.is_on && now <= self.until.saturating_add(LOOK_LONGER)
    }

    /// What Windows says of the last input now. Never asked in a callback: there it is the time of that very key already.
    pub fn look(&mut self, last_input: u32) {
        if !self.is_on {
            return;
        }
        if std::mem::replace(&mut self.is_first, false) {
            // The mouse may have moved before its hook was there, and nobody was told.
            return self.note(last_input);
        }
        if self.seen.contains(&last_input) || self.open.contains(&Some(last_input)) {
            return;
        }
        // When there is no room, enough went by already.
        if let Some(place) = self.open.iter_mut().find(|place| place.is_none()) {
            *place = Some(last_input);
        }
    }

    /// The hook for the mouse was told of something. A mere movement leaves the tap alone, a click or the wheel does not.
    pub fn pointer(&mut self, time: u32, is_movement: bool) {
        self.note(time);
        if !is_movement {
            self.until = 0;
        }
    }

    /// The hook was told of a key, which goes to the worker with the word whether it can belong to a tap. The release of a Ctrl
    /// key cannot when something is left that nobody was told of. Nor can it when one half of a hold comes from a hand
    /// and the other from a program: one that keeps a key and sends others in its place lets go of Ctrl for them and presses
    /// it again, and neither the hold before that nor the one after it is a tap. What of this was so.
    pub fn key(&mut self, queue: &Queue, told: Told) -> Option<Spoilt> {
        let Told { key, is_down, before, time, happened_at, is_followed, has_missed, is_sent } = told;
        let is_release = !is_down && matches!(key, Key::Modifier(LEFT_CTRL | RIGHT_CTRL));
        if has_missed {
            self.ctrl.missed();
        }
        self.note(time);
        // What was begun may have ended elsewhere, and neither this thread nor the worker has come to that yet: a press still
        // begins anew, and a release ends nothing.
        let is_allowed = self.ctrl.allow(key, is_down, before, happened_at) && (is_followed || !is_release);
        match key {
            Key::Modifier(code @ (LEFT_CTRL | RIGHT_CTRL)) if is_down && is_allowed => {
                if !before.has(code) {
                    // With another modifier held it is no tap from the start.
                    let is_alone = before == Held::default();
                    self.until = if is_alone { happened_at.saturating_add(LONGEST) } else { 0 };
                    self.is_sent = is_sent;
                    // Nothing that came before it is part of this hold, not even the release of the one before that nobody
                    // told.
                    self.open = [None; OPEN];
                }
            }
            _ if is_down => self.until = 0,
            _ => {}
        }
        let is_halved = is_release && is_allowed && happened_at <= self.until && self.is_sent != is_sent;
        // Windows calls the hooks for one key after the other, so whatever came before this one is through with them.
        let is_unseen = is_release && self.open.iter().any(Option::is_some);
        let spoilt = if is_unseen { Some(Spoilt::Unseen) } else { is_halved.then_some(Spoilt::Halved) };
        queue.put(Seen::Key { key, is_down, before, is_allowed: is_allowed && spoilt.is_none() }, happened_at);
        if is_release && !before.after(key, is_down).has_ctrl() {
            self.end();
        }
        spoilt
    }

    fn note(&mut self, time: u32) {
        for place in &mut self.open {
            place.take_if(|open| *open == time);
        }
        self.seen[self.next % SEEN] = time;
        self.next = self.next.wrapping_add(1);
    }
}
