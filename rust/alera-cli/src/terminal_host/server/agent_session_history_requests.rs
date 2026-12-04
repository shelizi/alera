//! Consent-gated history search. Local search remains local-only; the mobile
//! projection requires an explicit, expiring Host-local device/workspace grant.
//! This handler owns no PTYs and
//! accepts no file paths or account roots from the RPC caller.
use std::path::PathBuf;

use alera_core::global_agent_search::AgentSessionSearchQuery;
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use chrono::{Duration, Utc};
use sha2::{Digest, Sha256};
use super::{ClientKind, ServerActor};
use serde_json::{json, Value};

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

// Private metadata keys are scoped to the paired device and registered worktree.
// A new token, changed workspace identity, archived workspace or expired grant
// invalidates authorization. Remote callers cannot write these metadata keys.
pub(super) fn mobile_history_account_key(provider: &str, account: &str) -> String {
    hex::encode(Sha256::digest(serde_json::to_vec(&(provider, account)).expect("serializable account key")))
}

fn mobile_grant_key(device: &str, workspace: &str) -> String {
    format!("history.mobileGrantV1.{}", hex::encode(Sha256::digest(
        serde_json::to_vec(&(device, workspace)).expect("serializable grant key")
    )))
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct MobileHistoryGrant {
    identity: String,
    nonce: String,
    expires_at: chrono::DateTime<Utc>,
    #[serde(default)]
    allow_resume: bool,
}

async fn mobile_grant_identity(store: &RuntimeStore, device: &str, workspace: &str) -> HostResult<String> {
    let device = store.find_mobile_device(device).await
        .map_err(|_| HostError::state("Paired device unavailable"))?
        .filter(|device| device.revoked_at.is_none())
        .ok_or_else(|| HostError::unauthorized("A directly paired, non-revoked device is required"))?;
    let workspace = store.find_workspace(workspace).await
        .map_err(|_| HostError::state("Registered workspace unavailable"))?
        .filter(|workspace| workspace.status == WorkspaceStatus::Active && workspace.archived_at.is_none()
            && !workspace.instance_id.is_empty() && !workspace.project_id.is_empty())
        .ok_or_else(|| HostError::state("An active, registered workspace is required"))?;
    let identity = json!([device.id, device.token_hash, workspace.id, workspace.project_id, workspace.instance_id, workspace.host_id, workspace.path]);
    Ok(hex::encode(Sha256::digest(serde_json::to_vec(&identity)
        .map_err(|_| HostError::state("Grant identity unavailable"))?)))
}

async fn read_mobile_history_grant(store: &RuntimeStore, device: &str, workspace: &str) -> HostResult<Option<MobileHistoryGrant>> {
    let identity = mobile_grant_identity(store, device, workspace).await?;
    let stored = store.get_metadata(&mobile_grant_key(device, workspace)).await
        .map_err(|_| HostError::state("Mobile history authorization unavailable"))?;
    Ok(stored.and_then(|value| serde_json::from_str::<MobileHistoryGrant>(&value).ok())
        .filter(|grant| grant.identity == identity && grant.expires_at > Utc::now()))
}

pub(super) async fn require_mobile_history_grant(store: &RuntimeStore, device: &str, workspace: &str) -> HostResult<MobileHistoryGrant> {
    read_mobile_history_grant(store, device, workspace).await?
        .ok_or_else(|| HostError::unauthorized("Enable mobile history access for this device and workspace on the Host first"))
}

fn required_scope(payload: &Value, key: &str) -> HostResult<String> {
    optional_scope(payload, key, 256)?.ok_or_else(|| HostError::format(format!("{key} is required")))
}

impl ServerActor {
    pub(super) fn mobile_history_device(&self, client_id: u64) -> HostResult<String> {
        self.require_auth(client_id)?;
        let client = self.clients.get(&client_id).ok_or_else(|| HostError::unauthorized("Device disconnected"))?;
        if client.kind != ClientKind::Mobile || client.relay_client_id.is_some() {
            return Err(HostError::unauthorized("History access requires a directly paired device (LAN or VPN)"));
        }
        client.mobile_device_id.clone().filter(|id| !id.is_empty() && id.len() <= 256)
            .ok_or_else(|| HostError::unauthorized("Paired device identity unavailable"))
    }

    pub(super) async fn set_mobile_history_access(&self, payload: &Value) -> HostResult<Value> {
        let device = required_scope(payload, "deviceId")?;
        let workspace = required_scope(payload, "workspaceId")?;
        let key = mobile_grant_key(&device, &workspace);
        if let Some(enabled) = payload.get("enabled") {
            let enabled = enabled.as_bool().ok_or_else(|| HostError::format("enabled must be boolean"))?;
            let allow_resume = match payload.get("allowResume") {
                None => false,
                Some(Value::Bool(value)) => *value,
                _ => return Err(HostError::format("allowResume must be boolean")),
            };
            if allow_resume && !enabled { return Err(HostError::format("Resume permission requires an enabled grant")); }
            let value = if enabled {
                let grant = MobileHistoryGrant {
                    identity: mobile_grant_identity(&self.runtime_store, &device, &workspace).await?,
                    nonce: uuid::Uuid::new_v4().to_string(),
                    expires_at: Utc::now() + Duration::hours(24),
                    allow_resume,
                };
                serde_json::to_string(&grant).map_err(|_| HostError::state("Could not encode history authorization"))?
            } else { String::new() };
            self.runtime_store.set_metadata(&key, &value).await
                .map_err(|_| HostError::state("Could not save mobile history authorization"))?;
            if !enabled { return Ok(json!({"enabled":false,"deviceId":device,"workspaceId":workspace})); }
        }
        mobile_history_access(&self.runtime_store, &device, &workspace).await
    }

    pub(super) async fn mobile_history_access(&self, client_id: u64, payload: &Value) -> HostResult<Value> {
        let device = self.mobile_history_device(client_id)?;
        let workspace = required_scope(payload, "workspaceId")?;
        mobile_history_access(&self.runtime_store, &device, &workspace).await
    }

    pub(super) fn start_mobile_history_read(&self, client_id: u64, request_id: i64, verb: &str, payload: &Value) -> HostResult<()> {
        let device = self.mobile_history_device(client_id)?;
        let store = self.runtime_store.clone();
        let handler = AgentSessionHistoryRequestHandler::new(store.clone(), self.runtime_dir.clone(), self.history_search_state.clone());
        let workspace = required_scope(payload, "workspaceId")?;
        let payload = payload.clone();
        let preview = verb == "mobile.agentHistory.preview";
        let locate = verb == "mobile.agentHistory.locate";
        self.start_deferred_request(client_id, request_id, verb, async move {
            let grant = require_mobile_history_grant(&store, &device, &workspace).await?;
            let result = if preview {
                super::agent_history_resume::preview_mobile_history(&store, &payload).await?
            } else if locate {
                super::agent_history_resume::locate_mobile_history(&store, &payload).await?
            } else {
                if payload.get("accountId").is_some() || payload.get("projectId").is_some() {
                    return Err(HostError::format("Mobile search accepts only a workspace and provider filter"));
                }
                let query = parse_history_search_query(&payload)?;
                if query.workspace_id.as_deref() != Some(workspace.as_str()) {
                    return Err(HostError::format("Exact workspace scope is required"));
                }
                let value = handler.search(&payload).await?;
                // The shared index already checks registered native provenance.
                // Return only bounded, scoped, previewable source identities.
                let hits = value["hits"].as_array().ok_or_else(|| HostError::state("Invalid history result"))?;
                let items = hits.iter().filter_map(|hit| {
                    let session = &hit["session"];
                    if session["workspaceId"].as_str() != Some(workspace.as_str()) { return None; }
                    let provider = session["provider"].as_str()?;
                    let account = session["providerAccountId"].as_str()?;
                    let native = session["providerSessionId"].as_str()?;
                    let project = session["projectId"].as_str()?;
                    if !matches!(provider, "claude" | "codex") || account.is_empty()
                        || uuid::Uuid::parse_str(native).ok().is_none_or(|id| id.to_string() != native) { return None; }
                    Some(json!({"workspaceId":workspace,"projectId":project,
                        "provider":provider,"accountId":mobile_history_account_key(provider, account),"providerSessionId":native,
                        "title":session["title"],"goal":session["goal"],"updatedAtMs":session["updatedAtMs"],
                        "matchField":hit["matchField"]}))
                }).collect::<Vec<_>>();
                json!({"workspaceId":workspace,"items":items,"scanTruncated":value["scanTruncated"],"readOnly":true})
            };
            // A revocation or replacement during a deferred read invalidates
            // that result, including a request that waited behind the FTS lock.
            if require_mobile_history_grant(&store, &device, &workspace).await? != grant {
                return Err(HostError::unauthorized("Mobile history authorization changed"));
            }
            Ok(result)
        })
    }
}

async fn mobile_history_access(store: &RuntimeStore, device: &str, workspace: &str) -> HostResult<Value> {
    let grant = read_mobile_history_grant(store, device, workspace).await?;
    Ok(json!({"enabled":grant.is_some(),"deviceId":device,"workspaceId":workspace,
        "resumeEnabled":grant.as_ref().is_some_and(|grant| grant.allow_resume),
        "expiresAt":grant.map(|value| value.expires_at)}))
}

pub(super) async fn require_mobile_history_resume_grant(store: &RuntimeStore, device: &str, workspace: &str) -> HostResult<MobileHistoryGrant> {
    let grant = require_mobile_history_grant(store, device, workspace).await?;
    if !grant.allow_resume { return Err(HostError::unauthorized("The Host grant permits preview only; exact resume is not authorized")); }
    Ok(grant)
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
    async fn mobile_history_grant_is_scoped_expiring_and_revocable() {
        use alera_core::runtime::{MobileDevice, MobileDevicePermission, Project, ProjectKind, Workspace, WorkspaceKind};
        use crate::terminal_host::client::ClientHandle;
        use super::super::actor_test_harness::{mobile_client, local_client, test_actor};
        use std::collections::HashMap;
        let dir = tempfile::tempdir().unwrap();
        let (local_handle, _local_rx) = ClientHandle::test_channels();
        let (phone_handle, _phone_rx) = ClientHandle::test_channels();
        let (other_handle, _other_rx) = ClientHandle::test_channels();
        let (relay_handle, _relay_rx) = ClientHandle::test_channels();
        let mut relay = mobile_client(relay_handle, "phone");
        relay.relay_client_id = Some("relay".into());
        let actor = test_actor(&dir, HashMap::from([(1, local_client(local_handle)), (2, mobile_client(phone_handle, "phone")), (3, mobile_client(other_handle, "other")), (4, relay)]), HashMap::new()).await;
        let store = &actor.runtime_store;
        let now = Utc::now();
        for id in ["phone", "other"] {
            store.upsert_mobile_device(MobileDevice {
                id:id.into(), display_name:id.into(), token_hash:format!("token-{id}"),
                public_key_b64:None, permission:MobileDevicePermission::FullControl, paired_at:now,
                last_seen_at:None, revoked_at:None,
            }).await.unwrap();
        }
        store.upsert_project(Project {
            id:"project".into(),name:"Project".into(),repo_path:dir.path().to_string_lossy().into_owned(),
            created_at:now,updated_at:now,kind:ProjectKind::Folder,
        }).await.unwrap();
        for id in ["ws","other-ws"] {
            store.upsert_workspace(Workspace {
                id:id.into(),instance_id:"instance".into(),host_id:"host".into(),project_id:"project".into(),
                name:id.into(),branch:None,path:dir.path().join(id).to_string_lossy().into_owned(),
                created_at:now,updated_at:now,kind:WorkspaceKind::Main,status:WorkspaceStatus::Active,
                source_branch:None,reuses_existing_branch:false,is_pinned:false,tag_ids:vec![],tag_names:vec![],
                section_id:None,parent_workspace_id:None,child_count:0,archived_at:None,
            }).await.unwrap();
        }
        let request=json!({"workspaceId":"ws","deviceId":"other"});
        assert_eq!(actor.mobile_history_access(2,&request).await.unwrap()["enabled"],false);
        assert!(require_mobile_history_grant(store,"phone","ws").await.is_err());
        assert!(!dir.path().join("agent-session-search").exists());
        assert!(actor.require_request_allowed(2,"agentHistory.mobileAccess.set").is_err());
        assert!(actor.mobile_history_access(4,&request).await.is_err());
        let grant_request=json!({"deviceId":"phone","workspaceId":"ws","enabled":true});
        assert_eq!(actor.set_mobile_history_access(&grant_request).await.unwrap()["enabled"],true);
        let initial=require_mobile_history_grant(store,"phone","ws").await.unwrap();
        assert!(require_mobile_history_resume_grant(store,"phone","ws").await.is_err());
        assert!(!initial.allow_resume);
        assert_eq!(actor.set_mobile_history_access(&json!({"deviceId":"phone","workspaceId":"ws","enabled":true,"allowResume":true})).await.unwrap()["resumeEnabled"],true);
        assert!(require_mobile_history_resume_grant(store,"phone","ws").await.is_ok());
        assert!(require_mobile_history_resume_grant(store,"phone","other-ws").await.is_err());
        actor.set_mobile_history_access(&grant_request).await.unwrap();
        assert!(require_mobile_history_resume_grant(store,"phone","ws").await.is_err());
        assert!(initial.expires_at > now + Duration::hours(23));
        let access=actor.mobile_history_access(2,&request).await.unwrap();
        assert_eq!(access["deviceId"],"phone");
        assert_eq!(access["enabled"],true);
        assert_eq!(actor.mobile_history_access(3,&request).await.unwrap()["enabled"],false);
        assert!(require_mobile_history_grant(store,"phone","other-ws").await.is_err());
        actor.set_mobile_history_access(&grant_request).await.unwrap();
        assert_ne!(require_mobile_history_grant(store,"phone","ws").await.unwrap(),initial);
        let mut expired=initial;
        expired.expires_at=now-Duration::seconds(1);
        store.set_metadata(&mobile_grant_key("phone","ws"),&serde_json::to_string(&expired).unwrap()).await.unwrap();
        assert!(require_mobile_history_grant(store,"phone","ws").await.is_err());
        actor.set_mobile_history_access(&grant_request).await.unwrap();
        actor.set_mobile_history_access(&json!({"deviceId":"phone","workspaceId":"ws","enabled":false})).await.unwrap();
        assert!(require_mobile_history_grant(store,"phone","ws").await.is_err());
        assert!(mobile_history_account_key("codex","C:/private/account").len()==64);
        assert_ne!(mobile_history_account_key("codex","C:/private/account"),mobile_history_account_key("claude","C:/private/account"));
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
        let store = RuntimeStore::open(temp.path()).await.unwrap();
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
