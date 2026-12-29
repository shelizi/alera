//! Full paths typed or pasted into Quick Open. Parsing is pure; the disk is
//! only touched by `probe`, which can block on a slow network share.
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickOpenPathKind {
    File,
    Folder,
}

/// The absolute path a query names, or `None` for an ordinary file search.
pub fn absolute_query_path(query: &str) -> Option<PathBuf> {
    let text = unquoted(query);
    if text
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://"))
    {
        // Only the scheme is typed so far; it would parse as the root folder.
        if text.len() == 7 {
            return None;
        }
        let path = url::Url::parse(text).ok()?.to_file_path().ok()?;
        return absolute_path_text(path.to_str()?, cfg!(windows)).map(PathBuf::from);
    }
    absolute_path_text(text, cfg!(windows)).map(PathBuf::from)
}

/// Windows "Copy as path" adds double quotes.
fn unquoted(query: &str) -> &str {
    let text = query.trim();
    ['"', '\'']
        .into_iter()
        .find_map(|quote| text.strip_prefix(quote)?.strip_suffix(quote))
        .map_or(text, str::trim)
}

fn absolute_path_text(text: &str, windows: bool) -> Option<String> {
    if text.chars().any(char::is_control) {
        return None;
    }
    if !windows {
        return text.starts_with('/').then(|| text.to_owned());
    }
    let text = text.replace('/', "\\");
    let has_drive = |text: &str| {
        let bytes = text.as_bytes();
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\'
    };
    if has_drive(&text) {
        return Some(text);
    }
    let rest = text.strip_prefix(r"\\")?;
    // The shell wants the plain spelling of a verbatim path.
    if let Some(verbatim) = rest.strip_prefix(r"?\") {
        if has_drive(verbatim) {
            return Some(verbatim.to_owned());
        }
        let share = verbatim
            .get(..4)
            .filter(|prefix| prefix.eq_ignore_ascii_case(r"UNC\"))
            .map(|_| &verbatim[4..])?;
        return names_share(share).then(|| format!(r"\\{share}"));
    }
    names_share(rest).then_some(text)
}

fn names_share(rest: &str) -> bool {
    let mut parts = rest.split('\\');
    let server = parts.next().unwrap_or_default();
    let share = parts.next().unwrap_or_default();
    // `\\.\` names devices, not files.
    !server.is_empty() && !matches!(server, "." | "?") && !share.is_empty()
}

/// Blocking. Anything that is neither a file nor a folder counts as missing.
pub fn probe(path: &Path) -> Option<QuickOpenPathKind> {
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.is_dir() {
        Some(QuickOpenPathKind::Folder)
    } else if metadata.is_file() {
        Some(QuickOpenPathKind::File)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows(query: &str) -> Option<String> {
        absolute_path_text(unquoted(query), true)
    }

    fn posix(query: &str) -> Option<String> {
        absolute_path_text(unquoted(query), false)
    }

    #[test]
    fn windows_paths_accept_quotes_slashes_and_shares() {
        for (query, expected) in [
            (r"C:\work\a.txt", r"C:\work\a.txt"),
            ("  c:/work/My File.txt\t", r"c:\work\My File.txt"),
            ("\"C:\\a b\\100% (x) & ^y.txt\"", r"C:\a b\100% (x) & ^y.txt"),
            (r"'D:\文件\報告.docx'", r"D:\文件\報告.docx"),
            (r"C:\", r"C:\"),
            (r"\\server\share\a.txt", r"\\server\share\a.txt"),
            ("//server/share", r"\\server\share"),
            (r"\\?\C:\long\a.txt", r"C:\long\a.txt"),
            (r"\\?\UNC\server\share\a", r"\\server\share\a"),
        ] {
            assert_eq!(windows(query).as_deref(), Some(expected), "{query}");
        }
    }

    #[test]
    fn windows_searches_stay_relative() {
        for query in [
            "",
            "main.rs",
            "src/main.rs",
            r"src\main.rs",
            r"\src\main.rs",
            "/src/main.rs",
            "C:",
            "C:main.rs",
            r"\\server",
            r"\\server\",
            r"\\.\PhysicalDrive0",
            r"\\?\Volume{1}\a",
            "\"C:\\a.txt",
            "C:\\a\nb",
            "報告",
        ] {
            assert_eq!(windows(query), None, "{query}");
        }
    }

    #[test]
    fn posix_paths_start_at_the_root() {
        assert_eq!(posix(" '/home/me/a b.txt' ").as_deref(), Some("/home/me/a b.txt"));
        assert_eq!(posix("/").as_deref(), Some("/"));
        for query in ["src/main.rs", "~/a.txt", r"C:\a.txt", ""] {
            assert_eq!(posix(query), None, "{query}");
        }
    }

    #[test]
    fn probe_tells_files_folders_and_missing_paths_apart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("100% (x) & ^y 報告.txt");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(probe(&file), Some(QuickOpenPathKind::File));
        assert_eq!(probe(dir.path()), Some(QuickOpenPathKind::Folder));
        assert_eq!(probe(&dir.path().join("missing")), None);
        let quoted = format!("\"{}\"", file.display());
        assert_eq!(absolute_query_path(&quoted), Some(file.clone()));
        let uri = url::Url::from_file_path(&file).unwrap();
        assert_eq!(absolute_query_path(uri.as_str()), Some(file));
        assert_eq!(absolute_query_path("file://"), None);
    }
}
