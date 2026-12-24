//! Markdown and Mermaid preview rules, matching Classic's
//! `workspace_markdown_viewer_surface.dart`. No UI and no window access.
use crate::editor_text_encoding;
use std::io;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

/// Classic's workspace text limit.
const MAX_PREVIEW_BYTES: u64 = 10 * 1024 * 1024;
const MAX_DIAGRAM_BYTES: usize = 256 * 1024;

fn extension(path: &Path) -> String {
    path.extension().map(|value| value.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

pub fn is_markdown(path: &Path) -> bool {
    extension(path) == "md"
}

pub fn is_mermaid_file(path: &Path) -> bool {
    matches!(extension(path).as_str(), "mmd" | "mermain")
}

pub fn is_previewable(path: &Path) -> bool {
    is_markdown(path) || is_mermaid_file(path)
}

pub fn is_mermaid_fence(language: &str) -> bool {
    let name = language.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    matches!(name.as_str(), "mermaid" | "mmd" | "merman")
}

/// A diagram file is shown as a document with one diagram.
pub fn preview_markdown(path: &Path, text: &str) -> String {
    if !is_mermaid_file(path) {
        return text.to_owned();
    }
    let mut fence = String::from("```");
    while text.contains(&fence) {
        fence.push('`');
    }
    format!("{fence}mermaid\n{}\n{fence}\n", text.trim_end())
}

/// Read a workspace file. Links must not lead out of the workspace.
pub fn read_text(root: &Path, relative: &Path) -> io::Result<String> {
    let path = contained_file(root, relative)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "File not found"))?;
    if path.metadata()?.len() > MAX_PREVIEW_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "File cannot be previewed"));
    }
    Ok(editor_text_encoding::decode(&std::fs::read(path)?, None)?.0)
}

fn contained_file(root: &Path, relative: &Path) -> Option<PathBuf> {
    let root = dunce::canonicalize(root).ok()?;
    let path = dunce::canonicalize(root.join(relative)).ok()?;
    (path.starts_with(&root) && path.is_file()).then_some(path)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownReference {
    pub relative: PathBuf,
    pub fragment: Option<String>,
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = bytes.get(index + 1..index + 3).and_then(|pair| std::str::from_utf8(pair).ok())?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

/// A relative target beside `current`, or None when it leaves the workspace.
fn relative_target(current: &Path, raw: &str) -> Option<PathBuf> {
    let raw = percent_decode(raw)?.replace('\\', "/");
    if raw.starts_with('/') || raw.contains(':') {
        return None;
    }
    let mut target = current.parent().unwrap_or(Path::new("")).to_path_buf();
    for part in Path::new(&raw).components() {
        match part {
            Component::Normal(name) => target.push(name),
            Component::CurDir => {}
            Component::ParentDir if target.pop() => {}
            _ => return None,
        }
    }
    Some(target)
}

pub fn resolve_reference(current: &Path, url: &str) -> Option<MarkdownReference> {
    let url = url.trim();
    let (path, fragment) = url.split_once('#').map_or((url, ""), |(path, fragment)| (path, fragment));
    let path = path.split('?').next().unwrap_or_default();
    let relative = if path.is_empty() { current.to_path_buf() } else { relative_target(current, path)? };
    if !is_markdown(&relative) {
        return None;
    }
    let fragment = match fragment.trim() {
        "" => None,
        value => Some(percent_decode(value)?),
    };
    Some(MarkdownReference { relative, fragment })
}

/// Only web addresses open outside Alera.
pub fn is_web_url(url: &str) -> bool {
    url::Url::parse(url.trim())
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|host| !host.is_empty()))
}

/// Local images are read only from inside the workspace.
pub fn local_image(root: &Path, current: &Path, url: &str) -> Option<PathBuf> {
    let path = url.trim().split(['?', '#']).next().unwrap_or_default();
    contained_file(root, &relative_target(current, path)?)
}

pub fn heading_slug(heading: &str) -> String {
    let mut slug = String::new();
    for character in heading.trim().to_lowercase().chars() {
        if character.is_whitespace() || character == '-' {
            if !slug.ends_with('-') {
                slug.push('-');
            }
        } else if character.is_alphanumeric() {
            slug.push(character);
        }
    }
    slug
}

/// Heading lines outside code fences, as (offset, level, slug).
fn headings(content: &str) -> Vec<(usize, usize, String)> {
    let mut found = Vec::new();
    let mut fence: Option<String> = None;
    let mut offset = 0;
    for line in content.split_inclusive('\n') {
        let text = line.trim_end();
        let trimmed = text.trim_start();
        let marker: String = trimmed.chars().take_while(|c| matches!(c, '`' | '~')).collect();
        if let Some(open) = &fence {
            if marker.starts_with(open.as_str()) && marker.len() == trimmed.len() {
                fence = None;
            }
        } else if marker.len() >= 3 {
            fence = Some(marker);
        } else {
            let level = text.bytes().take_while(|byte| *byte == b'#').count();
            let title = &text[level..];
            if (1..=6).contains(&level) && title.starts_with(char::is_whitespace) {
                found.push((offset, level, heading_slug(title.trim().trim_end_matches('#'))));
            }
        }
        offset += line.len();
    }
    found
}

/// The heading's section, or the whole text without a fragment.
pub fn reference_section(content: &str, fragment: Option<&str>) -> Option<String> {
    let Some(target) = fragment.map(str::trim).filter(|value| !value.is_empty()) else {
        return Some(content.to_owned());
    };
    let target = target.to_lowercase();
    let headings = headings(content);
    let index = headings.iter().position(|(_, _, slug)| *slug == target)?;
    let (start, level, _) = &headings[index];
    let end = headings[index + 1..].iter().find(|(_, next, _)| next <= level).map_or(content.len(), |(offset, ..)| *offset);
    Some(content[*start..end].trim_end().to_owned())
}

/// Case-insensitive matches as byte ranges of `text`.
pub fn search(text: &str, query: &str) -> Vec<Range<usize>> {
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

/// Every diagram source in a document, in order and without repeats.
pub fn diagram_sources(content: &str) -> Vec<String> {
    fn visit(node: &markdown::mdast::Node, found: &mut Vec<String>) {
        if let markdown::mdast::Node::Code(code) = node {
            if code.lang.as_deref().is_some_and(is_mermaid_fence) && !found.contains(&code.value) {
                found.push(code.value.clone());
            }
        }
        for child in node.children().into_iter().flatten() {
            visit(child, found);
        }
    }
    let mut found = Vec::new();
    if let Ok(tree) = markdown::to_mdast(content, &markdown::ParseOptions::gfm()) {
        visit(&tree, &mut found);
    }
    found
}

/// Draw a diagram as an SVG that needs no script, style sheet or web font.
pub fn render_mermaid(source: &str, id: &str) -> Result<String, String> {
    if source.trim().is_empty() || source.len() > MAX_DIAGRAM_BYTES {
        return Err("No Mermaid diagram found".into());
    }
    merman::render::HeadlessRenderer::new()
        .with_site_config(merman::MermaidConfig::from_value(serde_json::json!({ "theme": "neutral" })))
        .with_diagram_id(id)
        .render_svg_resvg_safe_sync(source)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "No Mermaid diagram found".into())
}

/// Formatted text for other programs. Raw HTML in the document stays text.
pub fn to_html(content: &str) -> String {
    markdown::to_html_with_options(content, &markdown::Options::gfm()).unwrap_or_else(|_| markdown::to_html(content))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_stay_in_the_workspace_and_keep_their_fragment() {
        let current = Path::new("docs/guide/readme.md");
        assert_eq!(resolve_reference(current, "../api%20one.md#Set-Up"), Some(MarkdownReference {
            relative: Path::new("docs").join("api one.md"), fragment: Some("Set-Up".into()),
        }));
        assert_eq!(resolve_reference(current, "#top").unwrap().relative, current);
        for refused in ["../../../out.md", "/etc/a.md", "C:/a.md", "https://a.test/x.md", "notes.txt"] {
            assert_eq!(resolve_reference(current, refused), None, "{refused}");
        }
        assert!(is_web_url("https://a.test") && !is_web_url("file:///c:/a") && !is_web_url("javascript:alert(1)"));
    }

    #[test]
    fn a_section_ends_at_the_next_heading_of_its_level_and_ignores_code() {
        let text = "# One\na\n## Two Parts!\nb\n```\n# not a heading\n```\n### Deep\nc\n## Next\nd\n";
        assert_eq!(reference_section(text, Some("two-parts")).unwrap(),
            "## Two Parts!\nb\n```\n# not a heading\n```\n### Deep\nc");
        assert_eq!(reference_section(text, None).unwrap(), text);
        assert_eq!(reference_section(text, Some("missing")), None);
        assert_eq!(heading_slug(" 安裝 `CLI` & Go "), "安裝-cli-go");
    }

    #[test]
    fn search_ranges_are_valid_for_text_whose_lowercase_has_another_length() {
        let text = "İx ABC abc";
        let hits = search(text, " abc ");
        assert_eq!(hits.iter().map(|hit| &text[hit.clone()]).collect::<Vec<_>>(), ["ABC", "abc"]);
        assert!(search(text, "  ").is_empty());
    }

    #[test]
    fn diagrams_are_found_once_and_drawn_offline() {
        let text = "```mermaid\ngraph TD; A-->B\n```\n> ```mmd\n> graph TD; A-->B\n> ```\n```rust\nx\n```\n";
        assert_eq!(diagram_sources(text), ["graph TD; A-->B"]);
        let file = preview_markdown(Path::new("a.mmd"), "graph TD; A-->B\n");
        assert_eq!(diagram_sources(&file), ["graph TD; A-->B"]);
        assert!(render_mermaid("graph TD; A-->B", "test").unwrap().contains("<svg"));
        assert!(render_mermaid("not a diagram", "test").is_err());
    }

    #[test]
    fn images_outside_the_workspace_are_refused() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("work");
        std::fs::create_dir_all(workspace.join("docs")).unwrap();
        std::fs::write(workspace.join("in.png"), b"x").unwrap();
        std::fs::write(root.path().join("out.png"), b"x").unwrap();
        let current = Path::new("docs/a.md");
        assert!(local_image(&workspace, current, "../in.png?raw=1").is_some());
        assert!(local_image(&workspace, current, "../../out.png").is_none());
        assert!(local_image(&workspace, current, "https://a.test/in.png").is_none());
        assert!(read_text(&workspace, Path::new("../out.png")).is_err());
    }

    #[test]
    fn formatted_copy_escapes_raw_html() {
        let html = to_html("**b** <script>x</script>\n\n| a |\n| - |\n| 1 |\n");
        assert!(html.contains("<strong>b</strong>") && html.contains("<table>") && !html.contains("<script>"));
    }
}
