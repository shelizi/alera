//! Classic-compatible line and per-line block comment toggles.
//! Work in UTF-8 byte offsets and retain the original newline bytes.
use std::{ops::Range, path::Path};

#[derive(Clone, Copy)]
enum Syntax {
    Line(&'static str),
    Block(&'static str, &'static str),
}

fn syntax_for(path: &Path) -> Option<Syntax> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        name.as_str(),
        "makefile" | "dockerfile" | "gnumakefile" | ".gitignore" | ".env" | ".bashrc" | ".zshrc"
    ) {
        return Some(Syntax::Line("#"));
    }
    Some(match extension.as_str() {
        "rs" | "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "dart" | "php"
        | "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "cs" | "go" | "java" | "kt" | "kts"
        | "swift" | "scala" | "groovy" | "json" | "jsonc" | "scss" | "sass" | "less" | "proto"
        | "m" | "mm" => Syntax::Line("//"),
        "py" | "pyw" | "sh" | "bash" | "zsh" | "ps1" | "psm1" | "rb" | "pl" | "toml" | "yaml"
        | "yml" | "r" | "nix" | "properties" | "cmake" | "graphql" => Syntax::Line("#"),
        "sql" | "lua" | "hs" | "ada" | "vhd" => Syntax::Line("--"),
        "ini" | "asm" | "lisp" | "clj" | "scm" => Syntax::Line(";"),
        "tex" | "erl" => Syntax::Line("%"),
        "vb" | "vbs" => Syntax::Line("'"),
        "css" => Syntax::Block("/*", "*/"),
        "html" | "htm" | "md" | "markdown" | "xml" | "vue" => Syntax::Block("<!--", "-->"),
        "ml" | "mli" => Syntax::Block("(*", "*)"),
        _ => return None,
    })
}

struct Edit {
    range: Range<usize>,
    replacement: String,
    shift_at_start: bool,
}

fn map_offset(offset: usize, edits: &[Edit]) -> usize {
    let mut delta = 0isize;
    for edit in edits {
        if offset < edit.range.start || (offset == edit.range.start && !edit.shift_at_start) {
            break;
        }
        if offset < edit.range.end {
            return edit
                .range
                .start
                .checked_add_signed(delta)
                .expect("valid mapped start");
        }
        delta += edit.replacement.len() as isize - edit.range.len() as isize;
    }
    offset
        .checked_add_signed(delta)
        .expect("valid mapped selection")
}

fn inline_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

/// Returns a complete edited snapshot and adjusted selection. Unsupported
/// formats and invalid offsets are no-ops; the caller applies one undo edit.
pub(super) fn toggle_comments(
    path: &Path,
    text: &str,
    selection: Range<usize>,
) -> Option<(String, Range<usize>)> {
    let syntax = syntax_for(path)?;
    if selection.start > selection.end
        || selection.end > text.len()
        || !text.is_char_boundary(selection.start)
        || !text.is_char_boundary(selection.end)
    {
        return None;
    }
    let start = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
    let target_end = if !selection.is_empty() && text.as_bytes()[selection.end - 1] == b'\n' {
        selection.end - 1
    } else {
        selection.end
    };
    let end = text[target_end..]
        .find('\n')
        .map_or(text.len(), |i| target_end + i);
    let block = &text[start..end];
    let single = !block.contains('\n');
    let mut rows = Vec::new();
    let mut offset = start;
    for raw in block.split('\n') {
        // CR is part of the original CRLF delimiter, not the comment body.
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let bom = if offset == 0 && line.starts_with('\u{feff}') {
            '\u{feff}'.len_utf8()
        } else {
            0
        };
        let body = &line[bom..];
        if single || !body.trim().is_empty() {
            let content = body.trim_start_matches(inline_whitespace);
            let marker = offset + bom + body.len() - content.len();
            rows.push((marker, content));
        }
        offset += raw.len() + 1;
    }
    if rows.is_empty() {
        return None;
    }
    let uncomment = rows.iter().all(|(_, content)| match syntax {
        Syntax::Line(prefix) => content.starts_with(prefix),
        Syntax::Block(open, close) => {
            let trimmed = content.trim_end_matches(inline_whitespace);
            trimmed.len() >= open.len() + close.len()
                && trimmed.starts_with(open)
                && trimmed.ends_with(close)
        }
    });
    let mut edits = Vec::with_capacity(rows.len() * 2);
    for (marker, content) in rows {
        let mut add = |start, end, replacement: String, shift_at_start| {
            edits.push(Edit {
                range: start..end,
                replacement,
                shift_at_start,
            });
        };
        match (syntax, uncomment) {
            (Syntax::Line(prefix), false) => {
                let inserted = if content.is_empty() {
                    prefix.to_owned()
                } else {
                    format!("{prefix} ")
                };
                add(marker, marker, inserted, true);
            }
            (Syntax::Line(prefix), true) => {
                let length = prefix.len() + usize::from(content[prefix.len()..].starts_with(' '));
                add(marker, marker + length, String::new(), false);
            }
            (Syntax::Block(open, close), false) if content.is_empty() => {
                add(marker, marker, format!("{open}{close}"), true);
            }
            (Syntax::Block(open, close), false) => {
                add(marker, marker, format!("{open} "), true);
                let end = marker + content.len();
                add(end, end, format!(" {close}"), false);
            }
            (Syntax::Block(open, close), true) => {
                let close_start = content.trim_end_matches(inline_whitespace).len() - close.len();
                let left = open.len()
                    + usize::from(
                        close_start > open.len() && content[open.len()..].starts_with(' '),
                    );
                let right = close_start
                    - usize::from(
                        close_start > left && content.as_bytes()[close_start - 1] == b' ',
                    );
                add(marker, marker + left, String::new(), false);
                add(
                    marker + right,
                    marker + close_start + close.len(),
                    String::new(),
                    false,
                );
            }
        }
    }
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;
    for edit in &edits {
        result.push_str(&text[cursor..edit.range.start]);
        result.push_str(&edit.replacement);
        cursor = edit.range.end;
    }
    result.push_str(&text[cursor..]);
    let mapped = map_offset(selection.start, &edits)..map_offset(selection.end, &edits);
    Some((result, mapped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_lines_keep_crlf_unicode_blank_lines_and_exclude_next_line() {
        let input = "    中文\r\n\r\n\tsecond\r\nthird";
        let end = input.find("third").unwrap();
        let (commented, range) = toggle_comments(Path::new("a.rs"), input, 0..end).unwrap();
        assert_eq!(commented, "    // 中文\r\n\r\n\t// second\r\nthird");
        assert_eq!(range, 0..commented.find("third").unwrap());
        let (restored, range) = toggle_comments(Path::new("a.rs"), &commented, range).unwrap();
        assert_eq!(restored, input);
        assert_eq!(range, 0..end);
    }

    #[test]
    fn caret_follows_unicode_content_and_bom_stays_at_file_start() {
        let input = "\u{feff}  中文🦀";
        let cursor = "\u{feff}  ".len();
        let (commented, range) = toggle_comments(Path::new("a.py"), input, cursor..cursor).unwrap();
        assert_eq!(commented, "\u{feff}  # 中文🦀");
        assert_eq!(range, cursor + 2..cursor + 2);
        let (restored, range) = toggle_comments(Path::new("a.py"), &commented, range).unwrap();
        assert_eq!(restored, input);
        assert_eq!(range, cursor..cursor);
    }

    #[test]
    fn block_comment_roundtrip_preserves_spaces_and_selection() {
        let input = "  <p>🦀</p>  \r\n";
        let end = input.find('\r').unwrap();
        let (commented, range) = toggle_comments(Path::new("a.html"), input, 2..end).unwrap();
        assert_eq!(commented, "  <!-- <p>🦀</p>   -->\r\n");
        assert_eq!(&commented[range.clone()], "<p>🦀</p>  ");
        let (restored, range) = toggle_comments(Path::new("a.html"), &commented, range).unwrap();
        assert_eq!(restored, input);
        assert_eq!(range, 2..end);
    }

    #[test]
    fn blank_and_unsupported_formats() {
        let (result, range) = toggle_comments(Path::new("a.css"), "  ", 2..2).unwrap();
        assert_eq!(result, "  /**/");
        assert_eq!(range, 6..6);
        let (result, _) = toggle_comments(Path::new("a.css"), &result, range).unwrap();
        assert_eq!(result, "  ");
        assert!(toggle_comments(Path::new("a.txt"), "text", 0..0).is_none());
        assert!(toggle_comments(Path::new("a.rs"), "中文", 1..1).is_none());
    }

    #[test]
    fn mixed_selection_comments_every_active_line_like_classic() {
        let input = "# already\nnext";
        let (commented, range) =
            toggle_comments(Path::new("a.toml"), input, 0..input.len()).unwrap();
        assert_eq!(commented, "# # already\n# next");
        let (restored, _) = toggle_comments(Path::new("a.toml"), &commented, range).unwrap();
        assert_eq!(restored, input);
    }
}
