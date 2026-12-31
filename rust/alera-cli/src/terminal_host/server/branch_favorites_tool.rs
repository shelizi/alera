//! Favorite branches for an Agent. They are the ones the apps show, in the one
//! list the Host keeps, and are only written over the list that was just read.
use super::requests::git_favorites_error;
use crate::management_agent::ManagementSearchLease;
use crate::management_branch_favorites_mcp::{BranchFavorites, FavoriteAction, FavoriteScope};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{ProjectKind, RuntimeStore, WorkspaceStatus};
use git2::{BranchType, Repository};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Duration;

const GIT_DEADLINE: Duration = Duration::from_secs(20);
const MAX_FAVORITES: usize = 80;
const MAX_SIMILAR: usize = 5;
/// The user may click a star at the same moment.
const TRIES: usize = 4;
pub(super) const KIND: &str = "branchFavorites";

const LOCAL: &str = "refs/heads/";
const REMOTE: &str = "refs/remotes/";

#[derive(Default)]
struct Branches {
    local: BTreeSet<String>,
    remote: BTreeSet<String>,
}

impl Branches {
    /// All names are read, because Git on Windows finds `MAIN` as `main`.
    fn read(path: &str) -> Result<Self, git2::Error> {
        let mut all = Self::default();
        for entry in Repository::open(path)?.branches(None)? {
            let (branch, kind) = entry?;
            let Ok(Some(name)) = branch.name() else {
                continue;
            };
            match kind {
                BranchType::Local => all.local.insert(name.to_owned()),
                BranchType::Remote if name.ends_with("/HEAD") => false,
                BranchType::Remote => all.remote.insert(name.to_owned()),
            };
        }
        Ok(all)
    }

    /// The name a favorite is kept under.
    fn find(&self, asked: &str) -> Option<String> {
        let found = if let Some(name) = asked.strip_prefix(LOCAL) {
            self.local.get(name)
        } else if let Some(name) = asked.strip_prefix(REMOTE) {
            self.remote.get(name)
        } else {
            self.local.get(asked).or_else(|| self.remote.get(asked))
        };
        found.cloned()
    }

    fn similar(&self, asked: &str) -> Vec<&String> {
        let end = asked.rsplit('/').next().unwrap_or(asked).to_lowercase();
        self.local
            .iter()
            .chain(&self.remote)
            .filter(|name| name.to_lowercase().contains(&end))
            .take(MAX_SIMILAR)
            .collect()
    }
}

/// The list after the change, what was changed, and what was so already.
fn changed(
    current: &[String],
    action: FavoriteAction,
    names: &[String],
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut next = current.to_vec();
    let (mut done, mut already) = (Vec::new(), Vec::new());
    for name in names {
        let before = next.len();
        match action {
            FavoriteAction::Add if !next.contains(name) => next.push(name.clone()),
            // The GPUI desktop keeps a remote branch under its full name.
            FavoriteAction::Remove => {
                next.retain(|kept| kept != name && kept.strip_prefix(REMOTE) != Some(name.as_str()))
            }
            _ => {}
        }
        if next.len() == before {
            already.push(name.clone());
        } else {
            done.push(name.clone());
        }
    }
    (next, done, already)
}

fn without_prefix(asked: &str) -> String {
    let short = asked
        .strip_prefix(LOCAL)
        .or_else(|| asked.strip_prefix(REMOTE));
    short.unwrap_or(asked).to_owned()
}

fn once(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut all = Vec::new();
    for name in names {
        if !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

/// The ID, name and folder of the project whose favorites are meant.
async fn project(
    store: &RuntimeStore,
    scope: &FavoriteScope,
) -> HostResult<(String, String, String)> {
    let unavailable = |_| HostError::state("The projects could not be read.");
    let (id, folder) = match scope {
        FavoriteScope::Project(id) => (id.clone(), None),
        FavoriteScope::Workspace(id) => {
            let workspace = store.find_workspace(id).await.map_err(unavailable)?;
            let workspace = workspace
                .filter(|one| one.status == WorkspaceStatus::Active && one.archived_at.is_none())
                .ok_or_else(|| HostError::state("Active workspace not found."))?;
            (workspace.project_id, Some(workspace.path))
        }
    };
    let project = store
        .find_project(&id)
        .await
        .map_err(unavailable)?
        .ok_or_else(|| HostError::state("Registered project not found."))?;
    if project.kind != ProjectKind::GitRepository {
        return Err(HostError::state(
            "This project is a plain folder, so it has no branches of its own.",
        ));
    }
    let folder = folder.unwrap_or(project.repo_path);
    Ok((project.id, project.name, folder))
}

pub(super) async fn branch_favorites(
    store: RuntimeStore,
    lease: ManagementSearchLease,
    asked: BranchFavorites,
) -> HostResult<Value> {
    let (project_id, project_name, folder) = project(&store, &asked.scope).await?;
    let scope = serde_json::to_string(&(&project_id, None::<String>))
        .map_err(|_| HostError::state("Invalid project."))?;
    let path = folder.clone();
    let reading = tokio::task::spawn_blocking(move || Branches::read(&path));
    let existing = match tokio::time::timeout(GIT_DEADLINE, reading).await {
        Ok(Ok(Ok(branches))) => Some(branches),
        // A favorite can still be shown and taken away without its repository.
        _ if asked.action != FavoriteAction::Add => None,
        _ => {
            return Err(HostError::state(
                "Git could not read the branches of this project.",
            ))
        }
    };
    let names = match (&existing, asked.action) {
        (Some(existing), FavoriteAction::Add) => {
            let mut found = Vec::new();
            for name in &asked.branches {
                found.push(existing.find(name).ok_or_else(|| {
                    let similar = existing.similar(name);
                    let hint = if similar.is_empty() {
                        String::new()
                    } else {
                        format!(" Similar: {}.", json!(similar))
                    };
                    HostError::state(format!(
                        "There is no branch {} in this project, so nothing was changed.{hint}",
                        json!(name)
                    ))
                })?);
            }
            once(found.into_iter())
        }
        _ => once(asked.branches.iter().map(|name| without_prefix(name))),
    };
    let mut tries = TRIES;
    loop {
        let read = store.git_favorites_for_workspace(&folder).await;
        let read = read.map_err(git_favorites_error)?;
        if read["scopeKey"].as_str() != Some(scope.as_str()) {
            return Err(HostError::state("The folder belongs to another project."));
        }
        let current: Vec<String> = serde_json::from_value(read["branches"].clone())
            .map_err(|_| HostError::state("The favorites could not be read."))?;
        let (next, done, already) = changed(&current, asked.action, &names);
        if next != current {
            if next.len() > MAX_FAVORITES {
                return Err(HostError::state(format!(
                    "A project can have {MAX_FAVORITES} favorite branches and has {} now, so nothing was changed.",
                    current.len()
                )));
            }
            // Git may have taken long enough for the turn to end.
            if !lease.is_current() {
                return Err(HostError::unauthorized("The turn of the Agent has ended."));
            }
            let written = store
                .git_favorites_compare_and_set(&scope, &current, &next)
                .await;
            if let Err(error) = written {
                tries -= 1;
                let raced = error
                    .to_string()
                    .contains("git_favorites_revision_conflict");
                if raced && tries > 0 {
                    continue;
                }
                return Err(git_favorites_error(error));
            }
        }
        let missing = existing.as_ref().map(|existing| {
            let gone = next.iter().filter(|name| existing.find(name).is_none());
            gone.collect::<Vec<_>>()
        });
        let mut result = json!({"kind":KIND,"projectId":project_id,"projectName":project_name,
            "favorites":next,"changed":next != current});
        if let Some(missing) = missing.filter(|missing| !missing.is_empty()) {
            result["missing"] = json!(missing);
        }
        match asked.action {
            FavoriteAction::List => {}
            FavoriteAction::Add => {
                result["added"] = json!(done);
                result["alreadyFavorites"] = json!(already);
            }
            FavoriteAction::Remove => {
                result["removed"] = json!(done);
                result["notFavorites"] = json!(already);
            }
        }
        return Ok(result);
    }
}

#[cfg(test)]
#[path = "branch_favorites_tool_tests.rs"]
mod tests;
