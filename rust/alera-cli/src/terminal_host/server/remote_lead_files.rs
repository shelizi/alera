//! The files a lead sends to another computer. They are always those of one
//! message of the group chat, and are read beside the server actor.
use super::client_delivery::LocalClientRole;
use super::remote_files::{prepare_outgoing_manifest, PreparedFiles};
use super::room_requests::stored;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::management_room_mcp::MESSAGE_LINK;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::PEER_FILES_FEATURE;
use alera_core::runtime::{RoomAttachment, RoomDelivery};
use chrono::Utc;
use serde_json::Value;

const NO_MESSAGE: &str = "No such message in the group chat.";
const NOT_READ: &str = "The files of that message were not read yet. Ask again.";
const NO_FILES: &str = "That message of the group chat has no files.";
const NOT_OF_HERE: &str = "Files that came from another computer cannot be sent on.";
const GONE: &str = "A file of that message was removed already.";
const CANNOT_RECEIVE: &str =
    "That computer cannot receive files yet. Update Alera there, or send without files.";

/// Files of a lead request that were read beside the server actor.
pub(super) struct LeadFiles {
    source: String,
    /// The ID the new message gets, which the file IDs are made from.
    message_id: String,
    prepared: HostResult<PreparedFiles>,
}

pub(crate) struct HeldLeadFiles {
    pub(super) client_id: u64,
    pub(super) request_id: i64,
    pub(super) payload: Value,
    pub(super) files: HostResult<LeadFiles>,
}

impl ServerActor {
    /// The files of one message of the group chat, and nothing else: no tool
    /// takes a path. The chat is one for everything, so a lead reads all of it
    /// that `alera.read_room_message` shows, and sends files of nothing else.
    pub(super) async fn chat_files(&self, message: &str) -> HostResult<Vec<RoomAttachment>> {
        let store = &self.runtime_store;
        let known = store.room_message(message).await.map_err(stored)?;
        // What the user can still undo or took back is not there for a Bot.
        let held = store.room_holds(Utc::now()).await.map_err(stored)?;
        let recalled = store.room_recalls(&[message]).await.map_err(stored)?;
        let shown = known.is_some_and(|it| it.delivery != Some(RoomDelivery::Cancelled));
        if !shown || held.contains_key(message) || recalled.contains_key(message) {
            return Err(HostError::state(NO_MESSAGE));
        }
        // The task another computer sent, waiting or started, and later ones.
        let theirs = store.peer_message_sources(&[message]).await;
        let theirs = theirs.map_err(stored)?;
        let mut files = store.room_attachments(&[message]).await.map_err(stored)?;
        let files = files.remove(message).unwrap_or_default();
        if !theirs.is_empty() {
            return Err(HostError::state(NOT_OF_HERE));
        }
        if files.is_empty() {
            return Err(HostError::state(NO_FILES));
        }
        if files.iter().any(|file| file.deleted) {
            return Err(HostError::state(GONE));
        }
        Ok(files)
    }

    /// Reading up to ten files of 25 MB takes a while, so it happens beside the
    /// server actor and the tool call goes on afterwards.
    pub(super) async fn hold_lead_files(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        let tool = payload["tool"].as_str().unwrap_or_default();
        if request_type != "managementMcp.call"
            || !matches!(tool, "alera.propose_worker" | "alera.message_worker")
        {
            return Ok(false);
        }
        let source = payload["arguments"]["attachmentsFromMessageId"].as_str();
        let Some(source) = source else {
            return Ok(false);
        };
        let cli = self.clients.get(&client_id).is_some_and(|client| {
            client.kind == ClientKind::Local && client.local_role == LocalClientRole::Cli
        });
        let (generation, token) = (&payload["generation"], &payload["capability"]);
        let allowed = matches!((generation.as_str(), token.as_str()),
            (Some(generation), Some(token))
                if cli && self.management_agent.authorize_mcp(generation, token, true));
        let source = source.strip_prefix(MESSAGE_LINK).unwrap_or(source);
        // Anything wrong with it is said when the request goes on.
        let files = match allowed {
            true => self.chat_files(source).await.ok(),
            false => None,
        };
        let Some(files) = files else {
            return Ok(false);
        };
        let (source, message_id) = (source.to_owned(), uuid::Uuid::new_v4().to_string());
        let (runtime_dir, payload) = (self.runtime_dir.clone(), payload.clone());
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            "managementAgent.leadFiles",
            async move {
                let prepared =
                    prepare_outgoing_manifest(runtime_dir, message_id.clone(), files).await;
                Ok(LeadFiles {
                    source,
                    message_id,
                    prepared,
                })
            },
            move |client_id, request_id, files| {
                ServerCommand::HeldLeadFiles(HeldLeadFiles {
                    client_id,
                    request_id,
                    payload,
                    files,
                })
            },
        )?;
        Ok(true)
    }

    pub(super) async fn finish_held_lead_files(&mut self, held: HeldLeadFiles) {
        // Whoever asked has gone.
        if self.require_auth(held.client_id).is_err() {
            return;
        }
        let result = match held.files {
            Ok(files) => {
                self.rooms.lead_files = Some(files);
                let result = self
                    .handle_management_mcp_request(
                        held.client_id,
                        "managementMcp.call",
                        &held.payload,
                    )
                    .await;
                self.rooms.lead_files = None;
                result
            }
            Err(error) => Err(error),
        };
        self.finish_deferred_request(held.client_id, held.request_id, result);
    }

    /// The files to send with the new message `source` names, with the ID that
    /// message has to get.
    pub(super) async fn lead_files(
        &mut self,
        host: &str,
        source: Option<&str>,
    ) -> HostResult<(String, Vec<RoomAttachment>, PreparedFiles)> {
        let Some(source) = source else {
            let id = uuid::Uuid::new_v4().to_string();
            return Ok((id, Vec::new(), Default::default()));
        };
        let files = self.chat_files(source).await?;
        let (_, target, _) = self.remote_target(host).await?;
        if !target.features.iter().any(|it| it == PEER_FILES_FEATURE) {
            return Err(HostError::state(CANNOT_RECEIVE));
        }
        // Reading them here would hold up every other request.
        let held = self.rooms.lead_files.take();
        let held = held
            .filter(|held| held.source == source)
            .ok_or_else(|| HostError::state(NOT_READ))?;
        Ok((held.message_id, files, held.prepared?))
    }
}

#[cfg(test)]
#[path = "remote_lead_hold_tests.rs"]
mod tests;
