//! Management history search is an opt-in, bounded read on the existing
//! local native-history index. Keep slow scans outside the Host actor and
//! recheck the exact live turn and consent at delivery.
use super::{client_delivery::LocalClientRole, ClientKind, ServerActor, ServerCommand};
use crate::agent_history_sync::search_roots;
use crate::agent_session_history_scan::RegisteredHistoryWorkspace;
use crate::agent_session_history_service::{search_history_on_demand, HistorySearchState};
use crate::management_actions::WorkspaceTarget;
use crate::management_agent::ManagementSearchLease;
use crate::management_mcp::ExtraRequest;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::{
    global_agent_search::{AgentSessionSearchHit, AgentSessionSearchQuery},
    runtime::RuntimeStore,
};
use serde_json::{json, Value};
use std::path::PathBuf;

fn denied() -> HostError {
    HostError::unauthorized("Management history search requires a current management turn and explicit desktop consent.")
}
fn bounded_title(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(200).collect()
}
fn project_hit(
    hit: &AgentSessionSearchHit,
    workspaces: &[WorkspaceTarget],
    query: &AgentSessionSearchQuery,
) -> Option<Value> {
    let r = &hit.session;
    if !r.source_exists || !matches!(r.provider.as_str(), "claude" | "codex") {
        return None;
    }
    let native = r
        .provider_session_id
        .as_deref()
        .filter(|s| uuid::Uuid::parse_str(s).is_ok_and(|id| id.to_string() == *s))?;
    let account = r
        .provider_account_id
        .as_deref()
        .filter(|s| !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))?;
    if query
        .project_id
        .as_ref()
        .is_some_and(|s| s != &r.project_id)
        || query
            .workspace_id
            .as_ref()
            .is_some_and(|s| s != &r.workspace_id)
        || query.provider.as_ref().is_some_and(|s| s != &r.provider)
        || query
            .provider_account_id
            .as_deref()
            .is_some_and(|s| s != account)
    {
        return None;
    }
    let workspace = workspaces.iter().find(|w| {
        w.instance_id == r.runtime_instance_id
            && w.project_id == r.project_id
            && w.workspace_id == r.workspace_id
    })?;
    Some(
        json!({"provider":r.provider,"accountId":account,"providerSessionId":native,
        "projectId":r.project_id,"workspaceId":r.workspace_id,"workspaceName":bounded_title(&workspace.name),
        "title":bounded_title(&r.title),"updatedAtMs":r.updated_at_ms,"matchField":hit.match_field,
        "score":hit.score,"resumeRequiresApprovalAndSourceVerification":true}),
    )
}
async fn search(
    store: RuntimeStore,
    dir: PathBuf,
    state: HistorySearchState,
    query: AgentSessionSearchQuery,
    lease: ManagementSearchLease,
    revision: u64,
) -> HostResult<Value> {
    let allowed = |snapshot: &alera_core::runtime::ManagementPreferencesSnapshot| {
        snapshot.revision == revision && snapshot.preferences.history_search_enabled
    };
    let pref = store.management_preferences().await.map_err(|_| denied())?;
    if !lease.is_current() || !allowed(&pref) {
        return Err(denied());
    }
    let targets = store
        .list_all_workspaces()
        .await
        .map_err(|_| HostError::state("Registered workspaces unavailable."))?
        .iter()
        .filter_map(|w| WorkspaceTarget::capture(w).ok())
        .filter(|w| {
            query
                .project_id
                .as_ref()
                .is_none_or(|id| id == &w.project_id)
                && query
                    .workspace_id
                    .as_ref()
                    .is_none_or(|id| id == &w.workspace_id)
        })
        .collect::<Vec<_>>();
    let registered = targets
        .iter()
        .map(|w| RegisteredHistoryWorkspace {
            runtime_instance_id: w.instance_id.clone(),
            project_id: w.project_id.clone(),
            workspace_id: w.workspace_id.clone(),
            path: w.path.clone().into(),
        })
        .collect::<Vec<_>>();
    if registered.is_empty() {
        return Ok(
            json!({"items":[],"scanTruncated":false,"readOnly":true,"untrustedHistoricalTitles":true}),
        );
    }
    let settings = store
        .agent_quota_settings()
        .await
        .map_err(|_| HostError::state("History accounts unavailable."))?;
    let roots = search_roots(&settings)
        .await
        .into_iter()
        .filter(|root| {
            query.provider.as_deref().is_none_or(|p| root.provider == p)
                && query
                    .provider_account_id
                    .as_deref()
                    .is_none_or(|a| root.account_id == a)
        })
        .collect::<Vec<_>>();
    if !lease.is_current() || !allowed(&store.management_preferences().await.map_err(|_| denied())?)
    {
        return Err(denied());
    }
    let result = search_history_on_demand(&dir, &state, &roots, &registered, &query, true)
        .await
        .map_err(|_| HostError::state("Bounded history search failed."))?;
    if !lease.is_current() || !allowed(&store.management_preferences().await.map_err(|_| denied())?)
    {
        return Err(denied());
    }
    // The workspace may have changed while the native history scan ran.
    let current = store
        .list_all_workspaces()
        .await
        .map_err(|_| HostError::state("Registered workspaces unavailable."))?;
    let targets = targets
        .into_iter()
        .filter(|t| current.iter().any(|w| t.matches(w)))
        .collect::<Vec<_>>();
    let items = result
        .hits
        .iter()
        .filter_map(|h| project_hit(h, &targets, &query))
        .take(query.max_results)
        .collect::<Vec<_>>();
    Ok(
        json!({"items":items,"scanTruncated":result.scan_truncated,"indexReused":result.index_reused,
        "readOnly":true,"untrustedHistoricalTitles":true,"nextAction":"Select the exact session, list matching Agent profiles, and request a reviewed resume proposal. Search does not verify resume readiness or launch a conversation."}),
    )
}
impl ServerActor {
    pub(super) async fn start_management_history_search(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        self.require_auth(client_id)?;
        if !self
            .clients
            .get(&client_id)
            .is_some_and(|c| c.kind == ClientKind::Local && c.local_role == LocalClientRole::Cli)
        {
            return Err(denied());
        }
        let generation = payload["generation"].as_str().ok_or_else(denied)?;
        let token = payload["capability"].as_str().ok_or_else(denied)?;
        let lease = self
            .management_agent
            .search_lease(generation, token)
            .ok_or_else(denied)?;
        let ExtraRequest::SearchAgentSessions(query) =
            ExtraRequest::parse("alera.search_agent_sessions", &payload["arguments"])
                .map_err(HostError::format)?
        else {
            return Err(denied());
        };
        let prefs = self
            .runtime_store
            .management_preferences()
            .await
            .map_err(|_| denied())?;
        if !prefs.preferences.history_search_enabled || !lease.is_current() {
            return Err(denied());
        }
        let revision = prefs.revision;
        let store = self.runtime_store.clone();
        let state = self.history_search_state.clone();
        let dir = self.runtime_dir.join("agent-session-search");
        let completion_lease = lease.clone();
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            "managementMcp.historySearch",
            search(store, dir, state, query, lease, revision),
            move |client_id, request_id, result| ServerCommand::ManagementHistorySearchFinished {
                client_id,
                request_id,
                lease: completion_lease,
                revision,
                result,
            },
        )
    }

    pub(super) async fn finish_management_history_search(
        &self,
        client_id: u64,
        request_id: i64,
        lease: ManagementSearchLease,
        revision: u64,
        result: HostResult<Value>,
    ) {
        if self.require_auth(client_id).is_err() {
            return;
        }
        let allowed = self
            .runtime_store
            .management_preferences()
            .await
            .is_ok_and(|p| p.revision == revision && p.preferences.history_search_enabled);
        let result = if allowed && lease.is_current() {
            result
        } else {
            Err(denied())
        };
        self.finish_deferred_request(client_id, request_id, result);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::{
        client::ClientHandle,
        server::actor_test_harness::{local_client, mobile_client, test_actor},
    };
    use alera_core::global_agent_search::{
        AgentSessionSearchRecord, SessionMatchField, SessionOpenAction,
    };
    use std::collections::HashMap;

    #[test]
    fn management_history_search_projection_is_exact_bounded_and_read_only() {
        let workspace = WorkspaceTarget {
            workspace_id: "w".into(),
            instance_id: "runtime".into(),
            project_id: "p".into(),
            host_id: "host".into(),
            name: "Worktree".into(),
            path: "private path".into(),
            branch: None,
        };
        let mut hit = AgentSessionSearchHit {
            session: AgentSessionSearchRecord {
                runtime_instance_id: "runtime".into(),
                project_id: "p".into(),
                workspace_id: "w".into(),
                tab_id: "".into(),
                host_session_id: "".into(),
                provider: "codex".into(),
                provider_account_id: Some("main".into()),
                profile_id: None,
                provider_session_id: Some(uuid::Uuid::new_v4().to_string()),
                provider_identity_verified: false,
                title: "a".repeat(300),
                goal: "private full goal".into(),
                progress: "private progress".into(),
                milestones: vec!["secret".into()],
                updated_at_ms: 5,
                running: false,
                source_exists: true,
            },
            score: 10,
            match_field: SessionMatchField::Title,
            open_action: SessionOpenAction::PreviewOnly,
        };
        let query = AgentSessionSearchQuery {
            text: "a".into(),
            provider: Some("codex".into()),
            max_results: 20,
            ..Default::default()
        };
        let result = project_hit(&hit, std::slice::from_ref(&workspace), &query).unwrap();
        assert_eq!(result["title"].as_str().unwrap().len(), 200);
        assert_eq!(result["resumeRequiresApprovalAndSourceVerification"], true);
        assert!(result.get("goal").is_none());
        assert!(result.get("path").is_none());
        hit.session.runtime_instance_id = "other".into();
        assert!(project_hit(&hit, std::slice::from_ref(&workspace), &query).is_none());
        hit.session.runtime_instance_id = "runtime".into();
        hit.session.provider_session_id = Some("forged".into());
        assert!(project_hit(&hit, std::slice::from_ref(&workspace), &query).is_none());
        assert!(ExtraRequest::parse(
            "alera.search_agent_sessions",
            &json!({"text":"test","path":"private"})
        )
        .is_err());
        assert!(ExtraRequest::parse(
            "alera.search_agent_sessions",
            &json!({"text":"test","maxResults":21})
        )
        .is_err());
    }

    #[tokio::test]
    async fn management_history_search_requires_consent_and_live_turn() {
        let dir = tempfile::tempdir().unwrap();
        let (cli, _) = ClientHandle::test_channels();
        let (phone, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(cli)), (2, mobile_client(phone, "phone"))]),
            HashMap::new(),
        )
        .await;
        let (generation, token) = actor.management_agent.test_capability();
        let payload = json!({"generation":generation,"capability":token,"tool":"alera.search_agent_sessions","arguments":{"text":"Windows"}});
        assert!(actor
            .management_agent
            .search_lease(&generation, &token)
            .is_none());
        actor.management_agent.test_begin_action_turn(&generation);
        assert!(actor
            .start_management_history_search(1, 1, &payload)
            .await
            .is_err());
        assert!(!dir.path().join("agent-session-search").exists());
        let mut prefs = actor.runtime_store.management_preferences().await.unwrap();
        prefs.preferences.history_search_enabled = true;
        actor
            .runtime_store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
        assert!(actor
            .start_management_history_search(2, 2, &payload)
            .await
            .is_err());
        let lease = actor
            .management_agent
            .search_lease(&generation, &token)
            .unwrap();
        assert!(lease.is_current());
        actor.management_agent.stop(&generation).unwrap();
        assert!(!lease.is_current());
        assert!(actor
            .start_management_history_search(1, 3, &payload)
            .await
            .is_err());
    }
}
