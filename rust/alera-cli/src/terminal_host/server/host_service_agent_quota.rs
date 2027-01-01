use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alera_core::runtime::{RuntimeAgentQuotaSettings, RuntimeStore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, OnceCell};

use crate::agent_quota::{
    fetch_agent_quotas, fetch_agent_usage, fetch_claude_tui, fetch_native_usage_profiles,
};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{error_response, event, ok_response};

use super::client_delivery::LocalClientRole;
use super::deferred_admission::DeferredRequestClass;
use super::host_service_agent_quota_partial::{
    apply_partial_quota_update, optional_quota_text, quota_fetch_payload,
};
use super::host_service_requests::required_non_blank;
use super::{ClientKind, ServerActor, ServerCommand};

pub(super) const AGENT_QUOTA_CACHE_TTL: Duration = Duration::from_secs(15 * 60);

type SharedFetch = Arc<OnceCell<Result<Value, String>>>;

#[derive(Clone, Default)]
pub(super) struct AgentQuotaFetchCoalescer {
    in_flight: Arc<Mutex<HashMap<[u8; 32], SharedFetch>>>,
}

impl AgentQuotaFetchCoalescer {
    async fn fetch<F, Fut>(&self, key: [u8; 32], fetch: F) -> Result<Value, String>
    where
        F: FnOnce() -> Fut + Send,
        Fut: Future<Output = Result<Value, String>> + Send,
    {
        let shared = {
            let mut in_flight = self.in_flight.lock().await;
            Arc::clone(
                in_flight
                    .entry(key)
                    .or_insert_with(|| Arc::new(OnceCell::new())),
            )
        };
        let result = shared
            .get_or_init(|| async move { fetch().await })
            .await
            .clone();
        let mut in_flight = self.in_flight.lock().await;
        if in_flight
            .get(&key)
            .is_some_and(|current| Arc::ptr_eq(current, &shared))
        {
            in_flight.remove(&key);
        }
        result
    }
}

fn quota_fetch_key(
    settings: &RuntimeAgentQuotaSettings,
    payload: &Value,
) -> Result<[u8; 32], String> {
    let bytes = serde_json::to_vec(&(settings, payload))
        .map_err(|_| "Quota request could not be prepared".to_string())?;
    Ok(Sha256::digest(bytes).into())
}

pub(super) async fn fetch_coalesced_agent_quotas(
    coalescer: AgentQuotaFetchCoalescer,
    store: RuntimeStore,
    settings: RuntimeAgentQuotaSettings,
    payload: Value,
    provider: Option<String>,
    account_id: Option<String>,
) -> Result<Value, String> {
    let key = quota_fetch_key(&settings, &payload)?;
    coalescer
        .fetch(key, || async move {
            let mut reply = fetch_agent_quotas(payload)
                .await
                .map_err(|error| error.to_string())?;
            crate::agy_ssh_route::replace_verified_agy_ssh_quotas(
                &store,
                &settings,
                provider.as_deref(),
                account_id.as_deref(),
                &mut reply,
            )
            .await;
            Ok(reply)
        })
        .await
}

struct AgentQuotaSettingsQuery {
    runtime_store: RuntimeStore,
}

impl AgentQuotaSettingsQuery {
    fn new(runtime_store: &RuntimeStore) -> Self {
        Self {
            runtime_store: runtime_store.clone(),
        }
    }

    async fn load(&self) -> HostResult<RuntimeAgentQuotaSettings> {
        self.runtime_store
            .agent_quota_settings()
            .await
            .map_err(|error| HostError::state(error.to_string()))
    }
}

impl ServerActor {
    pub(super) fn start_agent_usage_request(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        let since_day = required_non_blank(payload, "sinceDay")?;
        let until_day = required_non_blank(payload, "untilDay")?;
        let include_grok = payload.get("includeGrok").and_then(Value::as_bool) == Some(true);
        let settings_query = AgentQuotaSettingsQuery::new(&self.runtime_store);
        let inbox = self.inbox.clone();
        self.deferred_admission.schedule(
            DeferredRequestClass::Bulk,
            "agentUsage.snapshot",
            Some(client_id),
            async move {
                let result = async {
                    let settings = settings_query.load().await?;
                    let claude_profiles = settings.claude_profiles_for_usage();
                    fetch_agent_usage(json!({
                        "sinceDay": since_day,
                        "untilDay": until_day,
                        "includeGrok": include_grok,
                        "claudeDefaultEnabled": settings.claude_default_show_in_usage,
                        "claudeProfiles": claude_profiles,
                    }))
                    .await
                    .map_err(|error| HostError::state(error.to_string()))
                }
                .await;
                let _ = inbox.send(ServerCommand::HostToolFinished {
                    client_id,
                    request_id,
                    result,
                    operation_id: None,
                    skill: None,
                });
            },
        )?;
        Ok(())
    }

    pub(super) fn start_native_usage_profiles_request(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        if !self.clients.get(&client_id).is_some_and(|client| {
            client.authenticated
                && client.kind == ClientKind::Local
                && client.local_role == LocalClientRole::App
        }) {
            return Err(HostError::unauthorized(
                "Usage profiles require an authenticated local Alera App.",
            ));
        }
        let days = payload
            .as_object()
            .filter(|fields| {
                fields.len() == 1
                    || (fields.len() == 2
                        && fields.get("includeModels").and_then(Value::as_bool) == Some(true))
            })
            .and_then(|fields| fields.get("days"))
            .and_then(Value::as_u64)
            .filter(|days| matches!(days, 7 | 30 | 90))
            .ok_or_else(|| HostError::format("Usage period must be 7, 30 or 90 days"))?;
        let include_models = payload["includeModels"].as_bool() == Some(true);
        let end = chrono::Local::now().date_naive();
        let start = end - chrono::Duration::days(days as i64 - 1);
        let settings_query = AgentQuotaSettingsQuery::new(&self.runtime_store);
        let inbox = self.inbox.clone();
        self.deferred_admission.schedule(
            DeferredRequestClass::Bulk,
            "agentUsage.nativeProfiles",
            Some(client_id),
            async move {
                let result = async {
                    let settings = settings_query
                        .load()
                        .await
                        .map_err(|_| HostError::state("Local usage profiles could not be read."))?;
                    fetch_native_usage_profiles(
                        json!({
                            "sinceDay": start.to_string(),
                            "untilDay": end.to_string(),
                            "includeGrok": true,
                            "claudeDefaultEnabled": settings.claude_default_show_in_usage,
                            "claudeProfiles": settings.claude_profiles_for_usage(),
                        }),
                        include_models,
                    )
                    .await
                    .map_err(|_| HostError::state("Local usage profiles could not be read."))
                }
                .await;
                let _ = inbox.send(ServerCommand::HostToolFinished {
                    client_id,
                    request_id,
                    result,
                    operation_id: None,
                    skill: None,
                });
            },
        )?;
        Ok(())
    }

    pub(super) fn start_agent_quota_request(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        let force_refresh = payload
            .get("forceRefresh")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let provider = optional_quota_text(payload, "provider");
        let account_id = optional_quota_text(payload, "accountId");
        // A provider filter is one agent (and, with accountId, one account).
        // It must not be served from the full-cache TTL: the caller asked to
        // update that row now.
        let partial = provider.is_some();
        let environment_values = payload
            .get("environmentValues")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let environment_signature = quota_environment_signature(&environment_values);
        if !force_refresh && !partial {
            if let Some((fetched_at, cached_signature, cached)) = &self.agent_quota_cache {
                if *cached_signature == environment_signature
                    && fetched_at.elapsed() < AGENT_QUOTA_CACHE_TTL
                {
                    let reply = self.with_quota_forecasts(cached.clone());
                    self.client_write(client_id, ok_response(request_id, reply));
                    return Ok(());
                }
            }
        }
        self.quota_retries
            .remember_environment(environment_signature, &environment_values);
        let settings_query = AgentQuotaSettingsQuery::new(&self.runtime_store);
        let coalescer = self.agent_quota_fetch_coalescer.clone();
        let inbox = self.inbox.clone();
        self.deferred_admission.schedule(
            DeferredRequestClass::Bulk,
            "agentQuota.snapshot",
            Some(client_id),
            async move {
                let result = async {
                    let settings = settings_query.load().await?;
                    let mut quota_payload = quota_fetch_payload(
                        &settings,
                        &environment_values,
                        provider.as_deref(),
                        account_id.as_deref(),
                    );
                    // The user asked, so nothing holds the lookup back.
                    if force_refresh || partial {
                        quota_payload["manual"] = json!(true);
                    }
                    let reply = fetch_coalesced_agent_quotas(
                        coalescer,
                        settings_query.runtime_store.clone(),
                        settings,
                        quota_payload,
                        provider,
                        account_id,
                    )
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                    Ok(reply)
                }
                .await;
                let _ = inbox.send(ServerCommand::AgentQuotaFinished {
                    client_id,
                    request_id,
                    environment_signature,
                    partial,
                    result,
                });
            },
        )?;
        Ok(())
    }

    pub(super) fn start_agent_quota_claude_tui_request(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        let account_id = required_non_blank(payload, "accountId")?;
        let environment_signature = self
            .agent_quota_cache
            .as_ref()
            .map(|(_, signature, _)| *signature)
            .unwrap_or(0);
        let settings_query = AgentQuotaSettingsQuery::new(&self.runtime_store);
        let inbox = self.inbox.clone();
        self.deferred_admission.schedule(
            DeferredRequestClass::Bulk,
            "agentQuota.fetchClaudeTui",
            Some(client_id),
            async move {
                let result = async {
                    let settings = settings_query.load().await?;
                    let display_name = if account_id == "default" {
                        "Default".to_string()
                    } else {
                        settings
                            .claude_profiles
                            .iter()
                            .find(|profile| profile.profile == account_id)
                            .map(|profile| profile.alias.clone())
                            .unwrap_or_else(|| account_id.clone())
                    };
                    let snapshot_value = fetch_claude_tui(&account_id, &display_name).await;
                    Ok(json!({
                        "snapshot": snapshot_value.clone(),
                        "snapshots": [snapshot_value],
                        "environment": {},
                    }))
                }
                .await;
                let _ = inbox.send(ServerCommand::AgentQuotaClaudeTuiFinished {
                    client_id,
                    request_id,
                    environment_signature,
                    result,
                });
            },
        )?;
        Ok(())
    }

    pub(super) fn handle_agent_quota_claude_tui_finished(
        &mut self,
        client_id: u64,
        request_id: i64,
        environment_signature: u64,
        result: HostResult<Value>,
    ) {
        match result {
            Ok(fresh) => {
                let Some(snapshot) = fresh.get("snapshot").cloned() else {
                    self.client_write(
                        client_id,
                        error_response(
                            request_id,
                            &HostError::state("Claude TUI response missing snapshot."),
                        ),
                    );
                    return;
                };
                let merged = upsert_quota_snapshot(
                    self.agent_quota_cache
                        .as_ref()
                        .filter(|(_, cached_signature, _)| {
                            *cached_signature == environment_signature
                        })
                        .map(|(_, _, cached)| cached),
                    snapshot.clone(),
                );
                self.note_quota_pace(&json!({ "snapshots": [snapshot] }));
                self.agent_quota_cache =
                    Some((Instant::now(), environment_signature, merged.clone()));
                self.schedule_quota_threshold_check();
                let reply = self.with_quota_forecasts(json!({
                    "snapshot": fresh.get("snapshot").cloned().unwrap_or(Value::Null),
                    "snapshots": merged.get("snapshots").cloned().unwrap_or(json!([])),
                    "environment": merged.get("environment").cloned().unwrap_or(json!({})),
                }));
                self.client_write(client_id, ok_response(request_id, reply));
                self.broadcast_authenticated(event("agentQuotasChanged", json!({})));
            }
            Err(error) => {
                self.client_write(client_id, error_response(request_id, &error));
            }
        }
    }

    pub(super) fn handle_agent_quota_finished(
        &mut self,
        client_id: u64,
        request_id: i64,
        environment_signature: u64,
        partial: bool,
        result: HostResult<Value>,
    ) {
        if partial {
            self.finish_partial_agent_quota(client_id, request_id, environment_signature, result);
            return;
        }
        match result {
            Ok(mut fresh) => {
                self.agent_quota_pace.stabilize_payload(&mut fresh);
                let merged = self
                    .agent_quota_cache
                    .as_ref()
                    .filter(|(_, cached_signature, _)| *cached_signature == environment_signature)
                    .map(|(_, _, cached)| merge_quota_snapshots(cached, fresh.clone()))
                    .unwrap_or_else(|| fresh.clone());
                self.note_quota_pace(&fresh);
                self.note_quota_retries(&fresh, environment_signature);
                self.start_quota_calibration_if_due();
                self.agent_quota_cache =
                    Some((Instant::now(), environment_signature, merged.clone()));
                self.schedule_quota_threshold_check();
                let reply = self.with_quota_forecasts(merged);
                self.client_write(client_id, ok_response(request_id, reply));
                self.broadcast_authenticated(event("agentQuotasChanged", json!({})));
            }
            Err(error) => {
                if let Some((_, cached_signature, cached)) = &self.agent_quota_cache {
                    if *cached_signature != environment_signature {
                        self.client_write(client_id, error_response(request_id, &error));
                        return;
                    }
                    self.client_write(
                        client_id,
                        ok_response(
                            request_id,
                            mark_quota_payload_stale(cached, &error.wire_message()),
                        ),
                    );
                } else {
                    self.client_write(client_id, error_response(request_id, &error));
                }
            }
        }
    }

    /// Keeps the full-cache timestamp. Moving it would treat every other agent
    /// as freshly fetched. Creating a cache from this reply would make the next
    /// unfiltered snapshot return only the refreshed agent until the TTL ends.
    fn finish_partial_agent_quota(
        &mut self,
        client_id: u64,
        request_id: i64,
        environment_signature: u64,
        result: HostResult<Value>,
    ) {
        match result {
            Ok(mut fresh) => {
                self.agent_quota_pace.stabilize_payload(&mut fresh);
                let cached = self
                    .agent_quota_cache
                    .as_ref()
                    .filter(|(_, signature, _)| *signature == environment_signature)
                    .map(|(_, _, cached)| cached.clone());
                let (updated, reply) = apply_partial_quota_update(cached.as_ref(), fresh.clone());
                if let Some(updated) = updated {
                    if let Some((fetched_at, signature, _)) = self.agent_quota_cache.clone() {
                        if signature == environment_signature {
                            self.agent_quota_cache = Some((fetched_at, signature, updated));
                        }
                    }
                }
                self.note_quota_pace(&fresh);
                self.note_quota_retries(&fresh, environment_signature);
                self.schedule_quota_threshold_check();
                let reply = self.with_quota_forecasts(reply);
                self.client_write(client_id, ok_response(request_id, reply));
                self.broadcast_authenticated(event("agentQuotasChanged", json!({})));
            }
            Err(error) => {
                self.client_write(client_id, error_response(request_id, &error));
            }
        }
    }

    pub(super) fn handle_agent_quota_codex_reset_finished(
        &mut self,
        client_id: u64,
        request_id: i64,
        environment_signature: u64,
        result: HostResult<Value>,
    ) {
        match result {
            Ok(mut payload) => {
                if let Some(snapshot) = payload.get("snapshot").cloned() {
                    let merged = upsert_quota_snapshot(
                        self.agent_quota_cache
                            .as_ref()
                            .filter(|(_, signature, _)| *signature == environment_signature)
                            .map(|(_, _, cached)| cached),
                        snapshot.clone(),
                    );
                    self.note_quota_pace(&json!({ "snapshots": [snapshot] }));
                    self.agent_quota_cache =
                        Some((Instant::now(), environment_signature, merged.clone()));
                    self.schedule_quota_threshold_check();
                    if let Some(object) = payload.as_object_mut() {
                        object.insert(
                            "snapshots".to_string(),
                            merged
                                .get("snapshots")
                                .cloned()
                                .unwrap_or_else(|| json!([])),
                        );
                    }
                }
                let reply = self.with_quota_forecasts(payload);
                self.client_write(client_id, ok_response(request_id, reply));
                self.broadcast_authenticated(event("agentQuotasChanged", json!({})));
            }
            Err(error) => {
                self.client_write(client_id, error_response(request_id, &error));
            }
        }
    }

    pub(super) fn note_quota_pace(&mut self, payload: &Value) {
        self.agent_quota_pace.record_payload(payload);
    }
}

pub(super) fn quota_environment_signature(value: &Value) -> u64 {
    let normalized = value
        .as_object()
        .map(|values| {
            let mut entries = values
                .iter()
                .filter_map(|(name, value)| value.as_str().map(|value| (name, value)))
                .collect::<Vec<_>>();
            entries.sort_unstable();
            entries
        })
        .unwrap_or_default();
    let mut hasher = DefaultHasher::new();
    normalized.hash(&mut hasher);
    hasher.finish()
}

pub(super) fn merge_quota_snapshots(cached: &Value, mut fresh: Value) -> Value {
    let previous = cached
        .get("snapshots")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let Some(snapshots) = fresh.get_mut("snapshots").and_then(Value::as_array_mut) else {
        return fresh;
    };
    for snapshot in snapshots {
        if snapshot.get("status").and_then(Value::as_str) == Some("ok") {
            continue;
        }
        // Pending registrations do not prove an independent OS credential.
        // Never revive a prior account's readings even as stale data.
        if snapshot.get("dataQuality").and_then(Value::as_str) == Some("identity-unverified") {
            continue;
        }
        let provider = snapshot.get("provider");
        let account_id = snapshot.get("accountId");
        let Some(old) = previous.iter().find(|candidate| {
            candidate.get("provider") == provider
                && candidate.get("accountId") == account_id
                && holds_a_reading(candidate)
        }) else {
            continue;
        };
        let error = snapshot.get("error").cloned().unwrap_or(Value::Null);
        *snapshot = old.clone();
        if let Some(object) = snapshot.as_object_mut() {
            object.insert("status".to_string(), json!("stale"));
            object.insert("error".to_string(), error);
        }
    }
    fresh
}

/// Only a row that was once read has figures and a read time worth keeping. A
/// failed row carries the time of the attempt, which must not show as an update.
fn holds_a_reading(snapshot: &Value) -> bool {
    matches!(
        snapshot.get("status").and_then(Value::as_str),
        Some("ok" | "stale")
    )
}

pub(super) fn upsert_quota_snapshot(cached: Option<&Value>, snapshot: Value) -> Value {
    let mut base = cached.cloned().unwrap_or_else(|| {
        json!({
            "snapshots": [],
            "environment": {},
        })
    });
    let provider = snapshot.get("provider").cloned();
    let account_id = snapshot.get("accountId").cloned();
    if let Some(snapshots) = base.get_mut("snapshots").and_then(Value::as_array_mut) {
        if let Some(index) = snapshots.iter().position(|candidate| {
            candidate.get("provider") == provider.as_ref()
                && candidate.get("accountId") == account_id.as_ref()
        }) {
            snapshots[index] = snapshot;
        } else {
            snapshots.push(snapshot);
        }
    }
    base
}

fn mark_quota_payload_stale(cached: &Value, error: &str) -> Value {
    let mut value = cached.clone();
    if let Some(snapshots) = value.get_mut("snapshots").and_then(Value::as_array_mut) {
        for snapshot in snapshots {
            if !holds_a_reading(snapshot) {
                continue;
            }
            if let Some(object) = snapshot.as_object_mut() {
                object.insert("status".to_string(), json!("stale"));
                object.insert("error".to_string(), json!(error));
            }
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn quota_settings_query_can_be_tested_without_server_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        store
            .set_agent_quota_settings(RuntimeAgentQuotaSettings {
                enabled_providers: vec!["codex".into()],
                claude_default_enabled: false,
                ..RuntimeAgentQuotaSettings::default()
            })
            .await
            .unwrap();

        let settings = AgentQuotaSettingsQuery::new(&store).load().await.unwrap();

        assert_eq!(settings.enabled_providers, vec!["codex"]);
        assert!(!settings.claude_default_enabled);
    }

    #[test]
    fn quota_fetch_key_changes_when_environment_values_change() {
        let settings = RuntimeAgentQuotaSettings::default();
        let first = quota_fetch_key(
            &settings,
            &json!({"environmentValues": {"PROVIDER_KEY": "first"}}),
        )
        .unwrap();
        let second = quota_fetch_key(
            &settings,
            &json!({"environmentValues": {"PROVIDER_KEY": "second"}}),
        )
        .unwrap();

        assert_ne!(first, second);
    }

    #[tokio::test]
    async fn simultaneous_identical_quota_fetches_share_one_result_only_in_flight() {
        let coalescer = AgentQuotaFetchCoalescer::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let (started, wait_started) = tokio::sync::oneshot::channel();
        let key = [7; 32];
        let first = {
            let coalescer = coalescer.clone();
            let calls = Arc::clone(&calls);
            tokio::spawn(async move {
                coalescer
                    .fetch(key, || async move {
                        calls.fetch_add(1, Ordering::SeqCst);
                        let _ = started.send(());
                        tokio::time::sleep(Duration::from_millis(25)).await;
                        Ok(json!({"snapshots": [{"provider": "codex"}]}))
                    })
                    .await
            })
        };
        wait_started.await.unwrap();
        let second = {
            let coalescer = coalescer.clone();
            let calls = Arc::clone(&calls);
            tokio::spawn(async move {
                coalescer
                    .fetch(key, || async move {
                        calls.fetch_add(1, Ordering::SeqCst);
                        Ok(json!({"snapshots": [{"provider": "wrong"}]}))
                    })
                    .await
            })
        };

        let first = first.await.unwrap().unwrap();
        let second = second.await.unwrap().unwrap();
        assert_eq!(first, second);
        assert_eq!(first["snapshots"][0]["provider"], "codex");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let calls_after_join = Arc::clone(&calls);
        let later = coalescer
            .fetch(key, || async move {
                calls_after_join.fetch_add(1, Ordering::SeqCst);
                Ok(json!({"snapshots": []}))
            })
            .await
            .unwrap();
        assert_eq!(later["snapshots"], json!([]));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_provider_that_was_never_read_does_not_turn_stale() {
        let failed = |updated_at: i64| {
            json!({"snapshots": [{
                "provider":"codex",
                "accountId":"default",
                "status":"error",
                "updatedAt":updated_at,
                "error":"Quota provider request timed out",
                "windows":[]
            }]})
        };

        let merged = merge_quota_snapshots(&failed(1234), failed(5678));
        assert_eq!(merged["snapshots"][0]["status"], "error");
        let marked = mark_quota_payload_stale(&failed(1234), "offline");
        assert_eq!(marked["snapshots"][0]["status"], "error");
    }

    #[test]
    fn repeated_timeouts_keep_the_first_read_time() {
        let read = json!({"snapshots": [{
            "provider":"codex","accountId":"default","status":"ok",
            "updatedAt":1234,"windows":[{"label":"week","usedPercent":37.0}]
        }]});
        let timed_out = json!({"snapshots": [{
            "provider":"codex","accountId":"default","status":"error",
            "updatedAt":5678,"error":"Quota provider request timed out","windows":[]
        }]});

        let once = merge_quota_snapshots(&read, timed_out.clone());
        let twice = merge_quota_snapshots(&once, timed_out);

        assert_eq!(twice["snapshots"][0]["status"], "stale");
        assert_eq!(twice["snapshots"][0]["updatedAt"], 1234);
        assert_eq!(twice["snapshots"][0]["windows"][0]["usedPercent"], 37.0);
    }

    #[test]
    fn slow_provider_keeps_previous_numbers_and_last_read_time() {
        let cached = json!({"snapshots": [{
            "provider":"codex",
            "accountId":"default",
            "status":"ok",
            "updatedAt":1234,
            "windows":[{"label":"week","usedPercent":37.0}]
        }]});
        let fresh = json!({"snapshots": [
            {
                "provider":"codex",
                "accountId":"default",
                "status":"error",
                "updatedAt":5678,
                "error":"Quota provider request timed out",
                "windows":[]
            },
            {
                "provider":"claude",
                "accountId":"default",
                "status":"ok",
                "updatedAt":5678,
                "windows":[{"label":"5h","usedPercent":12.0}]
            }
        ]});

        let merged = merge_quota_snapshots(&cached, fresh);

        assert_eq!(merged["snapshots"][0]["status"], "stale");
        assert_eq!(merged["snapshots"][0]["updatedAt"], 1234);
        assert_eq!(merged["snapshots"][0]["windows"][0]["usedPercent"], 37.0);
        assert_eq!(merged["snapshots"][1]["status"], "ok");
        assert_eq!(merged["snapshots"][1]["windows"][0]["usedPercent"], 12.0);
    }
}

#[cfg(test)]
mod native_usage_profile_tests {
    use super::*;
    use crate::terminal_host::client::ClientHandle;
    use crate::terminal_host::host_error::OutcomeClass;
    use crate::terminal_host::server::actor_test_harness::{mobile_client, test_actor};
    use crate::terminal_host::server::ClientState;
    use std::collections::HashMap;

    #[tokio::test]
    async fn native_usage_profiles_rejects_non_app_and_non_period_inputs_before_scan() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _app_rx) = ClientHandle::test_channels();
        let (cli, _cli_rx) = ClientHandle::test_channels();
        let (mobile, _mobile_rx) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, ClientState::local(app, true)),
                (2, ClientState::local(cli, false)),
                (3, mobile_client(mobile, "synthetic-phone")),
            ]),
            HashMap::new(),
        )
        .await;
        for client in [2, 3] {
            assert_eq!(
                actor
                    .start_native_usage_profiles_request(
                        client,
                        1,
                        &json!({"days": 7, "includeModels": true})
                    )
                    .unwrap_err()
                    .outcome_class(),
                OutcomeClass::Unauthorized
            );
        }
        for invalid in [
            json!({"days": 6}),
            json!({"days": 30, "accountId": "synthetic"}),
            json!({"days": 7, "includeModels": false}),
            json!({"days": 7, "includeModels": true, "model": "synthetic"}),
            json!({}),
        ] {
            assert!(actor
                .start_native_usage_profiles_request(1, 1, &invalid)
                .is_err());
        }
    }
}
