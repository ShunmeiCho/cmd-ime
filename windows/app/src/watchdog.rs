//! Noticing that Windows has removed the keyboard hook. It says nothing when it does, so two observers are compared: the
//! hook, and one that needs no hook. Each says when it last saw a key, in the milliseconds that Windows is running.

/// For so many seconds the hook may see nothing although a key came.
const PATIENCE: f64 = 1.0;
/// So far apart the two may have the same key. A hook that missed only this much is found at the next key, and until
/// that comes there is nothing to switch.
const SAME: u64 = 200;

#[derive(Debug, Default)]
pub struct Watchdog {
    /// Nothing the other observer saw up to then is held against the hook.
    excused: u64,
    /// When the hook last saw a key, as of the look before.
    hook: u64,
    missing_since: Option<f64>,
}

impl Watchdog {
    /// A window with more rights hides its keys from the hook by design. This is said while it is in front, and once
    /// more when it leaves. What was found to be missing before it came stays missing until the hook sees a key.
    pub fn excuse(&mut self, until: u64) {
        self.excused = until;
    }

    /// Whether the hook has to be installed again. One that still sees keys never has.
    pub fn look(&mut self, now: f64, hook: u64, observer: u64) -> bool {
        if std::mem::replace(&mut self.hook, hook) != hook {
            self.missing_since = None;
        }
        let is_excused = observer <= self.excused && self.missing_since.is_none();
        if observer <= hook + SAME || is_excused {
            self.missing_since = None;
            return false;
        }
        let is_dead = now - *self.missing_since.get_or_insert(now) >= PATIENCE;
        if is_dead {
            self.excused = observer;
            self.missing_since = None;
        }
        is_dead
    }
}
