//! A worktree looked at from the group chat: what its branch is compared with,
//! what a piece of work changed there, and a message that offers both. All of
//! it only reads, and the worktree in use on a desktop stays the same.
use super::management_action_requests::action_error;
use super::room_requests::stored;
use super::shared_scans::SharedScans;
use super::worker_choices::MOBILE;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::git::{
    review_place, work_since_with_cost, GitError, GitErrorKind, ReviewPlace, WorkChanges, WorkCost,
};
use alera_core::runtime::{ShownWorktree, WorkBaseline, Workspace};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::future::Future;
use std::path::Path;
use std::time::{Duration, Instant};

/// Of all files of work that is not reported yet.
const MAX_DIFF_BYTES: usize = 512 * 1024;
const SLOW_REVIEW: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Review {
    workspace_id: String,
    workspace_instance_id: Option<String>,
    assignment_id: Option<String>,
    /// The report whose changes are meant, instead of the last one.
    message_id: Option<String>,
}

/// Requests for the same work in the same worktree share a running look.
pub(super) type ReviewScans = SharedScans<ReviewKey, Looked>;

#[derive(Clone, PartialEq)]
pub(super) struct ReviewKey {
    workspace_id: String,
    workspace_instance_id: String,
    path: String,
    source_branch: Option<String>,
    assignment_id: Option<String>,
    work: Work,
}

/// Where the changes of the work are.
#[derive(Clone, PartialEq)]
enum Work {
    Unknown,
    Reported(String, Value),
    /// The work goes on, so they are looked for now.
    Open(WorkBaseline),
}

impl ServerActor {
    /// What can be looked at in a worktree. Git runs beside the Host.
    pub(super) async fn room_review(
        &self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<impl Future<Output = HostResult<Value>> + Send + 'static> {
        if request_type.starts_with(MOBILE) {
            self.admit_mobile_management(client_id, request_type, payload)
                .await?;
        } else {
            self.require_desktop_app(client_id)?;
        }
        let request: Review = serde_json::from_value(payload.clone())
            .map_err(|_| HostError::format("Invalid room request field."))?;
        let store = &self.runtime_store;
        let found = store.find_workspace(&request.workspace_id).await;
        // Another worktree can have taken the same place meanwhile.
        let workspace = found.map_err(stored)?.filter(|workspace| {
            let wanted = request.workspace_instance_id.as_deref();
            wanted.is_none_or(|wanted| wanted.is_empty() || wanted == workspace.instance_id)
        });
        let project = match &workspace {
            Some(workspace) => store.find_project(&workspace.project_id).await,
            None => Ok(None),
        };
        let project = project.map_err(stored)?.map(|project| project.name);
        let work = match &workspace {
            Some(workspace) => self.work_to_review(&request, workspace).await?,
            None => Work::Unknown,
        };
        // Whether this client may look was decided above, for each request.
        let scans = self.rooms.reviews.clone();
        let assignment_id = request.assignment_id;
        Ok(async move {
            let Some(workspace) = workspace else {
                return Ok(json!({"state":"gone"}));
            };
            let mut view = json!({"state":"ready","projectId":workspace.project_id,
                "projectName":project,"workspaceId":workspace.id,
                "workspaceInstanceId":workspace.instance_id,"workspaceName":workspace.name,
                "branch":workspace.branch});
            let key = ReviewKey {
                workspace_id: workspace.id.clone(),
                workspace_instance_id: workspace.instance_id.clone(),
                path: workspace.path.clone(),
                source_branch: workspace.source_branch.clone(),
                assignment_id,
                work: work.clone(),
            };
            let asked = Instant::now();
            let looked = scans.join(key, move || look(&workspace, work, asked)).await;
            match looked.ok_or_else(|| HostError::state("The worktree could not be read."))? {
                Ok((place, work)) => {
                    view["branch"] = json!(place.branch);
                    view["head"] = json!(place.head);
                    view["onBase"] = json!(place.on_base);
                    view["base"] = json!(place
                        .base
                        .map(|base| { json!({"name":base.name,"mergeBase":base.merge_base}) }));
                    view["work"] = work;
                }
                Err(state) => view["state"] = json!(state),
            }
            Ok(view)
        })
    }

    async fn work_to_review(&self, request: &Review, workspace: &Workspace) -> HostResult<Work> {
        let store = &self.runtime_store;
        let Some(id) = request.assignment_id.as_deref().filter(|id| !id.is_empty()) else {
            return Ok(Work::Unknown);
        };
        let item = store.bot_assignment(id).await.map_err(stored)?;
        if item.is_none_or(|item| item.workspace_id != workspace.id) {
            return Ok(Work::Unknown);
        }
        let named = request.message_id.as_deref();
        if named.is_none() {
            if let Some(baseline) = store.work_baseline(id).await.map_err(stored)? {
                return Ok(Work::Open(baseline));
            }
        }
        let last = match named {
            Some(message) => Some(message.to_owned()),
            None => store.last_work_changes(id).await.map_err(stored)?,
        };
        let Some(message) = last else {
            return Ok(Work::Unknown);
        };
        let mut changes = store.room_changes(&[&message]).await.map_err(stored)?;
        Ok(match changes.remove(&message) {
            Some(changes) => Work::Reported(message, json!(changes)),
            None => Work::Unknown,
        })
    }

    pub(super) async fn show_worktree(
        &mut self,
        generation: &str,
        workspace_id: &str,
    ) -> HostResult<Value> {
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?;
        let rooms = self.runtime_store.room_chats().await.map_err(stored)?;
        let room = rooms
            .iter()
            .find(|room| Some(&room.chat_id) == chat.as_ref())
            .ok_or_else(|| {
                HostError::state(
                    "Only a chat of the group chat can show the changes of a worktree.",
                )
            })?;
        let workspace = self.runtime_store.find_workspace(workspace_id).await;
        let workspace = workspace.map_err(stored)?.ok_or_else(|| {
            HostError::state("Registered workspace not found. Use the exact value from alera.list_workspaces or alera.list_agents.")
        })?;
        let project = self.runtime_store.find_project(&workspace.project_id).await;
        let project = project.map_err(stored)?.map(|project| project.name);
        let bots = self.bots().await?;
        let bot = bots
            .bot(&room.bot_id)
            .ok_or_else(|| HostError::state("Bot not found"))?;
        let text = [project.as_deref(), Some(workspace.name.as_str())]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" › ");
        let worktree = ShownWorktree {
            project_id: workspace.project_id,
            workspace_id: workspace.id,
            workspace_instance_id: workspace.instance_id,
            workspace_name: workspace.name,
        };
        let id = self
            .runtime_store
            .show_worktree_in_room(room, &bot.name, &text, &worktree, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_room(None);
        Ok(json!({"kind":"worktreeShown","messageId":id,
            "note":"The message has buttons for the changes of the branch and for its Git Graph. Nothing opens until the user presses one, and Alera does not report back whether it was pressed."}))
    }
}

pub(super) type Looked = Result<(ReviewPlace, Value), &'static str>;

/// The name of what is wrong instead of an error with a path in it.
fn look(workspace: &Workspace, work: Work, asked: Instant) -> Looked {
    let queued = asked.elapsed();
    if !Path::new(&workspace.path).is_dir() {
        return Err("gone");
    }
    let failed = |error: GitError| match error.kind {
        GitErrorKind::NotARepository => "noGit",
        _ => {
            tracing::warn!("a worktree could not be looked at: {error}");
            "failed"
        }
    };
    let place = review_place(&workspace.path, workspace.source_branch.as_deref());
    let place = place.map_err(failed)?;
    let placed = asked.elapsed();
    let mut cost = WorkCost::default();
    let kind = match work {
        Work::Unknown => "none",
        Work::Reported(..) => "reported",
        Work::Open(_) => "open",
    };
    let work = match work {
        Work::Unknown => Value::Null,
        Work::Reported(message, mut changes) => {
            changes["messageId"] = json!(message);
            changes
        }
        // What it began with may be gone from Git, such as after a cleanup.
        Work::Open(baseline) => match work_since_with_cost(&workspace.path, &baseline.snapshot) {
            Ok((found, spent)) => {
                cost = spent;
                open_work(found, baseline.shared)
            }
            Err(error) => {
                tracing::warn!("open work could not be compared: {error}");
                Value::Null
            }
        },
    };
    let took = asked.elapsed();
    if took > SLOW_REVIEW {
        // Times and counts only. The ID tells requests for one worktree apart.
        tracing::info!(
            workspace = %workspace.id,
            work = kind,
            took_ms = took.as_millis() as u64,
            queued_ms = queued.as_millis() as u64,
            place_ms = placed.saturating_sub(queued).as_millis() as u64,
            scan_ms = cost.scan.as_millis() as u64,
            compare_ms = cost.compare.as_millis() as u64,
            differing = cost.differing,
            hashed = cost.hashed,
            "slow worktree review"
        );
    }
    Ok((place, work))
}

fn open_work(found: WorkChanges, shared: bool) -> Value {
    let mut room = MAX_DIFF_BYTES;
    let files: Vec<Value> = found
        .files
        .into_iter()
        .map(|file| {
            let fits = file.diff.len() <= room;
            let diff = if fits { file.diff } else { String::new() };
            room -= diff.len();
            json!({"path":file.path,"added":file.added,"removed":file.removed,
                "diff":diff,"truncated":file.truncated || !fits})
        })
        .collect();
    json!({"files":files,"more":found.more,"shared":shared})
}

#[cfg(test)]
#[path = "room_review_tests.rs"]
mod room_review_tests;
