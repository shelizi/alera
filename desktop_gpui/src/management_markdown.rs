//! Local text-only Markdown projection for management chat. No external
//! resource resolution, HTML rendering, link activation or tool execution.
use markdown::mdast::Node;
use std::ops::Range;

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
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Text {
        inline: Inline,
        heading: bool,
    },
    Code {
        language: String,
        text: String,
    },
    Quote(Vec<Block>),
    List {
        start: Option<u32>,
        items: Vec<(Option<bool>, Vec<Block>)>,
    },
    Table(Vec<Vec<Inline>>),
    Rule,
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
            for child in &n.children {
                inline(child, source, out, link_style, depth + 1);
            }
            push(out, &format!(" ({})", n.url), style);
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
                heading: false,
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
                            heading: false,
                        }
                    } else {
                        Block::Table(rows)
                    }
                }
                Node::ThematicBreak(_) => Block::Rule,
                Node::Definition(_) => return None,
                _ => Block::Text {
                    inline: line(node, source),
                    heading: matches!(node, Node::Heading(_)),
                },
            })
        })
        .collect()
}
pub fn parse(source: &str) -> Vec<Block> {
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
            spans: vec![],
        },
        heading: false,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_markdown_renders_structured_content_and_inert_links() {
        let source = "# Title\n\n**Bold** and `inline` and [link](https://example.test) ![alt](https://example.test/remote.png)\n\n> quote\n\n- [x] done\n- todo\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n~~~rust\nlet a = 1;\n~~~\n\n<script>literal</script>";
        let result = parse(source);
        assert!(matches!(&result[0], Block::Text { heading: true, .. }));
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
            matches!(&result[5], Block::Code{language,text} if language=="rust" && text=="let a = 1;")
        );
        assert!(
            matches!(&result[6], Block::Text{inline,..} if inline.text.contains("<script>literal</script>"))
        );
    }
    #[test]
    fn incomplete_streamed_fence_remains_copyable() {
        let result = parse("~~~sh\nprintf test");
        assert!(
            matches!(&result[0], Block::Code{language,text} if language=="sh" && text=="printf test")
        );
    }
}
