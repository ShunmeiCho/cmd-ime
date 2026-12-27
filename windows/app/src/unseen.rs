//! Whether input went by unseen while a Ctrl key was held. A key that another program keeps for itself before the hook of this
//! one is told leaves a single trace: Windows still notes when the last input came. So that time is looked at again and again
//! while Ctrl is down, and one that none of the hooks was told of belongs to a key somebody else took.
//!
//! The time goes in steps of about 16 ms, and Windows does not promise that it only grows. So times are held against each
//! other as they are, and never by which is later: two inputs in one step cannot be told apart, and a time from before that
//! comes back is nothing new.

use crate::keys::{Held, Key, LEFT_CTRL, RIGHT_CTRL};
use crate::queue::{Queue, Seen};

/// Of so many inputs the times are kept. Windows notes a movement of the mouse only when the hooks are through with it, so
/// what it says can be one behind what they were told.
const SEEN: usize = 8;
/// So many times that nobody was told of are kept apart. A key can be noted before its own hook is called, but only one.
const OPEN: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct Unseen {
    /// Whether a Ctrl key is down and the hook for the mouse in place.
    is_on: bool,
    /// Nothing was looked at yet since then.
    is_first: bool,
    seen: [u32; SEEN],
    next: usize,
    open: [Option<u32>; OPEN],
}

impl Unseen {
    #[expect(clippy::new_without_default, reason = "it is made once, as a static")]
    pub const fn new() -> Unseen {
        Unseen { is_on: false, is_first: false, seen: [0; SEEN], next: 0, open: [None; OPEN] }
    }

    /// A Ctrl key is down, and from now on the hooks are told of the mouse as well.
    pub fn begin(&mut self) {
        self.is_on = true;
        self.is_first = true;
    }

    /// No Ctrl key is down any more, or what was begun does not count anyway.
    pub fn end(&mut self) {
        self.is_on = false;
        self.open = [None; OPEN];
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

    /// The hook for the mouse was told of something, also of a mere movement.
    pub fn pointer(&mut self, time: u32) {
        self.note(time);
    }

    /// The hook was told of a key, which goes to the worker. When a Ctrl key comes up and something is left that nobody was
    /// told of, the worker hears first that something was missed. Whether that was so.
    pub fn key(&mut self, queue: &Queue, key: Key, is_down: bool, before: Held, time: u32, happened_at: u64) -> bool {
        self.note(time);
        let is_release = !is_down && matches!(key, Key::Modifier(LEFT_CTRL | RIGHT_CTRL));
        // Windows calls the hooks for one key after the other, so whatever came before this one is through with them.
        let is_missed = is_release && self.open.iter().any(Option::is_some);
        if is_missed {
            queue.miss();
        }
        queue.put(Seen::Key { key, is_down, before }, happened_at);
        if is_release && !before.after(key, is_down).has_ctrl() {
            self.end();
        }
        is_missed
    }

    fn note(&mut self, time: u32) {
        for place in &mut self.open {
            place.take_if(|open| *open == time);
        }
        self.seen[self.next % SEEN] = time;
        self.next = self.next.wrapping_add(1);
    }
}
