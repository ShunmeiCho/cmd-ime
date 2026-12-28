//! The way from the hook to the worker: a queue of fixed size that never waits and never allocates.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::keys::{Held, Key};

/// More keys than anybody types while the worker is held up for seconds.
const PLACES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// With what Windows says was held before it, and whether it can belong to a tap. If not, nothing that has begun can either.
    Key {
        key: Key,
        is_down: bool,
        before: Held,
        is_allowed: bool,
    },
    Click,
    Scroll,
}

/// What the worker gets from the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// What was seen, and when it happened, in microseconds.
    Seen(Seen, u64),
    /// Something may have gone by unseen, before everything that comes from now on.
    Missed,
}

/// One writer, the hook thread, and one reader, the worker. Every thread may say that something was missed.
pub struct Queue {
    places: [AtomicU64; PLACES],
    written: AtomicUsize,
    read: AtomicUsize,
    has_missed: AtomicBool,
    /// How many had been written when that was last said.
    missed_at: AtomicUsize,
}

impl Queue {
    #[expect(clippy::new_without_default, reason = "it is made once, as a static")]
    pub const fn new() -> Queue {
        Queue {
            places: [const { AtomicU64::new(0) }; PLACES],
            written: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            has_missed: AtomicBool::new(false),
            missed_at: AtomicUsize::new(0),
        }
    }

    /// Without room it is dropped, and counts as missed.
    pub fn put(&self, seen: Seen, happened_at: u64) {
        let written = self.written.load(Ordering::Relaxed);
        if written.wrapping_sub(self.read.load(Ordering::Acquire)) == PLACES {
            return self.miss();
        }
        self.places[written % PLACES].store(happened_at << 16 | u64::from(packed(seen)), Ordering::Relaxed);
        self.written.store(written.wrapping_add(1), Ordering::Release);
    }

    /// Something may have gone by unseen, before everything that is put here from now on.
    pub fn miss(&self) {
        self.missed_at.fetch_max(self.written.load(Ordering::Acquire), Ordering::AcqRel);
        self.has_missed.store(true, Ordering::Release);
    }

    /// What was missed may belong anywhere among what waited here when that was said, so all of that is thrown away: a tap
    /// that was begun before must not end after it, and one tap too few does no harm.
    pub fn take(&self) -> Option<Next> {
        // Read first. Whoever says that something was missed and then puts a key has done both when the key is seen here.
        let written = self.written.load(Ordering::Acquire);
        if self.has_missed.swap(false, Ordering::AcqRel) {
            self.read.fetch_max(self.missed_at.load(Ordering::Acquire), Ordering::AcqRel);
            return Some(Next::Missed);
        }
        let read = self.read.load(Ordering::Relaxed);
        if read == written {
            return None;
        }
        let place = self.places[read % PLACES].load(Ordering::Relaxed);
        self.read.store(read.wrapping_add(1), Ordering::Release);
        Some(Next::Seen(unpacked(place as u16), place >> 16))
    }
}

/// Windows waits 300 ms for a hook whose thread does not run, then leaves it out and tells nobody.
const LATE: u64 = 200_000;

/// When the hook thread last ran, in microseconds. It is made to run often while a Ctrl key is down, so a long pause then
/// means that another key may have gone by unseen.
pub struct Pace(AtomicU64);

impl Pace {
    #[expect(clippy::new_without_default, reason = "it is made once, as a static")]
    pub const fn new() -> Pace {
        Pace(AtomicU64::new(0))
    }

    /// The thread runs now. Whether it had not for so long that Windows may have left its hooks out.
    pub fn runs(&self, now: u64) -> bool {
        let before = self.0.load(Ordering::Relaxed);
        self.0.store(now, Ordering::Relaxed);
        now.saturating_sub(before) > LATE
    }
}

/// No modifier has these codes.
const CLICK: u16 = 1;
const SCROLL: u16 = 2;

/// One byte says what happened to which key, and the other what was held before; the codes of the modifiers are below 64.
fn packed(seen: Seen) -> u16 {
    match seen {
        Seen::Click => CLICK,
        Seen::Scroll => SCROLL,
        Seen::Key { key, is_down, before, is_allowed } => {
            let code = if let Key::Modifier(code) = key { code as u16 } else { 0 };
            u16::from(before.0) << 8 | u16::from(is_allowed) << 7 | u16::from(is_down) << 6 | code
        }
    }
}

fn unpacked(bits: u16) -> Seen {
    match bits {
        CLICK => Seen::Click,
        SCROLL => Seen::Scroll,
        _ => {
            let code = bits & 0x3f;
            let key = if code == 0 { Key::Another } else { Key::Modifier(i64::from(code)) };
            let (is_down, is_allowed) = (bits & 0x40 != 0, bits & 0x80 != 0);
            Seen::Key { key, is_down, before: Held((bits >> 8) as u8), is_allowed }
        }
    }
}
