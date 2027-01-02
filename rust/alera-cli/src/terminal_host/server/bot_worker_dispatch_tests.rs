#![cfg(test)]

use super::actor_test_harness::{local_client, test_actor};
use super::{ClientHandle, ClientState, ServerActor};
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::{
    AgentProfile, BotAssignment, BotAssignmentState, ManagementBot, Project, ProjectKind,
    Workspace, WorkspaceKind, WorkspaceStatus,
};
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) struct Fixture {
    pub(super) actor: ServerActor,
    pub(super) bot: String,
    pub(super) chat: String,
    pub(super) generation: String,
    pub(super) token: String,
    turn: String,
    pub(super) dir: tempfile::TempDir,
}

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

impl Fixture {
    /// A Bot with one running chat, a worktree and a harmless Agent profile.
    pub(super) async fn new(auto_approve: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let (cli, _) = ClientHandle::test_channels();
        let clients = HashMap::from([(1, ClientState::local(app, true)), (2, local_client(cli))]);
        let mut actor = test_actor(&dir, clients, HashMap::new()).await;
        let now = chrono::Utc::now();
        let path = dir.path().join("project");
        std::fs::create_dir(&path).unwrap();
        let path = path.to_string_lossy().into_owned();
        let store = actor.runtime_store.clone();
        store
            .upsert_project(Project {
                id: "project".into(),
                name: "Fixture".into(),
                repo_path: path.clone(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        store
            .upsert_workspace(Workspace {
                id: "workspace".into(),
                instance_id: "workspace-instance".into(),
                host_id: "local".into(),
                project_id: "project".into(),
                name: "Main".into(),
                branch: None,
                path,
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
        // Not a real Agent: the shell only prints what it would have received.
        let profile: AgentProfile = serde_json::from_value(json!({"id":"worker","name":"Worker",
            "agentType":"codex","command":"echo","createdAt":now,"updatedAt":now}))
        .unwrap();
        store.upsert_agent_profile(profile, None).await.unwrap();
        let mut prefs = store.management_preferences().await.unwrap();
        prefs.preferences.mcp_auto_approve = auto_approve;
        store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
        let (bot, chat) = (id(), id());
        store
            .create_management_session(&chat, ManagementProvider::Codex, "Chat", true)
            .await
            .unwrap();
        let (generation, token) = actor.management_agent.test_named_capability(&chat);
        store
            .begin_management_native_open(&chat, &generation, None)
            .await
            .unwrap();
        let turn = actor.management_agent.test_begin_action_turn(&generation);
        store
            .edit_management_bots(None, |all| {
                all.bots = vec![ManagementBot {
                    id: bot.clone(),
                    name: "Scout".into(),
                    session_ids: vec![chat.clone()],
                    ..Default::default()
                }];
                Ok(())
            })
            .await
            .unwrap();
        Self {
            actor,
            bot,
            chat,
            generation,
            token,
            turn,
            dir,
        }
    }

    pub(super) async fn propose(&mut self) -> Result<Value, String> {
        self.propose_with(json!({})).await
    }

    pub(super) async fn propose_with(&mut self, more: Value) -> Result<Value, String> {
        let mut request = json!({"generation":self.generation,"capability":self.token,
            "tool":"alera.propose_worker","arguments":{"workspaceId":"workspace",
            "profileId":"worker","title":"Fix CI","text":"Fix the failing build"}});
        for (key, value) in more.as_object().unwrap() {
            request["arguments"][key] = value.clone();
        }
        self.actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .map_err(|error| error.to_string())
    }

    async fn approve(&mut self, proposal: &Value) -> Value {
        let decision = json!({"managementSessionId":self.chat,"generation":self.generation,
            "turnId":self.turn,"actionId":proposal["actionId"],"approved":true});
        self.actor
            .handle_management_action_decision(1, &decision)
            .await
            .unwrap()
    }

    async fn assignments(&self) -> Vec<BotAssignment> {
        let store = &self.actor.runtime_store;
        store.bot_assignments(&self.bot).await.unwrap()
    }

    /// The launch stops at the project configuration, before any Terminal.
    pub(super) fn break_launch(&self) {
        std::fs::write(self.dir.path().join("project/alera.toml"), "[").unwrap();
    }
}

#[tokio::test]
async fn a_new_worker_assignment_records_project_dispatch_instructions() {
    let mut fixture = Fixture::new(false).await;
    fixture
        .actor
        .runtime_store
        .upsert_project_config(
            "project",
            alera_core::runtime::ProjectConfig {
                dispatch_instructions: Some("Keep the activity log.".into()),
                ..Default::default()
            },
            chrono::Utc::now(),
        )
        .await
        .unwrap();
    let proposal = fixture.propose().await.unwrap();
    assert_eq!(
        proposal["action"]["dispatchInstructions"],
        "Keep the activity log."
    );
    fixture.approve(&proposal).await;
    let assignments = fixture.assignments().await;
    assert_eq!(assignments.len(), 1);
    assert!(assignments[0]
        .task
        .ends_with("\n\nProject dispatch instructions:\nKeep the activity log."));
}

#[tokio::test]
async fn a_worker_that_cannot_start_is_recorded_as_failed() {
    for auto_approve in [true, false] {
        let mut fixture = Fixture::new(auto_approve).await;
        fixture.break_launch();
        let mut receipt = fixture.propose().await.unwrap();
        if !auto_approve {
            assert_eq!(receipt["status"], "pendingApproval");
            assert_eq!(receipt["action"]["title"], "Fix CI");
            assert!(fixture.assignments().await.is_empty());
            receipt = fixture.approve(&receipt.clone()).await;
        }
        assert_eq!(receipt["status"], "failed", "{receipt}");
        assert_eq!(receipt["result"]["assignmentId"], receipt["actionId"]);
        let all = fixture.assignments().await;
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, receipt["actionId"]);
        assert_eq!(all[0].state, BotAssignmentState::Failed);
        assert_eq!((&*all[0].title, &all[0].chat_id), ("Fix CI", &fixture.chat));
        assert!(fixture.actor.sessions.is_empty());
    }
}

#[test]
fn a_worker_hears_that_it_is_the_agent_the_user_means() {
    let task = "/plan 請派一個 Agent 做這件事";
    let prompt = super::bot_worker_dispatch::worker_prompt(task);
    let added = prompt.strip_prefix(task).unwrap();
    assert!(added.contains("you are that Agent: do the work yourself"));
}

#[tokio::test]
async fn no_worker_starts_without_its_record() {
    let mut fixture = Fixture::new(true).await;
    sqlx::query("CREATE TRIGGER refuse BEFORE INSERT ON botAssignments BEGIN SELECT RAISE(ABORT,'full'); END")
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
    let receipt = fixture.propose().await.unwrap();
    assert_eq!(receipt["status"], "failed", "{receipt}");
    assert!(fixture.actor.sessions.is_empty());
    let store = &fixture.actor.runtime_store;
    assert!(store
        .list_workspace_tabs("workspace")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn a_paused_bot_hears_so_before_anyone_reviews_a_proposal() {
    let mut fixture = Fixture::new(false).await;
    sqlx::query("INSERT INTO botDispatchState(botId,consecutiveFailures,pausedReason) VALUES(?,3,'consecutiveFailures')")
        .bind(&fixture.bot)
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
    let error = fixture.propose().await.unwrap_err();
    assert!(error.contains("paused"), "{error}");
}

#[tokio::test]
async fn other_management_chats_start_workers_without_a_record() {
    let mut fixture = Fixture::new(true).await;
    fixture.break_launch();
    let store = fixture.actor.runtime_store.clone();
    store
        .edit_management_bots(None, |all| {
            all.bots[0].session_ids.clear();
            Ok(())
        })
        .await
        .unwrap();
    let receipt = fixture.propose().await.unwrap();
    assert_eq!(receipt["status"], "uncertain", "{receipt}");
    assert!(receipt["result"]["assignmentId"].is_null());
    assert!(fixture.assignments().await.is_empty());
}

/// Opens a real Terminal, so it only runs where the Agent hooks of the
/// current user are left alone.
#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn an_approved_worker_starts_once_and_is_tracked() {
    let _environment = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(false).await;
    let proposal = fixture.propose().await.unwrap();
    let receipt = fixture.approve(&proposal).await;
    assert_eq!(receipt["status"], "applied", "{receipt}");
    assert_eq!(receipt["result"]["assignmentId"], proposal["actionId"]);
    let all = fixture.assignments().await;
    assert_eq!(all[0].state, BotAssignmentState::Running);
    let session = all[0].session_id.clone().unwrap();
    assert_eq!(receipt["result"]["sessionId"], *session);
    assert_eq!(
        all[0].session_instance,
        Some(fixture.actor.sessions[&session].instance_id())
    );
    // The same approval again, and a second worker in the same worktree.
    let decision = json!({"managementSessionId":fixture.chat,"generation":fixture.generation,
        "turnId":fixture.turn,"actionId":proposal["actionId"],"approved":true});
    let _ = fixture
        .actor
        .handle_management_action_decision(1, &decision)
        .await;
    let busy = fixture.propose().await.unwrap_err();
    assert!(busy.contains("workspace"), "{busy}");
    assert_eq!(fixture.actor.sessions.len(), 1);
    assert_eq!(fixture.assignments().await.len(), 1);
    for (_, mut session) in fixture.actor.sessions.drain() {
        let _ = session.terminate(true, &fixture.actor.history, 1024).await;
    }
}
