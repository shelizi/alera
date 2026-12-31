//! Review a merge or replay in an isolated in-memory index before touching
//! the checkout. Only a fully resolved, exact tree can be applied.
use super::*;
use git2::{
    BranchType, FileMode, IndexEntry, MergeOptions, RepositoryState, Status, StatusOptions,
    build::CheckoutBuilder,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
#[path = "mobile_workspace_git_scope_recovery.rs"]
pub(in super::super) mod recovery;
#[path = "mobile_workspace_git_scope_rewrite.rs"]
mod rewrite;

const MAX_PATHS: usize = 200;
const MAX_CONFLICTS: usize = 50;
const MAX_TEXT: usize = 16 * 1024;
const MAX_PREVIEW: usize = 512 * 1024;
const MAX_WORKING_BYTES: u64 = 128 * 1024 * 1024;

fn unavailable() -> HostError {
    HostError::state("Nested integration changed or is unavailable. Refresh and review again.")
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}
fn unsupported() -> HostError {
    HostError::state("Large, special or complex changes require desktop integration.")
}
fn regular(mode: u32) -> bool {
    matches!(mode, 0o100644 | 0o100755)
}

fn metadata(root: &WorkspaceNestedGitRoot) -> HostResult<()> {
    let git = root.canonical_path().join(".git");
    for name in [
        "HEAD",
        "index",
        "config",
        "packed-refs",
        "refs/heads",
        "logs/HEAD",
        "logs/refs/heads",
        "ORIG_HEAD",
        "MERGE_HEAD",
        "MERGE_MSG",
        "MERGE_MODE",
        "AUTO_MERGE",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "objects",
        "objects/info",
        "objects/pack",
    ] {
        branches::metadata_path(&git, name)?;
    }
    for (i, entry) in std::fs::read_dir(git.join("objects"))
        .map_err(|_| unavailable())?
        .enumerate()
    {
        if i >= 1024 {
            return Err(unsupported());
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
    metadata(root)?;
    let (branch, head) = history::observed_head(root, repo)?;
    let branch = branch.ok_or_else(unavailable)?;
    let raw = local_branch_catalog(repo)?;
    let mut items = Vec::new();
    let mut omitted = 0usize;
    for row in raw["items"].as_array().ok_or_else(unavailable)? {
        let name = row["name"].as_str().ok_or_else(unavailable)?;
        if name == branch {
            continue;
        }
        if branches::metadata_branch(&root.canonical_path().join(".git"), name).is_err() {
            omitted += 1;
            continue;
        }
        let r = repo
            .find_branch(name, BranchType::Local)
            .map_err(git_error)?;
        let id = history::oid(row["oid"].as_str().ok_or_else(unavailable)?)?;
        if r.get().target() != Some(id) || r.get().symbolic_target().map_err(git_error)?.is_some() {
            return Err(unavailable());
        }
        let c = repo.find_commit(id).map_err(git_error)?;
        items.push(json!({"name":name,"oid":id.to_string(),"parentCount":c.parent_count(),
            "summary":c.summary().ok().flatten().unwrap_or("").chars().take(300).collect::<String>()}));
    }
    let can_reset = repo.state() == RepositoryState::Clean && index_fingerprint(repo).is_ok();
    let clean = can_reset && branches::clean_checkout(repo).is_ok();
    let mut remote_items = Vec::new();
    let mut remote_complete = false;
    if let Ok(remote) = history::remote::catalog(root, repo, Some(&branch), head) {
        remote_complete = remote["truncated"] == false && remote["omitted"] == 0;
        if let Some(rows) = remote["items"].as_array() {
            for row in rows {
                let name = row["name"].as_str().ok_or_else(unavailable)?;
                let oid = history::remote::tracking_oid(root, repo, name)?;
                if row["oid"] != oid.to_string() {
                    return Err(unavailable());
                }
                let commit = repo.find_commit(oid).map_err(git_error)?;
                remote_items.push(json!({"name":name,"oid":oid.to_string(),"parentCount":commit.parent_count(),
                    "summary":commit.summary().ok().flatten().unwrap_or("").chars().take(300).collect::<String>()}));
            }
        }
    }
    Ok(
        json!({"branch":branch,"headOid":head.to_string(),"items":items,"clean":clean,
        "truncated":raw["truncated"],"omitted":omitted,"canReset":can_reset,
        "remoteItems":remote_items,"remoteComplete":remote_complete}),
    )
}
fn source_ref(payload: &Value) -> HostResult<Option<String>> {
    if payload.get("sourceRemote").is_some() {
        if payload["sourceRemote"] != true
            || !matches!(payload["action"].as_str(), Some("merge" | "rebase"))
        {
            return Err(unavailable());
        }
        let name = require_string_key(payload, "sourceBranch")?;
        branches::branch_name(&name)?;
        return Ok(Some(format!("refs/remotes/{name}")));
    }
    match &payload["sourceBranch"] {
        Value::Null => Ok(None),
        Value::String(name) => {
            branches::branch_name(name)?;
            Ok(Some(format!("refs/heads/{name}")))
        }
        _ => Err(unavailable()),
    }
}

fn validate_source(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    state: &Value,
    payload: &Value,
    head: Oid,
    target: Oid,
) -> HostResult<()> {
    let reference = source_ref(payload)?;
    if let Some(reference) = reference {
        let name = payload["sourceBranch"].as_str().ok_or_else(unavailable)?;
        let remote = payload["sourceRemote"] == true;
        let items = if remote {
            if state["remoteComplete"] != true
                || history::remote::tracking_oid(root, repo, name)? != target
            {
                return Err(unavailable());
            }
            "remoteItems"
        } else {
            branches::metadata_branch(&root.canonical_path().join(".git"), name)?;
            "items"
        };
        let actual = repo.find_reference(&reference).map_err(git_error)?;
        if actual.symbolic_target().map_err(git_error)?.is_some()
            || actual.target() != Some(target)
            || !state[items].as_array().is_some_and(|rows| {
                rows.iter()
                    .any(|row| row["name"] == name && row["oid"] == target.to_string())
            })
        {
            return Err(unavailable());
        }
    } else if target != head && !repo.graph_descendant_of(head, target).map_err(git_error)? {
        return Err(unavailable());
    }
    Ok(())
}

fn checked_path(
    root: &WorkspaceNestedGitRoot,
    path: &str,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<()> {
    if !portable_path(path) {
        return Err(unsupported());
    }
    boundary(path)?;
    root.validate_regular_path(path)
        .map_err(workspace_file_error)?;
    Ok(())
}
fn index_fingerprint(repo: &Repository) -> HostResult<String> {
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    let mut digest = Sha256::new();
    for entry in index.iter() {
        if !regular(entry.mode)
            || (entry.flags & 0xb000) != 0
            || (entry.flags_extended & 0x6000) != 0
        {
            return Err(unsupported());
        }
        digest.update((entry.path.len() as u64).to_le_bytes());
        digest.update(entry.path);
        digest.update(entry.id.as_bytes());
        digest.update(entry.mode.to_le_bytes());
        digest.update(entry.flags.to_le_bytes());
        digest.update(entry.flags_extended.to_le_bytes());
    }
    Ok(hex::encode(digest.finalize()))
}

pub(super) fn changed_paths(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    old: &git2::Tree<'_>,
    new: &git2::Tree<'_>,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Value> {
    let diff = repo
        .diff_tree_to_tree(Some(old), Some(new), None)
        .map_err(git_error)?;
    if diff.deltas().len() > MAX_PATHS {
        return Err(unsupported());
    }
    let mut rows = Vec::new();
    for delta in diff.deltas() {
        let mut path = None;
        for file in [delta.old_file(), delta.new_file()] {
            if !matches!(
                file.mode(),
                FileMode::Unreadable | FileMode::Blob | FileMode::BlobExecutable
            ) {
                return Err(unsupported());
            }
            let name = file
                .path()
                .and_then(Path::to_str)
                .ok_or_else(unsupported)?
                .replace('\\', "/");
            checked_path(root, &name, boundary)?;
            if path.as_ref().is_some_and(|p| p != &name) {
                return Err(unsupported());
            }
            path = Some(name);
        }
        let status = match delta.status() {
            git2::Delta::Added => "added",
            git2::Delta::Deleted => "deleted",
            git2::Delta::Modified => "modified",
            _ => return Err(unsupported()),
        };
        rows.push(json!({"path":path.ok_or_else(unsupported)?,"status":status,
            "oldOid":delta.old_file().id().to_string(),"newOid":delta.new_file().id().to_string()}));
    }
    rows.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Ok(json!(rows))
}

pub(super) fn working_fingerprint(
    root: &WorkspaceNestedGitRoot,
    paths: &BTreeSet<String>,
) -> HostResult<Value> {
    let mut bytes = 0u64;
    let mut rows = Vec::new();
    for path in paths {
        if root
            .validate_regular_path(path)
            .map_err(workspace_file_error)?
        {
            let size = std::fs::metadata(root.canonical_path().join(path))
                .map_err(|_| unavailable())?
                .len();
            bytes = bytes.saturating_add(size);
            if bytes > MAX_WORKING_BYTES {
                return Err(unsupported());
            }
            let file = root
                .review_regular_source(path)
                .map_err(workspace_file_error)?;
            rows.push(json!([
                path,
                file.sha256,
                file.identity_hash,
                format!("{:?}", file.modified)
            ]));
        } else {
            rows.push(json!([path, null]));
        }
    }
    Ok(json!(rows))
}

#[derive(Debug, PartialEq, Eq)]
struct Resolution {
    choice: String,
    content: Option<String>,
}

fn valid_manual(text: &str) -> bool {
    text.len() <= MAX_TEXT && !text.contains('\0')
}

fn resolutions(payload: &Value) -> HostResult<BTreeMap<String, Resolution>> {
    let raw = payload["resolutions"]
        .as_array()
        .filter(|a| a.len() <= MAX_CONFLICTS)
        .ok_or_else(unavailable)?;
    let mut choices = BTreeMap::new();
    let mut bytes = 0usize;
    for row in raw {
        let path = require_string_key(row, "path")?;
        let choice = require_string_key(row, "choice")?;
        let content = match choice.as_str() {
            "ours" | "theirs" if write::keys_exact(row, &["path", "choice"]) => None,
            "manual" if write::keys_exact(row, &["path", "choice", "content"]) => {
                let text = row["content"]
                    .as_str()
                    .filter(|text| valid_manual(text))
                    .ok_or_else(unsupported)?;
                bytes += text.len();
                if bytes > MAX_PREVIEW {
                    return Err(unsupported());
                }
                Some(text.to_owned())
            }
            _ => return Err(unavailable()),
        };
        if !portable_path(&path)
            || choices
                .insert(path, Resolution { choice, content })
                .is_some()
        {
            return Err(unavailable());
        }
    }
    Ok(choices)
}

struct Conflict {
    path: String,
    entries: [Option<IndexEntry>; 3],
    row: Value,
}
impl Conflict {
    fn manual_editable(&self) -> bool {
        self.row["resolvable"] == true
            && matches!((&self.entries[1], &self.entries[2]), (Some(ours), Some(theirs)) if ours.mode == theirs.mode)
    }

    fn resolve(
        &mut self,
        repo: &Repository,
        index: &mut Index,
        selected: &Resolution,
    ) -> HostResult<()> {
        if self.row["resolvable"] != true {
            return Err(unsupported());
        }
        let manual = selected.choice == "manual";
        if manual && !self.manual_editable() {
            return Err(unsupported());
        }
        let side = if selected.choice == "theirs" { 2 } else { 1 };
        let p = Path::new(&self.path);
        index.conflict_remove(p).map_err(git_error)?;
        if let Some(mut entry) = self.entries[side].take() {
            if manual {
                let text = selected
                    .content
                    .as_deref()
                    .filter(|text| valid_manual(text))
                    .ok_or_else(unsupported)?;
                entry.id = repo.blob(text.as_bytes()).map_err(git_error)?;
                entry.file_size = text.len() as u32;
            }
            entry.flags &= !0x3000;
            entry.flags_extended = 0;
            index.add(&entry).map_err(git_error)?;
        }
        Ok(())
    }
}
fn conflict_text(
    repo: &Repository,
    entry: Option<&IndexEntry>,
    budget: &mut usize,
) -> HostResult<Option<String>> {
    let Some(entry) = entry else {
        return Ok(None);
    };
    let blob = repo.find_blob(entry.id).map_err(git_error)?;
    if blob.content().len() > MAX_TEXT
        || blob.content().len() > *budget
        || blob.content().contains(&0)
    {
        return Err(unsupported());
    }
    let text = std::str::from_utf8(blob.content()).map_err(|_| unsupported())?;
    *budget -= text.len();
    Ok(Some(text.to_owned()))
}
fn conflicts(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    index: &Index,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Vec<Conflict>> {
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    let mut budget = MAX_PREVIEW;
    for item in index.conflicts().map_err(git_error)? {
        if rows.len() >= MAX_CONFLICTS {
            return Err(unsupported());
        }
        let item = item.map_err(git_error)?;
        let entries = [item.ancestor, item.our, item.their];
        let first = entries.iter().flatten().next().ok_or_else(unsupported)?;
        let path = std::str::from_utf8(&first.path)
            .map_err(|_| unsupported())?
            .to_owned();
        if !seen.insert(path.clone()) {
            return Err(unsupported());
        }
        checked_path(root, &path, boundary)?;
        // Do not flatten rename, directory/file or special-mode conflicts.
        for entry in entries.iter().flatten() {
            let name = std::str::from_utf8(&entry.path).map_err(|_| unsupported())?;
            checked_path(root, name, boundary)?;
            if name != path || !regular(entry.mode) {
                return Err(unsupported());
            }
        }
        let mut values = Vec::new();
        let mut resolvable = true;
        for entry in &entries {
            match conflict_text(repo, entry.as_ref(), &mut budget) {
                Ok(value) => values.push(value),
                Err(_) => {
                    resolvable = false;
                    break;
                }
            }
        }
        let row = if resolvable {
            json!({"path":path,"resolvable":true,"base":values[0],"ours":values[1],"theirs":values[2]})
        } else {
            json!({"path":path,"resolvable":false,"base":null,"ours":null,"theirs":null})
        };
        let mut conflict = Conflict { path, entries, row };
        conflict.row["manualEditable"] = json!(conflict.manual_editable());
        rows.push(conflict);
    }
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(rows)
}

#[derive(PartialEq, Eq)]
struct Plan {
    result: String,
    tree: Option<Oid>,
    conflicts: Value,
    changes: Value,
    fingerprint: Value,
    rewrite: Option<Value>,
}
impl Plan {
    fn can_apply(&self) -> bool {
        self.tree.is_some()
            && matches!(
                self.result.as_str(),
                "fastForward"
                    | "mergeCommit"
                    | "cherryPick"
                    | "revert"
                    | "resetSoft"
                    | "resetMixed"
                    | "resetHard"
                    | "rebase"
                    | "dropCommit"
            )
    }
    fn json(&self) -> Value {
        let mut value = json!({"result":self.result,"treeOid":self.tree.map(|id|id.to_string()),"conflicts":self.conflicts,
            "changes":self.changes,"canApply":self.can_apply()});
        if let Some(rewrite) = &self.rewrite {
            value["rewrite"] = rewrite.clone();
        }
        value
    }
}

fn prepare(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    state: &Value,
    payload: &Value,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Plan> {
    let action = require_string_key(payload, "action")?;
    if rewrite::is_rewrite(&action) {
        return rewrite::prepare(root, repo, state, payload, boundary);
    }
    if state["clean"] != true
        || state["truncated"] != false
        || state["omitted"] != 0
        || repo.state() != RepositoryState::Clean
    {
        return Err(unavailable());
    }
    branches::clean_checkout(repo)?;
    let head = history::oid(state["headOid"].as_str().ok_or_else(unavailable)?)?;
    let current = repo.find_commit(head).map_err(git_error)?;
    let target = history::oid(&require_string_key(payload, "targetOid")?)?;
    let target_commit = repo.find_commit(target).map_err(git_error)?;
    validate_source(root, repo, state, payload, head, target)?;
    let mainline = if action == "merge" || target_commit.parent_count() < 2 {
        if !payload["mainline"].is_null() {
            return Err(unavailable());
        }
        0
    } else {
        payload["mainline"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= target_commit.parent_count() as u64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(unavailable)?
    };
    let choices = resolutions(payload)?;
    let mut paths = BTreeSet::new();
    let mut conflict_rows = Vec::new();
    let mut result = action.clone();
    let old = current.tree().map_err(git_error)?;
    let mut tree = None;
    if action == "merge"
        && (head == target || repo.graph_descendant_of(head, target).map_err(git_error)?)
    {
        result = "upToDate".into();
        if !choices.is_empty() {
            return Err(unavailable());
        }
    } else if action == "merge" && repo.graph_descendant_of(target, head).map_err(git_error)? {
        if !choices.is_empty() {
            return Err(unavailable());
        }
        result = "fastForward".into();
        tree = Some(target_commit.tree_id());
    } else {
        let mut options = MergeOptions::new();
        // Preserve unambiguous path identities; complex conflicts are not
        // converted into a guessed rename resolution.
        options.find_renames(false);
        let mut index = match action.as_str() {
            "merge" => {
                result = "mergeCommit".into();
                repo.merge_commits(&current, &target_commit, Some(&options))
            }
            "cherryPick" => {
                repo.cherrypick_commit(&target_commit, &current, mainline, Some(&options))
            }
            "revert" => repo.revert_commit(&target_commit, &current, mainline, Some(&options)),
            _ => return Err(unavailable()),
        }
        .map_err(git_error)?;
        let found = conflicts(root, repo, &index, boundary)?;
        for choice in choices.keys() {
            if !found.iter().any(|c| &c.path == choice) {
                return Err(unavailable());
            }
        }
        for mut conflict in found {
            paths.insert(conflict.path.clone());
            let selected = choices.get(&conflict.path);
            if let Some(choice) = selected {
                conflict.resolve(repo, &mut index, choice)?;
            }
            conflict.row["choice"] = json!(selected.map(|value| &value.choice));
            if let Some(content) = selected.and_then(|value| value.content.as_ref()) {
                conflict.row["content"] = json!(content);
            }
            conflict_rows.push(conflict.row);
        }
        if index.has_conflicts() {
            result = "conflict".into();
        } else {
            for entry in index.iter() {
                if !regular(entry.mode) {
                    return Err(unsupported());
                }
            }
            // The only writes during review are immutable, unreferenced Git
            // objects created by libgit2; no refs, on-disk index or checkout.
            tree = Some(index.write_tree_to(repo).map_err(git_error)?);
            if action != "merge" && tree == Some(old.id()) {
                tree = None;
                result = "noChanges".into();
            }
        }
    }
    let mut changes = json!([]);
    if let Some(tree_id) = tree {
        let new = repo.find_tree(tree_id).map_err(git_error)?;
        changes = changed_paths(root, repo, &old, &new, boundary)?;
        for row in changes.as_array().ok_or_else(unavailable)? {
            let path = row["path"].as_str().ok_or_else(unavailable)?;
            paths.insert(path.to_owned());
            // An ignored file at an added path must not be overwritten even
            // when Git considers the tracked worktree clean.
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
        let mut checkout = CheckoutBuilder::new();
        checkout.safe().dry_run().overwrite_ignored(false);
        repo.checkout_tree(new.as_object(), Some(&mut checkout))
            .map_err(git_error)?;
    }
    if paths.len() > MAX_PATHS {
        return Err(unsupported());
    }
    let signature = if matches!(result.as_str(), "mergeCommit" | "cherryPick" | "revert") {
        let sig = repo.signature().map_err(|_| {
            HostError::state("Configure Git user.name and user.email before integration.")
        })?;
        json!([
            sig.name().map_err(git_error)?,
            sig.email().map_err(git_error)?
        ])
    } else {
        Value::Null
    };
    Ok(Plan {
        result,
        tree,
        conflicts: json!(conflict_rows),
        changes,
        fingerprint: json!([
            stash::config_hash(repo)?,
            index_fingerprint(repo)?,
            working_fingerprint(root, &paths)?,
            signature
        ]),
        rewrite: None,
    })
}

pub(super) fn worktree_matches_index(repo: &Repository) -> HostResult<()> {
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let statuses = repo.statuses(Some(&mut options)).map_err(git_error)?;
    if statuses.iter().any(|entry| {
        !alera_core::git::status_entry_is_ignored_junction(repo, &entry)
            && entry.status().intersects(
                Status::WT_NEW
                    | Status::WT_MODIFIED
                    | Status::WT_DELETED
                    | Status::WT_RENAMED
                    | Status::WT_TYPECHANGE
                    | Status::CONFLICTED,
            )
    }) {
        return Err(unavailable());
    }
    Ok(())
}

fn apply(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    state: &Value,
    payload: &Value,
    plan: &Plan,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Oid> {
    if !plan.can_apply() {
        return Err(unavailable());
    }
    if plan.rewrite.is_some() {
        return rewrite::apply(root, repo, state, payload, plan, boundary);
    }
    let branch = state["branch"].as_str().ok_or_else(unavailable)?;
    let head = history::oid(state["headOid"].as_str().ok_or_else(unavailable)?)?;
    let target = history::oid(&require_string_key(payload, "targetOid")?)?;
    let reference = format!("refs/heads/{branch}");
    let mut refs = vec![reference.clone()];
    if let Some(source) = source_ref(payload)? {
        refs.push(source);
    }
    refs.sort();
    refs.dedup();
    let mut tx = repo.transaction().map_err(git_error)?;
    for name in &refs {
        tx.lock_ref(name).map_err(git_error)?;
    }
    if history::observed_head(root, repo)? != (Some(branch.to_owned()), head)
        || prepare(root, repo, state, payload, boundary)? != *plan
    {
        return Err(unavailable());
    }
    let old = repo.find_commit(head).map_err(git_error)?;
    let source = repo.find_commit(target).map_err(git_error)?;
    let tree = repo
        .find_tree(plan.tree.ok_or_else(unavailable)?)
        .map_err(git_error)?;
    let new_head = if plan.result == "fastForward" {
        if source.tree_id() != tree.id() {
            return Err(unavailable());
        }
        target
    } else {
        let sig = repo.signature().map_err(git_error)?;
        let subject = source
            .summary()
            .ok()
            .flatten()
            .unwrap_or("")
            .chars()
            .take(300)
            .collect::<String>();
        match plan.result.as_str() {
            "mergeCommit" => repo.commit(
                None,
                &sig,
                &sig,
                &format!("Merge {target}"),
                &tree,
                &[&old, &source],
            ),
            "cherryPick" => {
                let message = source.message().map_err(git_error)?;
                if message.len() > 128 * 1024 {
                    return Err(unsupported());
                }
                repo.commit(None, &source.author(), &sig, message, &tree, &[&old])
            }
            "revert" => repo.commit(
                None,
                &sig,
                &sig,
                &format!("Revert \"{subject}\"\n\nThis reverts commit {target}."),
                &tree,
                &[&old],
            ),
            _ => return Err(unavailable()),
        }
        .map_err(git_error)?
    };
    let commit = repo.find_commit(new_head).map_err(git_error)?;
    branches::checkout_preflight(root, repo, &commit, boundary)?;
    if prepare(root, repo, state, payload, boundary)? != *plan {
        return Err(unavailable());
    }
    let mut checkout = CheckoutBuilder::new();
    checkout.safe().overwrite_ignored(false);
    // If an I/O error interrupts checkout, do not hard reset or guess that
    // it rolled back. Leave the observed state for explicit refresh.
    repo.checkout_tree(commit.as_object(), Some(&mut checkout))
        .map_err(git_error)?;
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    if index.has_conflicts() || index.write_tree_to(repo).map_err(git_error)? != tree.id() {
        return Err(unavailable());
    }
    worktree_matches_index(repo)?;
    if history::observed_head(root, repo)? != (Some(branch.to_owned()), head) {
        return Err(unavailable());
    }
    tx.set_target(
        &reference,
        new_head,
        None,
        &format!("alera: reviewed {}", plan.result),
    )
    .map_err(git_error)?;
    tx.commit().map_err(git_error)?;
    if history::observed_head(root, repo)? != (Some(branch.to_owned()), new_head)
        || repo.state() != RepositoryState::Clean
    {
        return Err(unavailable());
    }
    branches::clean_checkout(repo)?;
    Ok(new_head)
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
        "scopeToken",
    ];
    if operation != WorkspaceGitScopeIntegrateTargets {
        keys.extend([
            "integrationToken",
            "action",
            "sourceBranch",
            "targetOid",
            "mainline",
            "resolutions",
        ]);
        if payload.get("sourceRemote").is_some() {
            keys.push("sourceRemote");
        }
        if operation == WorkspaceGitScopeIntegrateApply {
            keys.extend(["expectedToken", "confirmed"]);
        }
    }
    if !matches!(
        operation,
        WorkspaceGitScopeIntegrateTargets
            | WorkspaceGitScopeIntegrateReview
            | WorkspaceGitScopeIntegrateApply
    ) || !write::keys_exact(payload, &keys)
        || (operation == WorkspaceGitScopeIntegrateApply && payload["confirmed"] != true)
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
    spawn_blocking_workspace("Reviewed nested integration", move || {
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
        if branch.is_none()
            || payload["expectedBranch"] != json!(branch)
            || payload["expectedHeadOid"] != head.to_string()
        {
            return Err(unavailable());
        }
        let scope_token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "history",
            &json!([branch, head.to_string()]),
        )?;
        if payload["scopeToken"] != scope_token {
            return Err(unavailable());
        }
        let state = catalog(&root, &repo)?;
        let token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "integrationTargets",
            &json!([scope_token, state]),
        )?;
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
            if history::observed_head(&root, &fresh)? != (branch.clone(), expected) {
                return Err(unavailable());
            }
            Ok(fresh)
        };
        let fresh = revalidate(head)?;
        if catalog(&root, &fresh)? != state {
            return Err(unavailable());
        }
        let mut receipt = payload.clone();
        if operation == WorkspaceGitScopeIntegrateTargets {
            for (key, value) in state.as_object().ok_or_else(unavailable)? {
                receipt[key] = value.clone();
            }
            receipt["integrationToken"] = json!(token);
            return Ok(receipt);
        }
        if payload["integrationToken"] != token {
            return Err(unavailable());
        }
        let applying = operation == WorkspaceGitScopeIntegrateApply;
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
        let plan = prepare(&root, &fresh, &state, &payload, &boundary)?;
        let review_token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "integrationReview",
            &json!([receipt, plan.json(), plan.fingerprint]),
        )?;
        let verified = revalidate(head)?;
        if catalog(&root, &verified)? != state
            || prepare(&root, &verified, &state, &payload, &boundary)? != plan
        {
            return Err(unavailable());
        }
        let mut result_head = head;
        if applying {
            write::check_token(&payload, &review_token)?;
            result_head = apply(&root, &verified, &state, &payload, &plan, &boundary)?;
            revalidate(result_head)?;
        }
        receipt["reviewToken"] = json!(review_token);
        receipt["applied"] = json!(applying);
        receipt["plan"] = plan.json();
        receipt["resultHeadOid"] = json!(result_head.to_string());
        Ok(receipt)
    })
    .await
}
