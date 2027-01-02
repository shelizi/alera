//! A request of the lead that waited for the list of another computer still
//! has its files read before it goes on.
use super::super::actor_test_harness::local_client;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{post, room};
use super::super::{ClientHandle, ServerCommand};
use crate::terminal_host::client::ClientFrame;
use crate::terminal_host::peer_access::{PEER_FILES_FEATURE, PEER_LEAD_WORK_FEATURE};
use alera_core::runtime::LocalAleraAccount;
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedReceiver;

const STUDIO: &str = "1a2b-studio";

/// A lead, a computer it may give work to and a chat message with a file.
async fn lead_with_a_file() -> (
    Fixture,
    UnboundedReceiver<ServerCommand>,
    Value,
    tempfile::TempDir,
) {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = room().await;
    let folder = tempfile::Builder::new().prefix("alera").tempdir().unwrap();
    // The default prefix starts with a dot, and a hidden folder counts as secret.
    let path = folder.path().join("notes.txt");
    std::fs::write(&path, "text").unwrap();
    let files = json!({"attachments":[{"path":path}]});
    let written = post(&mut fixture, "Notes", files).await.unwrap();

    let now = Utc::now();
    let account = LocalAleraAccount {
        account_id: "account".into(),
        email: "peer@example.test".into(),
        providers: Vec::new(),
        runtime_id: "laptop".into(),
        cloud_base_url: "http://127.0.0.1:9".into(),
        signed_in_at: now,
        access_token_expires_at: now + Duration::hours(1),
        push_subscription_count: 0,
    };
    let store = fixture.actor.runtime_store.clone();
    fixture.actor.account_push.private_cloud_enabled = true;
    store.set_alera_account(&account).await.unwrap();
    store.set_room_lead(Some(&fixture.bot)).await.unwrap();
    store
        .confirm_peer_target("account", STUDIO, "Studio", "key")
        .await
        .unwrap();
    let catalog = json!({"projects":[{"id":"p1","name":"website",
            "worktrees":[{"id":"w1","name":"main"}]}],
        "profiles":[{"id":"codex","name":"Codex","agentType":"codex"}],
        "maxConcurrent":2,"dailyLimit":20});
    store
        .save_peer_catalog("account", STUDIO, "key", Some(&catalog))
        .await
        .unwrap();
    let features = [PEER_FILES_FEATURE.into(), PEER_LEAD_WORK_FEATURE.into()];
    store
        .save_peer_target_features("account", STUDIO, "key", &features)
        .await
        .unwrap();
    let (inbox, commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    fixture
        .actor
        .management_agent
        .test_begin_action_turn(&fixture.generation);
    let payload = json!({"generation":fixture.generation,"capability":fixture.token,
        "tool":"alera.propose_worker","arguments":{"hostId":STUDIO,"workspaceId":"w1",
        "profileId":"codex","text":"Fix the page",
        "attachmentsFromMessageId":written["id"]}});
    (fixture, commands, payload, folder)
}

/// Runs what the actor got until the request is answered.
async fn answer(
    fixture: &mut Fixture,
    commands: &mut UnboundedReceiver<ServerCommand>,
    output: &mut UnboundedReceiver<ClientFrame>,
) -> Value {
    loop {
        if let Ok(frame) = output.try_recv() {
            if let Some(json) = frame.as_json().filter(|json| json["id"] == 41) {
                return json;
            }
            continue;
        }
        let next = tokio::time::timeout(std::time::Duration::from_secs(10), commands.recv());
        let command = next.await.expect("no answer").unwrap();
        fixture.actor.handle(command).await;
    }
}

#[tokio::test]
async fn files_are_read_after_a_stale_list_was_read_again() {
    let (mut fixture, mut commands, payload, _folder) = lead_with_a_file().await;
    let (client, mut output) = ClientHandle::test_channels();
    fixture.actor.clients.insert(2, local_client(client));
    // What the look sends when it is done, with or without an answer.
    let command = ServerCommand::HeldPeerListRequest {
        client_id: 2,
        request_id: 41,
        payload,
    };
    fixture.actor.handle(command).await;
    let reply = answer(&mut fixture, &mut commands, &mut output).await;
    assert_eq!(reply["ok"], true, "{reply}");
}

#[tokio::test]
async fn a_computer_that_did_not_answer_is_not_waited_for_and_files_still_go() {
    let (mut fixture, mut commands, payload, _folder) = lead_with_a_file().await;
    let (client, mut output) = ClientHandle::test_channels();
    fixture.actor.clients.insert(2, local_client(client));
    fixture
        .actor
        .remote_host_seen("account".into(), STUDIO.into(), "offline".into());
    assert!(!fixture
        .actor
        .hold_for_peer_list(2, 41, "managementMcp.call", &payload)
        .await
        .unwrap());
    let deferred = fixture
        .actor
        .try_start_deferred_request(2, 41, "managementMcp.call", &payload)
        .await
        .unwrap();
    assert!(deferred);
    let reply = answer(&mut fixture, &mut commands, &mut output).await;
    assert_eq!(reply["ok"], true, "{reply}");
}
