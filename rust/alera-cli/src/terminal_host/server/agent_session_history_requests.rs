//! Shared bounded history search. Mobile uses the existing authenticated
//! full-control connection; no second history-specific grant is required.
//! This handler owns no PTYs and
//! accepts no file paths or account roots from the RPC caller.
use std::path::PathBuf;

use super::{ClientKind, ServerActor};
use alera_core::global_agent_search::AgentSessionSearchQuery;
use alera_core::runtime::{MobileDevicePermission, RuntimeStore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::agent_history_sync::search_roots;
use crate::agent_session_history_scan::RegisteredHistoryWorkspace;
use crate::agent_session_history_service::{
    clear_history_search_cache, search_history_on_demand, HistorySearchState,
};
use crate::terminal_host::host_error::{HostError, HostResult};

pub(super) struct AgentSessionHistoryRequestHandler {
    store: RuntimeStore,
    private_dir: PathBuf,
    state: HistorySearchState,
}

impl AgentSessionHistoryRequestHandler {
    pub(super) fn new(
        store: RuntimeStore,
        runtime_dir: PathBuf,
        state: HistorySearchState,
    ) -> Self {
        Self {
            store,
            private_dir: runtime_dir.join("agent-session-search"),
            state,
        }
    }

    pub(super) async fn search(&self, payload: &Value) -> HostResult<Value> {
        let query = parse_history_search_query(payload)?;
        let workspaces = self
            .store
            .list_all_workspaces()
            .await
            .map_err(|err| HostError::state(err.to_string()))?;
        let registered: Vec<_> = workspaces
            .into_iter()
            .filter(|workspace| {
                !workspace.instance_id.is_empty()
                    && !workspace.project_id.is_empty()
                    && !workspace.id.is_empty()
                    && query
                        .project_id
                        .as_ref()
                        .is_none_or(|id| id == &workspace.project_id)
                    && query
                        .workspace_id
                        .as_ref()
                        .is_none_or(|id| id == &workspace.id)
            })
            .map(|workspace| RegisteredHistoryWorkspace {
                runtime_instance_id: workspace.instance_id,
                project_id: workspace.project_id,
                workspace_id: workspace.id,
                path: workspace.path.into(),
            })
            .collect();
        let settings = self
            .store
            .agent_quota_settings()
            .await
            .map_err(|err| HostError::state(err.to_string()))?;
        let roots = search_roots(&settings)
            .await
            .into_iter()
            .filter(|root| {
                query
                    .provider
                    .as_deref()
                    .is_none_or(|provider| root.provider == provider)
                    && query
                        .provider_account_id
                        .as_deref()
                        .is_none_or(|account| root.account_id == account)
            })
            .collect::<Vec<_>>();
        let result = search_history_on_demand(
            &self.private_dir,
            &self.state,
            &roots,
            &registered,
            &query,
            true,
        )
        .await
        .map_err(|err| HostError::state(err.to_string()))?;
        Ok(json!({
            "hits": result.hits,
            "visitedFiles": result.visited_files,
            "parsedFiles": result.parsed_files,
            "reusedFiles": result.reused_files,
            "indexReused": result.index_reused,
            "scanTruncated": result.scan_truncated,
            "writes": {
                "added": result.writes.added,
                "updated": result.writes.updated,
                "unchanged": result.writes.unchanged,
                "trimmed": result.writes.trimmed,
            },
            "openPolicy": "preview_only"
        }))
    }

    pub(super) async fn clear(&self) -> HostResult<Value> {
        clear_history_search_cache(&self.private_dir, &self.state)
            .await
            .map_err(|err| HostError::state(err.to_string()))?;
        Ok(json!({"cleared": true, "providerFilesPreserved": true}))
    }
}

/// Account selectors remain opaque; clients never choose arbitrary file paths.
pub(super) fn mobile_history_account_key(provider: &str, account: &str) -> String {
    hex::encode(Sha256::digest(
        serde_json::to_vec(&(provider, account)).expect("serializable account key"),
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MobileHistoryConnection {
    Paired(String),
    Relay(String),
}

impl MobileHistoryConnection {
    // Recheck the ordinary paired-device record, not a history-specific grant.
    // Relay authorization is owned by the existing authenticated relay session;
    // the deferred scheduler drops responses when its client disconnects.
    pub(super) async fn current_identity(&self, store: &RuntimeStore) -> HostResult<String> {
        match self {
            Self::Relay(id) => Ok(id.clone()),
            Self::Paired(id) => {
                let device = store
                    .find_mobile_device(id)
                    .await
                    .map_err(|_| HostError::state("Paired device unavailable"))?
                    .filter(|device| {
                        device.revoked_at.is_none()
                            && device.permission == MobileDevicePermission::FullControl
                    })
                    .ok_or_else(|| {
                        HostError::unauthorized("Paired device is no longer authorized")
                    })?;
                Ok(device.token_hash)
            }
        }
    }

    fn id(&self) -> &str {
        match self {
            Self::Paired(id) | Self::Relay(id) => id,
        }
    }
}

impl ServerActor {
    pub(super) fn mobile_history_connection(
        &self,
        client_id: u64,
        verb: &str,
    ) -> HostResult<MobileHistoryConnection> {
        self.require_auth(client_id)?;
        self.require_request_allowed(client_id, verb)?;
        let client = self
            .clients
            .get(&client_id)
            .ok_or_else(|| HostError::unauthorized("Device disconnected"))?;
        if client.kind != ClientKind::Mobile {
            return Err(HostError::unauthorized(
                "Mobile history requires an authenticated mobile connection",
            ));
        }
        let id = client
            .mobile_device_id
            .as_ref()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| HostError::unauthorized("Mobile identity unavailable"))?;
        if let Some(relay) = &client.relay_client_id {
            if relay != id {
                return Err(HostError::unauthorized("Relay identity changed"));
            }
            Ok(MobileHistoryConnection::Relay(id.clone()))
        } else {
            Ok(MobileHistoryConnection::Paired(id.clone()))
        }
    }

    pub(super) async fn mobile_history_access(
        &self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let connection = self.mobile_history_connection(client_id, "mobile.agentHistory.access")?;
        connection.current_identity(&self.runtime_store).await?;
        Ok(json!({"enabled":true,"deviceId":connection.id(),
            "workspaceId":optional_scope(payload,"workspaceId",256)?,
            "resumeEnabled":true,"expiresAt":null,"authorization":"pairedDevice"}))
    }

    pub(super) fn start_mobile_history_read(
        &self,
        client_id: u64,
        request_id: i64,
        verb: &str,
        payload: &Value,
    ) -> HostResult<()> {
        let connection = self.mobile_history_connection(client_id, verb)?;
        let store = self.runtime_store.clone();
        let handler = AgentSessionHistoryRequestHandler::new(
            store.clone(),
            self.runtime_dir.clone(),
            self.history_search_state.clone(),
        );
        let payload = payload.clone();
        let preview = verb == "mobile.agentHistory.preview";
        let locate = verb == "mobile.agentHistory.locate";
        self.start_deferred_request(client_id, request_id, verb, async move {
            let identity = connection.current_identity(&store).await?;
            let result = if preview {
                super::agent_history_resume::preview_mobile_history(&store, &payload).await?
            } else if locate {
                super::agent_history_resume::locate_mobile_history(&store, &payload).await?
            } else {
                let mut search = payload.clone();
                // Local history retains its explicit indexing consent.
                // Invoking mobile search on an authenticated connection is the
                // user's opt-in; never require a separate per-search grant.
                search["consentToIndexUserText"] = json!(true);
                if let Some(account) = optional_scope(&search, "accountId", 64)? {
                    let provider = optional_scope(&search, "provider", 32)?;
                    let settings = store.agent_quota_settings().await
                        .map_err(|_| HostError::state("History account unavailable"))?;
                    let roots = search_roots(&settings).await;
                    let mut matches = roots.iter().filter(|root| provider.as_ref().is_none_or(|p| p == &root.provider) &&
                        mobile_history_account_key(&root.provider, &root.account_id) == account);
                    let root = matches.next().ok_or_else(|| HostError::state("History account unavailable"))?;
                    if matches.next().is_some() { return Err(HostError::state("History account is ambiguous")); }
                    search["provider"] = json!(root.provider);
                    search["accountId"] = json!(root.account_id);
                }
                let query = parse_history_search_query(&search)?;
                let value = handler.search(&search).await?;
                let hits = value["hits"].as_array().ok_or_else(|| HostError::state("Invalid history result"))?;
                let items = hits.iter().filter_map(|hit| {
                    let session = &hit["session"];
                    let workspace = session["workspaceId"].as_str()?;
                    let project = session["projectId"].as_str()?;
                    if query.workspace_id.as_deref().is_some_and(|id| id != workspace)
                        || query.project_id.as_deref().is_some_and(|id| id != project) { return None; }
                    let provider = session["provider"].as_str()?;
                    let account = session["providerAccountId"].as_str()?;
                    let native = session["providerSessionId"].as_str()?;
                    if !matches!(provider, "claude" | "codex") || account.is_empty()
                        || uuid::Uuid::parse_str(native).ok().is_none_or(|id| id.to_string() != native) { return None; }
                    Some(json!({"workspaceId":workspace,"projectId":project,
                        "provider":provider,"accountId":mobile_history_account_key(provider, account),"providerSessionId":native,
                        "title":session["title"],"goal":session["goal"],"updatedAtMs":session["updatedAtMs"],
                        "matchField":hit["matchField"]}))
                }).collect::<Vec<_>>();
                json!({"workspaceId":query.workspace_id,"items":items,"scanTruncated":value["scanTruncated"],"readOnly":true})
            };
            if connection.current_identity(&store).await? != identity {
                return Err(HostError::unauthorized("Paired device authorization changed"));
            }
            Ok(result)
        })
    }
}

fn optional_scope(payload: &Value, key: &str, max: usize) -> HostResult<Option<String>> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value))
            if !value.trim().is_empty()
                && value.len() <= max
                && !value.chars().any(char::is_control) =>
        {
            Ok(Some(value.clone()))
        }
        _ => Err(HostError::format(format!(
            "Invalid Agent history {key} filter"
        ))),
    }
}

fn parse_history_search_query(payload: &Value) -> HostResult<AgentSessionSearchQuery> {
    if payload.get("consentToIndexUserText") != Some(&Value::Bool(true)) {
        return Err(HostError::state(
            "Explicit local consent to index bounded user messages is required",
        ));
    }
    let text = payload
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("Search text is required"))?;
    if text.trim().is_empty() || text.chars().count() > 256 || text.contains('\0') {
        return Err(HostError::format("Search query must be 1–256 characters"));
    }
    let provider = optional_scope(payload, "provider", 32)?;
    if provider
        .as_deref()
        .is_some_and(|provider| !matches!(provider, "claude" | "codex"))
    {
        return Err(HostError::format("Unsupported history provider filter"));
    }
    let max_results = match payload.get("maxResults") {
        None | Some(Value::Null) => 30,
        Some(Value::Number(number)) => number
            .as_u64()
            .filter(|count| (1..=100).contains(count))
            .ok_or_else(|| HostError::format("maxResults must be 1–100"))?
            as usize,
        _ => return Err(HostError::format("Invalid maxResults")),
    };
    Ok(AgentSessionSearchQuery {
        text: text.to_owned(),
        project_id: optional_scope(payload, "projectId", 256)?,
        workspace_id: optional_scope(payload, "workspaceId", 256)?,
        provider,
        provider_account_id: optional_scope(payload, "accountId", 256)?,
        max_results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mobile_history_uses_existing_pairing_and_relay_without_grants() {
        use super::super::actor_test_harness::{local_client, mobile_client, test_actor};
        use crate::terminal_host::client::ClientHandle;
        use alera_core::runtime::{MobileDevice, MobileDevicePermission};
        use std::collections::HashMap;
        let dir = tempfile::tempdir().unwrap();
        let (local_handle, _local_rx) = ClientHandle::test_channels();
        let (phone_handle, _phone_rx) = ClientHandle::test_channels();
        let (other_handle, _other_rx) = ClientHandle::test_channels();
        let (relay_handle, _relay_rx) = ClientHandle::test_channels();
        let mut relay = mobile_client(relay_handle, "relay");
        relay.relay_client_id = Some("relay".into());
        let actor = test_actor(
            &dir,
            HashMap::from([
                (1, local_client(local_handle)),
                (2, mobile_client(phone_handle, "phone")),
                (3, mobile_client(other_handle, "other")),
                (4, relay),
            ]),
            HashMap::new(),
        )
        .await;
        let store = &actor.runtime_store;
        store
            .upsert_mobile_device(MobileDevice {
                id: "phone".into(),
                display_name: "Phone".into(),
                token_hash: "token".into(),
                public_key_b64: None,
                permission: MobileDevicePermission::FullControl,
                paired_at: chrono::Utc::now(),
                last_seen_at: None,
                last_ip: None,
                revoked_at: None,
            })
            .await
            .unwrap();
        let access = actor.mobile_history_access(2, &json!({})).await.unwrap();
        assert_eq!(access["enabled"], true);
        assert_eq!(access["resumeEnabled"], true);
        assert!(access["expiresAt"].is_null());
        assert!(access["workspaceId"].is_null());
        assert_eq!(
            actor
                .mobile_history_access(2, &json!({"workspaceId":"any-workspace"}))
                .await
                .unwrap()["enabled"],
            true
        );
        assert!(actor.mobile_history_access(3, &json!({})).await.is_err());
        assert!(actor.mobile_history_access(1, &json!({})).await.is_err());
        assert_eq!(
            actor.mobile_history_access(4, &json!({})).await.unwrap()["enabled"],
            true
        );
        for verb in [
            "mobile.agentHistory.search",
            "mobile.agentHistory.preview",
            "mobile.agentHistory.locate",
            "mobile.agentHistory.resume",
        ] {
            assert!(actor.mobile_history_connection(2, verb).is_ok());
            assert!(actor.mobile_history_connection(4, verb).is_ok());
        }
        store.revoke_mobile_device("phone").await.unwrap();
        assert!(actor.mobile_history_access(2, &json!({})).await.is_err());
        assert_eq!(
            mobile_history_account_key("codex", "C:/private/account").len(),
            64
        );
        assert_ne!(
            mobile_history_account_key("codex", "C:/private/account"),
            mobile_history_account_key("claude", "C:/private/account")
        );
    }

    #[test]
    fn history_rpc_requires_opt_in_and_rejects_bad_filters() {
        let base = json!({"text": "Windows 注音", "maxResults": 30});
        assert!(parse_history_search_query(&base).is_err());
        let mut base = base;
        base["consentToIndexUserText"] = json!(true);
        assert_eq!(
            parse_history_search_query(&base).unwrap().text,
            "Windows 注音"
        );
        base["provider"] = json!("unsupported");
        assert!(parse_history_search_query(&base).is_err());
        base["provider"] = json!("claude");
        base["accountId"] = json!("secondary");
        assert_eq!(
            parse_history_search_query(&base)
                .unwrap()
                .provider_account_id
                .as_deref(),
            Some("secondary")
        );
        base["maxResults"] = json!(1000);
        assert!(parse_history_search_query(&base).is_err());
    }

    #[tokio::test]
    async fn search_without_consent_does_not_scan_or_create_cache() {
        let temp = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(temp.path()).await.unwrap();
        let handler = AgentSessionHistoryRequestHandler::new(
            store,
            temp.path().to_path_buf(),
            Default::default(),
        );
        let result = handler.search(&json!({"text":"private history"})).await;
        assert!(result.is_err());
        assert!(!temp.path().join("agent-session-search").exists());
    }

    #[test]
    fn history_rpcs_are_local_only_and_use_deferred_scheduler() {
        use super::super::request_route_policy::{request_route_policy, DeferredReadRoute};
        let search = request_route_policy("agentHistory.search");
        assert!(!search.mobile_allowed);
        assert_eq!(
            search.deferred_read,
            Some(DeferredReadRoute::AgentHistorySearch)
        );
        let clear = request_route_policy("agentHistory.clear");
        assert!(!clear.mobile_allowed);
        assert_eq!(
            clear.deferred_read,
            Some(DeferredReadRoute::AgentHistoryClear)
        );
    }
}
