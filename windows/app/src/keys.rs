//! The keys of Windows in the words of the core.

use cmdime_core::gesture::{self, EventKind, KeyEvent, flags};

/// Every modifier key the core knows and Windows has: its virtual key, the code of the core, and its name on
/// Windows keyboards. Fn is missing because it never reaches Windows as a key.
pub const MODIFIER_KEYS: [(u16, i64, &str); 9] = [
    (0xa2, LEFT_CTRL, "left Ctrl"),
    (0xa3, RIGHT_CTRL, "right Ctrl"),
    (0xa0, 56, "left Shift"),
    (0xa1, 60, "right Shift"),
    (0xa4, 58, "left Alt"),
    (0xa5, 61, "right Alt"),
    (0x5b, 55, "left Win"),
    (0x5c, 54, "right Win"),
    (0x14, gesture::CAPS_LOCK_KEY, "Caps Lock"),
];

pub const LEFT_CTRL: i64 = 59;
pub const RIGHT_CTRL: i64 = 62;

/// What every other key is to the core: no code of its own is -1.
const ANOTHER_KEY: i64 = -1;

pub fn code_of(virtual_key: u16) -> Option<i64> {
    MODIFIER_KEYS.iter().find(|(key, _, _)| *key == virtual_key).map(|(_, code, _)| *code)
}

pub fn virtual_key_of(code: i64) -> Option<u16> {
    MODIFIER_KEYS.iter().find(|(_, known, _)| *known == code).map(|(key, _, _)| *key)
}

pub fn name_of(code: i64) -> Option<&'static str> {
    MODIFIER_KEYS.iter().find(|(_, known, _)| *known == code).map(|(_, _, name)| *name)
}

/// All the program ever learns about a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A modifier that is held, by the code of the core. Caps Lock is none: it is on or off.
    Modifier(i64),
    Another,
}

impl Key {
    /// The hook thread asks this for every key, so it only looks into the table.
    pub fn of(virtual_key: u16) -> Key {
        match code_of(virtual_key) {
            Some(code) if code != gesture::CAPS_LOCK_KEY => Key::Modifier(code),
            _ => Key::Another,
        }
    }
}

/// Modifier keys that are held, one bit for each in the order of the table. Caps Lock, its last one, is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held(pub u8);

impl Held {
    /// Those of these keys for which this says so.
    pub fn ask(is_down: impl Fn(u16) -> bool) -> Held {
        let keys = MODIFIER_KEYS.iter().filter(|(key, _, _)| is_down(*key));
        Held(keys.fold(0, |bits, (_, code, _)| bits | bit(*code)))
    }

    pub fn has(self, code: i64) -> bool {
        self.0 & bit(code) != 0
    }

    pub fn has_ctrl(self) -> bool {
        self.has(LEFT_CTRL) || self.has(RIGHT_CTRL)
    }

    /// What is held once this has happened to the key.
    pub fn after(self, key: Key, is_down: bool) -> Held {
        match key {
            Key::Modifier(code) if is_down => Held(self.0 | bit(code)),
            Key::Modifier(code) => Held(self.0 & !bit(code)),
            Key::Another => self,
        }
    }
}

fn bit(code: i64) -> u8 {
    let place = MODIFIER_KEYS.iter().position(|(_, known, _)| *known == code);
    // Caps Lock has the ninth place, and none in a byte.
    place.map_or(0, |place| (1_u32 << place) as u8)
}

/// The settings of Windows offer about 250 ms to a second before a key that is held is repeated. The real delay depends on the
/// keyboard, and the filter keys allow a much longer one, so these two are chosen close to that and are no bounds.
/// In microseconds.
const NO_REPEAT_BEFORE: u64 = 200_000;
const NO_REPEAT_AFTER: u64 = 1_100_000;

#[derive(Clone, Copy, Debug)]
struct Down {
    at: u64,
    /// It went down again without coming up, and Windows did not call it held: another program keeps it for itself.
    is_kept: bool,
}

/// The two Ctrl keys, as long as they went down and were not seen to come up. Windows says of every key what is held, but
/// not of one that a program after this one keeps for itself: that one is repeated like a new press every time, and the
/// program may stop keeping it halfway. No repeat may begin a tap, or what came before it would be forgotten.
#[derive(Clone, Copy, Debug, Default)]
pub struct CtrlKeys {
    down: [Option<Down>; 2],
}

impl CtrlKeys {
    pub const NONE: CtrlKeys = CtrlKeys { down: [None; 2] };

    /// Whether this can belong to a tap. If not, nothing that has begun can either.
    pub fn allow(&mut self, key: Key, is_down: bool, before: Held, at: f64) -> bool {
        // The whole microseconds that the queue had. Between two times in seconds the same pause comes out longer or shorter
        // the later it is, and would end up on either side of a limit.
        let at = (at * 1e6).round() as u64;
        let since = |down: Down| at.saturating_sub(down.at);
        // One that was not repeated for longer than that is taken to have been let go where the hook does not see it. That
        // is only asked when a key comes, and at that very age it still counts as down.
        self.down = self.down.map(|down| down.filter(|down| since(*down) <= NO_REPEAT_AFTER));
        let (side, code) = match key {
            Key::Modifier(LEFT_CTRL) => (0, LEFT_CTRL),
            Key::Modifier(RIGHT_CTRL) => (1, RIGHT_CTRL),
            _ => return true,
        };
        let is_held = before.has(code);
        let known = self.down[side].take();
        if !is_down {
            // Kept to the end: how long it was down is not known.
            return is_held;
        }
        self.down[side] = if is_held { known } else { Some(Down { at, is_kept: known.is_some() }) };
        let is_repeat = known.is_some_and(|down| !is_held || since(down) < NO_REPEAT_BEFORE);
        !is_repeat && self.down[1 - side].is_none()
    }

    /// Keys went by unseen. One that another program keeps is not let go because of that.
    pub fn missed(&mut self) {
        self.down = self.down.map(|down| down.filter(|down| down.is_kept));
    }
}

/// The event the core gets, and `before` is what was held before this key. It comes from Windows with every key, so
/// nothing that went by unseen can leave a key behind that counts as held. None for a press that Windows repeats because
/// the key is held: to the core it would be a new press, and holding Ctrl for three seconds would then end in a tap.
pub fn event(key: Key, is_down: bool, before: Held, happened_at: f64, now: f64) -> Option<KeyEvent> {
    let (kind, key_code) = match key {
        Key::Modifier(code) if is_down && before.has(code) => return None,
        Key::Modifier(code) => (EventKind::FlagsChanged, code),
        Key::Another if is_down => (EventKind::KeyDown, ANOTHER_KEY),
        Key::Another => (EventKind::KeyUp, ANOTHER_KEY),
    };
    let after = before.after(key, is_down);
    let held = MODIFIER_KEYS.iter().filter(|(_, code, _)| after.has(*code));
    let flags = held.filter_map(|(_, code, _)| gesture::modifier_key(*code));
    let flags = flags.fold(0, |bits, (key, side)| bits | flags::of(key) | flags::of_side(key, side));
    let (is_repeat, is_own, typed) = (false, false, None);
    Some(KeyEvent { kind, key_code, flags, is_repeat, is_own, typed, happened_at, arrived_at: now })
}
