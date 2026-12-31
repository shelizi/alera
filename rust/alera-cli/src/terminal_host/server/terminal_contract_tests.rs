#![cfg(test)]
//! Operation-contract coverage for the terminal request surface: the matrix in
//! `docs/terminal-operation-contract.md` names the replay, recovery, and
//! ownership guarantees each operation keeps. These tests pin the request-level
//! cells that the session, driver, output-resume, pulse, and tab-layout suites
//! do not already cover.

use std::collections::HashMap;

use alera_core::runtime::{AutomationRun, WorkspaceTabRecord};
use chrono::Utc;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::terminal_host::client::{ClientFrame, ClientHandle};
use crate::terminal_host::protocol::decode_bytes;
use crate::terminal_host::session::{Session, SessionDriver};

use super::actor_test_harness::{local_client, mobile_client, test_actor};
use super::{ServerActor, ServerCommand};

fn terminal_tab(tab_id: &str, workspace_id: &str) -> WorkspaceTabRecord {
    let now = Utc::now();
    WorkspaceTabRecord {
        id: tab_id.to_string(),
        workspace_id: workspace_id.to_string(),
        kind: "terminal".to_string(),
        title: "Terminal".to_string(),
        created_at: now,
        updated_at: now,
        payload: json!({"terminalSessionId": "s1"}),
    }
}

fn automation_run(id: &str) -> AutomationRun {
    let now = Utc::now();
    serde_json::from_value(json!({
        "id": id,
        "automationId": "automation",
        "number": 1,
        "occurrenceKey": format!("manual|{id}"),
        "scheduledAt": now,
        "trigger": "manual",
        "actorKind": "managedAgent",
        "actorId": "profile",
        "status": "pending",
        "attemptCount": 0,
        "createdAt": now,
        "updatedAt": now,
    }))
    .unwrap()
}

async fn seed_automation_owned_tab(actor: &ServerActor, tab_id: &str, run_id: &str) {
    let mut tab = terminal_tab(tab_id, "workspace");
    tab.payload["automationOwned"] = Value::Bool(true);
    tab.payload["automationRunId"] = Value::String(run_id.to_string());
    actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();
    actor
        .runtime_store
        .insert_automation_run(&automation_run(run_id))
        .await
        .unwrap();
}

async fn request(
    actor: &mut ServerActor,
    client_id: u64,
    request_id: i64,
    request_type: &str,
    payload: Value,
    receiver: &mut UnboundedReceiver<ClientFrame>,
    inbox_receiver: &mut UnboundedReceiver<ServerCommand>,
) -> Value {
    actor
        .handle_line(
            client_id,
            json!({
                "id": request_id,
                "type": request_type,
                "payload": payload,
            })
            .to_string(),
        )
        .await;
    loop {
        tokio::select! {
            command = inbox_receiver.recv() => {
                actor.handle(command.expect("the command should be delivered")).await;
            }
            frame = receiver.recv() => {
                let response = frame
                    .expect("the response should be delivered")
                    .as_json()
                    .expect("the response should be JSON");
                if response["id"] == request_id {
                    return response;
                }
            }
        }
    }
}

#[tokio::test]
async fn terminal_resize_response_reports_applied_or_deferred_without_lying_about_pty_size() {
    let dir = tempfile::tempdir().unwrap();
    let (local_handle, mut local_rx) = ClientHandle::test_channels();
    let (mobile_handle, _mobile_rx) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([
            (1, local_client(local_handle)),
            (2, mobile_client(mobile_handle, "phone")),
        ]),
        HashMap::from([("s1".to_string(), Session::driver_test_stub("s1", 120, 40))]),
    )
    .await;
    let (inbox, mut inbox_rx) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    let applied = request(
        &mut actor,
        1,
        100,
        "resize",
        json!({"sessionId": "s1", "cols": 100, "rows": 35}),
        &mut local_rx,
        &mut inbox_rx,
    )
    .await;
    assert_eq!(applied["ok"], true);
    assert_eq!(applied["payload"]["applied"], true);
    assert_eq!(applied["payload"]["deferred"], false);
    assert_eq!(applied["payload"]["cols"], 100);
    assert_eq!(applied["payload"]["rows"], 35);

    actor.claim_mobile_driver(2, "s1", Some((48, 22)));
    let deferred = request(
        &mut actor,
        1,
        101,
        "resize",
        json!({"sessionId": "s1", "cols": 120, "rows": 42}),
        &mut local_rx,
        &mut inbox_rx,
    )
    .await;
    assert_eq!(deferred["ok"], true);
    assert_eq!(deferred["payload"]["applied"], false);
    assert_eq!(deferred["payload"]["deferred"], true);
    assert_eq!(deferred["payload"]["cols"], 48);
    assert_eq!(deferred["payload"]["rows"], 22);
    assert_eq!(actor.sessions["s1"].current_dims, (48, 22));
    assert_eq!(actor.sessions["s1"].desktop_dims, Some((120, 42)));
}

#[tokio::test]
async fn observed_resize_requires_live_owner_lease_and_respects_mobile_driver() {
    let dir = tempfile::tempdir().unwrap();
    let (local, mut rx) = ClientHandle::test_channels();
    let (other, mut other_rx) = ClientHandle::test_channels();
    let (mobile, mut mobile_rx) = ClientHandle::test_channels();
    let mut actor = test_actor(&dir, HashMap::from([
        (1, local_client(local)), (2, local_client(other)), (3, mobile_client(mobile, "phone")),
    ]), HashMap::from([("s1".into(), Session::driver_test_stub("s1", 120, 40))])).await;
    let (inbox, mut events) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    let mut target = json!({"sessionId":"s1","workspaceId":"workspace","tabId":"tab-s1",
        "viewLeaseId":"original-view","cols":100,"rows":30});
    let denied = request(&mut actor, 1, 1, "terminal.resizeObserved", target.clone(), &mut rx, &mut events).await;
    assert_eq!(denied["ok"], false);
    actor.observe_existing_terminal(1, &target).await.unwrap();
    let applied = request(&mut actor, 1, 2, "terminal.resizeObserved", target.clone(), &mut rx, &mut events).await;
    assert_eq!(applied["ok"], true);
    assert_eq!(applied["payload"]["applied"], true);
    assert_eq!(applied["payload"]["deferred"], false);
    for field in ["sessionId","workspaceId","tabId","viewLeaseId","cols","rows"] {
        assert_eq!(applied["payload"][field], target[field]);
    }
    assert_eq!(actor.sessions["s1"].current_dims, (100, 30));
    for (index, (field, invalid)) in [("workspaceId", json!("other")), ("tabId", json!("other")),
        ("viewLeaseId", json!("another-view")), ("cols", json!(65556)),
        ("rows", json!(-1)), ("cols", json!(19)), ("rows", json!(201))].into_iter().enumerate() {
        let mut bad = target.clone();
        bad[field] = invalid;
        assert_eq!(request(&mut actor, 1, 10 + index as i64, "terminal.resizeObserved", bad, &mut rx, &mut events).await["ok"], false);
    }
    assert_eq!(request(&mut actor, 2, 20, "terminal.resizeObserved", target.clone(), &mut other_rx, &mut events).await["ok"], false);
    assert_eq!(request(&mut actor, 3, 21, "terminal.resizeObserved", target.clone(), &mut mobile_rx, &mut events).await["ok"], false);
    assert_eq!(actor.sessions["s1"].current_dims, (100, 30));

    actor.claim_mobile_driver(3, "s1", Some((48, 22)));
    target["cols"] = json!(150);
    target["rows"] = json!(50);
    let deferred = request(&mut actor, 1, 22, "terminal.resizeObserved", target.clone(), &mut rx, &mut events).await;
    assert_eq!(deferred["ok"], true);
    assert_eq!(deferred["payload"]["applied"], false);
    assert_eq!(deferred["payload"]["deferred"], true);
    assert_eq!(deferred["payload"]["cols"], 48);
    assert_eq!(deferred["payload"]["rows"], 22);
    assert_eq!(actor.sessions["s1"].current_dims, (48, 22));
    assert_eq!(actor.sessions["s1"].desktop_dims, Some((150, 50)));
    actor.sessions.get_mut("s1").unwrap().release_view_lease(1, "original-view");
    assert_eq!(request(&mut actor, 1, 23, "terminal.resizeObserved", target.clone(), &mut rx, &mut events).await["ok"], false);
    actor.sessions.insert("s1".into(), Session::driver_test_stub("s1", 80, 24));
    assert_eq!(request(&mut actor, 1, 24, "terminal.resizeObserved", target, &mut rx, &mut events).await["ok"], false);
    assert_eq!(actor.sessions["s1"].current_dims, (80, 24));
}

#[tokio::test]
async fn external_attach_preflight_and_io_are_bound_to_original_live_process() {
    let dir = tempfile::tempdir().unwrap();
    let (local, mut receiver) = ClientHandle::test_channels();
    let (mobile, mut mobile_receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.append_output(b"original output");
    let mut actor = test_actor(&dir,
        HashMap::from([(1, local_client(local)), (2, mobile_client(mobile, "phone"))]),
        HashMap::from([("s1".into(), session)])).await;
    let (inbox, mut events) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    let mut target = json!({"sessionId":"s1","expectedWorkspaceId":"workspace","expectedTabId":"tab-s1"});
    let missing = request(&mut actor, 1, 1, "terminal.externalAttach.inspect", target.clone(), &mut receiver, &mut events).await;
    assert_eq!(missing["ok"], false);
    actor.runtime_store.upsert_workspace_tab(terminal_tab("tab-s1", "workspace")).await.unwrap();
    let preflight = request(&mut actor, 1, 2, "terminal.externalAttach.inspect", target.clone(), &mut receiver, &mut events).await;
    assert_eq!(preflight["ok"], true);
    assert_eq!(preflight["payload"]["handle"], "s1");
    assert_eq!(preflight["payload"]["workspaceId"], "workspace");
    assert_eq!(preflight["payload"]["tabId"], "tab-s1");
    assert_eq!(preflight["payload"].as_object().unwrap().len(), 5);
    target["expectedPtyInstance"] = preflight["payload"]["ptyInstance"].clone();
    assert!(target["expectedPtyInstance"].is_string());
    assert!(actor.sessions["s1"].clients.is_empty());
    assert_eq!(actor.sessions.len(), 1);
    let read = request(&mut actor, 1, 3, "terminal.externalAttach.read", target.clone(), &mut receiver, &mut events).await;
    assert_eq!(read["ok"], true);
    assert_eq!(read["payload"]["text"], "original output");
    let mut viewport = target.clone();
    viewport["cols"] = json!(100);
    viewport["rows"] = json!(30);
    let resize = request(&mut actor, 1, 4, "terminal.externalAttach.resize", viewport.clone(), &mut receiver, &mut events).await;
    assert_eq!(resize["ok"], true);
    assert_eq!(actor.sessions["s1"].current_dims, (100, 30));
    let mut invalid = viewport.clone();
    invalid["cols"] = json!(65_636);
    assert_eq!(request(&mut actor, 1, 5, "terminal.externalAttach.resize", invalid, &mut receiver, &mut events).await["ok"], false);
    assert_eq!(actor.sessions["s1"].current_dims, (100, 30));
    for (index, verb) in ["terminal.externalAttach.inspect", "terminal.externalAttach.read",
        "terminal.externalAttach.resize", "terminal.externalAttach.write"].iter().enumerate() {
        let denied = request(&mut actor, 2, 10 + index as i64, verb, target.clone(), &mut mobile_receiver, &mut events).await;
        assert_eq!(denied["ok"], false, "{verb} must be local-only");
    }
    let mut no_guard = target.clone();
    no_guard.as_object_mut().unwrap().remove("expectedPtyInstance");
    assert_eq!(request(&mut actor, 1, 20, "terminal.externalAttach.read", no_guard, &mut receiver, &mut events).await["ok"], false);
    let mut wrong_workspace = target.clone();
    wrong_workspace["expectedWorkspaceId"] = json!("other");
    assert_eq!(request(&mut actor, 1, 21, "terminal.externalAttach.inspect", wrong_workspace, &mut receiver, &mut events).await["ok"], false);
    let mut input = target.clone();
    input["dataBase64"] = json!("YWJj");
    input["bracketedPaste"] = json!(true);
    assert_eq!(request(&mut actor, 1, 22, "terminal.externalAttach.write", input.clone(), &mut receiver, &mut events).await["ok"], false);
    // A transfer fence revokes every external operation, not just launch.
    actor.sessions.get_mut("s1").unwrap().moved_workspace_fence.insert("workspace".into());
    assert_eq!(request(&mut actor, 1, 23, "terminal.externalAttach.read", target.clone(), &mut receiver, &mut events).await["ok"], false);
    // Same opaque handle, workspace and tab, but a different PTY instance.
    let mut replacement = Session::driver_test_stub("s1", 80, 24);
    replacement.append_output(b"new private output");
    actor.sessions.insert("s1".into(), replacement);
    input["bracketedPaste"] = json!(false);
    for (index, (verb, payload)) in [("terminal.externalAttach.inspect", target.clone()),
        ("terminal.externalAttach.read", target), ("terminal.externalAttach.resize", viewport),
        ("terminal.externalAttach.write", input)].into_iter().enumerate() {
        let denied = request(&mut actor, 1, 30 + index as i64, verb, payload, &mut receiver, &mut events).await;
        assert_eq!(denied["ok"], false, "{verb} must reject a recycled PTY");
        assert!(!denied.to_string().contains("new private output"));
    }
    assert_eq!(actor.sessions["s1"].current_dims, (80, 24));
    assert_eq!(actor.sessions.len(), 1);
}

#[tokio::test]
async fn create_or_attach_rejects_stale_owner_then_reuses_original_live_pty() {
    let dir = tempfile::tempdir().unwrap();
    let (handle_one, mut receiver_one) = ClientHandle::test_channels();
    let (handle_two, mut receiver_two) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.append_output(b"abc");
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle_one)), (2, local_client(handle_two))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    // The Host must reject stale Workspace/Tab identity after a move.
    // The old behavior of attaching by Session alone could reconnect from
    // the now-incorrect source project and bypass the transfer receipt.
    let response = request(
        &mut actor,
        1,
        1,
        "createOrAttach",
        json!({
            "sessionId": "s1",
            "workspaceId": "other-workspace",
            "tabId": "other-tab",
            "workingDirectory": "/elsewhere",
        }),
        &mut receiver_one,
        &mut inbox_receiver,
    )
    .await;

    assert_eq!(response["ok"], false);
    assert!(actor.sessions["s1"].clients.is_empty());

    // The actual current owner may still attach without starting a new
    // process or discarding the original output buffer.
    let response = request(
        &mut actor,
        1,
        3,
        "createOrAttach",
        json!({
            "sessionId": "s1",
            "workspaceId": "workspace",
            "tabId": "tab-s1",
            "workingDirectory": ".",
        }),
        &mut receiver_one,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["ok"], true);
    let payload = &response["payload"];
    assert_eq!(payload["sessionId"], "s1");
    assert_eq!(payload["created"], false);
    assert_eq!(payload["running"], true);
    assert_eq!(payload["driver"]["kind"], "idle");
    assert_eq!(payload["snapshotCols"], 120);
    assert_eq!(payload["snapshotRows"], 40);
    assert_eq!(decode_bytes(payload.get("snapshotBase64")).unwrap(), b"abc");
    let session = &actor.sessions["s1"];
    assert_eq!(session.workspace_id, "workspace");
    assert_eq!(session.tab_id, "tab-s1");
    assert!(session.clients.contains(&1));
    // The attach seats the delivery cursor at the stream end.
    assert_eq!(session.delivered_output_cursor(1), Some(3));

    // A second attach replays to the same live PTY instead of respawning it.
    let instance_id = actor.sessions["s1"].instance_id();
    let response = request(
        &mut actor,
        2,
        2,
        "createOrAttach",
        json!({
            "sessionId": "s1",
            "workspaceId": "workspace",
            "tabId": "tab-s1",
            "workingDirectory": ".",
        }),
        &mut receiver_two,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["payload"]["created"], false);
    let session = &actor.sessions["s1"];
    assert_eq!(session.instance_id(), instance_id);
    assert!(session.clients.contains(&1) && session.clients.contains(&2));
}

#[tokio::test]
async fn mobile_snapshot_prefix_attach_preserves_existing_process_and_named_view() {
    use alera_core::runtime::{Project, ProjectKind, Workspace};
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.append_output(b"original");
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, mobile_client(handle, "phone"))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    let now = Utc::now();
    actor
        .runtime_store
        .upsert_project(Project {
            id: "project-a".into(),
            name: "Project".into(),
            repo_path: dir.path().to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::Folder,
        })
        .await
        .unwrap();
    let workspace: Workspace = serde_json::from_value(json!({
        "id":"workspace","projectId":"project-a",
        "instanceId":"instance-a","hostId":"local",
        "name":"Workspace","path":dir.path().to_string_lossy(),
        "createdAt":now,"updatedAt":now,"kind":"main","status":"active",
        "reusesExistingBranch":false
    }))
    .unwrap();
    actor
        .runtime_store
        .upsert_workspace(workspace)
        .await
        .unwrap();
    actor
        .runtime_store
        .upsert_workspace_tab(terminal_tab("tab-s1", "workspace"))
        .await
        .unwrap();
    let instance = actor.sessions["s1"].instance_id();
    let first = actor
        .attach_mobile_terminal(
            1,
            &json!({
                "tabId":"tab-s1", "viewLeaseId":"phone-view"
            }),
        )
        .await
        .unwrap();
    assert_eq!(
        decode_bytes(first["attachment"].get("snapshotBase64")).unwrap(),
        b"original"
    );
    actor.sessions.get_mut("s1").unwrap().append_output(b" new");
    let proof = json!({
        "sessionId":"s1", "bytes":8, "cols":120, "rows":40,
        "sha256":hex::encode(Sha256::digest(b"original"))
    });
    let reused = actor
        .attach_mobile_terminal(
            1,
            &json!({
                "tabId":"tab-s1", "viewLeaseId":"phone-view", "snapshotPrefix":proof
            }),
        )
        .await
        .unwrap();
    let attachment = &reused["attachment"];
    assert_eq!(attachment["created"], false);
    assert_eq!(attachment["delta"], false);
    assert_eq!(attachment["snapshotReusedBytes"], 8);
    assert_eq!(
        decode_bytes(attachment.get("snapshotBase64")).unwrap(),
        b" new"
    );
    assert_eq!(actor.sessions["s1"].instance_id(), instance);
    assert!(actor.sessions["s1"].has_view_lease(1, "phone-view"));
    assert_eq!(actor.sessions.len(), 1);
}

#[tokio::test]
async fn observe_existing_terminal_never_mints_a_pty_and_checks_owner_before_subscribing() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.append_output(b"hello");
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    let original_instance = actor.sessions["s1"].instance_id();

    let missing = actor
        .observe_existing_terminal(
            1,
            &json!({
                "sessionId": "not-here",
                "workspaceId": "workspace",
                "tabId": "tab-new",
                "viewLeaseId": "native-window-1",
            }),
        )
        .await;
    assert!(
        missing.is_err(),
        "missing PTY cannot be reminted by a subscription"
    );
    assert_eq!(actor.sessions.len(), 1);
    assert!(actor.sessions["s1"].clients.is_empty());

    let moved = actor
        .observe_existing_terminal(
            1,
            &json!({
                "sessionId": "s1",
                "workspaceId": "other-project",
                "tabId": "tab-s1",
                "viewLeaseId": "native-window-1",
            }),
        )
        .await;
    assert!(moved.is_err(), "stale worktree must not attach");
    assert!(actor.sessions["s1"].clients.is_empty());

    let unscoped = actor
        .observe_existing_terminal(
            1,
            &json!({
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-s1",
            }),
        )
        .await;
    assert!(
        unscoped.is_err(),
        "Native observation requires per-window lease"
    );

    let observed = actor
        .observe_existing_terminal(
            1,
            &json!({
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-s1",
                "viewLeaseId": "native-window-1",
            }),
        )
        .await
        .expect("live session can be observed");
    assert_eq!(observed["created"], false);
    assert_eq!(observed["running"], true);
    assert_eq!(
        decode_bytes(observed.get("snapshotBase64")).unwrap(),
        b"hello"
    );
    assert_eq!(actor.sessions["s1"].instance_id(), original_instance);
    assert!(actor.sessions["s1"].has_view_lease(1, "native-window-1"));
}

#[tokio::test]
async fn native_observe_recovery_refuses_absent_worker_even_if_tab_and_launch_are_valid() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::new(),
    )
    .await;
    let mut stored = terminal_tab("tab-recover", "workspace");
    stored.payload["terminalSessionId"] = json!("s-recover");
    actor
        .runtime_store
        .upsert_workspace_tab(stored)
        .await
        .unwrap();
    let attempted = actor
        .observe_existing_terminal(
            1,
            &json!({
                "sessionId": "s-recover",
                "workspaceId": "workspace",
                "tabId": "tab-recover",
                "viewLeaseId": "native-recover-no-spawn",
                "workingDirectory": ".",
                "launch": {"shell": "cmd.exe", "arguments": ["/c", "echo SHOULD_NOT_SPAWN"]},
            }),
        )
        .await;
    assert!(
        attempted.is_err(),
        "a registered tab alone is not a live Worker"
    );
    assert!(
        actor.sessions.is_empty(),
        "Native observation may never mint a PTY"
    );
}

#[tokio::test]
async fn observe_existing_terminal_resumes_delta_on_same_output_lane() {
    let dir = tempfile::tempdir().unwrap();
    let (control_tx, _control_rx) = tokio::sync::mpsc::unbounded_channel();
    let (terminal_tx, mut terminal_rx) = tokio::sync::mpsc::channel(8);
    let handle = ClientHandle::new(control_tx, terminal_tx);
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.append_output(b"hello world");
    let mut actor = test_actor(
        &dir,
        HashMap::from([(7, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;

    let reply = actor
        .observe_existing_terminal(
            7,
            &json!({
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-s1",
                "viewLeaseId": "native-window-7",
                "resumeCursor": 5,
            }),
        )
        .await
        .expect("resumable session");
    assert_eq!(reply["delta"], true);
    assert_eq!(reply["resumed"], true);
    assert_eq!(reply["outputCursor"], 11);
    assert_eq!(reply.get("snapshotBase64"), None);
    assert!(matches!(
        terminal_rx.recv().await.expect("delta output"),
        ClientFrame::SequencedTerminal { frame, .. }
            if matches!(*frame, ClientFrame::Output { ref data, .. } if data.as_ref() == b" world")
    ));
}

#[tokio::test]
async fn observed_native_write_requires_original_view_lease_and_live_triple_identity() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".to_owned(), Session::driver_test_stub("s1", 80, 24))]),
    )
    .await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    actor
        .observe_existing_terminal(
            1,
            &json!({
                "sessionId": "s1", "workspaceId": "workspace", "tabId": "tab-s1",
                "viewLeaseId": "native-window-1"
            }),
        )
        .await
        .unwrap();

    for (owner_workspace, lease) in [
        ("other-project", "native-window-1"),
        ("workspace", "stolen-window-lease"),
    ] {
        let reply = request(
            &mut actor,
            1,
            4,
            "terminal.writeObserved",
            json!({
                "sessionId": "s1", "workspaceId": owner_workspace,
                "tabId": "tab-s1", "viewLeaseId": lease,
                "dataBase64": "aGk="
            }),
            &mut receiver,
            &mut inbox_receiver,
        )
        .await;
        assert_eq!(reply["ok"], false);
        assert!(
            reply["error"]
                .as_str()
                .unwrap_or_default()
                .contains("observed"),
            "{reply}"
        );
    }
    // The correct live triple and lease pass the authorization boundary and
    // reach the stub writer, which deliberately has no PTY behind it.
    let reply = request(
        &mut actor,
        1,
        5,
        "terminal.writeObserved",
        json!({
            "sessionId": "s1", "workspaceId": "workspace",
            "tabId": "tab-s1", "viewLeaseId": "native-window-1",
            "dataBase64": "aGk="
        }),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], "terminal input writer is unavailable");
}

#[tokio::test]
async fn native_app_observation_prevents_automation_owned_terminal_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.workspace_id = "workspace".into();
    session.tab_id = "tab-native-takeover".into();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, super::ClientState::local(handle, true))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    seed_automation_owned_tab(&actor, "tab-native-takeover", "run-native").await;
    assert!(
        !actor
            .runtime_store
            .find_automation_run("run-native")
            .await
            .unwrap()
            .unwrap()
            .taken_over
    );

    actor
        .observe_existing_terminal(
            1,
            &json!({
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-native-takeover",
                "viewLeaseId": "native-window-1",
            }),
        )
        .await
        .unwrap();
    assert!(
        actor
            .runtime_store
            .find_automation_run("run-native")
            .await
            .unwrap()
            .unwrap()
            .taken_over,
        "Native App opening a running automation-owned terminal must prevent cleanup"
    );
}

#[tokio::test]
async fn desktop_app_attach_marks_an_automation_owned_tab_run_taken_over() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.workspace_id = "workspace".into();
    session.tab_id = "tab-takeover".into();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, super::ClientState::local(handle, true))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    seed_automation_owned_tab(&actor, "tab-takeover", "run-takeover").await;

    actor
        .create_or_attach(
            1,
            &json!({
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-takeover",
                "workingDirectory": ".",
            }),
        )
        .await
        .unwrap();

    assert!(
        actor
            .runtime_store
            .find_automation_run("run-takeover")
            .await
            .unwrap()
            .unwrap()
            .taken_over
    );
}

#[tokio::test]
async fn local_cli_attach_does_not_mark_an_automation_owned_tab_run_taken_over() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.workspace_id = "workspace".into();
    session.tab_id = "tab-cli".into();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    seed_automation_owned_tab(&actor, "tab-cli", "run-cli").await;

    actor
        .create_or_attach(
            1,
            &json!({
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-cli",
                "workingDirectory": ".",
            }),
        )
        .await
        .unwrap();

    assert!(
        !actor
            .runtime_store
            .find_automation_run("run-cli")
            .await
            .unwrap()
            .unwrap()
            .taken_over
    );
}

#[tokio::test]
async fn create_or_attach_resumes_retained_state_from_an_absolute_output_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let (control_tx, _control_rx) = tokio::sync::mpsc::unbounded_channel();
    let (terminal_tx, mut terminal_rx) = tokio::sync::mpsc::channel(8);
    let handle = ClientHandle::new(control_tx, terminal_tx);
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.append_output(b"hello world");
    let mut actor = test_actor(
        &dir,
        HashMap::from([(2, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;

    let payload = actor
        .create_or_attach(
            2,
            &json!({
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-s1",
                "workingDirectory": ".",
                "resumeCursor": 5,
            }),
        )
        .await
        .unwrap();

    assert_eq!(payload["delta"], true);
    assert_eq!(payload["resumed"], true);
    assert_eq!(payload["outputCursor"], 11);
    assert_eq!(payload.get("snapshotBase64"), None);
    let frame = terminal_rx.recv().await.expect("resume delta");
    assert!(matches!(
        frame,
        ClientFrame::SequencedTerminal { frame, .. }
            if matches!(*frame, ClientFrame::Output { ref data, .. } if data.as_ref() == b" world")
    ));
    assert_eq!(actor.sessions["s1"].delivered_output_cursor(2), Some(11));
}

#[tokio::test]
async fn create_or_attach_falls_back_to_full_snapshot_for_a_stale_retained_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.set_max_bytes(4);
    session.append_output(b"abcdefgh");
    let mut actor = test_actor(
        &dir,
        HashMap::from([(2, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;

    let payload = actor
        .create_or_attach(
            2,
            &json!({
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-s1",
                "workingDirectory": ".",
                "resumeCursor": 0,
            }),
        )
        .await
        .unwrap();

    assert_eq!(payload["delta"], false);
    assert_eq!(payload["outputCursor"], 8);
    assert_eq!(
        decode_bytes(payload.get("snapshotBase64")).unwrap(),
        b"efgh"
    );
    assert_eq!(actor.sessions["s1"].delivered_output_cursor(2), Some(8));
}

#[tokio::test]
async fn terminal_restart_fails_closed_when_metadata_disagrees_with_the_live_session() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.attach(1);
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    let instance_id = actor.sessions["s1"].instance_id();

    let response = request(
        &mut actor,
        1,
        1,
        "terminal.restart",
        json!({
            "sessionId": "s1",
            "workspaceId": "other-workspace",
            "tabId": "tab-s1",
            "workingDirectory": ".",
            "launch": {"shell": "/bin/sh"},
        }),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;

    assert_eq!(response["ok"], false);
    assert_eq!(
        response["error"].as_str().unwrap(),
        // A stale Workspace claim is now rejected at the earlier identity
        // boundary, before an attempted restart could destroy the original
        // PTY. The more specific error is the intended safety behavior.
        "Terminal moved to a different workspace. Refresh before attaching."
    );
    // The failed restart must not have touched the live session.
    let session = &actor.sessions["s1"];
    assert!(session.running());
    assert_eq!(session.instance_id(), instance_id);
    assert!(session.clients.contains(&1));
}

#[tokio::test]
async fn closed_pi_terminal_keeps_native_id_and_refuses_shell_fallback_on_reopen() {
    use super::agent_title_state::{self, AgentTitleState};
    use crate::agent_status::AgentHookEvent;
    use alera_core::runtime::{Project, ProjectKind, Workspace};

    const ID: &str = "550e8400-e29b-41d4-a716-446655440081";
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".into(), Session::driver_test_stub("s1", 80, 24))]),
    ).await;
    let now = Utc::now();
    actor.runtime_store.upsert_project(Project {
        id: "project-a".into(), name: "Local fixture".into(),
        repo_path: dir.path().to_string_lossy().into_owned(),
        created_at: now, updated_at: now, kind: ProjectKind::Folder,
    }).await.unwrap();
    let workspace: Workspace = serde_json::from_value(json!({
        "id":"workspace","projectId":"project-a","instanceId":"instance-a","hostId":"local",
        "name":"Workspace","path":dir.path().to_string_lossy(),
        "createdAt":now,"updatedAt":now,"kind":"main","status":"active",
        "reusesExistingBranch":false
    })).unwrap();
    actor.runtime_store.upsert_workspace(workspace).await.unwrap();
    let mut tab = terminal_tab("tab-s1", "workspace");
    tab.payload["agentType"] = json!("pi");
    tab.payload["spawnOnCreate"] = json!(true);
    tab.payload["initialManagedAgentLaunch"] = json!({
        "executable": "pi", "arguments": ["--session-dir", dir.path().join("missing")]
    });
    tab.payload["initialPrompt"] = json!("Old prompt must not be sent");
    agent_title_state::initialize(&mut tab, "");
    actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();
    for name in ["session_start", "session_shutdown"] {
        actor.handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "s1".into(), workspace_id: "workspace".into(),
            tab_id: "tab-s1".into(), agent_type: "pi".into(),
            event_name: Some(name.into()), payload: json!({"sessionId":ID}),
        }).await;
    }
    actor.handle_session_exit("s1".into(), 0).await;
    let saved = actor.runtime_store.find_workspace_tab("tab-s1").await.unwrap().unwrap();
    let state = AgentTitleState::read(&saved).unwrap();
    assert_eq!(state.native_id.as_deref(), Some(ID));
    assert!(state.closed);
    assert!(!actor.sessions["s1"].running());
    let request = json!({
        "sessionId":"s1","workspaceId":"workspace","tabId":"tab-s1",
        "workingDirectory":dir.path(),
    });
    // Both desktop handlers must try the saved Pi checkpoint before asking
    // the caller for a generic fallback shell.
    let attach = actor.create_or_attach(1, &request).await.unwrap_err();
    assert!(attach.wire_message().contains("Pi saved session could not be verified"));
    let restart = actor.restart_terminal(1, &request).await.unwrap_err();
    assert!(restart.wire_message().contains("Pi saved session could not be verified"));
    assert!(!actor.sessions["s1"].running());

    drop(actor);
    let mut cold_host = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    cold_host.restore_terminals_at_startup().await;
    assert!(cold_host.sessions.is_empty());
    let after = cold_host.runtime_store.find_workspace_tab("tab-s1").await.unwrap().unwrap();
    assert_eq!(AgentTitleState::read(&after).unwrap().native_id.as_deref(), Some(ID));
    assert_eq!(after.payload["initialPrompt"], saved.payload["initialPrompt"]);
}

#[tokio::test]
async fn closed_agy_and_grok_use_exact_saved_recovery_without_starting_fallback_terminals() {
    use super::agent_title_state::AgentTitleState;
    use alera_core::runtime::{Project, ProjectKind, Workspace};

    const ID: &str = "550e8400-e29b-41d4-a716-446655440081";
    for agent in ["agy", "grok"] {
        let dir = tempfile::tempdir().unwrap();
        let (handle, _receiver) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(handle))]),
            HashMap::from([("s1".into(), Session::driver_test_stub("s1", 80, 24))]),
        ).await;
        let now = Utc::now();
        actor.runtime_store.upsert_project(Project {
            id:"project-a".into(), name:"Local fixture".into(),
            repo_path: dir.path().to_string_lossy().into_owned(),
            created_at: now, updated_at: now, kind: ProjectKind::Folder,
        }).await.unwrap();
        let workspace: Workspace = serde_json::from_value(json!({
            "id":"workspace","projectId":"project-a","instanceId":"instance-a","hostId":"local",
            "name":"Workspace","path":dir.path().to_string_lossy(),
            "createdAt":now,"updatedAt":now,"kind":"main","status":"active",
            "reusesExistingBranch":false
        })).unwrap();
        actor.runtime_store.upsert_workspace(workspace).await.unwrap();
        let mut tab = terminal_tab("tab-s1", "workspace");
        tab.payload["agentType"] = json!(agent);
        tab.payload["spawnOnCreate"] = json!(true);
        tab.payload["initialManagedAgentLaunch"] = json!({"executable":agent,"arguments":[]});
        tab.payload["initialPrompt"] = json!("Older bootstrap must never be replayed");
        let mut state = AgentTitleState::new(true);
        assert!(state.observe(agent, Some(ID), "", 0));
        state.closed = true;
        state.write(&mut tab);
        actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();

        let request = json!({
            "sessionId":"s1","workspaceId":"workspace","tabId":"tab-s1",
            "workingDirectory":dir.path(),
        });
        let instance = actor.sessions["s1"].instance_id();
        actor.create_or_attach(1, &request).await.unwrap();
        assert_eq!(actor.sessions["s1"].instance_id(), instance);
        assert!(actor.sessions["s1"].running());

        actor.handle_session_exit("s1".into(), 0).await;
        let saved = actor.runtime_store.find_workspace_tab("tab-s1").await.unwrap().unwrap();
        assert!(!actor.sessions["s1"].running());
        let attach = actor.create_or_attach(1, &request).await.unwrap_err();
        assert!(attach.wire_message().contains("saved session could not be verified"), "{agent}: {attach:?}");
        let restart = actor.restart_terminal(1, &request).await.unwrap_err();
        assert!(restart.wire_message().contains("saved session could not be verified"), "{agent}: {restart:?}");
        assert!(!actor.sessions["s1"].running());

        drop(actor);
        let mut cold_host = test_actor(&dir, HashMap::new(), HashMap::new()).await;
        cold_host.restore_terminals_at_startup().await;
        assert!(cold_host.sessions.is_empty());
        let after = cold_host.runtime_store.find_workspace_tab("tab-s1").await.unwrap().unwrap();
        assert_eq!(AgentTitleState::read(&after).unwrap().native_id.as_deref(), Some(ID));
        assert_eq!(after.payload["initialPrompt"], saved.payload["initialPrompt"]);
    }
}

#[tokio::test]
async fn write_reports_missing_exited_and_writerless_sessions_and_empty_writes_noop() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".to_string(), Session::driver_test_stub("s1", 80, 24))]),
    )
    .await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    // A handle that is not in the live sessions map fails `require_session`.
    let response = request(
        &mut actor,
        1,
        1,
        "write",
        json!({"sessionId": "ghost", "dataBase64": "aGk="}),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["ok"], false);
    assert_eq!(
        response["error"].as_str().unwrap(),
        "Terminal session is not attached: ghost"
    );

    // An empty write without deferredEnter is an immediate no-op ok that
    // never reaches the writer queue.
    let response = request(
        &mut actor,
        1,
        2,
        "write",
        json!({"sessionId": "s1", "dataBase64": ""}),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["ok"], true);
    assert_eq!(response["payload"], json!({}));

    // Global dashboard write must match BOTH current Host identities.
    // A missing owner, stale tab or moved workspace is rejected before PTY I/O.
    for (id, payload) in [
        (
            11,
            json!({"sessionId": "s1", "dataBase64": "aGk=",
                    "expectedWorkspaceId": "workspace"}),
        ),
        (
            12,
            json!({"sessionId": "s1", "dataBase64": "aGk=",
                    "expectedWorkspaceId": "other", "expectedTabId": "tab-s1"}),
        ),
        (
            13,
            json!({"sessionId": "s1", "dataBase64": "aGk=",
                    "expectedWorkspaceId": "workspace", "expectedTabId": "tab-other"}),
        ),
    ] {
        let response = request(
            &mut actor,
            1,
            id,
            "agent.writeVerified",
            payload,
            &mut receiver,
            &mut inbox_receiver,
        )
        .await;
        assert_eq!(response["ok"], false);
        assert!(response["error"]
            .as_str()
            .unwrap()
            .contains("Guarded terminal write"));
    }
    let response = request(
        &mut actor,
        1,
        14,
        "agent.writeVerified",
        json!({"sessionId": "s1", "dataBase64": "aGk=",
               "expectedWorkspaceId": "workspace", "expectedTabId": "tab-s1"}),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    // Matching identity gets through to the normal (writerless) PTY rejection.
    assert_eq!(response["error"], "terminal input writer is unavailable");

    // The stub is running but has no PTY writer, matching the post-exit drain
    // window on Windows: the write fails instead of parking.
    let response = request(
        &mut actor,
        1,
        3,
        "write",
        json!({"sessionId": "s1", "dataBase64": "aGk="}),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["ok"], false);
    assert_eq!(
        response["error"].as_str().unwrap(),
        "terminal input writer is unavailable"
    );

    // After exit the session stays in the map but rejects input.
    actor.sessions.get_mut("s1").unwrap().handle_exit(0);
    let response = request(
        &mut actor,
        1,
        4,
        "write",
        json!({"sessionId": "s1", "dataBase64": "aGk="}),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["ok"], false);
    assert_eq!(
        response["error"].as_str().unwrap(),
        "Terminal session is not running."
    );
}

#[tokio::test]
async fn global_agent_lifecycle_rejects_wrong_owner_plain_terminal_and_moved_pty() {
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".to_string(), Session::driver_test_stub("s1", 120, 40))]),
    )
    .await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    let expected = json!({
        "sessionId": "s1", "expectedWorkspaceId": "workspace", "expectedTabId": "tab-s1"
    });

    // A plain Terminal must never be reclassified as an Agent by the UI.
    for verb in ["agent.interruptVerified", "agent.terminateVerified"] {
        let response = request(
            &mut actor,
            1,
            if verb.contains("interrupt") { 11 } else { 12 },
            verb,
            expected.clone(),
            &mut receiver,
            &mut inbox_receiver,
        )
        .await;
        assert_eq!(response["ok"], false);
        assert!(response["error"]
            .as_str()
            .unwrap()
            .contains("Agent Hook identity"));
        assert!(actor.sessions.contains_key("s1"));
    }
    actor
        .agent_presence
        .update("s1", "codex".into(), AgentPresenceState::Working);
    for (id, payload) in [
        (
            13,
            json!({"sessionId":"s1", "expectedWorkspaceId":"workspace"}),
        ),
        (
            14,
            json!({"sessionId":"s1", "expectedWorkspaceId":"other", "expectedTabId":"tab-s1"}),
        ),
        (
            15,
            json!({"sessionId":"s1", "expectedWorkspaceId":"workspace", "expectedTabId":"recycled-tab"}),
        ),
    ] {
        let response = request(
            &mut actor,
            1,
            id,
            "agent.terminateVerified",
            payload,
            &mut receiver,
            &mut inbox_receiver,
        )
        .await;
        assert_eq!(response["ok"], false);
        assert!(response["error"]
            .as_str()
            .unwrap()
            .contains("Global Agent control"));
        assert!(actor.sessions.contains_key("s1"));
    }
    // Correct Agent identity reaches PTY write (this test stub has no writer).
    let response = request(
        &mut actor,
        1,
        16,
        "agent.interruptVerified",
        expected.clone(),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["ok"], false);
    assert_eq!(response["error"], "terminal input writer is unavailable");
    assert!(actor.sessions.contains_key("s1"));

    // Moved/ABA Tab must be controlled only from its original view lease.
    actor
        .sessions
        .get_mut("s1")
        .unwrap()
        .moved_workspace_fence
        .insert("workspace".into());
    for (id, verb) in [
        (17, "agent.interruptVerified"),
        (18, "agent.terminateVerified"),
    ] {
        let response = request(
            &mut actor,
            1,
            id,
            verb,
            expected.clone(),
            &mut receiver,
            &mut inbox_receiver,
        )
        .await;
        assert_eq!(response["ok"], false);
        assert!(response["error"]
            .as_str()
            .unwrap()
            .contains("Transferred Agent"));
        assert!(actor.sessions.contains_key("s1"));
    }
}

#[tokio::test]
async fn global_agent_terminate_refuses_other_viewers_then_removes_only_exact_session() {
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 80, 24);
    session.clients.insert(2);
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    actor
        .runtime_store
        .upsert_workspace_tab(terminal_tab("tab-s1", "workspace"))
        .await
        .unwrap();
    actor
        .agent_presence
        .update("s1", "claude".into(), AgentPresenceState::Working);
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    let expected = json!({
        "sessionId": "s1", "expectedWorkspaceId": "workspace", "expectedTabId": "tab-s1"
    });

    let refused = request(
        &mut actor,
        1,
        21,
        "agent.terminateVerified",
        expected.clone(),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(refused["ok"], false);
    assert!(refused["error"]
        .as_str()
        .unwrap()
        .contains("another window/device"));
    assert!(actor.sessions.contains_key("s1"));
    assert!(actor
        .runtime_store
        .find_workspace_tab("tab-s1")
        .await
        .unwrap()
        .is_some());

    actor.sessions.get_mut("s1").unwrap().clients.remove(&2);
    let stopped = request(
        &mut actor,
        1,
        22,
        "agent.terminateVerified",
        expected,
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(stopped["ok"], true, "{stopped}");
    assert!(!actor.sessions.contains_key("s1"));
    assert!(actor
        .runtime_store
        .find_workspace_tab("tab-s1")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn detach_keeps_the_session_and_terminate_deletes_tab_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.attach(1);
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    actor
        .runtime_store
        .upsert_workspace_tab(terminal_tab("tab-s1", "workspace"))
        .await
        .unwrap();
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    // detach checkpoints the session and drops the client's cursor, but the
    // PTY stays alive in the sessions map.
    let response = request(
        &mut actor,
        1,
        1,
        "detach",
        json!({"sessionId": "s1"}),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["ok"], true);
    let session = &actor.sessions["s1"];
    assert!(session.running());
    assert!(session.clients.is_empty());
    assert_eq!(session.delivered_output_cursor(1), None);
    let checkpoint = actor.history.read("s1", usize::MAX).await.unwrap().unwrap();
    assert!(checkpoint.running);

    // terminate removes the tab row, the live session, and the persisted
    // history before the reply goes out.
    let response = request(
        &mut actor,
        1,
        2,
        "terminate",
        json!({"sessionId": "s1"}),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["ok"], true);
    assert!(!actor.sessions.contains_key("s1"));
    assert!(actor
        .runtime_store
        .find_workspace_tab("tab-s1")
        .await
        .unwrap()
        .is_none());
    assert!(
        actor
            .history
            .read("s1", usize::MAX)
            .await
            .unwrap()
            .is_none(),
        "explicit termination deletes the session's history"
    );

    // A retry reports the same typed not-attached error as a handle that
    // never existed.
    let response = request(
        &mut actor,
        1,
        3,
        "terminate",
        json!({"sessionId": "s1"}),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(response["ok"], false);
    assert_eq!(
        response["error"].as_str().unwrap(),
        "Terminal session is not attached: s1"
    );
}

#[tokio::test]
async fn terminate_replays_a_client_mutation_receipt_after_teardown() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.attach(1);
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    actor
        .runtime_store
        .upsert_workspace_tab(terminal_tab("tab-s1", "workspace"))
        .await
        .unwrap();
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    let payload = json!({
        "sessionId": "s1",
        "clientMutationId": "terminate-1",
    });
    let first = request(
        &mut actor,
        1,
        10,
        "terminate",
        payload.clone(),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(first["payload"], json!({}));
    assert!(!actor.sessions.contains_key("s1"));
    let receipt_state: String = sqlx::query_scalar(
        "SELECT state FROM terminalHostIdempotencyReceipts
         WHERE operation = 'terminal.terminate'
           AND callerScope = 'local:cli' AND clientMutationId = 'terminate-1'",
    )
    .fetch_one(actor.runtime_store.pool())
    .await
    .unwrap();
    assert_eq!(receipt_state, "settled");

    let retry = request(
        &mut actor,
        1,
        11,
        "terminate",
        payload,
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(retry["ok"], true, "{retry}");
    assert_eq!(retry["payload"], first["payload"]);

    let conflict = request(
        &mut actor,
        1,
        12,
        "terminate",
        json!({
            "sessionId": "different-session",
            "clientMutationId": "terminate-1",
        }),
        &mut receiver,
        &mut inbox_receiver,
    )
    .await;
    assert_eq!(conflict["ok"], false, "{conflict}");
    assert!(
        conflict["error"]
            .as_str()
            .is_some_and(|error| error.contains("different terminal.terminate payload")),
        "{conflict}"
    );
    assert!(conflict.get("errorCode").is_none(), "{conflict}");
}

#[tokio::test]
async fn disconnect_detaches_without_killing_the_pty_and_idle_shutdown_preserves_history() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.attach(2);
    let mut actor = test_actor(
        &dir,
        HashMap::from([(2, mobile_client(handle, "phone-1"))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    actor.claim_mobile_driver(2, "s1", Some((48, 22)));

    actor.dispose_client(2).await;

    // Disconnect detaches the client everywhere but leaves the PTY alone.
    let session = &actor.sessions["s1"];
    assert!(session.running());
    assert!(session.clients.is_empty());
    assert_eq!(session.delivered_output_cursor(2), None);
    // The mobile seat was released and the desktop dims restored.
    assert_eq!(session.driver, SessionDriver::Idle);
    assert_eq!(session.current_dims, (120, 40));
    assert!(!actor.disposed);

    // A shutdown tick from a superseded generation is ignored.
    let generation = actor.shutdown_gen;
    actor.handle_shutdown_tick(generation.wrapping_sub(1)).await;
    assert!(!actor.disposed);
    assert!(actor.sessions.contains_key("s1"));

    // The current generation's tick disposes the host: sessions terminate
    // with history preserved so the next host start can restore them.
    actor.handle_shutdown_tick(generation).await;
    assert!(actor.disposed);
    assert!(actor.sessions.is_empty());
    let checkpoint = actor.history.read("s1", usize::MAX).await.unwrap().unwrap();
    assert!(!checkpoint.running);
    assert!(checkpoint.ended_at.is_some());
}

#[tokio::test]
async fn mobile_pin_preserves_other_payload_and_refuses_stale_identity() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, mobile_client(handle, "phone"))]),
        HashMap::new(),
    ).await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    let mut tab = terminal_tab("tab-s1", "workspace");
    tab.payload["preview"] = json!(true);
    tab.payload["custom"] = json!("keep");
    actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();
    let stored = actor.runtime_store.find_workspace_tab("tab-s1").await.unwrap().unwrap();
    let payload = json!({
        "id": stored.id, "workspaceId": stored.workspace_id,
        "expectedUpdatedAt": stored.updated_at, "expectedPinned": false,
        "expectedTerminalSessionId": "s1", "pinned": true
    });
    let response = request(&mut actor, 1, 201, "mobile.tab.pin.cas", payload.clone(),
        &mut receiver, &mut inbox_receiver).await;
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["payload"]["payload"]["pinned"], true);
    let snapshot = actor.workspace_sidebar_snapshot(1).await.unwrap();
    assert_eq!(snapshot["pinnedTerminalTabs"], json!([{
        "workspaceId": "workspace", "tabId": "tab-s1", "sessionId": "s1"
    }]));
    let pinned = actor.runtime_store.find_workspace_tab("tab-s1").await.unwrap().unwrap();
    assert_eq!(pinned.payload["custom"], "keep");
    assert!(pinned.payload.get("preview").is_none());
    let stale = request(&mut actor, 1, 202, "mobile.tab.pin.cas", payload,
        &mut receiver, &mut inbox_receiver).await;
    assert_eq!(stale["ok"], false);
    let mut wrong = json!({
        "id": pinned.id, "workspaceId": pinned.workspace_id,
        "expectedUpdatedAt": pinned.updated_at, "expectedPinned": true,
        "expectedTerminalSessionId": "other", "pinned": false
    });
    let rejected = request(&mut actor, 1, 203, "mobile.tab.pin.cas", wrong.clone(),
        &mut receiver, &mut inbox_receiver).await;
    assert_eq!(rejected["ok"], false);
    wrong["expectedTerminalSessionId"] = json!("s1");
    let unpin = request(&mut actor, 1, 204, "mobile.tab.pin.cas", wrong,
        &mut receiver, &mut inbox_receiver).await;
    assert_eq!(unpin["ok"], true, "{unpin}");
    assert!(actor.runtime_store.find_workspace_tab("tab-s1").await.unwrap().unwrap()
        .payload.get("pinned").is_none());
}

#[tokio::test]
async fn mobile_steer_queues_one_exact_idle_conversation_without_claiming_driver() {
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    use crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes;
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = ClientHandle::test_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    let mut capture = session.capture_test_input();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, mobile_client(handle, "phone"))]),
        HashMap::from([("s1".to_string(), session)]),
    ).await;
    actor.agent_presence.update("s1", "codex".into(), AgentPresenceState::Done);
    let mut presence = actor.agent_presence.get("s1").unwrap().clone();
    presence.conversation_id = Some("activation-1".into());
    actor.agent_presence.update_full("s1", presence.clone());
    let prompt = "Review this\nthen fix it";
    let payload = json!({
        "sessionId": "s1", "expectedWorkspaceId": "workspace", "expectedTabId": "tab-s1",
        "expectedAgentType": "codex", "expectedState": "done",
        "expectedStateStartedAt": presence.state_started_at,
        "expectedConversationId": "activation-1", "prompt": prompt
    });
    for (field, value) in [
        ("expectedWorkspaceId", json!("other")),
        ("expectedTabId", json!("other")),
        ("expectedConversationId", json!("replaced")),
        ("expectedAgentType", json!("claude")),
        ("expectedState", json!("waiting")),
        ("expectedStateStartedAt", json!("2020-01-01T00:00:00Z")),
        ("prompt", json!("\u{001b}[201~")),
        ("prompt", json!("x".repeat(4097))),
    ] {
        let mut invalid = payload.clone();
        invalid[field] = value;
        assert!(actor.queue_mobile_verified_agent_prompt(1, 100, &invalid).is_err(), "{field}");
        assert!(capture().is_none());
    }
    for state in [AgentPresenceState::Working, AgentPresenceState::Waiting, AgentPresenceState::Blocked] {
        let mut active = presence.clone();
        active.state = state;
        actor.agent_presence.update_full("s1", active);
        assert!(actor.queue_mobile_verified_agent_prompt(1, 101, &payload).is_err());
        assert!(capture().is_none());
    }
    actor.agent_presence.update_full("s1", presence.clone());
    assert_eq!(actor.agent_presence_items()[0]["canSteer"], true);
    assert!(actor.queue_mobile_verified_agent_prompt(1, 102, &payload).unwrap());
    assert_eq!(capture().unwrap(), (build_agent_prompt_paste_bytes(prompt), b"\r".to_vec()));
    assert!(matches!(actor.sessions["s1"].driver, SessionDriver::Idle));
    assert_eq!(actor.agent_presence_items()[0]["canSteer"], false);
    assert!(actor.queue_mobile_verified_agent_prompt(1, 103, &payload).is_err());
    assert!(capture().is_none());
    presence.state_started_at += chrono::Duration::seconds(1);
    actor.agent_presence.update_full("s1", presence.clone());
    let mut fresh = payload.clone();
    fresh["expectedStateStartedAt"] = json!(presence.state_started_at);
    actor.sessions.get_mut("s1").unwrap().moved_workspace_fence.insert("workspace".into());
    assert!(actor.queue_mobile_verified_agent_prompt(1, 104, &fresh).is_err());
    assert!(capture().is_none());
    actor.sessions.get_mut("s1").unwrap().moved_workspace_fence.clear();
    assert!(actor.queue_mobile_verified_agent_prompt(1, 105, &fresh).unwrap());
    assert!(capture().is_some());
}

#[tokio::test]
async fn mobile_interrupt_rejects_changed_agent_state_and_transferred_terminal() {
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, mobile_client(handle, "phone"))]),
        HashMap::from([("s1".to_string(), Session::driver_test_stub("s1", 120, 40))]),
    ).await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    actor.agent_presence.update("s1", "codex".into(), AgentPresenceState::Working);
    let revision = actor.agent_presence.get("s1").unwrap().state_started_at;
    let expected = json!({
        "sessionId": "s1", "expectedWorkspaceId": "workspace", "expectedTabId": "tab-s1",
        "expectedAgentType": "codex", "expectedState": "working",
        "expectedStateStartedAt": revision
    });
    for (id, key, wrong) in [
        (211, "expectedAgentType", json!("claude")),
        (212, "expectedState", json!("waiting")),
        (213, "expectedStateStartedAt", json!("2020-01-01T00:00:00Z")),
    ] {
        let mut payload = expected.clone();
        payload[key] = wrong;
        let response = request(&mut actor, 1, id, "mobile.agent.interruptVerified", payload,
            &mut receiver, &mut inbox_receiver).await;
        assert_eq!(response["ok"], false);
        assert!(response["error"].as_str().unwrap().contains("Agent state changed"));
    }
    let response = request(&mut actor, 1, 214, "mobile.agent.interruptVerified", expected.clone(),
        &mut receiver, &mut inbox_receiver).await;
    // A verified, active Agent reaches the stub PTY writer, without terminating.
    assert_eq!(response["ok"], false);
    assert_eq!(response["error"], "terminal input writer is unavailable");
    actor.sessions.get_mut("s1").unwrap().moved_workspace_fence.insert("workspace".into());
    let response = request(&mut actor, 1, 215, "mobile.agent.interruptVerified", expected,
        &mut receiver, &mut inbox_receiver).await;
    assert_eq!(response["ok"], false);
    assert!(response["error"].as_str().unwrap().contains("Transferred Agent"));
    assert!(actor.sessions.contains_key("s1"));
}
