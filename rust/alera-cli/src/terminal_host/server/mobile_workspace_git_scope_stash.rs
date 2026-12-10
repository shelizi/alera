//! Reviewed nested stash operations and exact index-to-worktree discard.
//! Legacy workspace-root RPCs never receive a nested root.
use super::*;
use alera_core::git::{
    git_stash_apply_args, git_stash_check_drop, git_stash_drop_exact, git_stash_preview,
    git_stash_save_tracked, git_stash_state,
};
use git2::{FileMode, Status, StatusOptions};
use std::collections::{BTreeSet, HashSet};

const MAX_PATHS: usize = 200;
const MAX_BYTES: u64 = 128 * 1024 * 1024;

fn unavailable() -> HostError {
    HostError::state("Nested stash or working files changed. Refresh and review again.")
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}
fn core_error(_: alera_core::git::GitError) -> HostError {
    unavailable()
}
fn reject(message: &'static str) -> HostError {
    HostError::state(message)
}

fn metadata(root: &WorkspaceNestedGitRoot, repo: &Repository) -> HostResult<()> {
    branches::independent(root, repo)?;
    let git = root.canonical_path().join(".git");
    for path in [
        "refs/stash",
        "logs/refs/stash",
        "logs/refs",
        "ORIG_HEAD",
        "MERGE_HEAD",
        "MERGE_MSG",
        "AUTO_MERGE",
        "objects/info",
        "objects/pack",
    ] {
        branches::metadata_path(&git, path)?;
    }
    match repo.find_reference("refs/stash") {
        Ok(reference) if reference.symbolic_target().map_err(git_error)?.is_none() => {
            let head = reference.target().ok_or_else(unavailable)?;
            let log = repo.reflog("refs/stash").map_err(git_error)?;
            if log.get(0).map(|entry| entry.id_new()) != Some(head) {
                return Err(unavailable());
            }
        }
        Err(e) if e.code() == git2::ErrorCode::NotFound => {}
        _ => return Err(unavailable()),
    }
    for (i, entry) in std::fs::read_dir(git.join("objects"))
        .map_err(|_| unavailable())?
        .enumerate()
    {
        if i >= 1024 {
            return Err(unavailable());
        }
        let name = entry
            .map_err(|_| unavailable())?
            .file_name()
            .into_string()
            .map_err(|_| unavailable())?;
        branches::metadata_path(&git, &format!("objects/{name}"))?;
    }
    Ok(())
}

fn catalog(root: &WorkspaceNestedGitRoot, repo: &Repository) -> HostResult<Value> {
    metadata(root, repo)?;
    let state = git_stash_state(root.canonical_path()).map_err(core_error)?;
    let mut raw = serde_json::to_value(state).map_err(|_| unavailable())?;
    let mut seen = HashSet::new();
    let items = raw["items"].as_array_mut().ok_or_else(unavailable)?;
    for row in items {
        let oid = history::oid(row["oid"].as_str().ok_or_else(unavailable)?)?;
        if !seen.insert(oid) {
            return Err(reject("Duplicate stash identities require desktop review."));
        }
        let commit = repo.find_commit(oid).map_err(git_error)?;
        row["trackedOnly"] = json!(commit.parent_count() == 2);
    }
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    if index.has_conflicts() {
        raw["operationInProgress"] = json!(true);
    }
    Ok(raw)
}

fn regular_index(repo: &Repository) -> HostResult<Index> {
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    if index.has_conflicts()
        || index.iter().any(|entry| {
            !matches!(entry.mode, 0o100644 | 0o100755)
                || (entry.flags & 0xb000) != 0
                || (entry.flags_extended & 0x6000) != 0
        })
    {
        return Err(reject(
            "Conflicted, sparse or special index entries require desktop review.",
        ));
    }
    Ok(index)
}

fn add_paths(
    repo: &Repository,
    old: &git2::Tree<'_>,
    new: &git2::Tree<'_>,
    paths: &mut BTreeSet<String>,
) -> HostResult<()> {
    let diff = repo
        .diff_tree_to_tree(Some(old), Some(new), None)
        .map_err(git_error)?;
    if diff.deltas().len() > MAX_PATHS {
        return Err(reject("Review large stash changes on desktop."));
    }
    for delta in diff.deltas() {
        for file in [delta.old_file(), delta.new_file()] {
            if !matches!(
                file.mode(),
                FileMode::Unreadable | FileMode::Blob | FileMode::BlobExecutable
            ) {
                return Err(reject("Special stash paths require desktop review."));
            }
            let name = file
                .path()
                .and_then(Path::to_str)
                .ok_or_else(unavailable)?
                .replace('\\', "/");
            if !portable_path(&name) {
                return Err(unavailable());
            }
            paths.insert(name);
            if paths.len() > MAX_PATHS {
                return Err(reject("Review at most 200 changed paths on mobile."));
            }
        }
    }
    Ok(())
}

fn stash_paths(repo: &Repository, oid: Oid, head: Option<Oid>) -> HostResult<BTreeSet<String>> {
    let stash = repo.find_commit(oid).map_err(git_error)?;
    if stash.parent_count() != 2 {
        return Err(reject(
            "Stashes containing untracked files require desktop review.",
        ));
    }
    let base = stash.parent(0).and_then(|c| c.tree()).map_err(git_error)?;
    let staged = stash.parent(1).and_then(|c| c.tree()).map_err(git_error)?;
    let working = stash.tree().map_err(git_error)?;
    let mut paths = BTreeSet::new();
    add_paths(repo, &base, &staged, &mut paths)?;
    add_paths(repo, &staged, &working, &mut paths)?;
    // Include base-to-current differences for cross-commit apply so renamed
    // destinations and both sides of a conflict undergo the same scope checks.
    if let Some(head) = head {
        let current = repo
            .find_commit(head)
            .and_then(|c| c.tree())
            .map_err(git_error)?;
        add_paths(repo, &base, &current, &mut paths)?;
    }
    Ok(paths)
}

fn tracked_paths(repo: &Repository) -> HostResult<BTreeSet<String>> {
    let mut opts = StatusOptions::new();
    opts.include_untracked(false)
        .include_ignored(false)
        .recurse_untracked_dirs(false);
    let statuses = repo.statuses(Some(&mut opts)).map_err(git_error)?;
    if statuses.len() > MAX_PATHS {
        return Err(reject("Review at most 200 tracked changes on mobile."));
    }
    let mut paths = BTreeSet::new();
    for entry in statuses.iter() {
        if entry.status() == Status::CURRENT {
            continue;
        }
        let path = entry.path().map_err(git_error)?.replace('\\', "/");
        if !portable_path(&path) || !paths.insert(path) {
            return Err(unavailable());
        }
        if entry.status().intersects(
            Status::CONFLICTED
                | Status::INDEX_RENAMED
                | Status::WT_RENAMED
                | Status::INDEX_TYPECHANGE
                | Status::WT_TYPECHANGE,
        ) {
            return Err(reject(
                "Conflicts, renames and type changes require desktop review.",
            ));
        }
    }
    Ok(paths)
}

fn file_reviews(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    index: &Index,
    paths: &BTreeSet<String>,
    refuse_untracked: bool,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Vec<Value>> {
    let mut total = 0u64;
    let mut result = Vec::new();
    for path in paths {
        if !portable_path(path) {
            return Err(unavailable());
        }
        boundary(path)?;
        write::regular_git_entries(repo, index, path)?;
        let exists = root
            .validate_regular_path(path)
            .map_err(workspace_file_error)?;
        if exists && refuse_untracked && index.get_path(Path::new(path), 0).is_none() {
            return Err(reject(
                "An untracked or ignored file overlaps this stash. Move it before continuing.",
            ));
        }
        let source = if exists {
            let file = root
                .review_regular_source(path)
                .map_err(workspace_file_error)?;
            total = total.checked_add(file.size_bytes).ok_or_else(unavailable)?;
            if total > MAX_BYTES {
                return Err(reject(
                    "Review more than 128 MiB of working files on desktop.",
                ));
            }
            json!([
                file.sha256,
                file.size_bytes,
                file.identity_hash,
                format!("{:?}", file.modified)
            ])
        } else {
            Value::Null
        };
        result.push(json!([path, source]));
    }
    Ok(result)
}

pub(super) fn config_hash(repo: &Repository) -> HostResult<String> {
    let config = repo.config().map_err(git_error)?;
    let mut entries = config.entries(None).map_err(git_error)?;
    let mut digest = Sha256::new();
    let mut count = 0usize;
    let mut bytes = 0usize;
    while let Some(entry) = entries.next() {
        let entry = entry.map_err(git_error)?;
        let name = entry.name().map_err(git_error)?;
        let value = if entry.has_value() {
            entry.value_bytes()
        } else {
            &[]
        };
        count += 1;
        bytes = bytes.saturating_add(name.len()).saturating_add(value.len());
        if count > 4096 || bytes > 2 * 1024 * 1024 {
            return Err(unavailable());
        }
        digest.update((name.len() as u64).to_le_bytes());
        digest.update(name.as_bytes());
        digest.update([u8::from(entry.has_value())]);
        digest.update((value.len() as u64).to_le_bytes());
        digest.update(value);
    }
    Ok(hex::encode(digest.finalize()))
}

fn selected(catalog: &Value, payload: &Value) -> HostResult<Oid> {
    let oid = history::oid(&require_string_key(payload, "stashOid")?)?;
    if !catalog["items"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["oid"] == oid.to_string() && item["trackedOnly"] == true)
    }) {
        return Err(reject("Select a listed tracked-only stash."));
    }
    Ok(oid)
}

#[derive(PartialEq, Eq)]
struct Plan {
    action: String,
    oid: Option<Oid>,
    drop_oids: Vec<Oid>,
    ignore: Option<(String, String)>,
    message: Option<String>,
    paths: BTreeSet<String>,
    fingerprint: Value,
    index: String,
}

fn prepare(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    state: &Value,
    payload: &Value,
    head: Oid,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Plan> {
    if state["operationInProgress"] != false || state["truncated"] != false {
        return Err(reject(
            "Finish the current Git operation or review the full stash list on desktop.",
        ));
    }
    let index = regular_index(repo)?;
    let action = require_string_key(payload, "action")?;
    let mut oid = None;
    let mut message = None;
    let mut drop_oids = Vec::new();
    let mut ignore = None;
    let paths = match action.as_str() {
        "save" if payload["stashOid"].is_null() && payload["relativePath"].is_null() => {
            let text = payload["message"].as_str().ok_or_else(unavailable)?;
            if text.len() > 512 || text.chars().any(char::is_control) {
                return Err(reject(
                    "Use a single-line stash description of at most 512 bytes.",
                ));
            }
            message = Some(text.to_owned());
            let paths = tracked_paths(repo)?;
            if paths.is_empty() {
                return Err(reject("No tracked changes to stash."));
            }
            paths
        }
        "apply" | "pop" | "drop"
            if payload["message"].is_null() && payload["relativePath"].is_null() =>
        {
            let id = selected(state, payload)?;
            oid = Some(id);
            if action != "drop" && state["trackedChanges"] != false {
                return Err(reject(
                    "Commit or stash tracked changes before applying a stash.",
                ));
            }
            stash_paths(repo, id, (action != "drop").then_some(head))?
        }
        "dropBatch"
            if payload["stashOid"].is_null()
                && payload["message"].is_null()
                && payload["relativePath"].is_null() =>
        {
            let raw = payload["stashOids"]
                .as_array()
                .filter(|items| !items.is_empty() && items.len() <= 50)
                .ok_or_else(unavailable)?;
            let mut seen = HashSet::new();
            for item in raw {
                let id = history::oid(item.as_str().ok_or_else(unavailable)?)?;
                if !seen.insert(id)
                    || !state["items"].as_array().is_some_and(|rows| {
                        rows.iter()
                            .any(|row| &row["oid"] == item && row["trackedOnly"] == true)
                    })
                {
                    return Err(reject("Select distinct listed tracked-only stashes."));
                }
                drop_oids.push(id);
            }
            let expected = state["items"]
                .as_array()
                .ok_or_else(unavailable)?
                .iter()
                .filter_map(|row| history::oid(row["oid"].as_str()?).ok())
                .filter(|id| seen.contains(id))
                .collect::<Vec<_>>();
            if expected != drop_oids {
                return Err(unavailable());
            }
            let mut paths = BTreeSet::new();
            for id in &drop_oids {
                paths.extend(stash_paths(repo, *id, None)?);
                if paths.len() > MAX_PATHS {
                    return Err(reject("Review at most 200 changed paths per batch."));
                }
            }
            paths
        }
        "ignore" if payload["stashOid"].is_null() && payload["message"].is_null() => {
            let path = require_string_key(payload, "relativePath")?;
            if !portable_path(&path)
                || repo.status_file(Path::new(&path)).map_err(git_error)? != Status::WT_NEW
                || !root
                    .validate_regular_path(&path)
                    .map_err(workspace_file_error)?
            {
                return Err(reject("Only a regular untracked file can be ignored."));
            }
            boundary(&path)?;
            boundary(".gitignore")?;
            root.validate_regular_path(".gitignore")
                .map_err(workspace_file_error)?;
            write::regular_git_entries(repo, &index, ".gitignore")?;
            let file_root = open_workspace_file_root(&root.canonical_path().to_string_lossy())
                .map_err(workspace_file_error)?;
            if file_root.canonical_path() != root.canonical_path() {
                return Err(unavailable());
            }
            let reviewed =
                super::super::mobile_workspace_git_ignore::review(&file_root, &path, "nested")?;
            ignore = Some((reviewed.pattern, reviewed.token));
            BTreeSet::from([path])
        }
        "discard" if payload["stashOid"].is_null() && payload["message"].is_null() => {
            let path = require_string_key(payload, "relativePath")?;
            if !portable_path(&path) {
                return Err(unavailable());
            }
            let status = repo.status_file(Path::new(&path)).map_err(git_error)?;
            if !status.intersects(Status::WT_MODIFIED | Status::WT_DELETED)
                || status.intersects(
                    Status::WT_NEW
                        | Status::WT_RENAMED
                        | Status::WT_TYPECHANGE
                        | Status::CONFLICTED,
                )
                || index.get_path(Path::new(&path), 0).is_none()
            {
                return Err(reject(
                    "Discard requires an unstaged tracked file with an existing index entry.",
                ));
            }
            BTreeSet::from([path])
        }
        _ => return Err(unavailable()),
    };
    let files = if matches!(action.as_str(), "drop" | "dropBatch") {
        for path in &paths {
            boundary(path)?;
            root.validate_regular_path(path)
                .map_err(workspace_file_error)?;
        }
        Vec::new()
    } else if action == "ignore" {
        let mut files = Vec::new();
        let path = paths.first().ok_or_else(unavailable)?;
        let target = root.canonical_path().join(path);
        let metadata = std::fs::symlink_metadata(&target).map_err(|_| unavailable())?;
        files.push(json!([
            path,
            metadata.len(),
            format!("{:?}", metadata.modified().map_err(|_| unavailable())?)
        ]));
        if root
            .validate_regular_path(".gitignore")
            .map_err(workspace_file_error)?
        {
            let source = root
                .review_regular_source(".gitignore")
                .map_err(workspace_file_error)?;
            files.push(json!([
                ".gitignore",
                source.sha256,
                source.identity_hash,
                format!("{:?}", source.modified)
            ]));
        }
        files
    } else {
        file_reviews(
            root,
            repo,
            &index,
            &paths,
            matches!(action.as_str(), "save" | "apply" | "pop"),
            boundary,
        )?
    };
    let fingerprint = json!([config_hash(repo)?, files, ignore]);
    Ok(Plan {
        action,
        oid,
        drop_oids,
        ignore,
        message,
        paths,
        fingerprint,
        index: write::index_fingerprint(&index),
    })
}

// Verify the entire observed reflog under a single ref lock, then remove
// selected immutable OIDs in reverse order. On I/O failure, require refresh.
fn drop_batch(repo: &Repository, state: &Value, selected: &[Oid]) -> HostResult<()> {
    const STASH: &str = "refs/stash";
    let expected = state["items"]
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .map(|row| history::oid(row["oid"].as_str().ok_or_else(unavailable)?))
        .collect::<HostResult<Vec<_>>>()?;
    let mut tx = repo.transaction().map_err(git_error)?;
    tx.lock_ref(STASH).map_err(git_error)?;
    let reference = repo.find_reference(STASH).map_err(git_error)?;
    if reference.symbolic_target().map_err(git_error)?.is_some()
        || reference.target() != expected.first().copied()
    {
        return Err(unavailable());
    }
    let mut log = repo.reflog(STASH).map_err(git_error)?;
    if log.len() != expected.len()
        || !log
            .iter()
            .map(|entry| entry.id_new())
            .eq(expected.iter().copied())
    {
        return Err(unavailable());
    }
    let selected = selected.iter().copied().collect::<HashSet<_>>();
    if selected.is_empty() || !selected.iter().all(|id| expected.contains(id)) {
        return Err(unavailable());
    }
    for (pos, id) in expected.iter().enumerate().rev() {
        if selected.contains(id) {
            log.remove(pos, true).map_err(git_error)?;
        }
    }
    let next = log.get(0).map(|entry| entry.id_new());
    tx.set_reflog(STASH, log).map_err(git_error)?;
    if let Some(next) = next {
        if Some(next) != expected.first().copied() {
            let sig = git2::Signature::now("Alera", "alera@example.com").map_err(git_error)?;
            tx.set_target(STASH, next, Some(&sig), "reviewed stash batch drop")
                .map_err(git_error)?;
        }
    } else {
        tx.remove(STASH).map_err(git_error)?;
    }
    tx.commit().map_err(git_error)
}

pub(in super::super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    let mut keys = vec![
        "workspaceId",
        "gitRoot",
        "expectedBranch",
        "expectedHeadOid",
    ];
    match operation {
        WorkspaceGitScopeStashList => {}
        WorkspaceGitScopeStashPreview => keys.extend(["stashToken", "stashOid"]),
        WorkspaceGitScopeStashReview | WorkspaceGitScopeStashApply => {
            keys.extend([
                "stashToken",
                "action",
                "stashOid",
                "message",
                "relativePath",
            ]);
            if payload["action"] == "dropBatch" {
                keys.push("stashOids");
            }
            if operation == WorkspaceGitScopeStashApply {
                keys.extend(["expectedToken", "confirmed"]);
            }
        }
        _ => return Err(unavailable()),
    }
    if !write::keys_exact(payload, &keys)
        || (operation == WorkspaceGitScopeStashApply && payload["confirmed"] != true)
    {
        return Err(unavailable());
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(unavailable());
    }
    let relative = require_string_key(payload, "gitRoot")?;
    if !portable_path(&relative) {
        return Err(unavailable());
    }
    let roots = known_workspace_paths(store).await?;
    let store = store.clone();
    let payload = payload.clone();
    let runtime = tokio::runtime::Handle::current();
    spawn_blocking_workspace("Reviewed nested stash", move || {
        let _guard = SCOPE_GATE.try_lock().map_err(|_| unavailable())?;
        let workspace_root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,
            &roots,
            &relative,
            "",
        )?;
        let root = open_workspace_nested_git_root(&workspace_root, &relative)
            .map_err(workspace_file_error)?;
        let repo = verify_repository(&root)?;
        let boundary = |path: &str| {
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &workspace_root,
                &roots,
                &format!("{relative}/{path}"),
                "",
            )
        };
        let (branch, head) = history::observed_head(&root, &repo)?;
        let branch = branch.ok_or_else(unavailable)?;
        if payload["expectedBranch"] != branch || payload["expectedHeadOid"] != head.to_string() {
            return Err(unavailable());
        }
        let state = catalog(&root, &repo)?;
        let token = write::token(owner, &workspace, &root, &relative, "stashCatalog", &state)?;
        let revalidate = || -> HostResult<Repository> {
            let current = runtime
                .block_on(store.find_workspace(&workspace.id))
                .map_err(|_| unavailable())?
                .ok_or_else(unavailable)?;
            if current.instance_id != workspace.instance_id
                || current.path != workspace.path
                || current.project_id != workspace.project_id
                || current.status != WorkspaceStatus::Active
                || current.archived_at.is_some()
            {
                return Err(unavailable());
            }
            let current_roots = runtime.block_on(known_workspace_paths(&store))?;
            if current_roots.len() != roots.len()
                || current_roots.iter().any(|path| !roots.contains(path))
            {
                return Err(unavailable());
            }
            let current_workspace =
                open_validated_mobile_workspace_root(&current.path, current_roots.clone())?;
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &current_workspace,
                &current_roots,
                &relative,
                "",
            )?;
            let fresh = write::ensure_same_root(&current_workspace, &root, &relative)?;
            if history::observed_head(&root, &fresh)? != (Some(branch.clone()), head) {
                return Err(unavailable());
            }
            metadata(&root, &fresh)?;
            Ok(fresh)
        };
        let fresh = revalidate()?;
        if catalog(&root, &fresh)? != state {
            return Err(unavailable());
        }
        if operation == WorkspaceGitScopeStashList {
            let mut response = state;
            for (key, value) in payload.as_object().ok_or_else(unavailable)? {
                response[key] = value.clone();
            }
            response["stashToken"] = json!(token);
            return Ok(response);
        }
        if payload["stashToken"] != token {
            return Err(unavailable());
        }
        if operation == WorkspaceGitScopeStashPreview {
            let oid = selected(&state, &payload)?;
            for path in stash_paths(&fresh, oid, None)? {
                boundary(&path)?;
                root.validate_regular_path(&path)
                    .map_err(workspace_file_error)?;
            }
            let preview =
                git_stash_preview(root.canonical_path(), &oid.to_string()).map_err(core_error)?;
            if catalog(&root, &revalidate()?)? != state {
                return Err(unavailable());
            }
            let mut response = serde_json::to_value(preview).map_err(|_| unavailable())?;
            for (key, value) in payload.as_object().ok_or_else(unavailable)? {
                response[key] = value.clone();
            }
            return Ok(response);
        }
        let plan = prepare(&root, &fresh, &state, &payload, head, &boundary)?;
        let applying = operation == WorkspaceGitScopeStashApply;
        let mut receipt = payload.clone();
        if applying {
            receipt
                .as_object_mut()
                .ok_or_else(unavailable)?
                .remove("expectedToken");
            receipt
                .as_object_mut()
                .ok_or_else(unavailable)?
                .remove("confirmed");
        }
        let review_token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "stashMutation",
            &json!([receipt, plan.index, plan.paths, plan.fingerprint]),
        )?;
        let verified = revalidate()?;
        if catalog(&root, &verified)? != state
            || prepare(&root, &verified, &state, &payload, head, &boundary)? != plan
        {
            return Err(unavailable());
        }
        let mut saved = None;
        let mut ignore_result = None;
        if applying {
            write::check_token(&payload, &review_token)?;
            let path = root.canonical_path();
            let head_raw = head.to_string();
            let mut expected_items = state["items"].as_array().ok_or_else(unavailable)?.clone();
            match plan.action.as_str() {
                "save" => {
                    let oid = git_stash_save_tracked(
                        path,
                        &branch,
                        &head_raw,
                        plan.message.as_deref().ok_or_else(unavailable)?,
                    )
                    .map_err(core_error)?;
                    saved = Some(oid);
                }
                "apply" | "pop" => {
                    let oid = plan.oid.ok_or_else(unavailable)?.to_string();
                    if plan.action == "pop" {
                        git_stash_check_drop(path, &branch, &head_raw, &oid).map_err(core_error)?;
                    }
                    let mut args = vec![
                        "-c".into(),
                        "merge.renames=false".into(),
                        "-c".into(),
                        "rerere.enabled=false".into(),
                    ];
                    args.extend(
                        git_stash_apply_args(path, &branch, &head_raw, &oid).map_err(core_error)?,
                    );
                    runtime.block_on(sync::run(path, args, "Apply nested stash"))?;
                    let current = revalidate()?;
                    if catalog(&root, &current)?["items"] != state["items"]
                        || current.index().map_err(git_error)?.has_conflicts()
                    {
                        return Err(unavailable());
                    }
                    if plan.action == "pop" {
                        git_stash_drop_exact(path, &branch, &head_raw, &oid).map_err(core_error)?;
                        expected_items.retain(|item| item["oid"] != oid);
                    }
                }
                "drop" => {
                    let oid = plan.oid.ok_or_else(unavailable)?.to_string();
                    git_stash_drop_exact(path, &branch, &head_raw, &oid).map_err(core_error)?;
                    expected_items.retain(|item| item["oid"] != oid);
                }
                "dropBatch" => {
                    drop_batch(&verified, &state, &plan.drop_oids)?;
                    let removed = plan
                        .drop_oids
                        .iter()
                        .map(|id| id.to_string())
                        .collect::<HashSet<_>>();
                    expected_items.retain(|item| {
                        item["oid"].as_str().is_some_and(|id| !removed.contains(id))
                    });
                }
                "ignore" => {
                    let file = plan.paths.first().ok_or_else(unavailable)?;
                    let (pattern, token) = plan.ignore.as_ref().ok_or_else(unavailable)?;
                    let file_root = open_workspace_file_root(&path.to_string_lossy())
                        .map_err(workspace_file_error)?;
                    if file_root.canonical_path() != path {
                        return Err(unavailable());
                    }
                    let result = super::super::mobile_workspace_git_ignore::apply(
                        &file_root, file, "nested", token,
                    )?;
                    if result["pattern"] != *pattern
                        || !result["added"].is_boolean()
                        || !result["ignored"].is_boolean()
                    {
                        return Err(unavailable());
                    }
                    super::super::mobile_workspace_content_index::note_written_path(
                        workspace_root.canonical_path(),
                        &format!("{relative}/.gitignore"),
                    );
                    ignore_result = Some(result);
                }
                "discard" => {
                    let file = plan.paths.first().ok_or_else(unavailable)?;
                    runtime.block_on(sync::run(
                        path,
                        vec![
                            "--literal-pathspecs".into(),
                            "restore".into(),
                            "--worktree".into(),
                            "--no-recurse-submodules".into(),
                            "--".into(),
                            file.clone(),
                        ],
                        "Restore reviewed index file",
                    ))?;
                }
                _ => return Err(unavailable()),
            }
            let after = revalidate()?;
            let observed = catalog(&root, &after)?;
            if let Some(oid) = saved.as_deref() {
                let items = observed["items"].as_array().ok_or_else(unavailable)?;
                if observed["trackedChanges"] != false
                    || items.first().is_none_or(|item| item["oid"] != oid)
                    || items.iter().skip(1).ne(expected_items.iter().take(99))
                {
                    return Err(unavailable());
                }
            } else if observed["items"] != json!(expected_items) {
                return Err(unavailable());
            }
            if matches!(
                plan.action.as_str(),
                "drop" | "dropBatch" | "discard" | "ignore"
            ) && write::index_fingerprint(&regular_index(&after)?) != plan.index
            {
                return Err(unavailable());
            }
            if plan.action == "discard" {
                let file = plan.paths.first().ok_or_else(unavailable)?;
                if after
                    .status_file(Path::new(file))
                    .map_err(git_error)?
                    .intersects(
                        Status::WT_MODIFIED
                            | Status::WT_DELETED
                            | Status::WT_TYPECHANGE
                            | Status::WT_NEW,
                    )
                {
                    return Err(unavailable());
                }
            }
        }
        receipt["reviewToken"] = json!(review_token);
        receipt["reviewPaths"] = json!(plan.paths);
        receipt["applied"] = json!(applying);
        receipt["savedOid"] = json!(saved);
        if plan.action == "dropBatch" {
            receipt["removedOids"] = if applying {
                json!(
                    plan.drop_oids
                        .iter()
                        .map(|id| id.to_string())
                        .collect::<Vec<_>>()
                )
            } else {
                json!([])
            };
        }
        if let Some((pattern, _)) = plan.ignore {
            receipt["ignorePattern"] = json!(pattern);
            if let Some(result) = ignore_result {
                receipt["added"] = result["added"].clone();
                receipt["ignored"] = result["ignored"].clone();
            }
        }
        Ok(receipt)
    })
    .await
}
