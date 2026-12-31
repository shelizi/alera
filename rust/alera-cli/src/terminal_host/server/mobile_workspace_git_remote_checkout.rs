//! Checkout a reviewed remote tip without resetting a local branch.
use super::{
    known_workspace_paths,
    mobile_workspace_git_branch_remote::{configured_remotes, direct_ref, standard_tracking},
    mobile_workspace_git_branches as branches,
    mobile_workspace_git_sync::run,
    open_mobile_git_repository, open_validated_mobile_workspace_root, require_string_key,
    spawn_blocking_workspace, workspace_for_mobile_file_request, HostError, HostResult,
    MOBILE_GIT_WRITE_LOCK,
};
use alera_core::runtime::{ProjectKind, RuntimeStore, Workspace, WorkspaceKind, WorkspaceStatus};
use git2::{BranchType, ErrorCode, Oid, Repository, RepositoryState, StatusOptions};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn unavailable() -> HostError {
    HostError::state("Workspace or branch changed. Refresh before checking out.")
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}
fn active(w: &Workspace) -> bool {
    w.status == WorkspaceStatus::Active && w.archived_at.is_none()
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
fn same_workspace(a: &Workspace, b: &Workspace) -> bool {
    a.id == b.id
        && a.instance_id == b.instance_id
        && a.project_id == b.project_id
        && a.path == b.path
        && a.branch == b.branch
        && active(a)
        && active(b)
}
fn plan(
    repo: &Repository,
    workspace: &Workspace,
    workspaces: &[Workspace],
    request: &Value,
) -> HostResult<Value> {
    let (head, head_oid) = branches::current_head(repo)?;
    branches::valid_name(&head)?;
    if !active(workspace)
        || workspace.branch.as_deref() != Some(head.as_str())
        || request["workspaceId"] != workspace.id
        || request["expectedProjectId"] != workspace.project_id
        || request["expectedInstanceId"] != workspace.instance_id
        || request["expectedBranch"] != head
        || request["expectedHeadOid"] != head_oid.to_string()
    {
        return Err(unavailable());
    }
    if !clean(repo)? {
        return Err(HostError::state(
            "Remote checkout requires a clean working tree. Commit or stash changes first.",
        ));
    }
    let source = require_string_key(request, "sourceBranch")?;
    branches::valid_name(&source)?;
    let oid = branches::exact_oid(&require_string_key(request, "sourceOid")?)?;
    if direct_ref(repo, &format!("refs/remotes/{source}"))? != oid {
        return Err(unavailable());
    }
    let remote = configured_remotes(repo)?
        .into_iter()
        .filter(|remote| {
            source
                .strip_prefix(remote.as_str())
                .is_some_and(|tail| tail.starts_with('/'))
        })
        .max_by_key(|remote| remote.len())
        .ok_or_else(unavailable)?;
    let local = source[remote.len() + 1..].to_owned();
    standard_tracking(repo, &remote, &local)?;
    branches::valid_name(&local)?;
    if workspaces.iter().any(|item| {
        item.status == WorkspaceStatus::Active
            && (item.branch.as_deref() == Some(local.as_str())
                || item.source_branch.as_deref() == Some(local.as_str()))
    }) || branches::checked_out_branches(repo)?.contains(&local)
    {
        return Err(HostError::state(
            "Local branch name is reserved by a workspace.",
        ));
    }
    match repo.find_branch(&local, BranchType::Local) {
        Ok(_) => {
            return Err(HostError::state(
                "A local branch already exists. Switch to it separately.",
            ))
        }
        Err(error) if error.code() == ErrorCode::NotFound => {}
        Err(error) => return Err(git_error(error)),
    }
    Ok(
        json!({"workspaceId":workspace.id,"expectedProjectId":workspace.project_id,
        "expectedInstanceId":workspace.instance_id,"expectedBranch":head,
        "expectedHeadOid":head_oid.to_string(),"sourceBranch":source,"sourceOid":oid.to_string(),
        "remote":remote,"localBranch":local}),
    )
}
struct Reviewed {
    workspace: Workspace,
    root: PathBuf,
    plan: Value,
}
async fn inspect(store: &RuntimeStore, request: &Value) -> HostResult<Reviewed> {
    let workspace = workspace_for_mobile_file_request(store, request).await?;
    let project = store
        .find_project(&workspace.project_id)
        .await
        .map_err(|_| unavailable())?
        .filter(|p| p.kind == ProjectKind::GitRepository)
        .ok_or_else(unavailable)?;
    let workspaces = store
        .list_workspaces(&workspace.project_id)
        .await
        .map_err(|_| unavailable())?;
    let roots = known_workspace_paths(store).await?;
    let request = request.clone();
    spawn_blocking_workspace("Remote checkout review", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?
            .canonical_path()
            .to_owned();
        let repo = open_mobile_git_repository(&root)?;
        let project_repo = Repository::open(&project.repo_path).map_err(git_error)?;
        if dunce::canonicalize(repo.commondir()).map_err(|_| unavailable())?
            != dunce::canonicalize(project_repo.commondir()).map_err(|_| unavailable())?
        {
            return Err(unavailable());
        }
        let plan = plan(&repo, &workspace, &workspaces, &request)?;
        Ok(Reviewed {
            workspace,
            root,
            plan,
        })
    })
    .await
}
pub(super) async fn review(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    Ok(inspect(store, payload).await?.plan)
}
// Roll back only the exact, clean new checkout; never delete an ambiguous ref.
async fn rollback(root: &Path, previous: &str, previous_oid: Oid, local: &str, oid: Oid) -> bool {
    let (p, prev, name) = (root.to_owned(), previous.to_owned(), local.to_owned());
    let safe = spawn_blocking_workspace("Remote checkout rollback review", move || {
        let repo = open_mobile_git_repository(&p)?;
        Ok(branches::current_head(&repo)? == (name, oid)
            && clean(&repo)?
            && direct_ref(&repo, &format!("refs/heads/{prev}"))? == previous_oid)
    })
    .await
    .unwrap_or(false);
    if !safe {
        return false;
    }
    if run(
        root,
        vec![
            "checkout".into(),
            "--no-overwrite-ignore".into(),
            "--no-guess".into(),
            previous.into(),
            "--".into(),
        ],
        "Restore previous checkout",
    )
    .await
    .is_err()
    {
        return false;
    }
    let (p, prev) = (root.to_owned(), previous.to_owned());
    spawn_blocking_workspace("Verify restored checkout", move || {
        let repo = open_mobile_git_repository(&p)?;
        Ok(branches::current_head(&repo)? == (prev, previous_oid))
    })
    .await
    .unwrap_or(false)
}
pub(in crate::terminal_host::server) async fn apply(
    store: &RuntimeStore,
    payload: &Value,
) -> HostResult<(Workspace, Value)> {
    let _guard = MOBILE_GIT_WRITE_LOCK.try_lock().map_err(|_| {
        HostError::state("Another mobile Git operation is in progress; refresh before retrying")
    })?;
    if payload["confirmed"] != true || !payload["plan"].is_object() {
        return Err(HostError::format("Review and confirm remote checkout."));
    }
    let reviewed = inspect(store, &payload["plan"]).await?;
    if reviewed.plan != payload["plan"] {
        return Err(unavailable());
    }
    let Reviewed {
        workspace,
        root,
        plan,
    } = reviewed;
    let previous = require_string_key(&plan, "expectedBranch")?;
    let previous_oid = branches::exact_oid(&require_string_key(&plan, "expectedHeadOid")?)?;
    let local = require_string_key(&plan, "localBranch")?;
    let source = require_string_key(&plan, "sourceBranch")?;
    let remote = require_string_key(&plan, "remote")?;
    let oid = branches::exact_oid(&require_string_key(&plan, "sourceOid")?)?;
    let current = store
        .find_workspace(&workspace.id)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    if !same_workspace(&current, &workspace) {
        return Err(unavailable());
    }
    // Git creates a fresh branch at the immutable OID and refuses collisions.
    run(
        &root,
        vec![
            "checkout".into(),
            "--no-overwrite-ignore".into(),
            "--no-guess".into(),
            "--no-track".into(),
            "-b".into(),
            local.clone(),
            oid.to_string(),
            "--".into(),
        ],
        "Remote checkout",
    )
    .await?;
    let configured = spawn_blocking_workspace("Configure reviewed upstream", {
        let root = root.clone();
        let local = local.clone();
        let source = source.clone();
        let remote = remote.clone();
        move || {
            let repo = open_mobile_git_repository(&root)?;
            if branches::current_head(&repo)? != (local.clone(), oid)
                || !clean(&repo)?
                || direct_ref(&repo, &format!("refs/remotes/{source}"))? != oid
            {
                return Err(unavailable());
            }
            standard_tracking(&repo, &remote, &local)?;
            let mut branch = repo
                .find_branch(&local, BranchType::Local)
                .map_err(git_error)?;
            branch.set_upstream(Some(&source)).map_err(git_error)?;
            let upstream = branch.upstream().map_err(git_error)?;
            if upstream.name().map_err(git_error)? != Some(source.as_str())
                || upstream.get().target() != Some(oid)
                || branches::current_head(&repo)? != (local, oid)
            {
                return Err(unavailable());
            }
            Ok(())
        }
    })
    .await;
    if configured.is_err() {
        let restored = rollback(&root, &previous, previous_oid, &local, oid).await;
        return Err(HostError::state(if restored {
            "Tracking not confirmed. Previous checkout restored; new local branch may remain. Refresh."
        } else {
            "Checkout not confirmed. Inspect Git and workspace registration before retrying."
        }));
    }
    let saved: HostResult<Workspace> = async {
        let mut latest = store
            .find_workspace(&workspace.id)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?;
        if !same_workspace(&latest, &workspace) {
            return Err(unavailable());
        }
        latest.branch = Some(local.clone());
        latest.source_branch = None;
        latest.reuses_existing_branch = latest.kind != WorkspaceKind::Main;
        latest.updated_at = chrono::Utc::now();
        let saved = store
            .upsert_workspace(latest)
            .await
            .map_err(|_| unavailable())?;
        if saved.branch.as_deref() != Some(local.as_str())
            || saved.instance_id != workspace.instance_id
            || saved.project_id != workspace.project_id
            || saved.path != workspace.path
            || !active(&saved)
        {
            return Err(unavailable());
        }
        Ok(saved)
    }
    .await;
    match saved {
        Ok(saved) => Ok((
            saved,
            json!({"plan":plan,"headOid":oid.to_string(),"upstream":source}),
        )),
        Err(_) => {
            let original = store
                .find_workspace(&workspace.id)
                .await
                .ok()
                .flatten()
                .is_some_and(|current| same_workspace(&current, &workspace));
            let restored = original && rollback(&root, &previous, previous_oid, &local, oid).await;
            Err(HostError::state(if restored {
                "Workspace update failed. Previous checkout restored; new local branch remains. Refresh."
            } else {
                "Workspace update not confirmed. Inspect Git and workspace registration before retrying."
            }))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::{Project, LOCAL_HOST_ID};
    use std::fs;
    #[allow(clippy::disallowed_methods)]
    fn git(root: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?}: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }
    #[tokio::test]
    async fn remote_checkout_updates_exact_tracking_and_registry() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let linked = dir.path().join("linked");
        fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-b", "main"]);
        git(&repo, &["config", "core.autocrlf", "false"]);
        git(&repo, &["config", "user.name", "Test"]);
        git(&repo, &["config", "user.email", "test@example.invalid"]);
        fs::write(repo.join("file.txt"), "base\n").unwrap();
        fs::write(repo.join(".gitignore"), "ignored.txt\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "base"]);
        let base = git(&repo, &["rev-parse", "HEAD"]);
        git(&repo, &["checkout", "-b", "fixture"]);
        fs::write(repo.join("file.txt"), "remote\n").unwrap();
        fs::write(repo.join("ignored.txt"), "tracked remote\n").unwrap();
        git(&repo, &["add", "file.txt"]);
        git(&repo, &["add", "-f", "ignored.txt"]);
        git(&repo, &["commit", "-m", "remote"]);
        let target = git(&repo, &["rev-parse", "HEAD"]);
        git(&repo, &["checkout", "main"]);
        git(
            &repo,
            &[
                "remote",
                "add",
                "origin",
                "https://example.invalid/test.git",
            ],
        );
        git(&repo, &["update-ref", "refs/remotes/origin/topic", &target]);
        git(
            &repo,
            &[
                "worktree",
                "add",
                "-b",
                "current",
                linked.to_str().unwrap(),
                "main",
            ],
        );
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "p".into(),
                name: "Test".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        let ws = store
            .upsert_workspace(Workspace {
                id: "ws".into(),
                instance_id: "instance".into(),
                host_id: LOCAL_HOST_ID.into(),
                project_id: "p".into(),
                name: "Workspace".into(),
                branch: Some("current".into()),
                path: linked.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Linked,
                status: WorkspaceStatus::Active,
                source_branch: Some("main".into()),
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
        let request = json!({"workspaceId":"ws","expectedProjectId":"p","expectedInstanceId":"instance","expectedBranch":"current","expectedHeadOid":base,"sourceBranch":"origin/topic","sourceOid":target});
        let reviewed = review(&store, &request).await.unwrap();
        assert_eq!(reviewed["localBranch"], "topic");
        let payload = json!({"confirmed":true,"plan":reviewed});
        fs::write(linked.join("file.txt"), "dirty").unwrap();
        assert!(review(&store, &request).await.is_err());
        assert!(apply(&store, &payload).await.is_err());
        git(&linked, &["restore", "--worktree", "--", "file.txt"]);
        assert_eq!(git(&linked, &["status", "--porcelain"]), "");
        assert_eq!(review(&store, &request).await.unwrap(), reviewed);
        git(&repo, &["update-ref", "refs/remotes/origin/topic", &base]);
        assert!(apply(&store, &payload).await.is_err());
        git(&repo, &["update-ref", "refs/remotes/origin/topic", &target]);
        git(&repo, &["branch", "topic", "main"]);
        assert!(review(&store, &request).await.is_err());
        git(&repo, &["branch", "-d", "topic"]);
        fs::write(linked.join("ignored.txt"), "preserve me").unwrap();
        assert_eq!(review(&store, &request).await.unwrap(), reviewed);
        assert!(apply(&store, &payload).await.is_err());
        assert_eq!(
            fs::read_to_string(linked.join("ignored.txt")).unwrap(),
            "preserve me"
        );
        assert_eq!(git(&linked, &["branch", "--show-current"]), "current");
        fs::remove_file(linked.join("ignored.txt")).unwrap();
        assert_eq!(git(&linked, &["status", "--porcelain"]), "");
        let (saved, receipt) = apply(&store, &payload).await.unwrap();
        assert_eq!(saved.id, ws.id);
        assert_eq!(saved.instance_id, ws.instance_id);
        assert_eq!(saved.branch.as_deref(), Some("topic"));
        assert!(saved.reuses_existing_branch);
        assert_eq!(receipt["headOid"], target);
        assert_eq!(git(&linked, &["rev-parse", "HEAD"]), target);
        assert_eq!(
            git(&linked, &["rev-parse", "--abbrev-ref", "@{upstream}"]),
            "origin/topic"
        );
        assert_eq!(
            fs::read_to_string(linked.join("file.txt")).unwrap(),
            "remote\n"
        );
        assert_eq!(
            store
                .find_workspace("ws")
                .await
                .unwrap()
                .unwrap()
                .branch
                .as_deref(),
            Some("topic")
        );
        assert_eq!(git(&repo, &["branch", "--show-current"]), "main");
        assert!(apply(&store, &payload).await.is_err());
    }
}
