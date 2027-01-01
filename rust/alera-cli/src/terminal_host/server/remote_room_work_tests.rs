#![cfg(test)]

use super::actor_test_harness::{local_client, test_actor};
use super::remote_room_work::RemoteChecks;
use super::{ClientHandle, ServerActor, ServerCommand};
use alera_core::runtime::{LocalAleraAccount, NewRemoteRoomWork, RuntimeStore};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration as Elapsed;

const PROJECT: &str = "peer:1a2b-studio:p1";

pub(super) fn command() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// No test here reaches a server: what would leave is stored, not sent.
pub(super) async fn actor(paired: bool) -> (tempfile::TempDir, ServerActor) {
    let dir = tempfile::Builder::new()
        .prefix("remote-work-")
        .tempdir()
        .unwrap();
    let (client, _output) = ClientHandle::test_channels();
    let clients = HashMap::from([(1, local_client(client))]);
    let mut actor = test_actor(&dir, clients, HashMap::new()).await;
    actor.account_push.private_cloud_enabled = true;
    if paired {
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
        let store = &actor.runtime_store;
        store.set_alera_account(&account).await.unwrap();
        for (id, name) in [("1a2b-studio", "Studio"), ("9f8e-laptop", "Laptop")] {
            store
                .confirm_peer_target("account", id, name, "key")
                .await
                .unwrap();
        }
        let catalog = json!({"projects":[{"id":"p1","name":"website",
                "worktrees":[{"id":"w1","name":"main"}]}],
            "profiles":[{"id":"codex","name":"Codex","agentType":"codex"}],
            "maxConcurrent":2,"dailyLimit":20});
        store
            .save_peer_catalog("account", "1a2b-studio", "key", Some(&catalog))
            .await
            .unwrap();
    }
    (dir, actor)
}

async fn begin(store: &RuntimeStore, id: &str) -> String {
    begin_with_key(store, id, "key").await
}

async fn begin_with_key(store: &RuntimeStore, id: &str, key: &str) -> String {
    let target = json!(["account", "1a2b-studio", key]).to_string();
    let work = NewRemoteRoomWork {
        message_id: id.into(),
        target: target.clone(),
        runtime_id: "1a2b-studio".into(),
        project_id: "p1".into(),
        host_name: "Studio".into(),
        project_name: "website".into(),
        workspace_name: "main".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
        text: "Fix the page".into(),
        body: json!({"commandId":id}).to_string(),
        lead: None,
    };
    store
        .begin_remote_room_work(&work, Utc::now())
        .await
        .unwrap();
    target
}

pub(super) async fn call(
    actor: &mut ServerActor,
    method: &str,
    payload: Value,
) -> Result<Value, String> {
    let method = format!("managementAgent.{method}");
    let answer = Box::pin(actor.dispatch_management_agent(&method, &payload)).await;
    answer.map_err(|error| error.to_string())
}

fn event(seq: i64, state: &str) -> Value {
    json!({"seq":seq,"state":state,"report":null,"truncated":false,"at":"2026-12-30T10:00:00Z"})
}

fn host(list: &Value, id: &str) -> Value {
    list["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["runtimeId"] == id)
        .unwrap()
        .clone()
}

fn profile() -> Value {
    json!({"id":"codex","name":"Codex","agentType":"codex"})
}

fn tree() -> Value {
    json!({"id":"w1","name":"main"})
}

fn catalog(projects: Value, profiles: Value) -> Value {
    json!({"projects":projects,"profiles":profiles,"maxConcurrent":2,"dailyLimit":20})
}

fn full_catalog() -> Value {
    let project = json!({"id":"p1","name":"website","worktrees":[tree()]});
    catalog(json!([project]), json!([profile()]))
}

pub(super) fn request(id: &str) -> Value {
    json!({"messageId":id,"runtimeId":"1a2b-studio","projectId":"p1",
        "workspaceId":"w1","profileId":"codex","text":"Fix the page"})
}

async fn offer(store: &RuntimeStore, catalog: &Value) {
    store
        .save_peer_catalog("account", "1a2b-studio", "key", Some(catalog))
        .await
        .unwrap();
}

async fn refused(actor: &mut ServerActor, problem: &str) {
    let id = command();
    let refused = call(actor, "startRemoteRoomWorker", request(&id)).await;
    let refused = refused.unwrap_err();
    assert!(refused.contains(problem), "{refused}");
    let store = actor.runtime_store.clone();
    assert!(store.room_message(&id).await.unwrap().is_none());
}

pub(super) async fn messages(actor: &mut ServerActor) -> usize {
    let page = call(actor, "roomMessages", json!({"projectId": PROJECT})).await;
    page.unwrap()["messages"].as_array().unwrap().len()
}

#[tokio::test]
async fn one_computer_alone_says_nothing_of_others() {
    let (_dir, mut actor) = actor(false).await;
    let rooms = call(&mut actor, "rooms", json!({})).await.unwrap();
    assert!(rooms["room"].get("peers").is_none());
    assert!(rooms["room"].get("remoteProjects").is_none());
    let hosts = call(&mut actor, "remoteProjects", json!({"refresh":true})).await;
    assert_eq!(hosts.unwrap(), json!({"hosts":[]}));
}

#[tokio::test]
async fn the_list_shows_what_was_known_without_asking() {
    let (_dir, mut actor) = actor(true).await;
    let rooms = call(&mut actor, "rooms", json!({})).await.unwrap();
    let peers = json!([{"runtimeId":"9f8e-laptop","name":"Laptop"},
        {"runtimeId":"1a2b-studio","name":"Studio"}]);
    assert_eq!(rooms["room"]["peers"], peers);
    let list = |hosts: Value| hosts["hosts"][1].clone();
    let known = call(&mut actor, "remoteProjects", json!({})).await.unwrap();
    let studio = list(known);
    assert_eq!(studio["state"], "unknown");
    assert_eq!(studio["projects"][0]["name"], "website");
    actor.remote_host_seen("account".into(), "1a2b-studio".into(), "allowed".into());
    let known = call(&mut actor, "remoteProjects", json!({})).await.unwrap();
    assert_eq!(list(known)["state"], "ready");
    actor.remote_host_seen("account".into(), "1a2b-studio".into(), "offline".into());
    let known = call(&mut actor, "remoteProjects", json!({})).await.unwrap();
    let studio = list(known);
    assert_eq!(studio["problem"], "The other computer is not connected.");
    assert_eq!(studio["projects"][0]["name"], "website");
}

#[tokio::test]
async fn what_cannot_be_sent_is_refused_before_it_is_stored() {
    let (dir, mut actor) = actor(true).await;
    let id = command();
    let sample = dir.path().join("notes.txt");
    std::fs::write(&sample, "hello peer").unwrap();
    let good = json!({"messageId":id,"runtimeId":"1a2b-studio","projectId":"p1",
        "workspaceId":"w1","profileId":"codex","text":"Fix the page"});
    for (field, value, problem) in [
        (
            "attachments",
            json!([{"path": sample}]),
            "does not support receiving files",
        ),
        (
            "runtimeId",
            json!("other"),
            "not connected to the other one",
        ),
        ("projectId", json!("p2"), "does not offer this project"),
        ("workspaceId", json!("w2"), "does not offer this worktree"),
        ("profileId", json!("claude"), "does not offer this Agent"),
        ("text", json!("x".repeat(4097)), "4096 bytes"),
    ] {
        let mut request = good.clone();
        request[field] = value;
        let refused = call(&mut actor, "startRemoteRoomWorker", request).await;
        let refused = refused.unwrap_err();
        assert!(refused.contains(problem), "{field}: {refused}");
    }
    let store = actor.runtime_store.clone();
    assert!(store.room_message(&id).await.unwrap().is_none());
    actor.account_push.private_cloud_enabled = false;
    let refused = call(&mut actor, "startRemoteRoomWorker", good).await;
    assert!(refused.unwrap_err().contains("Sign in to Alera"));
}

#[tokio::test]
async fn remote_attachments_check_capability_secrets_and_persist_metadata() {
    let (dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let hosts_before = call(&mut actor, "remoteProjects", json!({})).await.unwrap();
    assert_eq!(hosts_before["hosts"][1]["supportsAttachments"], false);

    store
        .save_peer_target_features(
            "account",
            "1a2b-studio",
            "key",
            &[crate::terminal_host::peer_access::PEER_FILES_FEATURE.into()],
        )
        .await
        .unwrap();
    let hosts_after = call(&mut actor, "remoteProjects", json!({})).await.unwrap();
    assert_eq!(hosts_after["hosts"][1]["supportsAttachments"], true);

    let secret = dir.path().join(".env");
    std::fs::write(&secret, "SECRET=1").unwrap();
    let secret_id = command();
    let refused = call(
        &mut actor,
        "startRemoteRoomWorker",
        json!({
            "messageId": secret_id,
            "runtimeId": "1a2b-studio",
            "projectId": "p1",
            "workspaceId": "w1",
            "profileId": "codex",
            "text": "Check this",
            "attachments": [{"path": secret}],
        }),
    )
    .await
    .unwrap_err();
    assert!(refused.contains("secret file"), "{refused}");
    assert!(store.room_message(&secret_id).await.unwrap().is_none());

    let ok_file = dir.path().join("notes.txt");
    std::fs::write(&ok_file, "hello peer").unwrap();
    let ok_id = command();
    let request = json!({
        "messageId": ok_id,
        "runtimeId": "1a2b-studio",
        "projectId": "p1",
        "workspaceId": "w1",
        "profileId": "codex",
        "text": "Check this",
        "attachments": [{"path": ok_file}],
    });
    let started = call(&mut actor, "startRemoteRoomWorker", request.clone())
        .await
        .unwrap();
    // An app that got no answer asks again.
    let again = call(&mut actor, "startRemoteRoomWorker", request)
        .await
        .unwrap();
    assert_eq!(again["message"]["id"], started["message"]["id"]);
    assert_eq!(started["message"]["delivery"], "sending");
    let outgoing = store.remote_outgoing_files(&ok_id).await.unwrap();
    assert_eq!(outgoing.len(), 1);
    assert_eq!(outgoing[0].name, "notes.txt");
    assert_eq!(outgoing[0].expected_size, 10);
    let saved_att = store.room_attachments(&[ok_id.as_str()]).await.unwrap();
    assert_eq!(saved_att[&ok_id].len(), 1);

    let page = call(&mut actor, "roomMessages", json!({"projectId": PROJECT}))
        .await
        .unwrap();
    let files = page["assignments"][0]["remote"]["files"]
        .as_array()
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["name"], "notes.txt");
    assert!(files[0].get("localPath").is_none());
}

#[tokio::test]
async fn the_card_names_the_computer_and_its_last_known_state() {
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let id = command();
    let target = begin(&store, &id).await;
    let events = [event(1, "preparing"), event(2, "running")];
    store
        .save_remote_events(&target, &id, 0, &events)
        .await
        .unwrap();

    let page = call(&mut actor, "roomMessages", json!({"projectId":PROJECT})).await;
    let page = page.unwrap();
    let messages = page["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert!(messages
        .iter()
        .all(|message| message["projectId"] == PROJECT));
    let work = &page["assignments"][0];
    assert_eq!(work["title"], "Studio / Fix the page");
    assert_eq!(
        (&work["state"], &work["canBeTold"]),
        (&json!("running"), &json!(false))
    );
    assert_eq!(work["remote"]["hostName"], "Studio");
    assert_eq!(work["remote"]["projectName"], "website");
    assert_eq!(work["activity"]["state"], "working");
    assert_eq!(work["updatedAt"], "2026-12-30T10:00:00Z");

    // Offline: the last state stays, and nobody claims that it still works.
    let offline = Some("The other computer is not connected.");
    store
        .set_remote_room_contact(&id, None, offline)
        .await
        .unwrap();
    let board = call(&mut actor, "roomBoard", json!({"projectId":PROJECT})).await;
    let work = board.unwrap()["assignments"][0].clone();
    assert_eq!(
        (&work["state"], &work["activity"]),
        (&json!("running"), &Value::Null)
    );
    assert_eq!(work["remote"]["contact"], json!(offline));

    let rooms = call(&mut actor, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["remoteProjects"][0]["projectId"], PROJECT);
    assert_eq!(rooms["room"]["workers"][0]["id"], json!(id));
    let elsewhere = call(&mut actor, "roomMessages", json!({"projectId":"p1"})).await;
    assert_eq!(elsewhere.unwrap()["messages"], json!([]));

    store
        .confirm_peer_target("account", "1a2b-studio", "Studio", "new key")
        .await
        .unwrap();
    // Another key may be another computer: it never gets the work.
    for method in ["stopAssignment", "checkRemoteWork"] {
        let refused = call(&mut actor, method, json!({"assignmentId":id})).await;
        assert!(refused.unwrap_err().contains("got a new key"), "{method}");
    }
    let work = card(&mut actor).await;
    let contact = work["remote"]["contact"].as_str().unwrap();
    assert!(contact.contains("got a new key"), "{contact}");
    assert_eq!(work["remote"]["canCheck"], false);
    assert_eq!(work["state"], "running");
}

async fn card(actor: &mut ServerActor) -> Value {
    let board = call(actor, "roomBoard", json!({"projectId":PROJECT})).await;
    board.unwrap()["assignments"][0].clone()
}

/// Only what is decided before anything leaves is seen here.
#[tokio::test]
async fn the_same_computer_paired_again_keeps_its_work() {
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let id = command();
    let target = begin(&store, &id).await;
    let events = [event(1, "preparing"), event(2, "running")];
    store
        .save_remote_events(&target, &id, 0, &events)
        .await
        .unwrap();
    let forget = store.forget_peer_target("account", "1a2b-studio").await;
    assert!(forget.unwrap());
    let work = card(&mut actor).await;
    let contact = work["remote"]["contact"].as_str().unwrap();
    assert!(contact.contains("Connect to it again"), "{contact}");
    assert_eq!(work["remote"]["canCheck"], false);

    store
        .confirm_peer_target("account", "1a2b-studio", "Studio", "key")
        .await
        .unwrap();
    assert_eq!(card(&mut actor).await["remote"]["contact"], Value::Null);
    assert_eq!(
        store.remote_pending(&target).await.unwrap(),
        [(id.clone(), 2, 0)]
    );
    call(&mut actor, "stopAssignment", json!({"assignmentId":id}))
        .await
        .unwrap();
}

#[tokio::test]
async fn an_unknown_result_is_asked_for_and_not_sent_again() {
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let id = command();
    // Which computers are getting files is known to the whole process, and
    // other tests send some to "key". No check is offered while they do.
    let own_key = "key of the unknown result";
    store
        .confirm_peer_target("account", "1a2b-studio", "Studio", own_key)
        .await
        .unwrap();
    let target = begin_with_key(&store, &id, own_key).await;
    let ask = json!({"assignmentId":id});
    let retry = json!({"messageId":id});
    // It is on its way, so an answer would say nothing yet.
    let early = call(&mut actor, "checkRemoteWork", ask.clone()).await;
    assert!(early.unwrap_err().contains("no longer in that state"));
    store.begin_remote_send(&target, &id).await.unwrap();
    let offline = Some("The other computer is not connected.");
    store
        .settle_remote_room_work(&id, None, offline)
        .await
        .unwrap();

    let remote = card(&mut actor).await["remote"].clone();
    assert_eq!(
        (&remote["arrived"], &remote["canCheck"]),
        (&json!(false), &json!(true))
    );
    let refused = call(&mut actor, "retryRoomMessage", retry.clone()).await;
    assert!(refused.unwrap_err().contains("no longer in that state"));
    call(&mut actor, "checkRemoteWork", ask.clone())
        .await
        .unwrap();
    let refused = call(&mut actor, "retryRoomMessage", retry.clone()).await;
    assert!(refused.unwrap_err().contains("no longer in that state"));

    // The other computer said that it never came.
    store.remote_never_arrived(&target, &id, 1).await.unwrap();
    store
        .settle_remote_room_work(&id, None, None)
        .await
        .unwrap();
    let done = call(&mut actor, "checkRemoteWork", ask).await;
    assert!(done.unwrap_err().contains("no longer in that state"));
    store
        .confirm_peer_target("account", "1a2b-studio", "Studio", "new key")
        .await
        .unwrap();
    let other = call(&mut actor, "retryRoomMessage", retry.clone()).await;
    assert!(other.unwrap_err().contains("Send it as a new message"));
    store
        .confirm_peer_target("account", "1a2b-studio", "Studio", own_key)
        .await
        .unwrap();
    let again = call(&mut actor, "retryRoomMessage", retry).await.unwrap();
    assert_eq!(again["message"]["delivery"], "sending");
}

#[test]
fn work_is_asked_for_once_at_a_time() {
    let checks = RemoteChecks::default();
    let first = checks.begin("a");
    assert!(first.is_some() && checks.begin("a").is_none());
    assert!(checks.all().contains("a"));
    drop(first);
    assert!(checks.all().is_empty() && checks.begin("a").is_some());
}

#[tokio::test]
async fn work_there_takes_no_decision_and_no_message_from_here() {
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let id = command();
    let target = begin(&store, &id).await;
    let early = call(&mut actor, "stopAssignment", json!({"assignmentId":id})).await;
    assert!(early.unwrap_err().contains("did not confirm this work yet"));
    let events = [
        event(1, "preparing"),
        event(2, "running"),
        event(3, "reported"),
    ];
    store
        .save_remote_events(&target, &id, 0, &events)
        .await
        .unwrap();
    let late = call(&mut actor, "stopAssignment", json!({"assignmentId":id})).await;
    assert!(late.unwrap_err().contains("not active any more"));
    // Nothing said who is in charge, so only a stop goes there.
    let accept = json!({"assignmentId":id,"evidence":"Seen"});
    let accept = call(&mut actor, "acceptAssignment", accept).await;
    assert!(accept.unwrap_err().contains("cannot be done from here"));
    let post = json!({"messageId":command(),"projectId":"","text":"And now?",
        "target":{"kind":"assignment","id":id}});
    let post = call(&mut actor, "postRoomMessage", post).await;
    assert!(post.unwrap_err().contains("cannot be done from here"));
    let retry = call(&mut actor, "retryRoomMessage", json!({"messageId":id})).await;
    assert!(retry.unwrap_err().contains("no longer in that state"));
}

/// Jumps the clock, then lets it run. A paused clock with no other work skips
/// to the next timer, and taking a database connection waits on a 30 second
/// one, so every store call stays outside this jump.
async fn elapse(by: Elapsed) {
    tokio::time::pause();
    tokio::time::advance(by).await;
    tokio::time::resume();
}

/// A known answer is asked for again only after 30 seconds, and only when the
/// caller asks to refresh. Reading it does not. While an answer is still
/// awaited, asking again and not asking both say "looking", so that longer
/// wait is not separated here.
#[tokio::test]
async fn a_computer_is_asked_again_only_after_the_fresh_interval() {
    let (_dir, mut actor) = actor(true).await;
    actor.remote_host_seen("account".into(), "1a2b-studio".into(), "allowed".into());
    let studio = |list: &Value| host(list, "1a2b-studio");

    let known = call(&mut actor, "remoteProjects", json!({})).await.unwrap();
    assert_eq!(studio(&known)["state"], "ready");

    elapse(Elapsed::from_secs(29)).await;
    let asked = call(&mut actor, "remoteProjects", json!({"refresh": true})).await;
    let asked = asked.unwrap();
    assert_eq!(studio(&asked)["state"], "ready");
    assert_eq!(studio(&asked)["projects"][0]["name"], "website");

    elapse(Elapsed::from_secs(2)).await;
    let asked = call(&mut actor, "remoteProjects", json!({"refresh": true})).await;
    let asked = asked.unwrap();
    assert_eq!(studio(&asked)["state"], "looking");
    assert_eq!(studio(&asked)["projects"][0]["name"], "website");

    actor.remote_host_seen("account".into(), "1a2b-studio".into(), "allowed".into());
    elapse(Elapsed::from_secs(31)).await;
    let known = call(&mut actor, "remoteProjects", json!({})).await.unwrap();
    assert_eq!(studio(&known)["state"], "ready");
}

#[tokio::test]
async fn a_list_that_changes_refuses_what_was_already_chosen() {
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let project = json!({"id":"p1","name":"website","worktrees":[]});
    offer(&store, &catalog(json!([]), json!([profile()]))).await;
    refused(&mut actor, "does not offer this project").await;
    offer(&store, &catalog(json!([project]), json!([profile()]))).await;
    refused(&mut actor, "does not offer this worktree").await;
    let website = json!({"id":"p1","name":"website","worktrees":[tree()]});
    offer(&store, &catalog(json!([website]), json!([]))).await;
    refused(&mut actor, "does not offer this Agent").await;
    store
        .forget_peer_target("account", "1a2b-studio")
        .await
        .unwrap();
    refused(&mut actor, "not connected to the other one").await;

    store
        .confirm_peer_target("account", "1a2b-studio", "Studio", "key")
        .await
        .unwrap();
    offer(&store, &full_catalog()).await;
    let id = command();
    let sent = call(&mut actor, "startRemoteRoomWorker", request(&id)).await;
    assert_eq!(sent.unwrap()["message"]["id"], json!(id));
    offer(&store, &catalog(json!([]), json!([profile()]))).await;
    let again = call(&mut actor, "startRemoteRoomWorker", request(&id)).await;
    assert!(again.unwrap_err().contains("does not offer this project"));
    assert!(store.room_message(&id).await.unwrap().is_some());
    assert_eq!(messages(&mut actor).await, 1);
    assert!(store.remote_room_work(&id).await.unwrap().is_some());
}

/// The answer is the stored message. The same text does not store another
/// assignment. What would be sent runs in the background and is not counted:
/// this test never reaches the other computer.
#[tokio::test]
async fn the_same_message_is_begun_once_when_the_answer_is_lost() {
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let id = command();
    let body = request(&id);
    let first = call(&mut actor, "startRemoteRoomWorker", body.clone()).await;
    let second = call(&mut actor, "startRemoteRoomWorker", body).await;
    assert_eq!(
        first.unwrap()["message"]["id"],
        second.unwrap()["message"]["id"]
    );
    let page = call(&mut actor, "roomMessages", json!({"projectId": PROJECT})).await;
    assert_eq!(page.unwrap()["messages"].as_array().unwrap().len(), 1);
    assert!(store.remote_room_work(&id).await.unwrap().is_some());

    let mut other = request(&id);
    other["text"] = json!("Different words");
    let used = call(&mut actor, "startRemoteRoomWorker", other).await;
    let used = used.unwrap_err();
    assert!(used.contains("The message ID is already used"), "{used}");
    assert_eq!(messages(&mut actor).await, 1);
    assert_eq!(
        store.room_message(&id).await.unwrap().unwrap().text,
        "Fix the page"
    );
}

#[tokio::test]
async fn work_of_an_earlier_key_keeps_its_explanation() {
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let id = command();
    let target = begin(&store, &id).await;
    store
        .save_remote_events(&target, &id, 0, &[event(1, "running")])
        .await
        .unwrap();
    store.remote_out_of_reach(&target, &id).await.unwrap();
    assert!(store.remote_pending(&target).await.unwrap().is_empty());
    let work = card(&mut actor).await;
    assert_eq!(work["state"], "running");
    let contact = work["remote"]["contact"].as_str().unwrap();
    assert!(contact.contains("this computer got a new key"), "{contact}");
    assert_eq!(work["remote"]["canCheck"], false);
    let stop = call(&mut actor, "stopAssignment", json!({"assignmentId":id})).await;
    assert!(stop.unwrap_err().contains("this computer got a new key"));
}

#[tokio::test]
async fn files_for_another_computer_are_read_beside_the_host() {
    let (dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let feature = crate::terminal_host::peer_access::PEER_FILES_FEATURE.to_owned();
    store
        .save_peer_target_features("account", "1a2b-studio", "key", &[feature])
        .await
        .unwrap();
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    actor.clients.get_mut(&1).unwrap().local_role = super::client_delivery::LocalClientRole::App;
    let method = "managementAgent.startRemoteRoomWorker";
    let [notes, secret] = ["notes.txt", ".env"].map(|name| dir.path().join(name));
    for (path, sent) in [(notes, true), (secret, false)] {
        std::fs::write(&path, "hello peer").unwrap();
        let id = command();
        let mut request = request(&id);
        request["attachments"] = json!([{"path": path}]);
        let begun = actor.try_start_deferred_request(1, 7, method, &request);
        assert!(Box::pin(begun).await.unwrap());
        assert!(store.room_message(&id).await.unwrap().is_none());
        let (request, prepared) = loop {
            if let Some(ServerCommand::RemoteFilesPrepared {
                request, prepared, ..
            }) = commands.recv().await
            {
                break (request, prepared);
            }
        };
        let answer = actor.finish_remote_files(1, None, *request, prepared).await;
        assert_eq!(answer.is_ok(), sent);
        if let Err(error) = answer {
            // With a code the apps would not show the reason.
            assert_eq!(error.error_code(), None);
            assert!(error.to_string().contains("secret file"));
        }
        assert_eq!(store.room_message(&id).await.unwrap().is_some(), sent);
        let files = store.remote_outgoing_files(&id).await.unwrap();
        assert_eq!(files.len(), usize::from(sent));
    }
    // Without files it is answered at once.
    let request = request(&command());
    let plain = actor.try_start_deferred_request(1, 8, method, &request);
    assert!(!Box::pin(plain).await.unwrap());
}

#[tokio::test]
async fn after_a_takeover_there_an_order_from_here_needs_to_be_confirmed() {
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let id = command();
    let target = json!(["account", "1a2b-studio", "key"]).to_string();
    let work = NewRemoteRoomWork {
        message_id: id.clone(),
        target: target.clone(),
        runtime_id: "1a2b-studio".into(),
        project_id: "p1".into(),
        host_name: "Studio".into(),
        project_name: "website".into(),
        workspace_name: "main".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
        text: "Fix the page".into(),
        body: json!({"commandId":id,"origin":"user"}).to_string(),
        lead: None,
    };
    store
        .begin_remote_room_work(&work, Utc::now())
        .await
        .unwrap();
    let mut taken = event(2, "reported");
    taken["kind"] = json!("control");
    taken["detail"] = json!({"owner":"hostUser"});
    store
        .save_remote_events(&target, &id, 0, &[event(1, "reported"), taken])
        .await
        .unwrap();
    for (method, payload) in [
        (
            "acceptAssignment",
            json!({"assignmentId":id,"evidence":"Seen"}),
        ),
        (
            "postRoomMessage",
            json!({"messageId":command(),"projectId":"","text":"And now?",
                "target":{"kind":"assignment","id":id}}),
        ),
    ] {
        let refused = call(&mut actor, method, payload).await;
        assert!(refused.unwrap_err().contains("was taken over"), "{method}");
    }
}

/// Work another computer reported, taken over there, and a paired phone as
/// client 2. A `lead` gave the work out instead of the user.
async fn taken_over_with_a_phone(lead: bool) -> (tempfile::TempDir, ServerActor, String) {
    let (dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    store
        .save_peer_target_features(
            "account",
            "1a2b-studio",
            "key",
            &[crate::terminal_host::peer_access::PEER_LEAD_WORK_FEATURE.to_owned()],
        )
        .await
        .unwrap();
    let id = command();
    let target = json!(["account", "1a2b-studio", "key"]).to_string();
    let origin = if lead { "lead" } else { "user" };
    let work = NewRemoteRoomWork {
        message_id: id.clone(),
        target: target.clone(),
        runtime_id: "1a2b-studio".into(),
        project_id: "p1".into(),
        host_name: "Studio".into(),
        project_name: "website".into(),
        workspace_name: "main".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
        text: "Fix the page".into(),
        body: json!({"commandId":id,"origin":origin}).to_string(),
        lead: lead.then(|| alera_core::runtime::RemoteLead {
            bot_id: command(),
            chat_id: command(),
            bot_name: "Bot".into(),
            background: None,
        }),
    };
    store
        .begin_remote_room_work(&work, Utc::now())
        .await
        .unwrap();
    let mut taken = event(2, "reported");
    taken["kind"] = json!("control");
    taken["detail"] = json!({"owner":"hostUser"});
    store
        .save_remote_events(&target, &id, 0, &[event(1, "reported"), taken])
        .await
        .unwrap();
    pair_phone(&mut actor).await;
    (dir, actor, id)
}

/// A paired phone with full control as client 2, allowed to control.
pub(super) async fn pair_phone(actor: &mut ServerActor) {
    let store = actor.runtime_store.clone();
    store
        .upsert_mobile_device(alera_core::runtime::MobileDevice {
            id: "phone".into(),
            display_name: "Phone".into(),
            token_hash: "hash".into(),
            public_key_b64: None,
            permission: alera_core::runtime::MobileDevicePermission::FullControl,
            paired_at: Utc::now(),
            last_seen_at: None,
            last_ip: None,
            revoked_at: None,
        })
        .await
        .unwrap();
    let mut settings = store.management_preferences().await.unwrap();
    settings.preferences.mobile_access = alera_core::runtime::ManagementMobileAccess::Control;
    store
        .compare_and_set_management_preferences(settings.revision, settings.preferences)
        .await
        .unwrap();
    let (client, _output) = ClientHandle::test_channels();
    actor
        .clients
        .insert(2, super::actor_test_harness::mobile_client(client, "phone"));
}

async fn phone_accepts(actor: &mut ServerActor, id: &str, confirmed: bool) -> Option<String> {
    let mut payload = json!({"assignmentId":id,"evidence":"Seen"});
    if confirmed {
        payload["confirmed"] = json!(true);
    }
    let method = "mobile.management.acceptAssignment";
    let answer = Box::pin(actor.handle_mobile_management_request(2, method, &payload)).await;
    answer.err().map(|error| error.to_string())
}

#[tokio::test]
async fn a_phone_is_asked_before_it_goes_on_after_a_takeover() {
    let (_dir, mut actor, id) = taken_over_with_a_phone(false).await;
    // Also what an older phone gets, which never confirms.
    let refused = phone_accepts(&mut actor, &id, false).await.unwrap();
    assert!(refused.contains("was taken over"), "{refused}");
    assert_eq!(phone_accepts(&mut actor, &id, true).await, None);
}

#[tokio::test]
async fn a_revoked_phone_cannot_confirm_anything() {
    let (_dir, mut actor, id) = taken_over_with_a_phone(false).await;
    actor
        .runtime_store
        .revoke_mobile_device("phone")
        .await
        .unwrap();
    let refused = phone_accepts(&mut actor, &id, true).await.unwrap();
    assert!(!refused.contains("was taken over"), "{refused}");
}

#[tokio::test]
async fn a_phone_that_was_never_approved_cannot_confirm_anything() {
    let (_dir, mut actor, id) = taken_over_with_a_phone(false).await;
    let (client, _output) = ClientHandle::test_channels();
    let stranger = super::actor_test_harness::mobile_client(client, "stranger");
    actor.clients.insert(2, stranger);
    let refused = phone_accepts(&mut actor, &id, true).await.unwrap();
    assert!(!refused.contains("was taken over"), "{refused}");
}

#[tokio::test]
async fn a_phone_does_for_the_work_of_a_lead_what_the_computer_does() {
    let (_dir, mut actor, id) = taken_over_with_a_phone(true).await;
    let refused = phone_accepts(&mut actor, &id, false).await.unwrap();
    assert!(refused.contains("was taken over"), "{refused}");
    assert_eq!(phone_accepts(&mut actor, &id, true).await, None);
}

#[tokio::test]
async fn a_phone_takes_back_and_sends_again_like_the_computer() {
    let (_dir, mut actor, id) = taken_over_with_a_phone(false).await;
    let method = "mobile.management.takeBackRemoteWork";
    let payload = json!({"assignmentId":id});
    let taken = Box::pin(actor.handle_mobile_management_request(2, method, &payload)).await;
    assert_eq!(taken.unwrap(), json!({"saved":true}));
    // It is still on its way, which is what the computer would hear too.
    let method = "mobile.management.retryRoomMessage";
    let payload = json!({"messageId":id,"confirmed":true});
    let again = Box::pin(actor.handle_mobile_management_request(2, method, &payload)).await;
    let refused = again.unwrap_err().to_string();
    assert!(refused.contains("no longer in that state"), "{refused}");
}

#[tokio::test]
async fn a_revoked_phone_cannot_take_work_back() {
    let (_dir, mut actor, id) = taken_over_with_a_phone(false).await;
    let store = actor.runtime_store.clone();
    store.revoke_mobile_device("phone").await.unwrap();
    let method = "mobile.management.takeBackRemoteWork";
    let payload = json!({"assignmentId":id});
    let taken = Box::pin(actor.handle_mobile_management_request(2, method, &payload)).await;
    assert!(taken.is_err());
}

#[tokio::test]
async fn sending_again_after_a_takeover_needs_to_be_confirmed() {
    let (_dir, mut actor, id) = taken_over_with_a_phone(false).await;
    let method = "mobile.management.retryRoomMessage";
    for (confirmed, expected) in [
        (false, "was taken over"),
        // Past the question, to what stands about the message itself.
        (true, "no longer in that state"),
    ] {
        let mut payload = json!({"messageId":id});
        if confirmed {
            payload["confirmed"] = json!(true);
        }
        let phone = Box::pin(actor.handle_mobile_management_request(2, method, &payload)).await;
        let refused = phone.unwrap_err().to_string();
        assert!(refused.contains(expected), "{refused}");
        let desktop = call(&mut actor, "retryRoomMessage", payload).await;
        assert!(desktop.unwrap_err().contains(expected));
    }
}

#[tokio::test]
async fn files_of_the_work_and_of_a_later_message_name_their_message() {
    let (dir, mut actor, id) = taken_over_with_a_phone(false).await;
    let store = actor.runtime_store.clone();
    store
        .save_peer_target_features(
            "account",
            "1a2b-studio",
            "key",
            &[
                crate::terminal_host::peer_access::PEER_LEAD_WORK_FEATURE.to_owned(),
                crate::terminal_host::peer_access::PEER_FILES_FEATURE.to_owned(),
            ],
        )
        .await
        .unwrap();
    // Uploaded by the phone, so it names an upload and no path.
    let upload = command();
    let folder = dir.path().join("none").join("attachments");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{upload}-notes.txt")), b"text").unwrap();
    let message = command();
    let payload = json!({"messageId":message,"projectId":"","text":"See this",
        "target":{"kind":"assignment","id":id},"attachments":[{"id":upload}],"confirmed":true});
    let method = "mobile.management.postRoomMessage";
    Box::pin(actor.handle_mobile_management_request(2, method, &payload))
        .await
        .unwrap();
    // It is still told as a message of that computer's project.
    let page = call(&mut actor, "roomMessages", json!({})).await.unwrap();
    let shown = page["messages"].as_array().unwrap();
    let shown = shown
        .iter()
        .find(|it| it["id"] == message.as_str())
        .unwrap();
    assert!(shown["projectId"].as_str().unwrap().starts_with("peer:"));
    // Over the wire its files are read beside the actor, for a paired phone only.
    let mut again = payload.clone();
    again["messageId"] = json!(command());
    let held = actor.try_start_deferred_request(2, 1, method, &again);
    assert!(Box::pin(held).await.unwrap());
    store.revoke_mobile_device("phone").await.unwrap();
    let held = actor.try_start_deferred_request(2, 2, method, &again);
    assert!(Box::pin(held).await.is_err());
    let files = store.remote_outgoing_files_named(&[&id]).await.unwrap();
    assert_eq!(files[&id].len(), 1);
    assert_eq!(files[&id][0].command, message);
}

#[tokio::test]
async fn an_order_while_another_is_on_its_way_is_refused_and_not_lost() {
    let (_dir, mut actor, id) = taken_over_with_a_phone(false).await;
    let held = actor.rooms.remote_checks.begin(&id).unwrap();
    let refused = phone_accepts(&mut actor, &id, true).await.unwrap();
    assert!(refused.contains("Try again in a moment"), "{refused}");
    assert!(actor
        .runtime_store
        .remote_orders()
        .await
        .unwrap()
        .is_empty());
    drop(held);
    assert_eq!(phone_accepts(&mut actor, &id, true).await, None);
}

#[tokio::test]
async fn a_model_for_another_computer_needs_one_that_takes_it() {
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let id = command();
    let mut chosen = request(&id);
    chosen["model"] = json!("gpt");
    chosen["effort"] = json!("high");
    let refused = call(&mut actor, "startRemoteRoomWorker", chosen.clone()).await;
    assert!(refused.unwrap_err().contains("Update it there"));
    assert!(store.room_message(&id).await.unwrap().is_none());
    let feature = crate::terminal_host::peer_access::PEER_MODEL_CHOICE_FEATURE.to_owned();
    store
        .save_peer_target_features("account", "1a2b-studio", "key", &[feature])
        .await
        .unwrap();
    // The same ID again keeps one message with the same choice.
    for _ in 0..2 {
        let sent = call(&mut actor, "startRemoteRoomWorker", chosen.clone()).await;
        assert_eq!(sent.unwrap()["message"]["id"], id.as_str());
    }
    let work = store.remote_room_work(&id).await.unwrap().unwrap();
    assert_eq!(work.model.as_deref(), Some("gpt"));
    assert_eq!(work.effort.as_deref(), Some("high"));
    chosen["model"] = json!("other");
    assert!(call(&mut actor, "startRemoteRoomWorker", chosen)
        .await
        .is_err());
}

#[tokio::test]
async fn a_task_whose_files_never_arrived_fails_when_this_computer_is_revoked() {
    use crate::terminal_host::host_error::HostError;
    let (_dir, mut actor) = actor(true).await;
    let store = actor.runtime_store.clone();
    let revoked = || {
        Err(HostError::conflict(
            "revoked",
            "The other computer does not accept work from this one any more.",
            Value::Null,
        ))
    };
    // One without files may have arrived, so only the contact is noted.
    let plain = command();
    let target = begin(&store, &plain).await;
    store.begin_remote_send(&target, &plain).await.unwrap();
    super::remote_room_work::remote_work_followed(&store, &plain, 0, None, &revoked()).await;
    let message = store.room_message(&plain).await.unwrap().unwrap();
    assert_eq!(json!(message.delivery), "sending");

    let id = command();
    let work = NewRemoteRoomWork {
        message_id: id.clone(),
        target: target.clone(),
        runtime_id: "1a2b-studio".into(),
        project_id: "p1".into(),
        host_name: "Studio".into(),
        project_name: "website".into(),
        workspace_name: "main".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
        text: "Fix the page".into(),
        body: json!({"commandId":id}).to_string(),
        lead: None,
    };
    let file = alera_core::runtime::NewRemoteOutgoingFile {
        command: id.clone(),
        file_id: uuid::Uuid::new_v4().to_string(),
        slot: 0,
        name: "shot.png".into(),
        local_path: "/tmp/shot.png".into(),
        upload_id: None,
        expected_size: 1000,
        expected_sha256: "a".repeat(64),
        is_image: true,
    };
    store
        .begin_remote_room_work_with_files(&work, Vec::new(), &[file], Utc::now())
        .await
        .unwrap();
    store.begin_remote_send(&target, &id).await.unwrap();
    super::remote_room_work::remote_work_followed(&store, &id, 0, None, &revoked()).await;

    let message = store.room_message(&id).await.unwrap().unwrap();
    assert_eq!(json!(message.delivery), "failed");
    assert_eq!(
        message.problem.as_deref(),
        Some("The other computer does not accept work from this one any more.")
    );
    let files = store.remote_outgoing_files(&id).await.unwrap();
    assert!(files.iter().all(|it| it.state == "failed"));
    let pending = store.remote_pending(&target).await.unwrap();
    assert!(pending.iter().all(|(command, ..)| command != &id));

    let cancelled = call(&mut actor, "cancelRoomMessage", json!({"messageId":id})).await;
    cancelled.unwrap();
    let message = store.room_message(&id).await.unwrap().unwrap();
    assert_eq!(json!(message.delivery), "cancelled");
}
