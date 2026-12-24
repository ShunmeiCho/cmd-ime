//! String rules shared by every module, matching what the Swift implementation did with Foundation.

use unicode_segmentation::UnicodeSegmentation;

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

/// How many characters a reader sees, by the Unicode rules for grapheme clusters, which Swift counts by.
pub fn visible_characters(text: &str) -> usize {
    text.graphemes(true).count()
}

#[cfg(test)]
mod tests {
    use super::*;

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
