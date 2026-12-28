//! Removal lifecycle for a managed workspace: validating ownership, removing
//! the Git worktree, deleting its branch, and dropping the runtime row.

use alera_core::git::{self as core_git, GitErrorKind};
use alera_core::runtime::{
    AutomationState, AutomationTarget, Project, RuntimeStore, Workspace, WorkspaceKind,
    LOCAL_HOST_ID,
};
use anyhow::{anyhow, bail, Context, Result};

use super::managed_workspace_storage::validate_workspace_storage_ownership;
use super::{path_equals, ManagedWorkspaceRemoveRequest};

/// Folders Git already gave up but could not delete completely, for example
/// because a program still used a file. The user confirmed their removal and
/// Git no longer knows them, so only this list lets a retry finish the job.
static LEFTOVER_FOLDERS: std::sync::Mutex<Vec<(String, String)>> =
    std::sync::Mutex::new(Vec::new());
const LEFTOVER_ATTEMPTS: u32 = 10;
const LEFTOVER_PAUSE: std::time::Duration = std::time::Duration::from_millis(200);

fn is_leftover(workspace: &Workspace) -> bool {
    LEFTOVER_FOLDERS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .any(|(id, path)| *id == workspace.id && *path == workspace.path)
}

fn set_leftover(id: &str, path: &str, leftover: bool) {
    let mut folders = LEFTOVER_FOLDERS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    folders.retain(|(known, _)| known != id);
    if leftover {
        folders.push((id.to_owned(), path.to_owned()));
    }
}

/// Finish what Git started. A program that just ended may hold its files a
/// moment longer. Links inside the folder are removed, never followed.
fn delete_leftover_folder(id: &str, path: &str) -> Result<()> {
    set_leftover(id, path, true);
    let mut attempt = 1;
    loop {
        match std::fs::remove_dir_all(path) {
            Ok(()) => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) if attempt < LEFTOVER_ATTEMPTS => {
                attempt += 1;
                std::thread::sleep(LEFTOVER_PAUSE);
            }
            Err(error) => {
                bail!("Another program still uses the worktree folder. Close it and remove the worktree again: {error}");
            }
        }
    }
    set_leftover(id, path, false);
    Ok(())
}
struct ManagedWorkspaceRemoval {
    workspace: Workspace,
    project: Project,
    branch_to_delete: Option<String>,
}

pub async fn remove_managed_workspace(
    store: &RuntimeStore,
    request: ManagedWorkspaceRemoveRequest,
) -> Result<Workspace> {
    let removal = managed_workspace_removal(store, &request).await?;
    let workspace = removal.workspace;
    let project = removal.project;
    let branch_to_delete = removal.branch_to_delete;
    let clean_only = request.expected_clean_path.is_some();
    // libgit2 recursively removes files synchronously. Keep that work off
    // Tokio's async workers so unrelated Host I/O can continue under load.
    let checkout_path = workspace.path.clone();
    let workspace_id = workspace.id.clone();
    let leftover = is_leftover(&workspace);
    tokio::task::spawn_blocking(move || -> Result<()> {
        if clean_only {
            // Git rechecks cleanliness and locks after target-session shutdown.
            // Never fall back to force prune or delete the branch.
            if filesystem_entry_is_missing(&checkout_path)?
                && !core_git::list_worktrees(&project.repo_path)?
                    .iter()
                    .any(|entry| path_equals(&entry.path, &checkout_path))
            {
                return Ok(());
            }
            if leftover {
                return delete_leftover_folder(&workspace_id, &checkout_path);
            }
            if let Err(error) = run_git_checked(
                &project.repo_path,
                &["worktree", "remove", "--", &checkout_path],
            ) {
                if !given_up_by_git(&project.repo_path, &checkout_path)? {
                    return Err(error);
                }
                delete_leftover_folder(&workspace_id, &checkout_path)?;
            }
            return Ok(());
        }
        let removed = if leftover {
            Ok(delete_leftover_folder(&workspace_id, &checkout_path)?)
        } else {
            core_git::remove_worktree(&project.repo_path, &checkout_path, true)
        };
        match removed {
            Ok(()) => {}
            Err(error)
                if error.kind != GitErrorKind::WorktreeNotFound
                    && given_up_by_git(&project.repo_path, &checkout_path)? =>
            {
                delete_leftover_folder(&workspace_id, &checkout_path)?;
            }
            Err(error)
                if error.kind == GitErrorKind::WorktreeNotFound
                    && filesystem_entry_is_missing(&checkout_path)? => {}
            Err(error) => return Err(error).context("git worktree remove failed"),
        }
        if let Some(branch) = branch_to_delete {
            match core_git::delete_branch(&project.repo_path, &branch, true) {
                Ok(()) => {}
                Err(error) if error.kind == GitErrorKind::BranchNotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("git branch -D {branch} failed"));
                }
            }
        }
        Ok(())
    })
    .await
    .context("Worktree filesystem cleanup worker failed")??;
    store.remove_workspace(&workspace.id, true).await?;
    Ok(workspace)
}

/// Whether a failed removal left a folder that Git no longer lists.
fn given_up_by_git(repo_path: &str, path: &str) -> Result<bool> {
    Ok(!filesystem_entry_is_missing(path)?
        && !core_git::list_worktrees(repo_path)?
            .iter()
            .any(|entry| path_equals(&entry.path, path)))
}

pub async fn workspace_has_active_automation_owner(
    store: &RuntimeStore,
    workspace_id: &str,
) -> Result<bool> {
    let definitions = store.list_automations(false).await?;
    if definitions.iter().any(|automation| {
        automation.state == AutomationState::Active
            && match &automation.target {
                AutomationTarget::ExistingTab {
                    workspace_id: target,
                    ..
                }
                | AutomationTarget::FreshTab {
                    workspace_id: target,
                    ..
                } => target == workspace_id,
                AutomationTarget::ManagedWorkspace {
                    source_workspace_id,
                    ..
                } => source_workspace_id == workspace_id,
            }
    }) {
        return Ok(true);
    }
    Ok(store
        .list_active_automation_runs()
        .await?
        .iter()
        .any(|run| {
            run.workspace_id.as_deref() == Some(workspace_id)
                || run
                    .target_identity
                    .as_ref()
                    .and_then(|identity| identity.workspace_id.as_deref())
                    == Some(workspace_id)
        }))
}

pub async fn validate_managed_workspace_removal(
    store: &RuntimeStore,
    request: &ManagedWorkspaceRemoveRequest,
) -> Result<()> {
    #[cfg(test)]
    super::managed_workspace_removal_test_gate::wait_if_installed(&request.id).await;
    managed_workspace_removal(store, request).await.map(drop)
}

async fn managed_workspace_removal(
    store: &RuntimeStore,
    request: &ManagedWorkspaceRemoveRequest,
) -> Result<ManagedWorkspaceRemoval> {
    let workspace = store
        .find_workspace(&request.id)
        .await?
        .ok_or_else(|| anyhow!("Workspace not found: {}", request.id))?;
    if workspace.kind == WorkspaceKind::Main {
        bail!("The main workspace cannot be removed");
    }
    if workspace.host_id != LOCAL_HOST_ID {
        bail!("Workspace is not owned by the local host");
    }
    if let Some(expected) = request.expected_clean_path.as_deref() {
        if !std::path::Path::new(expected).is_absolute() || !path_equals(expected, &workspace.path)
        {
            bail!("Workspace path changed since confirmation; refresh before removing");
        }
        if request.delete_branch != Some(false) || request.allow_external_worktree_removal {
            bail!("Clean Worktree removal requires managed storage and keeping its branch");
        }
    }
    let project = store
        .find_project(&workspace.project_id)
        .await?
        .ok_or_else(|| anyhow!("Project not found: {}", workspace.project_id))?;
    let should_delete_branch = request
        .delete_branch
        .unwrap_or(!workspace.reuses_existing_branch);
    let branch_to_delete = if should_delete_branch {
        Some(
            workspace
                .branch
                .as_deref()
                .filter(|branch| !branch.is_empty())
                .ok_or_else(|| anyhow!("Workspace Branch Is Required"))?
                .to_string(),
        )
    } else {
        None
    };
    validate_workspace_storage_ownership(
        store,
        &workspace,
        &project,
        request.allow_external_worktree_removal,
    )
    .await?;
    if workspace_has_active_automation_owner(store, &workspace.id).await? {
        bail!("Workspace is owned by an active automation");
    }
    if !filesystem_entry_is_missing(&workspace.path)? {
        let target = dunce::canonicalize(&workspace.path)?;
        for location in [std::env::current_exe(), std::env::current_dir()] {
            if let Ok(path) = location.and_then(dunce::canonicalize) {
                if path.starts_with(&target) {
                    bail!("Worktree contains the running Runtime Host or its working directory");
                }
            }
        }
        if is_leftover(&workspace) {
            return Ok(ManagedWorkspaceRemoval {
                workspace,
                project,
                branch_to_delete,
            });
        }
        let registered = core_git::list_worktrees(&project.repo_path)?
            .into_iter()
            .find(|entry| path_equals(&entry.path, &workspace.path))
            .ok_or_else(|| anyhow!("Workspace path is not a registered Git worktree"))?;
        if let Some(expected_branch) = workspace.branch.as_deref() {
            if registered.branch != expected_branch {
                bail!(
                    "Workspace branch does not match registered worktree: expected {expected_branch}, found {}",
                    registered.branch
                );
            }
        }
    }
    if request.expected_clean_path.is_some() && !filesystem_entry_is_missing(&workspace.path)? {
        let directory = workspace.path.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            let status = run_git_checked(
                &directory,
                &["status", "--porcelain", "--untracked-files=all"],
            )?;
            if !status.is_empty() {
                bail!("Worktree has uncommitted or untracked files");
            }
            Ok(())
        })
        .await
        .context("Worktree clean preflight failed")??;
    }
    Ok(ManagedWorkspaceRemoval {
        workspace,
        project,
        branch_to_delete,
    })
}

fn run_git_checked(directory: &str, args: &[&str]) -> Result<Vec<u8>> {
    let output = alera_core::child_process::windowless_command("git")
        .arg("-C")
        .arg(directory)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .context("Cannot run Git Worktree cleanup")?;
    if !output.status.success() {
        bail!(
            "Git Worktree cleanup refused: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

fn filesystem_entry_is_missing(path: &str) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => {
            Err(error).with_context(|| format!("Could not inspect workspace path \"{path}\""))
        }
    }
}
