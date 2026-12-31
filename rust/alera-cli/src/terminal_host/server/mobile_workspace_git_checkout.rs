//! Reviewed detached checkouts deliberately retain the registered branch as
//! a reservation. The real checkout is always read from Git, not the registry.
use super::{
    known_workspace_paths, mobile_workspace_git_branches as branches,
    mobile_workspace_git_sync::run, open_mobile_git_repository,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_for_mobile_file_request, HostError, HostResult, MobileWorkspaceFileOperation,
};
use alera_core::runtime::{RuntimeStore, Workspace, WorkspaceStatus};
use git2::{BranchType, Oid, Repository, RepositoryState, StatusOptions};
use serde_json::{json, Value};
use std::path::PathBuf;

fn unavailable() -> HostError {
    HostError::state("Checkout state changed or is unavailable. Refresh and review again.")
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}

fn head(repo: &Repository) -> HostResult<(Option<String>, Oid)> {
    let reference = repo.head().map_err(git_error)?;
    let oid = reference.peel_to_commit().map_err(git_error)?.id();
    if repo.head_detached().map_err(git_error)? {
        Ok((None, oid))
    } else {
        let name = reference
            .name()
            .map_err(git_error)?
            .strip_prefix("refs/heads/")
            .ok_or_else(unavailable)?;
        Ok((Some(name.to_owned()), oid))
    }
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

// A detached commit must be retained by a local branch or tag before leaving.
// A remote-tracking ref can disappear on a later fetch, so it is not retention.
fn reachable(repo: &Repository, oid: Oid, include_remote: bool) -> HostResult<bool> {
    let patterns = if include_remote {
        &["refs/heads/*", "refs/tags/*", "refs/remotes/*"][..]
    } else {
        &["refs/heads/*", "refs/tags/*"][..]
    };
    let mut count = 0;
    for pattern in patterns {
        for item in repo.references_glob(pattern).map_err(git_error)? {
            let item = item.map_err(git_error)?;
            count += 1;
            if count > 8192 {
                return Err(HostError::state("Too many Git refs to verify checkout"));
            }
            if let Ok(commit) = item.peel_to_commit() {
                if commit.id() == oid
                    || repo
                        .graph_descendant_of(commit.id(), oid)
                        .map_err(git_error)?
                {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn state(repo: &Repository, workspace: &Workspace, workspaces: &[Workspace]) -> HostResult<Value> {
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(unavailable());
    }
    let registered = workspace.branch.as_deref().ok_or_else(unavailable)?;
    branches::valid_name(registered)?;
    let (actual, oid) = head(repo)?;
    if actual.as_deref().is_some_and(|branch| branch != registered) {
        return Err(HostError::state(
            "Registered branch differs from Git HEAD. Refresh the workspace.",
        ));
    }
    let registered_oid = repo
        .find_branch(registered, BranchType::Local)
        .map_err(git_error)?
        .get()
        .peel_to_commit()
        .map_err(git_error)?
        .id();
    let detached = actual.is_none();
    let available = !detached
        || (!branches::checked_out_branches(repo)?.contains(registered)
            && !workspaces.iter().any(|item| {
                item.id != workspace.id
                    && item.status == WorkspaceStatus::Active
                    && item.archived_at.is_none()
                    && item.branch.as_deref() == Some(registered)
            }));
    let retained = !detached || reachable(repo, oid, false)?;
    Ok(json!({
        "workspaceId":workspace.id, "projectId":workspace.project_id, "instanceId":workspace.instance_id,
        "registeredBranch":registered,"registeredOid":registered_oid.to_string(),
        "headOid":oid.to_string(),"detached":detached,"clean":clean(repo)?,
        "retained":retained,"branchAvailable":available,
    }))
}

struct Observed {
    root: PathBuf,
    state: Value,
}
async fn inspect(store: &RuntimeStore, payload: &Value) -> HostResult<Observed> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let workspaces = store
        .list_workspaces(&workspace.project_id)
        .await
        .map_err(|_| unavailable())?;
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Detached checkout state", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let root = root.canonical_path().to_owned();
        let repo = open_mobile_git_repository(&root)?;
        Ok(Observed {
            state: state(&repo, &workspace, &workspaces)?,
            root,
        })
    })
    .await
}

fn checkout_plan(
    repo: &Repository,
    observed: &Value,
    payload: &Value,
) -> HostResult<(Vec<String>, Oid, bool)> {
    if payload["confirmed"] != true
        || payload["observed"] != *observed
        || observed["clean"] != true
        || observed["retained"] != true
    {
        return Err(HostError::state("Review the current clean checkout; save any detached commits to a local branch or tag first."));
    }
    let oid = branches::exact_oid(&require_string_key(payload, "targetOid")?)?;
    let branch = observed["registeredBranch"]
        .as_str()
        .ok_or_else(unavailable)?;
    let actual = branches::exact_oid(observed["headOid"].as_str().ok_or_else(unavailable)?)?;
    let action = require_string_key(payload, "action")?;
    let mut args = vec!["checkout".into(), "--no-overwrite-ignore".into()];
    let detached = match action.as_str() {
        "detach" => {
            if !reachable(repo, oid, true)? {
                return Err(HostError::state(
                    "Commit is no longer reachable from a branch or tag",
                ));
            }
            args.extend(["--detach".into(), oid.to_string()]);
            true
        }
        "restore" => {
            if observed["detached"] != true
                || observed["branchAvailable"] != true
                || observed["registeredOid"].as_str() != Some(oid.to_string().as_str())
            {
                return Err(unavailable());
            }
            branches::valid_name(branch)?;
            args.push(branch.to_owned());
            // A trailing -- disambiguates branch names from paths.
            args.push("--".into());
            false
        }
        _ => return Err(HostError::format("Unknown checkout action")),
    };
    // HEAD and the index are both checked by the immediately preceding review.
    // A safe checkout refuses an ignored-file collision rather than overwriting.
    if head(repo)?.1 != actual || !clean(repo)? {
        return Err(unavailable());
    }
    Ok((args, oid, detached))
}

pub(super) async fn handle(
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    let observed = inspect(store, payload).await?;
    if operation == MobileWorkspaceFileOperation::WorkspaceGitCheckoutState {
        return Ok(observed.state);
    }
    if payload["action"] == "save" {
        if payload["confirmed"] != true
            || payload["observed"] != observed.state
            || observed.state["detached"] != true
            || observed.state["clean"] != true
        {
            return Err(unavailable());
        }
        let name = require_string_key(payload, "newBranch")?;
        branches::valid_name(&name)?;
        let oid = branches::exact_oid(&require_string_key(payload, "targetOid")?)?;
        if observed.state["headOid"] != oid.to_string() {
            return Err(unavailable());
        }
        let project = observed.state["projectId"]
            .as_str()
            .ok_or_else(unavailable)?;
        let workspaces = store
            .list_workspaces(project)
            .await
            .map_err(|_| unavailable())?;
        if workspaces.iter().any(|item| {
            item.branch.as_deref() == Some(name.as_str())
                || item.source_branch.as_deref() == Some(name.as_str())
        }) {
            return Err(HostError::state(
                "Branch is reserved by a registered workspace",
            ));
        }
        let fresh = inspect(store, payload).await?;
        if fresh.root != observed.root || fresh.state != observed.state {
            return Err(unavailable());
        }
        let root = observed.root.clone();
        let branch = name.clone();
        spawn_blocking_workspace("Save detached commit", move || {
            let repo = open_mobile_git_repository(&root)?;
            if head(&repo)? != (None, oid) || !clean(&repo)? {
                return Err(unavailable());
            }
            let commit = repo.find_commit(oid).map_err(git_error)?;
            // force=false is an atomic create; never replaces an existing ref.
            repo.branch(&branch, &commit, false).map_err(git_error)?;
            if repo
                .find_branch(&branch, BranchType::Local)
                .map_err(git_error)?
                .get()
                .target()
                != Some(oid)
            {
                return Err(unavailable());
            }
            Ok(())
        })
        .await?;
        let after = inspect(store, payload).await?;
        let mut expected = observed.state.clone();
        expected["retained"] = json!(true);
        if after.root != observed.root || after.state != expected {
            return Err(unavailable());
        }
        return Ok(
            json!({"action":"save","observed":observed.state,"state":after.state,"newBranch":name}),
        );
    }
    let root = observed.root.clone();
    let before = observed.state.clone();
    let request = payload.clone();
    let (args, oid, detached) = spawn_blocking_workspace("Reviewed checkout", move || {
        let repo = open_mobile_git_repository(&root)?;
        checkout_plan(&repo, &before, &request)
    })
    .await?;
    let fresh = inspect(store, payload).await?;
    if fresh.root != observed.root || fresh.state != observed.state {
        return Err(unavailable());
    }
    run(
        &observed.root,
        args,
        if detached {
            "Checkout commit"
        } else {
            "Restore registered branch"
        },
    )
    .await?;
    let after = inspect(store, payload).await?;
    if after.root != observed.root
        || [
            "workspaceId",
            "projectId",
            "instanceId",
            "registeredBranch",
            "registeredOid",
        ]
        .iter()
        .any(|key| after.state[*key] != observed.state[*key])
        || after.state["headOid"] != oid.to_string()
        || after.state["detached"] != detached
        || after.state["clean"] != true
    {
        return Err(HostError::state(
            "Checkout result not confirmed. Refresh before retrying.",
        ));
    }
    Ok(json!({"action":payload["action"],"observed":observed.state,"state":after.state}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::{Project, ProjectKind, WorkspaceKind, LOCAL_HOST_ID};
    use std::{path::Path, process::Command};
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
    async fn reviewed_detach_restore_preserves_workspace_and_refuses_unsaved_commits() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "--initial-branch=main"]);
        git(&root, &["config", "user.name", "Fixture"]);
        git(&root, &["config", "user.email", "fixture@example.invalid"]);
        std::fs::write(root.join("tracked.txt"), "old").unwrap();
        git(&root, &["add", "tracked.txt"]);
        git(&root, &["commit", "-m", "old"]);
        let old = git(&root, &["rev-parse", "HEAD"]);
        std::fs::write(root.join("tracked.txt"), "new").unwrap();
        git(&root, &["commit", "-am", "new"]);
        let tip = git(&root, &["rev-parse", "HEAD"]);
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "p".into(),
                name: "Project".into(),
                repo_path: root.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        let workspace = Workspace {
            id: "ws".into(),
            instance_id: "instance".into(),
            host_id: LOCAL_HOST_ID.into(),
            project_id: "p".into(),
            name: "Workspace".into(),
            branch: Some("main".into()),
            path: root.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Main,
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
        };
        store.upsert_workspace(workspace.clone()).await.unwrap();
        let request = json!({"workspaceId":"ws"});
        let initial = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutState,
            &request,
        )
        .await
        .unwrap();
        assert_eq!(initial["headOid"], tip);
        let mut detach = json!({"workspaceId":"ws","observed":initial,"action":"detach","targetOid":old,"confirmed":true});
        std::fs::write(root.join("unsaved.txt"), "dirty").unwrap();
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply,
            &detach
        )
        .await
        .is_err());
        std::fs::remove_file(root.join("unsaved.txt")).unwrap();
        detach["confirmed"] = json!(false);
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply,
            &detach
        )
        .await
        .is_err());
        detach["confirmed"] = json!(true);
        let detached = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply,
            &detach,
        )
        .await
        .unwrap()["state"]
            .clone();
        assert_eq!(detached["detached"], true);
        assert_eq!(detached["headOid"], old);
        assert_eq!(
            std::fs::read_to_string(root.join("tracked.txt")).unwrap(),
            "old"
        );
        assert_eq!(git(&root, &["rev-parse", "refs/heads/main"]), tip);
        assert_eq!(
            store.find_workspace("ws").await.unwrap().unwrap().branch,
            workspace.branch
        );
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply,
            &detach
        )
        .await
        .is_err());
        git(&root, &["commit", "--allow-empty", "-m", "detached work"]);
        let unsaved = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutState,
            &request,
        )
        .await
        .unwrap();
        assert_eq!(unsaved["retained"], false);
        let mut restore = json!({"workspaceId":"ws","observed":unsaved,"action":"restore","targetOid":tip,"confirmed":true});
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply,
            &restore
        )
        .await
        .is_err());
        let saved_oid = unsaved["headOid"].as_str().unwrap();
        let mut save = json!({"workspaceId":"ws","observed":unsaved,"action":"save","targetOid":saved_oid,
            "newBranch":"main","confirmed":true});
        assert!(handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply,
            &save
        )
        .await
        .is_err());
        save["newBranch"] = json!("saved-detached");
        let saved = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply,
            &save,
        )
        .await
        .unwrap();
        assert_eq!(saved["state"]["retained"], true);
        assert_eq!(
            git(&root, &["rev-parse", "refs/heads/saved-detached"]),
            saved_oid
        );
        restore["observed"] = saved["state"].clone();
        let restored = handle(
            &store,
            MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply,
            &restore,
        )
        .await
        .unwrap()["state"]
            .clone();
        assert_eq!(restored["detached"], false);
        assert_eq!(restored["headOid"], tip);
        assert_eq!(git(&root, &["symbolic-ref", "--short", "HEAD"]), "main");
        assert_eq!(
            std::fs::read_to_string(root.join("tracked.txt")).unwrap(),
            "new"
        );
        assert_eq!(
            store
                .find_workspace("ws")
                .await
                .unwrap()
                .unwrap()
                .instance_id,
            workspace.instance_id
        );
    }
}
