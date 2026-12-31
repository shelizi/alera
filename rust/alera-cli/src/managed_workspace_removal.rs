//! Removal lifecycle for a managed workspace: validating ownership, removing
//! the Git worktree, deleting its branch, and dropping the runtime row.

use alera_core::git::{self as core_git, GitErrorKind};
use alera_core::runtime::{
    AutomationState, AutomationTarget, Project, RuntimeStore, Workspace, WorkspaceKind,
    LOCAL_HOST_ID,
};
use anyhow::{anyhow, bail, Context, Result};

use super::managed_workspace_branch_removal::{check_branch, delete_branch, BranchToDelete};
use super::managed_workspace_storage::validate_workspace_storage_ownership;
use super::{path_equals, ManagedWorkspaceRemoveRequest};

/// Folders Git already gave up but could not delete completely, for example
/// because a program still used a file. The user confirmed their removal and
/// Git no longer knows them, so only this list lets a retry finish the job.
static LEFTOVER_FOLDERS: std::sync::Mutex<Vec<(String, String)>> =
    std::sync::Mutex::new(Vec::new());
const LEFTOVER_ATTEMPTS: u32 = 10;
const LEFTOVER_PAUSE: std::time::Duration = std::time::Duration::from_millis(200);

pub(super) fn is_leftover(workspace: &Workspace) -> bool {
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
    core_git::detach_worktree_directory_links(std::path::Path::new(path))
        .with_context(|| format!("Could not detach links from leftover worktree {path}"))?;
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
    checked_branch: Option<BranchToDelete>,
}

pub async fn remove_managed_workspace(
    store: &RuntimeStore,
    request: ManagedWorkspaceRemoveRequest,
) -> Result<Workspace> {
    let removal = managed_workspace_removal(store, &request).await?;
    let workspace = removal.workspace;
    let project = removal.project;
    let branch_to_delete = removal.branch_to_delete;
    let checked_branch = removal.checked_branch;
    let clean_only = !request.force_delete_branch;
    // libgit2 recursively removes files synchronously. Keep that work off
    // Tokio's async workers so unrelated Host I/O can continue under load.
    let checkout_path = workspace.path.clone();
    let workspace_id = workspace.id.clone();
    let leftover = is_leftover(&workspace);
    tokio::task::spawn_blocking(move || -> Result<()> {
        if clean_only {
            remove_clean_checkout(&project.repo_path, &workspace_id, &checkout_path, leftover)?;
            if let Some(branch) = checked_branch {
                delete_branch(&project.repo_path, &branch)?;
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

/// Git rechecks cleanliness and locks after the sessions ended. Never fall back
/// to a forced prune.
fn remove_clean_checkout(
    repo_path: &str,
    workspace_id: &str,
    checkout_path: &str,
    leftover: bool,
) -> Result<()> {
    if filesystem_entry_is_missing(checkout_path)? {
        if is_registered_worktree(repo_path, checkout_path)? {
            core_git::remove_worktree(repo_path, checkout_path, false)
                .context("git worktree remove failed")?;
        }
        return Ok(());
    }
    if leftover {
        return delete_leftover_folder(workspace_id, checkout_path);
    }
    refuse_unsaved_work(checkout_path)?;
    core_git::detach_worktree_directory_links(std::path::Path::new(checkout_path))
        .with_context(|| format!("Could not detach links from worktree {checkout_path}"))?;
    let mut removed = run_git_checked(repo_path, &["worktree", "remove", "--", checkout_path]);
    // Git never removes a worktree with submodules without --force, not even a
    // clean one. One --force still refuses a locked worktree.
    if removed.is_err()
        && !filesystem_entry_is_missing(checkout_path)?
        && is_registered_worktree(repo_path, checkout_path)?
        && has_submodules(checkout_path)?
    {
        refuse_unsaved_work(checkout_path)?;
        removed = run_git_checked(
            repo_path,
            &["worktree", "remove", "--force", "--", checkout_path],
        );
    }
    if let Err(error) = removed {
        if !given_up_by_git(repo_path, checkout_path)? {
            return Err(error);
        }
        delete_leftover_folder(workspace_id, checkout_path)?;
    }
    Ok(())
}

/// Whether a failed removal left a folder that Git no longer lists.
fn given_up_by_git(repo_path: &str, path: &str) -> Result<bool> {
    Ok(!filesystem_entry_is_missing(path)? && !is_registered_worktree(repo_path, path)?)
}

pub(super) fn is_registered_worktree(repo_path: &str, path: &str) -> Result<bool> {
    Ok(core_git::list_worktrees(repo_path)?
        .iter()
        .any(|entry| path_equals(&entry.path, path)))
}

/// Untracked files count as unsaved work; files ignored by Git do not.
pub(super) fn refuse_unsaved_work(directory: &str) -> Result<()> {
    if filesystem_entry_is_missing(directory)? {
        return Ok(());
    }
    let lock = run_git_checked(directory, &["rev-parse", "--git-path", "locked"])?;
    let lock = String::from_utf8_lossy(&lock);
    if std::path::Path::new(directory)
        .join(lock.trim_end_matches(['\r', '\n']))
        .exists()
    {
        bail!("Worktree is locked by Git");
    }
    let status = run_git_checked(
        directory,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    let count = status
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .count();
    if count > 0 {
        bail!("Worktree has uncommitted or untracked files ({count}). Commit or discard them, then remove it again.");
    }
    Ok(())
}

fn has_submodules(directory: &str) -> Result<bool> {
    Ok(run_git_checked(directory, &["ls-files", "--stage"])?
        .split(|byte| *byte == b'\n')
        .any(|line| line.starts_with(b"160000 ")))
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

/// Everything is checked before the first session closes, the branch last.
async fn managed_workspace_removal(
    store: &RuntimeStore,
    request: &ManagedWorkspaceRemoveRequest,
) -> Result<ManagedWorkspaceRemoval> {
    let mut removal = checked_worktree(store, request).await?;
    if !request.remove_branch || request.force_delete_branch {
        return Ok(removal);
    }
    let branch = removal.workspace.branch.clone().filter(|branch| !branch.is_empty());
    let Some(branch) = branch else {
        bail!("This worktree has no branch to delete");
    };
    let repo_path = removal.project.repo_path.clone();
    let checkout_path = removal.workspace.path.clone();
    let confirmed = request.confirmed_unmerged_tip.clone();
    removal.checked_branch = tokio::task::spawn_blocking(move || {
        check_branch(&repo_path, &checkout_path, &branch, confirmed.as_deref())
    })
    .await
    .context("Branch check failed")??;
    Ok(removal)
}

async fn checked_worktree(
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
    let should_delete_branch = request.force_delete_branch && request.delete_branch == Some(true);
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
        !request.force_delete_branch,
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
                checked_branch: None,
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
    if !request.force_delete_branch && !filesystem_entry_is_missing(&workspace.path)? {
        let directory = workspace.path.clone();
        tokio::task::spawn_blocking(move || refuse_unsaved_work(&directory))
            .await
            .context("Worktree clean preflight failed")??;
    }
    Ok(ManagedWorkspaceRemoval {
        workspace,
        project,
        branch_to_delete,
        checked_branch: None,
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
