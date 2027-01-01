//! Reviewed, single-file discard. Never write the index or run a checkout
//! over an arbitrary mobile path. Reuse the pinned-root atomic text writer.
use super::{
    HostError, HostResult, MobileWorkspaceFileOperation, known_workspace_paths,
    open_mobile_git_repository, open_validated_mobile_workspace_root, require_string_key,
    spawn_blocking_workspace, workspace_file_error, workspace_for_mobile_file_request,
};
use alera_core::git::is_regular_file_mode;
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use alera_core::workspace_files::{
    MAX_REMOTE_EDIT_BYTES, WorkspaceFileRoot, is_protected_workspace_path,
    read_workspace_file_range_from_root, write_workspace_text_from_root,
};
use alera_core::git_diff_mode::worktree_file_mode;
use git2::{AttrCheckFlags, AttrValue, DiffOptions, RepositoryState, Status};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Component, Path, PathBuf};

#[cfg(test)]
#[path = "../../../../test_support/git_stage_discard_contract.rs"]
pub(super) mod shared_stage_discard_contract;

// The standard per-worktree Git index lock excludes competing Git writers
// between the final review and replacement. Never remove an existing lock.
struct DiscardIndexGuard {
    path: PathBuf,
    file: Option<std::fs::File>,
}

impl DiscardIndexGuard {
    fn acquire(root: &WorkspaceFileRoot) -> HostResult<Self> {
        let repo = open_mobile_git_repository(root.canonical_path())?;
        let path = repo.path().join("index.lock");
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| HostError::state("Git index is busy; refresh before discarding."))?;
        Ok(Self {
            path,
            file: Some(file),
        })
    }
}

impl Drop for DiscardIndexGuard {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

struct Review {
    token: String,
    source_sha: String,
    target: String,
}

fn unsupported() -> HostError {
    HostError::state(
        "Only existing, modified, ordinary UTF-8 tracked files up to 256 KiB can be discarded on mobile; use desktop Git for other changes.",
    )
}

fn review(root: &WorkspaceFileRoot, relative_path: &str) -> HostResult<Review> {
    let path = Path::new(relative_path);
    if path.as_os_str().is_empty()
        || relative_path.len() > 4096
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || is_protected_workspace_path(path)
    {
        return Err(unsupported());
    }
    let repo = open_mobile_git_repository(root.canonical_path())?;
    if repo.state() != RepositoryState::Clean {
        return Err(unsupported());
    }
    let head = repo.head().map_err(|_| unsupported())?;
    let head_oid = head.target().ok_or_else(unsupported)?;
    let head_name = head.name().map_err(|_| unsupported())?;
    let mut index = repo.index().map_err(|_| unsupported())?;
    index.read(true).map_err(|_| unsupported())?;
    if index.has_conflicts() {
        return Err(unsupported());
    }
    let status = repo.status_file(path).map_err(|_| unsupported())?;
    if !status.contains(Status::WT_MODIFIED)
        || status.intersects(
            Status::CONFLICTED
                | Status::WT_NEW
                | Status::WT_DELETED
                | Status::WT_RENAMED
                | Status::WT_TYPECHANGE
                | Status::INDEX_RENAMED
                | Status::INDEX_DELETED
                | Status::INDEX_TYPECHANGE,
        )
    {
        return Err(unsupported());
    }
    let entry = index.get_path(path, 0).ok_or_else(unsupported)?;
    if !is_regular_file_mode(entry.mode) {
        return Err(unsupported());
    }
    let mut opts = DiffOptions::new();
    opts.pathspec(relative_path).disable_pathspec_match(true);
    let diff = repo
        .diff_index_to_workdir(Some(&index), Some(&mut opts))
        .map_err(|_| unsupported())?;
    if diff.deltas().len() != 1
        || diff.deltas().any(|delta| {
            delta.old_file().path() != Some(path)
                || delta.new_file().path() != Some(path)
                || delta.old_file().mode() != worktree_file_mode(&delta.new_file(), repo.workdir())
        })
    {
        return Err(unsupported());
    }
    // Do not invoke repository-provided filters or guess custom checkout
    // encodings, text conversions, or identifier expansions.
    for attr in [
        "filter",
        "working-tree-encoding",
        "ident",
        "eol",
        "crlf",
        "text",
    ] {
        let value = repo
            .get_attr_bytes(path, attr, AttrCheckFlags::FILE_THEN_INDEX)
            .map_err(|_| unsupported())?;
        if !matches!(AttrValue::from_bytes(value), AttrValue::Unspecified) {
            return Err(unsupported());
        }
    }
    let config = repo.config().map_err(|_| unsupported())?;
    let autocrlf = config.get_string("core.autocrlf").unwrap_or_default();
    let eol = config.get_string("core.eol").unwrap_or_default();
    // Accept plain LF or Git's normal autocrlf conversion for simple LF
    // text. Ambiguous mixed line endings or explicit EOL rules are deferred.
    if !eol.is_empty() && !eol.eq_ignore_ascii_case("native") {
        return Err(unsupported());
    }
    let crlf = match autocrlf.to_ascii_lowercase().as_str() {
        "" | "false" | "no" | "off" | "0" | "input" => false,
        "true" | "yes" | "on" | "1" => true,
        _ => return Err(unsupported()),
    };
    let odb = repo.odb().map_err(|_| unsupported())?;
    let (size, kind) = odb.read_header(entry.id).map_err(|_| unsupported())?;
    if size > MAX_REMOTE_EDIT_BYTES || kind != git2::ObjectType::Blob {
        return Err(unsupported());
    }
    let blob = repo.find_blob(entry.id).map_err(|_| unsupported())?;
    let raw = std::str::from_utf8(blob.content()).map_err(|_| unsupported())?;
    if blob.is_binary() || raw.contains('\0') || (crlf && raw.contains('\r')) {
        return Err(unsupported());
    }
    let target = if crlf {
        raw.replace('\n', "\r\n")
    } else {
        raw.to_owned()
    };
    if target.len() > MAX_REMOTE_EDIT_BYTES {
        return Err(unsupported());
    }
    let source =
        read_workspace_file_range_from_root(root, relative_path, 0, MAX_REMOTE_EDIT_BYTES as u64)
            .map_err(workspace_file_error)?;
    if !source.is_text
        || source.total_bytes != source.bytes.len() as u64
        || source.bytes.contains(&0)
        || std::str::from_utf8(&source.bytes).is_err()
        || source.bytes == target.as_bytes()
    {
        return Err(unsupported());
    }
    let source_sha = hex::encode(Sha256::digest(&source.bytes));
    let target_sha = hex::encode(Sha256::digest(target.as_bytes()));
    let snapshot = json!([
        root.canonical_path().to_string_lossy(),
        relative_path,
        head_name,
        head_oid.to_string(),
        entry.id.to_string(),
        entry.mode,
        entry.flags,
        entry.flags_extended,
        source_sha,
        target_sha
    ]);
    let token = hex::encode(Sha256::digest(snapshot.to_string().as_bytes()));
    Ok(Review {
        token,
        source_sha,
        target,
    })
}

fn discard(root: &WorkspaceFileRoot, path: &str, expected: &str) -> HostResult<()> {
    let _guard = DiscardIndexGuard::acquire(root)?;
    let reviewed = review(root, path)?;
    if reviewed.token != expected {
        return Err(HostError::state(
            "File, HEAD or index changed; review discard again.",
        ));
    }
    write_workspace_text_from_root(root, path, &reviewed.source_sha, &reviewed.target)
        .map_err(workspace_file_error)?;
    Ok(())
}

pub(super) async fn handle(
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let path = require_string_key(payload, "relativePath")?;
    let expected = if operation == MobileWorkspaceFileOperation::WorkspaceGitDiscard {
        if payload.get("confirmed") != Some(&Value::Bool(true)) {
            return Err(HostError::format("Discard requires explicit confirmation"));
        }
        Some(require_string_key(payload, "expectedToken")?)
    } else {
        None
    };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed Git discard", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        if let Some(token) = expected {
            discard(&root, &path, &token)?;
            Ok(json!({"workspaceId": workspace.id, "relativePath": path, "discarded": true}))
        } else {
            let reviewed = review(&root, &path)?;
            Ok(json!({"workspaceId": workspace.id, "relativePath": path, "token": reviewed.token}))
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::workspace_files::open_workspace_file_root;
    use std::fs;

    #[test]
    fn shared_tracked_discard_contract_restores_index_bytes_only() {
        use super::shared_stage_discard_contract as contract;

        contract::run_tracked_discard_contract(|path, relative_path| {
            let root = open_workspace_file_root(&path.to_string_lossy()).unwrap();
            let observed = review(&root, relative_path).unwrap();
            discard(&root, relative_path, &observed.token).unwrap();
        });
    }

    #[test]
    fn mobile_discard_preserves_index_and_rejects_stale_or_untracked_paths() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        let path = Path::new("a.txt");
        let file = dir.path().join(path);
        fs::write(&file, "initial\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
        fs::write(&file, "staged\n").unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let staged_oid = index.get_path(path, 0).unwrap().id;
        fs::write(&file, "working\n").unwrap();
        let root = open_workspace_file_root(dir.path().to_str().unwrap()).unwrap();
        let observed = review(&root, "a.txt").unwrap();
        fs::write(&file, "newer\n").unwrap();
        assert!(discard(&root, "a.txt", &observed.token).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "newer\n");
        let before_index_change = review(&root, "a.txt").unwrap();
        fs::write(&file, "staged2\n").unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        fs::write(&file, "newer\n").unwrap();
        assert!(discard(&root, "a.txt", &before_index_change.token).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "newer\n");
        fs::write(&file, "staged\n").unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        fs::write(&file, "newer\n").unwrap();
        let observed = review(&root, "a.txt").unwrap();
        let lock = repo.path().join("index.lock");
        fs::write(&lock, "other writer").unwrap();
        assert!(discard(&root, "a.txt", &observed.token).is_err());
        assert_eq!(fs::read_to_string(&lock).unwrap(), "other writer");
        fs::remove_file(&lock).unwrap();
        discard(&root, "a.txt", &observed.token).unwrap();
        assert!(!lock.exists());
        assert_eq!(fs::read_to_string(&file).unwrap(), "staged\n");
        index.read(true).unwrap();
        assert_eq!(index.get_path(path, 0).unwrap().id, staged_oid);
        assert!(
            repo.status_file(path)
                .unwrap()
                .contains(Status::INDEX_MODIFIED)
        );
        assert!(
            !repo
                .status_file(path)
                .unwrap()
                .contains(Status::WT_MODIFIED)
        );
        fs::write(dir.path().join("untracked.txt"), "keep\n").unwrap();
        assert!(review(&root, "untracked.txt").is_err());
        assert!(review(&root, "../a.txt").is_err());
        assert!(review(&root, ".git/config").is_err());
        assert!(review(&root, "a.txt").is_err());
    }
}
