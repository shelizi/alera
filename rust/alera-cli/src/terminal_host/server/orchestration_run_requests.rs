use alera_core::runtime::OrchestrationTaskStatus;
use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};

use super::orchestration_validation::{optional_string, require_string, state_error};
use super::ServerActor;

// Do not project raw policy text, titles, IDs, profiles or commands.
fn native_stage_detail(raw: &str) -> Option<Value> {
    let plan: Value = serde_json::from_str(raw).ok()?;
    if plan.get("version")?.as_u64()? != 1 {
        return None;
    }
    let stall = match plan.get("stallPolicy")?.as_str()? {
        value @ ("ask" | "auto-failover" | "wait") => value,
        _ => return None,
    };
    let stages = plan.get("stages")?.as_array()?;
    if stages.is_empty() || stages.len() > 32 {
        return None;
    }
    let stages = stages.iter().map(|stage| {
        let fallbacks = stage.get("fallbacks")?.as_array()?;
        if !fallbacks.iter().all(Value::is_string) {
            return None;
        }
        Some(json!({"fallbackCount":fallbacks.len()}))
    }).collect::<Option<Vec<_>>>()?;
    Some(json!({"stallPolicy":stall,"stages":stages}))
}

// Compare only normalized stored policy shape. No profile names or titles
// pass through to the App; unknown fields are not silently treated as reviewed.
fn normalized_review_policy(raw: &str) -> bool {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Policy<'a> {
        version: u64,
        stall_policy: &'a str,
        #[serde(borrow)]
        stages: Vec<Stage<'a>>,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Stage<'a> {
        #[serde(borrow)]
        id: std::borrow::Cow<'a, str>,
        #[serde(rename = "title", default, borrow)]
        _title: Option<std::borrow::Cow<'a, str>>,
        #[serde(borrow)]
        profile: std::borrow::Cow<'a, str>,
        fallbacks: Vec<String>,
    }
    let Ok(policy) = serde_json::from_str::<Policy<'_>>(raw) else {
        return false;
    };
    let mut ids = std::collections::HashSet::new();
    policy.version == 1
        && matches!(policy.stall_policy, "ask" | "auto-failover" | "wait")
        && (1..=32).contains(&policy.stages.len())
        && policy.stages.iter().all(|stage| {
            !stage.id.trim().is_empty()
                && ids.insert(stage.id.as_ref())
                && !stage.profile.trim().is_empty()
                && stage.fallbacks.iter().all(|fallback| !fallback.trim().is_empty())
        })
}

// App-local display markers, not authority. Keyed to keep the underlying
// run identity and private policy contents out of the response. Restarting
// the Host invalidates comparison markers; no persistence or dispatch.
fn review_marker(domain: &[u8], parts: &[&str]) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::Sha256;
    use std::sync::OnceLock;
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();
    let key = KEY.get_or_init(|| {
        let mut key = [0; 32];
        key[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        key[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        key
    });
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("fixed HMAC key length");
    mac.update(domain);
    for part in parts {
        mac.update(&(part.len() as u64).to_be_bytes());
        mac.update(part.as_bytes());
    }
    mac.finalize().into_bytes()[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

impl ServerActor {
    pub(super) async fn native_execution_plans(&self, client_id: u64, payload: &Value) -> HostResult<Value> {
        use super::client_delivery::LocalClientRole;
        use super::ClientKind;
        if !self.clients.get(&client_id).is_some_and(|client| {
            client.authenticated && client.kind == ClientKind::Local && client.local_role == LocalClientRole::App
        }) {
            return Err(HostError::unauthorized("Execution plans require an authenticated local Alera App."));
        }
        if !crate::terminal_host::valid_native_execution_workspace(payload) {
            return Err(HostError::format("Invalid execution plans workspace"));
        }
        let workspace = require_string(payload, "workspace")?;
        if payload["includeReview"].as_bool() == Some(true) {
            let rows = self.runtime_store.native_execution_review_rows(&workspace)
                .await.map_err(state_error)?
                .ok_or_else(|| HostError::state("Execution plans workspace is unavailable."))?;
            let has_more = rows.len() > 24;
            let plans: Vec<_> = rows.into_iter().take(24).map(|(status, policy, id, updated)| {
                let detail = policy.as_deref().and_then(native_stage_detail);
                let review = (|| {
                    if status != "draft" || detail.is_none() {
                        return None;
                    }
                    let id = id.as_deref()?;
                    // Legacy timestamp-free and malformed drafts remain redacted and
                    // comparable only once the snapshot has trusted revision inputs.
                    let updated = updated.as_deref()?;
                    let raw = policy.as_deref()?;
                    if !normalized_review_policy(raw) {
                        return None;
                    }
                    Some(json!({
                        "reference": review_marker(b"review-draft-reference-v1", &[&workspace, id]),
                        "contentVersion": review_marker(b"review-draft-content-v1", &[&workspace, id, updated, raw]),
                    }))
                })();
                json!({"status":status,"detail":detail,"review":review})
            }).collect();
            return Ok(json!({
                "kind": "nativeExecutionPlansV3",
                "workspace": workspace,
                "plans": plans,
                "hasMore": has_more,
            }));
        }
        if payload["includeStages"].as_bool() == Some(true) {
            let rows = self.runtime_store.native_execution_policy_rows(&workspace)
                .await.map_err(state_error)?
                .ok_or_else(|| HostError::state("Execution plans workspace is unavailable."))?;
            let has_more = rows.len() > 24;
            let plans: Vec<_> = rows.into_iter().take(24).map(|(status, policy)| {
                json!({"status":status,"detail":policy.as_deref().and_then(native_stage_detail)})
            }).collect();
            return Ok(json!({
                "kind": "nativeExecutionPlansV2",
                "workspace": workspace,
                "plans": plans,
                "hasMore": has_more,
            }));
        }
        let (draft, approved, rejected) = self.runtime_store
            .native_execution_policy_counts(&workspace).await.map_err(state_error)?
            .ok_or_else(|| HostError::state("Execution plans workspace is unavailable."))?;
        Ok(json!({
            "kind": "nativeExecutionPlansV1",
            "workspace": workspace,
            "draft": draft,
            "approved": approved,
            "rejected": rejected,
        }))
    }

    pub(super) async fn orchestration_run_list(&mut self, payload: &Value) -> HostResult<Value> {
        let workspace = optional_string(payload, "workspace");
        // Explicit opt-in: older CLI clients continue to receive the full
        // run list and its compatibility alias. Older Hosts ignore the flag
        // and return kind=runs, allowing the UI to fall back safely.
        if payload.get("policySummaries").and_then(Value::as_bool) == Some(true) {
            let policies = self
                .runtime_store
                .list_orchestration_run_policies(workspace.as_deref())
                .await
                .map_err(state_error)?;
            let items: Vec<_> = policies
                .iter()
                .map(super::orchestration_policy_requests::policy_snapshot_response)
                .collect();
            return Ok(
                json!({ "kind": "runPolicies", "items": items, "filters": { "workspace": workspace } }),
            );
        }
        let runs = self
            .runtime_store
            .list_orchestration_coordinator_runs(workspace.as_deref())
            .await
            .map_err(state_error)?;
        Ok(
            json!({ "kind": "runs", "items": runs, "runs": runs, "filters": { "workspace": workspace } }),
        )
    }

    pub(super) async fn orchestration_run_show(&mut self, payload: &Value) -> HostResult<Value> {
        let id = require_string(payload, "id")?;
        let run = self
            .runtime_store
            .orchestration_coordinator_run_by_id(&id)
            .await
            .map_err(state_error)?
            .ok_or_else(|| HostError::state(format!("coordinator run not found: {id}")))?;
        let tasks = self
            .runtime_store
            .list_scoped_orchestration_tasks(None, Some(&id), Some(&run.workspace_id))
            .await
            .map_err(state_error)?;
        Ok(json!({ "run": run, "tasks": tasks }))
    }

    pub(super) async fn orchestration_status(&mut self, payload: &Value) -> HostResult<Value> {
        let id = require_string(payload, "id")?;
        let run = self
            .runtime_store
            .orchestration_coordinator_run_by_id(&id)
            .await
            .map_err(state_error)?
            .ok_or_else(|| HostError::state(format!("coordinator run not found: {id}")))?;
        let tasks = self
            .runtime_store
            .list_scoped_orchestration_tasks(None, Some(&id), Some(&run.workspace_id))
            .await
            .map_err(state_error)?;
        let mut run_handles = tasks
            .iter()
            .filter_map(|task| task.assignee_handle.as_deref())
            .collect::<std::collections::HashSet<_>>();
        if let Some(coordinator_handle) = run.coordinator_handle.as_deref() {
            run_handles.insert(coordinator_handle);
        }
        let terminals =
            self.orchestration_terminal_items(Some(&run.workspace_id), Some(&run_handles));
        let active = tasks
            .iter()
            .filter(|task| {
                matches!(
                    task.status,
                    OrchestrationTaskStatus::Dispatched | OrchestrationTaskStatus::Stalled
                )
            })
            .count();
        Ok(json!({
            "run": run,
            "tasks": tasks,
            "terminals": terminals,
            "activeTaskCount": active,
            "lastActivityAt": run.last_activity_at,
        }))
    }
    // --- reset --------------------------------------------------------------

    pub(super) async fn orchestration_reset(&mut self, payload: &Value) -> HostResult<Value> {
        let tasks = payload
            .get("tasks")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let messages = payload
            .get("messages")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        // No explicit scope means reset everything, mirroring Orca's --all
        // default.
        let all =
            (!tasks && !messages) || payload.get("all").and_then(Value::as_bool).unwrap_or(false);
        if all || tasks {
            for (_, handle) in self.coordinators.drain() {
                handle.stop();
            }
            self.runtime_store
                .reset_orchestration_tasks()
                .await
                .map_err(state_error)?;
        }
        if all || messages {
            self.runtime_store
                .reset_orchestration_messages()
                .await
                .map_err(state_error)?;
        }
        Ok(json!({
            "tasks": all || tasks,
            "messages": all || messages,
        }))
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    use crate::terminal_host::server::actor_test_harness::test_actor;
    use crate::terminal_host::session::Session;
    use std::collections::{HashMap, HashSet};

    #[tokio::test]
    async fn native_execution_plans_are_local_app_only_and_aggregate_exact_workspace() {
        use crate::terminal_host::client::ClientHandle;
        use crate::terminal_host::host_error::OutcomeClass;
        use crate::terminal_host::server::{ClientState, actor_test_harness::mobile_client};
        let dir = tempfile::tempdir().unwrap();
        let (app, _app_rx) = ClientHandle::test_channels();
        let (cli, _cli_rx) = ClientHandle::test_channels();
        let (mobile, _mobile_rx) = ClientHandle::test_channels();
        let mut actor = test_actor(&dir, HashMap::from([
            (1, ClientState::local(app, true)),
            (2, ClientState::local(cli, false)),
            (3, mobile_client(mobile, "synthetic")),
        ]), HashMap::new()).await;
        for workspace in ["one", "two", "empty"] {
            sqlx::query("INSERT INTO workspaces(id,instanceId,hostId,projectId,name,path,createdAt,updatedAt,kind,status) VALUES (?1,?1,'h','p','Synthetic','private path','now','now','directory','active')")
                .bind(workspace).execute(actor.runtime_store.pool()).await.unwrap();
        }
        for (id, workspace, status) in [("a","one","draft"),("b","one","approved"),("c","two","rejected"),("d","one","none")] {
            sqlx::query("INSERT INTO orchestrationCoordinatorRuns(id,spec,status,workspace_id,execution_policy_status,execution_policy) VALUES (?,'private specification','completed',?,?,'private policy details')")
                .bind(id).bind(workspace).bind(status).execute(actor.runtime_store.pool()).await.unwrap();
        }
        let method = "orchestration.nativeExecutionPlans";
        for client in [2,3] {
            assert_eq!(actor.handle_orchestration_request(client, 1, method, &json!({"workspace":"one"}))
                .await.unwrap_err().outcome_class(), OutcomeClass::Unauthorized);
        }
        for invalid in [json!({}), json!({"workspace":"one","limit":10}),json!({"workspace":"one;" }),json!({"workspace":"missing"})] {
            assert!(actor.handle_orchestration_request(1, 1, method, &invalid).await.is_err());
        }
        assert_eq!(actor.handle_orchestration_request(1, 1, method, &json!({"workspace":"one"})).await.unwrap(),
            Some(json!({"kind":"nativeExecutionPlansV1","workspace":"one","draft":1,"approved":1,"rejected":0})));
        let policy = json!({"version":1,"stallPolicy":"ask","stages":[
            {"id":"private-id","title":"private title","profile":"private profile",
             "fallbacks":["private fallback"],"command":"private command"}
        ]});
        sqlx::query("UPDATE orchestrationCoordinatorRuns SET execution_policy=? WHERE id='a'")
            .bind(policy.to_string()).execute(actor.runtime_store.pool()).await.unwrap();
        let detail = json!({"workspace":"one","includeStages":true});
        let response = actor.native_execution_plans(1, &detail).await.unwrap();
        assert_eq!(response, json!({
            "kind":"nativeExecutionPlansV2","workspace":"one","hasMore":false,
            "plans":[{"status":"approved","detail":null},
                {"status":"draft","detail":{"stallPolicy":"ask","stages":[{"fallbackCount":1}]}}]
        }));
        for client in [2,3] {
            assert_eq!(actor.handle_orchestration_request(client, 1, method, &detail)
                .await.unwrap_err().outcome_class(), OutcomeClass::Unauthorized);
        }
        assert_eq!(actor.native_execution_plans(1, &json!({"workspace":"empty","includeStages":true})).await.unwrap(),
            json!({"kind":"nativeExecutionPlansV2","workspace":"empty","hasMore":false,"plans":[]}));
        assert_eq!(actor.native_execution_plans(1, &json!({"workspace":"empty"})).await.unwrap(),
            json!({"kind":"nativeExecutionPlansV1","workspace":"empty","draft":0,"approved":0,"rejected":0}));
    }

    #[tokio::test]
    async fn native_execution_review_comparison_is_local_and_content_exact() {
        use crate::terminal_host::client::ClientHandle;
        use crate::terminal_host::host_error::OutcomeClass;
        use crate::terminal_host::server::{ClientState, actor_test_harness::mobile_client};
        let dir = tempfile::tempdir().unwrap();
        let (app, _app_rx) = ClientHandle::test_channels();
        let (cli, _cli_rx) = ClientHandle::test_channels();
        let (mobile, _mobile_rx) = ClientHandle::test_channels();
        let mut actor = test_actor(&dir, HashMap::from([
            (1, ClientState::local(app, true)),
            (2, ClientState::local(cli, false)),
            (3, mobile_client(mobile, "synthetic")),
        ]), HashMap::new()).await;
        for workspace in ["one", "two", "remote"] {
            let host = if workspace == "remote" { "remote-host" } else { "local" };
            sqlx::query("INSERT INTO workspaces(id,instanceId,hostId,projectId,name,path,createdAt,updatedAt,kind,status) VALUES (?1,?1,?2,'p','Synthetic','private path','now','now','directory','active')")
                .bind(workspace).bind(host).execute(actor.runtime_store.pool()).await.unwrap();
        }
        sqlx::query("INSERT INTO agentProfiles (id, name, agentType, command, createdAt, updatedAt) VALUES ('synthetic-profile','Private Profile','codex','codex','now','now')")
            .execute(actor.runtime_store.pool()).await.unwrap();
        let first = json!({"version":1,"stallPolicy":"ask","stages":[
            {"id":"sample-stage","title":"Private example","profile":"Private Profile","fallbacks":[]}
        ]});
        for (id, workspace) in [("private-run","one"),("sibling-run","two")] {
            sqlx::query("INSERT INTO orchestrationCoordinatorRuns(id,spec,status,workspace_id,execution_policy_status,execution_policy,execution_policy_updated_at) VALUES (?,'private specification','running',?,'draft',?,'2026-12-19 00:00:00')")
                .bind(id).bind(workspace).bind(first.to_string())
                .execute(actor.runtime_store.pool()).await.unwrap();
        }
        let method = "orchestration.nativeExecutionPlans";
        let request = json!({"workspace":"one","includeReview":true});
        for client in [2,3,99] {
            assert_eq!(actor.handle_orchestration_request(client, 1, method, &request)
                .await.unwrap_err().outcome_class(), OutcomeClass::Unauthorized);
        }
        assert!(actor.native_execution_plans(1, &json!({"workspace":"remote","includeReview":true})).await.is_err());
        let a = actor.handle_orchestration_request(1, 1, method, &request).await.unwrap().unwrap();
        assert_eq!(a["kind"], "nativeExecutionPlansV3");
        assert_eq!(a["plans"].as_array().unwrap().len(), 1);
        let marker = &a["plans"][0]["review"];
        assert_eq!(marker["reference"].as_str().unwrap().len(), 32);
        assert_eq!(marker["contentVersion"].as_str().unwrap().len(), 32);
        for forbidden in ["Private example", "Private Profile", "private-run", "sibling-run", "private specification", "2026-12"] {
            assert!(!a.to_string().contains(forbidden));
        }
        let again = actor.native_execution_plans(1, &request).await.unwrap();
        assert_eq!(a, again);
        let other = actor.native_execution_plans(1, &json!({"workspace":"two","includeReview":true})).await.unwrap();
        assert_ne!(marker["reference"], other["plans"][0]["review"]["reference"]);

        let mut second = first.clone();
        second["stages"][0]["title"] = json!("Another private title");
        sqlx::query("UPDATE orchestrationCoordinatorRuns SET execution_policy=? WHERE id='private-run'")
            .bind(second.to_string()).execute(actor.runtime_store.pool()).await.unwrap();
        let b = actor.native_execution_plans(1, &request).await.unwrap();
        assert_eq!(a["plans"][0]["detail"], b["plans"][0]["detail"]);
        assert_eq!(marker["reference"], b["plans"][0]["review"]["reference"]);
        assert_ne!(marker["contentVersion"], b["plans"][0]["review"]["contentVersion"]);

        second["stages"][0]["command"] = json!("never in a normal policy");
        sqlx::query("UPDATE orchestrationCoordinatorRuns SET execution_policy=? WHERE id='private-run'")
            .bind(second.to_string()).execute(actor.runtime_store.pool()).await.unwrap();
        let malformed = actor.native_execution_plans(1, &request).await.unwrap();
        assert!(malformed["plans"][0]["review"].is_null());
        sqlx::query("UPDATE workspaces SET archivedAt='2026-12-19' WHERE id='one'")
            .execute(actor.runtime_store.pool()).await.unwrap();
        assert!(actor.native_execution_plans(1, &request).await.is_err());
    }

    #[tokio::test]
    async fn run_policy_summary_opt_in_matches_detail_and_preserves_legacy_list() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
        sqlx::query(
            "WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<127) \
             INSERT INTO orchestrationCoordinatorRuns(id,spec,status,workspace_id) \
             SELECT printf('history-%04d',n),hex(zeroblob(4096)),'completed','w1' FROM seq",
        )
        .execute(actor.runtime_store.pool())
        .await
        .unwrap();
        for (id, status, workspace, raw) in [
            (
                "draft",
                "draft",
                "w1",
                Some(r#"{"stages":[{"id":"impl","profile":"Codex"}]}"#),
            ),
            ("approved", "approved", "w1", Some("{}")),
            ("rejected", "rejected", "w2", Some("{bad-json")),
            ("unknown", "future", "w1", Some("{}")),
            ("none", "none", "w1", None),
        ] {
            sqlx::query("INSERT INTO orchestrationCoordinatorRuns(id,spec,status,workspace_id,execution_policy_status,execution_policy) VALUES (?,'work','completed',?,?,?)")
                .bind(id).bind(workspace).bind(status).bind(raw).execute(actor.runtime_store.pool()).await.unwrap();
        }
        let legacy = actor.orchestration_run_list(&json!({})).await.unwrap();
        assert_eq!(legacy["kind"], "runs");
        assert_eq!(legacy["items"], legacy["runs"]);
        assert_eq!(legacy["items"].as_array().unwrap().len(), 133);
        let summary = actor
            .orchestration_run_list(&json!({"policySummaries":true}))
            .await
            .unwrap();
        assert_eq!(summary["kind"], "runPolicies");
        assert!(summary.get("runs").is_none());
        let items = summary["items"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        for item in items {
            let id = item["runId"].as_str().unwrap();
            let detail = actor
                .orchestration_run_policy_show(&json!({"run":id}))
                .await
                .unwrap();
            assert_eq!(item, &detail);
            assert!(item.get("spec").is_none());
            assert_eq!(item["blocksDispatch"], json!(id == "draft"));
        }
        let scoped = actor
            .orchestration_run_list(&json!({"policySummaries":true,"workspace":"w1"}))
            .await
            .unwrap();
        assert_eq!(scoped["items"].as_array().unwrap().len(), 2);
        assert_eq!(scoped["filters"]["workspace"], "w1");
        assert_eq!(
            actor
                .orchestration_run_list(&json!({"policySummaries":false}))
                .await
                .unwrap(),
            legacy
        );
        assert!(actor
            .orchestration_run_policy_show(&json!({"run":"missing"}))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn run_status_serializes_only_its_matching_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
        let run = actor
            .runtime_store
            .create_scoped_orchestration_coordinator_run("plan", Some("coord"), 2000, "w1", 4)
            .await
            .unwrap();
        let run_id = &run.id;
        let mut handles: Vec<(String, &str)> = (0..128)
            .map(|i| {
                (
                    format!("unrelated-{i}"),
                    if i % 2 == 0 { "w1" } else { "w2" },
                )
            })
            .collect();
        handles.extend([
            ("coord".into(), "w1"),
            ("worker".into(), "w1"),
            ("foreign".into(), "w2"),
            ("finished".into(), "w1"),
        ]);
        for (handle, workspace) in handles {
            let mut session = Session::driver_test_stub(&handle, 80, 24);
            session.workspace_id = workspace.into();
            actor.sessions.insert(handle.clone(), session);
            actor
                .agent_presence
                .update(&handle, "codex".into(), AgentPresenceState::Done);
        }
        for (task, status, handle, dispatch_status) in [
            ("active", "dispatched", "worker", "dispatched"),
            ("foreign-task", "stalled", "foreign", "stalled"),
            ("finished-task", "completed", "finished", "completed"),
        ] {
            sqlx::query("INSERT INTO orchestrationTasks(id,spec,status,run_id,workspace_id,coordinator_handle) VALUES (?,'work',?,?,'w1','coord')")
                .bind(task).bind(status).bind(run_id).execute(actor.runtime_store.pool()).await.unwrap();
            sqlx::query("INSERT INTO orchestrationDispatchContexts(id,task_id,assignee_handle,status,run_id,workspace_id,coordinator_handle) VALUES (?,?,?, ?,?,'w1','coord')")
                .bind(format!("dispatch-{task}")).bind(task).bind(handle).bind(dispatch_status).bind(run_id).execute(actor.runtime_store.pool()).await.unwrap();
        }
        let global = actor.orchestration_terminals(&json!({}));
        assert_eq!(global["items"], global["terminals"]);
        assert_eq!(global["items"].as_array().unwrap().len(), 132);
        let expected = global["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|value| {
                value["workspaceId"] == "w1"
                    && matches!(value["handle"].as_str(), Some("coord" | "worker"))
            })
            .cloned()
            .collect::<Vec<_>>();
        let status = actor
            .orchestration_status(&json!({"id":run_id}))
            .await
            .unwrap();
        assert_eq!(status["terminals"], json!(expected));
        assert_eq!(status["activeTaskCount"], 2);
        assert_eq!(status["tasks"].as_array().unwrap().len(), 3);
        assert_eq!(status["run"]["id"], run.id);
        assert_eq!(status["lastActivityAt"], run.last_activity_at);
        let empty: HashSet<&str> = HashSet::new();
        assert!(actor
            .orchestration_terminal_items(None, Some(&empty))
            .is_empty());
        let scoped = actor.orchestration_terminals(&json!({"workspace":"w2"}));
        assert_eq!(scoped["items"].as_array().unwrap().len(), 65);
        assert_eq!(scoped["items"], scoped["terminals"]);
    }
}
