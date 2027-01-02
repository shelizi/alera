//! Local-only requests about the private cloud account: its devices and their
//! approval, and the accounts an administrator manages.
use serde_json::{json, Value};

use super::account_push_state::account_error;
use super::account_requests::AccountCommand;
use super::deferred_admission::DeferredRequestClass;
use super::request_payloads::parse_payload;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::terminal_host::alera_account::{AccountAdminChange, DeviceChange};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{error_response, event, ok_response};

impl ServerActor {
    pub(super) fn start_account_devices_request(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<()> {
        // A browser or phone that reaches this Host must not approve others.
        if !self
            .clients
            .get(&client_id)
            .is_some_and(|client| client.kind == ClientKind::Local)
        {
            return Err(HostError::unauthorized(
                "Devices can be managed only in the desktop app.",
            ));
        }
        let change: Option<DeviceChange> = (request_type == "account.devices.change")
            .then(|| parse_payload(payload))
            .transpose()?;
        let admin_change: Option<AccountAdminChange> = (request_type == "account.admin.change")
            .then(|| parse_payload(payload))
            .transpose()?;
        let admin_list = request_type == "account.admin.list";
        let service = self.account_push.service.clone();
        let inbox = self.inbox.clone();
        self.deferred_admission.schedule(
            DeferredRequestClass::Bulk,
            request_type,
            Some(client_id),
            async move {
                let changed = change.is_some();
                let result = match (change, admin_change) {
                    (Some(change), _) => service.change_device(change).await,
                    (None, Some(change)) => service.change_admin_account(change).await,
                    (None, None) if admin_list => service.admin_accounts().await,
                    (None, None) => service.devices().await,
                };
                let _ = inbox.send(ServerCommand::Account(AccountCommand::DevicesFinished {
                    client_id,
                    request_id,
                    changed,
                    result: result.map_err(account_error),
                }));
            },
        )
    }

    pub(super) async fn handle_account_devices_finished(
        &mut self,
        client_id: u64,
        request_id: i64,
        changed: bool,
        result: HostResult<Value>,
    ) {
        match result {
            Ok(payload) => {
                // The relay gives up when this desktop is not approved. The
                // server listing its devices means that it is now.
                let approved = payload["approved"] == true;
                self.client_write(client_id, ok_response(request_id, payload));
                let relay = &self.account_push.relay_status;
                if approved
                    && relay["state"] == "blocked"
                    && relay["lastError"] == "authorization_failed"
                {
                    self.restart_remote_relay().await;
                }
                if changed {
                    self.broadcast_authenticated(event("accountDevicesChanged", json!({})));
                }
            }
            Err(error) => self.client_write(client_id, error_response(request_id, &error)),
        }
        self.schedule_shutdown_if_idle();
    }
}
