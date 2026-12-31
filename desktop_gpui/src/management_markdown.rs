//! Local text-only Markdown projection for management chat. No external
//! resource resolution, HTML rendering or tool execution. Only a link to a
//! message of the group chat can be opened.
use crate::management_citations::Citation;
use crate::message_file_links::FileLink;
use crate::syntax_highlighting::{SyntaxBackend, SyntaxRequest, SyntaxSpan, SyntectBackend};
use markdown::mdast::Node;
use std::{ops::Range, sync::Arc};

pub const CODE_THEME: &str = "GitHub Dark";
const MAX_CODE_BYTES: usize = 8192;
const MAX_CODE_LINE_BYTES: usize = 1024;
const MAX_CODE_BLOCKS: usize = 8;
const MAX_CODE_MESSAGE_BYTES: usize = 24576;
const MAX_CODE_SPANS: usize = 2048;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    pub strike: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inline {
    pub text: String,
    pub spans: Vec<(Range<usize>, InlineStyle)>,
    /// The words that lead to a message of the group chat, and its ID.
    pub messages: Vec<(Range<usize>, String)>,
    /// What is known about those messages.
    pub cited: Vec<Citation>,
    /// The words that name a file.
    pub files: Vec<(Range<usize>, Arc<FileLink>)>,
    /// The words that can open a safe HTTP(S) URL.
    pub web_links: Vec<(Range<usize>, String)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Text {
        inline: Inline,
        /// Level of a heading, 0 for ordinary text.
        heading: u8,
    },
    Code {
        language: String,
        text: String,
        spans: Vec<SyntaxSpan>,
    },
    Quote(Vec<Block>),
    List {
        start: Option<u32>,
        items: Vec<(Option<bool>, Vec<Block>)>,
    },
    Table(Vec<Vec<Inline>>),
    Rule,
}
/// What a Bot writes as the target of a link to a message, before its ID.
fn linked_message(url: &str) -> Option<&str> {
    let id = url.strip_prefix("alera-message:")?;
    let sound = !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    sound.then_some(id)
}
fn safe_web_link(value: &str) -> bool {
    url::Url::parse(value).ok().is_some_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    })
}
fn push(out: &mut Inline, text: &str, style: InlineStyle) {
    let start = out.text.len();
    out.text.push_str(text);
    let end = out.text.len();
    if start != end && style != InlineStyle::default() {
        if let Some((last, previous)) = out.spans.last_mut() {
            if last.end == start && *previous == style {
                last.end = end;
                return;
            }
        }
        out.spans.push((start..end, style));
    }
}
fn children(node: &Node) -> &[Node] {
    node.children().map(Vec::as_slice).unwrap_or_default()
}
fn inline(node: &Node, source: &str, out: &mut Inline, mut style: InlineStyle, depth: usize) {
    if depth >= 24 {
        if let Some(p) = node.position() {
            if let Some(text) = source.get(p.start.offset..p.end.offset) {
                push(out, text, style);
            }
        }
        return;
    }
    match node {
        Node::Text(n) => push(out, &n.value, style),
        Node::InlineCode(n) => {
            style.code = true;
            push(out, &n.value, style);
        }
        Node::Break(_) => push(out, "\n", style),
        Node::Html(n) => push(out, &n.value, style),
        Node::Image(n) => push(out, &format!("[Image: {}]", n.alt), style),
        Node::ImageReference(n) => push(out, &format!("[Image: {}]", n.alt), style),
        Node::Link(n) => {
            let mut link_style = style;
            link_style.link = true;
            let start = out.text.len();
            for child in &n.children {
                inline(child, source, out, link_style, depth + 1);
            }
            match linked_message(&n.url) {
                Some(id) => out.messages.push((start..out.text.len(), id.to_owned())),
                None if safe_web_link(&n.url) => {
                    if out.text[start..].trim().is_empty() {
                        push(out, &n.url, link_style);
                    }
                    out.web_links.push((start..out.text.len(), n.url.clone()));
                    push(out, &format!(" ({})", n.url), style);
                }
                None => push(out, &format!(" ({})", n.url), style),
            }
        }
        Node::Strong(_) | Node::Emphasis(_) | Node::Delete(_) | Node::LinkReference(_) => {
            style.bold |= matches!(node, Node::Strong(_));
            style.italic |= matches!(node, Node::Emphasis(_));
            style.strike |= matches!(node, Node::Delete(_));
            style.link |= matches!(node, Node::LinkReference(_));
            for child in children(node) {
                inline(child, source, out, style, depth + 1);
            }
        }
        _ if !children(node).is_empty() => {
            for child in children(node) {
                inline(child, source, out, style, depth + 1);
            }
        }
        _ => {
            if let Some(p) = node.position() {
                if let Some(text) = source.get(p.start.offset..p.end.offset) {
                    push(out, text, style);
                }
            }
        }
    }
}
fn line(node: &Node, source: &str) -> Inline {
    let mut result = Inline::default();
    inline(node, source, &mut result, InlineStyle::default(), 0);
    result
}
fn blocks(nodes: &[Node], source: &str, depth: usize) -> Vec<Block> {
    if depth >= 24 {
        return nodes
            .iter()
            .map(|n| Block::Text {
                inline: line(n, source),
                heading: 0,
            })
            .collect();
    }
    nodes
        .iter()
        .filter_map(|node| {
            Some(match node {
                Node::Code(n) => Block::Code {
                    language: n.lang.clone().unwrap_or_default(),
                    text: n.value.clone(),
                    spans: Vec::new(),
                },
                Node::Blockquote(n) => Block::Quote(blocks(&n.children, source, depth + 1)),
                Node::List(n) => Block::List {
                    start: if n.ordered {
                        Some(n.start.unwrap_or(1))
                    } else {
                        None
                    },
                    items: n
                        .children
                        .iter()
                        .filter_map(|item| match item {
                            Node::ListItem(n) => {
                                Some((n.checked, blocks(&n.children, source, depth + 1)))
                            }
                            _ => None,
                        })
                        .collect(),
                },
                Node::Table(n) => {
                    let rows: Vec<Vec<Inline>> = n
                        .children
                        .iter()
                        .map(|row| {
                            children(row)
                                .iter()
                                .map(|cell| line(cell, source))
                                .collect()
                        })
                        .collect();
                    if rows.iter().any(|row| row.len() > 32) {
                        Block::Text {
                            inline: line(node, source),
                            heading: 0,
                        }
                    } else {
                        Block::Table(rows)
                    }
                }
                Node::ThematicBreak(_) => Block::Rule,
                Node::Definition(_) => return None,
                _ => Block::Text {
                    inline: line(node, source),
                    heading: match node {
                        Node::Heading(heading) => heading.depth,
                        _ => 0,
                    },
                },
            })
        })
        .collect()
}
/// Explicit fence language only; never run syntax auto-detection.
fn code_language(language: &str) -> Option<&'static str> {
    if language.len() > 32 {
        return None;
    }
    Some(match language.trim().to_ascii_lowercase().as_str() {
        "dart" => "dart",
        "rust" | "rs" => "rs",
        "python" | "py" => "py",
        "javascript" | "js" | "jsx" | "mjs" => "js",
        "typescript" | "ts" | "tsx" => "ts",
        "json" | "jsonc" => "json",
        "yaml" | "yml" => "yaml",
        "ini" => "ini",
        "toml" => "toml",
        "go" => "go",
        "java" => "java",
        "kotlin" | "kt" => "kt",
        "csharp" | "c#" | "cs" => "cs",
        "c" => "c",
        "cpp" | "c++" => "cpp",
        "html" => "html",
        "xml" | "svg" => "xml",
        "css" => "css",
        "scss" => "scss",
        "php" => "php",
        "ruby" | "rb" => "rb",
        "bash" | "sh" | "shell" | "zsh" => "sh",
        "powershell" | "pwsh" | "ps1" => "ps1",
        "dos" => "bat",
        "sql" => "sql",
        "swift" => "swift",
        "lua" => "lua",
        "markdown" | "md" => "md",
        "diff" | "patch" => "diff",
        "dockerfile" => "Dockerfile",
        "cmake" => "CMake",
        "protobuf" | "proto" => "proto",
        "makefile" => "Makefile",
        _ => return None,
    })
}

/// Convert the existing editor's line-relative UTF-8 spans into exact
/// block-relative byte ranges. Keep original code, including all newlines.
fn highlight_code(text: &str, language: &str) -> Vec<SyntaxSpan> {
    if text.is_empty()
        || text.len() > MAX_CODE_BYTES
        || text
            .split('\n')
            .any(|line| line.len() > MAX_CODE_LINE_BYTES)
    {
        return Vec::new();
    }
    let Some(language) = code_language(language) else {
        return Vec::new();
    };
    let snapshot = SyntectBackend.highlight(SyntaxRequest {
        text,
        path: None,
        language: Some(language),
        theme_name: CODE_THEME,
    });
    if snapshot.language().is_none() {
        return Vec::new();
    }
    let mut spans = Vec::new();
    let mut offset = 0;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let visible_len = line.strip_suffix('\n').unwrap_or(line).len();
        for span in snapshot.line(index) {
            if spans.len() >= MAX_CODE_SPANS
                || span.range.start >= span.range.end
                || span.range.end > visible_len
                || !line.is_char_boundary(span.range.start)
                || !line.is_char_boundary(span.range.end)
            {
                return Vec::new();
            }
            let mut absolute = span.clone();
            absolute.range = (offset + span.range.start)..(offset + span.range.end);
            spans.push(absolute);
        }
        offset += line.len();
    }
    spans
}

fn highlight_blocks(blocks: &mut [Block], count: &mut usize, bytes: &mut usize) {
    for block in blocks {
        match block {
            Block::Code {
                language,
                text,
                spans,
            } if *count < MAX_CODE_BLOCKS
                && text.len() <= MAX_CODE_BYTES
                && *bytes + text.len() <= MAX_CODE_MESSAGE_BYTES =>
            {
                *count += 1;
                *bytes += text.len();
                *spans = highlight_code(text, language);
            }
            Block::Quote(children) => highlight_blocks(children, count, bytes),
            Block::List { items, .. } => {
                for (_, children) in items {
                    highlight_blocks(children, count, bytes);
                }
            }
            _ => {}
        }
    }
}

/// The UI can render Markdown structure immediately and defer grammar work.
pub fn parse_unhighlighted(source: &str) -> Vec<Block> {
    if source.len() <= 65536 {
        if let Ok(root) = markdown::to_mdast(source, &markdown::ParseOptions::gfm()) {
            let rendered = blocks(children(&root), source, 0);
            if !rendered.is_empty() {
                return rendered;
            }
        }
    }
    vec![Block::Text {
        inline: Inline {
            text: source.to_owned(),
            ..Default::default()
        },
        heading: 0,
    }]
}

pub fn has_code(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| match block {
        Block::Code { language, text, .. } => {
            code_language(language).is_some() && !text.is_empty() && text.len() <= MAX_CODE_BYTES
        }
        Block::Quote(children) => has_code(children),
        Block::List { items, .. } => items.iter().any(|(_, children)| has_code(children)),
        _ => false,
    })
}

pub fn apply_code_highlighting(blocks: &mut [Block]) {
    highlight_blocks(blocks, &mut 0, &mut 0);
}

pub fn parse(source: &str) -> Vec<Block> {
    let mut result = parse_unhighlighted(source);
    apply_code_highlighting(&mut result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn management_deferred_highlighting_preserves_markdown_structure() {
        let source = "> ~~~rust\n> let n = 42;\n> ~~~\n\n**Done**";
        let mut plain = parse_unhighlighted(source);
        assert!(has_code(&plain));
        let Block::Quote(children) = &plain[0] else {
            panic!("expected quote")
        };
        assert!(
            matches!(&children[0], Block::Code { spans, text, .. } if spans.is_empty() && text == "let n = 42;")
        );
        apply_code_highlighting(&mut plain);
        assert_eq!(plain, parse(source));
        assert!(!has_code(&parse_unhighlighted("~~~unknown\nraw\n~~~")));
    }
    #[test]
    fn management_code_highlight_preserves_unicode_ranges_and_plain_fallback() {
        let text = "fn main() {\n    let name = \"你好 😀\";\n    // comment\n    println!(\"{}\", name);\n}";
        let spans = highlight_code(text, "RS");
        assert!(!spans.is_empty());
        assert!(
            spans
                .iter()
                .map(|s| s.rgb)
                .collect::<std::collections::HashSet<_>>()
                .len()
                > 1
        );
        let mut previous = 0;
        for span in &spans {
            assert!(span.range.start >= previous);
            assert!(span.range.end <= text.len());
            assert!(text.get(span.range.clone()).is_some());
            previous = span.range.end;
        }
        for language in ["", "text", "unknown-agent-fence"] {
            assert!(highlight_code(text, language).is_empty());
        }
        assert!(highlight_code(&"x".repeat(MAX_CODE_LINE_BYTES + 1), "rust").is_empty());
        assert!(highlight_code(&"x\n".repeat(MAX_CODE_BYTES / 2 + 1), "rust").is_empty());
    }
    #[test]
    fn management_code_highlight_budget_retains_every_fence() {
        let source = (0..10)
            .map(|i| format!("~~~rust\nlet n = {i};\n~~~"))
            .collect::<Vec<_>>()
            .join("\n\n");
        let result = parse(&source);
        assert_eq!(result.len(), 10);
        for (i, block) in result.iter().enumerate() {
            let Block::Code { text, spans, .. } = block else {
                panic!("expected code");
            };
            assert_eq!(text, &format!("let n = {i};"));
            assert_eq!(spans.is_empty(), i >= MAX_CODE_BLOCKS);
        }
    }
    #[test]
    fn management_links_separate_message_and_web_targets() {
        let source = "See [the **plan**](alera-message:0a-1), [docs](https://a.test) and [x](alera-message:../y).";
        let Block::Text { inline, .. } = &parse(source)[0] else {
            panic!("no text");
        };
        assert!(inline.text.starts_with("See the plan, docs (https://a.test) and x ("));
        assert_eq!(inline.messages, [(4..12, "0a-1".to_owned())]);
        assert_eq!(inline.web_links, [(14..18, "https://a.test".to_owned())]);
        assert!(!safe_web_link("https://user:secret@a.test"));
    }
    #[test]
    fn safe_markdown_renders_structured_content_and_inert_links() {
        let source = "# Title\n\n**Bold** and `inline` and [link](https://example.test) ![alt](https://example.test/remote.png)\n\n> quote\n\n- [x] done\n- todo\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n~~~rust\nlet a = 1;\n~~~\n\n<script>literal</script>";
        let result = parse(source);
        assert!(matches!(&result[0], Block::Text { heading: 1, .. }));
        let Block::Text { inline, .. } = &result[1] else {
            panic!()
        };
        assert!(inline.spans.iter().any(|(_, s)| s.bold));
        assert!(inline.spans.iter().any(|(_, s)| s.code));
        assert!(inline.text.contains("link (https://example.test)"));
        assert!(inline.text.contains("[Image: alt]"));
        assert!(!inline.text.contains("remote.png"));
        assert!(matches!(&result[2], Block::Quote(_)));
        assert!(matches!(&result[3], Block::List{items,..} if items[0].0 == Some(true)));
        assert!(matches!(&result[4], Block::Table(rows) if rows.len() == 2));
        assert!(
            matches!(&result[5], Block::Code{language,text,..} if language=="rust" && text=="let a = 1;")
        );
        assert!(
            matches!(&result[6], Block::Text{inline,..} if inline.text.contains("<script>literal</script>"))
        );
    }
    #[test]
    fn incomplete_streamed_fence_remains_copyable() {
        let result = parse("~~~sh\nprintf test");
        assert!(
            matches!(&result[0], Block::Code{language,text,..} if language=="sh" && text=="printf test")
        );
    }
}
