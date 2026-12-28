//! Noticing that Windows has removed the keyboard hook. It says nothing when it does, so two observers are compared: the
//! hook, and one that needs no hook. A window with more rights hides its keys from the hook by design, so it matters which
//! window a key was for. Of keys and of windows this hears late, and of one kind later than of the other. So both are kept
//! with the time when they came, and held against each other again at every look. Times are the milliseconds that Windows is
//! running.

/// For so long the hook may see nothing although a key came.
const PATIENCE: u64 = 1_000;
/// And for so long after the key itself, however late somebody told of it. With the time to the next look that is two seconds.
const AT_THE_LATEST: u64 = 1_750;
/// So far apart the two may have the same key. A hook that missed only this much is found at the next key, and until
/// that comes there is nothing to switch.
const SAME: u64 = 200;
/// For so long after the first look at a key it may still be told which window it was for.
const LATE: u64 = 5_000;
/// So many of each are kept, which is far more than anybody types or brings to the front in that time.
const KEYS: usize = 512;
const FRONTS: usize = 64;

/// A key that the hook has not seen as far as is known.
#[derive(Debug)]
struct Key {
    at: u64,
    /// When it was first held against the hook. From then on it is waited for what is still to be told.
    looked_at: Option<u64>,
}

/// What was in front at that time.
#[derive(Debug)]
struct Front {
    at: u64,
    has_more_rights: bool,
    /// It came at that very time, and was not only found there.
    has_come: bool,
}

#[derive(Debug, Default)]
pub struct Watchdog {
    keys: Vec<Key>,
    /// The last key there was no room for. It counts as missed: rather one new hook too many than one too few.
    too_many: u64,
    /// In the order of their times.
    fronts: Vec<Front>,
}

impl Watchdog {
    /// The other observer saw a key that came then.
    pub fn key(&mut self, at: u64) {
        if self.keys.len() < KEYS {
            self.keys.push(Key { at, looked_at: None });
        } else {
            self.too_many = at;
        }
    }

    /// Windows told that a window came to the front then.
    pub fn came(&mut self, at: u64, has_more_rights: bool) {
        self.front(Front { at, has_more_rights, has_come: true });
    }

    /// Somebody looked then, and this window was in front.
    pub fn was_there(&mut self, at: u64, has_more_rights: bool) {
        self.front(Front { at, has_more_rights, has_come: false });
    }

    fn front(&mut self, front: Front) {
        self.fronts.insert(self.fronts.partition_point(|known| known.at <= front.at), front);
        if self.fronts.len() > FRONTS {
            // A key from before the first one that is left counts as missed.
            self.fronts.remove(0);
        }
    }

    /// Whether the hook has to be installed again. It last saw a key at the time `hook`, by the same clock. One that still sees
    /// keys never has to: what it saw is later than every key that waits here.
    pub fn look(&mut self, now: u64, hook: u64) -> bool {
        self.keys.retain(|key| key.at > hook + SAME);
        let mut is_dead = self.too_many > hook + SAME;
        self.keys.retain_mut(|key| {
            let age = now - *key.looked_at.get_or_insert(now);
            let is_hidden = is_hidden(&self.fronts, key.at);
            is_dead |= !is_hidden && (age >= PATIENCE || now.saturating_sub(key.at) >= AT_THE_LATEST);
            !is_hidden || age < LATE
        });
        if is_dead {
            self.keys.clear();
            self.too_many = 0;
        }
        let needed = self.keys.first().map_or(now, |key| key.at).min(now.saturating_sub(LATE));
        let first = self.fronts.partition_point(|front| front.at < needed).saturating_sub(1);
        self.fronts.drain(..first);
        is_dead
    }
}

/// Whether a key was for a window with more rights, as far as is known by now. In doubt it was not: in the same step of the
/// clock as such a window came or left, or when nobody told when it left.
fn is_hidden(fronts: &[Front], at: u64) -> bool {
    let (before, since) = fronts.split_at(fronts.partition_point(|front| front.at < at));
    let (then, after) = since.split_at(since.partition_point(|front| front.at == at));
    let mut next = after.iter().take_while(|front| front.at == after[0].at);
    before.last().is_some_and(|front| front.has_more_rights)
        && then.iter().all(|front| front.has_more_rights)
        && next.any(|front| front.has_more_rights || front.has_come)
}
