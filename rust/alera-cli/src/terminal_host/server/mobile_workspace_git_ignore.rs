//! Append one literal, root-anchored ignore rule without modifying the index.
use super::{
    HostError, HostResult, MobileWorkspaceFileOperation, known_workspace_paths,
    open_mobile_git_repository, open_validated_mobile_workspace_root, require_string_key,
    spawn_blocking_workspace, workspace_file_error, workspace_for_mobile_file_request,
    mobile_workspace_content_index,
};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use alera_core::workspace_files::{
    MAX_REMOTE_EDIT_BYTES, WorkspaceFileErrorKind, WorkspaceFileRoot,
    create_workspace_text_from_root, is_protected_workspace_path,
    read_workspace_file_range_from_root, write_workspace_text_from_root,
};
use git2::{RepositoryState, Status};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Component, Path};

const IGNORE: &str = ".gitignore";

fn unavailable() -> HostError {
    HostError::state("Only an untracked file in a clean Git operation can be ignored; refresh Git status.")
}

fn literal_pattern(path: &str) -> HostResult<String> {
    let parsed = Path::new(path);
    if path.is_empty() || path.len() > 4096 || path.contains('\\') || path.contains(':')
        || path.chars().any(char::is_control)
        || path.split('/').any(|part| part.is_empty() || matches!(part, "." | ".."))
        || parsed.components().any(|part| !matches!(part, Component::Normal(_)))
        || is_protected_workspace_path(parsed)
        || parsed.file_name().and_then(|part| part.to_str()).is_some_and(|part| part.eq_ignore_ascii_case(IGNORE))
    {
        return Err(unavailable());
    }
    let mut result = String::from("/");
    for ch in path.chars() {
        if matches!(ch, '*' | '?' | '[' | ']' | '#' | '!' | ' ') {
            result.push('\\');
        }
        result.push(ch);
    }
    Ok(result)
}

pub(super) struct Review {
    pub(super) token: String,
    pub(super) pattern: String,
    original_sha: Option<String>,
    updated: Option<String>,
}

pub(super) fn review(root: &WorkspaceFileRoot, path: &str, instance: &str) -> HostResult<Review> {
    let pattern = literal_pattern(path)?;
    let repo = open_mobile_git_repository(root.canonical_path())?;
    if repo.state() != RepositoryState::Clean
        || repo.status_file(Path::new(path)).map_err(|_| unavailable())? != Status::WT_NEW
    {
        return Err(unavailable());
    }
    let head = repo.head().map_err(|_| unavailable())?;
    let head_id = head.target().ok_or_else(unavailable)?;
    let head_name = head.name().map_err(|_| unavailable())?;
    let (original_sha, content) = match read_workspace_file_range_from_root(
        root, IGNORE, 0, MAX_REMOTE_EDIT_BYTES as u64,
    ) {
        Ok(file) => {
            if !file.is_text || file.total_bytes != file.bytes.len() as u64 || file.bytes.contains(&0) {
                return Err(HostError::state("The root .gitignore must be a UTF-8 text file up to 256 KiB."));
            }
            let sha = hex::encode(Sha256::digest(&file.bytes));
            let text = String::from_utf8(file.bytes).map_err(|_| HostError::state("The root .gitignore is not UTF-8."))?;
            (Some(sha), text)
        }
        Err(error) if error.kind == WorkspaceFileErrorKind::NotFound => (None, String::new()),
        Err(error) => return Err(workspace_file_error(error)),
    };
    let updated = if content.trim_start_matches('\u{feff}').lines().any(|line| line == pattern) {
        None
    } else {
        let newline = if content.contains("\r\n") { "\r\n" } else { "\n" };
        let separator = if content.is_empty() || content.ends_with('\n') || content == "\u{feff}" { "" } else { newline };
        let next = format!("{content}{separator}{pattern}{newline}");
        if next.len() > MAX_REMOTE_EDIT_BYTES {
            return Err(HostError::state("The root .gitignore would exceed 256 KiB."));
        }
        Some(next)
    };
    let snapshot = json!([root.canonical_path().to_string_lossy(), instance, head_name,
        head_id.to_string(), path, pattern, original_sha]);
    let token = hex::encode(Sha256::digest(snapshot.to_string().as_bytes()));
    Ok(Review { token, pattern, original_sha, updated })
}

pub(super) fn apply(root: &WorkspaceFileRoot, path: &str, instance: &str, expected: &str) -> HostResult<Value> {
    let observed = review(root, path, instance)?;
    if observed.token != expected {
        return Err(HostError::state("Workspace, Git HEAD or .gitignore changed. Review again."));
    }
    let added = observed.updated.is_some();
    if let Some(text) = observed.updated {
        match observed.original_sha {
            Some(sha) => write_workspace_text_from_root(root, IGNORE, &sha, &text),
            None => create_workspace_text_from_root(root, IGNORE, &text),
        }.map_err(workspace_file_error)?;
        mobile_workspace_content_index::note_written_path(root.canonical_path(), IGNORE);
    }
    // A deeper .gitignore can override this root rule. Report actual Git state.
    let repo = open_mobile_git_repository(root.canonical_path())?;
    let ignored = repo.status_should_ignore(Path::new(path)).map_err(|_| unavailable())?;
    Ok(json!({"relativePath": path, "pattern": observed.pattern, "added": added, "ignored": ignored}))
}

pub(super) async fn handle(
    store: &RuntimeStore, operation: MobileWorkspaceFileOperation, payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(unavailable());
    }
    let path = require_string_key(payload, "relativePath")?;
    let expected = if operation == MobileWorkspaceFileOperation::WorkspaceGitIgnore {
        if payload.get("confirmed") != Some(&Value::Bool(true)) {
            return Err(HostError::format("Adding an ignore rule requires confirmation"));
        }
        Some(require_string_key(payload, "expectedToken")?)
    } else { None };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed Git ignore rule", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let mut result = if let Some(token) = expected {
            apply(&root, &path, &workspace.instance_id, &token)?
        } else {
            let observed = review(&root, &path, &workspace.instance_id)?;
            json!({"relativePath": path, "pattern": observed.pattern, "token": observed.token})
        };
        result["workspaceId"] = json!(workspace.id);
        Ok(result)
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::workspace_files::open_workspace_file_root;
    use std::fs;

    #[test]
    fn literal_patterns_cannot_escape_or_expand() {
        assert_eq!(literal_pattern("build/[temp] #!*.txt").unwrap(), r"/build/\[temp\]\ \#\!\*.txt");
        for path in ["", "../x", "/x", "a//x", "a/./x", "a/.git/config", ".gitignore", "a/.gitignore", "a\\x", "a\nx", "C:x"] {
            assert!(literal_pattern(path).is_err(), "{path}");
        }
    }

    fn fixture() -> (tempfile::TempDir, git2::Repository) {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        fs::write(dir.path().join("tracked.txt"), "tracked").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("tracked.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("test", "test@example.com").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[]).unwrap();
        drop(tree);
        (dir, repo)
    }

    #[test]
    fn creates_literal_ignore_and_preserves_index_and_untracked_bytes() {
        let (dir, repo) = fixture();
        fs::create_dir(dir.path().join("logs")).unwrap();
        let path = "logs/[temp] #!.txt";
        fs::write(dir.path().join(path), "keep me").unwrap();
        fs::write(dir.path().join("logs/temp.txt"), "not ignored").unwrap();
        let root = open_workspace_file_root(dir.path().to_str().unwrap()).unwrap();
        let observed = review(&root, path, "instance").unwrap();
        let result = apply(&root, path, "instance", &observed.token).unwrap();
        assert_eq!(result["added"], true);
        assert_eq!(result["ignored"], true);
        assert_eq!(fs::read_to_string(dir.path().join(IGNORE)).unwrap(), "/logs/\\[temp\\]\\ \\#\\!.txt\n");
        assert_eq!(fs::read_to_string(dir.path().join(path)).unwrap(), "keep me");
        assert!(!repo.status_should_ignore(Path::new("logs/temp.txt")).unwrap());
        assert_eq!(repo.index().unwrap().len(), 1);
        assert!(review(&root, "tracked.txt", "instance").is_err());
        assert!(apply(&root, path, "instance", &observed.token).is_err());
    }

    #[test]
    fn preserves_bom_crlf_and_refuses_stale_review() {
        let (dir, _) = fixture();
        fs::write(dir.path().join("scratch.txt"), "keep").unwrap();
        fs::write(dir.path().join(IGNORE), "\u{feff}# existing\r\n/foo\r\n").unwrap();
        let root = open_workspace_file_root(dir.path().to_str().unwrap()).unwrap();
        let observed = review(&root, "scratch.txt", "instance").unwrap();
        assert!(apply(&root, "scratch.txt", "replacement", &observed.token).is_err());
        fs::write(dir.path().join(IGNORE), "\u{feff}# changed\r\n/bar\r\n").unwrap();
        assert!(apply(&root, "scratch.txt", "instance", &observed.token).is_err());
        let fresh = review(&root, "scratch.txt", "instance").unwrap();
        apply(&root, "scratch.txt", "instance", &fresh.token).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join(IGNORE)).unwrap(), "\u{feff}# changed\r\n/bar\r\n/scratch.txt\r\n");
    }
}
