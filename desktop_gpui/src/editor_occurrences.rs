//! Other places the selected word or phrase appears, matching Classic's rules.
use std::ops::Range;

pub const MAX_OCCURRENCES: usize = 400;
const MAX_SELECTED_CHARS: usize = 64;
const MAX_LINE_BYTES: usize = 16 * 1024;

fn is_identifier_part(ch: char) -> bool {
    ch == '_' || ch == '$' || ch.is_alphanumeric()
}

fn is_identifier(text: &str) -> bool {
    text.chars().next().is_some_and(|first| is_identifier_part(first) && !first.is_numeric())
        && text.chars().all(is_identifier_part)
}

/// Byte ranges, without the selection itself. Part of a longer identifier is
/// not treated as a word, and one punctuation mark is ignored.
pub fn selected_occurrences(text: &str, selection: Range<usize>) -> Vec<Range<usize>> {
    let Some(selected) = text.get(selection.clone()) else { return Vec::new() };
    let chars = selected.chars().take(MAX_SELECTED_CHARS + 1).count();
    if chars > MAX_SELECTED_CHARS || selected.trim().is_empty() || selected.contains(['\r', '\n']) {
        return Vec::new();
    }
    let word = is_identifier(selected);
    if !word && chars < 2 {
        return Vec::new();
    }
    let inside_longer_word = |range: &Range<usize>| {
        word && (text[..range.start].chars().next_back().is_some_and(is_identifier_part)
            || text[range.end..].chars().next().is_some_and(is_identifier_part))
    };
    if inside_longer_word(&selection) {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        if line.len() <= MAX_LINE_BYTES {
            for (offset, _) in line.match_indices(selected) {
                let start = line_start + offset;
                let range = start..start + selected.len();
                if range == selection || inside_longer_word(&range) {
                    continue;
                }
                found.push(range);
                if found.len() == MAX_OCCURRENCES {
                    return found;
                }
            }
        } else if selection.start >= line_start && selection.start < line_start + line.len() {
            return Vec::new();
        }
        line_start += line.len();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_words_and_phrases_are_found_without_the_selection() {
        let text = "cat cats cat\n甲cat (cat) cat_1\n";
        assert_eq!(selected_occurrences(text, 0..3), [9..12, 21..24].to_vec());
        assert!(selected_occurrences(text, 4..7).is_empty(), "part of a longer word");
        assert_eq!(selected_occurrences("a == b\nc == d", 1..5), [8..12].to_vec());
    }

    #[test]
    fn blank_multiline_long_and_single_mark_selections_are_ignored() {
        let long = "x".repeat(65);
        for (text, range) in [("  a  ", 0..2), ("a\na\n", 0..3), ("( (", 0..1), ("aa", 1..1), ("aa", 0..9)] {
            assert!(selected_occurrences(text, range).is_empty());
        }
        assert!(selected_occurrences(&format!("{long} {long}"), 0..65).is_empty());
        assert_eq!(selected_occurrences(&"ab ".repeat(900), 0..2).len(), MAX_OCCURRENCES);
    }
}
