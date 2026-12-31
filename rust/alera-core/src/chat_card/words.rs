//! What a message says where no card is drawn: notices, lists, quotes and
//! copies show the title and the text of a card in place of its JSON. The Dart
//! apps do the same; `words.json` holds both to it.

use serde_json::Value;
use std::borrow::Cow;

struct Fence<'a> {
    /// What stands before the marks: indent, quote and list marks.
    before: &'a str,
    mark: char,
    length: usize,
    info: &'a str,
}

fn fence(line: &str) -> Option<Fence<'_>> {
    let line = line.trim_end();
    let mut rest = line.trim_start_matches([' ', '\t', '>']);
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let listed = match rest.as_bytes().get(digits) {
        Some(b'-' | b'*' | b'+') if digits == 0 => Some(&rest[1..]),
        Some(b'.' | b')') if digits > 0 => Some(&rest[digits + 1..]),
        _ => None,
    };
    if let Some(after) = listed.filter(|after| after.starts_with([' ', '\t'])) {
        rest = after.trim_start_matches([' ', '\t']);
    }
    let mark = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = rest.len() - rest.trim_start_matches(mark).len();
    (length >= 3).then(|| Fence {
        before: &line[..line.len() - rest.len()],
        mark,
        length,
        info: rest[length..].trim(),
    })
}

fn closes(line: &str, open: &Fence<'_>) -> bool {
    fence(line).is_some_and(|end| {
        end.mark == open.mark && end.length >= open.length && end.info.is_empty()
    })
}

/// `source` with each `alera-card` block replaced by its words. A block that is
/// not JSON stays, and one that was cut off keeps what can be read of it.
pub fn words(source: &str) -> Cow<'_, str> {
    if !source.to_ascii_lowercase().contains(super::LANGUAGE) {
        return Cow::Borrowed(source);
    }
    let mut out: Vec<String> = Vec::new();
    let mut lines = source.split('\n').peekable();
    while let Some(line) = lines.next() {
        let Some(open) = fence(line) else {
            out.push(line.to_owned());
            continue;
        };
        let card = super::is_card_fence(open.info);
        let quoted = open.before.contains('>');
        let mut block = vec![line];
        let mut body = Vec::new();
        let mut closed = false;
        for line in lines.by_ref() {
            block.push(line);
            if closes(line, &open) {
                closed = true;
                break;
            }
            body.push(if quoted {
                line.trim_start_matches([' ', '\t', '>'])
            } else {
                line
            });
        }
        let body = body.join("\n");
        let said = match card {
            false => None,
            true if closed => of_card(&body),
            true => Some(of_card(&body).unwrap_or_else(|| of_cut(&body))),
        };
        match said {
            None => out.extend(block.into_iter().map(str::to_owned)),
            Some(said) => {
                let before = if quoted { "> " } else { "" };
                out.extend(said.lines().map(|line| format!("{before}{line}")));
            }
        }
    }
    Cow::Owned(out.join("\n"))
}

fn joined(parts: [Option<String>; 2]) -> String {
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    parts.join("\n").trim().to_owned()
}

/// `None` when this is no JSON object.
fn of_card(body: &str) -> Option<String> {
    let Ok(Value::Object(card)) = serde_json::from_str::<Value>(body) else {
        return None;
    };
    let part = |key: &str| card.get(key).and_then(Value::as_str).map(str::to_owned);
    Some(joined([part("title"), part("text")]))
}

/// The title and the text of a card whose end is missing.
fn of_cut(body: &str) -> String {
    joined([cut_string(body, "title"), cut_string(body, "text")])
}

fn cut_string(body: &str, key: &str) -> Option<String> {
    let after = &body[body.find(&format!("\"{key}\""))? + key.len() + 2..];
    let value = after.trim_start().strip_prefix(':')?;
    let value = value.trim_start().strip_prefix('"')?;
    let mut escaped = false;
    let end = value.char_indices().find(|(_, c)| {
        let ends = *c == '"' && !escaped;
        escaped = *c == '\\' && !escaped;
        ends
    });
    let mut value = &value[..end.map_or(value.len(), |(at, _)| at)];
    // A cut may fall within an escape, which is at most six characters long.
    for _ in 0..6 {
        if let Ok(text) = serde_json::from_str::<String>(&format!("\"{value}\"")) {
            return Some(text);
        }
        let mut chars = value.chars();
        chars.next_back();
        value = chars.as_str();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_cases_say_what_the_apps_say() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("words.json")).unwrap();
        assert!(cases.len() > 10);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let source = case["source"].as_str().unwrap();
            assert_eq!(words(source), case["words"].as_str().unwrap(), "{name}");
        }
    }
}
