//! The way from the hook to the worker: a queue of fixed size that never waits and never allocates.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::keys::Key;

/// More keys than anybody types while the worker is held up for seconds.
const PLACES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Key { key: Key, is_down: bool },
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
}

impl Queue {
    #[expect(clippy::new_without_default, reason = "it is made once, as a static")]
    pub const fn new() -> Queue {
        Queue {
            places: [const { AtomicU64::new(0) }; PLACES],
            written: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            has_missed: AtomicBool::new(false),
        }
    }

    /// Without room it is dropped, and counts as missed.
    pub fn put(&self, seen: Seen, happened_at: u64) {
        let written = self.written.load(Ordering::Relaxed);
        if written.wrapping_sub(self.read.load(Ordering::Acquire)) == PLACES {
            return self.miss();
        }
        self.places[written % PLACES].store(happened_at << 8 | u64::from(packed(seen)), Ordering::Relaxed);
        self.written.store(written.wrapping_add(1), Ordering::Release);
    }

    /// Something may have gone by unseen.
    pub fn miss(&self) {
        self.has_missed.store(true, Ordering::Release);
    }

    /// What was missed may belong anywhere among what still waits here, so all of that is thrown away: a tap that was
    /// begun before must not end after it, and one tap too few does no harm.
    pub fn take(&self) -> Option<Next> {
        if self.has_missed.swap(false, Ordering::AcqRel) {
            self.read.store(self.written.load(Ordering::Acquire), Ordering::Release);
            return Some(Next::Missed);
        }
        let read = self.read.load(Ordering::Relaxed);
        if read == self.written.load(Ordering::Acquire) {
            return None;
        }
        let place = self.places[read % PLACES].load(Ordering::Relaxed);
        self.read.store(read.wrapping_add(1), Ordering::Release);
        Some(Next::Seen(unpacked(place as u8), place >> 8))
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

const CLICK: u8 = 0xfe;
const SCROLL: u8 = 0xff;

/// Two bits of a byte say what happened to a key; the codes of the modifiers are below 64.
fn packed(seen: Seen) -> u8 {
    match seen {
        Seen::Click => CLICK,
        Seen::Scroll => SCROLL,
        Seen::Key { key, is_down } => {
            let code = if let Key::Modifier(code) = key { code as u8 } else { 0 };
            code | u8::from(is_down) << 6
        }
    }
}

fn unpacked(byte: u8) -> Seen {
    match byte {
        CLICK => Seen::Click,
        SCROLL => Seen::Scroll,
        _ => {
            let code = byte & 0x3f;
            let key = if code == 0 { Key::Another } else { Key::Modifier(i64::from(code)) };
            Seen::Key { key, is_down: byte & 0x40 != 0 }
        }
    }
}
