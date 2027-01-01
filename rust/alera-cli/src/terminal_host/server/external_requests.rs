//! What the apps ask about external Agents. Only a local client opens or
//! widens access. A phone or browser reads it and turns it off.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;

use alera_core::runtime::{
    last_secret_files, tracked_secret_files, ExternalAgentChoice, ExternalProject, RuntimeStore,
    MAX_EXTERNAL_AGENT_CONCURRENT,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::terminal_host::external_agent::{drain_worktree_locks, stop_command};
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
            | "external.commands"
            | "external.stopCommand"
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
    /// Absent from an older app, which then turns it off.
    #[serde(default)]
    allow_commands: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConfirmGrant {
    grant_id: String,
    #[serde(default)]
    access: Access,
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
    access: Option<Access>,
    display_name: Option<String>,
    max_concurrent: Option<u32>,
    allow_commands: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkName {
    assignment_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommandName {
    command_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Audit {
    before: Option<i64>,
    limit: i64,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Access {
    #[default]
    Read,
    Write,
}

impl Access {
    fn can_write(self) -> bool {
        matches!(self, Self::Write)
    }
}

/// Whether a view may read the repository indexes, which takes a while, or
/// only repeats what was read before.
#[derive(Clone, Copy)]
enum Scan {
    Now,
    LastKnown,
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
        match request_type {
            // Reading repository indexes never happens on the actor.
            "external.access" => {
                let relay = self.account_push.relay_status["state"].clone();
                self.answer_external(client_id, request_id, async move {
                    access_view(&store, relay, Some(Scan::Now)).await
                });
                return Ok(());
            }
            "external.setAccess" => {
                let request: SetAccess = read(payload)?;
                check_globs(&request.deny_globs)?;
                let relay = self.account_push.relay_status["state"].clone();
                let inbox = self.inbox.clone();
                self.answer_external(client_id, request_id, async move {
                    let scan = apply_set_access(&store, request).await?;
                    let _ = inbox.send(ServerCommand::ExternalAccessChanged);
                    drain_worktree_locks().await;
                    access_view(&store, relay, Some(scan)).await
                });
                return Ok(());
            }
            "external.audit" => {
                let query: Audit = read(payload)?;
                let items = store
                    .external_audit(query.before, query.limit)
                    .await
                    .map_err(stored)?;
                self.client_write(
                    client_id,
                    ok_response(request_id, json!({ "items": items })),
                );
                return Ok(());
            }
            "external.commands" => {
                let work: WorkName = read(payload)?;
                let items = store
                    .external_commands(&work.assignment_id, 50)
                    .await
                    .map_err(stored)?;
                self.client_write(
                    client_id,
                    ok_response(request_id, json!({ "items": items })),
                );
                return Ok(());
            }
            // Ending a group waits, which the Host's loop never does.
            "external.stopCommand" => {
                let command: CommandName = read(payload)?;
                self.answer_external(client_id, request_id, async move {
                    let stopped = stop_command(&command.command_id).await;
                    Ok(json!({ "stopped": stopped }))
                });
                return Ok(());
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
                    .confirm_external_grant(
                        &confirm.grant_id,
                        choice,
                        confirm.access.can_write(),
                        Utc::now(),
                    )
                    .await
                    .map_err(stored)?;
            }
            "external.revokeGrant" => {
                let grant: GrantName = read(payload)?;
                store
                    .revoke_external_grant(&grant.grant_id, Utc::now())
                    .await
                    .map_err(stored)?;
            }
            "external.revokeAgent" => {
                let agent: AgentName = read(payload)?;
                store
                    .revoke_external_agent(&agent.agent_id, Utc::now())
                    .await
                    .map_err(stored)?;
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
                    .update_external_agent(
                        &update.agent_id,
                        display_name,
                        update.access.map(Access::can_write),
                        update.max_concurrent,
                    )
                    .await
                    .map_err(stored)?
                    .ok_or_else(|| HostError::state("There is no such external Agent."))?;
                if let Some(allow) = update.allow_commands {
                    store
                        .set_external_agent_commands(&update.agent_id, allow)
                        .await
                        .map_err(stored)?;
                }
            }
            _ => return Err(HostError::format("Unknown external access request.")),
        }
        self.external_changed().await;
        let relay = self.account_push.relay_status["state"].clone();
        // Answered once the changes that had begun are done, and never by
        // holding up the Host.
        self.answer_external(client_id, request_id, async move {
            drain_worktree_locks().await;
            access_view(&store, relay, Some(Scan::LastKnown)).await
        });
        Ok(())
    }

    pub(super) fn answer_external(
        &self,
        client_id: u64,
        request_id: i64,
        work: impl Future<Output = HostResult<Value>> + Send + 'static,
    ) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let result = work.await;
            let _ = inbox.send(ServerCommand::ExternalReply {
                client_id,
                request_id,
                result,
            });
        });
    }

    /// `externalAccess` and `disableExternalAccess` of a phone, after its
    /// access to the management requests was checked.
    pub(super) async fn handle_mobile_external(
        &mut self,
        method: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        if method == "externalAccess" {
            let relay = self.account_push.relay_status["state"].clone();
            return access_view(&self.runtime_store, relay, None).await;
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
            None => {
                let before = self.runtime_store.external_settings().await;
                let before = before.map_err(stored)?.enabled;
                self.runtime_store
                    .disable_external_access()
                    .await
                    .map_err(stored)?;
                note_switch(before, false, SwitchedFrom::Phone);
            }
        }
        self.external_changed().await;
        Ok(json!({}))
    }

    pub(super) async fn external_changed(&mut self) {
        self.broadcast_authenticated(event("externalAccessChanged", json!({})));
        self.apply_external_access().await;
    }
}

#[derive(Clone, Copy)]
enum SwitchedFrom {
    /// The settings page of the desktop app.
    Settings,
    Phone,
}

/// What the log keeps when the main switch moves. Nothing else of the request.
fn switch_note(before: bool, after: bool, from: SwitchedFrom) -> Option<&'static str> {
    use SwitchedFrom::{Phone, Settings};
    (before != after).then_some(match (after, from) {
        (true, Settings) => "external Agent access was turned on in the settings page",
        (false, Settings) => "external Agent access was turned off in the settings page",
        (true, Phone) => "external Agent access was turned on from a phone",
        (false, Phone) => "external Agent access was turned off from a phone",
    })
}

/// The log line carries the time.
fn note_switch(before: bool, after: bool, from: SwitchedFrom) {
    if let Some(note) = switch_note(before, after, from) {
        tracing::info!("{note}");
    }
}

#[cfg(test)]
mod switch_tests {
    use super::*;

    #[test]
    fn only_a_change_of_the_switch_is_noted_with_its_source() {
        assert_eq!(switch_note(true, true, SwitchedFrom::Settings), None);
        assert_eq!(
            switch_note(false, true, SwitchedFrom::Settings),
            Some("external Agent access was turned on in the settings page")
        );
        assert_eq!(
            switch_note(true, false, SwitchedFrom::Phone),
            Some("external Agent access was turned off from a phone")
        );
    }
}

fn check_globs(globs: &[String]) -> HostResult<()> {
    if globs.len() > MAX_GLOBS
        || globs
            .iter()
            .any(|glob| glob.is_empty() || glob.chars().count() > MAX_GLOB_CHARS)
    {
        return Err(HostError::format("The deny list is too long."));
    }
    Ok(())
}

/// Turning access on checks every project. Otherwise only a project that is new
/// or may now be changed is checked, so that a file that appeared later never
/// stands in the way of closing or narrowing.
async fn apply_set_access(store: &RuntimeStore, request: SetAccess) -> HostResult<Scan> {
    let settings = store.external_settings().await.map_err(stored)?;
    let opening = request.enabled && !settings.enabled;
    let shared = store.external_projects().await.map_err(stored)?;
    let mut scan = Scan::LastKnown;
    let mut projects = Vec::new();
    for wanted in request.projects {
        let known = shared
            .iter()
            .find(|project| project.project_id == wanted.project_id);
        if opening || known.is_none_or(|project| wanted.allow_write && !project.allow_write) {
            if let Some(reason) = blocked_reason(store, &wanted.project_id, Scan::Now).await? {
                return Err(HostError::state(reason));
            }
            scan = Scan::Now;
        }
        projects.push(ExternalProject {
            project_id: wanted.project_id,
            allow_write: wanted.allow_write,
            allow_commands: wanted.allow_commands,
        });
    }
    // The revision refuses this when the projects changed since they were read.
    store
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
    note_switch(settings.enabled, request.enabled, SwitchedFrom::Settings);
    Ok(scan)
}

/// Why a project cannot be shared, for the user of this computer.
async fn blocked_reason(
    store: &RuntimeStore,
    project_id: &str,
    scan: Scan,
) -> HostResult<Option<String>> {
    let project = store
        .find_project(project_id)
        .await
        .map_err(stored)?
        .ok_or_else(|| HostError::state("There is no such project."))?;
    let path = PathBuf::from(&project.repo_path);
    let files = match scan {
        Scan::LastKnown => match last_secret_files(&path) {
            Some(files) => Ok(files),
            None => return Ok(None),
        },
        Scan::Now => tokio::task::spawn_blocking(move || tracked_secret_files(&path))
            .await
            .map_err(|_| HostError::state("The project could not be checked."))?,
    };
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

/// `external.access`. A phone passes no scan and gets neither the deny list
/// nor the reasons, so nothing is read from its projects.
async fn access_view(
    store: &RuntimeStore,
    relay_state: Value,
    local: Option<Scan>,
) -> HostResult<Value> {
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
                "allowCommands": agent.allow_commands,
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
        let mut row = json!({
            "projectId": project.project_id,
            "allowWrite": project.allow_write,
            "allowCommands": project.allow_commands,
        });
        if let Some(scan) = local {
            // A project that is gone is still listed, so it can be removed.
            let reason = blocked_reason(store, &project.project_id, scan)
                .await
                .unwrap_or_else(|_| Some("The project is not available.".to_owned()));
            if let Some(reason) = reason {
                row["blockedReason"] = json!(reason);
            }
        }
        projects.push(row);
    }
    let mut view = json!({
        "enabled": settings.enabled,
        "revision": settings.revision,
        "relayState": relay_state,
        "projects": projects,
        "agents": agents,
        "pendingGrants": pending,
    });
    if local.is_some() {
        view["denyGlobs"] = json!(settings.deny_globs);
    }
    Ok(view)
}

#[cfg(test)]
#[path = "external_requests_tests.rs"]
mod tests;
