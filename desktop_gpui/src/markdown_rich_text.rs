//! Markdown as HTML that Word, Outlook and mail composers accept, together
//! with readable plain text. Raw HTML in the source is never passed on.
use crate::markdown_references::{is_diagram_fence, is_formula, normalize_formula_delimiters};
use base64::Engine as _;
use markdown::{mdast::Node, to_html_with_options, to_mdast, CompileOptions, Constructs, Options, ParseOptions};
use regex::{Captures, Regex};
use std::sync::LazyLock;

/// Classic's limits, so that a large document does not freeze the target app.
const MAX_IMAGES: usize = 24;
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 12 * 1024 * 1024;
/// Private-use character standing in for a source `<br>`.
const LINE_BREAK: char = '\u{f8f1}';

#[derive(Debug, PartialEq, Eq)]
pub struct RichText {
    pub html: String,
    pub plain: String,
}

static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<img src="([^"]*)" alt="([^"]*)"[^>]*>"#).unwrap());
static FENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)<pre><code class="language-([^"]*)">(.*?)</code></pre>"#).unwrap());
static STYLED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<(h[1-6]|p|table|th|td|blockquote|pre|code|ul|ol)([\s>])").unwrap());
static HREF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#" href="([^"]*)""#).unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static CELL_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"</t[hd]>\s*").unwrap());
static STRUCTURE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:<tr>|</?(?:table|thead|tbody|ul|ol)>)\n?").unwrap());
static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<br />\n?").unwrap());
static BLOCK_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"</(?:tr|p|h[1-6]|li|pre|blockquote)>\n?").unwrap());
static BLANK_LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").unwrap());

fn style(tag: &str) -> &'static str {
    match tag {
        "h1" => "font-size:24pt;font-weight:700;margin:14pt 0 8pt",
        "h2" => "font-size:18pt;font-weight:700;margin:12pt 0 6pt",
        "h3" => "font-size:14pt;font-weight:700;margin:10pt 0 5pt",
        "h4" | "h5" | "h6" => "font-size:12pt;font-weight:700;margin:8pt 0 4pt",
        "p" => "margin:0 0 8pt;line-height:1.45",
        "table" => "border-collapse:collapse;border-spacing:0;margin:8pt 0",
        "th" => "border:1px solid #aeb4bf;padding:5px 9px;font-weight:700;background:#eceff3",
        "td" => "border:1px solid #aeb4bf;padding:5px 9px",
        "blockquote" => "border-left:3px solid #aeb4bf;padding-left:12px;margin-left:6px;color:#555",
        "pre" => "font-family:Consolas,monospace;white-space:pre-wrap;background:#f2f3f5;padding:10px",
        "code" => "font-family:Consolas,monospace",
        _ => "margin:5pt 0;padding-left:22pt",
    }
}

fn decode(text: &str) -> String {
    text.replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn mark_line_breaks(node: &Node, found: &mut Vec<std::ops::Range<usize>>) {
    if let Node::Html(html) = node {
        let tag = html.value.to_ascii_lowercase().replace([' ', '/'], "");
        if let Some(position) = html.position.as_ref().filter(|_| tag == "<br>") {
            found.push(position.start.offset..position.end.offset);
        }
    }
    for child in node.children().into_iter().flatten() {
        mark_line_breaks(child, found);
    }
}

/// Formulas have no HTML form that these programs share, so their LaTeX is
/// kept as written instead of being read as Markdown escapes.
fn keep_formulas(markdown: &str) -> String {
    fn visit(node: &Node, source: &str, found: &mut Vec<std::ops::Range<usize>>) {
        if let Node::InlineMath(_) | Node::Math(_) = node {
            if let Some(position) = node.position() {
                let range = position.start.offset..position.end.offset;
                if matches!(node, Node::Math(_)) || is_formula(&source[range.clone()], &source[range.end..]) {
                    found.push(range);
                }
            }
        }
        for child in node.children().into_iter().flatten() {
            visit(child, source, found);
        }
    }
    let mut source = normalize_formula_delimiters(markdown);
    let mut found = Vec::new();
    let options = ParseOptions {
        constructs: Constructs { frontmatter: true, math_flow: true, math_text: true, ..Constructs::gfm() },
        ..ParseOptions::gfm()
    };
    if let Ok(tree) = to_mdast(&source, &options) {
        visit(&tree, &source, &mut found);
    }
    for range in found.into_iter().rev() {
        let escaped = source[range.clone()].chars().flat_map(|ch| {
            ch.is_ascii_punctuation().then_some('\\').into_iter().chain([ch])
        }).collect::<String>();
        source.replace_range(range, &escaped);
    }
    source
}

#[derive(Default)]
struct Media {
    count: usize,
    bytes: usize,
}

impl Media {
    fn embed(&mut self, alt: &str, load: impl FnOnce() -> Option<Vec<u8>>) -> Option<String> {
        if self.count >= MAX_IMAGES {
            return None;
        }
        let bytes = load()?;
        let kind = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { "png" } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) { "jpeg" } else { return None };
        if bytes.len() > MAX_IMAGE_BYTES || self.bytes + bytes.len() > MAX_TOTAL_BYTES {
            return None;
        }
        self.count += 1;
        self.bytes += bytes.len();
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        Some(format!(r#"<img src="data:image/{kind};base64,{data}" alt="{alt}" />"#))
    }
}

/// `image` receives a source URL, `diagram` a Mermaid source; both answer with
/// PNG or JPEG bytes. Without an answer the label or the source text stays.
pub fn rich_text(
    markdown: &str, mut image: impl FnMut(&str) -> Option<Vec<u8>>, mut diagram: impl FnMut(&str) -> Option<Vec<u8>>,
) -> RichText {
    let parse = || ParseOptions { constructs: Constructs { frontmatter: true, ..Constructs::gfm() }, ..ParseOptions::gfm() };
    let mut source = keep_formulas(&markdown.replace(LINE_BREAK, ""));
    let mut breaks = Vec::new();
    if let Ok(tree) = to_mdast(&source, &parse()) {
        mark_line_breaks(&tree, &mut breaks);
    }
    for range in breaks.into_iter().rev() {
        source.replace_range(range, LINE_BREAK.encode_utf8(&mut [0; 4]));
    }
    let options = Options { parse: parse(), compile: CompileOptions { gfm_tagfilter: false, ..CompileOptions::gfm() } };
    let html = to_html_with_options(&source, &options).unwrap_or_default();
    let mut media = Media::default();
    let html = FENCE.replace_all(&html, |found: &Captures| {
        is_diagram_fence(&found[1]).then(|| media.embed("Mermaid diagram", || diagram(&decode(&found[2])))).flatten()
            .unwrap_or_else(|| found[0].to_owned())
    });
    let html = IMAGE.replace_all(&html, |found: &Captures| {
        // A diagram embedded above is already complete.
        if found[1].starts_with("data:image/png;base64,") && &found[2] == "Mermaid diagram" {
            return found[0].to_owned();
        }
        let alt = if found[2].is_empty() { "Image" } else { &found[2] };
        media.embed(&found[2], || image(&decode(&found[1]))).unwrap_or_else(|| {
            // A web image still loads from where it is.
            let url = found[1].to_ascii_lowercase();
            if url.starts_with("https://") || url.starts_with("http://") { found[0].to_owned() } else { format!("<span>[Image: {alt}]</span>") }
        })
    });
    // Paths of this computer mean nothing elsewhere.
    let html = HREF.replace_all(&html, |found: &Captures| {
        if crate::markdown_references::is_web_link(&found[1]) { found[0].to_owned() } else { String::new() }
    });
    let html = html.replace(LINE_BREAK, "<br />");
    let plain = plain_text(&html);
    let html = STYLED.replace_all(&html, |found: &Captures| format!(r#"<{} style="{}"{}"#, &found[1], style(&found[1]), &found[2]));
    RichText { html: html.into_owned(), plain }
}

fn plain_text(html: &str) -> String {
    static EMBEDDED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<img [^>]*alt="([^"]*)"[^>]*>"#).unwrap());
    let text = EMBEDDED.replace_all(html, "[Image: $1]");
    let text = CELL_END.replace_all(&text, "\t");
    let text = BREAK.replace_all(&text, "\n");
    let text = STRUCTURE.replace_all(&text, "");
    let text = BLOCK_END.replace_all(&text, "\n");
    let text = text.replace("<li>", "• ").replace("<hr />", "\n");
    let text = decode(&TAG.replace_all(&text, ""));
    let text = text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
    BLANK_LINES.replace_all(&text, "\n\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nx";

    fn plain(markdown: &str) -> RichText {
        rich_text(markdown, |_| None, |_| None)
    }

    #[test]
    fn formatting_survives_as_inline_styles_and_readable_text() {
        let rich = plain("---\nsecret: 1\n---\n# 標題\n\n| A | B |\n|---|---|\n| 1<br>2 | `<b>` |\n\n- x & y\n");
        for part in ["<h1 style=\"font-size:24pt", "<th style=", "1<br />2", "&lt;b&gt;", "<li>x &amp; y"] {
            assert!(rich.html.contains(part), "{part}: {}", rich.html);
        }
        assert!(!rich.html.contains("secret"));
        assert!(rich.plain.starts_with("標題"), "{}", rich.plain);
        assert!(rich.plain.contains("A\tB\n1\n2\t<b>") && rich.plain.contains("• x & y"), "{}", rich.plain);
    }

    #[test]
    fn formulas_keep_their_latex() {
        let rich = plain("a \\(\\frac{a}{b}\\) $x_1 * y_1$, $5 and $10 *off*\n\n$$e^{-x}\\,dx$$\n");
        assert_eq!(rich.plain, "a $\\frac{a}{b}$ $x_1 * y_1$, $5 and $10 off\n$$e^{-x}\\,dx$$");
    }

    #[test]
    fn untrusted_html_and_local_paths_are_not_copied() {
        let rich = plain("<script>x()</script>\n\na <b onclick=\"x\">b</b> [l](file:///c:/x) [m](a.md) [w](https://e.com)\n");
        assert!(!rich.html.contains("<script") && !rich.html.contains("<b "), "{}", rich.html);
        assert!(!rich.html.contains("file:") && !rich.html.contains("a.md"));
        assert!(rich.html.contains("href=\"https://e.com\""));
    }

    #[test]
    fn media_is_embedded_or_named() {
        let text = "![圖](a%20b.png) ![gone](c.png)\n\n```mermaid\nA-->B\n```\n\n```mermaid\nbad\n```\n";
        let mut asked = Vec::new();
        let rich = rich_text(text, |url| { asked.push(url.to_owned()); url.starts_with('a').then(|| PNG.to_vec()) },
            |source| (source == "A-->B\n").then(|| PNG.to_vec()));
        assert_eq!(asked, ["a%20b.png", "c.png"]);
        assert_eq!(rich.html.matches("data:image/png;base64,").count(), 2, "{}", rich.html);
        assert!(rich.html.contains("[Image: gone]") && rich.html.contains("bad"));
        assert!(rich.plain.contains("[Image: 圖] [Image: gone]") && rich.plain.contains("[Image: Mermaid diagram]"));
    }
}
