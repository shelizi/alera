//! A prompt or message of an Agent as the plain text of a preview. It mirrors
//! `packages/alera_shared/lib/agent_preview_text.dart`;
//! `agent_preview_text_cases.json` beside its tests holds both to it.

use std::sync::LazyLock;

use regex::{Captures, Regex};

static BLOCK_MARK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:#{1,6}\s+|>\s+)+").expect("block mark"));
static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!?\[([^\]\n]*)\]\((?:[^()\s]|\([^()\s]*\))*\)").expect("link"));
// A slash beside the stars is a file pattern such as `src/**/*.dart`.
static BOLD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\*\*([^\s*/](?:.*?[^\s*/])?)\*\*").expect("bold"));
// A preview cut short can hold an opening mark only.
static OPEN_BOLD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|\s)\*\*([^\s*/])").expect("open bold"));

/// A startup command that could not be pasted reaches the Agent with ` ⏎ `
/// for its line breaks, and older Hosts wrote `<LF>` and `<TAB>`. Markdown
/// marks are dropped because a preview does not render them.
pub fn agent_preview_text(source: &str) -> String {
    let broken = source
        .replace(" \u{23CE} ", "\n")
        .replace("<LF>", "\n")
        .replace("<TAB>", " ");
    let mut lines = Vec::new();
    let mut fenced = false;
    // A card reads as its words, not as its JSON.
    let said = alera_core::chat_card::words(&broken);
    for raw in said.split('\n') {
        if raw.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        let line = if fenced {
            raw.trim_end().to_owned()
        } else {
            plain(raw.trim())
        };
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// Takes the code spans out, so that no mark inside them is read.
fn set_code_aside(line: &str) -> (String, Vec<String>) {
    let mut text = String::new();
    let mut code = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        let ticks = rest.len() - rest.trim_start_matches('`').len();
        // The longest opening mark that is closed wins, as in the Dart pattern.
        let span = (1..=ticks).rev().find_map(|mark| {
            let body = &rest[mark..];
            let first = body.chars().next()?.len_utf8();
            let end = body[first..].find(&rest[..mark])? + first;
            Some((mark, end))
        });
        match span {
            Some((mark, end)) => {
                text.push_str(&format!("\0{}\0", code.len()));
                code.push(rest[mark..mark + end].to_owned());
                rest = &rest[mark + end + mark..];
            }
            None => {
                text.push('`');
                rest = &rest[1..];
            }
        }
    }
    text.push_str(rest);
    (text, code)
}

fn plain(line: &str) -> String {
    let (text, code) = set_code_aside(line);
    let text = BLOCK_MARK.replace(&text, "");
    let linked = LINK.replace_all(&text, |found: &Captures| {
        let before = found.get(0).map_or("", |all| &text[..all.start()]);
        // `list[0](x)` is code and not a link.
        let is_code = before
            .chars()
            .next_back()
            .is_some_and(|c| c == ']' || c == '_' || c.is_ascii_alphanumeric());
        if is_code {
            found[0].to_owned()
        } else {
            found[1].to_owned()
        }
    });
    let bold = BOLD.replace_all(&linked, "$1");
    let open = OPEN_BOLD.replace_all(&bold, "${1}${2}");
    let mut plain = open.replace('`', "");
    for (index, inside) in code.iter().enumerate() {
        plain = plain.replace(&format!("\0{index}\0"), inside);
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::agent_preview_text;

    #[test]
    fn the_shared_cases_read_as_in_dart() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../packages/alera_shared/test/agent_preview_text_cases.json"
        ))
        .unwrap();
        assert!(cases.len() > 10);
        for case in cases {
            let source = case["source"].as_str().unwrap();
            assert_eq!(
                agent_preview_text(source),
                case["preview"].as_str().unwrap(),
                "{}",
                case["name"]
            );
        }
    }
}
