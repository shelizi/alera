//! Read-only comparison of one saved workspace file with a reviewed branch tip.
use std::path::Path;

use alera_core::{
    runtime::RuntimeStore,
    workspace_files::{
        read_workspace_text_snapshot_from_root, WorkspaceFileErrorKind, WorkspaceFileRoot,
    },
};
use git2::{DiffOptions, Oid, Patch, Repository};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{
    known_workspace_paths, mobile_git_branch_refs,
    mobile_workspace_git_file_history::{file_entry, validate_path},
    open_mobile_git_repository, open_validated_mobile_workspace_root, require_string_key,
    spawn_blocking_workspace, workspace_for_mobile_file_request, MAX_MOBILE_GIT_DIFF_BYTES,
    MOBILE_GIT_FULL_CONTEXT_LINES,
};
use crate::terminal_host::host_error::{HostError, HostResult};

const MAX_FILE_BYTES: u64 = 512 * 1024;

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Branch {
    name: String,
    remote: bool,
    commit_id: String,
}

impl Branch {
    fn resolve(&self, repo: &Repository) -> HostResult<Oid> {
        let raw = &self.commit_id;
        if self.name.is_empty()
            || self.name.len() > 1024
            || self.name.chars().any(char::is_control)
            || raw.len() != 40
            || !raw
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(HostError::format("Invalid reviewed branch."));
        }
        let prefix = if self.remote {
            "refs/remotes/"
        } else {
            "refs/heads/"
        };
        let name = format!("{prefix}{}", self.name);
        if !git2::Reference::is_valid_name(&name) {
            return Err(HostError::format("Invalid reviewed branch name."));
        }
        let oid = Oid::from_str(raw).map_err(git_error)?;
        let reference = repo
            .find_reference(&name)
            .map_err(|_| HostError::state("Branch changed. Refresh branches."))?;
        if reference.symbolic_target_bytes().is_some()
            || reference.target() != Some(oid)
            || reference.peel_to_commit().map(|c| c.id()).ok() != Some(oid)
        {
            return Err(HostError::state("Branch changed. Refresh branches."));
        }
        Ok(oid)
    }
}

fn git_error(error: git2::Error) -> HostError {
    HostError::state(format!("File comparison failed: {error}"))
}

pub(super) async fn read(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    validate_path(&path)?;
    let mode = require_string_key(payload, "mode")?;
    let selection = match mode.as_str() {
        "branches" => {
            if payload.get("branch").is_some()
                || payload.get("expectedInstanceId").is_some()
                || payload.get("fullContext").is_some()
            {
                return Err(HostError::format(
                    "Branch catalog does not accept comparison parameters.",
                ));
            }
            None
        }
        "compare" => {
            if require_string_key(payload, "expectedInstanceId")? != workspace.instance_id {
                return Err(HostError::state("Workspace changed. Refresh branches."));
            }
            let branch: Branch = serde_json::from_value(payload["branch"].clone())
                .map_err(|_| HostError::format("Invalid reviewed branch."))?;
            Some((branch, super::mobile_git_full_context(payload)?))
        }
        _ => return Err(HostError::format("Unknown file comparison mode.")),
    };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Workspace file branch comparison", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let repo = open_mobile_git_repository(root.canonical_path())?;
        let mut result = match selection {
            None => catalog(&repo)?,
            Some((branch, full_context)) => compare(&root, &repo, &path, &branch, full_context)?,
        };
        result["workspaceId"] = json!(workspace.id);
        result["instanceId"] = json!(workspace.instance_id);
        result["relativePath"] = json!(path);
        result["mode"] = json!(mode);
        Ok(result)
    })
    .await
}

fn catalog(repo: &Repository) -> HostResult<Value> {
    let current = repo.head().ok().and_then(|r| {
        if r.is_branch() {
            r.shorthand().ok().map(str::to_owned)
        } else {
            None
        }
    });
    let branches = mobile_git_branch_refs(repo)?
        .into_iter()
        .map(|r| Branch {
            name: r.name,
            remote: r.remote,
            commit_id: r.oid.to_string(),
        })
        .collect::<Vec<_>>();
    Ok(json!({"currentBranch":current,"branches":branches}))
}

fn compare(
    root: &WorkspaceFileRoot,
    repo: &Repository,
    path: &str,
    branch: &Branch,
    full_context: bool,
) -> HostResult<Value> {
    validate_path(path)?;
    let oid = branch.resolve(repo)?;
    let commit = repo.find_commit(oid).map_err(git_error)?;
    let entry = file_entry(repo, commit.tree().map_err(git_error)?, path)?;
    let before = match entry {
        None => None,
        Some((blob_id, mode)) => {
            if !matches!(mode, 0o100644 | 0o100755) {
                return Err(HostError::state(
                    "Comparison requires a regular text file in the selected branch.",
                ));
            }
            let blob = repo.find_blob(blob_id).map_err(git_error)?;
            if blob.size() as u64 > MAX_FILE_BYTES || blob.content().contains(&0) {
                return Err(HostError::state(
                    "Branch file is binary or exceeds 512 KiB.",
                ));
            }
            Some(
                std::str::from_utf8(blob.content())
                    .map_err(|_| HostError::state("Branch file is not UTF-8 text."))?
                    .to_owned(),
            )
        }
    };
    let after = match read_workspace_text_snapshot_from_root(root, path, MAX_FILE_BYTES) {
        Ok(Some(text)) => Some(text),
        Ok(None) => return Err(HostError::state("Workspace file is not UTF-8 text.")),
        Err(error) if error.kind == WorkspaceFileErrorKind::NotFound => None,
        Err(error) => return Err(HostError::state(error.to_string())),
    };
    let status = match (&before, &after) {
        (None, None) => "absent",
        (None, Some(_)) => "added",
        (Some(_), None) => "deleted",
        (Some(a), Some(b)) if a == b => "identical",
        _ => "modified",
    };
    let old = before.as_deref().unwrap_or("").as_bytes();
    let new = after.as_deref().unwrap_or("").as_bytes();
    let mut bytes = Vec::new();
    if old != new {
        let mut options = DiffOptions::new();
        options.force_text(true);
        if full_context {
            options.context_lines(MOBILE_GIT_FULL_CONTEXT_LINES);
        }
        let mut patch = Patch::from_buffers(
            old,
            Some(Path::new(path)),
            new,
            Some(Path::new(path)),
            Some(&mut options),
        )
        .map_err(git_error)?;
        let buffer = patch.to_buf().map_err(git_error)?;
        bytes.extend_from_slice(&buffer);
    }
    // Never present a moved branch tip as the selected revision.
    branch.resolve(repo)?;
    let truncated = bytes.len() > MAX_MOBILE_GIT_DIFF_BYTES;
    bytes.truncate(MAX_MOBILE_GIT_DIFF_BYTES);
    let patch = String::from_utf8_lossy(&bytes);
    let worktree_sha = after
        .as_ref()
        .map(|s| hex::encode(Sha256::digest(s.as_bytes())));
    Ok(json!({
        "branch":branch, "status":status, "patch":patch, "truncated":truncated,
        "fullContext":full_context, "branchFileExists":before.is_some(),
        "worktreeFileExists":after.is_some(),"worktreeSha256":worktree_sha,
        "branchBytes":before.as_ref().map(|s| s.len()),
        "worktreeBytes":after.as_ref().map(|s| s.len()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::workspace_files::open_workspace_file_root;
    #[test]
    fn compares_reviewed_branch_to_saved_file_not_index_and_rejects_stale_or_unsafe_path() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let tree = |text: &str| {
            let mut builder = repo.treebuilder(None).unwrap();
            builder
                .insert("target.txt", repo.blob(text.as_bytes()).unwrap(), 0o100644)
                .unwrap();
            builder
                .insert(
                    "target-extra.txt",
                    repo.blob(b"other secret").unwrap(),
                    0o100644,
                )
                .unwrap();
            repo.find_tree(builder.write().unwrap()).unwrap()
        };
        let base = repo
            .commit(
                Some("refs/heads/main"),
                &sig,
                &sig,
                "base",
                &tree("branch\n"),
                &[],
            )
            .unwrap();
        repo.set_head("refs/heads/main").unwrap();
        let tip = repo
            .commit(
                Some("refs/heads/topic"),
                &sig,
                &sig,
                "topic",
                &tree("topic\n"),
                &[&repo.find_commit(base).unwrap()],
            )
            .unwrap();
        repo.reference("refs/remotes/origin/topic", tip, true, "test")
            .unwrap();
        repo.reference_symbolic(
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/topic",
            true,
            "test",
        )
        .unwrap();
        let root = open_workspace_file_root(dir.path().to_str().unwrap()).unwrap();
        let branches = catalog(&repo).unwrap();
        assert_eq!(branches["currentBranch"], "main");
        assert_eq!(branches["branches"].as_array().unwrap().len(), 3);
        std::fs::write(dir.path().join("target.txt"), "staged\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("target.txt")).unwrap();
        index.write().unwrap();
        std::fs::write(dir.path().join("target.txt"), "saved dirty\n").unwrap();
        let branch = Branch {
            name: "origin/topic".into(),
            remote: true,
            commit_id: tip.to_string(),
        };
        let result = compare(&root, &repo, "target.txt", &branch, false).unwrap();
        assert_eq!(result["status"], "modified");
        let patch = result["patch"].as_str().unwrap();
        assert!(patch.contains("-topic"));
        assert!(patch.contains("+saved dirty"));
        assert!(!patch.contains("staged"));
        assert!(!patch.contains("other secret"));
        std::fs::write(dir.path().join("target.txt"), "topic\n").unwrap();
        assert_eq!(
            compare(&root, &repo, "target.txt", &branch, false).unwrap()["status"],
            "identical"
        );
        std::fs::remove_file(dir.path().join("target.txt")).unwrap();
        assert_eq!(
            compare(&root, &repo, "target.txt", &branch, false).unwrap()["status"],
            "deleted"
        );
        std::fs::write(dir.path().join("new.txt"), "new\n").unwrap();
        assert_eq!(
            compare(&root, &repo, "new.txt", &branch, true).unwrap()["status"],
            "added"
        );
        assert_eq!(
            compare(&root, &repo, "missing.txt", &branch, false).unwrap()["status"],
            "absent"
        );
        assert!(compare(&root, &repo, "../target.txt", &branch, false).is_err());
        assert!(compare(&root, &repo, ".git/config", &branch, false).is_err());
        std::fs::write(dir.path().join("target.txt"), b"binary\0").unwrap();
        assert!(compare(&root, &repo, "target.txt", &branch, false).is_err());
        repo.reference("refs/remotes/origin/topic", base, true, "changed")
            .unwrap();
        assert!(compare(&root, &repo, "target.txt", &branch, false).is_err());
        let alias = Branch {
            name: "origin/HEAD".into(),
            remote: true,
            commit_id: base.to_string(),
        };
        assert!(compare(&root, &repo, "target.txt", &alias, false).is_err());
    }
}
