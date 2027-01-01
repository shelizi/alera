//! Which relative paths an external Agent may name at all. These rules read the
//! spelling only; `worktree_view` checks what the disk holds.

use alera_core::runtime::is_secret_file_name as is_key_name;
use alera_core::sensitive_names::{is_secret_file_name, is_windows_reserved_name};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use super::super::ErrorCode;

const MAX_PATH_BYTES: usize = 1024;
/// Words that source code is often named after.
const CODE_WORDS: [&str; 3] = ["token", "secret", "password"];
const DATA_KINDS: [&str; 11] = [
    "json",
    "yaml",
    "yml",
    "toml",
    "ini",
    "cfg",
    "conf",
    "properties",
    "xml",
    "csv",
    "txt",
];

/// The rules that need to know whether the path is a folder, and those the
/// user added. `segments` holds the rules of every single name.
#[derive(Clone, Default)]
pub(super) struct DenyList {
    /// Patterns without `/`, matched against every name of a path.
    names: GlobSet,
    /// Patterns with `/`, matched against the path and each folder above it.
    paths: GlobSet,
}

impl DenyList {
    /// A pattern that cannot be read refuses everything instead of being
    /// dropped.
    pub(super) fn new(globs: &[String]) -> Result<Self, ErrorCode> {
        let (mut names, mut paths) = (GlobSetBuilder::new(), GlobSetBuilder::new());
        for glob in globs {
            let built = GlobBuilder::new(glob.trim_end_matches('/'))
                .case_insensitive(true)
                .literal_separator(true)
                .build()
                .map_err(|_| ErrorCode::Internal)?;
            if built.glob().contains('/') {
                paths.add(built);
            } else {
                names.add(built);
            }
        }
        Ok(Self {
            names: names.build().map_err(|_| ErrorCode::Internal)?,
            paths: paths.build().map_err(|_| ErrorCode::Internal)?,
        })
    }

    /// Asked about a path that already passed `segments`.
    pub(super) fn hides(&self, path: &str, is_directory: bool) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        (!is_directory && is_denied_file(name))
            || path.split('/').any(|segment| self.names.is_match(segment))
            || path
                .match_indices('/')
                .map(|(end, _)| &path[..end])
                .chain([path])
                .any(|prefix| self.paths.is_match(prefix))
    }
}

/// The shared rule of secret names, except that `CODE_WORDS` only count for
/// settings, data and files without an extension.
fn is_denied_file(name: &str) -> bool {
    if !is_secret_file_name(name) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let is_data = lower
        .rsplit_once('.')
        .is_none_or(|(_, kind)| DATA_KINDS.contains(&kind));
    if is_data {
        return true;
    }
    // `#` cannot join the rest of the name into another word of the rule.
    let rest = CODE_WORDS
        .iter()
        .fold(lower, |rest, word| rest.replace(word, "#"));
    is_secret_file_name(&rest)
}

/// The segments of an allowed path, relative to the worktree root.
pub(super) fn segments(path: &str) -> Result<Vec<&str>, ErrorCode> {
    if path.len() > MAX_PATH_BYTES {
        return Err(ErrorCode::InvalidArguments);
    }
    let segments = path.split('/').collect::<Vec<_>>();
    if segments.iter().any(|segment| denies_segment(segment)) {
        return Err(ErrorCode::PathDenied);
    }
    Ok(segments)
}

/// Applies to folders too, so a folder named `secrets` hides what it holds.
/// An empty segment covers absolute paths and doubled separators; a leading
/// dot covers `.`, `..`, `.git` and `.env`.
pub(super) fn denies_segment(segment: &str) -> bool {
    if segment.is_empty()
        || segment.starts_with('.')
        || segment.ends_with('.')
        || segment.trim() != segment
        || segment.chars().any(|character| {
            character.is_control()
                || matches!(character, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return true;
    }
    is_windows_reserved_name(segment) || is_key_name(segment)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_denied_kind_is_refused() {
        for path in [
            "/etc/passwd",
            "C:/x",
            "a//b",
            "a/../b",
            "..",
            "./a",
            "a\\b",
            ".env",
            "src/.git/config",
            ".github/workflows/ci.yml",
            "a.txt:stream",
            "a.txt.",
            "a.txt ",
            " a.txt",
            "dir./a",
            "NUL",
            "nul.txt",
            "Com1.log",
            "conin$",
            "lpt¹",
            "server.PEM",
            "x.key",
            "x.Pfx",
            "x.p12",
            "x.jks",
            "x.keystore",
            "x.ppk",
            "ID_RSA",
            "id_ed25519.pub",
            "Credentials.json",
            "secrets/prod.yaml",
            "config/Secrets.toml",
        ] {
            assert_eq!(segments(path), Err(ErrorCode::PathDenied), "{path}");
        }
    }

    #[test]
    fn secret_words_hide_files_and_the_user_can_add_patterns() {
        let globs = ["*.Private".to_owned(), "docs/internal".to_owned()];
        let list = DenyList::new(&globs).unwrap();
        for path in [
            "client_secret_x.json",
            "api_token.txt",
            "config/password.yaml",
            "deploy/token",
            "auth.token.properties",
            "prod.env",
            "token.env.ts",
            "netrc",
            "git-credentials",
            "apikey.rs",
            "keys.asc",
            "a.db",
            "notes.private",
            "x.PRIVATE/a.txt",
            "docs/Internal/plan.md",
        ] {
            assert!(list.hides(path, false), "{path}");
        }
        for path in [
            "src/main.rs",
            "src/tokenizer.rs",
            "lib/password_reset.dart",
            "src/secret_store.rs",
            "notes/my-secret.md",
            "docs/internals.md",
            "other/docs/internal",
        ] {
            assert!(!list.hides(path, false), "{path}");
        }
        assert!(!list.hides("tokens", true));
        assert!(DenyList::new(&["[".to_owned()]).is_err());
    }

    #[test]
    fn ordinary_paths_pass() {
        for path in [
            "a.txt",
            "src/keys.rs",
            "src/console.rs",
            "com10",
            "中文/檔案.md",
        ] {
            assert!(segments(path).is_ok(), "{path}");
        }
        assert_eq!(
            segments(&"a".repeat(1025)),
            Err(ErrorCode::InvalidArguments)
        );
    }
}
