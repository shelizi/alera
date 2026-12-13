//! Management history search is an opt-in, bounded read on the existing
//! local native-history index. Keep slow scans outside the Host actor and
//! recheck the exact live turn and consent at delivery.
use super::{client_delivery::LocalClientRole, ClientKind, ServerActor, ServerCommand};
use crate::agent_history_sync::search_roots;
use crate::agent_session_history_scan::{ProviderHistoryRoot, RegisteredHistoryWorkspace};
use crate::agent_session_history_service::{search_history_on_demand, HistorySearchState};
use crate::management_actions::WorkspaceTarget;
use crate::management_agent::ManagementSearchLease;
use crate::management_mcp::ExtraRequest;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::{
    global_agent_search::{AgentSessionSearchHit, AgentSessionSearchQuery},
    runtime::{RuntimeAgentQuotaSettings, RuntimeStore},
};
use serde_json::{json, Value};
use std::path::PathBuf;

fn denied() -> HostError {
    HostError::unauthorized("Management history search requires a current management turn and explicit desktop consent.")
}
fn bounded_title(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(200).collect()
}
fn account_key(provider: &str, account: &str) -> String {
    super::agent_session_history_requests::mobile_history_account_key(provider, account)
}
fn unique_account<'a>(
    roots: &'a [ProviderHistoryRoot],
    provider: Option<&str>,
    key: &str,
) -> HostResult<&'a ProviderHistoryRoot> {
    let mut matches = roots.iter().filter(|root| {
        provider.is_none_or(|p| p == root.provider)
            && account_key(root.provider, &root.account_id) == key
    });
    let root = matches
        .next()
        .ok_or_else(|| HostError::state("Original history account is unavailable."))?;
    if matches.next().is_some() {
        return Err(HostError::state("Original history account is ambiguous."));
    }
    Ok(root)
}
fn account_label(settings: &RuntimeAgentQuotaSettings, provider: &str, account: &str) -> String {
    if account == "default" {
        return "Default".into();
    }
    let alias = match provider {
        "codex" => settings
            .codex_profiles
            .iter()
            .find(|p| p.profile == account)
            .map(|p| p.alias.as_str()),
        "claude" => settings
            .claude_profiles
            .iter()
            .find(|p| p.profile == account)
            .map(|p| p.alias.as_str()),
        _ => None,
    };
    bounded_title(
        alias
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Configured account"),
    )
}
pub(super) async fn resolve_management_history_account(
    store: &RuntimeStore,
    provider: &str,
    key: &str,
) -> HostResult<(String, String)> {
    let settings = store
        .agent_quota_settings()
        .await
        .map_err(|_| HostError::state("History accounts unavailable."))?;
    let roots = search_roots(&settings).await;
    let root = unique_account(&roots, Some(provider), key)?;
    Ok((
        root.account_id.clone(),
        account_label(&settings, provider, &root.account_id),
    ))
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
        json!({"provider":r.provider,"accountId":account_key(&r.provider,account),"providerSessionId":native,
        "projectId":r.project_id,"workspaceId":r.workspace_id,"workspaceName":bounded_title(&workspace.name),
        "title":bounded_title(&r.title),"updatedAtMs":r.updated_at_ms,"matchField":hit.match_field,
        "score":hit.score,"resumeRequiresApprovalAndSourceVerification":true}),
    )
}
async fn search(
    store: RuntimeStore,
    dir: PathBuf,
    state: HistorySearchState,
    mut query: AgentSessionSearchQuery,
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
    let roots = search_roots(&settings).await;
    if let Some(key) = query.provider_account_id.as_deref() {
        let root = unique_account(&roots, query.provider.as_deref(), key)?;
        query.provider = Some(root.provider.to_owned());
        query.provider_account_id = Some(root.account_id.clone());
    }
    let roots = roots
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
        .filter_map(|h| {
            let mut row = project_hit(h, &targets, &query)?;
            row["accountLabel"] = json!(account_label(
                &settings,
                &h.session.provider,
                h.session.provider_account_id.as_deref()?
            ));
            Some(row)
        })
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
        assert_eq!(result["accountId"], account_key("codex", "main"));
        assert_ne!(result["accountId"], "main");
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
        assert!(ExtraRequest::parse(
            "alera.search_agent_sessions",
            &json!({"text":"test","accountId":"C:/private-account"})
        )
        .is_err());
        assert!(ExtraRequest::parse(
            "alera.propose_resume_session",
            &json!({"provider":"codex","accountId":"default","projectId":"p","workspaceId":"w",
                "profileId":"profile","providerSessionId":"550e8400-e29b-41d4-a716-446655440001"})
        )
        .is_err());
    }

    #[tokio::test]
    async fn management_history_search_uses_real_scoped_index_and_exact_resume_source() {
        use alera_core::runtime::{
            Project, ProjectKind, RuntimeCodexQuotaProfile, Workspace, WorkspaceKind,
            WorkspaceStatus,
        };
        let dir = tempfile::tempdir().unwrap();
        let (cli, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(cli))]),
            HashMap::new(),
        )
        .await;
        let root = dir.path().join("private-account-one");
        let other_root = dir.path().join("private-account-two");
        let repo = dir.path().join("repo");
        let outside = dir.path().join("outside");
        let native = "550e8400-e29b-41d4-a716-446655440001";
        let foreign = "550e8400-e29b-41d4-a716-446655440002";
        let other = "550e8400-e29b-41d4-a716-446655440003";
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let write_history = |account: &std::path::Path, id: &str, cwd: &std::path::Path| {
            let sessions = account.join("sessions/2026/11/21");
            std::fs::create_dir_all(&sessions).unwrap();
            let file = sessions.join(format!("rollout-2026-11-21T10-00-00-{id}.jsonl"));
            std::fs::write(&file,format!("{}\n{}\n",
                json!({"type":"session_meta","payload":{"id":id,"cwd":cwd}}),
                json!({"type":"event_msg","payload":{"type":"user_message","message":"Windows IME history fixture"}}))).unwrap();
            file
        };
        let source = write_history(&root, native, &repo);
        write_history(&root, foreign, &outside);
        write_history(&other_root, other, &repo);
        let now = chrono::Utc::now();
        let store = actor.runtime_store.clone();
        store
            .upsert_project(Project {
                id: "project".into(),
                name: "Fixture".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        store
            .upsert_workspace(Workspace {
                id: "workspace".into(),
                instance_id: "instance".into(),
                host_id: "local".into(),
                project_id: "project".into(),
                name: "Main".into(),
                branch: None,
                path: repo.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        let account = root.to_string_lossy().into_owned();
        store
            .set_agent_quota_settings(RuntimeAgentQuotaSettings {
                codex_profiles: vec![
                    RuntimeCodexQuotaProfile {
                        alias: "Primary".into(),
                        profile: account.clone(),
                    },
                    RuntimeCodexQuotaProfile {
                        alias: "Other".into(),
                        profile: other_root.to_string_lossy().into_owned(),
                    },
                ],
                ..Default::default()
            })
            .await
            .unwrap();
        let mut prefs = store.management_preferences().await.unwrap();
        prefs.preferences.history_search_enabled = true;
        let prefs = store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
        let (generation, token) = actor.management_agent.test_capability();
        actor.management_agent.test_begin_action_turn(&generation);
        let lease = actor
            .management_agent
            .search_lease(&generation, &token)
            .unwrap();
        let key = account_key("codex", &account);
        let query = AgentSessionSearchQuery {
            text: "Windows IME".into(),
            project_id: Some("project".into()),
            workspace_id: Some("workspace".into()),
            provider: Some("codex".into()),
            provider_account_id: Some(key.clone()),
            max_results: 10,
        };
        let state = actor.history_search_state.clone();
        let index = actor.runtime_dir.join("agent-session-search");
        let first = search(
            store.clone(),
            index.clone(),
            state.clone(),
            query.clone(),
            lease.clone(),
            prefs.revision,
        )
        .await
        .unwrap();
        let items = first["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["providerSessionId"], native);
        assert_eq!(items[0]["accountId"], key);
        assert_eq!(items[0]["accountLabel"], "Primary");
        assert!(!first.to_string().contains("private-account-one"));
        assert!(actor.sessions.is_empty());
        assert!(store
            .list_workspace_tabs("workspace")
            .await
            .unwrap()
            .is_empty());
        let again = search(
            store.clone(),
            index.clone(),
            state.clone(),
            query.clone(),
            lease.clone(),
            prefs.revision,
        )
        .await
        .unwrap();
        assert_eq!(again["indexReused"], true);
        assert_eq!(again["items"], first["items"]);
        let (resolved, label) = resolve_management_history_account(&store, "codex", &key)
            .await
            .unwrap();
        assert_eq!(resolved, account);
        assert_eq!(label, "Primary");
        assert!(resolve_management_history_account(&store, "claude", &key)
            .await
            .is_err());
        let resume = json!({"provider":"codex","accountId":resolved,"projectId":"project","workspaceId":"workspace","providerSessionId":native});
        let locate = actor.locate_exact_agent_history(&resume).await.unwrap();
        assert_eq!(locate["found"], false);
        assert_eq!(locate["noAgentStarted"], true);
        std::fs::remove_file(source).unwrap();
        assert!(actor.locate_exact_agent_history(&resume).await.is_err());
        let gone = search(
            store.clone(),
            index.clone(),
            state.clone(),
            query.clone(),
            lease.clone(),
            prefs.revision,
        )
        .await
        .unwrap();
        assert!(gone["items"].as_array().unwrap().is_empty());
        let mut changed = store.management_preferences().await.unwrap();
        changed.preferences.history_search_enabled = false;
        store
            .compare_and_set_management_preferences(changed.revision, changed.preferences)
            .await
            .unwrap();
        assert!(search(store, index, state, query, lease, prefs.revision)
            .await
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
        let mut prefs = actor.runtime_store.management_preferences().await.unwrap();
        prefs.preferences.history_search_enabled = false;
        actor.runtime_store.compare_and_set_management_preferences(prefs.revision, prefs.preferences).await.unwrap();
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
