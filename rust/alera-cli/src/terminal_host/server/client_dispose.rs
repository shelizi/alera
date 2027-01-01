use super::*;
use crate::terminal_host::orchestration::message_waiters::WaitKind;
use crate::terminal_host::{log_repeats, relay_wire};

use super::client_delivery::LocalClientRole;

use super::orchestration_message_requests::take_ask_receipt_context;
use super::requests::idempotency_receipts::settle_receipt;

impl ServerActor {
    pub(super) fn disconnect_client_soon(&self, client_id: u64, reason: DisconnectReason) {
        let _ = self.inbox.send(ServerCommand::ClientDisconnected {
            id: client_id,
            reason,
        });
    }

    pub(super) async fn dispose_client(&mut self, client_id: u64) {
        let reason = default_disconnect_reason(self, client_id);
        self.dispose_client_with_reason(client_id, reason).await;
    }

    pub(super) async fn dispose_client_with_reason(
        &mut self,
        client_id: u64,
        reason: DisconnectReason,
    ) {
        let Some((authenticated, mobile_disconnected)) =
            self.clients.get(&client_id).map(|client| {
                (
                    client.authenticated,
                    client.authenticated && matches!(client.kind, ClientKind::Mobile),
                )
            })
        else {
            return;
        };
        let context = self
            .clients
            .get(&client_id)
            .map(|client| DisconnectContext::of(client, reason))
            .unwrap_or_default();
        self.access_desk.forget(client_id);
        self.rooms.typed.desktops.remove(&client_id);
        let removed_waiters = self.orchestration_waiters.remove_client(client_id);
        let waiters_removed = removed_waiters.len();
        for waiter in removed_waiters {
            let WaitKind::Ask { thread_id, .. } = waiter.kind else {
                continue;
            };
            let Some(context) = take_ask_receipt_context(&thread_id) else {
                continue;
            };
            // A disconnect is terminal but is not a timeout. Keep the explicit
            // `timedOut` field for schema parity, without timeout-only timings.
            let payload = json!({
                "answered": false,
                "disconnected": true,
                "timedOut": false,
                "outcome": "disconnected",
            });
            if let Err(error) = settle_receipt(
                &self.runtime_store,
                "orchestration.ask",
                &context.caller_scope,
                &context.client_mutation_id,
                &context.payload_digest,
                &payload,
            )
            .await
            {
                tracing::error!(
                    client_mutation_id = %context.client_mutation_id,
                    "failed to settle orchestration.ask disconnect receipt: {error}"
                );
            }
        }
        self.cancel_queued_runtime_mutations(client_id);
        self.release_mobile_driver_for_client(client_id);
        self.deferred_admission.disconnect_client(client_id);
        self.disconnect_mobile_workspace_content(client_id);
        let admission_still_occupied = admission_occupied(&self.deferred_admission.snapshot());
        self.cancel_mobile_prompt_file_uploads(client_id);
        self.cancel_mobile_prompt_image_uploads(client_id);
        // Preserve the full durability boundary when the last authenticated
        // connection leaves. A short-lived CLI, mobile connection or failed
        // authentication must not force unrelated live sessions to snapshot
        // their rings and invalidate their existing debounce timers.
        let last_authenticated = authenticated
            && !self
                .clients
                .iter()
                .any(|(id, client)| *id != client_id && client.authenticated);
        let mut sessions_detached = 0;
        let session_ids: Vec<String> = self
            .sessions
            .iter_mut()
            .filter_map(|(id, session)| {
                let attached = session.clients.contains(&client_id);
                if attached {
                    sessions_detached += 1;
                }
                if attached || last_authenticated {
                    Some(id.clone())
                } else {
                    // Some requests can leave cursor or pause state without an
                    // attachment. Keep clearing those even on the no-I/O path.
                    session.detach(client_id);
                    None
                }
            })
            .collect();
        for session_id in session_ids {
            self.flush_all_output(&session_id);
            if let Some(session) = self.sessions.get_mut(&session_id) {
                session.detach(client_id);
            }
            self.immediate_checkpoint(&session_id).await;
        }
        self.clients.remove(&client_id);
        let was_mcp = self.mcp_ui.discovery_handle(client_id).map(str::to_owned);
        self.mcp_ui.disconnect(client_id);
        if was_mcp
            .as_ref()
            .is_some_and(|handle| self.mcp_ui.connection_status(handle, true) != "connected")
        {
            self.broadcast_builtin_mcp_changed();
        }
        self.configuration_transfers.disconnect(client_id);
        if mobile_disconnected {
            self.broadcast_authenticated(event("mobileDevicesChanged", json!({})));
        }
        self.keep_lead_online().await;
        self.schedule_shutdown_if_idle();
        let receipts_left_pending =
            super::requests::idempotency_receipts::pending_count(&self.runtime_store)
                .await
                .ok();
        log_cleanup_completion(
            reason,
            client_id,
            authenticated,
            waiters_removed,
            sessions_detached,
            admission_still_occupied,
            receipts_left_pending,
            context,
        );
    }

    pub(super) async fn dispose_mobile_clients(&mut self) {
        let client_ids = self
            .clients
            .iter()
            .filter_map(|(id, client)| (client.kind == ClientKind::Mobile).then_some(*id))
            .collect::<Vec<_>>();
        for client_id in client_ids {
            self.dispose_client_with_reason(client_id, DisconnectReason::Replaced)
                .await;
        }
    }

    pub(super) async fn dispose_mobile_clients_for_device(&mut self, device_id: &str) {
        let client_ids = self
            .clients
            .iter()
            .filter_map(|(id, client)| {
                (client.kind == ClientKind::Mobile
                    && client.mobile_device_id.as_deref() == Some(device_id))
                .then_some(*id)
            })
            .collect::<Vec<_>>();
        for client_id in client_ids {
            self.dispose_client_with_reason(client_id, DisconnectReason::DeviceRevoked)
                .await;
        }
    }
}

fn default_disconnect_reason(actor: &ServerActor, client_id: u64) -> DisconnectReason {
    if actor.disposed {
        return DisconnectReason::HostShutdown;
    }
    match actor.clients.get(&client_id) {
        Some(client) if client.relay_client_id.is_some() => DisconnectReason::Replaced,
        Some(client) if !client.authenticated => DisconnectReason::Unauthenticated,
        Some(_) => DisconnectReason::ProtocolViolation,
        None => DisconnectReason::PeerClosed,
    }
}

/// What kind of app was connected and for how long. No address or identity.
#[derive(Default)]
struct DisconnectContext {
    client_class: &'static str,
    connected_secs: u64,
    refused: Option<&'static str>,
}

impl DisconnectContext {
    fn of(client: &ClientState, reason: DisconnectReason) -> Self {
        Self {
            client_class: client_class(client),
            connected_secs: client.handle.connected_for().as_secs(),
            // Only a reply that could not be queued explains this disconnect.
            refused: client
                .handle
                .refused()
                .filter(|_| reason == DisconnectReason::TransportWriteFailed),
        }
    }
}

fn client_class(client: &ClientState) -> &'static str {
    match (client.kind, client.relay_client_id.as_deref()) {
        (_, Some(route)) if route.starts_with(relay_wire::HOST_ROUTE_PREFIX) => "other_host",
        // The Host cannot tell a browser from a phone on the Relay.
        (_, Some(_)) => "relay_phone_or_web",
        (ClientKind::Mobile, None) => "direct_phone",
        (ClientKind::Local, None) => match client.local_role {
            LocalClientRole::App => "desktop_app",
            LocalClientRole::Cli => "cli",
        },
    }
}

fn admission_occupied(snapshot: &Value) -> u64 {
    snapshot["active"]
        .as_u64()
        .unwrap_or_default()
        .saturating_add(snapshot["pending"].as_u64().unwrap_or_default())
}

/// Every short CLI call ends like this. At the usual level these lines would
/// push everything else out of the rotating log.
fn ended_as_usual(
    reason: DisconnectReason,
    authenticated: bool,
    waiters_removed: usize,
    sessions_detached: usize,
) -> bool {
    reason == DisconnectReason::PeerClosed
        && authenticated
        && waiters_removed == 0
        && sessions_detached == 0
}

// One line of the log, and each argument is one of its fields.
#[allow(clippy::too_many_arguments)]
fn log_cleanup_completion(
    reason: DisconnectReason,
    client_id: u64,
    authenticated: bool,
    waiters_removed: usize,
    sessions_detached: usize,
    admission_still_occupied: u64,
    receipts_left_pending: Option<i64>,
    context: DisconnectContext,
) {
    let usual = ended_as_usual(reason, authenticated, waiters_removed, sessions_detached);
    // Many clients lost for one cause are written once, with their number.
    let repeats = if usual || waiters_removed > 0 || sessions_detached > 0 {
        Some(0)
    } else {
        log_repeats::admit(reason.as_str(), context.client_class)
    };
    macro_rules! completed {
        ($level:ident) => {
            tracing::$level!(
                event = "cleanup-completion",
                reason = reason.as_str(),
                client_id,
                authenticated,
                waiters_removed,
                sessions_detached,
                admission_still_occupied,
                receipts_left_pending,
                client_class = context.client_class,
                connected_secs = context.connected_secs,
                refused = context.refused,
                repeats = repeats.unwrap_or_default(),
                "client disconnect cleanup completed"
            )
        };
    }
    if usual || repeats.is_none() {
        completed!(debug);
    } else {
        completed!(info);
    }
}

#[cfg(test)]
mod log_level_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tracing::field::{Field, Visit};
    use tracing_subscriber::layer::{Context, SubscriberExt};

    #[derive(Clone, Default)]
    struct Levels(Arc<Mutex<Vec<(tracing::Level, bool)>>>);
    #[derive(Default)]
    struct HasReceipts(bool);
    impl Visit for HasReceipts {
        fn record_debug(&mut self, field: &Field, _: &dyn std::fmt::Debug) {
            self.0 |= field.name() == "receipts_left_pending";
        }
    }
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Levels {
        fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
            if !event.metadata().target().ends_with("client_dispose") {
                return;
            }
            let mut receipts = HasReceipts::default();
            event.record(&mut receipts);
            let seen = (*event.metadata().level(), receipts.0);
            self.0.lock().unwrap().push(seen);
        }
    }

    #[test]
    fn only_an_unusual_disconnect_is_written_at_the_usual_level() {
        use tracing::Level;
        use DisconnectReason::{PeerClosed, TransportReadFailed, TransportWriteFailed};
        let levels = Levels::default();
        let _default =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(levels.clone()));
        // Work and receipts of others say nothing about this client.
        log_cleanup_completion(PeerClosed, 1, true, 0, 0, 5, Some(3), Default::default());
        log_cleanup_completion(PeerClosed, 2, false, 0, 0, 0, None, Default::default());
        log_cleanup_completion(PeerClosed, 3, true, 1, 0, 0, None, Default::default());
        log_cleanup_completion(PeerClosed, 4, true, 0, 1, 0, None, Default::default());
        log_cleanup_completion(
            TransportReadFailed,
            5,
            true,
            0,
            0,
            0,
            None,
            Default::default(),
        );
        log_cleanup_completion(
            TransportWriteFailed,
            6,
            true,
            0,
            0,
            0,
            Some(0),
            Default::default(),
        );
        assert_eq!(
            *levels.0.lock().unwrap(),
            [
                (Level::DEBUG, true),
                (Level::INFO, false),
                (Level::INFO, false),
                (Level::INFO, false),
                (Level::INFO, false),
                (Level::INFO, true),
            ]
        );
    }
}
