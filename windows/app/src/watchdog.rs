//! Noticing that Windows has removed the keyboard hook. It says nothing when it does, so two counts are compared:
//! the keys the hook saw, and those a second observer without a hook saw.

/// Keys that only the second observer has seen for this long are no matter of who came first.
const PATIENCE: f64 = 1.0;

#[derive(Debug, Default)]
pub struct Watchdog {
    hook: u64,
    observer: u64,
    missing_since: Option<f64>,
}

impl Watchdog {
    /// Whether the hook has to be installed again. A window with more rights in front hides its keys from the hook
    /// by design, and is_blind says so.
    pub fn look(&mut self, now: f64, hook: u64, observer: u64, is_blind: bool) -> bool {
        if hook != self.hook || observer == self.observer || is_blind {
            // Keys the observer has counted before the hook did are not held against it.
            *self = Watchdog { hook, observer, missing_since: None };
            return false;
        }
        let is_dead = now - *self.missing_since.get_or_insert(now) >= PATIENCE;
        if is_dead {
            *self = Watchdog { hook, observer, missing_since: None };
        }
        is_dead
    }
}
