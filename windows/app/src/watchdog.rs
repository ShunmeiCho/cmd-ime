//! Noticing that Windows has removed the keyboard hook. It says nothing when it does, so two observers are compared: the
//! hook, and one that needs no hook. Each says when it last saw a key, by the tick count of Windows in milliseconds.

/// For so many seconds the hook may be behind.
const PATIENCE: f64 = 1.0;
/// So many milliseconds lie at most between the times the two give for one key.
const SAME: i32 = 100;

#[derive(Debug, Default)]
pub struct Watchdog {
    /// The last key of the other observer that is not held against the hook, whatever comes.
    excused: Option<u32>,
    missing_since: Option<f64>,
}

impl Watchdog {
    /// Whether the hook has to be installed again. A window with more rights in front hides its keys from the hook
    /// by design, and is_blind says so.
    pub fn look(&mut self, now: f64, hook: u32, observer: Option<u32>, is_blind: bool) -> bool {
        if is_blind {
            self.excused = observer;
        }
        let is_later = observer.is_some_and(|last| last.wrapping_sub(hook) as i32 > SAME);
        if !is_later || observer == self.excused {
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
