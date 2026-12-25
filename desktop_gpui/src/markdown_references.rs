//! Pure rules of the Markdown preview: which local file a link or image means,
//! which heading a `#fragment` means, and which `$` really starts a formula.
use markdown::{mdast::Node, to_mdast, Constructs, ParseOptions};
use std::io;
use std::path::{Component, Path, PathBuf};

/// Classic's workspace text limit.
const MAX_PREVIEW_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownReference {
    /// Relative to the workspace folder.
    pub path: PathBuf,
    pub fragment: Option<String>,
}

pub fn is_markdown_path(path: &Path) -> bool {
    has_extension(path, &["md", "markdown"])
}

/// `.mermain` is the spelling Classic registered first; both stay supported.
pub fn is_diagram_path(path: &Path) -> bool {
    has_extension(path, &["mmd", "mermain"])
}

pub fn is_previewable(path: &Path) -> bool {
    is_markdown_path(path) || is_diagram_path(path)
}

/// Read a workspace file. Links must not lead out of the workspace.
pub fn read_text(root: &Path, relative: &Path) -> io::Result<String> {
    let path = contained_file(root, relative)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "File not found"))?;
    if path.metadata()?.len() > MAX_PREVIEW_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "File cannot be previewed"));
    }
    Ok(crate::text_encoding::TextEncoding::decode(&std::fs::read(path)?, None)?.text)
}

fn contained_file(root: &Path, relative: &Path) -> Option<PathBuf> {
    let root = dunce::canonicalize(root).ok()?;
    dunce::canonicalize(root.join(relative)).ok().filter(|path| path.starts_with(&root) && path.is_file())
}

/// Case-insensitive matches as byte ranges of `text`.
pub fn search(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    regex::RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()
        .map(|pattern| pattern.find_iter(text).map(|hit| hit.range()).collect())
        .unwrap_or_default()
}

pub fn is_diagram_fence(language: &str) -> bool {
    ["mermaid", "mmd", "merman"].iter().any(|known| language.trim().eq_ignore_ascii_case(known))
}

fn has_extension(path: &Path, known: &[&str]) -> bool {
    path.extension().and_then(|value| value.to_str())
        .is_some_and(|value| known.iter().any(|known| value.eq_ignore_ascii_case(known)))
}

pub fn is_web_link(url: &str) -> bool {
    let url = url.trim_start().to_ascii_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme))
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|byte| (*byte as char).to_digit(16));
        match (bytes[index], hex(index + 1), hex(index + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                index += 3;
            }
            (byte, ..) => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// The workspace file a relative URL names. `/x` starts at the workspace
/// folder; anything with a scheme, a drive or a way out is refused.
fn workspace_path(folder: &Path, raw: &str) -> Option<PathBuf> {
    let decoded = percent_decode(raw)?.replace('\\', "/");
    if decoded.is_empty() || decoded.starts_with("//") || decoded.split('/').next()?.contains(':') {
        return None;
    }
    let joined = match decoded.strip_prefix('/') {
        Some(from_root) => PathBuf::from(from_root),
        None => folder.join(&decoded),
    };
    let mut normal = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::Normal(part) => normal.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normal.pop() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    (!normal.as_os_str().is_empty()).then_some(normal)
}

/// `current` is the open file, relative to the workspace folder.
pub fn resolve_reference(current: &Path, url: &str) -> Option<MarkdownReference> {
    let url = url.trim();
    let (path, fragment) = url.split_once('#').map_or((url, None), |(path, rest)| (path, Some(rest)));
    let path = path.split('?').next().unwrap_or_default();
    let path = if path.is_empty() {
        fragment?;
        current.to_path_buf()
    } else {
        workspace_path(current.parent().unwrap_or(Path::new("")), path)?
    };
    if !is_markdown_path(&path) {
        return None;
    }
    let fragment = fragment.map(str::trim).filter(|text| !text.is_empty()).and_then(percent_decode);
    Some(MarkdownReference { path, fragment })
}

/// An existing image inside the workspace.
pub fn local_image(root: &Path, current: &Path, url: &str) -> Option<PathBuf> {
    let path = url.trim().split(['?', '#']).next().unwrap_or_default();
    let relative = workspace_path(current.parent().unwrap_or(Path::new("")), path)?;
    contained_file(root, &relative)
}

/// GitHub's heading slug, except that repeated hyphens and underscores are
/// compared loosely, so links written for Classic and for GitHub both work.
fn slug(text: &str) -> String {
    let mut slug = String::new();
    for ch in text.trim().chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            slug.push(ch);
        } else if (ch.is_whitespace() || ch == '-') && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_owned()
}

struct Heading {
    depth: u8,
    start: usize,
    end: usize,
    slug: String,
}

fn headings(content: &str) -> Vec<Heading> {
    let options = ParseOptions {
        constructs: Constructs { frontmatter: true, ..Constructs::gfm() },
        ..ParseOptions::gfm()
    };
    let Ok(tree) = to_mdast(content, &options) else { return Vec::new() };
    let mut found: Vec<Heading> = Vec::new();
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for node in tree.children().into_iter().flatten() {
        let Node::Heading(heading) = node else { continue };
        let Some(position) = &heading.position else { continue };
        let mut name = slug(&node.to_string());
        let repeats = seen.entry(name.clone()).or_default();
        if *repeats > 0 {
            name = format!("{name}-{repeats}");
        }
        *repeats += 1;
        found.push(Heading {
            depth: heading.depth, start: position.start.offset, end: position.end.offset, slug: name,
        });
    }
    found
}

/// Source range of the heading a fragment names.
pub fn heading_range(content: &str, fragment: &str) -> Option<std::ops::Range<usize>> {
    let target = slug(fragment);
    headings(content).into_iter().find(|heading| heading.slug == target).map(|heading| heading.start..heading.end)
}

/// The named heading and everything below it, or all text without a fragment.
pub fn reference_section<'a>(content: &'a str, fragment: Option<&str>) -> Option<&'a str> {
    let Some(fragment) = fragment else { return Some(content) };
    let target = slug(fragment);
    let headings = headings(content);
    let index = headings.iter().position(|heading| heading.slug == target)?;
    let end = headings[index + 1..].iter().find(|next| next.depth <= headings[index].depth)
        .map_or(content.len(), |next| next.start);
    Some(content[headings[index].start..end].trim_end())
}

/// Classic also reads `\(x\)` and `\[x\]`, which CommonMark treats as escaped
/// brackets. Rewrite them to dollar delimiters outside code.
pub fn normalize_formula_delimiters(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut fence: Option<(char, usize)> = None;
    let mut rest = content;
    let mut line_start = true;
    while !rest.is_empty() {
        if line_start {
            let line = &rest[..rest.find('\n').map_or(rest.len(), |end| end + 1)];
            let marker = line.trim_start_matches([' ', '\t', '>']);
            let kind = marker.chars().next().filter(|ch| matches!(ch, '`' | '~'));
            let length = kind.map_or(0, |kind| marker.chars().take_while(|ch| *ch == kind).count());
            let closes = |(open, size)| Some(open) == kind && length >= size && marker.trim_end().chars().all(|ch| ch == open);
            let inside = fence.is_some();
            match fence {
                Some(open) if closes(open) => fence = None,
                None if length >= 3 && !(kind == Some('`') && marker[length..].contains('`')) => {
                    fence = kind.map(|kind| (kind, length));
                }
                _ => {}
            }
            if inside || fence.is_some() {
                out.push_str(line);
                rest = &rest[line.len()..];
                continue;
            }
            line_start = false;
        }
        if rest.starts_with('`') {
            let ticks = rest.len() - rest.trim_start_matches('`').len();
            let end = code_span_end(&rest[ticks..], ticks).map_or(ticks, |end| ticks + end);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if let Some((formula, length)) = bracket_formula(rest) {
            out.push_str(&formula);
            rest = &rest[length..];
            continue;
        }
        let mut chars = rest.chars();
        let ch = chars.next().expect("text is not empty");
        out.push(ch);
        line_start = ch == '\n';
        if ch == '\\' && !matches!(chars.as_str().chars().next(), None | Some('\n')) {
            out.push(chars.next().expect("checked above"));
        }
        rest = chars.as_str();
    }
    out
}

fn code_span_end(text: &str, ticks: usize) -> Option<usize> {
    let mut at = 0;
    let paragraph = text.find("\n\n").unwrap_or(text.len());
    while let Some(found) = text[at..paragraph].find('`') {
        let start = at + found;
        let run = text[start..].len() - text[start..].trim_start_matches('`').len();
        if run == ticks {
            return Some(start + run);
        }
        at = start + run;
    }
    None
}

fn bracket_formula(text: &str) -> Option<(String, usize)> {
    let (close, display) = if text.starts_with(r"\(") { (r"\)", false) } else if text.starts_with(r"\[") { (r"\]", true) } else { return None };
    let end = text.find(close)?;
    let body = &text[2..end];
    let length = end + 2;
    let blank_line = body.lines().skip(1).any(|line| line.trim().is_empty()) && body.trim().contains('\n')
        && body.trim().lines().any(|line| line.trim().is_empty());
    if body.trim().is_empty() || body.contains(['`', '$']) || blank_line || text[length..].starts_with('(') {
        return None;
    }
    let own_lines = body.trim_start_matches([' ', '\t', '\r']).starts_with('\n')
        && body.trim_end_matches([' ', '\t', '>']).ends_with('\n');
    let formula = if display && own_lines {
        format!("$${body}$$")
    } else {
        let line = body.split_whitespace().collect::<Vec<_>>().join(" ");
        if display { format!("$${line}$$") } else { format!("${line}$") }
    };
    Some((formula, length))
}

/// Prose such as "from $5 to $10" also parses as math, so single dollars
/// follow Pandoc's rule. `after` is the text behind the closing delimiter.
pub fn is_formula(source: &str, after: &str) -> bool {
    if source.len() > 4 && source.starts_with("$$") && source.ends_with("$$") {
        return true;
    }
    let Some(inner) = source.strip_prefix('$').and_then(|text| text.strip_suffix('$')) else { return false };
    !inner.is_empty() && !inner.starts_with(char::is_whitespace) && !inner.ends_with(char::is_whitespace)
        && !after.starts_with(|ch: char| ch.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_stay_inside_the_workspace() {
        let current = Path::new("docs/guide/start.md");
        let resolve = |url| resolve_reference(current, url).map(|found| (found.path, found.fragment));
        assert_eq!(resolve("../API%20notes.md#Set%20Up"), Some((Path::new("docs/API notes.md").into(), Some("Set Up".into()))));
        assert_eq!(resolve("#intro"), Some((current.into(), Some("intro".into()))));
        assert_eq!(resolve("/README.md"), Some(("README.md".into(), None)));
        for refused in ["../../../secret.md", "https://a.b/c.md", "file:///c:/x.md", "C:/x.md", r"\\host\x.md", "image.png", ""] {
            assert_eq!(resolve(refused), None, "{refused}");
        }
    }

    #[test]
    fn images_are_read_only_inside_the_workspace() {
        let outside = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(outside.path()).unwrap().join("project");
        std::fs::create_dir_all(root.join("docs")).unwrap();
        std::fs::write(outside.path().join("secret.png"), b"x").unwrap();
        let image = root.join("docs").join("圖 片.png");
        std::fs::write(&image, b"x").unwrap();
        let page = Path::new("docs/a.md");
        assert_eq!(local_image(&root, page, "%E5%9C%96%20%E7%89%87.png"), Some(image.clone()));
        assert_eq!(local_image(&root, page, "/docs/圖 片.png?raw=1"), Some(image));
        assert_eq!(local_image(&root, page, "../../secret.png"), None);
        assert!(read_text(&root, Path::new("../secret.png")).is_err());
        assert_eq!(local_image(&root, page, "https://example.com/a.png"), None);
    }

    #[test]
    fn fragments_find_headings_and_their_sections() {
        let text = "---\ntitle: x\n---\n# One\na\n```\n# Not a heading\n```\n## Set-up & *run* it\nb\n### Deep\nc\n## 安裝 步驟\nd\n## One\ne\n";
        let section = |name| reference_section(text, Some(name));
        assert_eq!(section("set-up--run-it"), Some("## Set-up & *run* it\nb\n### Deep\nc"));
        assert_eq!(section("Set-up-run-it"), section("set-up--run-it"));
        assert_eq!(section("安裝-步驟"), Some("## 安裝 步驟\nd"));
        assert_eq!(section("one-1"), Some("## One\ne"));
        assert_eq!(section("not-a-heading"), None);
        assert_eq!(reference_section(text, None), Some(text));
        assert_eq!(&text[heading_range(text, "deep").unwrap()], "### Deep");
    }

    #[test]
    fn formula_brackets_change_only_outside_code() {
        let same = |text: &str| assert_eq!(normalize_formula_delimiters(text), text);
        assert_eq!(normalize_formula_delimiters(r"a \( x^2 \) b"), "a $x^2$ b");
        assert_eq!(normalize_formula_delimiters("\\[ a\n b \\]\nz"), "$$a b$$\nz");
        assert_eq!(normalize_formula_delimiters("\\[\na\n\\]"), "$$\na\n$$");
        assert_eq!(normalize_formula_delimiters("```\n\\(x\\)\n```\n\\(y\\)"), "```\n\\(x\\)\n```\n$y$");
        same(r"`\(x\)` and ``\[y\]``");
        same(r"\[text\](link) \\(x\\) \( \)");
        same("中文\\\n~~~\n\\(x\\)\n~~~\n");
        assert!(is_formula("$x$", ", y") && is_formula("$$ x $$", ""));
        assert!(!is_formula("$5 and $", "10") && !is_formula("$ x $", "") && !is_formula("$x$", "0"));
    }

    #[test]
    fn search_ranges_are_valid_for_text_whose_lowercase_has_another_length() {
        let text = "İx ABC abc";
        let hits = search(text, " abc ");
        assert_eq!(hits.iter().map(|hit| &text[hit.clone()]).collect::<Vec<_>>(), ["ABC", "abc"]);
        assert!(search(text, "  ").is_empty());
    }

    #[test]
    fn file_and_fence_kinds() {
        assert!(is_markdown_path(Path::new("README.MD")) && !is_markdown_path(Path::new("a.mdx")));
        assert!(is_diagram_path(Path::new("a.mmd")) && is_diagram_fence("Mermaid") && !is_diagram_fence("rust"));
        assert!(is_web_link("https://example.com") && !is_web_link("file:///c:/x.exe") && !is_web_link("x.md"));
    }
}
