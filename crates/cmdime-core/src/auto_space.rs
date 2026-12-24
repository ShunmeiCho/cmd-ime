//! Auto space (off by default): a half-width space at the boundary between Chinese and English that a
//! trigger switch creates.

use crate::json_choice;
use crate::model::InputSource;

json_choice! {
    /// Which side of the boundary the switch went to.
    pub enum Direction {
        /// Into a source that types Latin: the space goes after Chinese text.
        IntoLatin = "intoLatin",
        /// Into a Chinese input method: the space goes after English text or digits.
        IntoChinese = "intoChinese",
    }
}

json_choice! {
    /// What the character before the caret says about the boundary.
    pub enum Before {
        Han = "han",
        AsciiLetterOrDigit = "asciiLetterOrDigit",
        NoSpaceNeeded = "noSpaceNeeded",
        /// The start of the text, or nothing could be read.
        Unknown = "unknown",
    }
}

pub fn classify(before_caret: Option<&str>) -> Before {
    match before_caret.and_then(|t| t.chars().last()) {
        None => Before::Unknown,
        Some(c) if is_han(c) => Before::Han,
        Some(c) if c.is_ascii_alphanumeric() => Before::AsciiLetterOrDigit,
        Some(_) => Before::NoSpaceNeeded,
    }
}

/// CJK Unified Ideographs, extensions A to F, and the compatibility block.
fn is_han(c: char) -> bool {
    matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x20000..=0x2EBEF | 0xF900..=0xFAFF | 0x2F800..=0x2FA1F)
}

fn speaks(source: &InputSource, languages: &[&str]) -> bool {
    source
        .languages
        .iter()
        .any(|l| languages.iter().any(|code| l.strip_prefix(code).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))))
}

/// Which boundary a switch to this source creates; none for Japanese and Korean, whose typesetting
/// puts no space between their script and Latin text.
pub fn direction(target: &InputSource) -> Option<Direction> {
    if speaks(target, &["zh", "yue"]) {
        Some(Direction::IntoChinese)
    } else if speaks(target, &["ja", "ko"]) {
        None
    } else {
        Some(Direction::IntoLatin)
    }
}

/// The boundary a switch really crosses. Selecting the source already in front crosses nothing: the
/// character before the caret can then belong to a composition still open. Neither does a switch
/// from an unknown source.
pub fn crossing(previous: Option<&InputSource>, target: &InputSource) -> Option<Direction> {
    let to = direction(target)?;
    let previous = previous?;
    (previous.id != target.id && direction(previous) != Some(to)).then_some(to)
}

pub fn needs_space(to: Direction, before: Before) -> bool {
    match to {
        Direction::IntoLatin => before == Before::Han,
        Direction::IntoChinese => before == Before::AsciiLetterOrDigit,
    }
}

/// Whether the key typed next starts a word on the new side. Into Chinese only a letter does: a digit
/// is typed as a digit and needs no space after English.
pub fn qualifies(to: Direction, typed: Option<char>, has_command_control_or_option: bool) -> bool {
    let (Some(c), false) = (typed, has_command_control_or_option) else { return false };
    match to {
        Direction::IntoLatin => c.is_ascii_alphanumeric(),
        Direction::IntoChinese => c.is_ascii_alphabetic(),
    }
}

/// The one character a key types, none when it types nothing or more than one.
pub fn only_character(typed: &str) -> Option<char> {
    let mut characters = typed.chars();
    characters.next().filter(|_| characters.next().is_none())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    /// The character before the caret is still being read; a key typed now gets no space.
    Reading {
        generation: i64,
        direction: Direction,
    },
    SpaceBeforeNextKey(Direction),
}

/// One switch's worth of auto space: armed by a trigger switch, settled by the read, spent or dropped
/// by the first key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AutoSpace {
    pub phase: Phase,
    generation: i64,
}

impl AutoSpace {
    /// A trigger switch was confirmed. Returns the generation the read must report with.
    pub fn arm(&mut self, direction: Direction) -> i64 {
        self.generation = self.generation.wrapping_add(1);
        self.phase = Phase::Reading { generation: self.generation, direction };
        self.generation
    }

    /// The read finished. One from an older arming, or after the first key, is ignored.
    pub fn read(&mut self, before: Before, generation: i64) {
        if let Phase::Reading { generation: current, direction } = self.phase
            && current == generation
        {
            self.phase = if needs_space(direction, before) { Phase::SpaceBeforeNextKey(direction) } else { Phase::Idle };
        }
    }

    /// A key went down. True when a space goes in before it. Any key ends this switch's chance.
    pub fn key_down(&mut self, typed: Option<char>, has_command_control_or_option: bool) -> bool {
        match std::mem::take(&mut self.phase) {
            Phase::SpaceBeforeNextKey(direction) => qualifies(direction, typed, has_command_control_or_option),
            _ => false,
        }
    }

    pub fn cancel(&mut self) {
        self.phase = Phase::Idle;
    }
}
