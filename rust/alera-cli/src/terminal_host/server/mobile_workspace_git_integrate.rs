//! Reviewed mobile Git integration. Reuse the desktop Git implementation,
//! never accept a command line or arbitrary revision expression from a phone.
use super::{
    known_workspace_paths, open_mobile_git_repository, open_validated_mobile_workspace_root,
    require_string_key, spawn_blocking_workspace, workspace_for_mobile_file_request, HostError,
    HostResult, MobileWorkspaceFileOperation,
};
use alera_core::git::{self, GitErrorKind};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use alera_core::workspace_files::{
    is_protected_workspace_path, read_workspace_file_range_from_root, WorkspaceFileErrorKind,
    WorkspaceFileRoot,
};
use git2::{BranchType, Oid, Repository, RepositoryState, Status, StatusOptions};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Component, Path};

const MAX_CONFLICTS: usize = 200;
const MAX_TAGS: usize = 512;
const MAX_PREVIEW: u64 = 128 * 1024;

fn unavailable() -> HostError {
    HostError::state("Git integration could not be confirmed; refresh before retrying")
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}
fn oid(raw: &str) -> HostResult<Oid> {
    if raw.len() != 40 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(HostError::format("Full commit ID required"));
    }
    Oid::from_str(raw).map_err(git_error)
}
fn path_str(path: &Path) -> HostResult<&str> {
    path.to_str().ok_or_else(unavailable)
}
fn snapshot(repo: &mut Repository) -> HostResult<Value> {
    let head = repo.head().map_err(git_error)?;
    let branch = head
        .name()
        .map_err(git_error)?
        .strip_prefix("refs/heads/")
        .ok_or_else(|| HostError::state("An attached local branch is required"))?
        .to_owned();
    let head_oid = head.peel_to_commit().map_err(git_error)?.id();
    drop(head);
    let state = match repo.state() {
        RepositoryState::Clean => "clean",
        RepositoryState::Merge => "merge",
        _ => "other",
    };
    let mut merge_heads = Vec::new();
    if state == "merge" {
        repo.mergehead_foreach(|id| {
            merge_heads.push(id.to_string());
            merge_heads.len() <= 8
        })
        .map_err(git_error)?;
        if merge_heads.is_empty() || merge_heads.len() > 8 {
            return Err(HostError::state("Unsupported merge state"));
        }
    }
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    let mut hash = Sha256::new();
    for entry in index.iter() {
        hash.update((entry.path.len() as u64).to_le_bytes());
        hash.update(&entry.path);
        hash.update(entry.id.as_bytes());
        hash.update(entry.mode.to_le_bytes());
        hash.update(entry.flags.to_le_bytes());
        hash.update(entry.flags_extended.to_le_bytes());
    }
    let mut conflicts = Vec::new();
    let mut truncated = false;
    for conflict in index.conflicts().map_err(git_error)? {
        let conflict = conflict.map_err(git_error)?;
        let entry = conflict
            .our
            .or(conflict.their)
            .or(conflict.ancestor)
            .ok_or_else(unavailable)?;
        let name = std::str::from_utf8(&entry.path).map_err(|_| unavailable())?;
        if conflicts.len() == MAX_CONFLICTS {
            truncated = true;
            break;
        }
        conflicts.push(name.to_owned());
    }
    conflicts.sort();
    conflicts.dedup();
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let statuses = repo.statuses(Some(&mut options)).map_err(git_error)?;
    let statuses = statuses
        .iter()
        .filter(|entry| !alera_core::git::status_entry_is_ignored_junction(repo, entry))
        .collect::<Vec<_>>();
    let clean = state == "clean" && statuses.is_empty() && !index.has_conflicts();
    let unstaged = statuses.iter().any(|entry| {
        entry.status().intersects(
            Status::WT_NEW
                | Status::WT_MODIFIED
                | Status::WT_DELETED
                | Status::WT_RENAMED
                | Status::WT_TYPECHANGE
                | Status::CONFLICTED,
        )
    });
    Ok(json!({
        "branch": branch, "headOid": head_oid.to_string(), "state": state,
        "indexFingerprint": hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
        "mergeHeads": merge_heads, "conflicts": conflicts, "truncated": truncated,
        "clean": clean, "canFinish": state == "merge" && !index.has_conflicts() && !unstaged,
    }))
}

fn checked_path(path: &str) -> HostResult<&Path> {
    let relative = Path::new(path);
    if path.is_empty()
        || path.len() > 4096
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || is_protected_workspace_path(relative)
    {
        return Err(HostError::format(
            "Select a safe workspace-relative conflict path",
        ));
    }
    Ok(relative)
}

// Restrict automatic resolution to single-path regular text conflicts. Complex
// rename, submodule, symlink and binary conflicts remain desktop/manual work.
fn simple_conflict(repo: &Repository, path: &str) -> HostResult<()> {
    checked_path(path)?;
    let index = repo.index().map_err(git_error)?;
    for item in index.conflicts().map_err(git_error)? {
        let conflict = item.map_err(git_error)?;
        let entries = [conflict.ancestor, conflict.our, conflict.their];
        if !entries
            .iter()
            .flatten()
            .any(|entry| entry.path == path.as_bytes())
        {
            continue;
        }
        if entries
            .iter()
            .flatten()
            .all(|entry| entry.path == path.as_bytes() && matches!(entry.mode, 0o100644 | 0o100755))
        {
            return Ok(());
        }
        break;
    }
    Err(HostError::state(
        "Complex conflict requires desktop or Terminal resolution",
    ))
}

fn working_preview(root: &WorkspaceFileRoot, path: &str) -> HostResult<(Option<String>, String)> {
    let relative = checked_path(path)?;
    let mut current = root.canonical_path().to_owned();
    for part in relative.components() {
        current.push(part.as_os_str());
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => return Err(unavailable()),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => return Err(unavailable()),
        }
    }
    match read_workspace_file_range_from_root(root, path, 0, MAX_PREVIEW) {
        Ok(range) if range.total_bytes <= MAX_PREVIEW && !range.bytes.contains(&0) => {
            let digest = Sha256::digest(&range.bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            let text = String::from_utf8(range.bytes).map_err(|_| unavailable())?;
            Ok((Some(text), digest))
        }
        Err(error) if error.kind == WorkspaceFileErrorKind::NotFound => {
            Ok((None, "missing".into()))
        }
        _ => Err(HostError::state(
            "Binary, large or unsafe file requires manual resolution",
        )),
    }
}

fn preview(repo: &Repository, root: &WorkspaceFileRoot, path: &str) -> HostResult<Value> {
    simple_conflict(repo, path)?;
    let source = git::merge_conflict_preview(path_str(root.canonical_path())?, path)
        .map_err(|_| unavailable())?;
    if source.is_binary {
        return Err(HostError::state(
            "Binary or large conflict requires manual resolution",
        ));
    }
    let (working, digest) = working_preview(root, path)?;
    Ok(
        json!({"path": path, "base": source.base, "ours": source.ours,
        "theirs": source.theirs, "working": working, "workingDigest": digest}),
    )
}

fn ref_name(name: &str, prefix: &str) -> HostResult<String> {
    if name.is_empty()
        || name.len() > 255
        || name.starts_with('-')
        || name.trim() != name
        || !git2::Reference::is_valid_name(&format!("{prefix}{name}"))
    {
        return Err(HostError::format("Invalid Git ref name"));
    }
    Ok(format!("{prefix}{name}"))
}

fn tag_remotes(repo: &Repository) -> HostResult<Vec<String>> {
    let mut names: Vec<String> = repo
        .remotes()
        .map_err(git_error)?
        .iter()
        .filter_map(|entry| entry.ok().flatten())
        .filter(|name| {
            !name.is_empty()
                && !name.starts_with('-')
                && name.len() <= 255
                && git2::Reference::is_valid_name(&format!("refs/remotes/{name}/tag"))
        })
        .map(str::to_owned)
        .collect();
    names.sort();
    names.dedup();
    names.truncate(128);
    Ok(names)
}

fn tag_items(repo: &Repository) -> HostResult<Value> {
    let mut items = Vec::new();
    let mut truncated = false;
    for entry in repo.references_glob("refs/tags/*").map_err(git_error)? {
        let reference = entry.map_err(git_error)?;
        let name = reference
            .name()
            .map_err(git_error)?
            .strip_prefix("refs/tags/")
            .ok_or_else(unavailable)?;
        let Some(target) = reference.target() else {
            continue;
        };
        if items.len() == MAX_TAGS {
            truncated = true;
            break;
        }
        items.push(json!({
            "name": name, "objectOid": target.to_string(),
            "commitOid": reference.peel_to_commit().ok().map(|commit| commit.id().to_string()),
            "annotated": repo.find_tag(target).is_ok(),
        }));
    }
    items.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"items":items,"truncated":truncated,"remotes":tag_remotes(repo)?}))
}

fn remote_tag_plan(repo: &mut Repository, payload: &Value) -> HostResult<(Value, Vec<String>)> {
    let before = snapshot(repo)?;
    if payload["confirmed"] != true
        || payload.get("expected") != Some(&before)
        || before["state"] != "clean"
    {
        return Err(HostError::state(
            "Review the current Git state before transferring tags",
        ));
    }
    let remote = require_string_key(payload, "remote")?;
    if !tag_remotes(repo)?.contains(&remote) {
        return Err(HostError::state("Select a configured Git remote"));
    }
    let action = require_string_key(payload, "action")?;
    let args = match action.as_str() {
        "pushTag" => {
            let name = require_string_key(payload, "name")?;
            let target = oid(&require_string_key(payload, "objectOid")?)?;
            let reference = ref_name(&name, "refs/tags/")?;
            if repo.find_reference(&reference).map_err(git_error)?.target() != Some(target) {
                return Err(HostError::state("Tag changed; review again"));
            }
            vec![
                "-c".into(),
                format!("remote.{remote}.mirror=false"),
                "-c".into(),
                "push.followTags=false".into(),
                "push".into(),
                "--no-force".into(),
                "--no-follow-tags".into(),
                "--recurse-submodules=no".into(),
                "--".into(),
                remote,
                format!("{target}:{reference}"),
            ]
        }
        "fetchTags" => vec![
            "-c".into(),
            "fetch.pruneTags=false".into(),
            "-c".into(),
            format!("remote.{remote}.pruneTags=false"),
            "fetch".into(),
            "--no-prune".into(),
            "--no-tags".into(),
            "--no-recurse-submodules".into(),
            "--no-write-fetch-head".into(),
            "--refmap=".into(),
            "--".into(),
            remote,
            "refs/tags/*:refs/tags/*".into(),
        ],
        _ => return Err(HostError::format("Unsupported remote tag operation")),
    };
    Ok((before, args))
}

fn validate_linear_drop(repo: &Repository, head: Oid, target: Oid) -> HostResult<()> {
    let mut cursor = head;
    // Dropping a commit in a merged side history would flatten or rewrite
    // unrelated merges. The mobile action intentionally supports linear history.
    for _ in 0..20_000 {
        let commit = repo.find_commit(cursor).map_err(git_error)?;
        if commit.parent_count() != 1 {
            break;
        }
        if cursor == target {
            return Ok(());
        }
        cursor = commit.parent_id(0).map_err(git_error)?;
    }
    Err(HostError::state(
        "Drop requires a non-root commit in the current linear history",
    ))
}

fn mutate(repo: &mut Repository, root: &WorkspaceFileRoot, payload: &Value) -> HostResult<Value> {
    if payload["confirmed"] != true {
        return Err(HostError::format("Review and confirm Git operation"));
    }
    let before = snapshot(repo)?;
    if payload.get("expected") != Some(&before) {
        return Err(HostError::state(
            "Git state changed; refresh before retrying",
        ));
    }
    let path = path_str(root.canonical_path())?;
    let action = require_string_key(payload, "action")?;
    let mut outcome = "completed";
    let mut ref_receipt = Value::Null;
    match action.as_str() {
        "reset" => {
            if before["state"] != "clean" {
                return Err(HostError::state("Finish the current Git operation first"));
            }
            let target = oid(&require_string_key(payload, "targetOid")?)?;
            let commit = repo.find_commit(target).map_err(git_error)?;
            let mode = require_string_key(payload, "resetMode")?;
            match mode.as_str() {
                "soft" => git::reset_to_commit(path, &target.to_string(), git::GitResetMode::Soft)
                    .map_err(|_| unavailable())?,
                "mixed" => {
                    git::reset_to_commit(path, &target.to_string(), git::GitResetMode::Mixed)
                        .map_err(|_| unavailable())?
                }
                "hard" => {
                    if before["clean"] != true || payload["confirmHardReset"] != true {
                        return Err(HostError::state(
                            "Hard reset requires a clean working tree and explicit confirmation",
                        ));
                    }
                    // A safe preflight with ignored-file protection ensures an
                    // untracked ignored file cannot be silently overwritten.
                    let mut check = git2::build::CheckoutBuilder::new();
                    check.safe().dry_run().overwrite_ignored(false);
                    repo.checkout_tree(commit.as_object(), Some(&mut check))
                        .map_err(git_error)?;
                    let mut checkout = git2::build::CheckoutBuilder::new();
                    checkout.force().overwrite_ignored(false);
                    repo.reset(
                        commit.as_object(),
                        git2::ResetType::Hard,
                        Some(&mut checkout),
                    )
                    .map_err(git_error)?;
                }
                _ => return Err(HostError::format("Select soft, mixed or hard reset")),
            }
            drop(commit);
            let after = snapshot(repo)?;
            if after["headOid"] != target.to_string()
                || after["state"] != "clean"
                || (mode == "soft" && before["indexFingerprint"] != after["indexFingerprint"])
                || (mode == "hard" && after["clean"] != true)
            {
                return Err(unavailable());
            }
            if mode != "soft" {
                let mut index = repo.index().map_err(git_error)?;
                index.read(true).map_err(git_error)?;
                let tree = index.write_tree().map_err(git_error)?;
                if tree != repo.find_commit(target).map_err(git_error)?.tree_id() {
                    return Err(unavailable());
                }
            }
        }
        "createBranchAtCommit" | "createTag" => {
            if before["state"] != "clean" {
                return Err(HostError::state(
                    "Finish the in-progress Git operation first",
                ));
            }
            let name = require_string_key(payload, "name")?;
            let target = oid(&require_string_key(payload, "targetOid")?)?;
            let commit = repo.find_commit(target).map_err(git_error)?;
            let is_tag = action == "createTag";
            let full_ref = ref_name(&name, if is_tag { "refs/tags/" } else { "refs/heads/" })?;
            if is_tag {
                let message = match payload.get("message") {
                    None | Some(Value::Null) => None,
                    Some(value) => Some(
                        value
                            .as_str()
                            .filter(|text| {
                                !text.trim().is_empty()
                                    && text.len() <= 64 * 1024
                                    && !text.contains('\0')
                            })
                            .ok_or_else(|| HostError::format("Invalid annotated tag message"))?,
                    ),
                };
                git::create_tag(path, &target.to_string(), &name, message)
                    .map_err(|_| unavailable())?;
            } else {
                if !git2::Branch::name_is_valid(&name).map_err(git_error)? {
                    return Err(HostError::format("Invalid branch name"));
                }
                repo.branch(&name, &commit, false).map_err(git_error)?;
            }
            let reference = repo.find_reference(&full_ref).map_err(git_error)?;
            let object = reference.target().ok_or_else(unavailable)?;
            if reference.peel_to_commit().map_err(git_error)?.id() != target
                || (!is_tag && object != target)
            {
                return Err(unavailable());
            }
            ref_receipt =
                json!({"name":name,"objectOid":object.to_string(),"targetOid":target.to_string()});
        }
        "deleteTag" => {
            if before["state"] != "clean" {
                return Err(HostError::state(
                    "Finish the in-progress Git operation first",
                ));
            }
            let name = require_string_key(payload, "name")?;
            let expected = oid(&require_string_key(payload, "objectOid")?)?;
            let full_ref = ref_name(&name, "refs/tags/")?;
            let mut transaction = repo.transaction().map_err(git_error)?;
            transaction.lock_ref(&full_ref).map_err(git_error)?;
            let reference = repo.find_reference(&full_ref).map_err(git_error)?;
            if reference.target() != Some(expected) {
                return Err(HostError::state("Tag changed; review again"));
            }
            transaction.remove(&full_ref).map_err(git_error)?;
            transaction.commit().map_err(git_error)?;
            match repo.find_reference(&full_ref) {
                Err(error) if error.code() == git2::ErrorCode::NotFound => {}
                _ => return Err(unavailable()),
            }
            ref_receipt = json!({"name":name,"objectOid":expected.to_string()});
        }
        "merge" | "rebase" | "mergeCommit" | "rebaseCommit" | "cherryPick" | "revert"
        | "dropCommit" => {
            if before["clean"] != true {
                return Err(HostError::state(
                    "Commit or stash all changes before integration",
                ));
            }
            let target = oid(&require_string_key(payload, "targetOid")?)?;
            let commit = repo.find_commit(target).map_err(git_error)?;
            let mut mainline = None;
            if matches!(action.as_str(), "cherryPick" | "revert") {
                mainline = match payload.get("mainline") {
                    None | Some(Value::Null) => None,
                    Some(value) => Some(
                        value
                            .as_u64()
                            .and_then(|n| u32::try_from(n).ok())
                            .ok_or_else(|| HostError::format("Invalid merge mainline"))?,
                    ),
                };
                if (commit.parent_count() > 1
                    && !mainline.is_some_and(|n| n > 0 && n as usize <= commit.parent_count()))
                    || (commit.parent_count() <= 1 && mainline.is_some())
                {
                    return Err(HostError::format("Review the merge commit mainline parent"));
                }
            } else if action == "dropCommit" {
                validate_linear_drop(
                    repo,
                    oid(before["headOid"].as_str().ok_or_else(unavailable)?)?,
                    target,
                )?;
            } else if matches!(action.as_str(), "merge" | "rebase") {
                let name = require_string_key(payload, "sourceName")?;
                let remote = payload["sourceRemote"]
                    .as_bool()
                    .ok_or_else(|| HostError::format("Exact branch kind required"))?;
                let source = repo
                    .find_branch(
                        &name,
                        if remote {
                            BranchType::Remote
                        } else {
                            BranchType::Local
                        },
                    )
                    .map_err(git_error)?;
                if source.get().symbolic_target().map_err(git_error)?.is_some()
                    || source.get().peel_to_commit().map_err(git_error)?.id() != target
                {
                    return Err(HostError::state("Target branch moved; review again"));
                }
                if !remote && before["branch"] == name {
                    return Err(HostError::state("Select a different branch"));
                }
            }
            drop(commit);
            let exact = target.to_string();
            let result = match action.as_str() {
                "merge" | "mergeCommit" => git::merge_ref(path, &exact).map(|_| ()),
                "rebase" | "rebaseCommit" => git::rebase_onto(path, &exact),
                "dropCommit" => git::drop_commit(path, &exact),
                "revert" => git::revert_commit(path, &exact, mainline).map(|_| ()),
                _ => git::cherry_pick_commit(path, &exact, mainline).map(|_| ()),
            };
            if let Err(error) = result {
                let after = snapshot(repo)?;
                outcome = if matches!(action.as_str(), "merge" | "mergeCommit")
                    && after["state"] == "merge"
                {
                    "conflict"
                } else if error.kind == GitErrorKind::Conflict && after == before {
                    "aborted"
                } else {
                    "unconfirmed"
                };
            }
        }
        "abortMerge" => {
            if before["state"] != "merge" {
                return Err(unavailable());
            }
            git::abort_merge_in_progress(path).map_err(|_| unavailable())?;
        }
        "resolve" => {
            if before["state"] != "merge" || before["truncated"] == true {
                return Err(unavailable());
            }
            let relative = require_string_key(payload, "relativePath")?;
            let checked = preview(repo, root, &relative)?;
            if payload["workingDigest"] != checked["workingDigest"] {
                return Err(HostError::state("Conflict file changed; review it again"));
            }
            let choice = require_string_key(payload, "choice")?;
            match choice.as_str() {
                "ours" | "theirs" => {
                    git::resolve_merge_conflict(path, &relative, choice == "ours")
                        .map_err(|_| unavailable())?;
                }
                "manual" => {
                    let relative_path = checked_path(&relative)?;
                    let mut index = repo.index().map_err(git_error)?;
                    index.read(true).map_err(git_error)?;
                    if checked["working"].is_null() {
                        index.conflict_remove(relative_path).map_err(git_error)?;
                        if index.get_path(relative_path, 0).is_some() {
                            index.remove_path(relative_path).map_err(git_error)?;
                        }
                    } else {
                        index.add_path(relative_path).map_err(git_error)?;
                        // add_path normally clears higher stages. Require it
                        // explicitly so a success receipt cannot hide a conflict.
                        if (1..=3).any(|stage| index.get_path(relative_path, stage).is_some()) {
                            index.conflict_remove(relative_path).map_err(git_error)?;
                        }
                    }
                    index.write().map_err(git_error)?;
                }
                _ => return Err(HostError::format("Unknown resolution")),
            }
        }
        "finishMerge" => {
            if before["canFinish"] != true {
                return Err(HostError::state(
                    "Resolve and stage all merge changes first",
                ));
            }
            let message = require_string_key(payload, "message")?;
            if message.trim().is_empty() || message.len() > 64 * 1024 || message.contains('\0') {
                return Err(HostError::format(
                    "A valid merge commit message is required",
                ));
            }
            let branch = before["branch"].as_str().ok_or_else(unavailable)?;
            let expected_head = oid(before["headOid"].as_str().ok_or_else(unavailable)?)?;
            let head = repo.find_commit(expected_head).map_err(git_error)?;
            let mut parents = vec![head];
            for id in before["mergeHeads"].as_array().ok_or_else(unavailable)? {
                parents.push(
                    repo.find_commit(oid(id.as_str().ok_or_else(unavailable)?)?)
                        .map_err(git_error)?,
                );
            }
            let mut index = repo.index().map_err(git_error)?;
            index.read(true).map_err(git_error)?;
            if index.has_conflicts() {
                return Err(unavailable());
            }
            let tree = repo
                .find_tree(index.write_tree().map_err(git_error)?)
                .map_err(git_error)?;
            let signature = repo.signature().map_err(git_error)?;
            let refs = parents.iter().collect::<Vec<_>>();
            let new = repo
                .commit(None, &signature, &signature, message.trim(), &tree, &refs)
                .map_err(git_error)?;
            repo.reference_matching(
                &format!("refs/heads/{branch}"),
                new,
                true,
                expected_head,
                "mobile: finish reviewed merge",
            )
            .map_err(git_error)?;
            repo.cleanup_state().map_err(git_error)?;
        }
        _ => return Err(HostError::format("Unsupported Git integration action")),
    }
    let after = snapshot(repo)?;
    if after["branch"] != before["branch"] {
        return Err(unavailable());
    }
    if outcome == "completed" {
        if matches!(
            action.as_str(),
            "merge"
                | "rebase"
                | "mergeCommit"
                | "rebaseCommit"
                | "dropCommit"
                | "reset"
                | "cherryPick"
                | "revert"
                | "finishMerge"
                | "abortMerge"
        ) && after["state"] != "clean"
        {
            return Err(unavailable());
        }
        if action == "resolve"
            && (after["state"] != "merge"
                || after["conflicts"]
                    .as_array()
                    .is_some_and(|items| items.contains(&payload["relativePath"])))
        {
            return Err(unavailable());
        }
    }
    let mut result = json!({"snapshot": after, "action": action, "outcome": outcome});
    if !ref_receipt.is_null() {
        if result["snapshot"] != before {
            return Err(unavailable());
        }
        result["refReceipt"] = ref_receipt;
        if matches!(action.as_str(), "createTag" | "deleteTag") {
            result["tags"] = tag_items(repo)?;
        }
    }
    Ok(result)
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
    let current = store
        .find_workspace(&workspace.id)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    if current.path != workspace.path
        || current.project_id != workspace.project_id
        || current.instance_id != workspace.instance_id
        || current.branch != workspace.branch
        || current.status != WorkspaceStatus::Active
        || current.archived_at.is_some()
    {
        return Err(unavailable());
    }
    let write = operation == MobileWorkspaceFileOperation::WorkspaceGitIntegrate;
    if write
        && (payload["expectedProjectId"].as_str() != Some(workspace.project_id.as_str())
            || payload["expectedInstanceId"].as_str() != Some(workspace.instance_id.as_str()))
    {
        return Err(HostError::state("Workspace identity changed"));
    }
    if write && payload["action"] == "createBranchAtCommit" {
        let name = require_string_key(payload, "name")?;
        if store
            .list_workspaces(&workspace.project_id)
            .await
            .map_err(|_| unavailable())?
            .iter()
            .any(|item| item.branch.as_deref() == Some(name.as_str()))
        {
            return Err(HostError::state(
                "Branch is reserved by a registered workspace",
            ));
        }
    }
    let roots = known_workspace_paths(store).await?;
    let payload = payload.clone();
    if write && matches!(payload["action"].as_str(), Some("pushTag" | "fetchTags")) {
        let path = workspace.path.clone();
        let branch = workspace.branch.clone();
        let request = payload.clone();
        let (root, before, args) = spawn_blocking_workspace("Remote tag preflight", move || {
            let root = open_validated_mobile_workspace_root(&path, roots)?;
            let mut repo = open_mobile_git_repository(root.canonical_path())?;
            let (before, args) = remote_tag_plan(&mut repo, &request)?;
            if before["branch"].as_str() != branch.as_deref() {
                return Err(unavailable());
            }
            Ok((root.canonical_path().to_owned(), before, args))
        })
        .await?;
        let action = require_string_key(&payload, "action")?;
        super::mobile_workspace_git_sync::run(
            &root,
            args,
            if action == "pushTag" {
                "Push tag"
            } else {
                "Fetch tags"
            },
        )
        .await?;
        let current = store
            .find_workspace(&workspace.id)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?;
        if current.path != workspace.path
            || current.instance_id != workspace.instance_id
            || current.project_id != workspace.project_id
            || current.branch != workspace.branch
            || current.archived_at.is_some()
            || current.status != WorkspaceStatus::Active
        {
            return Err(unavailable());
        }
        return spawn_blocking_workspace("Remote tag receipt", move || {
            let mut repo = open_mobile_git_repository(&root)?;
            let after = snapshot(&mut repo)?;
            if after != before { return Err(unavailable()); }
            Ok(json!({"snapshot": after, "action":action,"outcome":"completed",
                "workspaceId":workspace.id,"projectId":workspace.project_id,"instanceId":workspace.instance_id,
                "tags":tag_items(&repo)?,"remote":payload["remote"],
                "name":payload["name"],"objectOid":payload["objectOid"]}))
        }).await;
    }
    spawn_blocking_workspace("Reviewed Git integration", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let mut repo = open_mobile_git_repository(root.canonical_path())?;
        let observed = snapshot(&mut repo)?;
        if observed["branch"].as_str() != workspace.branch.as_deref() {
            return Err(HostError::state(
                "Registered branch changed; refresh workspace",
            ));
        }
        let mut result = if write {
            mutate(&mut repo, &root, &payload)?
        } else {
            let mut result = json!({"snapshot": observed});
            if payload["includeTags"] == true {
                result["tags"] = tag_items(&repo)?;
            }
            if let Some(relative) = payload.get("relativePath").and_then(Value::as_str) {
                result["preview"] = preview(&repo, &root, relative)?;
                if snapshot(&mut repo)? != result["snapshot"] {
                    return Err(unavailable());
                }
            }
            result
        };
        result["workspaceId"] = json!(workspace.id);
        result["projectId"] = json!(workspace.project_id);
        result["instanceId"] = json!(workspace.instance_id);
        Ok(result)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::Signature;

    fn commit(repo: &Repository, relative: &str, contents: &str) -> Oid {
        std::fs::write(repo.workdir().unwrap().join(relative), contents).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(relative)).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = Signature::now("Test", "test@example.invalid").unwrap();
        let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
        repo.commit(
            Some("HEAD"),
            &signature,
            &signature,
            contents,
            &tree,
            &parent.iter().collect::<Vec<_>>(),
        )
        .unwrap()
    }

    fn fixture() -> (tempfile::TempDir, Repository) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        let mut config = repo.config().unwrap();
        config.set_str("user.name", "Test").unwrap();
        config
            .set_str("user.email", "test@example.invalid")
            .unwrap();
        commit(&repo, "file.txt", "base\n");
        let base = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("topic", &base, false).unwrap();
        drop(base);
        (dir, repo)
    }

    fn checkout(repo: &Repository, branch: &str) {
        repo.set_head(&format!("refs/heads/{branch}")).unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
    }

    fn reviewed(repo: &mut Repository, action: &str, extra: Value) -> Value {
        let mut request =
            json!({"confirmed": true, "action": action, "expected": snapshot(repo).unwrap()});
        for (key, value) in extra.as_object().unwrap() {
            request[key] = value.clone();
        }
        request
    }

    fn target(id: Oid) -> Value {
        json!({"sourceName": "topic", "sourceRemote": false, "targetOid": id.to_string()})
    }

    #[test]
    fn mobile_integration_merge_conflict_preview_resolution_and_two_parent_commit() {
        let (dir, mut repo) = fixture();
        checkout(&repo, "topic");
        let topic = commit(&repo, "file.txt", "incoming\n");
        checkout(&repo, "main");
        let main = commit(&repo, "file.txt", "current\n");
        let root =
            alera_core::workspace_files::open_workspace_file_root(dir.path().to_str().unwrap())
                .unwrap();
        let request = reviewed(&mut repo, "merge", target(topic));
        let result = mutate(&mut repo, &root, &request).unwrap();
        assert_eq!(result["outcome"], "conflict");
        assert_eq!(result["snapshot"]["conflicts"], json!(["file.txt"]));
        let details = preview(&repo, &root, "file.txt").unwrap();
        assert_eq!(details["ours"], "current\n");
        assert_eq!(details["theirs"], "incoming\n");
        let resolution = reviewed(
            &mut repo,
            "resolve",
            json!({
                "relativePath":"file.txt", "choice":"theirs", "workingDigest":details["workingDigest"]
            }),
        );
        std::fs::write(dir.path().join("file.txt"), "manual edit\n").unwrap();
        assert!(mutate(&mut repo, &root, &resolution).is_err());
        let details = preview(&repo, &root, "file.txt").unwrap();
        let resolution = reviewed(
            &mut repo,
            "resolve",
            json!({
                "relativePath":"file.txt", "choice":"theirs", "workingDigest":details["workingDigest"]
            }),
        );
        let result = mutate(&mut repo, &root, &resolution).unwrap();
        assert_eq!(result["snapshot"]["canFinish"], true);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("file.txt")).unwrap(),
            "incoming\n"
        );
        let finish = reviewed(&mut repo, "finishMerge", json!({"message": "Merge topic"}));
        let result = mutate(&mut repo, &root, &finish).unwrap();
        assert_eq!(result["snapshot"]["clean"], true);
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.parent_ids().collect::<Vec<_>>(), vec![main, topic]);
    }

    #[test]
    fn mobile_integration_abort_and_conflict_replay_preserve_original_head() {
        let (dir, mut repo) = fixture();
        checkout(&repo, "topic");
        let topic = commit(&repo, "file.txt", "incoming\n");
        checkout(&repo, "main");
        let main = commit(&repo, "file.txt", "current\n");
        let root =
            alera_core::workspace_files::open_workspace_file_root(dir.path().to_str().unwrap())
                .unwrap();
        for action in ["rebase", "cherryPick"] {
            let request = reviewed(&mut repo, action, target(topic));
            let result = mutate(&mut repo, &root, &request).unwrap();
            assert_eq!(result["outcome"], "aborted");
            assert_eq!(result["snapshot"]["headOid"], main.to_string());
            assert_eq!(result["snapshot"]["clean"], true);
        }
        let request = reviewed(&mut repo, "merge", target(topic));
        assert_eq!(
            mutate(&mut repo, &root, &request).unwrap()["outcome"],
            "conflict"
        );
        let request = reviewed(&mut repo, "abortMerge", json!({}));
        let result = mutate(&mut repo, &root, &request).unwrap();
        assert_eq!(result["snapshot"]["headOid"], main.to_string());
        assert_eq!(result["snapshot"]["clean"], true);
    }

    #[test]
    fn mobile_integration_rejects_dirty_or_stale_review_and_executes_clean_operations() {
        let (dir, mut repo) = fixture();
        checkout(&repo, "topic");
        let topic = commit(&repo, "topic.txt", "topic\n");
        checkout(&repo, "main");
        commit(&repo, "main.txt", "main\n");
        let root =
            alera_core::workspace_files::open_workspace_file_root(dir.path().to_str().unwrap())
                .unwrap();
        let request = reviewed(&mut repo, "rebase", target(topic));
        std::fs::write(dir.path().join("file.txt"), "dirty\n").unwrap();
        assert!(mutate(&mut repo, &root, &request).is_err());
        std::fs::write(dir.path().join("file.txt"), "base\n").unwrap();
        assert_eq!(
            mutate(&mut repo, &root, &request).unwrap()["outcome"],
            "completed"
        );
        assert!(repo
            .graph_descendant_of(repo.head().unwrap().target().unwrap(), topic)
            .unwrap());
        checkout(&repo, "topic");
        let another = commit(&repo, "another.txt", "another\n");
        checkout(&repo, "main");
        let request = reviewed(&mut repo, "merge", target(topic));
        assert!(mutate(&mut repo, &root, &request).is_err());
        let request = reviewed(
            &mut repo,
            "cherryPick",
            json!({"targetOid": another.to_string()}),
        );
        assert_eq!(
            mutate(&mut repo, &root, &request).unwrap()["outcome"],
            "completed"
        );
        assert!(dir.path().join("another.txt").is_file());
    }

    #[test]
    fn mobile_integration_exact_commit_ref_actions_and_revert() {
        let (dir, mut repo) = fixture();
        let original = repo.head().unwrap().target().unwrap();
        let latest = commit(&repo, "file.txt", "updated\n");
        let root =
            alera_core::workspace_files::open_workspace_file_root(dir.path().to_str().unwrap())
                .unwrap();
        let branch = reviewed(
            &mut repo,
            "createBranchAtCommit",
            json!({"name":"from/commit", "targetOid":original.to_string()}),
        );
        let result = mutate(&mut repo, &root, &branch).unwrap();
        assert_eq!(result["refReceipt"]["targetOid"], original.to_string());
        assert_eq!(
            repo.find_branch("from/commit", BranchType::Local)
                .unwrap()
                .get()
                .target(),
            Some(original)
        );
        assert!(mutate(&mut repo, &root, &branch).is_err());

        let light = reviewed(
            &mut repo,
            "createTag",
            json!({"name":"release/one", "targetOid":original.to_string()}),
        );
        let result = mutate(&mut repo, &root, &light).unwrap();
        assert_eq!(result["refReceipt"]["objectOid"], original.to_string());
        let annotated = reviewed(
            &mut repo,
            "createTag",
            json!({"name":"v2", "targetOid":latest.to_string(), "message":"Release 2"}),
        );
        let result = mutate(&mut repo, &root, &annotated).unwrap();
        let tag_oid = result["refReceipt"]["objectOid"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_ne!(tag_oid, latest.to_string());
        let items = result["tags"]["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|item| item["name"] == "v2"
            && item["annotated"] == true
            && item["commitOid"] == latest.to_string()));
        let stale = reviewed(
            &mut repo,
            "deleteTag",
            json!({"name":"v2", "objectOid":latest.to_string()}),
        );
        assert!(mutate(&mut repo, &root, &stale).is_err());
        let exact = reviewed(
            &mut repo,
            "deleteTag",
            json!({"name":"v2", "objectOid":tag_oid}),
        );
        let result = mutate(&mut repo, &root, &exact).unwrap();
        assert_eq!(result["tags"]["items"].as_array().unwrap().len(), 1);
        assert_eq!(repo.head().unwrap().target(), Some(latest));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("file.txt")).unwrap(),
            "updated\n"
        );

        let revert = reviewed(&mut repo, "revert", json!({"targetOid":latest.to_string()}));
        let result = mutate(&mut repo, &root, &revert).unwrap();
        assert_eq!(result["outcome"], "completed");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("file.txt"))
                .unwrap()
                .replace("\r\n", "\n"),
            "base\n"
        );
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.parent_id(0).unwrap(), latest);
        assert_ne!(head.id(), original);
        assert_eq!(
            head.tree_id(),
            repo.find_commit(original).unwrap().tree_id()
        );
    }

    #[test]
    fn mobile_integration_reset_modes_preserve_expected_index_and_worktree() {
        for mode in ["soft", "mixed", "hard"] {
            let (dir, mut repo) = fixture();
            let earlier = repo.head().unwrap().target().unwrap();
            let latest = commit(&repo, "new.txt", "new\n");
            let root =
                alera_core::workspace_files::open_workspace_file_root(dir.path().to_str().unwrap())
                    .unwrap();
            let request = reviewed(
                &mut repo,
                "reset",
                json!({"targetOid":earlier.to_string(),"resetMode":mode,"confirmHardReset":mode=="hard"}),
            );
            if mode == "hard" {
                let mut missing = request.clone();
                missing["confirmHardReset"] = json!(false);
                assert!(mutate(&mut repo, &root, &missing).is_err());
                std::fs::write(dir.path().join("file.txt"), "unsaved\n").unwrap();
                let dirty = reviewed(
                    &mut repo,
                    "reset",
                    json!({"targetOid":earlier.to_string(),"resetMode":"hard","confirmHardReset":true}),
                );
                assert!(mutate(&mut repo, &root, &dirty).is_err());
                assert_eq!(repo.head().unwrap().target(), Some(latest));
                std::fs::write(dir.path().join("file.txt"), "base\n").unwrap();
            }
            let result = mutate(&mut repo, &root, &request).unwrap();
            assert_eq!(result["snapshot"]["headOid"], earlier.to_string());
            assert_eq!(result["snapshot"]["branch"], "main");
            let mut index = repo.index().unwrap();
            index.read(true).unwrap();
            assert_eq!(
                index.get_path(Path::new("new.txt"), 0).is_some(),
                mode == "soft"
            );
            assert_eq!(dir.path().join("new.txt").exists(), mode != "hard");
            assert_eq!(result["snapshot"]["clean"], mode == "hard");
        }
    }

    #[test]
    fn mobile_integration_drop_and_exact_commit_merge_are_reviewed() {
        let (dir, mut repo) = fixture();
        let root =
            alera_core::workspace_files::open_workspace_file_root(dir.path().to_str().unwrap())
                .unwrap();
        let base = repo.head().unwrap().target().unwrap();
        let dropped = commit(&repo, "drop.txt", "drop\n");
        commit(&repo, "keep.txt", "keep\n");
        let request = reviewed(
            &mut repo,
            "dropCommit",
            json!({"targetOid":base.to_string()}),
        );
        assert!(mutate(&mut repo, &root, &request).is_err());
        let request = reviewed(
            &mut repo,
            "dropCommit",
            json!({"targetOid":dropped.to_string()}),
        );
        let result = mutate(&mut repo, &root, &request).unwrap();
        assert_eq!(result["outcome"], "completed");
        assert!(!dir.path().join("drop.txt").exists());
        assert!(dir.path().join("keep.txt").exists());
        checkout(&repo, "topic");
        let topic = commit(&repo, "topic.txt", "topic\n");
        commit(&repo, "later.txt", "later\n");
        checkout(&repo, "main");
        let request = reviewed(
            &mut repo,
            "mergeCommit",
            json!({"targetOid":topic.to_string()}),
        );
        let result = mutate(&mut repo, &root, &request).unwrap();
        assert_eq!(result["outcome"], "completed");
        assert!(dir.path().join("topic.txt").exists());
        assert!(!dir.path().join("later.txt").exists());
    }

    #[test]
    fn mobile_integration_remote_tag_plan_pushes_only_exact_object_and_fetches_only_tags() {
        let (dir, mut repo) = fixture();
        let remote_dir = tempfile::tempdir().unwrap();
        let remote = Repository::init_bare(remote_dir.path()).unwrap();
        repo.remote("origin", remote_dir.path().to_str().unwrap())
            .unwrap();
        let target = repo.head().unwrap().peel_to_commit().unwrap();
        let signature = Signature::now("Test", "test@example.invalid").unwrap();
        let tag = repo
            .tag("release", target.as_object(), &signature, "release", false)
            .unwrap();
        repo.tag_lightweight("unrelated", target.as_object(), false)
            .unwrap();
        let commit_id = target.id();
        drop(target);
        let mut cfg = repo.config().unwrap();
        cfg.set_bool("push.followTags", true).unwrap();
        cfg.set_bool("remote.origin.mirror", true).unwrap();
        drop(cfg);
        let stale = reviewed(
            &mut repo,
            "pushTag",
            json!({"name":"release","objectOid":commit_id.to_string(),"remote":"origin"}),
        );
        assert!(remote_tag_plan(&mut repo, &stale).is_err());
        let invalid = reviewed(&mut repo, "fetchTags", json!({"remote":"--all"}));
        assert!(remote_tag_plan(&mut repo, &invalid).is_err());
        let request = reviewed(
            &mut repo,
            "pushTag",
            json!({"name":"release","objectOid":tag.to_string(),"remote":"origin"}),
        );
        let (before, args) = remote_tag_plan(&mut repo, &request).unwrap();
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            remote.find_reference("refs/tags/release").unwrap().target(),
            Some(tag)
        );
        assert!(remote.find_reference("refs/tags/unrelated").is_err());
        assert!(remote.find_reference("refs/heads/main").is_err());
        remote
            .reference("refs/tags/download", commit_id, false, "test")
            .unwrap();
        remote
            .reference("refs/heads/remote-only", commit_id, false, "test")
            .unwrap();
        let request = reviewed(&mut repo, "fetchTags", json!({"remote":"origin"}));
        let (_, args) = remote_tag_plan(&mut repo, &request).unwrap();
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            repo.find_reference("refs/tags/download").unwrap().target(),
            Some(commit_id)
        );
        assert!(repo
            .find_reference("refs/remotes/origin/remote-only")
            .is_err());
        assert_eq!(snapshot(&mut repo).unwrap(), before);
    }
}
