//! Read-only quota list for a management Agent. The fetch is the same
//! snapshot the desktop apps use, and a fresh cache skips another lookup.
use std::time::Instant;

use serde_json::{json, Value};

use crate::agent_quota::{project_dispatch_quotas, QuotaReading};
use crate::management_mcp::ExtraRequest;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{error_response, ok_response};

use super::bot_quota_pacing::compact_quota_view;
use super::client_delivery::LocalClientRole;
use super::deferred_admission::DeferredRequestClass;
use super::host_service_agent_quota::{
    fetch_coalesced_agent_quotas, quota_environment_signature, AGENT_QUOTA_CACHE_TTL,
};
use super::host_service_agent_quota_partial::quota_fetch_payload;
use super::{ClientKind, ServerActor, ServerCommand};

fn denied() -> HostError {
    HostError::unauthorized("A live management MCP capability is required.")
}

pub(super) struct ManagementQuotasFinished<'a> {
    pub(super) client_id: u64,
    pub(super) request_id: i64,
    pub(super) environment_signature: u64,
    pub(super) enabled_providers: Vec<String>,
    pub(super) details: bool,
    pub(super) dispatch_order_mode: alera_core::runtime::DispatchOrderMode,
    pub(super) dispatch_order: Vec<alera_core::agent_order::AgentOrderEntry>,
    pub(super) generation: &'a str,
    pub(super) token: &'a str,
    pub(super) result: HostResult<Value>,
}

/// What an Agent gets. Other readers of the view need no rule.
pub(super) fn with_quota_rule(mut view: Value) -> Value {
    view["howToUse"] = json!(crate::management_lead_rules::WEEKLY_QUOTAS);
    view
}

impl ServerActor {
    pub(super) async fn start_list_agent_quotas(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        let (generation, token) = self.quota_tool_origin(client_id, payload)?;
        if ExtraRequest::parse("alera.list_agent_quotas", &payload["arguments"]).is_err() {
            return Err(HostError::format("Unknown management argument"));
        }
        let details = payload["arguments"]
            .get("details")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if self.quota_cache_is_fresh() {
            let view = self.cached_quota_view().await?;
            let formatted = if details {
                with_quota_rule(view)
            } else {
                let mode = self
                    .runtime_store
                    .bot_dispatch_order_mode()
                    .await
                    .unwrap_or_default();
                let order = self
                    .runtime_store
                    .bot_dispatch_order()
                    .await
                    .unwrap_or_default();
                compact_quota_view(&view, mode, &order, chrono::Utc::now().timestamp_millis())
            };
            self.finish_quota_view_raw(client_id, request_id, &generation, &token, formatted);
            return Ok(());
        }
        let settings = self
            .runtime_store
            .agent_quota_settings()
            .await
            .map_err(|_| HostError::state("Quota settings could not be read."))?;
        // The same empty environment the desktop uses when it sends none.
        // Adopting a foreign signature would store this fetch as if it had
        // used that caller's credentials.
        let signature = quota_environment_signature(&json!({}));
        let enabled = settings.enabled_providers.clone();
        let dispatch_order_mode = self
            .runtime_store
            .bot_dispatch_order_mode()
            .await
            .unwrap_or_default();
        let dispatch_order = self
            .runtime_store
            .bot_dispatch_order()
            .await
            .unwrap_or_default();
        let store = self.runtime_store.clone();
        let coalescer = self.agent_quota_fetch_coalescer.clone();
        let inbox = self.inbox.clone();
        let generation_for_finish = generation.clone();
        let token_for_finish = token.clone();
        self.deferred_admission.schedule(
            DeferredRequestClass::Bulk,
            "managementMcp.listAgentQuotas",
            Some(client_id),
            async move {
                let result = async {
                    let payload = quota_fetch_payload(&settings, &json!({}), None, None);
                    let reply = fetch_coalesced_agent_quotas(
                        coalescer, store, settings, payload, None, None,
                    )
                    .await;
                    reply.map_err(|_| HostError::state("Quota could not be read."))
                }
                .await;
                let _ = inbox.send(ServerCommand::ManagementQuotasFinished {
                    client_id,
                    request_id,
                    environment_signature: signature,
                    enabled_providers: enabled,
                    details,
                    dispatch_order_mode,
                    dispatch_order,
                    generation: generation_for_finish,
                    token: token_for_finish,
                    result,
                });
            },
        )?;
        Ok(())
    }

    pub(super) fn handle_management_quotas_finished(
        &mut self,
        finished: ManagementQuotasFinished<'_>,
    ) {
        let ManagementQuotasFinished {
            client_id,
            request_id,
            environment_signature,
            enabled_providers,
            details,
            dispatch_order_mode,
            dispatch_order,
            generation,
            token,
            result,
        } = finished;
        let view = match result {
            Ok(mut fresh) => {
                self.agent_quota_pace.stabilize_payload(&mut fresh);
                let merged = self
                    .agent_quota_cache
                    .as_ref()
                    .filter(|(_, signature, _)| *signature == environment_signature)
                    .map(|(_, _, cached)| {
                        super::host_service_agent_quota::merge_quota_snapshots(
                            cached,
                            fresh.clone(),
                        )
                    })
                    .unwrap_or_else(|| fresh.clone());
                let view = project_dispatch_quotas(
                    &merged,
                    &enabled_providers,
                    QuotaReading::Current { from_cache: false },
                    &self.agent_quota_pace,
                );
                self.note_quota_pace(&fresh);
                self.note_quota_retries(&fresh, environment_signature);
                self.agent_quota_cache = Some((Instant::now(), environment_signature, merged));
                self.schedule_quota_threshold_check();
                self.broadcast_authenticated(crate::terminal_host::protocol::event(
                    "agentQuotasChanged",
                    json!({}),
                ));
                view
            }
            Err(_) => {
                if let Some((_, signature, cached)) = &self.agent_quota_cache {
                    if *signature == environment_signature {
                        project_dispatch_quotas(
                            cached,
                            &enabled_providers,
                            QuotaReading::Stale,
                            &self.agent_quota_pace,
                        )
                    } else {
                        project_dispatch_quotas(
                            &json!({ "snapshots": [] }),
                            &enabled_providers,
                            QuotaReading::Unread,
                            &self.agent_quota_pace,
                        )
                    }
                } else {
                    project_dispatch_quotas(
                        &json!({ "snapshots": [] }),
                        &enabled_providers,
                        QuotaReading::Unread,
                        &self.agent_quota_pace,
                    )
                }
            }
        };
        let formatted = if details {
            with_quota_rule(view)
        } else {
            compact_quota_view(
                &view,
                dispatch_order_mode,
                &dispatch_order,
                chrono::Utc::now().timestamp_millis(),
            )
        };
        self.finish_quota_view_raw(client_id, request_id, generation, token, formatted);
    }

    /// Answers a direct call from the cache. A cold cache names the gap and
    /// does not start a provider lookup on the actor.
    pub(super) async fn cached_quota_view(&self) -> HostResult<Value> {
        let settings = self
            .runtime_store
            .agent_quota_settings()
            .await
            .map_err(|_| HostError::state("Quota settings could not be read."))?;
        let reading = match &self.agent_quota_cache {
            Some((fetched_at, _, _)) if fetched_at.elapsed() < AGENT_QUOTA_CACHE_TTL => {
                QuotaReading::Current { from_cache: true }
            }
            Some(_) => QuotaReading::Stale,
            None => QuotaReading::Unread,
        };
        let payload = self
            .agent_quota_cache
            .as_ref()
            .map(|(_, _, cached)| cached)
            .cloned()
            .unwrap_or_else(|| json!({ "snapshots": [] }));
        Ok(project_dispatch_quotas(
            &payload,
            &settings.enabled_providers,
            reading,
            &self.agent_quota_pace,
        ))
    }

    fn quota_cache_is_fresh(&self) -> bool {
        self.agent_quota_cache
            .as_ref()
            .is_some_and(|(fetched_at, _, _)| fetched_at.elapsed() < AGENT_QUOTA_CACHE_TTL)
    }

    fn quota_tool_origin(&self, client_id: u64, payload: &Value) -> HostResult<(String, String)> {
        self.require_auth(client_id)?;
        if !self.clients.get(&client_id).is_some_and(|client| {
            client.kind == ClientKind::Local && client.local_role == LocalClientRole::Cli
        }) {
            return Err(denied());
        }
        let generation = payload
            .get("generation")
            .and_then(Value::as_str)
            .ok_or_else(denied)?;
        let token = payload
            .get("capability")
            .and_then(Value::as_str)
            .ok_or_else(denied)?;
        if !self.management_agent.authorize_mcp(generation, token, true) {
            return Err(denied());
        }
        Ok((generation.to_owned(), token.to_owned()))
    }

    fn finish_quota_view(
        &self,
        client_id: u64,
        request_id: i64,
        generation: &str,
        token: &str,
        view: Value,
    ) {
        self.finish_quota_view_raw(
            client_id,
            request_id,
            generation,
            token,
            with_quota_rule(view),
        );
    }

    fn finish_quota_view_raw(
        &self,
        client_id: u64,
        request_id: i64,
        generation: &str,
        token: &str,
        view: Value,
    ) {
        if !self.management_agent.authorize_mcp(generation, token, true) {
            self.client_write(client_id, error_response(request_id, &denied()));
            return;
        }
        self.client_write(client_id, ok_response(request_id, view));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Instant;

    use serde_json::json;

    use super::ManagementQuotasFinished;
    use crate::management_lead_rules::WEEKLY_QUOTAS;
    use crate::terminal_host::client::ClientHandle;
    use crate::terminal_host::server::actor_test_harness::{local_client, test_actor};

    #[tokio::test]
    async fn list_agent_quotas_projects_the_cache_without_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let (cli, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(cli))]),
            HashMap::new(),
        )
        .await;
        let now_ms = chrono::Utc::now().timestamp_millis();
        actor.agent_quota_cache = Some((
            Instant::now(),
            0,
            json!({
                "environment": {"TOKEN": true},
                "snapshots": [{
                    "provider": "codex",
                    "accountId": "default",
                    "displayName": "ada@example.com",
                    "status": "ok",
                    "updatedAt": now_ms,
                    "windows": [{"label": "Week", "usedPercent": 20.0, "resetsAt": now_ms + 7_200_000}]
                }]
            }),
        ));
        let (generation, token) = actor.management_agent.test_capability();
        let call = json!({
            "generation": generation,
            "capability": token,
            "tool": "alera.list_agent_quotas",
            "arguments": {}
        });
        // Default call returns compact one-line summary with merged unavailable row.
        let compact = actor
            .handle_management_mcp_request(1, "managementMcp.call", &call)
            .await
            .unwrap();
        let compact_encoded = compact.to_string();
        assert!(!compact_encoded.contains("ada@example.com"));
        assert!(!compact_encoded.contains("displayName"));
        assert!(!compact_encoded.contains("TOKEN"));
        assert_eq!(compact["fromCache"], true);
        assert_eq!(compact["stale"], false);
        assert_eq!(compact["mode"], "auto");
        assert!(compact.get("howToUse").is_none());
        let compact_agents = compact["agents"].as_array().unwrap();
        assert_eq!(compact_agents.len(), 1);
        assert!(compact_agents[0]
            .as_str()
            .unwrap()
            .starts_with("#1 codex: ok | "));
        assert!(compact["unavailable"]
            .as_str()
            .unwrap()
            .starts_with("unavailable/not installed: "));

        // details=true returns full raw view without secrets.
        let mut detailed_call = call.clone();
        detailed_call["arguments"] = json!({"details": true});
        let view = actor
            .handle_management_mcp_request(1, "managementMcp.call", &detailed_call)
            .await
            .unwrap();
        let encoded = view.to_string();
        assert!(!encoded.contains("ada@example.com"));
        assert!(!encoded.contains("displayName"));
        assert!(!encoded.contains("TOKEN"));
        assert!(compact_encoded.len() < encoded.len());
        assert_eq!(view["fromCache"], true);
        assert_eq!(view["stale"], false);
        assert_eq!(view["howToUse"], WEEKLY_QUOTAS);
        let codex = view["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(codex["verdict"], "available");
        assert_eq!(codex["periods"][0]["remainingPercent"], 80.0);
        assert_eq!(codex["pace"], "insufficient");
        assert!(codex["paceReason"].as_str().is_some());
        assert!(codex.get("account").is_none());
        let mut bad = call.clone();
        bad["arguments"] = json!({"token": "x"});
        assert!(actor
            .handle_management_mcp_request(1, "managementMcp.call", &bad)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn quota_finish_estimates_against_prior_history_and_records_fresh_sample() {
        let dir = tempfile::tempdir().unwrap();
        let (cli, mut rx) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(cli))]),
            HashMap::new(),
        )
        .await;
        let (generation, token) = actor.management_agent.test_capability();
        let now = 1_000_000_000_000_i64;
        let hour = 3_600_000_i64;
        let first = json!({
            "snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now - hour,
                "windows": [{"label": "Session", "usedPercent": 20.0, "resetsAt": now + 6 * hour}]
            }]
        });
        actor.handle_management_quotas_finished(ManagementQuotasFinished {
            client_id: 1,
            request_id: 1,
            environment_signature: 0,
            enabled_providers: vec!["codex".into()],
            details: true,
            dispatch_order_mode: alera_core::runtime::DispatchOrderMode::Auto,
            dispatch_order: Vec::new(),
            generation: &generation,
            token: &token,
            result: Ok(first),
        });
        let second = json!({
            "snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now,
                "windows": [{"label": "Session", "usedPercent": 40.0, "resetsAt": now + 6 * hour}]
            }]
        });
        actor.handle_management_quotas_finished(ManagementQuotasFinished {
            client_id: 1,
            request_id: 2,
            environment_signature: 0,
            enabled_providers: vec!["codex".into()],
            details: true,
            dispatch_order_mode: alera_core::runtime::DispatchOrderMode::Auto,
            dispatch_order: Vec::new(),
            generation: &generation,
            token: &token,
            result: Ok(second),
        });
        let told: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|frame| frame.as_json())
            .filter(|reply| reply.to_string().contains(WEEKLY_QUOTAS))
            .collect();
        assert_eq!(
            told.len(),
            2,
            "each answer about quotas says how to use them"
        );
        // Cached view after the second fetch must still estimate 3h remaining
        // by comparing the cached t=now reading against the t=now-hour baseline.
        let cached = actor.cached_quota_view().await.unwrap();
        let codex = cached["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(codex["estimatedRemainingMs"], 3 * hour);
        assert_eq!(codex["soonestPeriod"], "Session");
        assert_eq!(codex["paceIsEstimate"], true);
    }
}
