//! Authenticated mobile remote synchronization. Never expose raw Git process
//! output (remote URLs may contain credentials) or accept executable arguments.
use alera_core::git::{git_sync_state, verify_git_sync_state, git_sync_fetch_args,
    git_sync_push_args, git_sync_pull_args, git_sync_upstream_args, GitSyncState, GitSyncTarget};
use alera_core::runtime::{RuntimeStore, Workspace, WorkspaceStatus};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::sync::Mutex;

use super::{HostError, HostResult, MobileWorkspaceFileOperation,
    workspace_for_mobile_file_request, known_workspace_paths,
    open_validated_mobile_workspace_root, spawn_blocking_workspace, require_string_key};

static SYNC_LOCK: Mutex<()> = Mutex::const_new(());
const COMMAND_TIMEOUT: Duration = Duration::from_secs(90);

fn git_error(error: alera_core::git::GitError) -> HostError {
    // libgit2 configuration errors may include remote URLs. Return the
    // explicitly authored validation errors, not third-party diagnostics.
    match error.kind {
        alera_core::git::GitErrorKind::Conflict | alera_core::git::GitErrorKind::RemoteNotFound => HostError::state(error.context),
        _ => HostError::state("Could not inspect or validate Git synchronization state."),
    }
}

async fn root_for(store: &RuntimeStore, workspace: &Workspace) -> HostResult<PathBuf> {
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace to synchronize."));
    }
    let path = workspace.path.clone();
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Git sync workspace validation", move || {
        let root = open_validated_mobile_workspace_root(&path, roots)?;
        super::open_mobile_git_repository(root.canonical_path())?;
        Ok(root.canonical_path().to_path_buf())
    }).await
}

async fn ensure_workspace(store: &RuntimeStore, workspace: &Workspace) -> HostResult<()> {
    let current = store.find_workspace(&workspace.id).await
        .map_err(|_|HostError::state("Could not revalidate the workspace"))?
        .ok_or_else(||HostError::state("Workspace was removed"))?;
    if current.path != workspace.path || current.project_id != workspace.project_id
        || current.status != WorkspaceStatus::Active || current.archived_at.is_some() {
        return Err(HostError::state("Workspace changed; refresh before synchronizing"));
    }
    Ok(())
}

async fn state(root: &Path) -> HostResult<GitSyncState> {
    let root = root.to_owned();
    spawn_blocking_workspace("Git synchronization state", move || git_sync_state(&root).map_err(git_error)).await
}

#[derive(Clone)]
struct Observed {
    branch: Option<String>,
    head: Option<String>,
    upstream: Option<GitSyncTarget>,
}

fn nullable_string(value: &Value, key: &str) -> HostResult<Option<String>> {
    match value.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.is_empty() && s.len() <= 1024 => Ok(Some(s.clone())),
        _ => Err(HostError::format(format!("Exact {key} is required"))),
    }
}

fn observed(payload: &Value) -> HostResult<Observed> {
    let remote = nullable_string(payload,"expectedRemote")?;
    let branch = nullable_string(payload,"expectedRemoteBranch")?;
    let upstream = match (remote,branch) {
        (Some(remote),Some(branch)) => Some(GitSyncTarget { remote, branch }),
        (None,None) => None,
        _ => return Err(HostError::format("Incomplete expected upstream")),
    };
    Ok(Observed { branch:nullable_string(payload,"expectedBranch")?,
        head:nullable_string(payload,"expectedHeadOid")?, upstream })
}

async fn verified(root: &Path, expected: &Observed) -> HostResult<GitSyncState> {
    let root = root.to_owned();
    let expected = expected.clone();
    spawn_blocking_workspace("Git synchronization preflight", move || {
        verify_git_sync_state(&root,expected.branch.as_deref(),expected.head.as_deref(),expected.upstream.as_ref())
            .map_err(git_error)
    }).await
}

pub(super) async fn run(root: &Path, args: Vec<String>, label: &'static str) -> HostResult<()> {
    let mut command = alera_core::child_process::windowless_async_command("git");
    command.args(args).current_dir(root).stdin(Stdio::null()).stdout(Stdio::null())
        .stderr(Stdio::null()).env("GIT_TERMINAL_PROMPT","0").kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().map_err(|_|HostError::state("Could not start the Host Git executable"))?;
    match tokio::time::timeout(COMMAND_TIMEOUT,child.wait()).await {
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(_) => Err(HostError::state(format!("{label} failed. Check Git history, remote configuration, and Host credentials."))),
        Err(_) => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            Err(HostError::timeout(format!("{label} timed out. Refresh Git state before retrying.")))
        }
    }
}

fn response(workspace: &Workspace, state: GitSyncState, action: Option<&str>) -> HostResult<Value> {
    let mut result = serde_json::to_value(state).map_err(|_|HostError::state("Git state serialization failed"))?;
    result["workspaceId"] = json!(workspace.id);
    if let Some(action) = action { result["action"] = json!(action); }
    Ok(result)
}

pub(super) async fn handle(store: &RuntimeStore, operation: MobileWorkspaceFileOperation, payload: &Value) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store,payload).await?;
    let root = root_for(store,&workspace).await?;
    if operation == MobileWorkspaceFileOperation::WorkspaceGitSyncState {
        return response(&workspace,state(&root).await?,None);
    }
    // This serializes mobile network operations. Do not hold the runtime
    // mutation queue while waiting for a network credential helper.
    let _guard = SYNC_LOCK.try_lock().map_err(|_|HostError::state("A Git synchronization is already in progress"))?;
    let expected = observed(payload)?;
    let action = require_string_key(payload,"action")?;
    let remote = require_string_key(payload,"remote")?;
    ensure_workspace(store,&workspace).await?;
    let current = verified(&root,&expected).await?;
    match action.as_str() {
        "fetch" => {
            run(&root,git_sync_fetch_args(&current,&remote).map_err(git_error)?,"Fetch").await?;
        }
        "pull" => {
            let target = current.upstream.as_ref().ok_or_else(||HostError::state("Set an upstream before pulling"))?;
            if remote != target.remote || current.operation_in_progress || !current.clean {
                return Err(HostError::state("Pull requires the selected upstream and a clean working tree"));
            }
            run(&root,git_sync_fetch_args(&current,&remote).map_err(git_error)?,"Fetch").await?;
            // A checkout/archive/commit during a slow fetch must not change
            // which worktree or branch receives the fast-forward.
            ensure_workspace(store,&workspace).await?;
            let checked = verified(&root,&expected).await?;
            let root_for_plan = root.clone();
            let args = spawn_blocking_workspace("Fast-forward preflight",move || {
                git_sync_pull_args(&root_for_plan,&checked).map_err(git_error)
            }).await?;
            run(&root,args,"Fast-forward pull").await?;
        }
        "push" => {
            let target = GitSyncTarget { remote, branch:require_string_key(payload,"remoteBranch")? };
            let publishing = current.upstream.is_none();
            run(&root,git_sync_push_args(&current,&target).map_err(git_error)?,"Push").await?;
            if publishing {
                // The push uses the immutable reviewed SHA, so it cannot set
                // upstream via -u. Refresh the tracking ref and only then
                // attach it to the unchanged local branch.
                ensure_workspace(store,&workspace).await?;
                let checked = verified(&root,&expected).await?;
                run(&root,git_sync_fetch_args(&checked,&target.remote).map_err(git_error)?,"Published branch fetch").await?;
                ensure_workspace(store,&workspace).await?;
                let checked = verified(&root,&expected).await?;
                let root_for_plan = root.clone();
                let args = spawn_blocking_workspace("Upstream preflight",move || {
                    git_sync_upstream_args(&root_for_plan,&checked,&target).map_err(git_error)
                }).await?;
                run(&root,args,"Published branch upstream").await?;
            }
        }
        "setUpstream" => {
            let target = GitSyncTarget { remote, branch:require_string_key(payload,"remoteBranch")? };
            let root_for_plan = root.clone();
            let args = spawn_blocking_workspace("Upstream preflight",move || {
                git_sync_upstream_args(&root_for_plan,&current,&target).map_err(git_error)
            }).await?;
            run(&root,args,"Set upstream").await?;
        }
        _ => return Err(HostError::format("Unsupported Git synchronization action")),
    }
    ensure_workspace(store,&workspace).await?;
    response(&workspace,state(&root).await?,Some(&action))
}
