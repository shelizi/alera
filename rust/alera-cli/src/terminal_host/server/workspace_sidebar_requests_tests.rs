use std::collections::HashMap;
use std::time::Duration;

use alera_core::runtime::RuntimeStore;
use serde_json::json;

use super::super::actor_test_harness::{local_client, test_actor};
use super::super::workspace_sidebar_requests::{WorkspaceTagChange, WorkspaceTagRequestHandler};
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::host_error::HostError;

#[tokio::test]
async fn workspace_tag_rules_can_be_tested_without_server_actor() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let handler = WorkspaceTagRequestHandler::new(&store);

    let created = handler
        .execute("workspaceTag.create", &json!({"name": "Urgent"}))
        .await
        .unwrap();
    assert_eq!(created.change, WorkspaceTagChange::Tags);
    let created_id = created.value["id"].as_str().unwrap().to_string();

    let listed = handler
        .execute("workspaceTag.list", &json!({}))
        .await
        .unwrap();
    assert_eq!(listed.change, WorkspaceTagChange::None);
    assert_eq!(listed.value.as_array().unwrap().len(), 1);

    match handler
        .execute("workspaceTag.create", &json!({"name": "urgent"}))
        .await
    {
        Err(HostError::Conflict { code, details, .. }) => {
            assert_eq!(code, "workspace_tag_name_conflict");
            assert_eq!(details["existingTagId"], created_id);
        }
        other => panic!("expected a typed duplicate-tag conflict, got {other:?}"),
    }
}

#[tokio::test]
async fn workspace_sidebar_snapshot_is_deferred_so_control_requests_can_advance() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut responses) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::new(),
    )
    .await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    let deferred = actor
        .try_start_deferred_request(1, 11, "workspaceSidebar.snapshot", &json!({}))
        .await
        .unwrap();
    assert!(
        deferred,
        "sidebar snapshot must leave the actor loop before its reads finish"
    );

    actor
        .handle_line(
            1,
            json!({"id": 12, "type": "status.get", "payload": {}}).to_string(),
        )
        .await;
    let status = tokio::time::timeout(Duration::from_secs(1), responses.recv())
        .await
        .expect("status response should not wait for the snapshot")
        .unwrap()
        .as_json()
        .unwrap();
    assert_eq!(status["id"], 12);
    assert_eq!(status["ok"], true);

    let completion = tokio::time::timeout(Duration::from_secs(1), commands.recv())
        .await
        .expect("snapshot worker should report completion")
        .unwrap();
    actor.handle(completion).await;
    let snapshot = tokio::time::timeout(Duration::from_secs(1), responses.recv())
        .await
        .expect("snapshot completion should answer the original request")
        .unwrap()
        .as_json()
        .unwrap();
    assert_eq!(snapshot["id"], 11);
    assert_eq!(snapshot["ok"], true);
}

#[tokio::test]
async fn concurrent_workspace_sidebar_snapshots_share_one_background_load() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut responses) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::new(),
    )
    .await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    for request_id in [31, 32] {
        assert!(actor
            .try_start_deferred_request(1, request_id, "workspaceSidebar.snapshot", &json!({}),)
            .await
            .unwrap());
    }

    let completion = tokio::time::timeout(Duration::from_secs(1), commands.recv())
        .await
        .expect("the shared snapshot worker should report completion")
        .unwrap();
    actor.handle(completion).await;

    let mut response_ids = Vec::new();
    for _ in 0..2 {
        let response = tokio::time::timeout(Duration::from_secs(1), responses.recv())
            .await
            .expect("each coalesced request must receive a response")
            .unwrap()
            .as_json()
            .unwrap();
        assert_eq!(response["ok"], true);
        response_ids.push(response["id"].as_i64().unwrap());
    }
    response_ids.sort_unstable();
    assert_eq!(response_ids, vec![31, 32]);

    assert!(
        tokio::time::timeout(Duration::from_millis(100), commands.recv())
            .await
            .is_err(),
        "coalesced sidebar requests should not start a second background load"
    );

    assert!(actor
        .try_start_deferred_request(1, 33, "workspaceSidebar.snapshot", &json!({}))
        .await
        .unwrap());
    let next_completion = tokio::time::timeout(Duration::from_secs(1), commands.recv())
        .await
        .expect("a later refresh should start a fresh snapshot load")
        .unwrap();
    actor.handle(next_completion).await;
    let next_response = tokio::time::timeout(Duration::from_secs(1), responses.recv())
        .await
        .expect("the later refresh should receive a response")
        .unwrap()
        .as_json()
        .unwrap();
    assert_eq!(next_response["id"], 33);
    assert_eq!(next_response["ok"], true);
}

#[tokio::test]
async fn workspace_sidebar_snapshot_completion_is_dropped_after_client_disconnects() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut responses) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::new(),
    )
    .await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    let deferred = actor
        .try_start_deferred_request(1, 21, "workspaceSidebar.snapshot", &json!({}))
        .await
        .unwrap();
    assert!(deferred);
    let completion = tokio::time::timeout(Duration::from_secs(1), commands.recv())
        .await
        .expect("snapshot worker should report completion")
        .unwrap();

    actor.clients.remove(&1);
    actor.handle(completion).await;

    assert!(responses.try_recv().is_err());
}

#[tokio::test]
async fn presence_projection_and_status_count_match_legacy_terminal_filter() {
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    use crate::terminal_host::session::Session;
    let dir = tempfile::tempdir().unwrap();
    let mut actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    for index in 0..128 {
        let id = format!("ordinary-{index}");
        let mut session = Session::driver_test_stub(&id, 80, 24);
        session.workspace_id = "other-workspace".into();
        actor.sessions.insert(id, session);
    }
    let mut history_only = Session::driver_test_stub("history-only", 80, 24);
    history_only.workspace_id = "other-workspace".into();
    history_only.verified_history_provider = Some("codex".into());
    actor.sessions.insert("history-only".into(), history_only);
    for (id, state) in [
        ("working", AgentPresenceState::Working),
        ("waiting", AgentPresenceState::Waiting),
        ("blocked", AgentPresenceState::Blocked),
        ("done", AgentPresenceState::Done),
        ("exited", AgentPresenceState::Done),
    ] {
        let mut session = Session::driver_test_stub(id, 80, 24);
        session.workspace_id = "workspace".into();
        if id == "exited" {
            session.handle_exit(0);
        }
        actor.sessions.insert(id.into(), session);
        actor.agent_presence.update(id, "claude".into(), state);
        let mut presence = actor.agent_presence.get(id).unwrap().clone();
        presence.prompt = "large prompt ".repeat(8192);
        presence.last_assistant_message = Some("large report ".repeat(8192));
        presence.conversation_id = Some(format!("activation-{id}"));
        actor.agent_presence.update_full(id, presence);
    }
    actor
        .agent_presence
        .update("orphan", "codex".into(), AgentPresenceState::Working);

    let all = actor.orchestration_terminals(&json!({}));
    let rows = all["items"].as_array().unwrap();
    assert_eq!(rows.len(), 134);
    let legacy = rows
        .iter()
        .filter(|item| item["agentType"].is_string() && item["agentState"].is_string())
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(legacy.len(), 5);
    assert_eq!(actor.agent_presence_items(), json!(legacy));
    assert_eq!(all["items"], all["terminals"]);
    let working = rows.iter().find(|row| row["handle"] == "working").unwrap();
    assert_eq!(
        working["contextOverview"]["conversationId"],
        "activation-working"
    );
    assert!(working["builtinMcpStatus"].is_string());
    assert_eq!(working["canSteer"], false);
    let exited = rows.iter().find(|row| row["handle"] == "exited").unwrap();
    assert_eq!(exited["running"], false);
    assert_eq!(exited["canSteer"], false);
    let history = rows
        .iter()
        .find(|row| row["handle"] == "history-only")
        .unwrap();
    assert_eq!(history["agentType"], "codex");
    assert!(history["agentState"].is_null());
    assert_eq!(
        actor.orchestration_terminals(&json!({"workspace":"workspace"}))["items"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    for _ in 0..32 {
        assert_eq!(actor.active_agent_count(), 5);
        assert_eq!(actor.host_status_payload()["activeAgents"], 5);
    }
    actor.agent_presence.remove("waiting");
    actor.sessions.remove("working");
    assert_eq!(actor.active_agent_count(), 3);
    assert_eq!(actor.agent_presence_items().as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn recovered_agents_appear_as_unknown_in_presence_items_without_shells() {
    use crate::terminal_host::session::Session;
    let dir = tempfile::tempdir().unwrap();
    let mut grok = Session::driver_test_stub("recovered-grok", 80, 24);
    grok.recovered = true;
    grok.agent_identity.unheard = true;
    grok.agent_identity.declared = Some("grok".into());
    grok.agent_identity.detected = Some("grok");

    let mut manual_grok = Session::driver_test_stub("manual-grok", 80, 24);
    manual_grok.recovered = true;
    manual_grok.agent_identity.detected = Some("grok");

    let mut plain_shell = Session::driver_test_stub("shell", 80, 24);
    plain_shell.recovered = true;
    plain_shell.agent_identity.unheard = true;
    plain_shell.agent_identity.declared = Some("grok".into());
    plain_shell.agent_identity.detected = None;

    let actor = test_actor(
        &dir,
        HashMap::new(),
        HashMap::from([
            ("recovered-grok".into(), grok),
            ("manual-grok".into(), manual_grok),
            ("shell".into(), plain_shell),
        ]),
    )
    .await;

    assert_eq!(actor.active_agent_count(), 0);
    let items = actor.agent_presence_items();
    let rows = items.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for handle in ["recovered-grok", "manual-grok"] {
        let row = rows.iter().find(|row| row["handle"] == handle).unwrap();
        assert_eq!(row["agentType"], "grok");
        assert_eq!(row["displayAgentType"], "grok");
        assert_eq!(row["agentState"], "unknown");
        assert_eq!(row["running"], true);
        assert_eq!(row["canSteer"], false);
        assert!(row["stateStartedAt"].is_null());
    }
    assert!(rows.iter().all(|row| row["handle"] != "shell"));

    // GPUI reads this list, where nothing unverified becomes the identity.
    let listed = actor.orchestration_terminals(&json!({}));
    for row in listed["items"].as_array().unwrap() {
        let agent = &row["unreportedAgentType"];
        if row["handle"] == "shell" {
            assert!(agent.is_null());
        } else {
            assert_eq!(agent, "grok");
        }
        assert!(row["agentType"].is_null() && row["agentState"].is_null());
    }
}

#[tokio::test]
async fn sidebar_snapshot_moves_payload_to_last_authorized_waiter() {
    use super::super::actor_test_harness::mobile_client;
    use super::super::ServerCommand;
    use crate::terminal_host::client::ClientFrame;

    let dir = tempfile::tempdir().unwrap();
    let (first, mut first_rx) = ClientHandle::test_channels();
    let (last, mut last_rx) = ClientHandle::test_channels();
    let (disconnected, mut disconnected_rx) = ClientHandle::test_channels();
    let (anonymous, mut anonymous_rx) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([
            (1, local_client(first)),
            (2, mobile_client(last, "phone")),
            (3, local_client(disconnected)),
            (4, local_client(anonymous)),
        ]),
        HashMap::new(),
    )
    .await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    // Register all while authorized, then drop/revoke the trailing waiters.
    for (client_id, request_id) in [(1, 41), (2, 42), (3, 43), (4, 44)] {
        actor.start_workspace_sidebar_snapshot(client_id, request_id, "workspaceSidebar.snapshot");
    }
    let completion = tokio::time::timeout(Duration::from_secs(3), commands.recv())
        .await
        .unwrap()
        .unwrap();
    let ServerCommand::WorkspaceSidebarSnapshotFinished { result } = completion else {
        panic!("expected snapshot completion");
    };
    let mut payload = result.unwrap();
    let text = "sidebar snapshot ".repeat(16 * 1024);
    let original_ptr = text.as_ptr() as usize;
    payload["testLargeField"] = serde_json::Value::String(text);
    actor.clients.remove(&3);
    actor.clients.get_mut(&4).unwrap().authenticated = false;
    actor.finish_workspace_sidebar_snapshot(Ok(payload));

    fn take_response(frame: ClientFrame) -> serde_json::Value {
        match frame {
            ClientFrame::OrderedControl { frame, .. } => match *frame {
                ClientFrame::Json(value) => value,
                other => panic!("unexpected response: {other:?}"),
            },
            other => panic!("unexpected envelope: {other:?}"),
        }
    }
    let first = take_response(first_rx.try_recv().unwrap());
    let last = take_response(last_rx.try_recv().unwrap());
    assert_eq!(first["id"], 41);
    assert_eq!(last["id"], 42);
    assert_eq!(first["payload"], last["payload"]);
    assert_ne!(
        first["payload"]["testLargeField"]
            .as_str()
            .unwrap()
            .as_ptr() as usize,
        original_ptr
    );
    assert_eq!(
        last["payload"]["testLargeField"].as_str().unwrap().as_ptr() as usize,
        original_ptr
    );
    assert!(disconnected_rx.try_recv().is_err());
    assert!(anonymous_rx.try_recv().is_err());
}
