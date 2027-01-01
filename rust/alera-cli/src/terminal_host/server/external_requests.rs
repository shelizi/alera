//! What the apps ask about external Agents. Only a local client opens or
//! widens access. A phone or browser reads it and turns it off.

use std::collections::HashMap;

use alera_core::runtime::{
    tracked_secret_files, ExternalAgentChoice, ExternalProject, MAX_EXTERNAL_AGENT_CONCURRENT,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::terminal_host::external_agent::drain_worktree_locks;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{event, ok_response};

use super::peer_access_requests::stored;
use super::{ClientKind, ServerActor, ServerCommand};

const MAX_GLOBS: usize = 100;
const MAX_GLOB_CHARS: usize = 200;
const MAX_NAME_CHARS: usize = 40;

pub(super) fn is_external_request(request_type: &str) -> bool {
    matches!(
        request_type,
        "external.access"
            | "external.audit"
            | "external.confirmGrant"
            | "external.revokeAgent"
            | "external.revokeGrant"
            | "external.setAccess"
            | "external.updateAgent"
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetAccess {
    expected_revision: i64,
    enabled: bool,
    projects: Vec<SharedProject>,
    deny_globs: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SharedProject {
    project_id: String,
    allow_write: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConfirmGrant {
    grant_id: String,
    agent_id: Option<String>,
    display_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GrantName {
    grant_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AgentName {
    agent_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateAgent {
    agent_id: String,
    display_name: Option<String>,
    max_concurrent: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Audit {
    before: Option<i64>,
    limit: i64,
}

fn read<T: for<'de> Deserialize<'de>>(payload: &Value) -> HostResult<T> {
    serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid external access request."))
}

fn name(value: &str) -> HostResult<&str> {
    let value = value.trim();
    let length = value.chars().count();
    if length == 0 || length > MAX_NAME_CHARS || value.chars().any(char::is_control) {
        return Err(HostError::format("The name takes 1 to 40 characters."));
    }
    Ok(value)
}

impl ServerActor {
    pub(super) async fn handle_external_request(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<()> {
        self.require_auth(client_id)?;
        let client = self.clients.get(&client_id);
        if !client.is_some_and(|client| client.kind == ClientKind::Local) {
            return Err(HostError::unauthorized(
                "External Agents can be managed only in the desktop app.",
            ));
        }
        let store = self.runtime_store.clone();
        // Whether access may have become narrower.
        let mut narrowed = false;
        let result = match request_type {
            "external.access" => self.external_view(true).await?,
            "external.audit" => {
                let query: Audit = read(payload)?;
                let items = store
                    .external_audit(query.before, query.limit)
                    .await
                    .map_err(stored)?;
                json!({ "items": items })
            }
            "external.setAccess" => {
                self.set_external_access(read(payload)?).await?;
                narrowed = true;
                self.external_view(true).await?
            }
            "external.confirmGrant" => {
                let confirm: ConfirmGrant = read(payload)?;
                let choice = match (confirm.agent_id, confirm.display_name) {
                    (Some(agent), None) => ExternalAgentChoice::Existing(agent),
                    (None, Some(display_name)) => ExternalAgentChoice::New {
                        agent_id: format!("ext_{}", uuid::Uuid::new_v4().simple()),
                        display_name: name(&display_name)?.to_owned(),
                    },
                    _ => {
                        return Err(HostError::format(
                            "Name an existing Agent or a new one, not both.",
                        ))
                    }
                };
                store
                    .confirm_external_grant(&confirm.grant_id, choice, Utc::now())
                    .await
                    .map_err(stored)?;
                narrowed = true;
                self.external_view(true).await?
            }
            "external.revokeGrant" => {
                let grant: GrantName = read(payload)?;
                store
                    .revoke_external_grant(&grant.grant_id, Utc::now())
                    .await
                    .map_err(stored)?;
                narrowed = true;
                self.external_view(true).await?
            }
            "external.revokeAgent" => {
                let agent: AgentName = read(payload)?;
                store
                    .revoke_external_agent(&agent.agent_id, Utc::now())
                    .await
                    .map_err(stored)?;
                narrowed = true;
                self.external_view(true).await?
            }
            "external.updateAgent" => {
                let update: UpdateAgent = read(payload)?;
                if update
                    .max_concurrent
                    .is_some_and(|max| max == 0 || max > MAX_EXTERNAL_AGENT_CONCURRENT)
                {
                    return Err(HostError::format("Work at once takes 1 to 4."));
                }
                let display_name = update.display_name.as_deref().map(name).transpose()?;
                store
                    .update_external_agent(&update.agent_id, display_name, update.max_concurrent)
                    .await
                    .map_err(stored)?
                    .ok_or_else(|| HostError::state("There is no such external Agent."))?;
                self.external_view(true).await?
            }
            _ => return Err(HostError::format("Unknown external access request.")),
        };
        if !matches!(request_type, "external.access" | "external.audit") {
            self.external_changed().await;
        }
        if narrowed {
            // Answered once the changes that had begun are done, and never by
            // holding up the Host.
            let inbox = self.inbox.clone();
            tokio::spawn(async move {
                drain_worktree_locks().await;
                let _ = inbox.send(ServerCommand::ExternalReply {
                    client_id,
                    request_id,
                    result,
                });
            });
        } else {
            self.client_write(client_id, ok_response(request_id, result));
        }
        Ok(())
    }

    /// `externalAccess` and `disableExternalAccess` of a phone, after its
    /// access to the management requests was checked.
    pub(super) async fn handle_mobile_external(
        &mut self,
        method: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        if method == "externalAccess" {
            return self.external_view(false).await;
        }
        match payload.get("agentId") {
            Some(agent) => {
                let agent = agent
                    .as_str()
                    .ok_or_else(|| HostError::format("Invalid external access request."))?;
                self.runtime_store
                    .revoke_external_agent(agent, Utc::now())
                    .await
                    .map_err(stored)?;
            }
            None => self
                .runtime_store
                .disable_external_access()
                .await
                .map_err(stored)?,
        }
        self.external_changed().await;
        Ok(json!({}))
    }

    pub(super) async fn external_changed(&mut self) {
        self.broadcast_authenticated(event("externalAccessChanged", json!({})));
        self.apply_external_access().await;
    }

    async fn set_external_access(&mut self, request: SetAccess) -> HostResult<()> {
        if request.deny_globs.len() > MAX_GLOBS
            || request
                .deny_globs
                .iter()
                .any(|glob| glob.is_empty() || glob.chars().count() > MAX_GLOB_CHARS)
        {
            return Err(HostError::format("The deny list is too long."));
        }
        let mut projects = Vec::new();
        for shared in request.projects {
            let blocked = self.external_blocked_reason(&shared.project_id).await?;
            if let Some(reason) = blocked {
                return Err(HostError::state(reason));
            }
            projects.push(ExternalProject {
                project_id: shared.project_id,
                allow_write: shared.allow_write,
            });
        }
        self.runtime_store
            .set_external_access(
                request.expected_revision,
                request.enabled,
                &projects,
                &request.deny_globs,
                Utc::now(),
            )
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("External access changed. Read it again."))?;
        Ok(())
    }

    /// Why a project cannot be shared, for the user of this computer.
    async fn external_blocked_reason(&self, project_id: &str) -> HostResult<Option<String>> {
        let project = self
            .runtime_store
            .find_project(project_id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("There is no such project."))?;
        let path = std::path::PathBuf::from(&project.repo_path);
        let files = tokio::task::spawn_blocking(move || tracked_secret_files(&path))
            .await
            .map_err(|_| HostError::state("The project could not be checked."))?;
        Ok(match files {
            Err(_) => Some(format!("{}: not a readable git repository.", project.name)),
            Ok(files) if files.is_empty() => None,
            Ok(files) => Some(format!(
                "{}: version control holds keys or credentials: {}",
                project.name,
                files.join(", ")
            )),
        })
    }

    /// `external.access`. A phone gets the same without the deny list.
    async fn external_view(&self, local: bool) -> HostResult<Value> {
        let store = &self.runtime_store;
        let settings = store.external_settings().await.map_err(stored)?;
        let grants = store.external_grants(Utc::now()).await.map_err(stored)?;
        let mut active: HashMap<&str, _> = HashMap::new();
        let mut pending = Vec::new();
        for grant in &grants {
            match grant.agent_id.as_deref() {
                Some(agent) if grant.state == "active" => {
                    active.insert(agent, grant);
                }
                _ => pending.push(json!({
                    "grantId": grant.grant_id,
                    "clientName": grant.client_name,
                    "access": if grant.can_write { "write" } else { "read" },
                    "firstSeenAt": grant.first_seen_at,
                })),
            }
        }
        let agents: Vec<Value> = store
            .external_agents()
            .await
            .map_err(stored)?
            .into_iter()
            .map(|agent| {
                let grant = active.get(agent.agent_id.as_str());
                json!({
                    "agentId": agent.agent_id,
                    "displayName": agent.display_name,
                    "access": if agent.can_write { "write" } else { "read" },
                    "maxConcurrent": agent.max_concurrent,
                    "lastSeenAt": grant.map(|grant| grant.last_seen_at),
                    "revoked": agent.revoked,
                    "grant": grant.map(|grant| json!({
                        "grantId": grant.grant_id,
                        "clientName": grant.client_name,
                    })),
                })
            })
            .collect();
        let mut projects = Vec::new();
        for project in store.external_projects().await.map_err(stored)? {
            // A project that is gone is still listed, so it can be removed.
            let blocked = self
                .external_blocked_reason(&project.project_id)
                .await
                .unwrap_or_else(|_| Some("The project is not available.".to_owned()));
            let mut row = json!({
                "projectId": project.project_id,
                "allowWrite": project.allow_write,
            });
            if let Some(reason) = blocked.filter(|_| local) {
                row["blockedReason"] = json!(reason);
            }
            projects.push(row);
        }
        let mut view = json!({
            "enabled": settings.enabled,
            "revision": settings.revision,
            "relayState": self.account_push.relay_status["state"],
            "projects": projects,
            "agents": agents,
            "pendingGrants": pending,
        });
        if local {
            view["denyGlobs"] = json!(settings.deny_globs);
        }
        Ok(view)
    }
}

#[cfg(test)]
#[path = "external_requests_tests.rs"]
mod tests;
