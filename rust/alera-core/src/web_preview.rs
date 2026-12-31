//! What a `webPreview` tab shows, and which files of a workspace its page may
//! read. A page is not trusted, so both desktop apps follow the same rules. The
//! Dart mirror is `web_preview_target.dart`.
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

pub const WEB_PREVIEW_TAB_KIND: &str = "webPreview";
const MAX_VALUE_BYTES: usize = 8192;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebPreviewTarget {
    /// An HTML file, relative to the workspace and with `/` between its parts.
    File(String),
    /// A complete http or https address.
    Url(String),
}

impl WebPreviewTarget {
    /// Reads `{"source":"file"|"url","value":"..."}`. Other fields are ignored,
    /// because every tab carries some, such as its pin.
    pub fn from_payload(payload: &Value) -> Option<Self> {
        let value = payload.get("value")?.as_str()?;
        match payload.get("source")?.as_str()? {
            "file" => Self::file(value),
            "url" => Self::url(value),
            _ => None,
        }
    }

    pub fn file(value: &str) -> Option<Self> {
        let path = relative_parts(value)?.join("/");
        is_html_path(&path).then_some(Self::File(path))
    }

    /// Takes only what a browser opens as a page. A name and password in front
    /// of the host are refused, since they make an address look like another.
    pub fn url(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.len() > MAX_VALUE_BYTES
            || value.contains('\\')
            || value.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return None;
        }
        let (scheme, rest) = value.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if host.is_empty() || host.starts_with(':') || host.contains('@') {
            return None;
        }
        Some(Self::Url(value.to_owned()))
    }

    pub fn payload(&self) -> Value {
        match self {
            Self::File(value) => json!({"source":"file","value":value}),
            Self::Url(value) => json!({"source":"url","value":value}),
        }
    }
}

pub fn is_html_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".html") || path.ends_with(".htm")
}

/// The file on disk for something the page of `entry` asks for, or None when
/// the page may not have it. `requested` is relative to the workspace and
/// already percent-decoded.
///
/// The page gets what is in its own folder and below. From the rest of the
/// workspace it gets only what pages are made of, such as styles and pictures.
/// `entry` itself has to be an HTML file also behind a link, because the system
/// would start anything else as a program.
///
/// Links are followed before the check, so none can lead out of the workspace.
/// Hidden files, such as `.env` and `.git`, are refused unless the previewed
/// file is in that hidden folder itself: a page could send them elsewhere.
pub fn web_preview_file(workspace: &Path, entry: &str, requested: &str) -> Option<PathBuf> {
    let entry = relative_parts(entry)?;
    let folder = &entry[..entry.len().saturating_sub(1)];
    let requested = relative_parts(requested)?;
    if shows_hidden(folder, &requested) {
        return None;
    }
    let root = dunce::canonicalize(workspace).ok()?;
    let file = dunce::canonicalize(root.join(requested.join("/"))).ok()?;
    let inside = file.strip_prefix(&root).ok()?;
    let mut real = Vec::new();
    for part in inside.components() {
        let Component::Normal(part) = part else {
            return None;
        };
        real.push(part.to_str()?.to_owned());
    }
    if shows_hidden(folder, &real) || !file.is_file() {
        return None;
    }
    let name = real.last()?;
    let allowed = if requested == entry {
        is_html_path(name)
    } else {
        is_page_part(name)
            || dunce::canonicalize(root.join(folder.join("/")))
                .is_ok_and(|own| file.starts_with(own))
    };
    allowed.then_some(file)
}

/// Styles, scripts, pictures, fonts, sound and video.
fn is_page_part(name: &str) -> bool {
    const ENDINGS: &[&str] = &[
        "css", "js", "mjs", "cjs", "svg", "png", "jpg", "jpeg", "gif", "webp", "avif", "bmp",
        "ico", "woff", "woff2", "ttf", "otf", "mp3", "m4a", "wav", "ogg", "mp4", "webm",
    ];
    name.rsplit_once('.')
        .is_some_and(|(_, ending)| ENDINGS.contains(&ending.to_ascii_lowercase().as_str()))
}

fn shows_hidden(folder: &[String], path: &[String]) -> bool {
    let shared = path.iter().zip(folder).take_while(|(a, b)| a == b).count();
    path[shared..].iter().any(|part| part.starts_with('.'))
}

/// None for anything that is not plainly inside. A colon would name a drive or
/// an alternate stream on Windows.
fn relative_parts(path: &str) -> Option<Vec<String>> {
    if path.is_empty() || path.len() > MAX_VALUE_BYTES {
        return None;
    }
    let path = path.replace('\\', "/");
    if path.starts_with('/') || path.chars().any(|c| c.is_control() || c == ':') {
        return None;
    }
    let parts: Vec<_> = path
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_owned)
        .collect();
    let leaves = parts
        .iter()
        .any(|part| part.trim_end_matches([' ', '.']).is_empty());
    (!parts.is_empty() && !leaves).then_some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_payload_is_read_and_written_the_same_way() {
        for payload in [
            json!({"source":"file","value":"site/index.html"}),
            json!({"source":"url","value":"https://alera.test/a?b=c#d"}),
        ] {
            let target = WebPreviewTarget::from_payload(&payload).unwrap();
            assert_eq!(target.payload(), payload);
        }
        let more = json!({"source":"file","value":"a\\b.HTM","pinned":true});
        assert_eq!(
            WebPreviewTarget::from_payload(&more),
            Some(WebPreviewTarget::File("a/b.HTM".into()))
        );
    }

    #[test]
    fn only_pages_and_workspace_files_are_taken() {
        for value in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
            "https://",
            "https://:80/",
            "https://bank.test@evil.test/",
            "https:\\\\evil.test",
            "https://a.test/a b",
            "alera.test",
        ] {
            assert_eq!(WebPreviewTarget::url(value), None, "{value}");
        }
        for value in [
            "",
            "/a.html",
            "../a.html",
            "a/../../b.html",
            "C:/a.html",
            "C:a.html",
            "a/.. /b.html",
            "a.txt",
        ] {
            assert_eq!(WebPreviewTarget::file(value), None, "{value}");
        }
        assert_eq!(WebPreviewTarget::from_payload(&json!({})), None);
        let other = json!({"source":"text","value":"a.html"});
        assert_eq!(WebPreviewTarget::from_payload(&other), None);
    }

    #[test]
    fn a_page_reads_only_what_is_shown_in_the_workspace() {
        let outside = tempfile::tempdir().unwrap();
        let root = outside.path().join("project");
        for folder in ["site", ".git", ".out"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in [
            "site/index.html",
            "site/data.json",
            "logo.png",
            "other.html",
            "secrets.json",
            ".env",
            ".git/config",
            ".out/index.html",
            ".out/app.js",
        ] {
            std::fs::write(root.join(file), "x").unwrap();
        }
        std::fs::write(outside.path().join("secret.txt"), "x").unwrap();
        let read = |entry, file| web_preview_file(&root, entry, file).is_some();
        assert!(read("site/index.html", "site/index.html"));
        assert!(read("site/index.html", "site/data.json"));
        assert!(read("site/index.html", "logo.png"));
        assert!(read("other.html", "secrets.json"));
        assert!(read(".out/index.html", ".out/app.js"));
        for file in [
            "../secret.txt",
            "secrets.json",
            "other.html",
            ".env",
            ".git/config",
            ".out/app.js",
            "site",
            "missing.js",
        ] {
            assert!(!read("site/index.html", file), "{file}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_leads_neither_outside_nor_to_a_hidden_file() {
        let outside = tempfile::tempdir().unwrap();
        let root = outside.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.html"), "x").unwrap();
        std::fs::write(root.join(".env"), "x").unwrap();
        std::fs::write(outside.path().join("secret.txt"), "x").unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret.txt"), root.join("out")).unwrap();
        std::os::unix::fs::symlink(root.join(".env"), root.join("env")).unwrap();
        assert_eq!(web_preview_file(&root, "a.html", "out"), None);
        assert_eq!(web_preview_file(&root, "a.html", "env"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_does_not_pass_for_a_page_or_a_picture() {
        use std::os::unix::fs::symlink;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        std::fs::create_dir_all(root.join("site")).unwrap();
        for file in ["site/run.command", "site/real.html", "data.json"] {
            std::fs::write(root.join(file), "x").unwrap();
        }
        symlink(root.join("site/run.command"), root.join("site/fake.html")).unwrap();
        symlink(root.join("site/real.html"), root.join("page.html")).unwrap();
        symlink(root.join("data.json"), root.join("site/data.png")).unwrap();
        symlink(root.join("site"), root.join("linked")).unwrap();
        let read = |entry, file| web_preview_file(root, entry, file).is_some();
        assert!(!read("site/fake.html", "site/fake.html"));
        assert!(!read("site/real.html", "site/data.png"));
        assert!(read("page.html", "page.html"));
        assert!(read("linked/real.html", "linked/real.html"));
        assert!(read("linked/real.html", "linked/run.command"));
    }
}
