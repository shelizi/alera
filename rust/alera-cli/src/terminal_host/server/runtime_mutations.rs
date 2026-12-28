use alera_core::runtime::RuntimeStore;
use serde_json::{json, Value};

use crate::hosted_review_retention;
use crate::managed_workspace::{
    remove_managed_workspace, switch_observed_managed_workspace_branch, validate_managed_workspace_removal,
    ManagedWorkspaceRemoveRequest, ManagedWorkspaceSwitchBranchRequest, ObservedWorkspaceBranch, UnmergedBranch,
};
use crate::terminal_host::host_error::{HostError, HostResult};

use super::terminal_tab_transfer::invalid_transfer_receipt_marker;

#[path = "runtime_mutation_hosted_review_retention.rs"]
mod hosted_review_retentions;
#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(crate) enum RuntimeMutationRequest {
    RemoveProject {
        project_id: String,
    },
    RemoveWorkspace {
        workspace_id: String,
        cascade_tabs: bool,
    },
    RemoveProjectWorkspaces {
        project_id: String,
    },
    RemoveManagedWorkspace {
        request: ManagedWorkspaceRemoveRequest,
    },
    SwitchWorkspaceBranch {
        request: ManagedWorkspaceSwitchBranchRequest,
        observed: Option<ObservedWorkspaceBranch>,
    },
    CheckoutRemoteBranch {
        payload: Value,
    },
    RemoveTab {
        tab_id: String,
        expected_workspace_id: Option<String>,
        expected_transfer_mutation_id: Option<String>,
        /// A per-view capability, not the runtime-mutation connection id.
        expected_view_lease_id: Option<String>,
    },
    RemoveWorkspaceTabs {
        workspace_id: String,
    },
    SleepWorkspace {
        workspace_id: String,
    },
    ArchiveWorkspace {
        workspace_id: String,
    },
}

pub(crate) struct RuntimeMutationCompletion {
    pub(super) response: Value,
    pub(super) effect: RuntimeMutationEffect,
    pub(super) closed_tab_ids: Vec<String>,
}

pub(crate) struct RuntimeMutationOutcome {
    pub(crate) result: HostResult<RuntimeMutationCompletion>,
    pub(super) ended_pointer_tab_ids: Vec<String>,
    pub(super) closed_session_tab_ids: Vec<String>,
    pub(super) committed_tab_ids: Vec<String>,
    pub(super) effect_on_error: Option<RuntimeMutationEffect>,
    pub(super) stopped_workspace_tab_ids: Vec<String>,
    pub(super) pending_workspace_shutdown: Option<
        Box<(
            String,
            crate::terminal_host::session::workspace_shutdown::WorkspaceShutdown,
        )>,
    >,
}

pub(crate) struct RuntimeMutationFinished {
    pub(crate) client_id: u64,
    pub(crate) request_id: i64,
    pub(crate) outcome: RuntimeMutationOutcome,
}

pub(super) enum RuntimeMutationEffect {
    ProjectRemoved {
        project_id: String,
        workspace_ids: Vec<String>,
    },
    WorkspaceRemoved {
        workspace_id: String,
    },
    ProjectWorkspacesRemoved {
        project_id: String,
        workspace_ids: Vec<String>,
    },
    ManagedWorkspaceRemoved {
        project_id: String,
        workspace_id: String,
        tab_ids: Vec<String>,
    },
    WorkspaceBranchSwitched {
        project_id: String,
        workspace_id: String,
    },
    TabRemoved {
        tab_id: String,
        workspace_id: Option<String>,
    },
    WorkspaceTabsRemoved {
        workspace_id: String,
    },
    WorkspaceSlept {
        workspace_id: String,
    },
    WorkspaceArchived {
        workspace_id: String,
        changed: bool,
    },
}

pub(super) async fn preflight_runtime_mutation(
    runtime_store: &RuntimeStore,
    request: &RuntimeMutationRequest,
) -> HostResult<()> {
    if let RuntimeMutationRequest::RemoveManagedWorkspace { request } = request {
        validate_managed_workspace_removal(runtime_store, request)
            .await
            .map_err(managed_workspace_removal_error)?;
    }
    Ok(())
}

pub(super) async fn run_runtime_mutation(
    runtime_store: RuntimeStore,
    request: RuntimeMutationRequest,
) -> RuntimeMutationOutcome {
    let hosted_review_retentions =
        hosted_review_retentions::for_request(&runtime_store, &request).await;
    let committed_tab_ids = Vec::new();
    let mut effect_on_error = None;
    let result = async {
        match request {
            RuntimeMutationRequest::RemoveProject { project_id } => {
                let workspace_ids = workspace_ids_for_project(&runtime_store, &project_id).await?;
                runtime_store
                    .remove_project(&project_id)
                    .await
                    .map_err(runtime_store_error)?;
                Ok(RuntimeMutationCompletion {
                    response: json!({}),
                    effect: RuntimeMutationEffect::ProjectRemoved {
                        project_id,
                        workspace_ids,
                    },
                    closed_tab_ids: Vec::new(),
                })
            }
            RuntimeMutationRequest::RemoveWorkspace {
                workspace_id,
                cascade_tabs,
            } => {
                runtime_store
                    .remove_workspace(&workspace_id, cascade_tabs)
                    .await
                    .map_err(runtime_store_error)?;
                Ok(RuntimeMutationCompletion {
                    response: json!({}),
                    effect: RuntimeMutationEffect::WorkspaceRemoved { workspace_id },
                    closed_tab_ids: Vec::new(),
                })
            }
            RuntimeMutationRequest::RemoveProjectWorkspaces { project_id } => {
                let workspace_ids = workspace_ids_for_project(&runtime_store, &project_id).await?;
                runtime_store
                    .remove_workspaces_for_project(&project_id)
                    .await
                    .map_err(runtime_store_error)?;
                Ok(RuntimeMutationCompletion {
                    response: json!({}),
                    effect: RuntimeMutationEffect::ProjectWorkspacesRemoved {
                        project_id,
                        workspace_ids,
                    },
                    closed_tab_ids: Vec::new(),
                })
            }
            RuntimeMutationRequest::RemoveManagedWorkspace { request } => {
                let workspace_id = request.id.clone();
                let tab_ids = runtime_store.list_workspace_tabs(&workspace_id).await
                    .map_err(runtime_store_error)?
                    .into_iter().map(|tab| tab.id).collect();
                let workspace = remove_managed_workspace(&runtime_store, request)
                    .await
                    .map_err(managed_workspace_removal_error)?;
                let project_id = workspace.project_id.clone();
                Ok(RuntimeMutationCompletion {
                    response: serde_json::to_value(workspace).map_err(runtime_store_error)?,
                    effect: RuntimeMutationEffect::ManagedWorkspaceRemoved {
                        project_id,
                        workspace_id,
                        tab_ids,
                    },
                    closed_tab_ids: Vec::new(),
                })
            }
            RuntimeMutationRequest::SwitchWorkspaceBranch { request, observed } => {
                let workspace_id = request.id.clone();
                let workspace = switch_observed_managed_workspace_branch(&runtime_store, request, observed.as_ref())
                    .await
                    .map_err(runtime_store_error)?;
                let project_id = workspace.project_id.clone();
                Ok(RuntimeMutationCompletion {
                    response: serde_json::to_value(workspace).map_err(runtime_store_error)?,
                    effect: RuntimeMutationEffect::WorkspaceBranchSwitched {
                        project_id,
                        workspace_id,
                    },
                    closed_tab_ids: Vec::new(),
                })
            }
            RuntimeMutationRequest::CheckoutRemoteBranch { payload } => {
                let (workspace, mut receipt) = super::mobile_workspace_file_requests::apply_remote_checkout(&runtime_store, &payload).await?;
                let project_id = workspace.project_id.clone();
                let workspace_id = workspace.id.clone();
                receipt["workspace"] = serde_json::to_value(workspace).map_err(runtime_store_error)?;
                Ok(RuntimeMutationCompletion {
                    response: receipt,
                    effect: RuntimeMutationEffect::WorkspaceBranchSwitched { project_id, workspace_id },
                    closed_tab_ids: Vec::new(),
                })
            }
            RuntimeMutationRequest::RemoveTab {
                tab_id,
                expected_workspace_id,
                expected_transfer_mutation_id,
                expected_view_lease_id,
            } => {
                let existing = runtime_store
                    .find_workspace_tab(&tab_id)
                    .await
                    .map_err(runtime_store_error)?;
                if let Some(tab) = &existing {
                    if invalid_transfer_receipt_marker(tab) {
                        return Err(HostError::state(
                            "Transferred Terminal Tab has malformed receipt evidence. Preserve its persisted record until audited recovery.",
                        ));
                    }
                    // A -> B -> A can restore the original Workspace and Tab
                    // identifiers without restoring the closing window's
                    // original transfer revision. Every RemoveTab operation
                    // (including legacy Desktop callers) must carry the
                    // *observed* latest receipt for a transferred terminal.
                    // Do not fetch the newest receipt on behalf of a stale
                    // view: that would silently authorize its deletion.
                    if tab.kind == "terminal"
                        && tab.payload["lastTerminalTabTransfer"].is_object()
                    {
                        let latest_receipt = tab.payload["lastTerminalTabTransfer"]["id"]
                            .as_str()
                            .filter(|value| !value.is_empty());
                        if latest_receipt.is_none()
                            || expected_transfer_mutation_id.as_deref() != latest_receipt
                        {
                            return Err(HostError::state(
                                "Transferred Terminal requires its last observed transfer receipt before removal. Refresh the tab and retry from its current workspace.",
                            ));
                        }
                    }
                    if expected_transfer_mutation_id.as_deref().is_some_and(|expected| {
                        tab.payload["lastTerminalTabTransfer"]["id"].as_str() != Some(expected)
                    }) {
                        // A -> B -> A returns to the same Workspace ID.
                        // A caller that supplied its observed receipt cannot
                        // remove the tab after a newer transfer took place.
                        return Err(HostError::state(
                            "Terminal transfer revision changed. Refresh the tab before removing it.",
                        ));
                    }
                    if expected_workspace_id
                        .as_deref()
                        .is_some_and(|expected| expected != tab.workspace_id.as_str())
                        || (tab.payload["lastTerminalTabTransfer"].is_object()
                            && expected_workspace_id.as_deref() != Some(tab.workspace_id.as_str()))
                    {
                        return Err(HostError::state(
                            "Tab moved to another workspace. Refresh before closing the terminal.",
                        ));
                    }
                }
                let workspace_id = existing.as_ref().map(|tab| tab.workspace_id.clone());
                if let Some(tab) = existing
                    .as_ref()
                    .filter(|tab| super::terminal_tab_transfer::has_transfer_recovery_evidence(tab))
                {
                    // The serialized Host Actor has already checked original
                    // running PTY generation, both Layouts, latest receipt,
                    // and the sole attached View token. Ordinary Store remove
                    // is intentionally forbidden for transferred evidence.
                    let expected_view = expected_view_lease_id.as_deref().ok_or_else(|| {
                        HostError::state(
                            "Transferred Terminal retirement needs its original attached View.",
                        )
                    })?;
                    let mutation = expected_transfer_mutation_id.as_deref().ok_or_else(|| {
                        HostError::state(
                            "Transferred Terminal retirement needs the last observed mutation.",
                        )
                    })?;
                    let owner = expected_workspace_id.as_deref().ok_or_else(|| {
                        HostError::state(
                            "Transferred Terminal retirement needs its current Workspace owner.",
                        )
                    })?;
                    let original_pty_token = tab.payload["lastTerminalTabTransfer"]
                        ["ptyInstanceToken"]
                        .as_str()
                        .ok_or_else(|| {
                            HostError::state(
                                "Transferred Terminal original PTY token is missing.",
                            )
                        })?;
                    let session = tab.payload["terminalSessionId"]
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .unwrap_or(&tab_id);
                    if tab.payload.get("lastTerminalTabExit").is_some() {
                        // The owning actor already required its *own* exit
                        // event, current Host generation, matching status
                        // and the only attached View before enqueuing this.
                        // The Store re-checks that exact persisted marker,
                        // receipt, Tab and both layouts in its write txn.
                        let observed_code = tab.payload["lastTerminalTabExit"]["exitCode"]
                            .as_i64()
                            .and_then(|code| i32::try_from(code).ok())
                            .ok_or_else(|| HostError::state(
                                "Original transferred PTY exit marker is unavailable."
                            ))?;
                        runtime_store
                            .remove_transferred_terminal_after_verified_original_exit(
                                &tab_id, session, owner, mutation,
                                original_pty_token, expected_view, observed_code,
                            )
                            .await
                            .map_err(runtime_store_error)?;
                    } else {
                        runtime_store
                            .remove_transferred_terminal_after_verified_live_view(
                                &tab_id, session, owner, mutation,
                                original_pty_token, expected_view,
                            )
                            .await
                            .map_err(runtime_store_error)?;
                    }
                } else {
                    runtime_store
                        .remove_workspace_tab(&tab_id)
                        .await
                        .map_err(runtime_store_error)?;
                }
                Ok(RuntimeMutationCompletion {
                    response: json!({}),
                    effect: RuntimeMutationEffect::TabRemoved {
                        tab_id,
                        workspace_id,
                    },
                    closed_tab_ids: Vec::new(),
                })
            }
            RuntimeMutationRequest::RemoveWorkspaceTabs { workspace_id } => {
                runtime_store
                    .sleep_workspace(&workspace_id)
                    .await
                    .map_err(runtime_store_error)?;
                Ok(RuntimeMutationCompletion {
                    response: json!({}),
                    effect: RuntimeMutationEffect::WorkspaceTabsRemoved { workspace_id },
                    closed_tab_ids: Vec::new(),
                })
            }
            RuntimeMutationRequest::ArchiveWorkspace { workspace_id } => {
                let changed = runtime_store.archive_workspace(&workspace_id).await.map_err(runtime_store_error)?;
                Ok(RuntimeMutationCompletion {
                    response: json!({"workspaceId": workspace_id, "archived": true}),
                    effect: RuntimeMutationEffect::WorkspaceArchived { workspace_id, changed },
                    closed_tab_ids: Vec::new(),
                })
            }
            RuntimeMutationRequest::SleepWorkspace { workspace_id } => {
                runtime_store
                    .sleep_workspace(&workspace_id)
                    .await
                    .map_err(runtime_store_error)?;
                effect_on_error = Some(RuntimeMutationEffect::WorkspaceSlept {
                    workspace_id: workspace_id.clone(),
                });
                record_sleep_activity(&runtime_store, &workspace_id).await?;
                Ok(RuntimeMutationCompletion {
                    response: json!({}),
                    effect: RuntimeMutationEffect::WorkspaceSlept { workspace_id },
                    closed_tab_ids: Vec::new(),
                })
            }
        }
    }
    .await;
    // An already archived replay retains any tabs created since the original
    // archive, including their hosted-review references.
    let committed_cleanup = result.as_ref().is_ok_and(|completion| {
        !matches!(&completion.effect, RuntimeMutationEffect::WorkspaceArchived { changed: false, .. })
    });
    if committed_cleanup || effect_on_error.is_some() {
        hosted_review_retention::release(hosted_review_retentions);
    }
    RuntimeMutationOutcome {
        result,
        ended_pointer_tab_ids: Vec::new(),
        closed_session_tab_ids: Vec::new(),
        committed_tab_ids,
        effect_on_error,
        stopped_workspace_tab_ids: Vec::new(),
        pending_workspace_shutdown: None,
    }
}

async fn record_sleep_activity(runtime_store: &RuntimeStore, workspace_id: &str) -> HostResult<()> {
    #[cfg(test)]
    if workspace_id == "force-activity-failure" {
        return Err(HostError::state("forced workspace activity failure"));
    }
    runtime_store
        .record_workspace_activity(workspace_id, chrono::Utc::now())
        .await
        .map_err(runtime_store_error)
}

async fn workspace_ids_for_project(
    runtime_store: &RuntimeStore,
    project_id: &str,
) -> HostResult<Vec<String>> {
    Ok(runtime_store
        .list_workspaces(project_id)
        .await
        .map_err(runtime_store_error)?
        .into_iter()
        .map(|workspace| workspace.id)
        .collect())
}

fn managed_workspace_removal_error(error: anyhow::Error) -> HostError {
    if let Some(unmerged) = error.downcast_ref::<UnmergedBranch>() {
        return HostError::conflict(
            "workspaceBranchNotMerged",
            unmerged.to_string(),
            json!({
                "branch": unmerged.branch,
                "tip": unmerged.tip,
                "commits": unmerged.commits,
            }),
        );
    }
    // Anyhow's normal Display hides the underlying Git/filesystem failure.
    HostError::state(format!("{error:#}"))
}

fn runtime_store_error(error: impl std::fmt::Display) -> HostError {
    HostError::state(error.to_string())
}
