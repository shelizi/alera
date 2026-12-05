use alera_core::runtime::RuntimeStore;
use serde_json::Value;
use std::path::PathBuf;

use crate::agent_session_history_service::HistorySearchState;
use crate::project_management::list_host_directory;
use crate::terminal_host::host_error::{HostError, HostResult};

use super::agent_session_history_requests::AgentSessionHistoryRequestHandler;
use super::deferred_request_scheduler::DeferredRequestScheduler;
use super::project_requests::{load_effective_project_config, load_project_branches};
use super::request_route_policy::DeferredReadRoute;
use super::requests::require_string_key;
use super::workspace_sidebar_requests::load_workspace_repository_web_url;

pub(super) struct DeferredReadRequestHandler {
    runtime_store: RuntimeStore,
    scheduler: DeferredRequestScheduler,
    runtime_dir: PathBuf,
    history_search_state: HistorySearchState,
}

impl DeferredReadRequestHandler {
    pub(super) fn new(
        runtime_store: RuntimeStore,
        scheduler: DeferredRequestScheduler,
        runtime_dir: PathBuf,
        history_search_state: HistorySearchState,
    ) -> Self {
        Self {
            runtime_store,
            scheduler,
            runtime_dir,
            history_search_state,
        }
    }

    pub(super) fn start(
        &self,
        route: DeferredReadRoute,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<()> {
        match route {
            DeferredReadRoute::MobileAgentTerminalCatalog => self.scheduler.schedule(
                client_id,
                request_id,
                request_type,
                super::mobile_agent_terminal_requests::catalog(self.runtime_store.clone()),
            ),
            DeferredReadRoute::AgentHistorySearch | DeferredReadRoute::AgentHistoryClear => {
                let handler = AgentSessionHistoryRequestHandler::new(
                    self.runtime_store.clone(),
                    self.runtime_dir.clone(),
                    self.history_search_state.clone(),
                );
                let search_payload = payload.clone();
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        match route {
                            DeferredReadRoute::AgentHistorySearch => {
                                handler.search(&search_payload).await
                            }
                            DeferredReadRoute::AgentHistoryClear => handler.clear().await,
                            _ => unreachable!(),
                        }
                    })
            }
            DeferredReadRoute::ProjectConfigEffective => {
                let project_id = require_string_key(payload, "projectId")?.to_string();
                self.scheduler.schedule(
                    client_id,
                    request_id,
                    request_type,
                    load_effective_project_config(self.runtime_store.clone(), project_id),
                )
            }
            DeferredReadRoute::ProjectBranchesList => {
                let project_id = require_string_key(payload, "projectId")?.to_string();
                self.scheduler.schedule(
                    client_id,
                    request_id,
                    request_type,
                    load_project_branches(self.runtime_store.clone(), project_id),
                )
            }
            DeferredReadRoute::WorkspaceRepositoryWebUrl => {
                let workspace_id = require_string_key(payload, "workspaceId")?.to_string();
                self.scheduler.schedule(
                    client_id,
                    request_id,
                    request_type,
                    load_workspace_repository_web_url(self.runtime_store.clone(), workspace_id),
                )
            }
            DeferredReadRoute::HostDirectoryList => {
                let path = require_string_key(payload, "path")?.to_string();
                self.scheduler
                    .schedule_blocking(client_id, request_id, request_type, move || {
                        let entries = list_host_directory(&path)
                            .map_err(|error| HostError::state(error.to_string()))?;
                        serde_json::to_value(entries)
                            .map_err(|error| HostError::state(error.to_string()))
                    })
            }
        }
    }

    pub(super) async fn execute_inline(
        &self,
        route: DeferredReadRoute,
        payload: &Value,
    ) -> HostResult<Value> {
        match route {
            DeferredReadRoute::MobileAgentTerminalCatalog => {
                super::mobile_agent_terminal_requests::catalog(self.runtime_store.clone()).await
            }
            DeferredReadRoute::AgentHistorySearch => {
                AgentSessionHistoryRequestHandler::new(
                    self.runtime_store.clone(),
                    self.runtime_dir.clone(),
                    self.history_search_state.clone(),
                )
                .search(payload)
                .await
            }
            DeferredReadRoute::AgentHistoryClear => {
                AgentSessionHistoryRequestHandler::new(
                    self.runtime_store.clone(),
                    self.runtime_dir.clone(),
                    self.history_search_state.clone(),
                )
                .clear()
                .await
            }
            DeferredReadRoute::ProjectConfigEffective => {
                let project_id = require_string_key(payload, "projectId")?.to_string();
                load_effective_project_config(self.runtime_store.clone(), project_id).await
            }
            DeferredReadRoute::ProjectBranchesList => {
                let project_id = require_string_key(payload, "projectId")?.to_string();
                load_project_branches(self.runtime_store.clone(), project_id).await
            }
            DeferredReadRoute::WorkspaceRepositoryWebUrl => {
                let workspace_id = require_string_key(payload, "workspaceId")?.to_string();
                load_workspace_repository_web_url(self.runtime_store.clone(), workspace_id).await
            }
            DeferredReadRoute::HostDirectoryList => {
                let path = require_string_key(payload, "path")?;
                let entries = list_host_directory(&path)
                    .map_err(|error| HostError::state(error.to_string()))?;
                serde_json::to_value(entries).map_err(|error| HostError::state(error.to_string()))
            }
        }
    }
}
