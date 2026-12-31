//! Recovery of a single already-started Git operation. This is deliberately
//! separate from the in-memory integration planner: never start another
//! operation while Git has an unresolved index or operation marker.
use super::*;
use alera_core::workspace_files::{
    open_workspace_file_root, read_workspace_file_range_from_root, write_workspace_text_from_root,
};

fn marker(root: &WorkspaceNestedGitRoot, name: &str, limit: usize) -> HostResult<Option<String>> {
    let git = root.canonical_path().join(".git");
    branches::metadata_path(&git, name)?;
    let path = git.join(name);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_file() && m.len() <= limit as u64 => {
            let data = std::fs::read(&path).map_err(|_| unavailable())?;
            if data.len() > limit {
                return Err(unsupported());
            }
            Ok(Some(String::from_utf8(data).map_err(|_| unsupported())?))
        }
        _ => Err(unsupported()),
    }
}

fn current_operation(repo: &Repository) -> &'static str {
    match repo.state() {
        RepositoryState::Clean => "clean",
        RepositoryState::Merge => "merge",
        RepositoryState::CherryPick => "cherryPick",
        RepositoryState::Revert => "revert",
        _ => "unsupported",
    }
}

struct Snapshot {
    public: Value,
    fingerprint: Value,
}

fn snapshot(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    head: Oid,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Snapshot> {
    metadata(root)?;
    let operation = current_operation(repo);
    let mut public = json!({"operation":operation,"targetOid":null,"conflicts":[],"paths":[],
        "canContinue":false,"canAbort":false,"message":""});
    if !matches!(operation, "merge" | "cherryPick" | "revert") {
        return Ok(Snapshot {
            public,
            fingerprint: Value::Null,
        });
    }
    let git = root.canonical_path().join(".git");
    for name in [
        "sequencer",
        "rebase-merge",
        "rebase-apply",
        "MERGE_AUTOSTASH",
        "index.lock",
        "HEAD.lock",
    ] {
        branches::metadata_path(&git, name)?;
        match std::fs::symlink_metadata(git.join(name)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Ok(_) => {
                public["operation"] = json!("unsupported");
                return Ok(Snapshot {
                    public,
                    fingerprint: Value::Null,
                });
            }
            Err(_) => return Err(unavailable()),
        }
    }
    let merge = marker(root, "MERGE_HEAD", 256)?;
    let pick = marker(root, "CHERRY_PICK_HEAD", 256)?;
    let revert = marker(root, "REVERT_HEAD", 256)?;
    let raw = match (operation, &merge, &pick, &revert) {
        ("merge", Some(value), None, None)
        | ("cherryPick", None, Some(value), None)
        | ("revert", None, None, Some(value)) => value,
        _ => return Err(unavailable()),
    };
    // Only single-parent-target operations, not octopus or multi-step sequences.
    let target = history::oid(raw.trim())?;
    repo.find_commit(target).map_err(git_error)?;
    let orig = marker(root, "ORIG_HEAD", 256)?;
    let message = marker(root, "MERGE_MSG", 64 * 1024)?.unwrap_or_default();
    if message.contains('\0') {
        return Err(unsupported());
    }
    let mode = marker(root, "MERGE_MODE", 256)?;
    let auto = marker(root, "AUTO_MERGE", 256)?;
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    for entry in index.iter() {
        if !regular(entry.mode)
            || (entry.flags & 0x8000) != 0
            || (entry.flags_extended & 0x6000) != 0
        {
            return Err(unsupported());
        }
    }
    let found = conflicts(root, repo, &index, boundary)?;
    let mut paths = BTreeSet::new();
    let mut rows = Vec::new();
    let mut budget = MAX_PREVIEW;
    let file_root = open_workspace_file_root(&root.canonical_path().to_string_lossy())
        .map_err(workspace_file_error)?;
    if file_root.canonical_path() != root.canonical_path() {
        return Err(unavailable());
    }
    for conflict in found {
        let path = conflict.path;
        paths.insert(path.clone());
        let mut row = conflict.row;
        // Only existing, regular UTF-8 files with matching stage modes are
        // editable. Deletion/mode/rename/binary conflicts require desktop.
        let mut working = Value::Null;
        let mut working_sha = Value::Null;
        if row["manualEditable"] == true
            && root
                .validate_regular_path(&path)
                .map_err(workspace_file_error)?
            && std::fs::metadata(root.canonical_path().join(&path))
                .map_err(|_| unavailable())?
                .len()
                <= MAX_TEXT as u64
        {
            let reviewed = root
                .review_regular_source(&path)
                .map_err(workspace_file_error)?;
            let range =
                read_workspace_file_range_from_root(&file_root, &path, 0, (MAX_TEXT + 1) as u64)
                    .map_err(workspace_file_error)?;
            if range.total_bytes == range.bytes.len() as u64
                && range.bytes.len() <= MAX_TEXT
                && range.bytes.len() <= budget
                && !range.bytes.contains(&0)
                && hex::encode(Sha256::digest(&range.bytes)) == reviewed.sha256
            {
                if let Ok(text) = String::from_utf8(range.bytes) {
                    budget -= text.len();
                    working = json!(text);
                    working_sha = json!(reviewed.sha256);
                }
            }
        }
        row["working"] = working;
        row["workingSha256"] = working_sha;
        row["editable"] = json!(row["workingSha256"].is_string());
        rows.push(row);
    }
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let statuses = repo.statuses(Some(&mut opts)).map_err(git_error)?;
    let mut unstaged = false;
    let mut safe_abort = true;
    let old = repo
        .find_commit(head)
        .map_err(git_error)?
        .tree()
        .map_err(git_error)?;
    for status in statuses.iter() {
        let normalized = status.path().map_err(git_error)?.replace('\\', "/");
        let path = normalized.as_str();
        if alera_core::git::status_entry_is_ignored_junction(repo, &status) {
            if old.get_path(Path::new(path)).is_ok()
                && (0..=3).all(|stage| index.get_path(Path::new(path), stage).is_none())
            {
                safe_abort = false;
            }
            continue;
        }
        checked_path(root, path, boundary)?;
        paths.insert(path.to_owned());
        if paths.len() > MAX_PATHS {
            return Err(unsupported());
        }
        let flags = status.status();
        if flags.intersects(Status::WT_NEW | Status::WT_RENAMED | Status::WT_TYPECHANGE) {
            safe_abort = false;
        }
        if flags.intersects(
            Status::WT_NEW
                | Status::WT_MODIFIED
                | Status::WT_DELETED
                | Status::WT_RENAMED
                | Status::WT_TYPECHANGE
                | Status::CONFLICTED,
        ) {
            unstaged = true;
        }
        // A recreated file at a staged deletion is never eligible for abort.
        if old.get_path(Path::new(path)).is_ok()
            && (0..=3).all(|stage| index.get_path(Path::new(path), stage).is_none())
            && root
                .validate_regular_path(path)
                .map_err(workspace_file_error)?
        {
            safe_abort = false;
        }
    }
    // Account for deleted entries even if ignored recreated paths are omitted
    // by status enumeration. No overwrite of a new ignored file on abort.
    for delta in repo
        .diff_tree_to_index(Some(&old), Some(&index), None)
        .map_err(git_error)?
        .deltas()
    {
        for file in [delta.old_file(), delta.new_file()] {
            if !matches!(
                file.mode(),
                FileMode::Unreadable | FileMode::Blob | FileMode::BlobExecutable
            ) {
                return Err(unsupported());
            }
            let path = file.path().and_then(Path::to_str).ok_or_else(unsupported)?;
            checked_path(root, path, boundary)?;
            paths.insert(path.to_owned());
            if paths.len() > MAX_PATHS {
                return Err(unsupported());
            }
            if old.get_path(Path::new(path)).is_ok()
                && (0..=3).all(|stage| index.get_path(Path::new(path), stage).is_none())
                && root
                    .validate_regular_path(path)
                    .map_err(workspace_file_error)?
            {
                safe_abort = false;
            }
        }
    }
    let has_conflicts = index.has_conflicts();
    let tree = if !has_conflicts {
        Some(index.write_tree_to(repo).map_err(git_error)?)
    } else {
        None
    };
    let can_continue = !has_conflicts
        && !unstaged
        && tree.is_some()
        && (operation == "merge" || tree != Some(old.id()));
    let can_abort = safe_abort
        && (operation != "merge"
            || orig
                .as_deref()
                .is_some_and(|value| value.trim() == head.to_string()));
    public = json!({"operation":operation,"targetOid":target.to_string(),"conflicts":rows,
        "paths":paths,"canContinue":can_continue,"canAbort":can_abort,"message":message});
    let fingerprint = json!([
        stash::config_hash(repo)?,
        write::index_fingerprint(&index),
        working_fingerprint(root, &paths)?,
        merge,
        pick,
        revert,
        orig,
        message,
        mode,
        auto
    ]);
    Ok(Snapshot {
        public,
        fingerprint,
    })
}

fn prepare(state: &Snapshot, payload: &Value) -> HostResult<Value> {
    let action = require_string_key(payload, "action")?;
    let operation = state.public["operation"].as_str().ok_or_else(unavailable)?;
    if !matches!(operation, "merge" | "cherryPick" | "revert") {
        return Err(unavailable());
    }
    match action.as_str() {
        "resolve" => {
            if !payload["message"].is_null() {
                return Err(unavailable());
            }
            let path = require_string_key(payload, "path")?;
            let conflict = state.public["conflicts"]
                .as_array()
                .ok_or_else(unavailable)?
                .iter()
                .find(|row| row["path"] == path && row["editable"] == true)
                .ok_or_else(unavailable)?;
            let choice = require_string_key(payload, "choice")?;
            let text = match choice.as_str() {
                "ours" | "theirs" if payload["content"].is_null() => conflict[&choice].as_str(),
                "manual" => payload["content"].as_str(),
                _ => None,
            }
            .filter(|text| valid_manual(text))
            .ok_or_else(unsupported)?;
            Ok(
                json!({"path":path,"choice":choice,"content":text,"workingSha256":conflict["workingSha256"]}),
            )
        }
        "continue" if state.public["canContinue"] == true => {
            if !payload["path"].is_null()
                || !payload["choice"].is_null()
                || !payload["content"].is_null()
            {
                return Err(unavailable());
            }
            let message = require_string_key(payload, "message")?;
            if message.trim().is_empty() || message.len() > 64 * 1024 || message.contains('\0') {
                return Err(unsupported());
            }
            Ok(json!({"message":message}))
        }
        "abort" if state.public["canAbort"] == true => {
            if ["path", "choice", "content", "message"]
                .iter()
                .any(|key| !payload[*key].is_null())
            {
                return Err(unavailable());
            }
            Ok(json!({"paths":state.public["paths"]}))
        }
        _ => Err(unavailable()),
    }
}

fn apply(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    branch: &str,
    head: Oid,
    state: &Snapshot,
    payload: &Value,
    plan: &Value,
    boundary: &impl Fn(&str) -> HostResult<()>,
    runtime: &tokio::runtime::Handle,
) -> HostResult<Oid> {
    let action = require_string_key(payload, "action")?;
    let operation = state.public["operation"].as_str().ok_or_else(unavailable)?;
    let target = history::oid(state.public["targetOid"].as_str().ok_or_else(unavailable)?)?;
    let fresh = snapshot(root, repo, head, boundary)?;
    if fresh.public != state.public
        || fresh.fingerprint != state.fingerprint
        || prepare(&fresh, payload)? != *plan
    {
        return Err(unavailable());
    }
    if action == "abort" {
        let command = match operation {
            "merge" => "merge",
            "cherryPick" => "cherry-pick",
            "revert" => "revert",
            _ => return Err(unavailable()),
        };
        runtime.block_on(sync::run(
            root.canonical_path(),
            vec![command.into(), "--abort".into()],
            "Abort nested Git operation",
        ))?;
        if history::observed_head(root, repo)? != (Some(branch.to_owned()), head)
            || repo.state() != RepositoryState::Clean
        {
            return Err(unavailable());
        }
        return Ok(head);
    }
    let reference = format!("refs/heads/{branch}");
    let mut tx = repo.transaction().map_err(git_error)?;
    tx.lock_ref(&reference).map_err(git_error)?;
    if history::observed_head(root, repo)? != (Some(branch.to_owned()), head) {
        return Err(unavailable());
    }
    let fresh = snapshot(root, repo, head, boundary)?;
    if fresh.public != state.public
        || fresh.fingerprint != state.fingerprint
        || prepare(&fresh, payload)? != *plan
    {
        return Err(unavailable());
    }
    if action == "resolve" {
        let path = plan["path"].as_str().ok_or_else(unavailable)?;
        let text = plan["content"].as_str().ok_or_else(unavailable)?;
        let sha = plan["workingSha256"].as_str().ok_or_else(unavailable)?;
        let mut index = repo.index().map_err(git_error)?;
        index.read(true).map_err(git_error)?;
        let mut conflict = conflicts(root, repo, &index, boundary)?
            .into_iter()
            .find(|c| c.path == path)
            .ok_or_else(unavailable)?;
        if !conflict.manual_editable() {
            return Err(unsupported());
        }
        // Reuse the existing atomic compare-and-replace helper. Stage exactly
        // the reviewed bytes, not a new read of mutable working-file content.
        let file_root = open_workspace_file_root(&root.canonical_path().to_string_lossy())
            .map_err(workspace_file_error)?;
        if file_root.canonical_path() != root.canonical_path() {
            return Err(unavailable());
        }
        let selected = Resolution {
            choice: "manual".into(),
            content: Some(text.to_owned()),
        };
        conflict.resolve(repo, &mut index, &selected)?;
        write_workspace_text_from_root(&file_root, path, sha, text)
            .map_err(workspace_file_error)?;
        index.write().map_err(git_error)?;
        let mut actual = repo.index().map_err(git_error)?;
        actual.read(true).map_err(git_error)?;
        let entry = actual
            .get_path(Path::new(path), 0)
            .ok_or_else(unavailable)?;
        if (1..=3).any(|stage| actual.get_path(Path::new(path), stage).is_some())
            || entry.id != repo.blob(text.as_bytes()).map_err(git_error)?
            || root
                .review_regular_source(path)
                .map_err(workspace_file_error)?
                .sha256
                != hex::encode(Sha256::digest(text.as_bytes()))
        {
            return Err(unavailable());
        }
        return Ok(head);
    }
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    if index.has_conflicts() {
        return Err(unavailable());
    }
    worktree_matches_index(repo)?;
    let tree = repo
        .find_tree(index.write_tree_to(repo).map_err(git_error)?)
        .map_err(git_error)?;
    let old = repo.find_commit(head).map_err(git_error)?;
    let source = repo.find_commit(target).map_err(git_error)?;
    let sig = repo.signature().map_err(git_error)?;
    let message = plan["message"].as_str().ok_or_else(unavailable)?;
    let new = match operation {
        "merge" => repo.commit(None, &sig, &sig, message, &tree, &[&old, &source]),
        "cherryPick" => repo.commit(None, &source.author(), &sig, message, &tree, &[&old]),
        "revert" => repo.commit(None, &sig, &sig, message, &tree, &[&old]),
        _ => return Err(unavailable()),
    }
    .map_err(git_error)?;
    tx.set_target(
        &reference,
        new,
        None,
        "alera: continue reviewed integration",
    )
    .map_err(git_error)?;
    tx.commit().map_err(git_error)?;
    repo.cleanup_state().map_err(git_error)?;
    if history::observed_head(root, repo)? != (Some(branch.to_owned()), new)
        || repo.state() != RepositoryState::Clean
    {
        return Err(unavailable());
    }
    branches::clean_checkout(repo)?;
    Ok(new)
}

pub(in super::super::super) async fn handle(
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
        "scopeToken",
    ];
    if operation != WorkspaceGitScopeRecoveryState {
        keys.extend([
            "recoveryToken",
            "action",
            "path",
            "choice",
            "content",
            "message",
        ]);
        if operation == WorkspaceGitScopeRecoveryApply {
            keys.extend(["expectedToken", "confirmed"]);
        }
    }
    if !matches!(
        operation,
        WorkspaceGitScopeRecoveryState
            | WorkspaceGitScopeRecoveryReview
            | WorkspaceGitScopeRecoveryApply
    ) || !write::keys_exact(payload, &keys)
        || (operation == WorkspaceGitScopeRecoveryApply && payload["confirmed"] != true)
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
    spawn_blocking_workspace("Reviewed nested Git recovery", move || {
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
        let (branch, head) = history::observed_head(&root, &repo)?;
        let branch = branch.ok_or_else(unavailable)?;
        if payload["expectedBranch"] != branch || payload["expectedHeadOid"] != head.to_string() {
            return Err(unavailable());
        }
        let scope_token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "history",
            &json!([Some(&branch), head.to_string()]),
        )?;
        if payload["scopeToken"] != scope_token {
            return Err(unavailable());
        }
        let boundary = |path: &str| {
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &workspace_root,
                &roots,
                &format!("{relative}/{path}"),
                "",
            )
        };
        let revalidate = |expected: Oid| -> HostResult<Repository> {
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
                || current_roots.iter().any(|p| !roots.contains(p))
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
            if history::observed_head(&root, &fresh)? != (Some(branch.clone()), expected) {
                return Err(unavailable());
            }
            Ok(fresh)
        };
        let state = snapshot(&root, &repo, head, &boundary)?;
        let token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "recoveryState",
            &json!([scope_token, state.public, state.fingerprint]),
        )?;
        let fresh = revalidate(head)?;
        let observed = snapshot(&root, &fresh, head, &boundary)?;
        if observed.public != state.public || observed.fingerprint != state.fingerprint {
            return Err(unavailable());
        }
        let mut receipt = payload.clone();
        if operation == WorkspaceGitScopeRecoveryState {
            receipt["recoveryToken"] = json!(token);
            receipt["state"] = state.public;
            return Ok(receipt);
        }
        if payload["recoveryToken"] != token {
            return Err(unavailable());
        }
        let applying = operation == WorkspaceGitScopeRecoveryApply;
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
        let plan = prepare(&state, &payload)?;
        let review = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "recoveryReview",
            &json!([receipt, state.public, state.fingerprint, plan]),
        )?;
        let mut result_head = head;
        let mut result_state = state.public.clone();
        if applying {
            write::check_token(&payload, &review)?;
            result_head = apply(
                &root, &fresh, &branch, head, &state, &payload, &plan, &boundary, &runtime,
            )?;
            let actual = revalidate(result_head)?;
            result_state = snapshot(&root, &actual, result_head, &boundary)?.public;
            if payload["action"] == "resolve" {
                if result_state["operation"] != state.public["operation"]
                    || result_state["conflicts"]
                        .as_array()
                        .is_none_or(|rows| rows.iter().any(|row| row["path"] == payload["path"]))
                {
                    return Err(unavailable());
                }
                super::super::super::mobile_workspace_content_index::note_written_path(
                    workspace_root.canonical_path(),
                    &format!(
                        "{relative}/{}",
                        payload["path"].as_str().ok_or_else(unavailable)?
                    ),
                );
            } else if result_state["operation"] != "clean" {
                return Err(unavailable());
            }
        }
        receipt["reviewToken"] = json!(review);
        receipt["applied"] = json!(applying);
        receipt["plan"] = plan;
        receipt["resultHeadOid"] = json!(result_head.to_string());
        receipt["state"] = result_state;
        Ok(receipt)
    })
    .await
}
