//! Settings of connectors, for the desktop app of this computer. A secret goes
//! in and never comes out, and no request carries a channel or words to send:
//! the channel is a stored setting and the words are fixed.

use std::sync::Arc;

use alera_core::runtime::{Connector, RuntimeStore, SlackConfig};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::terminal_host::connectors::{
    is_slack_webhook, load_secret, skip_past_events, Outcome, SecretStore, SlackClient,
    SlackEndpoints, SystemSecrets, SLACK, TEST_WORDS,
};
use crate::terminal_host::diagnostics::redaction::register_secret;
use crate::terminal_host::host_error::{HostError, HostResult};

use super::peer_access_requests::stored;
use super::{ClientKind, ServerActor, ServerCommand};

const MAX_PROJECTS: usize = 200;
const MAX_NAME_CHARS: usize = 40;
const MAX_LABEL_CHARS: usize = 80;
const MAX_TOKEN_BYTES: usize = 300;

pub(super) fn is_connector_request(request_type: &str) -> bool {
    matches!(
        request_type,
        "connector.list" | "connector.set" | "connector.setSecret" | "connector.test"
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetConnector {
    connector_id: Option<String>,
    kind: String,
    name: String,
    enabled: bool,
    projects: Vec<String>,
    config: SlackConfig,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum SecretKind {
    UserToken,
    Webhook,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetSecret {
    connector_id: String,
    secret: SecretKind,
    value: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConnectorName {
    connector_id: String,
}

/// The messages never repeat what was sent, which may be a secret.
fn read<T: for<'de> Deserialize<'de>>(payload: Value) -> HostResult<T> {
    serde_json::from_value(payload).map_err(|_| HostError::format("Invalid connector request."))
}

/// An id of Slack: one of these letters, then capitals and digits.
fn slack_id(value: &str, first: &[char]) -> bool {
    (3..=32).contains(&value.len())
        && value.starts_with(first)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

pub(super) struct Connectors {
    pub(super) store: RuntimeStore,
    pub(super) secrets: Arc<dyn SecretStore>,
    pub(super) slack: SlackClient,
    pub(super) inbox: UnboundedSender<ServerCommand>,
}

impl Connectors {
    pub(super) async fn call(&self, request_type: &str, payload: Value) -> HostResult<Value> {
        match request_type {
            "connector.list" => self.list().await,
            "connector.set" => self.set(read(payload)?).await,
            "connector.setSecret" => self.set_secret(read(payload)?).await,
            "connector.test" => self.test(read(payload)?).await,
            _ => Err(HostError::format("Unknown connector request.")),
        }
    }

    async fn list(&self) -> HostResult<Value> {
        let connectors: Vec<Value> = self
            .store
            .connectors()
            .await
            .map_err(stored)?
            .into_iter()
            .map(|connector| {
                json!({"id":connector.id,"kind":connector.kind,"name":connector.name,
                    "enabled":connector.enabled,"projects":connector.projects,
                    "config":connector.config,
                    "hasUserToken":connector.token_ref.is_some(),
                    "hasWebhook":connector.webhook_ref.is_some(),
                    "problem":connector.problem,"notifyProblem":connector.notify_problem})
            })
            .collect();
        Ok(json!({ "connectors": connectors }))
    }

    async fn existing(&self, id: &str) -> HostResult<Connector> {
        self.store
            .connector(id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("There is no such connector."))
    }

    async fn set(&self, request: SetConnector) -> HostResult<Value> {
        let name = request.name.trim();
        let config = request.config;
        if request.kind != SLACK {
            return Err(HostError::format("Unknown kind of connector."));
        }
        if name.is_empty()
            || name.chars().count() > MAX_NAME_CHARS
            || config.channel_label.chars().count() > MAX_LABEL_CHARS
            || request.projects.len() > MAX_PROJECTS
        {
            return Err(HostError::format("The connector settings are too long."));
        }
        let channel = &config.channel_id;
        if !channel.is_empty() && !slack_id(channel, &['C', 'G']) {
            return Err(HostError::format(
                "Use the channel ID, which starts with C or G, not its name.",
            ));
        }
        let member = &config.dot_member_id;
        if !member.is_empty() && !slack_id(member, &['U', 'W']) {
            return Err(HostError::format("Use the member ID, which starts with U."));
        }
        let previous = match &request.connector_id {
            Some(id) => Some(self.existing(id).await?),
            None => None,
        };
        let has_token = previous
            .as_ref()
            .is_some_and(|connector| connector.token_ref.is_some());
        if request.enabled && (channel.is_empty() || member.is_empty() || !has_token) {
            return Err(HostError::state(
                "Set the token, the channel ID and the member ID before turning it on.",
            ));
        }
        let saved = Connector {
            id: previous.as_ref().map_or_else(
                || format!("con_{}", uuid::Uuid::new_v4().simple()),
                |connector| connector.id.clone(),
            ),
            kind: SLACK.to_owned(),
            name: name.to_owned(),
            enabled: request.enabled,
            projects: request.projects,
            config,
            token_ref: None,
            webhook_ref: None,
            problem: None,
            notify_problem: None,
        };
        let now = Utc::now();
        if saved.enabled {
            // Before it is saved as on, so the worker never sees the old events.
            let served: &[String] = previous
                .as_ref()
                .filter(|connector| connector.enabled)
                .map_or(&[], |connector| connector.projects.as_slice());
            let added: Vec<String> = saved
                .projects
                .iter()
                .filter(|project| !served.contains(project))
                .cloned()
                .collect();
            skip_past_events(&self.store, &saved.id, &added, now)
                .await
                .map_err(stored)?;
        }
        self.store
            .save_connector(&saved, now)
            .await
            .map_err(stored)?;
        self.changed();
        self.list().await
    }

    async fn set_secret(&self, request: SetSecret) -> HostResult<Value> {
        let value = request.value.trim().to_owned();
        register_secret(&value);
        let connector = self.existing(&request.connector_id).await?;
        let (part, valid) = match request.secret {
            SecretKind::UserToken => (
                "userToken",
                value.starts_with("xoxp-")
                    && value.len() <= MAX_TOKEN_BYTES
                    && value.bytes().all(|byte| byte.is_ascii_graphic()),
            ),
            SecretKind::Webhook => ("webhook", is_slack_webhook(&value)),
        };
        if !value.is_empty() && !valid {
            return Err(HostError::format(match request.secret {
                SecretKind::UserToken => "A user token starts with xoxp-.",
                SecretKind::Webhook => {
                    "A webhook address starts with https://hooks.slack.com/services/."
                }
            }));
        }
        let name = format!("{}:{part}", connector.id);
        let secrets = self.secrets.clone();
        let reference = (!value.is_empty()).then(|| name.clone());
        tokio::task::spawn_blocking(move || {
            if value.is_empty() {
                secrets.delete(&name)
            } else {
                secrets.save(&name, &value)
            }
        })
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or_else(|| HostError::state("The credential store of this computer refused."))?;
        match request.secret {
            SecretKind::UserToken => {
                self.store
                    .set_connector_token_ref(&connector.id, reference.as_deref())
                    .await
            }
            SecretKind::Webhook => {
                self.store
                    .set_connector_webhook_ref(&connector.id, reference.as_deref())
                    .await
            }
        }
        .map_err(stored)?;
        self.changed();
        self.list().await
    }

    /// One fixed sentence to the stored channel.
    async fn test(&self, request: ConnectorName) -> HostResult<Value> {
        let connector = self.existing(&request.connector_id).await?;
        let channel = &connector.config.channel_id;
        let token = load_secret(&self.secrets, connector.token_ref.as_deref()).await;
        let token = token.ok().flatten();
        let (false, Some(token)) = (channel.is_empty(), token) else {
            return Err(HostError::state("Set the token and the channel ID first."));
        };
        let problem = match self.slack.post_message(&token, channel, TEST_WORDS).await {
            Outcome::Sent(_) => None,
            Outcome::Retry(_) => Some("unreachable"),
            Outcome::Uncertain => Some("uncertain"),
            Outcome::Failed(code, _) => Some(code),
        };
        Ok(json!({"ok":problem.is_none(),"problem":problem}))
    }

    fn changed(&self) {
        let _ = self.inbox.send(ServerCommand::ConnectorsChanged);
    }
}

impl ServerActor {
    pub(super) fn handle_connector_request(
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
                "Connectors can be managed only in the desktop app.",
            ));
        }
        let slack = SlackClient::new(SlackEndpoints::default())
            .ok_or_else(|| HostError::state("Connectors are not available."))?;
        let connectors = Connectors {
            store: self.runtime_store.clone(),
            secrets: Arc::new(SystemSecrets::new(
                &self.runtime_dir,
                self.account_push.service.runtime_id(),
            )),
            slack,
            inbox: self.inbox.clone(),
        };
        let (request_type, payload) = (request_type.to_owned(), payload.clone());
        // The credential store and Slack are never waited for on the actor.
        self.answer_external(client_id, request_id, async move {
            connectors.call(&request_type, payload).await
        });
        Ok(())
    }
}

#[cfg(test)]
#[path = "connector_requests_tests.rs"]
mod tests;
