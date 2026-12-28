use serde_json::Value;

use crate::managed_workspace::{
    ManagedWorkspaceRemoveRequest, ManagedWorkspaceSwitchBranchRequest, ObservedWorkspaceBranch,
};
use crate::terminal_host::host_error::HostResult;

use super::request_payloads::parse_payload;
use super::request_route_policy::{
    request_route_policy, RuntimeMutationPolicy, SerializedRuntimeMutation,
};
use super::requests::require_string_key;
use super::runtime_mutations::RuntimeMutationRequest;
use super::ServerActor;

impl ServerActor {
    pub(super) fn try_start_serialized_runtime_mutation(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        let RuntimeMutationPolicy::Serialized(kind) =
            request_route_policy(request_type).runtime_mutation
        else {
            return Ok(false);
        };

        self.require_auth(client_id)?;
        self.require_request_allowed(client_id, request_type)?;

        let request = match kind {
            SerializedRuntimeMutation::RemoveProject => RuntimeMutationRequest::RemoveProject {
                project_id: require_string_key(payload, "id")?,
            },
            SerializedRuntimeMutation::RemoveWorkspace => RuntimeMutationRequest::RemoveWorkspace {
                workspace_id: require_string_key(payload, "id")?,
                cascade_tabs: payload
                    .get("cascadeTabs")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            },
            SerializedRuntimeMutation::RemoveProjectWorkspaces => {
                RuntimeMutationRequest::RemoveProjectWorkspaces {
                    project_id: require_string_key(payload, "projectId")?,
                }
            }
            SerializedRuntimeMutation::RemoveManagedWorkspace => {
                let mut request = parse_payload::<ManagedWorkspaceRemoveRequest>(payload)?;
                if request_type == "workspace.removeManagedClean" {
                    request.expected_clean_path = Some(require_string_key(payload, "expectedCleanPath")?);
                    request.delete_branch = Some(false);
                    request.allow_external_worktree_removal = false;
                    request.force_delete_branch = false;
                }
                // Apps of every version may only remove a clean worktree. The
                // branch stays unless `remove_branch` asks, which older apps
                // do not know. Their `delete_branch` has no effect.
                let mobile = self
                    .clients
                    .get(&client_id)
                    .is_some_and(|client| client.kind == super::ClientKind::Mobile);
                if mobile || !request.force_delete_branch || request.delete_branch != Some(true) {
                    request.force_delete_branch = false;
                    request.delete_branch = Some(false);
                }
                RuntimeMutationRequest::RemoveManagedWorkspace {
                    request,
                }
            }
            SerializedRuntimeMutation::SwitchWorkspaceBranch => {
                RuntimeMutationRequest::SwitchWorkspaceBranch {
                    request: parse_payload::<ManagedWorkspaceSwitchBranchRequest>(payload)?,
                    observed: if request_type == "mobile.workspace.switchBranch" {
                        Some(parse_payload::<ObservedWorkspaceBranch>(payload)?)
                    } else { None },
                }
            }
            SerializedRuntimeMutation::CheckoutRemoteBranch => RuntimeMutationRequest::CheckoutRemoteBranch {
                payload: payload.clone(),
            },
            SerializedRuntimeMutation::RemoveTab => {
                let tab_id = require_string_key(payload, "id")?;
                RuntimeMutationRequest::RemoveTab {
                    tab_id,
                    expected_workspace_id: payload
                        .get("expectedWorkspaceId")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                        .map(str::to_owned),
                    expected_transfer_mutation_id: payload
                        .get("expectedTransferMutationId")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                        .map(str::to_owned),
                    expected_view_lease_id: payload
                        .get("expectedViewLeaseId")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty() && value.len() <= 128)
                        .map(str::to_owned),
                }
            }
            SerializedRuntimeMutation::RemoveWorkspaceTabs => {
                RuntimeMutationRequest::RemoveWorkspaceTabs {
                    workspace_id: require_string_key(payload, "workspaceId")?,
                }
            }
            SerializedRuntimeMutation::ArchiveWorkspace => RuntimeMutationRequest::ArchiveWorkspace {
                workspace_id: require_string_key(payload, "workspaceId")?,
            },
            SerializedRuntimeMutation::SleepWorkspace => RuntimeMutationRequest::SleepWorkspace {
                workspace_id: require_string_key(payload, "workspaceId")?,
            },
        };

        self.start_runtime_mutation(client_id, request_id, request);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_serialized_route_has_a_typed_mutation_kind() {
        let expected = [
            ("project.remove", SerializedRuntimeMutation::RemoveProject),
            (
                "workspace.remove",
                SerializedRuntimeMutation::RemoveWorkspace,
            ),
            (
                "workspace.removeForProject",
                SerializedRuntimeMutation::RemoveProjectWorkspaces,
            ),
            (
                "workspace.removeManaged",
                SerializedRuntimeMutation::RemoveManagedWorkspace,
            ),
            (
                "workspace.removeManagedClean",
                SerializedRuntimeMutation::RemoveManagedWorkspace,
            ),
            (
                "workspace.switchBranch",
                SerializedRuntimeMutation::SwitchWorkspaceBranch,
            ),
            ("mobile.workspace.switchBranch", SerializedRuntimeMutation::SwitchWorkspaceBranch),
            ("mobile.workspace.checkoutRemoteBranch", SerializedRuntimeMutation::CheckoutRemoteBranch),
            ("tab.remove", SerializedRuntimeMutation::RemoveTab),
            (
                "tab.removeForWorkspace",
                SerializedRuntimeMutation::RemoveWorkspaceTabs,
            ),
            ("workspace.sleep", SerializedRuntimeMutation::SleepWorkspace),
            ("workspace.archive", SerializedRuntimeMutation::ArchiveWorkspace),
        ];

        for (request_type, expected_kind) in expected {
            assert_eq!(
                request_route_policy(request_type).runtime_mutation,
                RuntimeMutationPolicy::Serialized(expected_kind),
                "{request_type}"
            );
        }
    }
}
