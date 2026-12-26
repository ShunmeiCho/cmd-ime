//! Noticing that Windows has removed the keyboard hook. It says nothing when it does, so two observers are compared: the
//! hook, and one that needs no hook. Each says when it last saw a key, in the milliseconds that Windows is running.

/// For so many seconds the hook may be behind.
const PATIENCE: f64 = 1.0;
/// So much later the other observer may have the same key. It gets it after the hook, and the clock goes in steps of
/// 16 ms. A press and its release are further apart than that.
const SAME: u64 = 40;

#[derive(Debug, Default)]
pub struct Watchdog {
    /// Nothing the other observer saw up to then is held against the hook.
    excused: u64,
    missing_since: Option<f64>,
}

impl Watchdog {
    /// A window with more rights hides its keys from the hook by design. This is said while it is in front, and once
    /// more when it leaves.
    pub fn excuse(&mut self, until: u64) {
        self.excused = until;
    }

    /// Whether the hook has to be installed again.
    pub fn look(&mut self, now: f64, hook: u64, observer: u64) -> bool {
        if observer <= hook + SAME || observer <= self.excused {
            self.missing_since = None;
            return false;
        }
        let is_dead = now - *self.missing_since.get_or_insert(now) >= PATIENCE;
        if is_dead {
            *self = Watchdog { excused: observer, missing_since: None };
        }
        is_dead
    }
}
