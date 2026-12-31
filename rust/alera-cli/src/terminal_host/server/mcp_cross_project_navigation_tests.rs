#![cfg(test)]
//! Host authorization and UI receipt tests for cross-project MCP navigation.
//! Navigation cannot borrow another project's PTY identity or bypass App ACK.
use std::collections::HashMap;

use alera_core::runtime::{Project, ProjectKind, Workspace, WorkspaceTabRecord};
use chrono::Utc;
use serde_json::json;
use tokio::sync::mpsc;

use crate::terminal_host::client::{ClientFrame, ClientHandle};
use crate::terminal_host::session::Session;

use super::actor_test_harness::test_actor;
use super::{ClientState, ServerActor};

async fn navigation_actor(
    dir: &tempfile::TempDir,
) -> (ServerActor, mpsc::UnboundedReceiver<ClientFrame>, String) {
    let (app_tx, app_rx) = mpsc::unbounded_channel();
    let (app_pty, _) = mpsc::channel(4);
    let (cli_tx, _) = mpsc::unbounded_channel();
    let (cli_pty, _) = mpsc::channel(4);
    let mut actor = test_actor(
        dir,
        HashMap::from([
            (
                1,
                ClientState::local(ClientHandle::new(app_tx, app_pty), true),
            ),
            (
                2,
                ClientState::local(ClientHandle::new(cli_tx, cli_pty), false),
            ),
        ]),
        HashMap::from([(
            "source-agent".to_owned(),
            Session::driver_test_stub("source-agent", 80, 24),
        )]),
    )
    .await;
    let now = Utc::now();
    // Creation needs a persisted caller Workspace, not just the PTY stub
    // used by older navigation-only tests.
    actor
        .runtime_store
        .upsert_project(Project {
            id: "project-a".into(),
            name: "Current Project".into(),
            repo_path: dir.path().join("current").to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::Folder,
        })
        .await
        .unwrap();
    let caller: Workspace = serde_json::from_value(json!({
        "id":"workspace","projectId":"project-a",
        "instanceId":"instance-a","hostId":"local",
        "name":"Current", "path":dir.path().join("caller").to_string_lossy(),
        "createdAt":now,"updatedAt":now,
        "kind":"main","status":"active","reusesExistingBranch":false
    }))
    .unwrap();
    actor.runtime_store.upsert_workspace(caller).await.unwrap();
    actor
        .runtime_store
        .upsert_project(Project {
            id: "project-b".into(),
            name: "Other Project".into(),
            repo_path: dir.path().to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::Folder,
        })
        .await
        .unwrap();
    let workspace: Workspace = serde_json::from_value(json!({
        "id":"workspace-b", "projectId":"project-b",
        "instanceId":"instance-b", "hostId":"local",
        "name":"Main", "path":dir.path().to_string_lossy(),
        "createdAt":now, "updatedAt":now,
        "kind":"main", "status":"active", "reusesExistingBranch":false
    }))
    .unwrap();
    actor
        .runtime_store
        .upsert_workspace(workspace)
        .await
        .unwrap();
    actor
        .runtime_store
        .upsert_workspace_tab(WorkspaceTabRecord {
            id: "tab-b".into(),
            workspace_id: "workspace-b".into(),
            kind: "terminal".into(),
            title: "Other Terminal".into(),
            created_at: now,
            updated_at: now,
            payload: json!({"terminalSessionId":"foreign-terminal"}),
        })
        .await
        .unwrap();
    let token = actor.mcp_ui.mint_token("source-agent");
    actor
        .handle_mcp_ui_request(1, "uiControl.register", &json!({"windowId":"main"}))
        .await
        .unwrap();
    (actor, app_rx, token)
}

#[tokio::test]
async fn management_origin_uses_shared_ui_ack_and_rejects_stale_or_mixed_identity() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut app_events, terminal_capability) = navigation_actor(&dir).await;
    let (generation, management_capability) = actor.management_agent.test_capability();
    let proof = json!({"generation":generation,"capability":management_capability,
        "workspaceId":"workspace-b"});
    let scope = actor.handle_management_mcp_request(2, "managementMcp.scope", &proof)
        .await.unwrap();
    assert_eq!(scope["workspaceId"], "workspace-b");
    let mut request = proof.clone();
    request["action"] = json!("select_tab");
    request["arguments"] = json!({"workspaceId":"workspace-b","projectId":"project-b","tabId":"tab-b"});
    let accepted = actor.handle_mcp_ui_request(2,"uiControl.request",&request).await.unwrap();
    assert_eq!(accepted["applied"], false);
    let event = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(event["payload"]["workspaceId"], "workspace-b");
    assert_eq!(event["payload"]["action"], "select_tab");
    assert_eq!(event["payload"]["arguments"]["tabId"], "tab-b");
    assert_eq!(actor.sessions.len(),1);
    let id = accepted["requestId"].as_str().unwrap();
    let mut status = proof.clone();
    status["requestId"] = json!(id);
    let pending = actor.handle_mcp_ui_request(2,"uiControl.status",&status).await.unwrap();
    assert_eq!(pending["applied"],false);
    let terminal_status = json!({"sessionId":"source-agent","workspaceId":"workspace",
        "capability":terminal_capability,"requestId":id});
    assert!(actor.handle_mcp_ui_request(2,"uiControl.status",&terminal_status).await.is_err());
    let acknowledgement = json!({"requestId":id,"applied":true,"tabId":"tab-b"});
    assert!(actor.handle_mcp_ui_request(2,"uiControl.complete",&acknowledgement).await.is_err());
    assert!(actor.handle_mcp_ui_request(1,"uiControl.complete",
        &json!({"requestId":id,"applied":true,"tabId":"wrong-tab"})).await.is_err());
    actor.handle_mcp_ui_request(1,"uiControl.complete",&acknowledgement).await.unwrap();
    let applied = actor.handle_mcp_ui_request(2,"uiControl.status",&status).await.unwrap();
    assert_eq!(applied["applied"],true);
    assert_eq!(applied["tabId"],"tab-b");
    assert_eq!(applied["workspaceId"],"workspace-b");
    let mut invalid = request.clone();
    invalid["sessionId"] = json!("source-agent");
    assert!(actor.handle_mcp_ui_request(2,"uiControl.request",&invalid).await.is_err());
    invalid = request.clone();
    invalid["arguments"]["projectId"] = json!("project-a");
    assert!(actor.handle_mcp_ui_request(2,"uiControl.request",&invalid).await.is_err());
    invalid = request.clone();
    invalid["workspaceId"] = json!("missing-workspace");
    assert!(actor.handle_mcp_ui_request(2,"uiControl.request",&invalid).await.is_err());
    assert!(actor.handle_mcp_ui_request(1,"uiControl.request",&request).await.is_err());
    assert!(app_events.try_recv().is_err());
    actor.management_agent.stop(&generation).unwrap();
    assert!(actor.handle_mcp_ui_request(2,"uiControl.request",&request).await.is_err());
    assert!(actor.handle_mcp_ui_request(2,"uiControl.status",&status).await.is_err());
    assert!(app_events.try_recv().is_err());
}

#[tokio::test]
async fn management_origin_dispatches_existing_editor_git_and_settings_actions() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut app_events, _) = navigation_actor(&dir).await;
    let (generation, management_capability) = actor.management_agent.test_capability();
    let operations = [
        ("open_file", json!({"workspaceId":"workspace-b","projectId":"project-b",
            "relativePath":"lib/main.dart","line":7,"column":2})),
        ("reveal_file", json!({"workspaceId":"workspace-b","projectId":"project-b","relativePath":"lib/main.dart"})),
        ("focus_workspace",json!({"workspaceId":"workspace-b","projectId":"project-b"})),
        ("open_git_graph",json!({"allBranches":true,"selectedRef":"main"})),
        ("compare_branches",json!({"baseRef":"main","headRef":"feature/mcp"})),
        ("open_settings",json!({"sectionId":"editor"})),
        ("update_setting",json!({"path":"editor.tabSize","value":2,"expectedValue":4})),
    ];
    for (action, args) in operations {
        let request = json!({"generation":generation,"capability":management_capability,
            "workspaceId":"workspace-b","action":action,"arguments":args});
        let accepted = actor.handle_mcp_ui_request(2,"uiControl.request",&request).await.unwrap();
        assert_eq!(accepted["applied"], false);
        let event = app_events.try_recv().unwrap().as_json().unwrap();
        assert_eq!(event["payload"]["action"], action);
        assert_eq!(event["payload"]["workspaceId"], "workspace-b");
        let id=accepted["requestId"].as_str().unwrap();
        // Existing Host receipt validation requires the typed setting readback.
        let mut ack=json!({"requestId":id,"applied":true});
        if action=="update_setting" { ack["settingValue"]=json!(2); }
        actor.handle_mcp_ui_request(1,"uiControl.complete",&ack).await.unwrap();
        let result=actor.handle_mcp_ui_request(2,"uiControl.status",
            &json!({"generation":generation,"capability":management_capability,
                "workspaceId":"workspace-b","requestId":id})).await.unwrap();
        assert_eq!(result["applied"], true);
        if action=="update_setting" { assert_eq!(result["settingValue"],2); }
    }
    assert_eq!(actor.sessions.len(),1);
}

#[tokio::test]
async fn management_origin_reuses_durable_agent_message_queue_and_receipts() {
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    let dir=tempfile::tempdir().unwrap();
    let (mut actor, _, terminal_capability)=navigation_actor(&dir).await;
    // Workbench fixture's source Agent is the target; the management
    // caller is intentionally not inserted into the PTY registry.
    actor.agent_presence.update("source-agent","codex".into(),AgentPresenceState::Working);
    let (generation, management_capability)=actor.management_agent.test_capability();
    let mut request=json!({"generation":generation,"capability":management_capability,
        "workspaceId":"workspace","toHandle":"source-agent","subject":"Fixture review",
        "body":"Review synthetic diff","clientMutationId":"management-fixture-001"});
    let receipt=actor.handle_mcp_agent_request(2,"agentControl.send",&request).await.unwrap();
    assert_eq!(receipt["fromHandle"],format!("management:{generation}"));
    assert_eq!(receipt["toHandle"],"source-agent");
    assert_eq!(receipt["deliveryStatus"],"queued");
    assert_eq!(receipt["completionConfirmed"],false);
    let duplicate=actor.handle_mcp_agent_request(2,"agentControl.send",&request).await.unwrap();
    assert_eq!(duplicate,receipt);
    assert_eq!(actor.runtime_store.all_orchestration_messages_for_handle("source-agent",None,100)
        .await.unwrap().len(),1);
    let status=json!({"generation":generation,"capability":management_capability,
        "workspaceId":"workspace","messageId":receipt["messageId"]});
    let queued=actor.handle_mcp_agent_request(2,"agentControl.messageStatus",&status).await.unwrap();
    assert_eq!(queued["deliveryStatus"],"queued");
    assert_eq!(queued["completionConfirmed"],false);
    assert!(actor.handle_mcp_agent_request(2,"agentControl.messageStatus",&json!({
        "sessionId":"source-agent","workspaceId":"workspace","capability":terminal_capability,
        "messageId":receipt["messageId"]})).await.is_err());
    let mut foreign=status.clone();
    foreign["workspaceId"]=json!("workspace-b");
    assert!(actor.handle_mcp_agent_request(2,"agentControl.messageStatus",&foreign).await.is_err());
    request["body"]=json!("Changed duplicate");
    assert!(actor.handle_mcp_agent_request(2,"agentControl.send",&request).await.is_err());
    request["workspaceId"]=json!("workspace-b");
    request["clientMutationId"]=json!("management-fixture-002");
    assert!(actor.handle_mcp_agent_request(2,"agentControl.send",&request).await.is_err());
    assert_eq!(actor.sessions.len(),1);
    actor.management_agent.stop(&generation).unwrap();
    assert!(actor.handle_mcp_agent_request(2,"agentControl.messageStatus",&status).await.is_err());
}

#[tokio::test]
async fn cross_project_navigation_is_authorized_only_for_matching_active_project_and_tab() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut app_events, token) = navigation_actor(&dir).await;
    let mut request = json!({
        "sessionId":"source-agent", "workspaceId":"workspace",
        "capability":token, "action":"select_tab",
        "arguments":{
            "workspaceId":"workspace-b","projectId":"project-b","tabId":"tab-b"
        }
    });
    let accepted = actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .unwrap();
    assert_eq!(accepted["status"], "accepted");
    let delivered = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(delivered["payload"]["workspaceId"], "workspace-b");
    assert_eq!(delivered["payload"]["arguments"]["tabId"], "tab-b");
    assert_eq!(
        actor.sessions.len(),
        1,
        "navigation must never spawn a target PTY"
    );

    let request_id = accepted["requestId"].as_str().unwrap();
    assert!(
        actor
            .handle_mcp_ui_request(
                2,
                "uiControl.complete",
                &json!({"requestId":request_id,"applied":true,"tabId":"tab-b"})
            )
            .await
            .is_err(),
        "a CLI cannot acknowledge any window command"
    );
    assert!(
        actor
            .handle_mcp_ui_request(
                1,
                "uiControl.complete",
                &json!({"requestId":request_id,"applied":true,"tabId":"wrong-tab"})
            )
            .await
            .is_err(),
        "a trusted App cannot acknowledge a different Tab"
    );
    actor
        .handle_mcp_ui_request(
            1,
            "uiControl.complete",
            &json!({"requestId":request_id,"applied":true,"tabId":"tab-b"}),
        )
        .await
        .unwrap();
    let status = actor
        .handle_mcp_ui_request(
            2,
            "uiControl.status",
            &json!({
                "sessionId":"source-agent","workspaceId":"workspace",
                "capability":token,"requestId":request_id
            }),
        )
        .await
        .unwrap();
    assert_eq!(status["applied"], true);
    assert_eq!(status["tabId"], "tab-b");
    assert_eq!(status["workspaceId"], "workspace-b");

    request["arguments"]["projectId"] = json!("forged-project");
    assert!(actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .is_err());
    request["arguments"]["projectId"] = json!("project-b");
    request["arguments"]["tabId"] = json!("nonexistent-tab");
    assert!(actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .is_err());
    request["arguments"]["tabId"] = json!("tab-b");
    request["arguments"]
        .as_object_mut()
        .unwrap()
        .remove("projectId");
    assert!(
        actor
            .handle_mcp_ui_request(2, "uiControl.request", &request)
            .await
            .is_err(),
        "cross-workspace navigation needs explicit project identity"
    );
}

#[tokio::test]
async fn managed_workspace_creation_requires_host_project_and_real_app_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut app_events, token) = navigation_actor(&dir).await;
    let request = json!({
        "sessionId":"source-agent", "workspaceId":"workspace", "capability":token,
        "action":"create_workspace", "arguments":{
            "projectId":"project-b", "sourceBranch":"main",
            "newBranchName":"feature/mcp-new", "name":"Agent Workspace"
        }
    });
    let accepted = actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .unwrap();
    let event = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(event["payload"]["workspaceId"], "workspace");
    assert_eq!(event["payload"]["arguments"]["projectId"], "project-b");
    assert_eq!(
        actor.sessions.len(),
        1,
        "creation must not move the source PTY"
    );
    let request_id = accepted["requestId"].as_str().unwrap();
    assert!(
        actor
            .handle_mcp_ui_request(
                1,
                "uiControl.complete",
                &json!({"requestId":request_id,"applied":true,"createdWorkspaceId":"workspace-b"})
            )
            .await
            .is_err(),
        "an existing Workspace is not creation"
    );
    let now = Utc::now();
    let created: Workspace = serde_json::from_value(json!({
        "id":"workspace-new","projectId":"project-b",
        "instanceId":"instance-new","hostId":"local",
        "name":"Agent Workspace","path":dir.path().join("created").to_string_lossy(),
        "createdAt":now,"updatedAt":now,
        "kind":"linked","status":"active","reusesExistingBranch":false
    }))
    .unwrap();
    actor.runtime_store.upsert_workspace(created).await.unwrap();
    assert!(
        actor
            .handle_mcp_ui_request(
                2,
                "uiControl.complete",
                &json!({"requestId":request_id,"applied":true,"createdWorkspaceId":"workspace-new"})
            )
            .await
            .is_err(),
        "a CLI cannot acknowledge the UI"
    );
    actor
        .handle_mcp_ui_request(
            1,
            "uiControl.complete",
            &json!({"requestId":request_id,"applied":true,"createdWorkspaceId":"workspace-new"}),
        )
        .await
        .unwrap();
    let status = actor
        .handle_mcp_ui_request(
            2,
            "uiControl.status",
            &json!({"sessionId":"source-agent","workspaceId":"workspace",
            "capability":token,"requestId":request_id}),
        )
        .await
        .unwrap();
    assert_eq!(status["applied"], true);
    assert_eq!(status["workspaceId"], "workspace-new");
    let caller_project = actor
        .runtime_store
        .find_workspace("workspace")
        .await
        .unwrap()
        .unwrap()
        .project_id;
    let mut current_project = request.clone();
    current_project["arguments"]
        .as_object_mut()
        .unwrap()
        .remove("projectId");
    actor
        .handle_mcp_ui_request(2, "uiControl.request", &current_project)
        .await
        .unwrap();
    let default_event = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(
        default_event["payload"]["arguments"]["projectId"],
        caller_project
    );
    let mut foreign_parent = request.clone();
    foreign_parent["arguments"]["parentWorkspaceId"] = json!("workspace");
    assert!(
        actor
            .handle_mcp_ui_request(2, "uiControl.request", &foreign_parent)
            .await
            .is_err(),
        "cross-project parent Workspace must be rejected"
    );
    let mut forged = request;
    forged["arguments"]["projectId"] = json!("missing-project");
    assert!(actor
        .handle_mcp_ui_request(2, "uiControl.request", &forged)
        .await
        .is_err());
}

#[tokio::test]
async fn cross_project_open_file_and_focus_are_ui_only_and_archived_targets_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut app_events, token) = navigation_actor(&dir).await;
    let mut request = json!({
        "sessionId":"source-agent","workspaceId":"workspace","capability":token,
        "action":"open_file",
        "arguments":{
            "relativePath":"lib/main.dart","workspaceId":"workspace-b",
            "projectId":"project-b","openMode":"new","line":35,"column":8
        }
    });
    actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .unwrap();
    let event = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(event["payload"]["workspaceId"], "workspace-b");
    assert_eq!(event["payload"]["arguments"]["openMode"], "new");
    assert_eq!(event["payload"]["arguments"]["line"], 35);
    assert_eq!(event["payload"]["arguments"]["column"], 8);
    assert_eq!(event["payload"]["arguments"]["editor"], "alera");
    // External launches are UI operations with no internal Tab ID. Only the
    // registered App can acknowledge successful process startup.
    request["arguments"] = json!({
        "relativePath":"lib/main.dart","workspaceId":"workspace-b",
        "projectId":"project-b","editor":"vscode","line":47,"column":9
    });
    let accepted = actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .unwrap();
    let external_event = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(external_event["payload"]["arguments"]["editor"], "vscode");
    assert_eq!(external_event["payload"]["arguments"]["line"], 47);
    assert_eq!(external_event["payload"]["arguments"]["column"], 9);
    let request_id = accepted["requestId"].as_str().unwrap();
    actor
        .handle_mcp_ui_request(
            1,
            "uiControl.complete",
            &json!({"requestId":request_id,"applied":true}),
        )
        .await
        .unwrap();
    let status = actor
        .handle_mcp_ui_request(
            2,
            "uiControl.status",
            &json!({
                "sessionId":"source-agent","workspaceId":"workspace",
                "capability":token,"requestId":request_id
            }),
        )
        .await
        .unwrap();
    assert_eq!(status["applied"], true);
    assert!(
        status["tabId"].is_null(),
        "external process launch has no Alera Tab"
    );
    assert_eq!(status["workspaceId"], "workspace-b");
    assert_eq!(actor.sessions.len(), 1);
    request["action"] = json!("focus_workspace");
    request["arguments"] = json!({"workspaceId":"workspace-b","projectId":"project-b"});
    actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .unwrap();
    assert_eq!(
        app_events.try_recv().unwrap().as_json().unwrap()["payload"]["workspaceId"],
        "workspace-b"
    );
    request["action"] = json!("focus_agent");
    request["arguments"] =
        json!({"handle":"foreign-terminal","workspaceId":"workspace-b","projectId":"project-b"});
    assert!(
        actor
            .handle_mcp_ui_request(2, "uiControl.request", &request)
            .await
            .is_err(),
        "UI navigation cannot expand the Agent-control schema"
    );

    let mut archived = actor
        .runtime_store
        .find_workspace("workspace-b")
        .await
        .unwrap()
        .unwrap();
    archived.archived_at = Some(Utc::now());
    actor
        .runtime_store
        .upsert_workspace(archived)
        .await
        .unwrap();
    request["action"] = json!("focus_workspace");
    request["arguments"] = json!({"workspaceId":"workspace-b","projectId":"project-b"});
    assert!(
        actor
            .handle_mcp_ui_request(2, "uiControl.request", &request)
            .await
            .is_err(),
        "archived workspace cannot be activated by MCP"
    );
}

#[tokio::test]
async fn mobile_desktop_navigation_requires_paired_owner_exact_file_and_real_app_ack() {
    use super::actor_test_harness::mobile_client;
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut app_events, token) = navigation_actor(&dir).await;
    let file_root = dir.path().join("caller");
    std::fs::create_dir_all(file_root.join("src")).unwrap();
    std::fs::write(file_root.join("src/main.rs"), b"fn main() {}").unwrap();
    std::fs::create_dir(file_root.join(".git")).unwrap();
    std::fs::write(file_root.join(".git/config"), b"private").unwrap();
    for (id, name) in [(10, "phone-a"), (11, "phone-b")] {
        let (tx, _rx) = mpsc::unbounded_channel();
        let (pty, _pty_rx) = mpsc::channel(4);
        actor
            .clients
            .insert(id, mobile_client(ClientHandle::new(tx, pty), name));
    }
    let windows = actor
        .handle_mobile_desktop_navigation(10, "mobile.desktopNavigation.windows", &json!({}))
        .await
        .unwrap();
    assert_eq!(windows["windows"], json!(["main"]));
    assert!(actor
        .handle_mobile_desktop_navigation(2, "mobile.desktopNavigation.windows", &json!({}))
        .await
        .is_err());
    let mut payload = json!({"workspaceId":"workspace","relativePath":"src/main.rs",
        "action":"open_file","windowId":"main","confirmed":true,"includeHidden":false});
    for (key, value) in [
        ("confirmed", json!(false)),
        ("relativePath", json!("../outside")),
        ("relativePath", json!(".git/config")),
        ("relativePath", json!("src")),
        ("action", json!("open_settings")),
        ("windowId", json!("missing")),
        ("workspaceId", json!("missing")),
    ] {
        let mut bad = payload.clone();
        bad[key] = value;
        assert!(actor
            .handle_mobile_desktop_navigation(10, "mobile.desktopNavigation.request", &bad)
            .await
            .is_err());
    }
    let mut injected = payload.clone();
    injected["editor"] = json!("vscode");
    assert!(actor
        .handle_mobile_desktop_navigation(10, "mobile.desktopNavigation.request", &injected)
        .await
        .is_err());
    assert!(app_events.try_recv().is_err());
    let accepted = actor
        .handle_mobile_desktop_navigation(10, "mobile.desktopNavigation.request", &payload)
        .await
        .unwrap();
    assert_eq!(accepted["status"], "accepted");
    assert_eq!(accepted["applied"], false);
    let id = accepted["requestId"].as_str().unwrap();
    let command = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(command["payload"]["action"], "open_file");
    assert_eq!(command["payload"]["arguments"]["editor"], "alera");
    assert_eq!(command["payload"]["arguments"]["openMode"], "reuse");
    assert_eq!(command["payload"]["arguments"]["projectId"], "project-a");
    assert_eq!(
        command["payload"]["arguments"]["relativePath"],
        "src/main.rs"
    );
    assert_eq!(actor.sessions.len(), 1);
    let poll = json!({"requestId":id});
    assert!(actor
        .handle_mobile_desktop_navigation(11, "mobile.desktopNavigation.status", &poll)
        .await
        .is_err());
    assert!(actor.handle_mcp_ui_request(2,"uiControl.status",&json!({
        "sessionId":"source-agent","workspaceId":"workspace","capability":token,"requestId":id
    })).await.is_err());
    assert!(actor
        .handle_mcp_ui_request(
            10,
            "uiControl.complete",
            &json!({"requestId":id,"applied":true})
        )
        .await
        .is_err());
    assert!(actor
        .handle_mobile_desktop_navigation(10, "mobile.desktopNavigation.request", &payload)
        .await
        .is_err());
    assert_eq!(
        actor
            .handle_mobile_desktop_navigation(10, "mobile.desktopNavigation.status", &poll)
            .await
            .unwrap()["status"],
        "accepted"
    );
    actor
        .handle_mcp_ui_request(
            1,
            "uiControl.complete",
            &json!({"requestId":id,"applied":true,"tabId":"editor-tab"}),
        )
        .await
        .unwrap();
    let applied = actor
        .handle_mobile_desktop_navigation(10, "mobile.desktopNavigation.status", &poll)
        .await
        .unwrap();
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["relativePath"], "src/main.rs");
    assert!(applied.get("tabId").is_none());
    payload["action"] = json!("reveal_file");
    let second = actor
        .handle_mobile_desktop_navigation(10, "mobile.desktopNavigation.request", &payload)
        .await
        .unwrap();
    let command = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(command["payload"]["action"], "reveal_file");
    assert!(command["payload"]["arguments"].get("editor").is_none());
    actor.mcp_ui.disconnect(1);
    let failed = actor
        .handle_mobile_desktop_navigation(
            10,
            "mobile.desktopNavigation.status",
            &json!({"requestId":second["requestId"]}),
        )
        .await
        .unwrap();
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["errorCode"], "ui_disconnected");
    actor.mcp_ui.disconnect(10);
    assert!(actor
        .handle_mobile_desktop_navigation(10, "mobile.desktopNavigation.status", &poll)
        .await
        .is_err());
    assert_eq!(
        std::fs::read(file_root.join("src/main.rs")).unwrap(),
        b"fn main() {}"
    );
}

#[test]
fn mobile_desktop_navigation_routes_never_enable_general_mcp_control() {
    use super::request_route_policy::{request_route_policy, RuntimeMutationPolicy};
    for name in [
        "mobile.desktopNavigation.windows",
        "mobile.desktopNavigation.request",
        "mobile.desktopNavigation.status",
    ] {
        assert!(request_route_policy(name).mobile_allowed);
    }
    assert_eq!(
        request_route_policy("mobile.desktopNavigation.request").runtime_mutation,
        RuntimeMutationPolicy::Conflicts
    );
    for name in [
        "uiControl.register",
        "uiControl.request",
        "uiControl.status",
        "uiControl.complete",
        "uiControl.windows",
    ] {
        assert!(!request_route_policy(name).mobile_allowed);
    }
}

#[tokio::test]
async fn native_editor_global_inspection_requires_bound_window_and_exact_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut app_events, token) = navigation_actor(&dir).await;
    actor
        .handle_mcp_ui_request(1, "uiControl.unregister", &json!({"windowId":"main"}))
        .await
        .unwrap();
    actor
        .handle_mcp_ui_request(
            1,
            "uiControl.register",
            &json!({"windowId":"native-verified"}),
        )
        .await
        .unwrap();
    let mut request = json!({"sessionId":"source-agent","workspaceId":"workspace","capability":token,
        "windowId":"native-verified","action":"list_native_editor_tabs","arguments":{}});
    let accepted = actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .unwrap();
    let delivered = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(delivered["payload"]["action"], "list_native_editor_tabs");
    let id = accepted["requestId"].as_str().unwrap();
    let mut catalog = json!({"requestId":id,"applied":true,"editorResult":{"workspaceId":"missing","items":[{"instance":7,"title":"Untitled","dirty":true}]}});
    assert!(actor
        .handle_mcp_ui_request(1, "uiControl.complete", &catalog)
        .await
        .is_err());
    catalog["editorResult"]["workspaceId"] = json!("workspace-b");
    assert!(actor
        .handle_mcp_ui_request(2, "uiControl.complete", &catalog)
        .await
        .is_err());
    actor
        .handle_mcp_ui_request(1, "uiControl.complete", &catalog)
        .await
        .unwrap();
    let mut status = json!({"sessionId":"source-agent","workspaceId":"workspace","capability":token,"requestId":id});
    assert_eq!(
        actor
            .handle_mcp_ui_request(2, "uiControl.status", &status)
            .await
            .unwrap()["editorResult"]["workspaceId"],
        "workspace-b"
    );
    assert!(actor
        .handle_mcp_ui_request(2, "uiControl.status", &status)
        .await
        .unwrap()["editorResult"]
        .is_null());

    request["action"] = json!("read_editor_tab");
    request["arguments"] = json!({"workspaceId":"workspace-b","projectId":"project-b","tabId":"gpui-editor:native-verified:7","offset":0,"maxChars":3});
    request["windowId"] = json!("native-other");
    assert!(actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .is_err());
    request["windowId"] = json!("native-verified");
    request["arguments"]["projectId"] = json!("project-a");
    assert!(actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .is_err());
    request["arguments"]["projectId"] = json!("project-b");
    let accepted = actor
        .handle_mcp_ui_request(2, "uiControl.request", &request)
        .await
        .unwrap();
    let event = app_events.try_recv().unwrap().as_json().unwrap();
    assert_eq!(event["payload"]["workspaceId"], "workspace-b");
    assert_eq!(
        event["payload"]["arguments"]["tabId"],
        "gpui-editor:native-verified:7"
    );
    let id = accepted["requestId"].as_str().unwrap();
    let mut result = json!({"requestId":id,"applied":true,"tabId":"gpui-editor:native-verified:8",
        "editorResult":{"text":"甲😀乙","offset":0,"nextOffset":null,"totalChars":3,"dirty":true}});
    assert!(actor
        .handle_mcp_ui_request(1, "uiControl.complete", &result)
        .await
        .is_err());
    result["tabId"] = json!("gpui-editor:native-verified:7");
    assert!(actor
        .handle_mcp_ui_request(2, "uiControl.complete", &result)
        .await
        .is_err());
    actor
        .handle_mcp_ui_request(1, "uiControl.complete", &result)
        .await
        .unwrap();
    status["requestId"] = json!(id);
    let reply = actor
        .handle_mcp_ui_request(2, "uiControl.status", &status)
        .await
        .unwrap();
    assert_eq!(reply["editorResult"]["text"], "甲😀乙");
    assert!(actor
        .handle_mcp_ui_request(2, "uiControl.status", &status)
        .await
        .unwrap()["editorResult"]
        .is_null());
    assert_eq!(
        actor.sessions.len(),
        1,
        "read-only inspection must not create a PTY"
    );
}

#[tokio::test]
async fn mcp_terminal_index_requires_exact_live_tab_and_caller_capability() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, _, token) = navigation_actor(&dir).await;
    let mut target = Session::driver_test_stub("foreign-terminal", 80, 24);
    target.workspace_id = "workspace-b".into();
    target.tab_id = "tab-b".into();
    target.append_output("跨專案編譯錯誤".as_bytes());
    actor.sessions.insert("foreign-terminal".into(), target);
    let mut request = json!({"sessionId":"source-agent","workspaceId":"workspace","capability":token,
        "tabId":"tab-b","targetWorkspaceId":"workspace-b","query":"編譯錯誤"});
    assert!(actor
        .handle_mcp_agent_request(1, "agentControl.searchTabTerminal", &request)
        .await
        .is_err());
    let hit = actor
        .handle_mcp_agent_request(2, "agentControl.searchTabTerminal", &request)
        .await
        .unwrap();
    assert_eq!(hit["available"], true);
    assert_eq!(hit["tabId"], "tab-b");
    assert!(hit["hit"]["text"].as_str().unwrap().contains("編譯錯誤"));
    assert_eq!(
        actor
            .handle_mcp_agent_request(2, "agentControl.searchTabTerminal", &request)
            .await
            .unwrap()["indexedPages"],
        0
    );
    let valid = request.clone();
    request["capability"] = json!("forged");
    assert!(actor
        .handle_mcp_agent_request(2, "agentControl.searchTabTerminal", &request)
        .await
        .is_err());
    request = valid.clone();
    request["targetWorkspaceId"] = json!("workspace");
    assert!(actor
        .handle_mcp_agent_request(2, "agentControl.searchTabTerminal", &request)
        .await
        .is_err());
    actor.sessions.get_mut("foreign-terminal").unwrap().tab_id = "replacement".into();
    assert!(actor
        .handle_mcp_agent_request(2, "agentControl.searchTabTerminal", &valid)
        .await
        .is_err());
}

#[tokio::test]
async fn mcp_history_index_uses_verified_native_account_and_exact_conversation() {
    use super::agent_history_resume::{source_directory_fingerprint, RESUME_ORIGIN_KEY};
    use super::agent_title_state::AgentTitleState;

    let dir = tempfile::tempdir().unwrap();
    let (mut actor, _, token) = navigation_actor(&dir).await;
    let config = dir.path().join("isolated-native-account");
    let project_history = config.join("projects").join("fixture");
    std::fs::create_dir_all(&project_history).unwrap();
    let native = "550e8400-e29b-41d4-a716-446655440099";
    let file = project_history.join(format!("{native}.jsonl"));
    let event = json!({"type":"user","sessionId":native,"cwd":dir.path(),
        "message":{"role":"user","content":"verified native dialogue needle"}});
    std::fs::write(&file, format!("{event}\n")).unwrap();
    let mut settings = actor.runtime_store.agent_quota_settings().await.unwrap();
    settings.claude_profiles.push(
        serde_json::from_value(json!({
            "alias":"isolated-test","profile":config.to_string_lossy(),"showInUsage":false
        }))
        .unwrap(),
    );
    actor
        .runtime_store
        .set_agent_quota_settings(settings)
        .await
        .unwrap();
    let mut tab = actor
        .runtime_store
        .find_workspace_tab("tab-b")
        .await
        .unwrap()
        .unwrap();
    tab.payload["agentType"] = json!("claude");
    tab.payload["spawnOnCreate"] = json!(true);
    let mut state = AgentTitleState::new(true);
    state.observe("claude", Some(native), "", 0);
    state.write(&mut tab);
    tab.payload[RESUME_ORIGIN_KEY] = json!({"provider":"claude",
        "accountId":config.to_string_lossy(),
        "sourceDirectoryFingerprint":source_directory_fingerprint(&config.canonicalize().unwrap().to_string_lossy())});
    actor
        .runtime_store
        .upsert_workspace_tab(tab.clone())
        .await
        .unwrap();
    let request = json!({"sessionId":"source-agent","workspaceId":"workspace","capability":token,
        "tabId":"tab-b","targetWorkspaceId":"workspace-b","targetSessionId":"foreign-terminal",
        "conversationId":state.conversation_id,"query":"verified native dialogue"});
    assert!(actor
        .handle_mcp_agent_request(1, "agentControl.searchTabAgentHistory", &request)
        .await
        .is_err());
    let hit = actor
        .handle_mcp_agent_request(2, "agentControl.searchTabAgentHistory", &request)
        .await
        .unwrap();
    assert_eq!(hit["available"], true);
    assert_eq!(
        hit["hit"]["message"]["text"],
        "verified native dialogue needle"
    );
    assert_eq!(hit["indexedMessages"], 1);
    let original = actor
        .read_exact_agent_history_messages(&json!({
            "workspaceId":"workspace-b","tabId":"tab-b","sessionId":"foreign-terminal",
            "conversationId":request["conversationId"],"consentToReadMessages":true
        }))
        .await
        .unwrap();
    assert_eq!(
        original["messages"][0], hit["hit"]["message"],
        "indexed result must match the existing exact native reader"
    );
    let warm = actor
        .handle_mcp_agent_request(2, "agentControl.searchTabAgentHistory", &request)
        .await
        .unwrap();
    assert_eq!(warm["readBytes"], 0);
    assert!(warm["hit"].is_object());
    let mut invalid = request.clone();
    invalid["conversationId"] = json!("retired");
    assert!(actor
        .handle_mcp_agent_request(2, "agentControl.searchTabAgentHistory", &invalid)
        .await
        .is_err());
    invalid = request.clone();
    invalid["targetSessionId"] = json!("wrong-terminal");
    assert!(actor
        .handle_mcp_agent_request(2, "agentControl.searchTabAgentHistory", &invalid)
        .await
        .is_err());
    let mut workspace = actor
        .runtime_store
        .find_workspace("workspace-b")
        .await
        .unwrap()
        .unwrap();
    workspace.archived_at = Some(Utc::now());
    actor
        .runtime_store
        .upsert_workspace(workspace.clone())
        .await
        .unwrap();
    assert!(actor
        .handle_mcp_agent_request(2, "agentControl.searchTabAgentHistory", &request)
        .await
        .is_err());
    workspace.archived_at = None;
    actor
        .runtime_store
        .upsert_workspace(workspace)
        .await
        .unwrap();
    tab.payload[RESUME_ORIGIN_KEY]["sourceDirectoryFingerprint"] = json!("wrong-root");
    actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();
    assert!(actor
        .handle_mcp_agent_request(2, "agentControl.searchTabAgentHistory", &request)
        .await
        .is_err());
}
