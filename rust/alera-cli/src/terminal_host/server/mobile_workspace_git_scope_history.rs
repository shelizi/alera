//! Read-only history and immutable tree comparisons inside a validated nested root.
use super::*;
use git2::{BranchType, FileMode, Sort};
#[path = "mobile_workspace_git_scope_file_history.rs"]
mod file_history;
#[path = "mobile_workspace_git_scope_remote.rs"]
pub(super) mod remote;

const PAGE: usize = 40;
const HISTORY_LIMIT: usize = 2000;
const FILE_LIMIT: usize = 200;
const SCAN_LIMIT: usize = 4096;

fn unavailable() -> HostError {
    HostError::state("Nested history changed or is unavailable; refresh Source Control.")
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}
pub(super) fn oid(raw: &str) -> HostResult<Oid> {
    if raw.len() != 40
        || !raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(HostError::format("Expected a full commit OID."));
    }
    Oid::from_str(raw).map_err(git_error)
}
pub(super) fn observed_head(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
) -> HostResult<(Option<String>, Oid)> {
    branches::independent(root, repo)?;
    let head = repo.head().map_err(git_error)?;
    let name = if head.is_branch() {
        let name = head.shorthand().map_err(git_error)?.to_owned();
        branches::metadata_branch(&root.canonical_path().join(".git"), &name)?;
        Some(name)
    } else if repo.head_detached().map_err(git_error)? {
        None
    } else {
        return Err(unavailable());
    };
    Ok((name, head.peel_to_commit().map_err(git_error)?.id()))
}

fn history_page(repo: &Repository, head: Oid, offset: usize) -> HostResult<Value> {
    if offset >= HISTORY_LIMIT || offset % PAGE != 0 {
        return Err(HostError::format("Invalid nested history page."));
    }
    let mut walk = repo.revwalk().map_err(git_error)?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)
        .map_err(git_error)?;
    walk.push(head).map_err(git_error)?;
    // Validate skipped objects too rather than silently dropping failed reads.
    for _ in 0..offset {
        walk.next().ok_or_else(unavailable)?.map_err(git_error)?;
    }
    let mut items = Vec::new();
    for entry in walk.by_ref().take(PAGE) {
        let commit = repo
            .find_commit(entry.map_err(git_error)?)
            .map_err(git_error)?;
        let author = commit.author();
        items.push(json!({
            "oid": commit.id().to_string(),
            "summary": commit.summary().ok().flatten().unwrap_or("").chars().take(300).collect::<String>(),
            "author": author.name().unwrap_or("").chars().take(100).collect::<String>(),
            "time": commit.time().seconds(),
            "parentCount": commit.parent_count(),
            "firstParent": if commit.parent_count() == 0 { None } else { Some(commit.parent_id(0).map_err(git_error)?.to_string()) },
        }));
    }
    let more = walk.next().transpose().map_err(git_error)?.is_some();
    if items.is_empty() {
        return Err(unavailable());
    }
    let next = offset + items.len();
    Ok(json!({"offset":offset, "items":items,
        "nextOffset": if more && next < HISTORY_LIMIT {Some(next)} else {None},
        "truncated":more && next >= HISTORY_LIMIT}))
}

#[derive(Debug, PartialEq, Eq)]
struct Revision {
    kind: String,
    branch: Option<String>,
    base: Option<Oid>,
    target: Oid,
    tag_oid: Option<Oid>,
}

impl Revision {
    fn json(&self) -> Value {
        let mut result = json!({"kind":self.kind,"targetBranch":self.branch,
            "baseCommit":self.base.map(|v|v.to_string()),"targetCommit":self.target.to_string()});
        if let Some(oid) = self.tag_oid {
            result["targetTagOid"] = json!(oid.to_string());
        }
        result
    }
}

fn revision(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    head: Oid,
    payload: &Value,
) -> HostResult<Revision> {
    let kind = require_string_key(payload, "kind")?;
    let target = oid(&require_string_key(payload, "targetCommit")?)?;
    let mut tag_oid = None;
    let (branch, base) = match kind.as_str() {
        "commit" => {
            if !payload["targetBranch"].is_null()
                || (target != head && !repo.graph_descendant_of(head, target).map_err(git_error)?)
            {
                return Err(unavailable());
            }
            let commit = repo.find_commit(target).map_err(git_error)?;
            (
                None,
                if commit.parent_count() == 0 {
                    None
                } else {
                    Some(commit.parent_id(0).map_err(git_error)?)
                },
            )
        }
        "branch" => {
            let name = require_string_key(payload, "targetBranch")?;
            branches::metadata_branch(&root.canonical_path().join(".git"), &name)?;
            let branch = repo
                .find_branch(&name, BranchType::Local)
                .map_err(git_error)?;
            if branch.get().target() != Some(target) {
                return Err(unavailable());
            }
            (Some(name), Some(head))
        }
        "remote" => {
            let name = require_string_key(payload, "targetBranch")?;
            if remote::tracking_oid(root, repo, &name)? != target {
                return Err(unavailable());
            }
            (Some(name), Some(head))
        }
        "tag" => {
            let name = require_string_key(payload, "targetBranch")?;
            let observed = tags::exact(root, repo, &name)?;
            if observed.commit != target
                || observed.oid != oid(&require_string_key(payload, "targetTagOid")?)?
            {
                return Err(unavailable());
            }
            tag_oid = Some(observed.oid);
            (Some(name), Some(head))
        }
        _ => return Err(HostError::format("Unknown nested revision selection.")),
    };
    Ok(Revision {
        kind,
        branch,
        base,
        target,
        tag_oid,
    })
}

fn ordinary_delta(delta: &git2::DiffDelta<'_>) -> Option<String> {
    let old = delta.old_file();
    let new = delta.new_file();
    let regular = |mode| {
        matches!(
            mode,
            FileMode::Unreadable | FileMode::Blob | FileMode::BlobExecutable
        )
    };
    if !regular(old.mode()) || !regular(new.mode()) {
        return None;
    }
    let a = old.path().and_then(Path::to_str);
    let b = new.path().and_then(Path::to_str);
    let path = b.or(a)?;
    if a.is_some_and(|p| p != path) || b.is_some_and(|p| p != path) || !portable_path(path) {
        return None;
    }
    Some(path.to_owned())
}

fn trees<'a>(
    repo: &'a Repository,
    rev: &Revision,
) -> HostResult<(Option<git2::Tree<'a>>, git2::Tree<'a>)> {
    let base = rev
        .base
        .map(|oid| repo.find_commit(oid).and_then(|c| c.tree()))
        .transpose()
        .map_err(git_error)?;
    let target = repo
        .find_commit(rev.target)
        .and_then(|c| c.tree())
        .map_err(git_error)?;
    Ok((base, target))
}

fn files(
    repo: &Repository,
    rev: &Revision,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Value> {
    let (base, target) = trees(repo, rev)?;
    let diff = repo
        .diff_tree_to_tree(base.as_ref(), Some(&target), None)
        .map_err(git_error)?;
    let mut items = Vec::new();
    let mut omitted = 0;
    let mut truncated = false;
    for (i, delta) in diff.deltas().enumerate() {
        if i == SCAN_LIMIT || items.len() == FILE_LIMIT {
            truncated = true;
            break;
        }
        let Some(path) = ordinary_delta(&delta) else {
            omitted += 1;
            continue;
        };
        if boundary(&path).is_err() {
            omitted += 1;
            continue;
        }
        let status = match delta.status() {
            Delta::Added => "added",
            Delta::Deleted => "deleted",
            Delta::Modified => "modified",
            _ => {
                omitted += 1;
                continue;
            }
        };
        items.push(json!({"relativePath":path,"status":status}));
    }
    Ok(json!({"items":items,"truncated":truncated,"omitted":omitted}))
}

fn patch(repo: &Repository, rev: &Revision, path: &str) -> HostResult<Value> {
    let (base, target) = trees(repo, rev)?;
    let mut options = mobile_git_diff_options(path, false);
    let diff = repo
        .diff_tree_to_tree(base.as_ref(), Some(&target), Some(&mut options))
        .map_err(git_error)?;
    if diff.deltas().len() != 1
        || diff
            .deltas()
            .next()
            .and_then(|d| ordinary_delta(&d))
            .as_deref()
            != Some(path)
    {
        return Err(unavailable());
    }
    let mut bytes = Vec::new();
    let mut truncated = false;
    let printed = diff.print(DiffFormat::Patch, |_, _, line| {
        let prefix = matches!(line.origin(), '+' | '-' | ' ');
        let available = MAX_MOBILE_GIT_DIFF_BYTES.saturating_sub(bytes.len());
        if prefix && available > 0 {
            bytes.push(line.origin() as u8);
        }
        let count = line
            .content()
            .len()
            .min(available.saturating_sub(usize::from(prefix)));
        bytes.extend_from_slice(&line.content()[..count]);
        if line.content().len() + usize::from(prefix) > available {
            truncated = true;
            false
        } else {
            true
        }
    });
    if printed.is_err() && !truncated {
        return Err(unavailable());
    }
    Ok(
        json!({"relativePath":path,"patch":String::from_utf8_lossy(&bytes),"truncated":truncated,"fullContext":false}),
    )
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
    let linked_read = payload.get("inspectionToken").is_some();
    if linked_read {
        keys.push("inspectionToken");
        if !matches!(
            operation,
            WorkspaceGitScopeHistory
                | WorkspaceGitScopeFileHistory
                | WorkspaceGitScopeBlame
                | WorkspaceGitScopeRevisionFiles
                | WorkspaceGitScopeRevisionPatch
        ) || (matches!(
            operation,
            WorkspaceGitScopeRevisionFiles | WorkspaceGitScopeRevisionPatch
        ) && payload["kind"] != "commit")
        {
            return Err(unavailable());
        }
    }
    match operation {
        WorkspaceGitScopeHistory => keys.push("offset"),
        WorkspaceGitScopeRemoteStatus => (),
        WorkspaceGitScopeFileHistory | WorkspaceGitScopeBlame => {
            keys.extend(["relativePath", "offset"])
        }
        WorkspaceGitScopeRevisionFiles => keys.extend(["kind", "targetCommit", "targetBranch"]),
        WorkspaceGitScopeRevisionPatch => keys.extend([
            "kind",
            "targetCommit",
            "targetBranch",
            "revisionToken",
            "relativePath",
        ]),
        _ => return Err(HostError::format("Unknown nested history request.")),
    }
    if matches!(
        operation,
        WorkspaceGitScopeRevisionFiles | WorkspaceGitScopeRevisionPatch
    ) && payload["kind"] == "tag"
    {
        keys.push("targetTagOid");
    }
    if !write::keys_exact(payload, &keys) {
        return Err(HostError::format("Invalid nested history arguments."));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(unavailable());
    }
    let relative = require_string_key(payload, "gitRoot")?;
    if !portable_path(&relative) {
        return Err(HostError::format("Invalid nested Git root."));
    }
    let roots = known_workspace_paths(store).await?;
    let payload = payload.clone();
    spawn_blocking_workspace("Nested Git history", move || {
        let _guard = SCOPE_GATE.try_lock().map_err(|_| unavailable())?;
        let workspace_root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,
            &roots,
            &relative,
            "",
        )?;
        let root = if linked_read {
            open_workspace_nested_git_inspection_root(&workspace_root, &relative)
        } else {
            open_workspace_nested_git_root(&workspace_root, &relative)
        }
        .map_err(workspace_file_error)?;
        let opened = inspection::open(&root, &workspace_root, &roots)?;
        let repo = &opened.repo;
        let linked = root.kind() != WorkspaceNestedGitKind::Independent;
        if linked != linked_read {
            return Err(unavailable());
        }
        if linked
            && payload["inspectionToken"]
                != inspection::token(&workspace, &root, &relative, &opened)?
        {
            return Err(unavailable());
        }
        let (branch, head) = inspection::observed_head(&root, repo)?;
        if payload["expectedBranch"] != json!(branch)
            || oid(&require_string_key(&payload, "expectedHeadOid")?)? != head
        {
            return Err(unavailable());
        }
        let scope_token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "history",
            &if linked {
                json!([branch, head.to_string(), payload["inspectionToken"]])
            } else {
                json!([branch, head.to_string()])
            },
        )?;
        let boundary = |path: &str| {
            if linked {
                root.validate_regular_path(path)
                    .map_err(workspace_file_error)?;
            }
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &workspace_root,
                &roots,
                &format!("{relative}/{path}"),
                "",
            )
        };
        let mut selected = None;
        let mut result = if operation == WorkspaceGitScopeHistory {
            let offset = payload["offset"]
                .as_u64()
                .filter(|n| *n < HISTORY_LIMIT as u64)
                .ok_or_else(unavailable)? as usize;
            if (offset != 0 || !payload["scopeToken"].is_null())
                && payload["scopeToken"] != scope_token
            {
                return Err(unavailable());
            }
            history_page(&repo, head, offset)?
        } else if operation == WorkspaceGitScopeRemoteStatus {
            if payload["scopeToken"] != scope_token {
                return Err(unavailable());
            }
            remote::catalog(&root, &repo, branch.as_deref(), head)?
        } else if matches!(
            operation,
            WorkspaceGitScopeFileHistory | WorkspaceGitScopeBlame
        ) {
            if payload["scopeToken"] != scope_token {
                return Err(unavailable());
            }
            let path = require_string_key(&payload, "relativePath")?;
            if !portable_path(&path) {
                return Err(unavailable());
            }
            boundary(&path)?;
            root.validate_regular_path(&path)
                .map_err(workspace_file_error)?;
            let offset = payload["offset"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(unavailable)?;
            let mut response = if operation == WorkspaceGitScopeFileHistory {
                file_history::page(&repo, head, &path, offset)?
            } else {
                file_history::blame(&repo, head, &path, offset)?
            };
            response["relativePath"] = json!(path);
            response
        } else {
            if payload["scopeToken"] != scope_token {
                return Err(unavailable());
            }
            let rev = revision(&root, &repo, head, &payload)?;
            let rev_json = rev.json();
            let rev_token = write::token(
                owner,
                &workspace,
                &root,
                &relative,
                "revision",
                &json!([scope_token, rev_json]),
            )?;
            let listed = files(&repo, &rev, &boundary)?;
            let mut response = if operation == WorkspaceGitScopeRevisionPatch {
                if payload["revisionToken"] != rev_token {
                    return Err(unavailable());
                }
                let path = require_string_key(&payload, "relativePath")?;
                if !portable_path(&path)
                    || !listed["items"]
                        .as_array()
                        .is_some_and(|items| items.iter().any(|item| item["relativePath"] == path))
                {
                    return Err(unavailable());
                }
                boundary(&path)?;
                patch(&repo, &rev, &path)?
            } else {
                listed
            };
            for (key, value) in rev_json.as_object().ok_or_else(unavailable)? {
                response[key] = value.clone();
            }
            response["revisionToken"] = json!(rev_token);
            selected = Some(rev);
            response
        };
        let fresh_root = if linked {
            open_workspace_nested_git_inspection_root(&workspace_root, &relative)
        } else {
            open_workspace_nested_git_root(&workspace_root, &relative)
        }
        .map_err(workspace_file_error)?;
        if !root
            .same_identity(&fresh_root)
            .map_err(workspace_file_error)?
        {
            return Err(unavailable());
        }
        let fresh_opened = inspection::open(&fresh_root, &workspace_root, &roots)?;
        let fresh = &fresh_opened.repo;
        if inspection::observed_head(&fresh_root, fresh)? != (branch.clone(), head)
            || (linked
                && payload["inspectionToken"]
                    != inspection::token(&workspace, &fresh_root, &relative, &fresh_opened)?)
        {
            return Err(unavailable());
        }
        if operation == WorkspaceGitScopeRemoteStatus
            && remote::catalog(&root, &fresh, branch.as_deref(), head)? != result
        {
            return Err(unavailable());
        }
        if let Some(rev) = selected {
            if revision(&root, &fresh, head, &payload)? != rev {
                return Err(unavailable());
            }
        }
        result["workspaceId"] = json!(workspace.id);
        result["gitRoot"] = json!(relative);
        result["expectedBranch"] = json!(branch);
        result["expectedHeadOid"] = json!(head.to_string());
        result["scopeToken"] = json!(scope_token);
        if linked {
            result["inspectionToken"] = payload["inspectionToken"].clone();
        }
        Ok(result)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_history_pages_are_bounded_ordered_and_merge_parent_is_explicit() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let signature = git2::Signature::now("History Test", "history@example.invalid").unwrap();
        let tree = repo
            .find_tree(repo.treebuilder(None).unwrap().write().unwrap())
            .unwrap();
        let first = repo
            .commit(Some("HEAD"), &signature, &signature, "Root", &tree, &[])
            .unwrap();
        let other = repo
            .commit(
                None,
                &signature,
                &signature,
                "Other parent",
                &tree,
                &[&repo.find_commit(first).unwrap()],
            )
            .unwrap();
        let mut head = first;
        for i in 1..=41 {
            let parent = repo.find_commit(head).unwrap();
            head = repo
                .commit(
                    Some("HEAD"),
                    &signature,
                    &signature,
                    &format!("Commit {i}"),
                    &tree,
                    &[&parent],
                )
                .unwrap();
        }
        let first_parent = head;
        head = repo
            .commit(
                Some("HEAD"),
                &signature,
                &signature,
                "Merge",
                &tree,
                &[
                    &repo.find_commit(first_parent).unwrap(),
                    &repo.find_commit(other).unwrap(),
                ],
            )
            .unwrap();
        let p1 = history_page(&repo, head, 0).unwrap();
        let p2 = history_page(&repo, head, PAGE).unwrap();
        assert_eq!(p1["nextOffset"], PAGE);
        assert_eq!(p1["items"].as_array().unwrap().len(), PAGE);
        assert_eq!(p1["items"][0]["oid"], head.to_string());
        assert_eq!(p1["items"][0]["parentCount"], 2);
        assert_eq!(p1["items"][0]["firstParent"], first_parent.to_string());
        assert_eq!(p2["nextOffset"], Value::Null);
        let mut seen = std::collections::HashSet::new();
        for item in p1["items"]
            .as_array()
            .unwrap()
            .iter()
            .chain(p2["items"].as_array().unwrap())
        {
            assert!(seen.insert(item["oid"].as_str().unwrap()));
        }
        assert_eq!(seen.len(), 44);
        assert!(seen.contains(first.to_string().as_str()));
        assert!(history_page(&repo, head, 1).is_err());
        assert!(history_page(&repo, head, HISTORY_LIMIT).is_err());
        assert!(history_page(&repo, head, PAGE * 2).is_err());
    }
}
