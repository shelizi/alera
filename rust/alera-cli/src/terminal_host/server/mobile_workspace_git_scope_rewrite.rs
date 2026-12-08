//! Local, reviewed history rewrites for an independent nested repository.
//! Replays are calculated using immutable Git objects. Review does not move
//! refs or change the on-disk index or checkout.
use super::*;

const MAX_REPLAY: usize = 50;

pub(super) fn is_rewrite(action: &str) -> bool {
    matches!(
        action,
        "resetSoft" | "resetMixed" | "resetHard" | "rebase" | "dropCommit"
    )
}

fn original_head(root: &WorkspaceNestedGitRoot) -> HostResult<Option<String>> {
    let git = root.canonical_path().join(".git");
    branches::metadata_path(&git, "ORIG_HEAD")?;
    let path = git.join("ORIG_HEAD");
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(meta) if meta.is_file() && meta.len() <= 128 => {
            let raw = std::fs::read_to_string(path).map_err(|_| unavailable())?;
            history::oid(raw.trim())?;
            Ok(Some(raw))
        }
        _ => Err(unavailable()),
    }
}

fn collect_paths(rows: &Value, paths: &mut BTreeSet<String>) -> HostResult<()> {
    for row in rows.as_array().ok_or_else(unavailable)? {
        paths.insert(row["path"].as_str().ok_or_else(unavailable)?.to_owned());
        if paths.len() > MAX_PATHS {
            return Err(unsupported());
        }
    }
    Ok(())
}

fn dirty_paths(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    boundary: &impl Fn(&str) -> HostResult<()>,
    paths: &mut BTreeSet<String>,
) -> HostResult<()> {
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let statuses = repo.statuses(Some(&mut opts)).map_err(git_error)?;
    if statuses.len() > MAX_PATHS {
        return Err(unsupported());
    }
    for row in statuses.iter() {
        if row.status().intersects(
            Status::CONFLICTED
                | Status::INDEX_TYPECHANGE
                | Status::WT_TYPECHANGE
                | Status::INDEX_RENAMED
                | Status::WT_RENAMED,
        ) {
            return Err(unsupported());
        }
        let path = row.path().map_err(git_error)?.replace('\\', "/");
        checked_path(root, &path, boundary)?;
        paths.insert(path);
        if paths.len() > MAX_PATHS {
            return Err(unsupported());
        }
    }
    Ok(())
}

fn linear_range(repo: &Repository, head: Oid, stop: Oid) -> HostResult<Vec<Oid>> {
    let mut ids = Vec::new();
    let mut at = head;
    while at != stop {
        if ids.len() >= MAX_REPLAY {
            return Err(unsupported());
        }
        let commit = repo.find_commit(at).map_err(git_error)?;
        if commit.parent_count() != 1 {
            return Err(HostError::state(
                "Mobile history rewrite requires a bounded linear history.",
            ));
        }
        ids.push(at);
        at = commit.parent_id(0).map_err(git_error)?;
    }
    ids.reverse();
    Ok(ids)
}

struct Replay {
    head: Oid,
    rows: Vec<Value>,
    blocked: Option<Value>,
}

fn replay(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    onto: Oid,
    ids: &[Oid],
    boundary: &impl Fn(&str) -> HostResult<()>,
    paths: &mut BTreeSet<String>,
) -> HostResult<Replay> {
    let mut head = onto;
    let mut rows = Vec::new();
    if ids.is_empty() {
        return Ok(Replay {
            head,
            rows,
            blocked: None,
        });
    }
    let identity = repo.signature().map_err(|_| {
        HostError::state("Configure Git user.name and user.email before rewriting history.")
    })?;
    for id in ids {
        let source = repo.find_commit(*id).map_err(git_error)?;
        let current = repo.find_commit(head).map_err(git_error)?;
        let mut options = MergeOptions::new();
        options.find_renames(false);
        let mut index = repo
            .cherrypick_commit(&source, &current, 0, Some(&options))
            .map_err(git_error)?;
        if index.has_conflicts() {
            let found = conflicts(root, repo, &index, boundary)?;
            let conflict_paths = found
                .into_iter()
                .map(|conflict| conflict.path)
                .collect::<Vec<_>>();
            for path in &conflict_paths {
                paths.insert(path.clone());
            }
            return Ok(Replay {
                head,
                rows,
                blocked: Some(
                    json!({"commitOid":id.to_string(),"paths":conflict_paths,"reason":"conflict"}),
                ),
            });
        }
        for entry in index.iter() {
            if !regular(entry.mode)
                || (entry.flags & 0xb000) != 0
                || (entry.flags_extended & 0x6000) != 0
            {
                return Err(unsupported());
            }
        }
        let tree = repo
            .find_tree(index.write_tree_to(repo).map_err(git_error)?)
            .map_err(git_error)?;
        let before = current.tree().map_err(git_error)?;
        collect_paths(&changed_paths(root, repo, &before, &tree, boundary)?, paths)?;
        // Do not silently drop an empty or already-applied commit. The user
        // can inspect and handle this on desktop instead.
        if tree.id() == before.id() {
            return Ok(Replay {
                head,
                rows,
                blocked: Some(
                    json!({"commitOid":id.to_string(),"paths":[],"reason":"emptyCommit"}),
                ),
            });
        }
        let message = source.message().map_err(git_error)?;
        if message.len() > 128 * 1024 {
            return Err(unsupported());
        }
        // Deterministic replay objects: preserve original author and commit
        // time, use the current configured committer identity. Their OIDs are
        // identical in review and apply. Original signatures are not retained.
        let committer = git2::Signature::new(
            identity.name().map_err(git_error)?,
            identity.email().map_err(git_error)?,
            &source.committer().when(),
        )
        .map_err(git_error)?;
        let new = repo
            .commit(
                None,
                &source.author(),
                &committer,
                message,
                &tree,
                &[&current],
            )
            .map_err(git_error)?;
        rows.push(json!({"oldOid":id.to_string(),"newOid":new.to_string(),
            "summary":source.summary().ok().flatten().unwrap_or("").chars().take(300).collect::<String>()}));
        head = new;
    }
    Ok(Replay {
        head,
        rows,
        blocked: None,
    })
}

pub(super) fn prepare(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    state: &Value,
    payload: &Value,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Plan> {
    metadata(root)?;
    if state["canReset"] != true
        || state["truncated"] != false
        || state["omitted"] != 0
        || repo.state() != RepositoryState::Clean
        || !payload["mainline"].is_null()
        || !resolutions(payload)?.is_empty()
    {
        return Err(unavailable());
    }
    let action = require_string_key(payload, "action")?;
    if !is_rewrite(&action) {
        return Err(unavailable());
    }
    let soft = action == "resetSoft";
    let mixed = action == "resetMixed";
    let reset = soft || mixed || action == "resetHard";
    if !soft && !mixed {
        if state["clean"] != true {
            return Err(unavailable());
        }
        branches::clean_checkout(repo)?;
    }
    let branch = state["branch"].as_str().ok_or_else(unavailable)?;
    let head = history::oid(state["headOid"].as_str().ok_or_else(unavailable)?)?;
    if history::observed_head(root, repo)? != (Some(branch.to_owned()), head) {
        return Err(unavailable());
    }
    let target = history::oid(&require_string_key(payload, "targetOid")?)?;
    let source = repo.find_commit(target).map_err(git_error)?;
    if let Some(name) = payload["sourceBranch"].as_str() {
        if action == "dropCommit" {
            return Err(unavailable());
        }
        branches::metadata_branch(&root.canonical_path().join(".git"), name)?;
        if !state["items"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|row| row["name"] == name && row["oid"] == target.to_string())
        }) || repo
            .find_branch(name, BranchType::Local)
            .map_err(git_error)?
            .get()
            .target()
            != Some(target)
        {
            return Err(unavailable());
        }
    } else if !payload["sourceBranch"].is_null()
        || (target != head && !repo.graph_descendant_of(head, target).map_err(git_error)?)
    {
        return Err(unavailable());
    }
    let current = repo.find_commit(head).map_err(git_error)?;
    let old_tree = current.tree().map_err(git_error)?;
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    let old_index = index_fingerprint(repo)?;
    let old_index_tree = repo
        .find_tree(index.write_tree_to(repo).map_err(git_error)?)
        .map_err(git_error)?;
    let mut paths = BTreeSet::new();
    dirty_paths(root, repo, boundary, &mut paths)?;
    let mut result = action.clone();
    let mut result_head = target;
    let mut base = target;
    let mut replayed = Vec::new();
    let mut blocked = None;
    let dropped = if action == "dropCommit" {
        Some(target.to_string())
    } else {
        None
    };
    if !reset {
        let (onto, ids) = if action == "dropCommit" {
            if source.parent_count() != 1 {
                return Err(HostError::state(
                    "Only a non-root, non-merge commit in linear history can be dropped.",
                ));
            }
            (
                source.parent_id(0).map_err(git_error)?,
                linear_range(repo, head, target)?,
            )
        } else {
            let common = repo.merge_base(head, target).map_err(git_error)?;
            (target, linear_range(repo, head, common)?)
        };
        base = onto;
        if action == "rebase"
            && (head == target || repo.graph_descendant_of(head, target).map_err(git_error)?)
        {
            result = "upToDate".into();
            result_head = head;
        } else {
            let r = replay(root, repo, onto, &ids, boundary, &mut paths)?;
            result_head = r.head;
            replayed = r.rows;
            blocked = r.blocked;
            if blocked.is_some() {
                result = "rewriteBlocked".into();
            }
        }
    }
    let result_commit = repo.find_commit(result_head).map_err(git_error)?;
    let new_tree = result_commit.tree().map_err(git_error)?;
    if reset && result_head == head && (!mixed || old_index_tree.id() == new_tree.id()) {
        result = "noChanges".into();
    }
    if paths.len() > MAX_PATHS {
        return Err(unsupported());
    }
    let applying = !matches!(result.as_str(), "upToDate" | "noChanges" | "rewriteBlocked");
    let mut changes = json!([]);
    let mut index_changes = json!([]);
    if applying {
        changes = changed_paths(root, repo, &old_tree, &new_tree, boundary)?;
        collect_paths(&changes, &mut paths)?;
        if !soft {
            index_changes = changed_paths(root, repo, &old_index_tree, &new_tree, boundary)?;
            collect_paths(&index_changes, &mut paths)?;
        }
        if !soft && !mixed {
            for row in changes.as_array().ok_or_else(unavailable)? {
                let path = row["path"].as_str().ok_or_else(unavailable)?;
                if row["status"] == "added"
                    && root
                        .validate_regular_path(path)
                        .map_err(workspace_file_error)?
                {
                    return Err(HostError::state(
                        "An existing untracked or ignored path would be overwritten.",
                    ));
                }
            }
            branches::checkout_preflight(root, repo, &result_commit, boundary)?;
        }
    }
    let working = working_fingerprint(root, &paths)?;
    let orig = original_head(root)?;
    let meta = json!({
        "previousHeadOid":head.to_string(),
        "newHeadOid":if applying {Some(result_head.to_string())}else{None},
        "baseOid":base.to_string(),"droppedOid":dropped,
        "replayed":replayed,"blocked":blocked,
        "preservesIndex":soft,"preservesWorkingFiles":soft||mixed,
        "indexChanges":index_changes,"reviewedPaths":paths,
    });
    Ok(Plan {
        result,
        tree: if applying { Some(new_tree.id()) } else { None },
        conflicts: json!([]),
        changes,
        fingerprint: json!([stash::config_hash(repo)?, old_index, working, orig]),
        rewrite: Some(meta),
    })
}

pub(super) fn apply(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    state: &Value,
    payload: &Value,
    plan: &Plan,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Oid> {
    let meta = plan.rewrite.as_ref().ok_or_else(unavailable)?;
    let branch = state["branch"].as_str().ok_or_else(unavailable)?;
    let head = history::oid(state["headOid"].as_str().ok_or_else(unavailable)?)?;
    let new = history::oid(meta["newHeadOid"].as_str().ok_or_else(unavailable)?)?;
    let target = repo.find_commit(new).map_err(git_error)?;
    if target.tree_id() != plan.tree.ok_or_else(unavailable)? {
        return Err(unavailable());
    }
    let reference = format!("refs/heads/{branch}");
    let mut refs = vec![reference.clone(), "ORIG_HEAD".into()];
    if let Some(source) = payload["sourceBranch"].as_str() {
        refs.push(format!("refs/heads/{source}"));
    }
    refs.sort();
    refs.dedup();
    let mut tx = repo.transaction().map_err(git_error)?;
    for name in &refs {
        tx.lock_ref(name).map_err(git_error)?;
    }
    if prepare(root, repo, state, payload, boundary)? != *plan {
        return Err(unavailable());
    }
    let paths = meta["reviewedPaths"]
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .map(|path| path.as_str().map(str::to_owned).ok_or_else(unavailable))
        .collect::<HostResult<BTreeSet<_>>>()?;
    let soft = plan.result == "resetSoft";
    let mixed = plan.result == "resetMixed";
    if mixed {
        let mut index = repo.index().map_err(git_error)?;
        index.read(true).map_err(git_error)?;
        index
            .read_tree(&target.tree().map_err(git_error)?)
            .map_err(git_error)?;
        index.write().map_err(git_error)?;
    } else if !soft {
        let mut checkout = CheckoutBuilder::new();
        checkout.safe().overwrite_ignored(false);
        repo.checkout_tree(target.as_object(), Some(&mut checkout))
            .map_err(git_error)?;
    }
    if soft {
        if index_fingerprint(repo)? != plan.fingerprint[1].as_str().ok_or_else(unavailable)? {
            return Err(unavailable());
        }
    } else {
        let mut index = repo.index().map_err(git_error)?;
        index.read(true).map_err(git_error)?;
        if index.has_conflicts()
            || index.write_tree_to(repo).map_err(git_error)? != target.tree_id()
        {
            return Err(unavailable());
        }
    }
    if soft || mixed {
        if working_fingerprint(root, &paths)? != plan.fingerprint[2] {
            return Err(unavailable());
        }
    } else {
        worktree_matches_index(repo)?;
    }
    if history::observed_head(root, repo)? != (Some(branch.to_owned()), head) {
        return Err(unavailable());
    }
    tx.set_target(
        "ORIG_HEAD",
        head,
        None,
        "alera: previous HEAD before reviewed rewrite",
    )
    .map_err(git_error)?;
    tx.set_target(
        &reference,
        new,
        None,
        &format!("alera: reviewed {}", plan.result),
    )
    .map_err(git_error)?;
    tx.commit().map_err(git_error)?;
    if history::observed_head(root, repo)? != (Some(branch.to_owned()), new)
        || repo.state() != RepositoryState::Clean
        || repo
            .find_reference("ORIG_HEAD")
            .map_err(git_error)?
            .target()
            != Some(head)
    {
        return Err(unavailable());
    }
    if !soft && !mixed {
        branches::clean_checkout(repo)?;
    }
    Ok(new)
}
