use super::{
    account_requests::AccountOperation,
    request_route_policy::{early_deferred_route, EarlyDeferredRoute},
    requests::require_string_key,
    ServerActor,
};
use crate::terminal_host::{
    host_error::{HostError, HostResult},
    protocol::event,
};
use alera_core::runtime::RuntimeStore;
use serde_json::{json, Value};

pub(super) struct ConfigurationStoreRequestHandler<'a> {
    runtime_store: &'a RuntimeStore,
}

impl<'a> ConfigurationStoreRequestHandler<'a> {
    pub(super) const fn new(runtime_store: &'a RuntimeStore) -> Self {
        Self { runtime_store }
    }

    pub(super) async fn owns_runtime_account(&self, account: &str) -> HostResult<bool> {
        self.runtime_store
            .alera_account()
            .await
            .map(|current| current.as_ref().map(|value| value.account_id.as_str()) == Some(account))
            .map_err(|error| HostError::state(error.to_string()))
    }

    pub(super) async fn load_snapshot(&self, account: &str) -> HostResult<Value> {
        self.runtime_store
            .configuration_snapshot(account)
            .await
            .map_err(|error| HostError::state(error.to_string()))
    }

    pub(super) async fn execute(&self, request: &str, payload: &Value) -> HostResult<Value> {
        let store = self.runtime_store;
        let result: anyhow::Result<Value> = async {
            match request {
                "configuration.settings.get" => store.configuration_settings().await,
                "configuration.settings.seed" => {
                    store.configuration_seed(payload["settings"].clone()).await
                }
                "configuration.settings.update" => {
                    let supported: Option<Vec<String>> = payload
                        .get("supportedKeyboardActionIds")
                        .map(|value| serde_json::from_value(value.clone()))
                        .transpose()?;
                    store
                        .configuration_update_settings_for_client(
                            payload["settings"].clone(),
                            supported.as_deref(),
                        )
                        .await?;
                    Ok(json!({}))
                }
                "configuration.snapshot" => {
                    store
                        .configuration_snapshot(&require_string_key(payload, "accountId")?)
                        .await
                }
                "configuration.apply" => {
                    if let Some(items) = payload["document"]
                        .pointer("/shared/agentProfiles/items")
                        .and_then(Value::as_object)
                    {
                        for item in items.values() {
                            super::declared_catalog_requests::profile_from_payload(item)?;
                        }
                    }
                    store
                        .configuration_apply(
                            &require_string_key(payload, "accountId")?,
                            &require_string_key(payload, "expectedFingerprint")?,
                            &payload["document"],
                            &payload["base"],
                            &payload["pending"],
                        )
                        .await?;
                    Ok(json!({}))
                }
                "configuration.published" => {
                    store
                        .configuration_published(
                            &require_string_key(payload, "accountId")?,
                            &require_string_key(payload, "operationId")?,
                            &payload["revision"],
                        )
                        .await?;
                    Ok(json!({}))
                }
                _ => anyhow::bail!("Unknown configuration request."),
            }
        }
        .await;
        result.map_err(|error| HostError::state(error.to_string()))
    }
}

impl ServerActor {
    pub(super) async fn native_local_configuration_backup(&self, client_id: u64, payload: &Value) -> HostResult<Value> {
        use super::{ClientKind, client_delivery::LocalClientRole};
        if !self.clients.get(&client_id).is_some_and(|client| {
            client.authenticated && client.kind == ClientKind::Local && client.local_role == LocalClientRole::App
        }) {
            return Err(HostError::unauthorized("Local backup review requires an authenticated App."));
        }
        if !payload.as_object().is_some_and(serde_json::Map::is_empty) {
            return Err(HostError::format("Invalid local backup review request."));
        }
        let unavailable = || HostError::state("Local backup review is unavailable.");
        if self.mutation_queue.has_runtime_mutations() || self.account_push.cloud_jobs != 0 {
            return Err(unavailable());
        }
        tokio::time::timeout(
            std::time::Duration::from_millis(750),
            self.runtime_store.native_local_configuration_backup_counts(),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or_else(unavailable)
    }

    pub(super) async fn try_start_configuration_cloud(
        &mut self,
        client_id: u64,
        request_id: i64,
        request: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        if early_deferred_route(request) != Some(EarlyDeferredRoute::ConfigurationCloud) {
            return Ok(false);
        }
        self.require_authenticated_local_request(client_id, request)?;
        if !self.account_push.private_cloud_enabled
            || !crate::terminal_host::alera_account::cloud_base_url::is_private_cloud_origin(
                self.account_push.service.base_url(),
            )
        {
            return Err(HostError::state(
                "Enable the explicitly selected private cloud before synchronizing preferences.",
            ));
        }
        if self.account_push.cloud_jobs != 0 {
            return Err(HostError::state(
                "Finish the current account operation first.",
            ));
        }
        let origin = require_string_key(payload, "expectedOrigin")?;
        if origin != self.account_push.service.base_url() {
            return Err(HostError::state(
                "The active private server changed. Review again.",
            ));
        }
        let account = require_string_key(payload, "accountId")?;
        let action = request
            .trim_start_matches("configuration.cloud.")
            .to_owned();
        let body = payload
            .get("operation")
            .cloned()
            .unwrap_or_else(|| payload.clone());
        if action.starts_with("bots") {
            let body = payload["operation"].clone();
            self.start_lead_settings_request(client_id, request_id, account, action, body)
                .await?;
            return Ok(true);
        }
        let service = self.account_push.service.clone();
        let native = matches!(
            action.as_str(),
            "nativeReview" | "nativeHistory" | "nativeApply" | "nativeRetry"
        );
        let operation = if action == "nativeApply" {
            AccountOperation::ConfigurationMutation
        } else {
            AccountOperation::Configuration
        };
        self.start_account_operation(client_id, request_id, operation, async move {
            let result = if native {
                service
                    .native_configuration_request(&account, &action, body)
                    .await
            } else {
                service.configuration_request(&account, &action, body).await
            };
            result.map_err(|e| HostError::state(e.to_string()))
        });
        Ok(true)
    }

    pub(super) async fn handle_configuration_request(
        &mut self,
        client_id: u64,
        request: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        let mut request = request.to_owned();
        let mut payload = payload.clone();
        if request.starts_with("configuration.transfer.") {
            let account = require_string_key(&payload, "accountId")?;
            let result = self
                .configuration_transfer(client_id, &request, &account, &payload)
                .await?;
            if request != "configuration.transfer.commit" {
                return Ok(result);
            }
            request = format!("configuration.{}", require_string_key(&result, "action")?);
            payload = result["payload"].clone();
            if payload["accountId"] != account {
                return Err(HostError::state("Configuration account changed."));
            }
        }
        let value = ConfigurationStoreRequestHandler::new(&self.runtime_store)
            .execute(&request, &payload)
            .await?;
        if matches!(
            request.as_str(),
            "configuration.apply" | "configuration.settings.update"
        ) {
            for name in ["runtimeSettingsChanged", "agentProfilesChanged"] {
                self.broadcast_authenticated(event(name, json!({})));
            }
        }
        Ok(value)
    }

    async fn configuration_transfer(
        &mut self,
        client: u64,
        request: &str,
        account: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        let result: anyhow::Result<Value> = async {
            let owns_account = ConfigurationStoreRequestHandler::new(&self.runtime_store)
                .owns_runtime_account(account)
                .await?;
            if !owns_account {
                anyhow::bail!("The selected account does not own this runtime.");
            }
            if request == "configuration.transfer.start" {
                let action = require_string_key(payload, "action")?;
                if action == "snapshot" {
                    let snapshot = ConfigurationStoreRequestHandler::new(&self.runtime_store)
                        .load_snapshot(account)
                        .await?;
                    let bytes = serde_json::to_vec(&snapshot)?;
                    return self.configuration_transfers.start(
                        client,
                        account,
                        &action,
                        bytes.len(),
                        bytes,
                    );
                }
                if !matches!(action.as_str(), "apply" | "published") {
                    anyhow::bail!("Invalid configuration transfer action.");
                }
                let size = transfer_number(payload, "size")?;
                return self
                    .configuration_transfers
                    .start(client, account, &action, size, vec![]);
            }
            let id = require_string_key(payload, "transferId")?;
            match request {
                "configuration.transfer.read" => self.configuration_transfers.read(
                    client,
                    account,
                    &id,
                    transfer_number(payload, "offset")?,
                ),
                "configuration.transfer.chunk" => self.configuration_transfers.chunk(
                    client,
                    account,
                    &id,
                    transfer_number(payload, "offset")?,
                    &require_string_key(payload, "data")?,
                ),
                "configuration.transfer.cancel" => {
                    self.configuration_transfers.cancel(client, account, &id)
                }
                "configuration.transfer.commit" => {
                    let (action, bytes) =
                        self.configuration_transfers.take(client, account, &id)?;
                    let payload: Value = serde_json::from_slice(&bytes)?;
                    Ok(json!({"action": action, "payload": payload}))
                }
                _ => anyhow::bail!("Unknown configuration transfer request."),
            }
        }
        .await;
        result.map_err(|e| HostError::state(e.to_string()))
    }
}

fn transfer_number(payload: &Value, key: &str) -> anyhow::Result<usize> {
    payload[key]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| anyhow::anyhow!("Invalid configuration transfer {key}."))
}

#[cfg(test)]
mod tests {
    use alera_core::runtime::{LocalAleraAccount, RuntimeStore};
    use chrono::Utc;
    use serde_json::json;

    use super::ConfigurationStoreRequestHandler;

    #[tokio::test]
    async fn configuration_settings_can_be_tested_without_server_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let handler = ConfigurationStoreRequestHandler::new(&store);

        let before = handler
            .execute("configuration.settings.get", &json!({}))
            .await
            .unwrap();
        handler
            .execute(
                "configuration.settings.update",
                &json!({"settings": {"terminal": {"fontSize": 19}}}),
            )
            .await
            .unwrap();
        let after = handler
            .execute("configuration.settings.get", &json!({}))
            .await
            .unwrap();

        assert_ne!(before, after);
        assert_eq!(after["terminal"]["fontSize"], 19);
    }

    #[tokio::test]
    async fn configuration_transfer_reads_can_be_tested_without_server_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        store
            .set_alera_account(&LocalAleraAccount {
                account_id: "a".into(),
                email: "a@example.test".into(),
                providers: vec![],
                runtime_id: "runtime".into(),
                cloud_base_url: "https://example.test".into(),
                signed_in_at: Utc::now(),
                access_token_expires_at: Utc::now(),
                push_subscription_count: 0,
            })
            .await
            .unwrap();
        store
            .configuration_update_settings(json!({"terminal": {"fontSize": 21}}))
            .await
            .unwrap();
        let handler = ConfigurationStoreRequestHandler::new(&store);

        assert!(handler.owns_runtime_account("a").await.unwrap());
        assert!(!handler.owns_runtime_account("b").await.unwrap());
        assert_eq!(
            handler.load_snapshot("a").await.unwrap(),
            store.configuration_snapshot("a").await.unwrap()
        );
    }
}
