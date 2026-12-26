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

/// Which modifier keys are down, and the events the core gets from that.
#[derive(Debug, Default)]
pub struct Keyboard {
    held: Vec<i64>,
}

impl Keyboard {
    /// The keys that are down now, when presses and releases may have gone by unseen.
    pub fn set_held(&mut self, held: Vec<i64>) {
        self.held = held;
    }

    /// Takes a key that Windows does not say is down for let go. The core learns of it from the flags of the next event.
    pub fn forget_released(&mut self, really_held: impl FnOnce() -> Vec<i64>) {
        if !self.held.is_empty() {
            let really = really_held();
            self.held.retain(|held| really.contains(held));
        }
    }

    /// None for the press of a key that is down already. Windows repeats it while a modifier is held, and to
    /// the core it would be a new press: holding Ctrl for three seconds would then end in a tap.
    pub fn event(&mut self, key: Key, is_down: bool, happened_at: f64, arrived_at: f64) -> Option<KeyEvent> {
        let (kind, key_code) = match key {
            Key::Modifier(code) => {
                if is_down && self.held.contains(&code) {
                    return None;
                }
                self.held.retain(|held| *held != code);
                if is_down {
                    self.held.push(code);
                }
                (EventKind::FlagsChanged, code)
            }
            Key::Another if is_down => (EventKind::KeyDown, ANOTHER_KEY),
            Key::Another => (EventKind::KeyUp, ANOTHER_KEY),
        };
        let held = self.held.iter().filter_map(|code| gesture::modifier_key(*code));
        let flags = held.fold(0, |bits, (key, side)| bits | flags::of(key) | flags::of_side(key, side));
        let (is_repeat, is_own, typed) = (false, false, None);
        Some(KeyEvent { kind, key_code, flags, is_repeat, is_own, typed, happened_at, arrived_at })
    }
}
