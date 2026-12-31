use chrono::Utc;
use serde_json::json;
use tokio::sync::oneshot;

use crate::terminal_host::client::ClientHandle;

use crate::terminal_host::protocol::event;
use crate::terminal_host::relay_runtime;

use super::{client_delivery, ClientKind, ClientState, ServerActor, ServerCommand};

impl ServerActor {
    pub(super) async fn handle_relay_command(&mut self, command: ServerCommand) {
        match command {
            ServerCommand::RelayActivity { generation, at } => {
                if generation == self.account_push.relay_generation {
                    self.account_push.relay_status["lastActivityAt"] = json!(at);
                }
            }
            ServerCommand::RelayStatus {
                generation,
                mut payload,
            } => {
                if generation == self.account_push.relay_generation {
                    if payload["state"] == "connected"
                        && self.account_push.relay_status["state"] == "connected"
                        && payload["connectedAt"] == self.account_push.relay_status["connectedAt"]
                    {
                        if let Some(activity) = self.account_push.relay_status.get("lastActivityAt")
                        {
                            payload["lastActivityAt"] = activity.clone();
                        }
                    }
                    self.account_push.relay_status = payload.clone();
                    self.broadcast_authenticated(event("mobileRelayChanged", payload));
                }
            }
            ServerCommand::RelayClientConnected {
                generation,
                id,
                handle,
                client_id,
            } => {
                if self.account_push.private_cloud_enabled
                    && generation == self.account_push.relay_generation
                {
                    self.connect_relay_client(id, handle, client_id);
                }
            }
            ServerCommand::RelayClientLine {
                generation,
                id,
                line,
                accepted,
                expires_at,
            } => {
                if self.account_push.private_cloud_enabled
                    && generation == self.account_push.relay_generation
                {
                    self.handle_relay_line(id, line, accepted, expires_at).await;
                } else {
                    let _ = accepted.send(());
                }
            }
            _ => unreachable!("only relay commands are dispatched here"),
        }
    }

    pub(super) fn connect_relay_client(
        &mut self,
        id: u64,
        handle: ClientHandle,
        client_id: String,
    ) {
        self.account_push
            .relay_presence
            .insert(id, (Utc::now(), Utc::now()));
        self.clients.insert(
            id,
            ClientState {
                handle,
                authenticated: false,
                binary_frames: false,
                kind: ClientKind::Mobile,
                local_role: client_delivery::LocalClientRole::Cli,
                mobile_device_id: None,
                mobile_device_name: Some("Remote Mobile".to_string()),
                cloud_device_id: Some(client_id.clone()),
                relay_client_id: Some(client_id),
                peer_ip: None,
                app_version: None,
                follows_notices: None,
            },
        );
    }

    pub(super) async fn handle_relay_line(
        &mut self,
        id: u64,
        line: String,
        accepted: oneshot::Sender<()>,
        expires_at: i64,
    ) {
        if let Some((_, activity)) = self.account_push.relay_presence.get_mut(&id) {
            *activity = Utc::now();
        }
        if expires_at <= Utc::now().timestamp() {
            self.disconnect_client_soon(id, super::DisconnectReason::Unauthenticated);
        } else {
            self.handle_line(id, line).await;
        }
        let _ = accepted.send(());
    }

    pub(super) async fn restart_remote_relay(&mut self) {
        self.stop_remote_relay().await;
        if !self.account_push.private_cloud_enabled || self.account_push.cloud_jobs != 0 {
            return;
        }
        let service = self.account_push.service.clone();
        // No HTTP or key registration on the actor. Sign-in is a separate
        // explicit action; the task itself owns the network lifecycle.
        match service.local_account().await {
            Ok(Some(_)) => {}
            _ => {
                self.account_push.relay_status = json!({"state":"sign_in_required"});
                self.broadcast_authenticated(event(
                    "mobileRelayChanged",
                    self.account_push.relay_status.clone(),
                ));
                return;
            }
        }
        // Report the missing sign-in even when nobody may connect, but never
        // spawn a remote relay without phones or other computers to serve.
        let audience = relay_runtime::RelayAudience {
            phones: self.mobile_gateway.is_some(),
            hosts: self.account_push.peer_access.clone(),
            desk: self.access_desk.clone(),
        };
        if !audience.phones && !audience.hosts.is_open().await {
            return;
        }
        self.account_push.relay_status = json!({"state":"connecting","enabled":true});
        let (task, stop) = relay_runtime::spawn(
            audience,
            service.clone(),
            service.runtime_id().to_owned(),
            self.inbox.clone(),
            self.next_client_id.clone(),
            self.account_push.relay_generation,
        );
        self.account_push.relay_task = Some(task);
        self.account_push.relay_stop = Some(stop);
        self.broadcast_authenticated(event(
            "mobileRelayChanged",
            self.account_push.relay_status.clone(),
        ));
    }

    pub(super) async fn stop_remote_relay(&mut self) {
        self.account_push.relay_generation += 1;
        self.account_push.relay_status = json!({ "state": "disabled" });
        self.account_push.relay_presence.clear();
        if let Some(stop) = self.account_push.relay_stop.take() {
            let _ = stop.send(());
        }
        if let Some(task) = self.account_push.relay_task.take() {
            task.abort();
            let _ = task.await;
        }
        self.dispose_relay_clients().await;
        self.broadcast_authenticated(event("mobileRelayChanged", json!({ "enabled": false })));
    }

    async fn dispose_relay_clients(&mut self) {
        let client_ids = self
            .clients
            .iter()
            .filter_map(|(id, client)| client.relay_client_id.as_ref().map(|_| *id))
            .collect::<Vec<_>>();
        for client_id in client_ids {
            self.dispose_client(client_id).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::client::ClientHandle;
    use crate::terminal_host::server::actor_test_harness::{local_client, test_actor};
    use std::collections::HashMap;

    #[tokio::test]
    async fn expired_relay_request_disconnects_instead_of_being_skipped() {
        let directory = tempfile::tempdir().unwrap();
        let (local, _local_frames) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &directory,
            HashMap::from([(1, local_client(local))]),
            HashMap::new(),
        )
        .await;
        actor.account_push.private_cloud_enabled = true;
        let generation = actor.account_push.relay_generation;
        let (relay, _relay_frames) = ClientHandle::test_channels();
        actor
            .handle_relay_command(ServerCommand::RelayClientConnected {
                generation,
                id: 42,
                handle: relay,
                client_id: "test-phone".into(),
            })
            .await;

        let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
        actor.inbox = inbox;
        let (accepted, processed) = oneshot::channel();
        actor
            .handle_relay_line(42, "{}".into(), accepted, Utc::now().timestamp() - 1)
            .await;
        processed.await.unwrap();

        assert!(matches!(
            commands.recv().await,
            Some(ServerCommand::ClientDisconnected {
                id: 42,
                reason: super::super::DisconnectReason::Unauthenticated,
            })
        ));
    }
}
