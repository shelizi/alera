//! Selected-branch remote operations, independent of the currently viewed HEAD.
//! Both review and apply resolve targets from local refs and configured remotes.
use super::{
    known_workspace_paths, mobile_workspace_git_branches as branches,
    mobile_workspace_git_sync::run, open_mobile_git_repository,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_for_mobile_file_request, HostError, HostResult, MobileWorkspaceFileOperation,
};
use alera_core::runtime::{RuntimeStore, Workspace, WorkspaceStatus};
use git2::{BranchType, ErrorCode, Oid, Repository, RepositoryState, StatusOptions};
use serde_json::{json, Value};
use std::path::PathBuf;

fn unavailable() -> HostError {
    HostError::state(
        "Branch or upstream changed, or Git operation is unavailable. Refresh branches.",
    )
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}
fn active(workspace: &Workspace) -> bool {
    workspace.status == WorkspaceStatus::Active && workspace.archived_at.is_none()
}

pub(super) fn configured_remotes(repo: &Repository) -> HostResult<Vec<String>> {
    Ok(repo
        .remotes()
        .map_err(git_error)?
        .iter()
        .filter_map(|entry| entry.ok().flatten())
        .filter(|name| branches::valid_name(name).is_ok())
        .map(str::to_owned)
        .collect())
}

pub(super) fn direct_ref(repo: &Repository, name: &str) -> HostResult<Oid> {
    let reference = repo.find_reference(name).map_err(git_error)?;
    if reference.symbolic_target().map_err(git_error)?.is_some() {
        return Err(unavailable());
    }
    let oid = reference.target().ok_or_else(unavailable)?;
    repo.find_commit(oid).map_err(git_error)?;
    Ok(oid)
}

// Only ordinary named tracking mappings. Custom or negative refspecs are
// intentionally not guessed from a displayed remote-tracking branch name.
pub(super) fn standard_tracking(repo: &Repository, remote: &str, branch: &str) -> HostResult<()> {
    branches::valid_name(remote)?;
    branches::valid_name(branch)?;
    let handle = repo.find_remote(remote).map_err(git_error)?;
    let specs = handle.fetch_refspecs().map_err(git_error)?;
    let wildcard = format!("refs/heads/*:refs/remotes/{remote}/*");
    let exact = format!("refs/heads/{branch}:refs/remotes/{remote}/{branch}");
    let specs: Vec<_> = specs
        .iter()
        .map(|item| {
            item.map_err(git_error)
                .and_then(|item| item.ok_or_else(unavailable))
        })
        .collect::<HostResult<Vec<_>>>()?;
    if specs.iter().any(|spec| spec.starts_with('^'))
        || !specs.iter().any(|spec| {
            let spec = spec.strip_prefix('+').unwrap_or(spec);
            spec == wildcard || spec == exact
        })
    {
        return Err(HostError::state(
            "This remote uses an unsupported tracking ref mapping",
        ));
    }
    Ok(())
}

fn target(
    repo: &Repository,
    name: &str,
    remote_row: bool,
    action: &str,
) -> HostResult<(String, String, bool)> {
    let remotes = configured_remotes(repo)?;
    if remote_row {
        if action != "deleteRemote" {
            return Err(unavailable());
        }
        let remote = remotes
            .iter()
            .filter(|remote| {
                name.strip_prefix(remote.as_str())
                    .is_some_and(|tail| tail.starts_with('/'))
            })
            .max_by_key(|remote| remote.len())
            .ok_or_else(unavailable)?
            .clone();
        let branch = name[remote.len() + 1..].to_owned();
        standard_tracking(repo, &remote, &branch)?;
        let symbolic = repo
            .find_reference(&format!("refs/remotes/{remote}/HEAD"))
            .ok()
            .and_then(|reference| {
                reference
                    .symbolic_target()
                    .ok()
                    .flatten()
                    .map(str::to_owned)
            });
        if matches!(branch.as_str(), "main" | "master" | "HEAD")
            || symbolic.as_deref() == Some(format!("refs/remotes/{name}").as_str())
        {
            return Err(HostError::state(
                "The remote default or protected branch cannot be deleted here",
            ));
        }
        return Ok((remote, branch, false));
    }
    if !matches!(action, "pull" | "push") {
        return Err(unavailable());
    }
    let config = repo.config().map_err(git_error)?;
    let configured = config.get_string(&format!("branch.{name}.remote")).ok();
    let merge = config.get_string(&format!("branch.{name}.merge")).ok();
    let (remote, branch, publish) = match (configured, merge) {
        (Some(remote), Some(merge)) => {
            let branch = merge
                .strip_prefix("refs/heads/")
                .ok_or_else(unavailable)?
                .to_owned();
            (remote, branch, false)
        }
        (None, None) if action == "push" => {
            let remote = remotes
                .iter()
                .find(|remote| remote.as_str() == "origin")
                .or_else(|| (remotes.len() == 1).then(|| &remotes[0]))
                .ok_or_else(|| {
                    HostError::state("Configure an upstream before pushing this branch")
                })?;
            (remote.clone(), name.to_owned(), true)
        }
        _ => {
            return Err(HostError::state(
                "Configure an upstream before synchronizing this branch",
            ))
        }
    };
    if !remotes.contains(&remote) {
        return Err(unavailable());
    }
    standard_tracking(repo, &remote, &branch)?;
    Ok((remote, branch, publish))
}

fn clean(repo: &Repository) -> HostResult<bool> {
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let statuses = repo.statuses(Some(&mut options)).map_err(git_error)?;
    Ok(repo.state() == RepositoryState::Clean
        && statuses
            .iter()
            .all(|entry| alera_core::git::status_entry_is_ignored_junction(repo, &entry)))
}

struct Review {
    root: PathBuf,
    checkout: Option<PathBuf>,
    plan: Value,
}

fn review(
    workspace: &Workspace,
    workspaces: &[Workspace],
    roots: Vec<String>,
    payload: &Value,
) -> HostResult<Review> {
    if !active(workspace)
        || payload["expectedProjectId"].as_str() != Some(&workspace.project_id)
        || payload["expectedInstanceId"].as_str() != Some(&workspace.instance_id)
    {
        return Err(unavailable());
    }
    let name = require_string_key(payload, "sourceBranch")?;
    branches::valid_name(&name)?;
    let oid = branches::exact_oid(&require_string_key(payload, "sourceOid")?)?;
    let action = require_string_key(payload, "action")?;
    let remote_row = match payload["sourceRemote"].as_bool() {
        Some(remote) => remote,
        None => return Err(HostError::format("Exact branch kind is required")),
    };
    let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
    let path = root.canonical_path().to_owned();
    let repo = open_mobile_git_repository(&path)?;
    let (head, head_oid) = branches::current_head(&repo)?;
    if workspace.branch.as_deref() != Some(&head)
        || payload["expectedBranch"].as_str() != Some(&head)
        || payload["expectedHeadOid"].as_str() != Some(&head_oid.to_string())
        || repo.state() != RepositoryState::Clean
        || direct_ref(
            &repo,
            &format!(
                "refs/{}/{name}",
                if remote_row { "remotes" } else { "heads" }
            ),
        )? != oid
    {
        return Err(unavailable());
    }
    let (remote, remote_branch, publish) = target(&repo, &name, remote_row, &action)?;
    let mut checkout = None;
    let mut destination = None;
    if action == "pull" {
        let occupied = branches::checked_out_branches(&repo)?.contains(&name);
        let candidates: Vec<_> = workspaces
            .iter()
            .filter(|item| {
                item.status == WorkspaceStatus::Active
                    && item.branch.as_deref() == Some(name.as_str())
            })
            .collect();
        if occupied {
            if candidates.len() != 1 || !active(candidates[0]) {
                return Err(HostError::state(
                    "Open the active registered worktree before pulling",
                ));
            }
            let item = candidates[0];
            let dest = open_validated_mobile_workspace_root(&item.path, roots)?;
            let dest_repo = open_mobile_git_repository(dest.canonical_path())?;
            branches::verify_destination(&repo, &dest_repo, &name, oid)?;
            if !clean(&dest_repo)? {
                return Err(HostError::state(
                    "Commit or stash changes in the target worktree before pulling",
                ));
            }
            checkout = Some(dest.canonical_path().to_owned());
            destination = Some(item);
        } else if !candidates.is_empty() {
            return Err(HostError::state(
                "The registered worktree is not on its expected branch",
            ));
        }
    }
    let plan = json!({
        "workspaceId":workspace.id, "projectId":workspace.project_id, "instanceId":workspace.instance_id,
        "expectedBranch":head, "expectedHeadOid":head_oid.to_string(),
        "sourceBranch":name, "sourceOid":oid.to_string(), "sourceRemote":remote_row,
        "action":action,"remote":remote,"remoteBranch":remote_branch,"publish":publish,
        "targetWorkspaceId":destination.map(|item| &item.id),
        "targetWorkspaceName":destination.map(|item| &item.name),
        "targetInstanceId":destination.map(|item| &item.instance_id),
    });
    Ok(Review {
        root: path,
        checkout,
        plan,
    })
}

async fn inspect(store: &RuntimeStore, payload: &Value) -> HostResult<Review> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let workspaces = store
        .list_workspaces(&workspace.project_id)
        .await
        .map_err(|_| unavailable())?;
    let roots = known_workspace_paths(store).await?;
    let payload = payload.clone();
    spawn_blocking_workspace("Selected branch review", move || {
        review(&workspace, &workspaces, roots, &payload)
    })
    .await
}

fn fetch_args(remote: &str, branch: &str) -> Vec<String> {
    vec![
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
        remote.into(),
        format!("+refs/heads/{branch}:refs/remotes/{remote}/{branch}"),
    ]
}
fn push_args(remote: &str, branch: &str, oid: Oid, delete: bool) -> Vec<String> {
    let mut args = vec![
        "-c".into(),
        format!("remote.{remote}.mirror=false"),
        "-c".into(),
        "push.followTags=false".into(),
        "push".into(),
        "--no-follow-tags".into(),
        "--recurse-submodules=no".into(),
    ];
    if delete {
        args.push(format!("--force-with-lease=refs/heads/{branch}:{oid}"));
    } else {
        args.push("--no-force".into());
    }
    args.extend([
        "--".into(),
        remote.into(),
        if delete {
            format!(":refs/heads/{branch}")
        } else {
            format!("{oid}:refs/heads/{branch}")
        },
    ]);
    args
}

fn desired_tip(repo: &Repository, local: Oid, upstream: Oid) -> HostResult<Oid> {
    if local == upstream
        || repo
            .graph_descendant_of(local, upstream)
            .map_err(git_error)?
    {
        Ok(local)
    } else if repo
        .graph_descendant_of(upstream, local)
        .map_err(git_error)?
    {
        Ok(upstream)
    } else {
        Err(HostError::state(
            "Selected branch diverged; merge or rebase explicitly",
        ))
    }
}

fn move_unused(repo: &Repository, name: &str, expected: Oid, desired: Oid) -> HostResult<()> {
    let full = format!("refs/heads/{name}");
    let mut tx = repo.transaction().map_err(git_error)?;
    tx.lock_ref(&full).map_err(git_error)?;
    if direct_ref(repo, &full)? != expected || branches::checked_out_branches(repo)?.contains(name)
    {
        return Err(unavailable());
    }
    if desired != expected {
        // A transaction without a signature uses the repository's configured
        // reflog identity. No local worktree or index is touched.
        tx.set_target(&full, desired, None, "mobile fast-forward selected branch")
            .map_err(git_error)?;
    }
    tx.commit().map_err(git_error)?;
    if direct_ref(repo, &full)? != desired {
        return Err(unavailable());
    }
    Ok(())
}

async fn verify_again(
    store: &RuntimeStore,
    payload: &Value,
    expected: &Review,
) -> HostResult<Review> {
    let fresh = inspect(store, payload).await?;
    if fresh.plan != expected.plan
        || fresh.root != expected.root
        || fresh.checkout != expected.checkout
    {
        return Err(unavailable());
    }
    Ok(fresh)
}

async fn execute(store: &RuntimeStore, payload: &Value, reviewed: Review) -> HostResult<Value> {
    if payload["confirmed"] != true || payload["plan"] != reviewed.plan {
        return Err(HostError::state(
            "Remote branch review changed; review again",
        ));
    }
    let name = reviewed.plan["sourceBranch"]
        .as_str()
        .ok_or_else(unavailable)?
        .to_owned();
    let action = reviewed.plan["action"].as_str().ok_or_else(unavailable)?;
    let remote = reviewed.plan["remote"].as_str().ok_or_else(unavailable)?;
    let branch = reviewed.plan["remoteBranch"]
        .as_str()
        .ok_or_else(unavailable)?;
    let oid = branches::exact_oid(
        reviewed.plan["sourceOid"]
            .as_str()
            .ok_or_else(unavailable)?,
    )?;
    let tracking = format!("refs/remotes/{remote}/{branch}");
    let mut result = Some(oid);
    match action {
        "deleteRemote" => {
            run(
                &reviewed.root,
                push_args(remote, branch, oid, true),
                "Delete reviewed remote branch",
            )
            .await?;
            // Git normally updates its tracking ref itself. Remove a remaining
            // exact stale ref only if it still has the reviewed OID.
            let root = reviewed.root.clone();
            spawn_blocking_workspace("Verify remote branch deletion", move || {
                let repo = open_mobile_git_repository(&root)?;
                let result = match repo.find_reference(&tracking) {
                    Err(err) if err.code() == ErrorCode::NotFound => Ok(()),
                    Err(_) => Err(unavailable()),
                    Ok(_) => {
                        let mut tx = repo.transaction().map_err(git_error)?;
                        tx.lock_ref(&tracking).map_err(git_error)?;
                        if direct_ref(&repo, &tracking)? != oid {
                            return Err(unavailable());
                        }
                        tx.remove(&tracking).map_err(git_error)?;
                        tx.commit().map_err(git_error)
                    }
                };
                result
            })
            .await?;
            result = None;
        }
        "push" => {
            run(
                &reviewed.root,
                push_args(remote, branch, oid, false),
                "Push selected branch",
            )
            .await?;
            verify_again(store, payload, &reviewed).await?;
            if reviewed.plan["publish"] == true {
                run(
                    &reviewed.root,
                    fetch_args(remote, branch),
                    "Fetch published branch",
                )
                .await?;
                verify_again(store, payload, &reviewed).await?;
                let root = reviewed.root.clone();
                let name = name.clone();
                let upstream = format!("{remote}/{branch}");
                spawn_blocking_workspace("Set reviewed upstream", move || {
                    let repo = open_mobile_git_repository(&root)?;
                    let mut local = repo
                        .find_branch(&name, BranchType::Local)
                        .map_err(git_error)?;
                    if local.get().target() != Some(oid) {
                        return Err(unavailable());
                    }
                    let (_, _, publish) = target(&repo, &name, false, "push")?;
                    if !publish {
                        return Err(unavailable());
                    }
                    local.set_upstream(Some(&upstream)).map_err(git_error)?;
                    if local
                        .upstream()
                        .map_err(git_error)?
                        .name()
                        .map_err(git_error)?
                        != Some(upstream.as_str())
                    {
                        return Err(unavailable());
                    }
                    Ok(())
                })
                .await?;
            }
        }
        "pull" => {
            run(
                &reviewed.root,
                fetch_args(remote, branch),
                "Fetch selected upstream",
            )
            .await?;
            let fresh = verify_again(store, payload, &reviewed).await?;
            let root = fresh.root.clone();
            let checked_out = fresh.checkout.is_some();
            let ref_name = name.clone();
            let desired = spawn_blocking_workspace("Selected branch fast-forward", move || {
                let repo = open_mobile_git_repository(&root)?;
                let tip = direct_ref(&repo, &tracking)?;
                let desired = desired_tip(&repo, oid, tip)?;
                if !checked_out {
                    move_unused(&repo, &ref_name, oid, desired)?;
                }
                Ok(desired)
            })
            .await?;
            if let Some(checkout) = fresh.checkout.as_ref() {
                // Verify the exact selected worktree again immediately before
                // the only operation that can change its files.
                verify_again(store, payload, &reviewed).await?;
                if desired != oid {
                    run(
                        checkout,
                        vec![
                            "merge".into(),
                            "--ff-only".into(),
                            "--no-autostash".into(),
                            "--no-overwrite-ignore".into(),
                            "--no-edit".into(),
                            desired.to_string(),
                        ],
                        "Fast-forward selected worktree",
                    )
                    .await?;
                }
                let root = checkout.clone();
                let branch = name.clone();
                spawn_blocking_workspace("Verify selected worktree", move || {
                    let repo = open_mobile_git_repository(&root)?;
                    if branches::current_head(&repo)? != (branch, desired) || !clean(&repo)? {
                        return Err(unavailable());
                    }
                    Ok(())
                })
                .await?;
            }
            result = Some(desired);
        }
        _ => return Err(unavailable()),
    }
    Ok(json!({"plan":reviewed.plan,"resultOid":result.map(|oid|oid.to_string())}))
}

pub(super) async fn handle(
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    let reviewed = inspect(store, payload).await?;
    if operation == MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteReview {
        return Ok(reviewed.plan);
    }
    execute(store, payload, reviewed).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn git(root: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git fixture failed: {:?}", args);
        String::from_utf8_lossy(&output.stdout).trim().into()
    }

    #[tokio::test]
    async fn registered_worktree_pull_publish_and_delete_round_trip() {
        use alera_core::runtime::{Project, ProjectKind, WorkspaceKind, LOCAL_HOST_ID};
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("repo");
        let linked = dir.path().join("linked");
        let remote = dir.path().join("remote");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::create_dir_all(&remote).unwrap();
        git(&remote, &["init", "--bare", "--initial-branch=main"]);
        git(&local, &["init", "--initial-branch=main"]);
        git(&local, &["config", "user.name", "Fixture"]);
        git(&local, &["config", "user.email", "fixture@example.invalid"]);
        std::fs::write(local.join("tracked.txt"), "base").unwrap();
        git(&local, &["add", "tracked.txt"]);
        git(&local, &["commit", "-m", "base"]);
        let base = git(&local, &["rev-parse", "HEAD"]);
        git(&local, &["branch", "topic"]);
        git(
            &local,
            &["worktree", "add", linked.to_str().unwrap(), "topic"],
        );
        git(
            &local,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "project".into(),
                name: "Project".into(),
                repo_path: local.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        for (id, branch, path, kind) in [
            ("ws", "main", &local, WorkspaceKind::Main),
            ("linked", "topic", &linked, WorkspaceKind::Linked),
        ] {
            store
                .upsert_workspace(Workspace {
                    id: id.into(),
                    instance_id: format!("{id}-instance"),
                    host_id: LOCAL_HOST_ID.into(),
                    project_id: "project".into(),
                    name: id.into(),
                    branch: Some(branch.into()),
                    path: path.to_string_lossy().into_owned(),
                    created_at: now,
                    updated_at: now,
                    kind,
                    status: WorkspaceStatus::Active,
                    source_branch: None,
                    reuses_existing_branch: false,
                    is_pinned: false,
                    tag_ids: vec![],
                    tag_names: vec![],
                    section_id: None,
                    parent_workspace_id: None,
                    child_count: 0,
                    archived_at: None,
                })
                .await
                .unwrap();
        }
        let request = |action: &str, head: &str, source: &str, oid: &str, remote_row: bool| {
            json!({
                "workspaceId":"ws","expectedProjectId":"project","expectedInstanceId":"ws-instance",
                "expectedBranch":"main","expectedHeadOid":head,"sourceBranch":source,"sourceOid":oid,
                "sourceRemote":remote_row,"action":action
            })
        };
        let mut push = request("push", &base, "topic", &base, false);
        let plan = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteReview,
            &push,
        )
        .await
        .unwrap();
        assert_eq!(plan["publish"], true);
        push["plan"] = plan.clone();
        push["confirmed"] = json!(false);
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply,
            &push
        )
        .await
        .is_err());
        push["confirmed"] = json!(true);
        let receipt = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply,
            &push,
        )
        .await
        .unwrap();
        assert_eq!(receipt["resultOid"], base);
        assert_eq!(git(&local, &["config", "branch.topic.remote"]), "origin");
        assert_eq!(
            git(&local, &["config", "branch.topic.merge"]),
            "refs/heads/topic"
        );
        std::fs::write(local.join("tracked.txt"), "new").unwrap();
        git(&local, &["commit", "-am", "next"]);
        let next = git(&local, &["rev-parse", "HEAD"]);
        run(
            &local,
            push_args(
                "origin",
                "topic",
                branches::exact_oid(&next).unwrap(),
                false,
            ),
            "Fixture update",
        )
        .await
        .unwrap();
        let mut pull = request("pull", &next, "topic", &base, false);
        std::fs::write(linked.join("dirty.txt"), "unsaved").unwrap();
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteReview,
            &pull
        )
        .await
        .is_err());
        std::fs::remove_file(linked.join("dirty.txt")).unwrap();
        let plan = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteReview,
            &pull,
        )
        .await
        .unwrap();
        assert_eq!(plan["targetWorkspaceId"], "linked");
        pull["plan"] = plan;
        pull["confirmed"] = json!(true);
        let receipt = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply,
            &pull,
        )
        .await
        .unwrap();
        assert_eq!(receipt["resultOid"], next);
        assert_eq!(git(&linked, &["rev-parse", "HEAD"]), next);
        assert_eq!(
            std::fs::read_to_string(linked.join("tracked.txt")).unwrap(),
            "new"
        );
        assert_eq!(git(&local, &["symbolic-ref", "--short", "HEAD"]), "main");
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply,
            &pull
        )
        .await
        .is_err());
        // The Classic remote-row "Pull into Current Branch" entry invokes
        // the same reviewed Pull RPC with the current local branch as source.
        // Simulate the actual remote advancing beyond its cached tracking ref.
        std::fs::write(local.join("tracked.txt"), "new upstream").unwrap();
        git(&local, &["commit", "-am", "upstream advances"]);
        let latest = git(&local, &["rev-parse", "HEAD"]);
        run(
            &local,
            push_args(
                "origin",
                "topic",
                branches::exact_oid(&latest).unwrap(),
                false,
            ),
            "Fixture advances upstream",
        )
        .await
        .unwrap();
        git(&local, &["update-ref", "refs/remotes/origin/topic", &next]);
        let mut current_pull = request("pull", &next, "topic", &next, false);
        current_pull["workspaceId"] = json!("linked");
        current_pull["expectedInstanceId"] = json!("linked-instance");
        current_pull["expectedBranch"] = json!("topic");
        let plan = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteReview,
            &current_pull,
        )
        .await
        .unwrap();
        assert_eq!(plan["targetWorkspaceId"], "linked");
        assert_eq!(plan["targetInstanceId"], "linked-instance");
        assert_eq!(plan["remote"], "origin");
        assert_eq!(plan["remoteBranch"], "topic");
        current_pull["plan"] = plan;
        current_pull["confirmed"] = json!(true);
        // Reconfiguring the upstream after review cannot redirect the Pull.
        git(
            &linked,
            &["config", "branch.topic.merge", "refs/heads/other"],
        );
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply,
            &current_pull,
        )
        .await
        .is_err());
        assert_eq!(git(&linked, &["rev-parse", "HEAD"]), next);
        git(
            &linked,
            &["config", "branch.topic.merge", "refs/heads/topic"],
        );
        std::fs::write(linked.join("dirty.txt"), "pending").unwrap();
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply,
            &current_pull,
        )
        .await
        .is_err());
        std::fs::remove_file(linked.join("dirty.txt")).unwrap();
        let receipt = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply,
            &current_pull,
        )
        .await
        .unwrap();
        assert_eq!(receipt["resultOid"], latest);
        assert_eq!(git(&linked, &["rev-parse", "HEAD"]), latest);
        assert_eq!(git(&linked, &["symbolic-ref", "--short", "HEAD"]), "topic");
        assert_eq!(
            git(&linked, &["config", "branch.topic.merge"]),
            "refs/heads/topic"
        );
        assert_eq!(
            std::fs::read_to_string(linked.join("tracked.txt")).unwrap(),
            "new upstream"
        );
        assert_eq!(
            store
                .find_workspace("linked")
                .await
                .unwrap()
                .unwrap()
                .instance_id,
            "linked-instance"
        );
        assert_eq!(git(&local, &["symbolic-ref", "--short", "HEAD"]), "main");
        let mut delete = request("deleteRemote", &latest, "origin/topic", &latest, true);
        delete["plan"] = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteReview,
            &delete,
        )
        .await
        .unwrap();
        delete["confirmed"] = json!(true);
        let receipt = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply,
            &delete,
        )
        .await
        .unwrap();
        assert!(receipt["resultOid"].is_null());
        assert!(Repository::open_bare(&remote)
            .unwrap()
            .find_reference("refs/heads/topic")
            .is_err());
        assert_eq!(git(&linked, &["rev-parse", "HEAD"]), latest);
        assert_eq!(git(&local, &["rev-parse", "HEAD"]), latest);
    }

    #[tokio::test]
    async fn selected_push_pull_and_delete_use_exact_refs_and_lease() {
        let dir = tempfile::tempdir().unwrap();
        let remote = dir.path().join("remote");
        let local = dir.path().join("local");
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::create_dir_all(&local).unwrap();
        git(&remote, &["init", "--bare", "--initial-branch=main"]);
        git(&local, &["init", "--initial-branch=main"]);
        git(&local, &["config", "user.name", "Fixture"]);
        git(&local, &["config", "user.email", "fixture@example.invalid"]);
        git(&local, &["commit", "--allow-empty", "-m", "base"]);
        let base = branches::exact_oid(&git(&local, &["rev-parse", "HEAD"])).unwrap();
        git(&local, &["branch", "topic"]);
        git(
            &local,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        git(&local, &["config", "remote.origin.mirror", "true"]);
        run(
            &local,
            push_args("origin", "topic", base, false),
            "Fixture push",
        )
        .await
        .unwrap();
        assert_eq!(
            git(&remote, &["rev-parse", "refs/heads/topic"]),
            base.to_string()
        );
        assert!(Repository::open_bare(&remote)
            .unwrap()
            .find_reference("refs/heads/main")
            .is_err());
        git(&local, &["commit", "--allow-empty", "-m", "next"]);
        let next = branches::exact_oid(&git(&local, &["rev-parse", "HEAD"])).unwrap();
        run(
            &local,
            push_args("origin", "topic", next, false),
            "Fixture update",
        )
        .await
        .unwrap();
        assert!(run(
            &local,
            push_args("origin", "topic", base, true),
            "Stale lease"
        )
        .await
        .is_err());
        assert_eq!(
            git(&remote, &["rev-parse", "refs/heads/topic"]),
            next.to_string()
        );
        run(&local, fetch_args("origin", "topic"), "Fixture fetch")
            .await
            .unwrap();
        let repo = Repository::open(&local).unwrap();
        let tip = direct_ref(&repo, "refs/remotes/origin/topic").unwrap();
        assert_eq!(desired_tip(&repo, base, tip).unwrap(), next);
        move_unused(&repo, "topic", base, next).unwrap();
        assert_eq!(direct_ref(&repo, "refs/heads/topic").unwrap(), next);
        assert!(move_unused(&repo, "main", next, base).is_err());
        assert_eq!(
            branches::current_head(&repo).unwrap(),
            ("main".into(), next)
        );
        assert_eq!(
            target(&repo, "origin/topic", true, "deleteRemote").unwrap(),
            ("origin".into(), "topic".into(), false)
        );
        run(
            &local,
            push_args("origin", "topic", next, true),
            "Fixture delete",
        )
        .await
        .unwrap();
        assert!(Repository::open_bare(&remote)
            .unwrap()
            .find_reference("refs/heads/topic")
            .is_err());
        assert_eq!(direct_ref(&repo, "refs/heads/topic").unwrap(), next);
        assert!(target(&repo, "origin/main", true, "deleteRemote").is_err());
    }
}
