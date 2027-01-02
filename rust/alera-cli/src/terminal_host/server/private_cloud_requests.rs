//! Local-only private cloud settings. A new server is used at once;
//! consent is scoped to the exact active origin and never inherited.
use super::request_payloads::parse_payload;
use super::{ClientKind, ServerActor};
use crate::terminal_host::alera_account::cloud_base_url::{
    configured_cloud_origin, is_private_cloud_origin, normalize_cloud_origin, DEFAULT_ORIGIN,
    PRIVATE_CLOUD_CONSENT_KEY, SERVER_ORIGIN_KEY,
};
use crate::terminal_host::alera_account::AleraAccountService;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetOrigin {
    origin: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetEnabled {
    enabled: bool,
    expected_origin: String,
}

fn state_error(error: impl std::fmt::Display) -> HostError {
    HostError::state(error.to_string())
}

impl ServerActor {
    pub(super) async fn private_cloud_status(&self) -> HostResult<Value> {
        let saved = self
            .runtime_store
            .get_metadata(SERVER_ORIGIN_KEY)
            .await
            .map_err(state_error)?
            .filter(|s| !s.is_empty());
        let environment = std::env::var("ALERA_CLOUD_URL").ok();
        let effective = configured_cloud_origin(saved.as_deref(), environment.as_deref())
            .unwrap_or_else(|_| DEFAULT_ORIGIN.to_owned());
        let active = self.account_push.service.base_url();
        Ok(json!({
            "configuredOrigin": saved,
            "activeOrigin": active,
            "nextStartOrigin": effective,
            "environmentOverride": environment.is_some(),
            "restartRequired": effective != active,
            "canEnable": effective == active && is_private_cloud_origin(active),
            "cloudEnabled": self.account_push.private_cloud_enabled,
            "relayStatus": self.account_push.relay_status,
            "account": self.account_push.service.local_account().await.map_err(state_error)?,
            "accountOperationPending": self.account_push.cloud_jobs != 0,
            "signInPending": self.account_push.sign_in_cancel.is_some(),
        }))
    }

    pub(super) async fn handle_private_cloud_request(
        &mut self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        self.require_auth(client_id)?;
        if !self
            .clients
            .get(&client_id)
            .is_some_and(|c| c.kind == ClientKind::Local)
        {
            return Err(HostError::unauthorized(
                "Private cloud settings are local-only.",
            ));
        }
        match request_type {
            "privateCloud.status" => return self.private_cloud_status().await,
            "privateCloud.setOrigin" => {
                if payload.get("origin").is_none() {
                    return Err(HostError::format("An explicit origin or null is required."));
                }
                let request: SetOrigin = parse_payload(payload)?;
                let next = request
                    .origin
                    .as_deref()
                    .map(normalize_cloud_origin)
                    .transpose()
                    .map_err(state_error)?
                    .unwrap_or_default();
                if self.account_push.cloud_jobs != 0 {
                    return Err(HostError::state(
                        "Finish or cancel the current account operation first.",
                    ));
                }
                // The same server keeps its service, whose lock serializes
                // the credential updates that may be on their way.
                if self.account_push.service.same_server(&next) {
                    self.runtime_store
                        .set_metadata(SERVER_ORIGIN_KEY, &next)
                        .await
                        .map_err(state_error)?;
                    return self.private_cloud_status().await;
                }
                // Revoke consent first. If the second write fails, the old
                // origin remains disabled rather than gaining new authority.
                self.disable_private_cloud().await?;
                self.account_push.service.relay.retire();
                self.runtime_store
                    .set_metadata(SERVER_ORIGIN_KEY, &next)
                    .await
                    .map_err(state_error)?;
                // The relay is stopped. Terminals and Agents do not depend on
                // the account service, so they go on.
                let service =
                    AleraAccountService::new(self.runtime_dir.clone(), self.runtime_store.clone())
                        .await
                        .map_err(state_error)?;
                self.account_push.service = std::sync::Arc::new(service);
                self.broadcast_authenticated(event("aleraAccountChanged", json!({})));
                self.peer_access_changed();
            }
            "privateCloud.setEnabled" => {
                let request: SetEnabled = parse_payload(payload)?;
                let active = self.account_push.service.base_url().to_owned();
                if request.expected_origin != active {
                    return Err(HostError::state(
                        "The active server changed. Refresh the settings.",
                    ));
                }
                if request.enabled {
                    let status = self.private_cloud_status().await?;
                    if status["canEnable"] != true || self.account_push.cloud_jobs != 0 {
                        return Err(HostError::state(
                            "A matching private server and an idle account are required.",
                        ));
                    }
                    self.runtime_store
                        .set_metadata(PRIVATE_CLOUD_CONSENT_KEY, &active)
                        .await
                        .map_err(state_error)?;
                    self.account_push.private_cloud_enabled = true;
                    self.account_push.service.relay.reopen();
                    self.restart_remote_relay().await;
                } else {
                    self.disable_private_cloud().await?;
                }
            }
            _ => return Err(HostError::state("Unknown private cloud request.")),
        }
        let status = self.private_cloud_status().await?;
        self.broadcast_authenticated(event("privateCloudChanged", json!({})));
        Ok(status)
    }

    async fn disable_private_cloud(&mut self) -> HostResult<()> {
        // Shut the live gate even if persistent storage fails.
        self.account_push.private_cloud_enabled = false;
        // Transfers and pairing under way stop with the generation.
        self.account_push.service.relay.end();
        self.account_push.peer_question = None;
        self.account_push.peer_access.forget_question();
        self.cancel_account_sign_in();
        self.stop_remote_relay().await;
        self.runtime_store
            .set_metadata(PRIVATE_CLOUD_CONSENT_KEY, "")
            .await
            .map_err(state_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::client::ClientHandle;
    use crate::terminal_host::server::actor_test_harness::{
        local_client, mobile_client, test_actor,
    };
    use crate::terminal_host::server::ServerCommand;
    use alera_core::runtime::RuntimeStore;
    use std::collections::HashMap;

    #[test]
    fn private_cloud_consent_requires_exact_origin_and_never_hosted_domain() {
        use crate::terminal_host::alera_account::cloud_base_url::private_cloud_allowed;
        for origin in [
            "https://api.alera.build",
            "https://alera.build",
            "https://api.alera.build.",
            "https://sub.alera.build:8443",
        ] {
            assert!(!private_cloud_allowed(origin, Some(origin)), "{origin}");
        }
        let origin = "https://private.example.test";
        assert!(!private_cloud_allowed(origin, None));
        assert!(!private_cloud_allowed(
            origin,
            Some("https://other.example.test")
        ));
        assert!(private_cloud_allowed(origin, Some(origin)));
        assert!(private_cloud_allowed(
            "http://127.0.0.1:6769",
            Some("http://127.0.0.1:6769")
        ));
    }

    #[tokio::test]
    async fn private_cloud_local_opt_in_restart_and_stale_peer_fencing() {
        let dir = tempfile::tempdir().unwrap();
        let origin = "http://127.0.0.1:9";
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        store.set_metadata(SERVER_ORIGIN_KEY, origin).await.unwrap();
        drop(store);
        let (local, _local_rx) = ClientHandle::test_channels();
        let (mobile, _mobile_rx) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, local_client(local)),
                (2, mobile_client(mobile, "phone")),
            ]),
            HashMap::new(),
        )
        .await;
        assert_eq!(actor.account_push.service.base_url(), origin);
        assert!(!actor.account_push.private_cloud_enabled);
        assert!(actor
            .try_start_account_request(1, 42, "account.signIn.start", &json!({"provider":"github"}))
            .await
            .is_err());
        let local_login = json!({"expectedOrigin":origin,"login":"fixture@example.test","password":"fixture passphrase"});
        assert!(actor
            .try_start_account_request(1, 45, "account.signIn.local", &local_login)
            .await
            .is_err());
        let enable = json!({"expectedOrigin":origin,"enabled":true});
        assert!(actor
            .handle_private_cloud_request(2, "privateCloud.setEnabled", &enable)
            .await
            .is_err());
        assert!(actor
            .handle_private_cloud_request(
                1,
                "privateCloud.setEnabled",
                &json!({"expectedOrigin":"https://different.example.test","enabled":true})
            )
            .await
            .is_err());
        let status = actor
            .handle_private_cloud_request(1, "privateCloud.setEnabled", &enable)
            .await
            .unwrap();
        assert_eq!(status["cloudEnabled"], true);
        assert!(actor
            .try_start_account_request(2, 46, "account.signIn.local", &local_login)
            .await
            .is_err());
        assert!(actor.try_start_account_request(1, 47, "account.signIn.local", &json!({
            "expectedOrigin":"https://different.example.test","login":"fixture@example.test","password":"fixture passphrase"
        })).await.is_err());
        assert_eq!(actor.account_push.cloud_jobs, 0);
        assert_eq!(status["relayStatus"]["state"], "sign_in_required");
        assert!(actor.account_push.relay_task.is_none());
        assert_eq!(
            actor
                .runtime_store
                .get_metadata(PRIVATE_CLOUD_CONSENT_KEY)
                .await
                .unwrap()
                .as_deref(),
            Some(origin)
        );
        assert!(actor
            .try_start_account_request(1, 43, "account.delete", &json!({}))
            .await
            .is_err());
        assert!(actor
            .try_start_account_request(2, 44, "mobile.cloudSubscriptions.refresh", &json!({}))
            .await
            .is_err());
        for request in [
            "account.devices.list",
            "account.devices.change",
            "account.admin.list",
            "account.admin.change",
        ] {
            let change = json!({"action":"approve","kind":"mobile","id":"web-1","value":"key"});
            assert!(
                actor
                    .try_start_account_request(2, 48, request, &change)
                    .await
                    .is_err(),
                "a phone or browser must not reach {request}"
            );
        }
        let generation = actor.account_push.relay_generation;
        let (peer, _peer_rx) = ClientHandle::test_channels();
        actor
            .handle_relay_command(ServerCommand::RelayClientConnected {
                generation,
                id: 90,
                handle: peer,
                client_id: "phone".into(),
            })
            .await;
        assert!(actor.clients.contains_key(&90));
        // Saving the same server again changes nothing.
        let same = actor
            .handle_private_cloud_request(1, "privateCloud.setOrigin", &json!({"origin":origin}))
            .await
            .unwrap();
        assert_eq!(same["cloudEnabled"], true);
        assert!(actor.clients.contains_key(&90));
        let status = actor
            .handle_private_cloud_request(
                1,
                "privateCloud.setEnabled",
                &json!({"expectedOrigin":origin,"enabled":false}),
            )
            .await
            .unwrap();
        assert_eq!(status["cloudEnabled"], false);
        assert!(!actor.clients.contains_key(&90));
        assert!(actor.clients.contains_key(&1));
        assert!(actor.clients.contains_key(&2));
        let (peer, _peer_rx) = ClientHandle::test_channels();
        actor
            .handle_relay_command(ServerCommand::RelayClientConnected {
                generation,
                id: 91,
                handle: peer,
                client_id: "phone".into(),
            })
            .await;
        assert!(!actor.clients.contains_key(&91));
        let (accepted, processed) = tokio::sync::oneshot::channel();
        actor
            .handle_relay_command(ServerCommand::RelayClientLine {
                generation,
                id: 91,
                line: "{}".into(),
                accepted,
                expires_at: chrono::Utc::now().timestamp() + 60,
            })
            .await;
        processed.await.unwrap();
        let changed = actor
            .handle_private_cloud_request(
                1,
                "privateCloud.setOrigin",
                &json!({"origin":"https://private.example.test"}),
            )
            .await
            .unwrap();
        // Used at once, and not enabled by the consent given for another one.
        assert_eq!(changed["restartRequired"], false);
        assert_eq!(changed["activeOrigin"], "https://private.example.test");
        assert_eq!(changed["canEnable"], true);
        assert!(actor
            .handle_private_cloud_request(1, "privateCloud.setEnabled", &enable)
            .await
            .is_err());
        assert_eq!(
            actor
                .runtime_store
                .get_metadata(PRIVATE_CLOUD_CONSENT_KEY)
                .await
                .unwrap()
                .as_deref(),
            Some("")
        );
    }

    #[tokio::test]
    async fn private_cloud_does_not_enable_official_or_legacy_remote_access() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        store
            .set_metadata(SERVER_ORIGIN_KEY, "https://api.alera.build")
            .await
            .unwrap();
        store
            .set_metadata(PRIVATE_CLOUD_CONSENT_KEY, "https://api.alera.build")
            .await
            .unwrap();
        let mut mobile = store.mobile_access_settings().await.unwrap();
        mobile.remote_access_enabled = true;
        store.set_mobile_access_settings(mobile).await.unwrap();
        drop(store);
        let (local, _rx) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(local))]),
            HashMap::new(),
        )
        .await;
        assert!(!actor.account_push.private_cloud_enabled);
        actor.restart_remote_relay().await;
        assert!(actor.account_push.relay_task.is_none());
        assert!(actor
            .handle_private_cloud_request(
                1,
                "privateCloud.setEnabled",
                &json!({"expectedOrigin":"https://api.alera.build","enabled":true})
            )
            .await
            .is_err());
    }
}
