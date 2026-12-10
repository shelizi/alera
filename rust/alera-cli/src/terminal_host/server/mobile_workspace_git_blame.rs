//! Bounded read-only blame for a pinned workspace file. Saved edits are passed
//! to libgit2 as a buffer, so uncommitted lines are never assigned to HEAD.
use std::path::Path;

use alera_core::{
    runtime::RuntimeStore,
    workspace_files::{read_workspace_text_snapshot_from_root, WorkspaceFileRoot},
};
use git2::{BlameOptions, Oid, Repository};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{
    checked_mobile_git_commit, known_mobile_git_read_roots,
    mobile_workspace_git_file_history::{changed_parents, file_entry, validate_path},
    open_mobile_git_repository, open_mobile_git_read_root, require_string_key,
    spawn_blocking_workspace, workspace_for_mobile_file_request, MobileGitHistoryCursor,
};
use crate::terminal_host::host_error::{HostError, HostResult};

const MAX_BYTES: u64 = 512 * 1024;
const MAX_LINES: usize = 10_000;
const PAGE_LINES: usize = 60;
const PREVIEW_CHARS: usize = 400;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Version {
    Saved,
    Head,
}

impl Version {
    fn parse(payload: &Value) -> HostResult<Self> {
        match payload.get("version").and_then(Value::as_str) {
            Some("saved") => Ok(Self::Saved),
            Some("head") => Ok(Self::Head),
            _ => Err(HostError::format("Choose the saved or HEAD file version.")),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::Head => "head",
        }
    }
}

fn git_error(error: git2::Error) -> HostError {
    HostError::state(format!("Git blame failed: {error}"))
}

fn head(repo: &Repository) -> HostResult<Oid> {
    repo.head()
        .and_then(|r| r.peel_to_commit())
        .map(|c| c.id())
        .map_err(|_| HostError::state("Workspace has no committed HEAD."))
}

fn hex_sha(raw: &str, size: usize) -> bool {
    raw.len() == size
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn preview_line(line: &str, number: usize) -> Value {
    let text = line.chars().take(PREVIEW_CHARS).collect::<String>();
    json!({"line":number,"text":text,"textTruncated":text.len() < line.len(),
        "commitId":null,"author":null,"summary":null,"timestamp":null,
        "originPath":null,"originLine":null,"boundary":false})
}

pub(super) async fn read(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    validate_path(&path)?;
    let mode = require_string_key(payload, "mode")?;
    let version = if mode == "lines" {
        Some(Version::parse(payload)?)
    } else {
        None
    };
    let cursor: Option<MobileGitHistoryCursor> = payload
        .get("cursor")
        .map(|raw| serde_json::from_value(raw.clone()))
        .transpose()
        .map_err(|_| HostError::format("Invalid blame cursor."))?;
    if cursor
        .as_ref()
        .is_some_and(|c| c.offset == 0 || c.offset >= MAX_LINES || !hex_sha(&c.fingerprint, 64))
    {
        return Err(HostError::format("Invalid blame cursor."));
    }
    let detail = if mode == "commit" {
        if cursor.is_some()
            || require_string_key(payload, "expectedInstanceId")? != workspace.instance_id
        {
            return Err(HostError::state("Workspace changed. Refresh blame."));
        }
        let expected_head = require_string_key(payload, "expectedHeadOid")?;
        let commit = require_string_key(payload, "commitId")?;
        let origin = require_string_key(payload, "originPath")?;
        validate_path(&origin)?;
        if !hex_sha(&commit, 40) || !hex_sha(&expected_head, 40) {
            return Err(HostError::format("Invalid blame commit identity."));
        }
        Some((expected_head, commit, origin))
    } else if mode == "lines" {
        None
    } else {
        return Err(HostError::format("Unknown blame operation."));
    };
    let roots = known_mobile_git_read_roots(store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace Git blame", move || {
        let root = open_mobile_git_read_root(&workspace.path, roots)?;
        let repo = open_mobile_git_repository(root.canonical_path())?;
        let mut result = if let Some((expected, commit, origin)) = detail {
            commit_detail(&repo, &expected, &commit, &origin)?
        } else {
            page(
                &root,
                &repo,
                &workspace.instance_id,
                &path,
                version.expect("validated mode"),
                cursor.as_ref(),
            )?
        };
        result["mode"] = json!(mode);
        result["workspaceId"] = json!(workspace.id);
        result["instanceId"] = json!(workspace.instance_id);
        result["relativePath"] = json!(path);
        Ok(result)
    })
    .await
}

fn head_text(repo: &Repository, oid: Oid, path: &str) -> HostResult<Option<String>> {
    let commit = repo.find_commit(oid).map_err(git_error)?;
    let Some((id, mode)) = file_entry(repo, commit.tree().map_err(git_error)?, path)? else {
        return Ok(None);
    };
    if !matches!(mode, 0o100644 | 0o100755) {
        return Err(HostError::state("Blame requires a regular text file."));
    }
    let blob = repo.find_blob(id).map_err(git_error)?;
    if blob.size() as u64 > MAX_BYTES || blob.content().contains(&0) {
        return Err(HostError::state("HEAD file is binary or exceeds 512 KiB."));
    }
    let text = std::str::from_utf8(blob.content())
        .map_err(|_| HostError::state("HEAD file is not UTF-8."))?;
    Ok(Some(text.to_owned()))
}

fn page(
    root: &WorkspaceFileRoot,
    repo: &Repository,
    instance: &str,
    path: &str,
    version: Version,
    cursor: Option<&MobileGitHistoryCursor>,
) -> HostResult<Value> {
    validate_path(path)?;
    let oid = head(repo)?;
    let committed = head_text(repo, oid, path)?;
    let text = match version {
        Version::Head => committed
            .clone()
            .ok_or_else(|| HostError::state("File is absent from HEAD."))?,
        Version::Saved => read_workspace_text_snapshot_from_root(root, path, MAX_BYTES)
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| HostError::state("Saved file is not supported UTF-8 text."))?,
    };
    let lines = text.split_terminator('\n').collect::<Vec<_>>();
    if lines.len() > MAX_LINES {
        return Err(HostError::state("Blame supports at most 10,000 lines."));
    }
    let hash = hex::encode(Sha256::digest(text.as_bytes()));
    let fingerprint = hex::encode(Sha256::digest(
        serde_json::to_vec(&json!([
            1,
            instance,
            root.canonical_path().to_string_lossy(),
            path,
            version.name(),
            oid.to_string(),
            hash,
        ]))
        .map_err(|_| HostError::state("Cannot identify blame snapshot."))?,
    ));
    let offset = cursor.map_or(0, |c| c.offset);
    if cursor.is_some_and(|c| c.fingerprint != fingerprint || c.offset >= lines.len()) {
        return Err(HostError::state("File or HEAD changed. Refresh blame."));
    }
    let end = offset.saturating_add(PAGE_LINES).min(lines.len());
    let mut rows = (offset..end)
        .map(|i| preview_line(lines[i].strip_suffix('\r').unwrap_or(lines[i]), i + 1))
        .collect::<Vec<_>>();
    // An empty HEAD blob and new untracked file have no historical lines.
    if !rows.is_empty() && committed.as_ref().is_some_and(|s| !s.is_empty()) {
        let mut options = BlameOptions::new();
        options.newest_commit(oid);
        let base = repo
            .blame_file(Path::new(path), Some(&mut options))
            .map_err(git_error)?;
        let edited = if version == Version::Saved && committed.as_deref() != Some(text.as_str()) {
            Some(base.blame_buffer(text.as_bytes()).map_err(git_error)?)
        } else {
            None
        };
        let blame = edited.as_ref().unwrap_or(&base);
        for (i, row) in rows.iter_mut().enumerate() {
            let number = offset + i + 1;
            let hunk = blame
                .get_line(number)
                .ok_or_else(|| HostError::state("Git blame did not cover the requested line."))?;
            let commit_id = hunk.final_commit_id();
            if commit_id == Oid::ZERO_SHA1 {
                continue;
            }
            let sig = hunk.final_signature();
            let author = sig
                .as_ref()
                .and_then(|s| s.name().ok())
                .unwrap_or("")
                .chars()
                .take(96)
                .collect::<String>();
            let summary = hunk
                .summary()
                .ok()
                .flatten()
                .unwrap_or("")
                .chars()
                .take(160)
                .collect::<String>();
            let origin = hunk
                .path()
                .and_then(Path::to_str)
                .map(|p| p.replace('\\', "/"))
                .filter(|p| p.len() <= 1024 && validate_path(p).is_ok());
            let origin_line = origin
                .as_ref()
                .and_then(|_| number.checked_sub(hunk.final_start_line()))
                .and_then(|delta| hunk.orig_start_line().checked_add(delta))
                .filter(|n| *n > 0);
            row["commitId"] = json!(commit_id.to_string());
            row["author"] = json!(author);
            row["summary"] = json!(summary);
            row["timestamp"] = json!(sig.as_ref().map(|s| s.when().seconds()).unwrap_or(0));
            row["originPath"] = json!(origin.filter(|_| origin_line.is_some()));
            row["originLine"] = json!(origin_line);
            row["boundary"] = json!(hunk.is_boundary());
        }
    }
    if head(repo)? != oid {
        return Err(HostError::state("HEAD changed. Refresh blame."));
    }
    let next = (end < lines.len()).then(|| json!({"offset":end,"fingerprint":fingerprint}));
    Ok(
        json!({"version":version.name(),"headOid":oid.to_string(),"snapshotSha256":hash,
        "totalLines":lines.len(),"lines":rows,"nextCursor":next}),
    )
}

fn commit_detail(repo: &Repository, expected: &str, sha: &str, origin: &str) -> HostResult<Value> {
    validate_path(origin)?;
    let oid = head(repo)?;
    if oid.to_string() != expected {
        return Err(HostError::state("HEAD changed. Refresh blame."));
    }
    let commit = checked_mobile_git_commit(repo, sha, &[])?;
    let changes = changed_parents(repo, &commit, origin)?;
    if changes.is_empty() {
        return Err(HostError::state(
            "No exact file change is available for this attribution.",
        ));
    }
    let entry = json!({
        "id":commit.id().to_string(),
        "summary":commit.summary().ok().flatten().unwrap_or("").chars().take(240).collect::<String>(),
        "message":commit.message().unwrap_or("").chars().take(8192).collect::<String>(),
        "author":commit.author().name().unwrap_or("").chars().take(180).collect::<String>(),
        "timestamp":commit.time().seconds(),
        "parents":commit.parent_ids().map(|p| p.to_string()).collect::<Vec<_>>(),
        "changesAgainst":changes,
    });
    if head(repo)? != oid {
        return Err(HostError::state("HEAD changed. Refresh blame."));
    }
    Ok(json!({"headOid":expected,"originPath":origin,"entry":entry}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::workspace_files::open_workspace_file_root;

    #[test]
    fn blame_pins_saved_and_head_versions_with_real_authors_and_exact_diff() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let path = "sample.txt";
        fn make(repo: &Repository, text: &str, who: &str, parents: &[&git2::Commit<'_>]) -> Oid {
            let sig = git2::Signature::now(who, "test@example.invalid").unwrap();
            let mut builder = repo.treebuilder(None).unwrap();
            builder
                .insert("sample.txt", repo.blob(text.as_bytes()).unwrap(), 0o100644)
                .unwrap();
            let tree = repo.find_tree(builder.write().unwrap()).unwrap();
            repo.commit(Some("refs/heads/main"), &sig, &sig, who, &tree, parents)
                .unwrap()
        }
        let initial = (1..=65).map(|n| format!("line {n}\n")).collect::<String>();
        let first = make(&repo, &initial, "Alice", &[]);
        let latest = initial.replace("line 2\n", "changed by Bob\n");
        let second = make(&repo, &latest, "Bob", &[&repo.find_commit(first).unwrap()]);
        repo.set_head("refs/heads/main").unwrap();
        let root = open_workspace_file_root(dir.path().to_str().unwrap()).unwrap();
        std::fs::write(
            dir.path().join(path),
            latest.replace("line 3\n", "unsaved to Git\n"),
        )
        .unwrap();
        let committed = page(&root, &repo, "instance", path, Version::Head, None).unwrap();
        assert_eq!(committed["lines"][0]["author"], "Alice");
        assert_eq!(committed["lines"][1]["commitId"], second.to_string());
        assert_eq!(committed["lines"][2]["text"], "line 3");
        let saved = page(&root, &repo, "instance", path, Version::Saved, None).unwrap();
        assert_eq!(saved["lines"][0]["commitId"], first.to_string());
        assert_eq!(saved["lines"][1]["author"], "Bob");
        assert!(saved["lines"][2]["commitId"].is_null());
        assert_eq!(saved["lines"][2]["text"], "unsaved to Git");
        let cursor: MobileGitHistoryCursor =
            serde_json::from_value(saved["nextCursor"].clone()).unwrap();
        let tail = page(
            &root,
            &repo,
            "instance",
            path,
            Version::Saved,
            Some(&cursor),
        )
        .unwrap();
        assert_eq!(tail["lines"][0]["line"], 61);
        assert_eq!(tail["lines"].as_array().unwrap().len(), 5);
        assert!(tail["nextCursor"].is_null());
        assert!(page(&root, &repo, "other", path, Version::Saved, Some(&cursor)).is_err());
        assert!(page(&root, &repo, "instance", path, Version::Head, Some(&cursor)).is_err());
        let detail = commit_detail(&repo, &second.to_string(), &second.to_string(), path).unwrap();
        assert_eq!(
            detail["entry"]["changesAgainst"],
            json!([first.to_string()])
        );
        let patch = super::super::workspace_git_revision_patch_scoped(
            root.canonical_path(),
            Some(&first.to_string()),
            &second.to_string(),
            path,
            false,
            true,
        )
        .unwrap();
        assert!(patch["patch"].as_str().unwrap().contains("+changed by Bob"));
        assert!(commit_detail(&repo, &first.to_string(), &second.to_string(), path).is_err());
        std::fs::write(dir.path().join(path), b"another\n").unwrap();
        assert!(page(
            &root,
            &repo,
            "instance",
            path,
            Version::Saved,
            Some(&cursor)
        )
        .is_err());
        std::fs::write(dir.path().join("new.txt"), b"new\n").unwrap();
        assert!(
            page(&root, &repo, "instance", "new.txt", Version::Saved, None).unwrap()["lines"][0]
                ["commitId"]
                .is_null()
        );
        assert!(page(&root, &repo, "instance", "new.txt", Version::Head, None).is_err());
        std::fs::write(dir.path().join(path), b"\0binary").unwrap();
        assert!(page(&root, &repo, "instance", path, Version::Saved, None).is_err());
        for bad in ["../sample.txt", ".git/config", "a//b", "a\\b"] {
            assert!(page(&root, &repo, "instance", bad, Version::Saved, None).is_err());
        }
    }
}
