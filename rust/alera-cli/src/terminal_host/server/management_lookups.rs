//! Tools that read files or a repository. The Host answers them later, so a
//! slow disk never holds up a Terminal.
use super::branch_favorites_tool::{self, branch_favorites};
use super::client_delivery::LocalClientRole;
use super::management_action_requests::action_error;
use super::room_requests::stored;
use super::slow_work::SlowWork;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::management_agent::ManagementSearchLease;
use crate::management_lead_rules::{long_check, reads_a_lot};
use crate::management_mcp::ExtraRequest;
use crate::management_work_mcp::WorkRequest;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use crate::terminal_host::{diagnostics, runtime_build_info};
use alera_core::git::{recent_work, GitErrorKind, GitRecentWork};
use alera_core::runtime::BotAssignment;
use chrono::Utc;
use serde_json::{json, Value};
use std::time::Duration;

const LOOKUP_DEADLINE: Duration = Duration::from_secs(25);
const MAX_SHOWN: usize = 50;

fn denied() -> HostError {
    HostError::unauthorized("A live management MCP capability is required.")
}

fn push_state(work: &GitRecentWork) -> &'static str {
    match (work.commit_count, work.unpushed_count) {
        (0, _) => "noCommits",
        _ if !work.has_remote => "noRemote",
        (_, 0) => "pushed",
        (all, open) if all == open => "notPushed",
        _ => "partlyPushed",
    }
}

fn changes(item: &BotAssignment, folder: Option<String>) -> HostResult<Value> {
    let mut result = json!({"kind":"assignmentChanges","assignmentId":item.id,"state":item.state,
        "since":item.created_at,"workspaceId":item.workspace_id,"workspaceName":item.workspace_name,
        "repository":false,
        "tests":{"verified":false,"note":"Alera runs no tests. Only the report of the worker can mention results."},
        "workerReport":item.report,"workerReportTruncated":item.report_truncated,"untrustedReport":true,
        "deployment":"unknown"});
    let Some(folder) = folder else {
        result["problem"] = json!("The worktree does not exist any more.");
        return Ok(result);
    };
    match recent_work(&folder, item.created_at.timestamp()) {
        Ok(work) => {
            result["repository"] = json!(true);
            result["committed"] = json!(work.commit_count > 0);
            result["uncommitted"] = json!(work.uncommitted_file_count > 0);
            result["pushState"] = json!(push_state(&work));
            result["git"] = serde_json::to_value(work).unwrap_or_default();
            result["note"] = json!("Everything in this worktree since the work began, also by the user or other Agents. Uncommitted changes can be older. The push state is as of the last contact with the remote.");
        }
        Err(error) if error.kind == GitErrorKind::NotARepository => {
            result["problem"] = json!("This folder is not a Git repository.");
        }
        Err(error) => {
            tracing::warn!("the changes of a worker were not read: {error}");
            result["problem"] = json!("Git could not read this worktree.");
        }
    }
    Ok(result)
}

impl ServerActor {
    pub(super) async fn start_management_lookup(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        self.require_auth(client_id)?;
        if !self.clients.get(&client_id).is_some_and(|client| {
            client.kind == ClientKind::Local && client.local_role == LocalClientRole::Cli
        }) {
            return Err(denied());
        }
        let generation = payload["generation"].as_str().ok_or_else(denied)?;
        let token = payload["capability"].as_str().ok_or_else(denied)?;
        let name = payload["tool"].as_str().ok_or_else(denied)?;
        let lease = self
            .management_agent
            .search_lease(generation, token)
            .ok_or_else(denied)?;
        let ExtraRequest::Work(request) =
            ExtraRequest::parse(name, &payload["arguments"]).map_err(HostError::format)?
        else {
            return Err(denied());
        };
        if let WorkRequest::CloseAgent {
            workspace_id,
            tab_id,
            handle,
        } = request
        {
            let agent = (workspace_id, tab_id, handle);
            return self
                .start_lead_closing(client_id, request_id, generation, lease, agent)
                .await;
        }
        if let WorkRequest::AgentModels {
            profile_id,
            query,
            host_id,
        } = request
        {
            if let Some(host) = host_id {
                let about = (&*host, &*profile_id, query);
                return self
                    .start_remote_model_lookup(client_id, request_id, generation, lease, about)
                    .await;
            }
            let about = (&*profile_id, query);
            return self
                .start_model_lookup(client_id, request_id, lease, about)
                .await;
        }
        if let WorkRequest::GetAgentModel { assignment_id } = request {
            return self
                .start_agent_model_lookup(client_id, request_id, generation, lease, &assignment_id)
                .await;
        }
        if let WorkRequest::BranchFavorites(asked) = request {
            let store = self.runtime_store.clone();
            let work = branch_favorites(store, lease.clone(), asked);
            return self.deferred_request_scheduler().schedule_typed(
                client_id,
                request_id,
                "managementMcp.lookup",
                work,
                move |client_id, request_id, result| ServerCommand::ManagementLookupFinished {
                    client_id,
                    request_id,
                    lease,
                    result,
                },
            );
        }
        let remote = match &request {
            WorkRequest::Changes { assignment_id } => Some((assignment_id, None)),
            WorkRequest::RemoteResult {
                assignment_id,
                result_id,
                file,
            } => Some((assignment_id, Some((result_id.as_str(), *file)))),
            _ => None,
        };
        if let Some((assignment, result)) = remote {
            if let Some(task) = self.lead_results(generation, assignment, result).await? {
                return self.deferred_request_scheduler().schedule_typed(
                    client_id,
                    request_id,
                    "managementMcp.lookup",
                    task,
                    move |client_id, request_id, result| ServerCommand::ManagementLookupFinished {
                        client_id,
                        request_id,
                        lease,
                        result,
                    },
                );
            }
        }
        // All lookups share one name in the slow log, which does not tell which
        // of them took long.
        let timed = match &request {
            WorkRequest::CheckAssignment { .. } => "managementMcp.lookup.checkAssignment",
            WorkRequest::Changes { .. } => "managementMcp.lookup.changes",
            WorkRequest::Health => "managementMcp.lookup.health",
            _ => "managementMcp.lookup.other",
        };
        let task = self.management_lookup(generation, request).await?;
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            "managementMcp.lookup",
            async move {
                let _slow = SlowWork::watch_background(timed, 0);
                match tokio::time::timeout(LOOKUP_DEADLINE, tokio::task::spawn_blocking(task)).await
                {
                    Ok(Ok(result)) => result,
                    Ok(Err(_)) => Err(HostError::state("The lookup failed.")),
                    Err(_) => Err(HostError::state("The lookup took too long.")),
                }
            },
            move |client_id, request_id, result| ServerCommand::ManagementLookupFinished {
                client_id,
                request_id,
                lease,
                result,
            },
        )
    }

    /// Only for the lead, and only for the program it runs in.
    async fn long_check_rule(&self, generation: &str) -> HostResult<Option<String>> {
        if !self.tool_caller(generation).await?.leads() {
            return Ok(None);
        }
        let chat = self.management_agent.chat_of_program(generation);
        let provider = match chat.map_err(action_error)? {
            Some(chat) => self.runtime_store.management_session(&chat).await,
            None => Ok(None),
        };
        let provider = provider.map_err(stored)?.map(|record| record.provider);
        Ok(Some(long_check(provider)))
    }

    /// What the server knows, and the rest of the work for another thread.
    pub(super) async fn management_lookup(
        &self,
        generation: &str,
        request: WorkRequest,
    ) -> HostResult<Box<dyn FnOnce() -> HostResult<Value> + Send>> {
        match request {
            WorkRequest::CheckAssignment {
                assignment_id,
                target_branch,
            } => {
                let item = self.own_assignment(generation, &assignment_id).await?;
                let workspace = self
                    .runtime_store
                    .find_workspace(&item.workspace_id)
                    .await
                    .map_err(stored)?;
                let native_id = self
                    .runtime_store
                    .assignment_native_conversation(&assignment_id)
                    .await
                    .map_err(stored)?
                    .or_else(|| item.conversation_id.clone());
                let roots = match self.runtime_store.agent_quota_settings().await {
                    Ok(settings) => crate::agent_history_sync::search_roots(&settings).await,
                    Err(_) => Vec::new(),
                };
                let long_check = self.long_check_rule(generation).await?;
                Ok(Box::new(move || {
                    let mut check = super::acceptance_check_lookup::build_acceptance_check(
                        &item,
                        workspace,
                        native_id,
                        roots,
                        target_branch,
                    );
                    if let Some(rule) = long_check.filter(|_| reads_a_lot(&check)) {
                        check["howToRead"] = json!(rule);
                    }
                    Ok(check)
                }))
            }
            WorkRequest::Changes { assignment_id } => {
                let item = self.own_assignment(generation, &assignment_id).await?;
                let workspace = self.runtime_store.find_workspace(&item.workspace_id).await;
                let folder = workspace.map_err(stored)?.map(|workspace| workspace.path);
                Ok(Box::new(move || changes(&item, folder)))
            }
            WorkRequest::Health => {
                self.calling_bot(generation).await?;
                let mut health = self.health().await?;
                Ok(Box::new(move || {
                    let logs = diagnostics::log_directory();
                    health["recentProblems"] = match logs {
                        Some(folder) => json!(super::host_problems::recent(folder, Utc::now())),
                        None => json!("unknown"),
                    };
                    Ok(health)
                }))
            }
            _ => Err(denied()),
        }
    }

    async fn health(&self) -> HostResult<Value> {
        let clean = super::host_problems::clean;
        let started = super::host_status::host_started_at();
        let relay = &self.account_push.relay_status;
        let connected: Vec<_> = self
            .clients
            .values()
            .filter(|client| client.authenticated)
            .collect();
        let apps: Vec<_> = connected
            .iter()
            .filter(|client| client.kind == ClientKind::Local && client.local_role == LocalClientRole::App)
            .take(MAX_SHOWN)
            .map(|client| json!({"kind":"desktop","version":client.app_version.as_deref().unwrap_or("unknown")}))
            .collect();
        let phones: Vec<_> = connected
            .iter()
            .filter(|client| client.kind == ClientKind::Mobile)
            .take(MAX_SHOWN)
            .map(|client| {
                json!({"kind":"mobile","name":client.mobile_device_name.as_deref().map(clean),
                "through":if client.relay_client_id.is_some() {"relay"} else {"localNetwork"}})
            })
            .collect();
        let devices = self
            .runtime_store
            .list_mobile_devices(false)
            .await
            .map_err(stored)?;
        let paired: Vec<_> = devices
            .iter()
            .take(MAX_SHOWN)
            .map(|device| {
                json!({"name":clean(&device.display_name),"lastSeenAt":device.last_seen_at,
                    "connected":connected.iter().any(|client| client.mobile_device_id.as_ref() == Some(&device.id))})
            })
            .collect();
        let mut agents = json!({"working":0,"waiting":0,"blocked":0,"done":0});
        for handle in self.sessions.keys() {
            if let Some(seen) = self.agent_presence.get(handle) {
                let state = seen.state.as_str();
                agents[state] = json!(agents[state].as_u64().unwrap_or_default() + 1);
            }
        }
        Ok(json!({"kind":"health",
            "host":{"version":runtime_build_info::version(),
                "commit":runtime_build_info::build().unwrap_or("unknown"),
                "startedAt":started,"uptimeSeconds":(Utc::now() - started).num_seconds().max(0)},
            "relay":{"state":relay["state"],"connectedAt":relay["connectedAt"],
                "lastActivityAt":relay["lastActivityAt"],
                "lastError":relay["lastError"].as_str().map(clean)},
            "mobileGatewayRunning":self.mobile_gateway.is_some(),
            "connectedApps":apps,"connectedPhones":phones,
            "pairedDevices":paired,"pairedDeviceCount":devices.len(),
            "terminals":{"open":self.sessions.values().filter(|session| session.running()).count(),
                "agents":agents}}))
    }

    pub(super) fn finish_management_lookup(
        &self,
        client_id: u64,
        request_id: i64,
        lease: ManagementSearchLease,
        result: HostResult<Value>,
    ) {
        // Told even when nobody waits for the answer any more.
        let saved = result.as_ref().is_ok_and(|result| {
            result["kind"] == branch_favorites_tool::KIND && result["changed"] == true
        });
        if saved {
            self.broadcast_authenticated(event("gitFavoritesChanged", json!({})));
        }
        if self.require_auth(client_id).is_ok() {
            let result = if lease.is_current() {
                result
            } else {
                Err(denied())
            };
            self.finish_deferred_request(client_id, request_id, result);
        }
    }
}
