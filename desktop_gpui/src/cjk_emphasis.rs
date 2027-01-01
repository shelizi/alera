//! `*`, `**` and `~~` also open or close right beside Chinese, Japanese or
//! Korean words and their full-width signs, as in `**標題：**內容`, which
//! CommonMark reads as plain stars. The other apps do the same in
//! `management_markdown_emphasis.dart`; both are held to
//! `cjk_emphasis.json`.
//!
//! The parser cannot be told other rules, so it reads a copy of the source in
//! which the neighbour of such a run is a letter or a sign as the rules need
//! it. The copy has the same length, and the words are put back into the tree.
use markdown::mdast::Node;
use std::ops::Range;

/// Stands in as a letter, and as a sign. Neither is of use in a message.
const LETTER: char = '\u{e000}';
const SIGN: char = '\u{2e31}';

pub fn to_mdast(
    source: &str,
    options: &markdown::ParseOptions,
) -> Result<Node, markdown::message::Message> {
    let swapped = neighbours(source);
    if swapped.is_empty() || source.contains([LETTER, SIGN]) {
        return markdown::to_mdast(source, options);
    }
    let mut tree = markdown::to_mdast(&stand_in(source, &swapped), options)?;
    restore(&mut tree, &swapped);
    Ok(tree)
}

/// The same for the HTML of a copy. The characters are put back in the order
/// of the source, which footnotes do not keep, so those are read as usual.
pub fn to_html(
    source: &str,
    options: &markdown::Options,
) -> Result<String, markdown::message::Message> {
    let swapped = neighbours(source);
    if !swapped.is_empty() && !source.contains([LETTER, SIGN]) && !source.contains("[^") {
        let mut html = markdown::to_html_with_options(&stand_in(source, &swapped), options)?;
        // Anything left out or encoded, such as in an address, cannot be put back.
        if html.matches([LETTER, SIGN]).count() == swapped.len() {
            let whole = 0..source.len();
            put_back(&mut html, whole, &swapped);
            return Ok(html);
        }
    }
    markdown::to_html_with_options(source, options)
}

fn stand_in(source: &str, swapped: &[(usize, char, char)]) -> String {
    let mut copy = source.to_owned();
    for (at, _, stand_in) in swapped {
        // All three are three bytes, so positions stay.
        copy.replace_range(*at..*at + 3, stand_in.encode_utf8(&mut [0; 4]));
    }
    copy
}

fn is_cjk(ch: Option<char>) -> bool {
    ch.is_some_and(|ch| {
        matches!(ch as u32, 0x3001..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff
            | 0xac00..=0xd7af | 0xf900..=0xfaff | 0xff00..=0xffef | 0x20000..=0x3ffff)
    })
}
fn is_space(ch: Option<char>) -> bool {
    ch.is_none_or(char::is_whitespace)
}
/// The signs that keep a run from opening or closing, as far as they occur
/// beside words of these languages.
fn is_sign(ch: Option<char>) -> bool {
    ch.is_some_and(|ch| {
        ch.is_ascii_punctuation()
            || matches!(ch as u32, 0xb7 | 0x2010..=0x2027 | 0x2030..=0x205e | 0x3001..=0x3003
                | 0x3008..=0x3011 | 0x3014..=0x301f | 0x3030 | 0x30fb | 0xff01..=0xff0f
                | 0xff1a..=0xff20 | 0xff3b..=0xff40 | 0xff5b..=0xff65)
    })
}

/// The neighbours to swap: where, what was there, and what stands in.
fn neighbours(source: &str) -> Vec<(usize, char, char)> {
    let mut swapped: Vec<(usize, char, char)> = Vec::new();
    let mut at = 0;
    while let Some(found) = source[at..].find(['*', '~']) {
        let mut start = at + found;
        let mark = source.as_bytes()[start];
        let end = start
            + source[start..]
                .bytes()
                .take_while(|byte| *byte == mark)
                .count();
        at = end;
        let slashes = source[..start]
            .bytes()
            .rev()
            .take_while(|byte| *byte == b'\\')
            .count();
        if slashes % 2 == 1 {
            // The first one is escaped and an ordinary sign.
            start += 1;
        }
        if start == end {
            continue;
        }
        let before = source[..start].chars().next_back();
        let mut rest = source[end..].chars();
        let after = rest.next();
        if !is_cjk(before) && !is_cjk(after) {
            continue;
        }
        let mut swap = |place: usize, was: char, stand_in: char| {
            if was.len_utf8() == 3 && swapped.last().is_none_or(|last| last.0 < place) {
                swapped.push((place, was, stand_in));
            }
        };
        // A slash or a file ending beside the stars is a glob.
        let glob_after = matches!(after, Some('/' | '\\'))
            || after == Some('.') && rest.next().is_some_and(|ch| ch.is_ascii_alphanumeric());
        // Closes: behind a sign and before a word.
        if let (Some(left), Some(right)) = (before, after) {
            if !is_space(before)
                && !matches!(left, '/' | '\\')
                && is_sign(before)
                && !is_space(after)
                && !is_sign(after)
            {
                if is_cjk(before) {
                    swap(start - left.len_utf8(), left, LETTER);
                } else {
                    swap(end, right, SIGN);
                }
            }
            // Opens: before a sign and behind a word.
            if !is_space(after)
                && !glob_after
                && is_sign(after)
                && !is_space(before)
                && !is_sign(before)
            {
                if is_cjk(after) {
                    swap(end, right, LETTER);
                } else {
                    swap(start - left.len_utf8(), left, SIGN);
                }
            }
        }
    }
    swapped
}

/// Puts the swapped characters back into `text`, which holds the end of what
/// the source has in `range`.
fn put_back(text: &mut String, range: Range<usize>, swapped: &[(usize, char, char)]) {
    let held = text
        .chars()
        .filter(|ch| matches!(*ch, LETTER | SIGN))
        .count();
    if held == 0 {
        return;
    }
    let inside = &swapped[swapped.partition_point(|(at, ..)| *at < range.start)
        ..swapped.partition_point(|(at, ..)| *at < range.end)];
    let mut originals = inside[inside.len().saturating_sub(held)..].iter();
    *text = text
        .chars()
        .map(|ch| match ch {
            LETTER | SIGN => originals.next().map_or(ch, |(_, was, _)| *was),
            _ => ch,
        })
        .collect();
}

fn restore(node: &mut Node, swapped: &[(usize, char, char)]) {
    if let Some(range) = node.position().map(|at| at.start.offset..at.end.offset) {
        let texts: Vec<&mut String> = match node {
            Node::Text(n) => vec![&mut n.value],
            Node::InlineCode(n) => vec![&mut n.value],
            Node::Code(n) => vec![&mut n.value],
            Node::Html(n) => vec![&mut n.value],
            Node::Image(n) => vec![&mut n.alt, &mut n.url],
            Node::Link(n) => vec![&mut n.url],
            Node::Definition(n) => vec![&mut n.url],
            _ => Vec::new(),
        };
        for text in texts {
            put_back(text, range.clone(), swapped);
        }
    }
    for child in node.children_mut().into_iter().flatten() {
        restore(child, swapped);
    }
}

#[cfg(test)]
mod tests {
    use crate::management_markdown::{parse_unhighlighted, Block};

    /// The words of the blocks, with the styles the other apps must show too.
    fn shown(blocks: &[Block], out: &mut Vec<String>) {
        for block in blocks {
            match block {
                Block::Text { inline, .. } => {
                    let mut line = String::new();
                    let mut at = 0;
                    for (range, style) in &inline.spans {
                        let tags: String =
                            [(style.bold, 'b'), (style.italic, 'i'), (style.strike, 's')]
                                .iter()
                                .filter_map(|(on, tag)| on.then_some(*tag))
                                .collect();
                        if tags.is_empty() {
                            continue;
                        }
                        line.push_str(&inline.text[at..range.start]);
                        line.push_str(&format!("<{tags}>{}</{tags}>", &inline.text[range.clone()]));
                        at = range.end;
                    }
                    line.push_str(&inline.text[at..]);
                    out.push(line);
                }
                Block::Code { text, .. } => out.push(text.trim_end().to_owned()),
                Block::Quote(children) => shown(children, out),
                Block::List { items, .. } => {
                    items.iter().for_each(|(_, children)| shown(children, out))
                }
                _ => {}
            }
        }
    }

    #[test]
    fn stars_beside_chinese_words_and_signs_are_read_as_the_other_apps_do() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../packages/alera_management_ui/test/fixtures/cjk_emphasis.json"
        ))
        .unwrap();
        for case in cases {
            let mut out = Vec::new();
            shown(
                &parse_unhighlighted(case["source"].as_str().unwrap()),
                &mut out,
            );
            assert_eq!(
                out.join("\n"),
                case["shown"].as_str().unwrap(),
                "{}",
                case["source"]
            );
        }
    }
}
