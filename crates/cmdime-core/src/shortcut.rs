//! Shortcut text to trigger, as typed on the command line.

use crate::model::{KeyTrigger, Modifier, Side, Sides};
use crate::text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutError {
    Empty,
    UnknownKey(String),
    MissingKey(String),
    DuplicateModifier(String),
}

/// Modifier keys that can be tapped on their own. Caps Lock is not one: its latch would be flipped.
pub const ONE_SHOT_NAMES: &[(&str, i64, &str)] = &[
    ("left-command", 55, "left-command"),
    ("left-cmd", 55, "left-command"),
    ("lcommand", 55, "left-command"),
    ("lcmd", 55, "left-command"),
    ("right-command", 54, "right-command"),
    ("right-cmd", 54, "right-command"),
    ("rcommand", 54, "right-command"),
    ("rcmd", 54, "right-command"),
    ("left-option", 58, "left-option"),
    ("left-alt", 58, "left-option"),
    ("loption", 58, "left-option"),
    ("lalt", 58, "left-option"),
    ("right-option", 61, "right-option"),
    ("right-alt", 61, "right-option"),
    ("roption", 61, "right-option"),
    ("ralt", 61, "right-option"),
    ("left-control", 59, "left-control"),
    ("left-ctrl", 59, "left-control"),
    ("right-control", 62, "right-control"),
    ("right-ctrl", 62, "right-control"),
    ("left-shift", 56, "left-shift"),
    ("lshift", 56, "left-shift"),
    ("right-shift", 60, "right-shift"),
    ("rshift", 60, "right-shift"),
];

/// The modifier key with this macOS key code, as a trigger.
pub fn one_shot_for(key_code: i64) -> Option<KeyTrigger> {
    ONE_SHOT_NAMES.iter().find(|(_, code, _)| *code == key_code).map(|(_, code, name)| KeyTrigger::one_shot(*code, *name))
}

pub const MODIFIER_NAMES: &[(&str, Modifier)] = &[
    ("command", Modifier::Command),
    ("cmd", Modifier::Command),
    ("meta", Modifier::Command),
    ("option", Modifier::Option),
    ("opt", Modifier::Option),
    ("alt", Modifier::Option),
    ("control", Modifier::Control),
    ("ctrl", Modifier::Control),
    ("ctl", Modifier::Control),
    ("shift", Modifier::Shift),
    ("fn", Modifier::Fn),
    ("caps-lock", Modifier::CapsLock),
    ("capslock", Modifier::CapsLock),
];

/// Key names with their macOS virtual key codes; an alias names the key it stands for.
pub const KEY_NAMES: &[(&str, i64, &str)] = &[
    ("a", 0, "a"),
    ("s", 1, "s"),
    ("d", 2, "d"),
    ("f", 3, "f"),
    ("h", 4, "h"),
    ("g", 5, "g"),
    ("z", 6, "z"),
    ("x", 7, "x"),
    ("c", 8, "c"),
    ("v", 9, "v"),
    ("b", 11, "b"),
    ("q", 12, "q"),
    ("w", 13, "w"),
    ("e", 14, "e"),
    ("r", 15, "r"),
    ("y", 16, "y"),
    ("t", 17, "t"),
    ("1", 18, "1"),
    ("2", 19, "2"),
    ("3", 20, "3"),
    ("4", 21, "4"),
    ("6", 22, "6"),
    ("5", 23, "5"),
    ("=", 24, "="),
    ("9", 25, "9"),
    ("7", 26, "7"),
    ("-", 27, "-"),
    ("8", 28, "8"),
    ("0", 29, "0"),
    ("]", 30, "]"),
    ("o", 31, "o"),
    ("u", 32, "u"),
    ("[", 33, "["),
    ("i", 34, "i"),
    ("p", 35, "p"),
    ("return", 36, "return"),
    ("enter", 36, "return"),
    ("l", 37, "l"),
    ("j", 38, "j"),
    ("'", 39, "'"),
    ("k", 40, "k"),
    (";", 41, ";"),
    ("\\", 42, "\\"),
    (",", 43, ","),
    ("/", 44, "/"),
    ("n", 45, "n"),
    ("m", 46, "m"),
    (".", 47, "."),
    ("tab", 48, "tab"),
    ("space", 49, "space"),
    ("\x60", 50, "\x60"),
    ("delete", 51, "delete"),
    ("backspace", 51, "delete"),
    ("escape", 53, "escape"),
    ("esc", 53, "escape"),
    ("left", 123, "left"),
    ("arrow-left", 123, "left"),
    ("right", 124, "right"),
    ("arrow-right", 124, "right"),
    ("down", 125, "down"),
    ("arrow-down", 125, "down"),
    ("up", 126, "up"),
    ("arrow-up", 126, "up"),
    ("f1", 122, "f1"),
    ("f2", 120, "f2"),
    ("f3", 99, "f3"),
    ("f4", 118, "f4"),
    ("f5", 96, "f5"),
    ("f6", 97, "f6"),
    ("f7", 98, "f7"),
    ("f8", 100, "f8"),
    ("f9", 101, "f9"),
    ("f10", 109, "f10"),
    ("f11", 103, "f11"),
    ("f12", 111, "f12"),
];

fn plain(value: &str) -> String {
    text::lower(text::trim(value))
        .replace(' ', "")
        .replace('_', "-")
        .replace('⌘', "command")
        .replace('⌥', "option")
        .replace('⌃', "control")
        .replace('⇧', "shift")
        .replace('⇪', "caps-lock")
}

fn one_shot(name: &str) -> Option<KeyTrigger> {
    ONE_SHOT_NAMES.iter().find(|(alias, _, _)| *alias == name).map(|(_, code, name)| KeyTrigger::one_shot(*code, *name))
}

fn modifier(name: &str) -> Option<Modifier> {
    MODIFIER_NAMES.iter().find(|(alias, _)| *alias == name).map(|(_, m)| *m)
}

pub fn parse(raw: &str) -> Result<KeyTrigger, ShortcutError> {
    let trimmed = text::trim(raw);
    if trimmed.is_empty() {
        return Err(ShortcutError::Empty);
    }
    let compact = plain(trimmed);
    if let Some(trigger) = compact.strip_prefix("double-").and_then(one_shot) {
        return Ok(trigger.double_tap());
    }
    if let Some(trigger) = one_shot(&compact) {
        return Ok(trigger);
    }
    let parts: Vec<String> = trimmed.split('+').filter(|p| !p.is_empty()).map(plain).filter(|p| !p.is_empty()).collect();
    let Some((key, chord)) = parts.split_last() else { return Err(ShortcutError::Empty) };
    if chord.is_empty() && modifier(key).is_some() {
        return Err(ShortcutError::MissingKey(trimmed.to_owned()));
    }
    let mut modifiers: Vec<Modifier> = Vec::new();
    let mut sides = Sides::new();
    for token in chord {
        let (side, alias) = if let Some(rest) = token.strip_prefix("left-") {
            (Some(Side::Left), rest)
        } else if let Some(rest) = token.strip_prefix("right-") {
            (Some(Side::Right), rest)
        } else {
            (None, token.as_str())
        };
        let found = modifier(alias).filter(|m| side.is_none() || !m.is_latching());
        let Some(found) = found else { return Err(ShortcutError::UnknownKey(token.clone())) };
        if modifiers.contains(&found) {
            return Err(ShortcutError::DuplicateModifier(token.clone()));
        }
        modifiers.push(found);
        if let Some(side) = side {
            sides.insert(found, side);
        }
    }
    let known = KEY_NAMES.iter().find(|(alias, _, _)| alias == key);
    let Some((_, code, name)) = known else { return Err(ShortcutError::UnknownKey(key.clone())) };
    Ok(KeyTrigger::key_press(*code, *name, &modifiers).requiring_sides(sides))
}
