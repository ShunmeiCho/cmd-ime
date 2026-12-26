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

/// One writer, the hook thread, and one reader, the worker.
pub struct Queue {
    places: [AtomicU64; PLACES],
    written: AtomicUsize,
    read: AtomicUsize,
    is_overrun: AtomicBool,
}

impl Queue {
    #[expect(clippy::new_without_default, reason = "it is made once, as a static")]
    pub const fn new() -> Queue {
        Queue {
            places: [const { AtomicU64::new(0) }; PLACES],
            written: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            is_overrun: AtomicBool::new(false),
        }
    }

    /// What was seen and when it happened, in microseconds. Without room it is dropped, and the worker learns that from
    /// take_overrun.
    pub fn put(&self, seen: Seen, happened_at: u64) {
        let written = self.written.load(Ordering::Relaxed);
        if written.wrapping_sub(self.read.load(Ordering::Acquire)) == PLACES {
            self.is_overrun.store(true, Ordering::Release);
            return;
        }
        self.places[written % PLACES].store(happened_at << 8 | u64::from(packed(seen)), Ordering::Relaxed);
        self.written.store(written.wrapping_add(1), Ordering::Release);
    }

    pub fn take(&self) -> Option<(Seen, u64)> {
        let read = self.read.load(Ordering::Relaxed);
        if read == self.written.load(Ordering::Acquire) {
            return None;
        }
        let place = self.places[read % PLACES].load(Ordering::Relaxed);
        self.read.store(read.wrapping_add(1), Ordering::Release);
        Some((unpacked(place as u8), place >> 8))
    }

    /// Whether events were dropped since the last time this was asked.
    pub fn take_overrun(&self) -> bool {
        self.is_overrun.swap(false, Ordering::AcqRel)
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
