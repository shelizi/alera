//! Files an external Agent may read but never write: what an Agent program or
//! Windows runs or follows by itself, and what Git takes settings and hooks
//! from.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;

use super::super::ErrorCode;

/// Read by Agent programs as instructions, in any folder.
const INSTRUCTIONS: &[&str] = &[
    "agent.md",
    "agents.md",
    "agents.override.md",
    "claude.md",
    "claude.local.md",
    "gemini.md",
    "qwen.md",
    "crush.md",
    "warp.md",
    "copilot-instructions.md",
    "skill.md",
];
/// Run by Windows when named. `.js` is source code and stays open.
const RUNNABLE: &[&str] = &[
    "bat", "cmd", "com", "exe", "hta", "jse", "lnk", "msi", "pif", "ps1", "psm1", "scr", "vbe",
    "vbs", "wsf",
];
/// Together in one folder these make Git take it for a repository, whose
/// `config` can name programs to run.
const BARE_REPOSITORY: [&str; 3] = ["head", "objects", "refs"];

pub(super) struct WriteGuard {
    root: PathBuf,
    /// `core.hooksPath` inside the worktree, in lower case. Empty for the root.
    hooks: Option<String>,
}

impl WriteGuard {
    pub(super) fn new(repo: &Repository, root: &Path) -> Self {
        let hooks = repo
            .config()
            .ok()
            .and_then(|config| config.get_path("core.hooksPath").ok())
            .and_then(|path| inside(root, &path));
        Self {
            root: root.to_path_buf(),
            hooks,
        }
    }

    /// `path` already passed the path rules, and `batch` holds every path that
    /// the same call writes.
    pub(super) fn check(&self, path: &str, batch: &[&str]) -> Result<(), ErrorCode> {
        let lower = path.to_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        let runnable = name
            .rsplit_once('.')
            .is_some_and(|(_, kind)| RUNNABLE.contains(&kind));
        let hook = self.hooks.as_ref().is_some_and(|hooks| {
            if hooks.is_empty() {
                // Hook names have no extension.
                !lower.contains('/') && !lower.contains('.')
            } else {
                lower == *hooks || lower.starts_with(&format!("{hooks}/"))
            }
        });
        if INSTRUCTIONS.contains(&name) || runnable || hook || self.builds_repository(path, batch) {
            return Err(ErrorCode::PathDenied);
        }
        Ok(())
    }

    /// Whether some folder above `path` would hold what a bare repository does.
    fn builds_repository(&self, path: &str, batch: &[&str]) -> bool {
        let segments: Vec<&str> = path.split('/').collect();
        (0..segments.len()).any(|length| {
            let folder = segments[..length].join("/").to_lowercase();
            let mut names: BTreeSet<String> =
                fs::read_dir(self.root.join(segments[..length].join("/")))
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
                    .collect();
            names.extend(batch.iter().filter_map(|other| {
                let other = other.to_lowercase();
                let below = match folder.as_str() {
                    "" => other.as_str(),
                    folder => other.strip_prefix(folder)?.strip_prefix('/')?,
                };
                below.split('/').next().map(str::to_owned)
            }));
            BARE_REPOSITORY.iter().all(|part| names.contains(*part))
        })
    }
}

/// The part of `hooks` below the worktree, or None when it is elsewhere.
fn inside(root: &Path, hooks: &Path) -> Option<String> {
    let relative = if hooks.is_absolute() {
        let hooks = dunce::canonicalize(hooks).unwrap_or_else(|_| hooks.to_path_buf());
        hooks.strip_prefix(root).ok()?.to_path_buf()
    } else {
        hooks.to_path_buf()
    };
    let mut parts = Vec::new();
    for part in relative.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::Normal(part) => parts.push(part.to_string_lossy().to_lowercase()),
            std::path::Component::ParentDir => {
                parts.pop()?;
            }
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_programs_and_hooks_cannot_be_written() {
        let folder = tempfile::tempdir().unwrap();
        let repo = Repository::init(folder.path()).unwrap();
        repo.config()
            .unwrap()
            .set_str("core.hooksPath", "./tool/Hooks")
            .unwrap();
        let guard = WriteGuard::new(&repo, folder.path());
        for path in [
            "AGENTS.md",
            "a/b/Claude.MD",
            "Gemini.md",
            "gh.CMD",
            "x/run.ps1",
            "a.wsf",
            "tool/hooks/pre-commit",
        ] {
            assert_eq!(
                guard.check(path, &[path]),
                Err(ErrorCode::PathDenied),
                "{path}"
            );
        }
        for path in [
            "src/app.js",
            "build.rs",
            "docs/agents-notes.md",
            "tool/a.py",
        ] {
            assert_eq!(guard.check(path, &[path]), Ok(()), "{path}");
        }
    }

    #[test]
    fn a_bare_repository_cannot_be_put_together() {
        let folder = tempfile::tempdir().unwrap();
        let repo = Repository::init(folder.path()).unwrap();
        let guard = WriteGuard::new(&repo, folder.path());
        let batch = ["x/HEAD", "x/config", "x/objects/a", "x/refs/a"];
        for path in batch {
            assert_eq!(
                guard.check(path, &batch),
                Err(ErrorCode::PathDenied),
                "{path}"
            );
        }
        // Also piece by piece.
        fs::create_dir_all(folder.path().join("y/objects")).unwrap();
        fs::create_dir_all(folder.path().join("y/refs")).unwrap();
        assert_eq!(
            guard.check("y/HEAD", &["y/HEAD"]),
            Err(ErrorCode::PathDenied)
        );
        assert_eq!(guard.check("z/HEAD", &["z/HEAD"]), Ok(()));
    }
}
