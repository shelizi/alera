//! Web links in a terminal, with the rules of Classic's
//! `terminal_link_resolver.dart`: only http and https, over a whole wrapped line.
use crate::vt_screen::{StyleSpan, StyledRow};
use regex::Regex;
use std::{ops::Range, sync::OnceLock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalLink {
    pub uri: String,
    /// Visible rows with the physical columns that belong to the link.
    pub cells: Vec<(usize, Range<u16>)>,
}

impl TerminalLink {
    pub fn contains(&self, row: usize, column: u16) -> bool {
        self.cells.iter().any(|(at, columns)| *at == row && columns.contains(&column))
    }
}

fn web_link() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?i)https?://[^\s]+").expect("valid link pattern"))
}

/// A link needs a host, so a bare `https://` in prose is not one.
pub fn is_web_uri(uri: &str) -> bool {
    url::Url::parse(uri).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|host| !host.is_empty())
    })
}

/// Punctuation that ends the sentence around a link is not part of it. A
/// closing bracket stays when the link itself opened it.
fn trimmed(mut link: &str) -> &str {
    while let Some(last) = link.chars().last() {
        let open = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'' => None,
            ')' => Some('('),
            ']' => Some('['),
            '}' => Some('{'),
            _ => break,
        };
        if let Some(open) = open {
            if link.matches(last).count() <= link.matches(open).count() {
                break;
            }
        }
        link = &link[..link.len() - last.len_utf8()];
    }
    link
}

/// The link under a cell. `rows` is one logical line and starts at `first`;
/// `cut` says that the line goes on below the last visible row.
pub fn link_at(rows: &[StyledRow], first: usize, cut: bool, row: usize, column: u16) -> Option<TerminalLink> {
    let mut text = String::new();
    let mut cells = Vec::new();
    for (index, current) in rows.iter().enumerate() {
        for cell in &current.cells {
            let start = text.len();
            text.push_str(current.text.get(cell.range.clone())?);
            cells.push((first + index, cell.column..cell.column + cell.width, start..text.len()));
        }
    }
    let hit = cells.iter()
        .find(|(at, columns, _)| *at == row && columns.contains(&column))
        .map(|(_, _, bytes)| bytes.start)?;
    let found = web_link().find_iter(&text).find(|found| found.range().contains(&hit))?;
    // Never open the visible half of a longer address.
    if cut && found.end() == text.len() {
        return None;
    }
    let uri = trimmed(found.as_str());
    let end = found.start() + uri.len();
    if hit >= end || !is_web_uri(uri) {
        return None;
    }
    let mut ranges: Vec<(usize, Range<u16>)> = Vec::new();
    for (at, columns, bytes) in cells {
        if bytes.start < found.start() || bytes.start >= end {
            continue;
        }
        match ranges.last_mut() {
            Some((last, range)) if *last == at => range.end = columns.end,
            _ => ranges.push((at, columns)),
        }
    }
    Some(TerminalLink { uri: uri.to_owned(), cells: ranges })
}

/// Underline the cells of a hovered link without moving any glyph.
pub fn underline_columns(row: &mut StyledRow, columns: &Range<u16>) {
    let mut cells = row.cells.iter()
        .filter(|cell| cell.column < columns.end && cell.column + cell.width > columns.start);
    let Some(first) = cells.next() else { return };
    let bytes = first.range.start..cells.last().unwrap_or(first).range.end;
    let mut spans = Vec::with_capacity(row.spans.len() + 2);
    for span in row.spans.drain(..) {
        let from = bytes.start.clamp(span.range.start, span.range.end);
        let to = bytes.end.clamp(from, span.range.end);
        for (range, linked) in [(span.range.start..from, false), (from..to, true), (to..span.range.end, false)] {
            if !range.is_empty() {
                let mut style = span.style;
                style.underline |= linked;
                spans.push(StyleSpan { range, style });
            }
        }
    }
    row.spans = spans;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt_screen::VtScreen;

    fn link(text: &str, columns: u16, row: usize, column: u16) -> Option<TerminalLink> {
        let mut screen = VtScreen::new(6, columns);
        screen.feed(text);
        screen.link_at_visible_cell(row, column)
    }

    #[test]
    fn sentence_punctuation_and_unmatched_brackets_are_not_part_of_a_link() {
        assert_eq!(trimmed("https://a.dev/x)."), "https://a.dev/x");
        assert_eq!(trimmed("https://a.dev/x_(y)"), "https://a.dev/x_(y)");
        assert_eq!(trimmed("https://a.dev/x_(y))\"!"), "https://a.dev/x_(y)");
        assert_eq!(trimmed("https://a.dev/[1]]"), "https://a.dev/[1]");
    }

    #[test]
    fn only_web_addresses_with_a_host_are_links() {
        assert!(is_web_uri("HTTPS://alera.dev"));
        for other in ["https://", "file:///c:/x", "javascript:alert(1)", "alera.dev", "mailto:a@b.c"] {
            assert!(!is_web_uri(other), "{other}");
        }
    }

    #[test]
    fn a_link_is_found_only_under_its_own_cells() {
        let found = link("see https://a.dev/x, ok", 60, 0, 10).unwrap();
        assert_eq!(found.uri, "https://a.dev/x");
        assert_eq!(found.cells, vec![(0, 4..19)]);
        assert!(found.contains(0, 4) && !found.contains(0, 19) && !found.contains(1, 4));
        assert!(link("see https://a.dev/x, ok", 60, 0, 1).is_none());
        assert!(link("see https://a.dev/x, ok", 60, 0, 19).is_none());
        assert!(link("src/main.rs:12", 60, 0, 3).is_none());
    }

    #[test]
    fn a_wrapped_link_is_one_address_on_every_row() {
        let found = link("https://a.dev/abcdefghij end", 12, 1, 2).unwrap();
        assert_eq!(found.uri, "https://a.dev/abcdefghij");
        assert_eq!(found.cells, vec![(0, 0..12), (1, 0..12)]);
    }

    #[test]
    fn wide_characters_before_a_link_keep_physical_columns() {
        let found = link("\u{4e2d}\u{6587} https://a.dev", 40, 0, 8).unwrap();
        assert_eq!(found.cells, vec![(0, 5..18)]);
    }

    #[test]
    fn underlining_splits_a_span_only_at_the_link() {
        let mut screen = VtScreen::new(2, 30);
        screen.feed("go https://a.dev now");
        let mut row = screen.styled_rows().remove(0);
        let text = row.text.clone();
        underline_columns(&mut row, &(3..16));
        let linked = row.spans.iter().filter(|span| span.style.underline)
            .map(|span| &text[span.range.clone()]).collect::<String>();
        assert_eq!(linked, "https://a.dev");
        assert_eq!(row.spans.iter().map(|span| &text[span.range.clone()]).collect::<String>(), text);
    }
}
