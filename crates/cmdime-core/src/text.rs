//! String rules shared by every module, matching what the Swift implementation did with Foundation.

/// Foundation's whitespace and newline set: Unicode white space plus the zero width space.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{200B}'
}

pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Lowercase scalar by scalar, without the word-final sigma rule str::to_lowercase applies.
pub fn lower(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

pub fn upper(text: &str) -> String {
    text.chars().flat_map(char::to_uppercase).collect()
}

/// Case-insensitive equality.
pub fn same_ignoring_case(a: &str, b: &str) -> bool {
    a == b || lower(a) == lower(b)
}

fn is_mark(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2 | 0x05C4..=0x05C5
        | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7..=0x06E8
        | 0x06EA..=0x06ED | 0x0900..=0x0903 | 0x093A..=0x093C | 0x093E..=0x094F | 0x0951..=0x0957
        | 0x0962..=0x0963 | 0x0981..=0x0983 | 0x09BC | 0x09BE..=0x09CD | 0x0A01..=0x0A03 | 0x0A3C..=0x0A4D
        | 0x0A81..=0x0A83 | 0x0ABC | 0x0ABE..=0x0ACD | 0x0B3C | 0x0B3E..=0x0B4D | 0x0BBE..=0x0BCD
        | 0x0C3E..=0x0C4D | 0x0CBC | 0x0CBE..=0x0CCD | 0x0D3E..=0x0D4D | 0x0DCA..=0x0DDF | 0x0E31
        | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x0EB1 | 0x0EB4..=0x0EBC | 0x0EC8..=0x0ECE | 0x0F71..=0x0F84
        | 0x102B..=0x103E | 0x135D..=0x135F | 0x17B4..=0x17D3 | 0x1AB0..=0x1ACE | 0x1DC0..=0x1DFF
        | 0x200C | 0x200D | 0x20D0..=0x20F0 | 0x302A..=0x302F | 0x3099..=0x309A | 0xFE00..=0xFE0F
        | 0xFE20..=0xFE2F | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F | 0xE0100..=0xE01EF)
}

fn is_regional_indicator(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF)
}

fn is_pictographic(c: char) -> bool {
    matches!(c as u32, 0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x21AA | 0x231A..=0x23FF
        | 0x24C2 | 0x25AA..=0x27BF | 0x2934..=0x2B55 | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1FAFF)
}

#[derive(Clone, Copy, PartialEq)]
enum Hangul {
    Lead,
    Vowel,
    Tail,
    LeadVowel,
    LeadVowelTail,
}

fn hangul(c: char) -> Option<Hangul> {
    match c as u32 {
        0x1100..=0x115F | 0xA960..=0xA97C => Some(Hangul::Lead),
        0x1160..=0x11A7 | 0xD7B0..=0xD7C6 => Some(Hangul::Vowel),
        0x11A8..=0x11FF | 0xD7CB..=0xD7FB => Some(Hangul::Tail),
        n @ 0xAC00..=0xD7A3 => Some(if (n - 0xAC00) % 28 == 0 { Hangul::LeadVowel } else { Hangul::LeadVowelTail }),
        _ => None,
    }
}

/// How many characters a reader sees. Covers combining marks, emoji sequences, flags, Hangul and
/// CR LF; it is only used for the limits on symbols and program names, not for editing text.
pub fn visible_characters(text: &str) -> usize {
    let mut count = 0;
    let mut previous: Option<char> = None;
    let mut after_pictographic = false;
    let mut flags_in_a_row = 0;
    for c in text.chars() {
        let joins = match previous {
            None => false,
            Some('\r') if c == '\n' => true,
            Some(p) if p.is_control() || c.is_control() => false,
            Some(_) if is_mark(c) => true,
            Some('\u{200D}') if after_pictographic && is_pictographic(c) => true,
            Some(p) if is_regional_indicator(p) && is_regional_indicator(c) => flags_in_a_row % 2 == 1,
            Some(p) => matches!(
                (hangul(p), hangul(c)),
                (Some(Hangul::Lead), Some(Hangul::Lead | Hangul::Vowel | Hangul::LeadVowel | Hangul::LeadVowelTail))
                    | (Some(Hangul::LeadVowel | Hangul::Vowel), Some(Hangul::Vowel | Hangul::Tail))
                    | (Some(Hangul::LeadVowelTail | Hangul::Tail), Some(Hangul::Tail))
            ),
        };
        if !joins {
            count += 1;
        }
        flags_in_a_row = if is_regional_indicator(c) { flags_in_a_row + 1 } else { 0 };
        if is_pictographic(c) {
            after_pictographic = true;
        } else if !is_mark(c) {
            after_pictographic = false;
        }
        previous = Some(c);
    }
    count
}
