//! What a piece of work changed in its worktree. Its state is remembered when
//! the work begins, compared when it reports, and shown with that report. Git
//! runs beside the Host, so the report itself never waits, and a failure only
//! means that nothing is shown.
use super::room_requests::{parse, stored};
use super::secret_content::Prints;
use super::{ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::git::{work_since, work_snapshot};
use alera_core::runtime::{BotAssignment, WorkBaseline};
use anyhow::{anyhow, Result};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Difference {
    message_id: String,
    path: String,
}

impl ServerActor {
    /// Call when work starts or goes on after its report. What was changed
    /// since then and not reported yet stays part of the next report.
    pub(super) async fn remember_work_start(&self, item: &BotAssignment) {
        let store = self.runtime_store.clone();
        let place = match self.place_to_compare(item).await {
            Ok(Some(place)) => place,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!("the start of a work was not remembered: {error}");
                return;
            }
        };
        let others = self.agents_at_work_beside(&item.workspace_id, item.session_id.as_deref());
        let shared = !others.is_empty();
        let (id, workspace) = (item.id.clone(), item.workspace_id.clone());
        tokio::spawn(async move {
            let result: Result<()> = async {
                // Only another computer could ask for what a secret held.
                if store.peer_access_settings().await?.enabled {
                    let root = std::path::PathBuf::from(&place);
                    let look = tokio::task::spawn_blocking(move || Prints::of_worktree(&root));
                    let mut prints = look.await?;
                    if let Some(known) = store.secret_prints(&id).await? {
                        prints.merge(serde_json::from_str(&known)?);
                    }
                    let prints = serde_json::to_string(&prints)?;
                    store.set_secret_prints(&id, &prints).await?;
                }
                let look = tokio::task::spawn_blocking(move || work_snapshot(&place));
                let snapshot = look.await?.map_err(|error| anyhow!("{error}"))?;
                if let Some(snapshot) = snapshot {
                    let baseline = WorkBaseline { snapshot, shared };
                    store
                        .set_work_baseline(&id, &workspace, &baseline, Utc::now())
                        .await?;
                }
                Ok(())
            }
            .await;
            if let Err(error) = result {
                tracing::warn!("the start of a work was not remembered: {error}");
            }
        });
    }

    /// None when an earlier start still counts.
    async fn place_to_compare(&self, item: &BotAssignment) -> Result<Option<String>> {
        let store = &self.runtime_store;
        if store.work_baseline(&item.id).await?.is_some() {
            return Ok(None);
        }
        let workspace = store.find_workspace(&item.workspace_id).await?;
        Ok(workspace.map(|workspace| workspace.path))
    }

    /// Call after the report was stored.
    pub(super) async fn show_work_changes(&self, item: &BotAssignment) {
        let store = self.runtime_store.clone();
        let begun: Result<_> = async {
            let Some(baseline) = store.work_baseline(&item.id).await? else {
                return Ok(None);
            };
            store.drop_work_baseline(&item.id).await?;
            let workspace = store.find_workspace(&item.workspace_id).await?;
            Ok(workspace.map(|workspace| (baseline, workspace.path)))
        }
        .await;
        let (baseline, path) = match begun {
            Ok(Some(begun)) => begun,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!("the changes of a work were not looked for: {error}");
                return;
            }
        };
        let (id, turn) = (item.id.clone(), item.turn_sequence);
        let (inbox, project) = (self.inbox.clone(), item.project_id.clone());
        tokio::spawn(async move {
            let result: Result<bool> = async {
                let WorkBaseline { snapshot, shared } = baseline;
                let look = tokio::task::spawn_blocking(move || work_since(&path, &snapshot));
                let found = look.await?.map_err(|error| anyhow!("{error}"))?;
                store.keep_room_changes(&id, turn, &found, shared).await
            }
            .await;
            match result {
                Ok(true) => {
                    let _ = inbox.send(ServerCommand::RoomChangesFound(project));
                }
                Ok(false) => {}
                Err(error) => tracing::warn!("the changes of a work were not found: {error}"),
            }
        });
    }

    /// Call when the Agent in this Terminal begins a turn: what it changes
    /// cannot be told from what others change there.
    pub(super) async fn note_shared_changes(&self, session: &str) {
        let Some(live) = self.sessions.get(session) else {
            return;
        };
        let store = &self.runtime_store;
        if let Err(error) = store
            .share_work_baselines(&live.workspace_id, session)
            .await
        {
            tracing::warn!("a shared worktree was not noted: {error}");
        }
    }

    pub(super) async fn room_change_diff(&self, payload: &Value) -> HostResult<Value> {
        let request: Difference = parse(payload)?;
        let store = &self.runtime_store;
        let found = store.room_change_diff(&request.message_id, &request.path);
        let (diff, truncated) = found
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("This difference is no longer kept."))?;
        Ok(json!({"diff":diff,"truncated":truncated}))
    }
}

#[cfg(test)]
#[path = "room_changes_tests.rs"]
mod room_changes_tests;
