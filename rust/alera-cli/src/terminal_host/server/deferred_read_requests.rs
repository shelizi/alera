use alera_core::runtime::RuntimeStore;
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;

use crate::agent_session_history_service::HistorySearchState;
use crate::project_management::list_host_directory;
use crate::terminal_host::host_error::{HostError, HostResult};

use super::agent_session_history_requests::AgentSessionHistoryRequestHandler;
use super::deferred_request_scheduler::DeferredRequestScheduler;
use super::project_requests::{load_effective_project_config, load_project_branches};
use super::request_payloads::json_result;
use super::request_route_policy::DeferredReadRoute;
use super::requests::{
    git_favorites_error, load_runtime_settings_snapshot, require_string_key,
};
use super::workspace_sidebar_requests::load_workspace_repository_web_url;
use super::workspace_tab_requests::WorkspaceTabStoreHandler;

#[derive(Default)]
pub(super) struct DeferredReadActorSnapshot {
    pub(super) builtin_mcp_diagnostics: Option<Value>,
    pub(super) active_title_jobs: Option<HashSet<String>>,
}

pub(super) struct DeferredReadRequestHandler {
    runtime_store: RuntimeStore,
    scheduler: DeferredRequestScheduler,
    runtime_dir: PathBuf,
    history_search_state: HistorySearchState,
    actor_snapshot: DeferredReadActorSnapshot,
}

impl DeferredReadRequestHandler {
    pub(super) fn new(
        runtime_store: RuntimeStore,
        scheduler: DeferredRequestScheduler,
        runtime_dir: PathBuf,
        history_search_state: HistorySearchState,
        actor_snapshot: DeferredReadActorSnapshot,
    ) -> Self {
        Self {
            runtime_store,
            scheduler,
            runtime_dir,
            history_search_state,
            actor_snapshot,
        }
    }

    pub(super) fn start(
        self,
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
                super::mobile_agent_terminal_requests::catalog(self.runtime_store),
            ),
            DeferredReadRoute::AgentHistorySearch | DeferredReadRoute::AgentHistoryClear => {
                let handler = AgentSessionHistoryRequestHandler::new(
                    self.runtime_store,
                    self.runtime_dir,
                    self.history_search_state,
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
                    load_effective_project_config(self.runtime_store, project_id),
                )
            }
            DeferredReadRoute::ProjectBranchesList => {
                let project_id = require_string_key(payload, "projectId")?.to_string();
                self.scheduler.schedule(
                    client_id,
                    request_id,
                    request_type,
                    load_project_branches(self.runtime_store, project_id),
                )
            }
            DeferredReadRoute::WorkspaceRepositoryWebUrl => {
                let workspace_id = require_string_key(payload, "workspaceId")?.to_string();
                self.scheduler.schedule(
                    client_id,
                    request_id,
                    request_type,
                    load_workspace_repository_web_url(self.runtime_store, workspace_id),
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
            DeferredReadRoute::DesktopSettingsGet => {
                let diagnostics = self
                    .actor_snapshot
                    .builtin_mcp_diagnostics
                    .unwrap_or(Value::Null);
                let store = self.runtime_store;
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        let mut snapshot = store
                            .desktop_shared_settings_snapshot()
                            .await
                            .map_err(|error| HostError::state(error.to_string()))?;
                        snapshot["builtinMcpDiagnostics"] = diagnostics;
                        Ok(snapshot)
                    })
            }
            DeferredReadRoute::RuntimeSettingsGet => self.scheduler.schedule(
                client_id,
                request_id,
                request_type,
                load_runtime_settings_snapshot(self.runtime_store),
            ),
            DeferredReadRoute::GitFavoritesGet => {
                let store = self.runtime_store;
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        store
                            .git_favorites_snapshot()
                            .await
                            .map_err(git_favorites_error)
                    })
            }
            DeferredReadRoute::GitFavoritesForWorkspace => {
                let root = payload["rootPath"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing registered workspace path"))?
                    .to_string();
                let store = self.runtime_store;
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        store
                            .git_favorites_for_workspace(&root)
                            .await
                            .map_err(git_favorites_error)
                    })
            }
            DeferredReadRoute::GitFavoritesForDirectory => {
                let root = payload["rootPath"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing registered workspace path"))?
                    .to_string();
                let directory = payload["directory"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing relative Git directory"))?
                    .to_string();
                let store = self.runtime_store;
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        store
                            .git_favorites_for_directory(&root, Some(&directory))
                            .await
                            .map_err(git_favorites_error)
                    })
            }
            DeferredReadRoute::ProjectList => {
                let store = self.runtime_store;
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        json_result(store.list_projects().await)
                    })
            }
            DeferredReadRoute::WorkspaceListAll => {
                let store = self.runtime_store;
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        json_result(store.list_all_workspaces().await)
                    })
            }
            DeferredReadRoute::WorkspaceSectionList => {
                let store = self.runtime_store;
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        serde_json::to_value(
                            store
                                .list_workspace_sections()
                                .await
                                .map_err(|error| HostError::state(error.to_string()))?,
                        )
                        .map_err(|error| HostError::state(error.to_string()))
                    })
            }
            DeferredReadRoute::WorkspaceTagList => {
                let store = self.runtime_store;
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        json_result(store.list_tags().await)
                    })
            }
            DeferredReadRoute::TabPinList => {
                let workspace_id = require_string_key(payload, "workspaceId")?;
                let include_title_generation =
                    payload.get("includeTitleGeneration").and_then(Value::as_bool) == Some(true);
                let include_titles =
                    payload.get("includeTitles").and_then(Value::as_bool) == Some(true);
                let active_title_jobs = self.actor_snapshot.active_title_jobs.unwrap_or_default();
                let store = self.runtime_store;
                self.scheduler
                    .schedule(client_id, request_id, request_type, async move {
                        let handler = WorkspaceTabStoreHandler::new(&store);
                        if include_title_generation {
                            handler
                                .list_title_generation_presentations(&workspace_id, |id| {
                                    active_title_jobs.contains(id)
                                })
                                .await
                        } else if include_titles {
                            handler.list_presentations(&workspace_id).await
                        } else {
                            handler.list_pins(&workspace_id).await
                        }
                    })
            }
        }
    }

    pub(super) async fn execute_inline(
        self,
        route: DeferredReadRoute,
        payload: &Value,
    ) -> HostResult<Value> {
        match route {
            DeferredReadRoute::MobileAgentTerminalCatalog => {
                super::mobile_agent_terminal_requests::catalog(self.runtime_store).await
            }
            DeferredReadRoute::AgentHistorySearch => {
                AgentSessionHistoryRequestHandler::new(
                    self.runtime_store,
                    self.runtime_dir,
                    self.history_search_state,
                )
                .search(payload)
                .await
            }
            DeferredReadRoute::AgentHistoryClear => {
                AgentSessionHistoryRequestHandler::new(
                    self.runtime_store,
                    self.runtime_dir,
                    self.history_search_state,
                )
                .clear()
                .await
            }
            DeferredReadRoute::ProjectConfigEffective => {
                let project_id = require_string_key(payload, "projectId")?.to_string();
                load_effective_project_config(self.runtime_store, project_id).await
            }
            DeferredReadRoute::ProjectBranchesList => {
                let project_id = require_string_key(payload, "projectId")?.to_string();
                load_project_branches(self.runtime_store, project_id).await
            }
            DeferredReadRoute::WorkspaceRepositoryWebUrl => {
                let workspace_id = require_string_key(payload, "workspaceId")?.to_string();
                load_workspace_repository_web_url(self.runtime_store, workspace_id).await
            }
            DeferredReadRoute::HostDirectoryList => {
                let path = require_string_key(payload, "path")?;
                let entries = list_host_directory(&path)
                    .map_err(|error| HostError::state(error.to_string()))?;
                serde_json::to_value(entries).map_err(|error| HostError::state(error.to_string()))
            }
            DeferredReadRoute::DesktopSettingsGet => {
                let mut snapshot = self
                    .runtime_store
                    .desktop_shared_settings_snapshot()
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                snapshot["builtinMcpDiagnostics"] = self
                    .actor_snapshot
                    .builtin_mcp_diagnostics
                    .unwrap_or(Value::Null);
                Ok(snapshot)
            }
            DeferredReadRoute::RuntimeSettingsGet => {
                load_runtime_settings_snapshot(self.runtime_store).await
            }
            DeferredReadRoute::GitFavoritesGet => self
                .runtime_store
                .git_favorites_snapshot()
                .await
                .map_err(git_favorites_error),
            DeferredReadRoute::GitFavoritesForWorkspace => {
                let root = payload["rootPath"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing registered workspace path"))?;
                self.runtime_store
                    .git_favorites_for_workspace(root)
                    .await
                    .map_err(git_favorites_error)
            }
            DeferredReadRoute::GitFavoritesForDirectory => {
                let root = payload["rootPath"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing registered workspace path"))?;
                let directory = payload["directory"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing relative Git directory"))?;
                self.runtime_store
                    .git_favorites_for_directory(root, Some(directory))
                    .await
                    .map_err(git_favorites_error)
            }
            DeferredReadRoute::ProjectList => {
                json_result(self.runtime_store.list_projects().await)
            }
            DeferredReadRoute::WorkspaceListAll => {
                json_result(self.runtime_store.list_all_workspaces().await)
            }
            DeferredReadRoute::WorkspaceSectionList => serde_json::to_value(
                self.runtime_store
                    .list_workspace_sections()
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?,
            )
            .map_err(|error| HostError::state(error.to_string())),
            DeferredReadRoute::WorkspaceTagList => {
                json_result(self.runtime_store.list_tags().await)
            }
            DeferredReadRoute::TabPinList => {
                let workspace_id = require_string_key(payload, "workspaceId")?;
                let handler = WorkspaceTabStoreHandler::new(&self.runtime_store);
                if payload.get("includeTitleGeneration").and_then(Value::as_bool) == Some(true) {
                    let active_title_jobs =
                        self.actor_snapshot.active_title_jobs.unwrap_or_default();
                    handler
                        .list_title_generation_presentations(&workspace_id, |id| {
                            active_title_jobs.contains(id)
                        })
                        .await
                } else if payload.get("includeTitles").and_then(Value::as_bool) == Some(true) {
                    handler.list_presentations(&workspace_id).await
                } else {
                    handler.list_pins(&workspace_id).await
                }
            }
        }
    }
}
