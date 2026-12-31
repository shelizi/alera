#![cfg(test)]
//! What becomes of a model chosen for work on another computer, against one
//! that only answers in this process.
use super::bot_work_requests_tests::tool;
use super::bot_worker_dispatch_tests::Fixture;
use super::remote_room_work::StartRemote;
use crate::terminal_host::peer_access::connection::{FakeAnswers, PeerConnection};
use crate::terminal_host::peer_access::{
    PEER_FILES_FEATURE, PEER_LEAD_WORK_FEATURE, PEER_MODEL_CHOICE_FEATURE,
};
use alera_core::runtime::{LocalAleraAccount, RemoteLead, RoomDelivery};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::sync::Arc;

const REFUSED: &str = "Codex does not offer the model gpt. It offers: other.";
const FEATURES: [&str; 3] = [
    PEER_FILES_FEATURE,
    PEER_LEAD_WORK_FEATURE,
    PEER_MODEL_CHOICE_FEATURE,
];

/// The lead of the group chat and a computer that takes no model `gpt`.
async fn lead() -> Fixture {
    let mut fixture = Fixture::new(true).await;
    fixture.actor.account_push.private_cloud_enabled = true;
    let store = fixture.actor.runtime_store.clone();
    store.set_room_lead(Some(&fixture.bot)).await.unwrap();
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
    store.set_alera_account(&account).await.unwrap();
    // Its own key, so that no other test reaches this computer.
    let pinned = uuid::Uuid::new_v4().to_string();
    store
        .confirm_peer_target("account", "studio", "Studio", &pinned)
        .await
        .unwrap();
    let catalog = json!({"projects":[{"id":"p1","name":"website",
            "worktrees":[{"id":"w1","name":"main"}]}],
        "profiles":[{"id":"codex","name":"Codex","agentType":"codex"}],
        "maxConcurrent":2,"dailyLimit":20});
    store
        .save_peer_catalog("account", "studio", &pinned, Some(&catalog))
        .await
        .unwrap();
    let features = FEATURES.map(str::to_owned);
    store
        .save_peer_target_features("account", "studio", &pinned, &features)
        .await
        .unwrap();
    let answers: FakeAnswers = Arc::new(|kind, _: Value| match kind {
        "peer.hello" => Ok(json!({"state":"allowed","features":FEATURES})),
        "peer.models" => Ok(
            json!({"agentType":"codex","choosesModel":true,"efforts":["high"],
            "models":[{"id":"other","name":"Other"}],"complete":true}),
        ),
        "peer.dispatch" => Ok(json!({"modelRefused":REFUSED})),
        _ => Ok(json!({"events":[],"version":0})),
    });
    PeerConnection::fake("account", &pinned, answers);
    fixture
}

/// Waits for the refusal, then looks at the card and at what the lead hears.
async fn refused(fixture: &mut Fixture, id: &str) {
    let store = fixture.actor.runtime_store.clone();
    let told = || async {
        let all = store.queued_bot_reminders().await.unwrap();
        all.into_iter()
            .find(|it| it.ref_id == id && it.body.contains("does not offer the model gpt"))
    };
    for _ in 0..500 {
        if told().await.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(told().await.is_some());
    let message = store.room_message(id).await.unwrap().unwrap();
    assert_eq!(message.delivery, Some(RoomDelivery::Failed));
    assert_eq!(message.problem.as_deref(), Some(REFUSED));
    let shown = fixture.actor.show_message(&message).await.unwrap();
    assert_eq!(shown["message"]["problem"], REFUSED);
    let work = store.remote_room_work(id).await.unwrap().unwrap();
    assert_eq!(work.model.as_deref(), Some("gpt"));
}

#[tokio::test]
async fn the_lead_dispatches_with_a_model_and_hears_why_it_was_refused() {
    let mut fixture = lead().await;
    let arguments = json!({"hostId":"studio","workspaceId":"w1","profileId":"codex",
        "model":"gpt","text":"Fix the page"});
    let started = tool(&mut fixture, "alera.propose_worker", arguments).await;
    let id = started.unwrap()["assignmentId"]
        .as_str()
        .unwrap()
        .to_owned();
    refused(&mut fixture, &id).await;
}

#[tokio::test]
async fn a_refused_dispatch_with_files_is_told_to_the_lead_too() {
    let mut fixture = lead().await;
    // The fixture folder starts with a dot, and a hidden folder counts as secret.
    let folder = tempfile::Builder::new().prefix("alera").tempdir().unwrap();
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, "hello peer").unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let request = StartRemote {
        message_id: id.clone(),
        runtime_id: "studio".into(),
        project_id: "p1".into(),
        workspace_id: "w1".into(),
        profile_id: "codex".into(),
        text: "Fix the page".into(),
        attachments: Some(json!([{"path":notes}])),
        model: Some("gpt".into()),
        effort: None,
    };
    let actor = &mut fixture.actor;
    let (mut start, files) = actor.check_remote_start(&request).await.unwrap();
    start.body["origin"] = json!("lead");
    start.new.lead = Some(RemoteLead {
        bot_id: fixture.bot.clone(),
        chat_id: fixture.chat.clone(),
        bot_name: "Scout".into(),
        background: None,
    });
    let runtime_dir = actor.runtime_dir.clone();
    let prepared =
        super::remote_files::prepare_outgoing_manifest(runtime_dir, id.clone(), files.clone());
    let prepared = prepared.await.unwrap();
    actor
        .store_remote_start((start, files), prepared)
        .await
        .unwrap();
    refused(&mut fixture, &id).await;
}

#[tokio::test]
async fn the_lead_asks_the_other_computer_which_models_it_has() {
    let mut fixture = lead().await;
    let look = fixture.actor.models_elsewhere("studio", "codex").await;
    let told = look.unwrap().await.unwrap();
    assert_eq!(told["models"], json!([{"id":"other","name":"Other"}]));
    assert_eq!(told["efforts"], json!(["high"]));
    let payload = json!({"generation":fixture.generation,"capability":fixture.token,
        "tool":"alera.list_agent_models",
        "arguments":{"hostId":"studio","profileId":"codex"}});
    let held = fixture
        .actor
        .try_start_deferred_request(2, 9, "managementMcp.call", &payload);
    assert!(Box::pin(held).await.unwrap());
    // Only the lead sees other computers.
    let store = fixture.actor.runtime_store.clone();
    store.set_room_lead(None).await.unwrap();
    let held = fixture
        .actor
        .try_start_deferred_request(2, 10, "managementMcp.call", &payload);
    assert!(Box::pin(held).await.is_err());
}
