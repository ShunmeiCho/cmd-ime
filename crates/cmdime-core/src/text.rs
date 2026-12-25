//! String rules shared by every module, matching what the Swift implementation did with Foundation.

use std::collections::BTreeMap;

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// Foundation's whitespace and newline set: Unicode white space plus the zero width space.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{200B}'
}

pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Whether two texts read the same: an accented letter may come as one code point or as a letter and a
/// mark after it.
pub fn same(a: &str, b: &str) -> bool {
    a == b || (!(a.is_ascii() && b.is_ascii()) && a.nfd().eq(b.nfd()))
}

/// What a map holds for this text, whichever way its key is written.
pub fn entry<'a, V>(map: &'a BTreeMap<String, V>, key: &str) -> Option<&'a V> {
    map.iter().find(|(k, _)| same(k, key)).map(|(_, value)| value)
}

/// Puts a value in a map. A key already there keeps the way it is written.
pub fn set_entry<V>(map: &mut BTreeMap<String, V>, key: String, value: V) {
    match map.iter_mut().find(|(k, _)| same(k, &key)) {
        Some((_, old)) => *old = value,
        None => _ = map.insert(key, value),
    }
}

/// Whether the text starts with these characters, whole ones: "cafe" does not start "café".
pub fn starts_with(text: &str, prefix: &str) -> bool {
    let mut characters = text.graphemes(true);
    prefix.graphemes(true).all(|p| characters.next().is_some_and(|c| same(c, p)))
}

pub fn ends_with(text: &str, suffix: &str) -> bool {
    let mut characters = text.graphemes(true).rev();
    suffix.graphemes(true).rev().all(|s| characters.next().is_some_and(|c| same(c, s)))
}

/// Whether the fragment stands in the text as characters of its own: "café" does not contain "cafe".
/// An empty one never does.
pub fn contains(text: &str, fragment: &str) -> bool {
    if text.is_ascii() && fragment.is_ascii() {
        return !fragment.is_empty() && text.contains(fragment);
    }
    let decomposed = |text: &str| text.nfd().collect::<String>();
    !fragment.is_empty() && before(&decomposed(text), &decomposed(fragment)).is_some()
}

/// Lowercase scalar by scalar, without the word-final sigma rule str::to_lowercase applies.
pub fn lower(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

pub fn upper(text: &str) -> String {
    text.chars().flat_map(char::to_uppercase).collect()
}

/// The text with the case taken out, the way Foundation compares without case: ß, ẞ and SS all become
/// ss. Going through the capitals finds the letters that share one. Left as they are: the dotless i, whose
/// capital is that of another letter, and what Foundation does not fold, which is old shapes of Cyrillic
/// letters and everything beyond the first 65,536 code points. A Greek letter with an iota below keeps it.
fn without_case(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{131}' | '\u{1c80}'..='\u{1c88}' | '\u{10000}'.. => folded.push(c),
            '\u{1f80}'..='\u{1faf}'
            | '\u{1fb2}'..='\u{1fb4}'
            | '\u{1fb7}'
            | '\u{1fbc}'
            | '\u{1fc2}'..='\u{1fc4}'
            | '\u{1fc7}'
            | '\u{1fcc}'
            | '\u{1ff2}'..='\u{1ff4}'
            | '\u{1ff7}'
            | '\u{1ffc}' => folded.extend(c.to_lowercase()),
            _ => folded.extend(c.to_lowercase().flat_map(char::to_uppercase).flat_map(char::to_lowercase)),
        }
    }
    folded
}

/// Case-insensitive equality.
pub fn same_ignoring_case(a: &str, b: &str) -> bool {
    a == b || same(&without_case(a), &without_case(b))
}

/// The text before the first place where the separator stands as characters of its own: a combining
/// mark after it makes its last character another one.
pub fn before<'a>(text: &'a str, separator: &str) -> Option<&'a str> {
    let ends: Vec<usize> = text.grapheme_indices(true).map(|(at, _)| at).chain([text.len()]).collect();
    text.match_indices(separator)
        .find(|(at, _)| ends.binary_search(at).is_ok() && ends.binary_search(&(at + separator.len())).is_ok())
        .map(|(at, _)| &text[..at])
}

/// The text after the last character that is exactly this one, all of it when there is none.
pub fn after_last<'a>(text: &'a str, character: &str) -> &'a str {
    let found = text.grapheme_indices(true).rfind(|(_, c)| *c == character);
    found.map_or(text, |(at, c)| &text[at + c.len()..])
}

/// How many characters a reader sees, by the Unicode rules for grapheme clusters, which Swift counts by.
pub fn visible_characters(text: &str) -> usize {
    text.graphemes(true).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_that_share_a_capital_are_the_same_without_case() {
        for (a, b) in [("Stra\u{df}e", "STRASSE"), ("\u{1e9e}", "ss"), ("\u{3a3}", "\u{3c2}"), ("\u{17f}", "S"), ("\u{212a}", "k")] {
            assert!(same_ignoring_case(a, b), "{a} {b}");
        }
        for (a, b) in [("\u{131}", "i"), ("\u{131}", "I"), ("\u{130}", "i"), ("\u{e9}", "e")] {
            assert!(!same_ignoring_case(a, b), "{a} {b}");
        }
    }

    #[test]
    fn letters_foundation_does_not_fold_are_told_apart() {
        for (a, b) in [("\u{10400}", "\u{10428}"), ("\u{1c80}", "\u{432}"), ("\u{1f88}", "\u{1f08}\u{399}"), ("\u{1fb3}", "\u{3b1}\u{3b9}")]
        {
            assert!(!same_ignoring_case(a, b), "{a} {b}");
        }
        assert!(same_ignoring_case("\u{1f88}", "\u{1f80}"));
    }

    #[test]
    fn an_accent_of_its_own_makes_the_same_letter() {
        let (composed, decomposed) = ("caf\u{e9}", "cafe\u{301}");
        assert!(same(composed, decomposed) && !same(composed, "cafe") && !same("cafe", decomposed));
        assert!(same("K", "\u{212a}") && same_ignoring_case("CAF\u{c9}", decomposed));
        assert!(starts_with("cafe\u{301}.im", composed) && starts_with("caf\u{e9}.im", decomposed));
        assert!(!starts_with("cafe\u{301}.im", "cafe") && starts_with(composed, "") && !starts_with("ca", "caf"));
        assert!(ends_with("x.cafe\u{301}", ".caf\u{e9}") && !ends_with("x.cafe\u{301}", "\u{301}") && !ends_with("x", "xx"));
        assert!(contains("Un cafe\u{301}", composed) && !contains(decomposed, "cafe") && !contains(composed, ""));
        assert!(contains("x\u{302}y", "x\u{302}") && !contains("x\u{302}y", "x") && contains("x\u{302}y", "y"));
    }

    #[test]
    fn a_separator_with_a_mark_on_it_does_not_separate() {
        assert_eq!(before("maple: x: y", ": "), Some("maple"));
        assert_eq!(before("maple: \u{301}x: y", ": "), Some("maple: \u{301}x"));
        assert_eq!(before("maple", ": "), None);
        assert_eq!(after_last("a@b@maple", "@"), "maple");
        assert_eq!(after_last("x@\u{301}maple", "@"), "x@\u{301}maple");
    }

    #[test]
    fn a_character_built_from_several_code_points_counts_once() {
        let once = [
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
            "\u{1F469}\u{1F3FD}\u{200D}\u{1F4BB}",
            "\u{1F1EF}\u{1F1F5}",
            "\u{1F1EF}",
            "\u{2764}\u{FE0F}",
            "\u{2764}\u{FE0E}",
            "\u{1F44D}\u{1F3FD}",
            "e\u{301}",
            "\u{304B}\u{3099}",
            "\u{1112}\u{1161}\u{11AB}",
            "\r\n",
        ];
        for text in once {
            assert_eq!(visible_characters(text), 1, "{text:?}");
            assert_eq!(visible_characters(&format!("{text}A")), 2, "{text:?} and a letter");
        }
        assert_eq!(visible_characters("\u{1F1EF}\u{1F1F5}\u{1F1E8}\u{1F1F3}"), 2, "two flags");
        assert_eq!(visible_characters(""), 0);
    }
}
