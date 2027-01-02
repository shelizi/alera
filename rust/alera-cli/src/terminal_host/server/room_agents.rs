//! The Agents the user can add to the group chat, one by one. Nothing is told
//! of an Agent nobody added. An added one is an assignment without a Bot, so
//! the chat shows it like any other work, and it is found again by its
//! conversation after its tab was closed or the Host was started again.
use super::agent_history_resume::RESUME_ORIGIN_KEY;
use super::agent_title_state::AgentTitleState;
use super::room_requests::{parse, stored};
use super::ServerActor;
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use alera_core::agent_descriptor::{agent_descriptor, AgentHookStrategy};
use alera_core::runtime::{BotAssignment, ManagementBots, WorkspaceTabRecord, USER_ASSIGNMENTS};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

const MAX_TITLE_CHARS: usize = 200;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Follow {
    workspace_id: String,
    tab_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Unfollow {
    assignment_id: String,
}

/// Who follows it, for the apps: nobody, the user, or a Bot by its name.
fn link(row: &mut Value, work: Option<&BotAssignment>, bots: &ManagementBots) {
    let Some(work) = work else {
        row["link"] = json!("none");
        return;
    };
    row["link"] = json!(if work.is_followed() {
        "followed"
    } else {
        "work"
    });
    row["assignmentId"] = json!(work.id);
    row["botName"] = json!(bots.bot(&work.bot_id).map(|bot| &bot.name));
}

impl ServerActor {
    /// Which Agents there are, what they do, or who hears of them has changed.
    pub(super) fn notice_room_agents(&self) {
        let changed = event("roomAgentsChanged", json!({}));
        self.broadcast_authenticated_local(changed.clone());
        self.broadcast_authenticated_mobile(changed);
    }

    /// The Agent of a Terminal, also of one that has not said anything yet.
    pub(super) fn agent_in(&self, handle: &str) -> Option<String> {
        let live = self.sessions.get(handle)?;
        let said = self.agent_presence.get(handle);
        let known = said.map(|seen| seen.agent_type.clone());
        let identity = &live.agent_identity;
        known.or_else(|| identity.detected.or(identity.resumed).map(str::to_owned))
    }

    /// The work this Terminal reports to the chat right now.
    async fn work_of_terminal(
        &self,
        handle: &str,
        tab: Option<&WorkspaceTabRecord>,
    ) -> HostResult<Option<BotAssignment>> {
        let work = self.bot_worker(handle).await.map_err(stored)?;
        let now = tab.and_then(AgentTitleState::read);
        Ok(work.filter(|work| {
            // Another conversation in the same Terminal is not this work.
            match (&work.conversation_id, &now) {
                (Some(known), Some(now)) => *known == now.conversation_id,
                _ => true,
            }
        }))
    }

    pub(super) async fn room_agents(&mut self) -> HostResult<Value> {
        self.note_agent_identity_request();
        let store = self.runtime_store.clone();
        let bots = self.bots().await?;
        let pauses = store.open_bot_quota_pauses_map().await.map_err(stored)?;
        let projects: HashMap<String, String> = store
            .list_projects()
            .await
            .map_err(stored)?
            .into_iter()
            .map(|project| (project.id, project.name))
            .collect();
        let places: HashMap<String, (String, String)> = store
            .list_all_workspaces()
            .await
            .map_err(stored)?
            .into_iter()
            .map(|place| (place.id, (place.name, place.project_id)))
            .collect();
        let mut rows = Vec::new();
        for (handle, live) in &self.sessions {
            let Some(agent) = self.agent_in(handle).filter(|_| live.running()) else {
                continue;
            };
            let Some((workspace, project)) = places.get(&live.workspace_id) else {
                continue;
            };
            let tab = store.find_workspace_tab(&live.tab_id).await;
            let Some(tab) = tab.map_err(stored)? else {
                continue;
            };
            let seen = self.agent_presence.get(handle);
            let hooks = agent_descriptor(&agent)
                .is_some_and(|agent| agent.hook_strategy != AgentHookStrategy::None);
            let problem = if !hooks {
                Some("noStatus")
            } else if !self.reports_automatically(&agent).await {
                Some("hooksOff")
            } else {
                None
            };
            let resumed = live.agent_identity.resumed.is_some()
                || self.rooms.resumed.contains(handle)
                || tab.payload.get(RESUME_ORIGIN_KEY).is_some();
            let mut row = json!({"tabId":tab.id,"workspaceId":live.workspace_id,
                "workspaceName":workspace,"projectId":project,"projectName":projects.get(project),
                "title":tab.title.chars().take(MAX_TITLE_CHARS).collect::<String>(),
                "agentType":agent,
                "agentName":agent_descriptor(&agent).map_or(agent.as_str(), |known| known.display_name),
                "state":seen.map(|seen| seen.state.as_str()),
                "since":seen.map(|seen| seen.state_started_at),
                "resumed":resumed,"problem":problem});
            let work = self.work_of_terminal(handle, Some(&tab)).await?;
            link(&mut row, work.as_ref(), &bots);
            if let Some(pause) = work.as_ref().and_then(|w| pauses.get(&w.id)) {
                row["quotaPause"] = json!({"kind":pause.kind,"reason":pause.reason,
                    "resetsAt":pause.resets_at,"menuOpen":pause.menu_open});
            }
            rows.push(row);
        }
        // One that is closed can still be taken out again.
        for work in store.open_bot_assignments().await.map_err(stored)? {
            if !work.is_followed() || self.has_terminal(&work) {
                continue;
            }
            let mut row = json!({"tabId":work.tab_id,"workspaceId":work.workspace_id,
                "workspaceName":work.workspace_name,"projectId":work.project_id,
                "projectName":projects.get(&work.project_id),"title":work.title,
                "agentType":work.agent_type,"agentName":work.profile_name,"state":"closed",
                "since":work.updated_at,"resumed":false,"problem":null});
            link(&mut row, Some(&work), &bots);
            if let Some(pause) = pauses.get(&work.id) {
                row["quotaPause"] = json!({"kind":pause.kind,"reason":pause.reason,
                    "resetsAt":pause.resets_at,"menuOpen":pause.menu_open});
            }
            rows.push(row);
        }
        rows.sort_by_key(|row| {
            let text = |name: &str| row[name].as_str().unwrap_or_default().to_owned();
            (
                text("projectName"),
                text("workspaceName"),
                text("title"),
                text("tabId"),
            )
        });
        Ok(json!({"agents":rows}))
    }

    pub(super) async fn follow_room_agent(&mut self, payload: &Value) -> HostResult<Value> {
        let request: Follow = parse(payload)?;
        let handle = self
            .sessions
            .iter()
            .find(|(_, live)| {
                live.running()
                    && live.tab_id == request.tab_id
                    && live.workspace_id == request.workspace_id
            })
            .map(|(handle, _)| handle.clone())
            .ok_or_else(|| HostError::state("This Agent is no longer open."))?;
        let tab = self.runtime_store.find_workspace_tab(&request.tab_id).await;
        let tab = tab.map_err(stored)?;
        // Pressing twice, or on two devices, adds it once.
        let known = self.work_of_terminal(&handle, tab.as_ref()).await?;
        if known.is_none() {
            let title = tab.map(|tab| tab.title.trim().to_owned());
            let title = title.filter(|title| !title.is_empty());
            let owner = (USER_ASSIGNMENTS.to_owned(), String::new());
            self.follow_terminal(
                owner,
                &request.workspace_id,
                &request.tab_id,
                &handle,
                title,
            )
            .await?;
        }
        self.room_agents().await
    }

    pub(super) async fn unfollow_room_agent(&mut self, payload: &Value) -> HostResult<Value> {
        let id = parse::<Unfollow>(payload)?.assignment_id;
        let store = self.runtime_store.clone();
        if let Some(work) = store.bot_assignment(&id).await.map_err(stored)? {
            if !store.unfollow_agent(None, &id).await.map_err(stored)? {
                return Err(HostError::state(
                    "This work was given to the Agent in the group chat, so it stays there.",
                ));
            }
            self.notice_bot_work(&work.bot_id);
            self.notice_room(None);
            self.notice_room_agents();
        }
        self.room_agents().await
    }

    /// An Agent the user resumed by hand says so only once.
    pub(super) fn note_resumed_conversation(&mut self, event: &AgentHookEvent) {
        let name = event
            .event_name
            .as_deref()
            .or_else(|| event.payload["hook_event_name"].as_str())
            .unwrap_or_default();
        if !name.replace('_', "").eq_ignore_ascii_case("sessionstart") {
            return;
        }
        match event.payload["source"].as_str() {
            Some("resume" | "load") => {
                self.rooms.resumed.insert(event.terminal_session_id.clone());
            }
            Some("startup" | "new" | "clear") => {
                self.rooms.resumed.remove(&event.terminal_session_id);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "room_agents_tests.rs"]
mod room_agents_tests;
