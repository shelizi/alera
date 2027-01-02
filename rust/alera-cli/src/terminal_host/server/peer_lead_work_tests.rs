//! What the computer that runs the work answers to orders of the other one,
//! also when they come twice, too late or from an older Alera.
use super::super::bot_worker_dispatch_tests::Fixture;
use crate::terminal_host::peer_access::scope::profile_risks;
use crate::terminal_host::peer_access::PeerIdentity;
use crate::terminal_host::server::ServerActor;
use alera_core::runtime::{BotAssignmentState, PeerOwner, RoomDelivery};
use chrono::Utc;
use serde_json::{json, Value};

fn peer() -> PeerIdentity {
    PeerIdentity {
        account_id: "account".into(),
        runtime_id: "source".into(),
        public_key: "key".into(),
    }
}

async fn allow(actor: &mut ServerActor) {
    let store = actor.runtime_store.clone();
    actor.account_push.private_cloud_enabled = true;
    // Other computers are only known with a server of the user's own.
    let runtime_dir = actor.runtime_dir.clone();
    let service = &actor.account_push.service;
    let private = service.with_private_server(runtime_dir).unwrap();
    actor.account_push.service = std::sync::Arc::new(private);
    let service = &actor.account_push.service;
    service.install_isolated_account("account").await.unwrap();
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.enabled = true;
    settings.all_projects = false;
    settings.all_agents = false;
    settings.project_ids.insert("project".into());
    let profile = store.find_agent_profile("worker").await.unwrap().unwrap();
    settings
        .profiles
        .insert("worker".into(), profile_risks(&profile));
    store.set_peer_access_settings(&settings).await.unwrap();
    store
        .approve_peer_source("account", "source", "Name", "key")
        .await
        .unwrap();
}

/// Work the other computer gave out, and its ID there.
async fn started(actor: &mut ServerActor, origin: Option<&str>) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    let mut task = json!({"commandId":id,"projectId":"project",
        "workspaceId":"workspace","profileId":"worker","text":"hello"});
    if let Some(origin) = origin {
        task["origin"] = json!(origin);
    }
    actor
        .peer_work(peer(), "peer.dispatch", task)
        .await
        .unwrap();
    // The start goes on beside the actor, and no command loop runs here.
    let waiting = actor.agent_identity_probe.peer_starts.keys().cloned();
    for key in waiting.collect::<Vec<_>>() {
        actor.finish_peer_start(key, true).await;
    }
    id
}

#[tokio::test]
async fn a_message_to_work_that_is_still_being_prepared_waits() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    // Its start goes on beside the actor and is not finished here.
    let command = uuid::Uuid::new_v4().to_string();
    let task = json!({"commandId":command,"projectId":"project","origin":"user",
        "workspaceId":"workspace","profileId":"worker","text":"hello"});
    actor
        .peer_work(peer(), "peer.dispatch", task)
        .await
        .unwrap();
    let id = assignment(actor, &command).await;
    let item = actor.runtime_store.bot_assignment(&id).await.unwrap();
    assert_eq!(item.unwrap().state, BotAssignmentState::Preparing);

    let message = uuid::Uuid::new_v4().to_string();
    let sent = words(&command, &message, "user", "Make it blue");
    let arrived = actor.peer_work(peer(), "peer.message", sent).await;
    assert_eq!(arrived.unwrap()["arrived"], true);
    assert_eq!(delivery(actor, &message).await, Some(RoomDelivery::Queued));
    // Nor does the look before typing give it up.
    actor.rooms.enabled = true;
    actor.handle_room_tick(Utc::now()).await;
    assert_eq!(delivery(actor, &message).await, Some(RoomDelivery::Queued));
    drain(actor).await;
}

async fn assignment(actor: &ServerActor, command: &str) -> String {
    let owner = json!(["account", "source", "key"]).to_string();
    let known = actor.runtime_store.peer_command(&owner, command).await;
    known.unwrap().unwrap().0
}

fn words(command: &str, message: &str, by: &str, text: &str) -> Value {
    json!({"commandId":command,"messageId":message,"by":by,"text":text})
}

async fn delivery(actor: &ServerActor, message: &str) -> Option<RoomDelivery> {
    let store = &actor.runtime_store;
    let owner = json!(["account", "source", "key"]).to_string();
    let known = store.peer_message(&owner, message).await.unwrap().unwrap();
    let shown = store.peer_message_in_room(&known.room).await.unwrap();
    shown.unwrap().delivery
}

async fn drain(actor: &mut ServerActor) {
    for (_, mut session) in actor.sessions.drain() {
        drop(session.terminate(true, &actor.history, 1024));
    }
}

#[tokio::test]
async fn a_message_that_comes_again_is_one_message() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let command = started(actor, Some("lead")).await;
    let message = uuid::Uuid::new_v4().to_string();
    let sent = words(&command, &message, "lead", "Make it blue");
    let first = actor.peer_work(peer(), "peer.message", sent.clone()).await;
    assert_eq!(first.as_ref().unwrap()["arrived"], true);
    let again = actor.peer_work(peer(), "peer.message", sent).await;
    assert_eq!(again, first);
    let other = words(&command, &message, "lead", "Make it red");
    let refused = actor.peer_work(peer(), "peer.message", other).await;
    assert_eq!(refused, Err("command_conflict"));
    drain(actor).await;
}

#[tokio::test]
async fn after_a_takeover_only_the_user_there_may_go_on() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let command = started(actor, Some("lead")).await;
    let id = assignment(actor, &command).await;
    let taken = actor
        .runtime_store
        .set_peer_owner(&id, PeerOwner::HostUser, None, Utc::now())
        .await;
    taken.unwrap();

    let message = uuid::Uuid::new_v4().to_string();
    let lead = words(&command, &message, "lead", "Make it blue");
    let refused = actor.peer_work(peer(), "peer.message", lead).await;
    assert_eq!(refused, Err("not_in_charge"));
    let user = words(&command, &message, "user", "Make it blue");
    assert!(actor.peer_work(peer(), "peer.message", user).await.is_ok());

    // Deciding about what it had not seen does nothing.
    let stale = json!({"commandId":command,"version":0,"by":"user","action":"takeBack"});
    let page = actor
        .peer_work(peer(), "peer.control", stale)
        .await
        .unwrap();
    let version = page["version"].as_i64().unwrap();
    let control = actor.runtime_store.peer_control(&id).await.unwrap();
    assert_eq!(control.unwrap().owner, PeerOwner::HostUser);

    let lead = json!({"commandId":command,"version":version,"by":"lead","action":"takeBack"});
    let refused = actor.peer_work(peer(), "peer.control", lead).await;
    assert_eq!(refused, Err("not_in_charge"));
    let user = json!({"commandId":command,"version":version,"by":"user","action":"takeBack"});
    actor.peer_work(peer(), "peer.control", user).await.unwrap();
    let control = actor.runtime_store.peer_control(&id).await.unwrap();
    assert_eq!(control.unwrap().owner, PeerOwner::RemoteLead);
    drain(actor).await;
}

#[tokio::test]
async fn work_of_an_older_computer_takes_no_orders() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let command = started(actor, None).await;
    let message = uuid::Uuid::new_v4().to_string();
    let sent = words(&command, &message, "user", "Make it blue");
    let refused = actor.peer_work(peer(), "peer.message", sent).await;
    assert_eq!(refused, Err("not_supported"));
    drain(actor).await;
}

#[tokio::test]
async fn an_unfinished_message_can_be_dropped_once() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let command = started(actor, Some("user")).await;
    let message = uuid::Uuid::new_v4().to_string();
    let mut sent = words(&command, &message, "user", "Look at this");
    sent["attachments"] = json!([{"fileId":uuid::Uuid::new_v4().to_string(),
        "name":"notes.txt","size":4,"sha256":"a".repeat(64)}]);
    actor.peer_work(peer(), "peer.message", sent).await.unwrap();
    assert_eq!(delivery(actor, &message).await, Some(RoomDelivery::Queued));

    let drop_it = |by: &str| json!({"commandId":command,"messageId":message,"by":by,"action":"cancelMessage"});
    let refused = actor
        .peer_work(peer(), "peer.control", drop_it("lead"))
        .await;
    assert_eq!(refused, Err("not_in_charge"));
    let first = actor
        .peer_work(peer(), "peer.control", drop_it("user"))
        .await;
    assert_eq!(first.unwrap(), json!({"cancelled":true}));
    assert_eq!(delivery(actor, &message).await, Some(RoomDelivery::Failed));
    let again = actor
        .peer_work(peer(), "peer.control", drop_it("user"))
        .await;
    assert_eq!(again.unwrap(), json!({"cancelled":false}));
    drain(actor).await;
}

async fn version(actor: &mut ServerActor, command: &str) -> i64 {
    let ask = json!({"commandId":command,"after":0});
    let page = actor.peer_work(peer(), "peer.events", ask).await.unwrap();
    page["version"].as_i64().unwrap()
}

#[tokio::test]
async fn after_a_stop_neither_a_message_nor_an_older_order_does_anything() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let command = started(actor, Some("user")).await;
    let seen = version(actor, &command).await;
    let stop = json!({"commandId":command,"version":seen,"by":"user"});
    actor.peer_work(peer(), "peer.stop", stop).await.unwrap();

    // Decided about before the stop was heard of.
    let accept = json!({"commandId":command,"version":seen,"by":"user","evidence":"Seen"});
    let page = actor
        .peer_work(peer(), "peer.accept", accept)
        .await
        .unwrap();
    assert!(page["version"].as_i64().unwrap() > seen);
    let message = uuid::Uuid::new_v4().to_string();
    let sent = words(&command, &message, "user", "Make it blue");
    let refused = actor.peer_work(peer(), "peer.message", sent).await;
    assert_eq!(refused, Err("work_ended"));
    drain(actor).await;
}

#[tokio::test]
async fn taking_back_what_was_just_handed_back_changes_nothing() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let command = started(actor, Some("user")).await;
    let id = assignment(actor, &command).await;
    let store = actor.runtime_store.clone();
    let taken = store.set_peer_owner(&id, PeerOwner::HostUser, None, Utc::now());
    taken.await.unwrap();
    let seen = version(actor, &command).await;
    let back = store.set_peer_owner(&id, PeerOwner::RemoteUser, None, Utc::now());
    back.await.unwrap();

    let order = json!({"commandId":command,"version":seen,"by":"user","action":"takeBack"});
    let page = actor
        .peer_work(peer(), "peer.control", order)
        .await
        .unwrap();
    assert!(page["version"].as_i64().unwrap() > seen);
    let control = store.peer_control(&id).await.unwrap().unwrap();
    assert_eq!(control.owner, PeerOwner::RemoteUser);
    drain(actor).await;
}

#[tokio::test]
async fn files_of_the_task_another_computer_sent_cannot_be_sent_on() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let command = started(actor, Some("user")).await;
    let id = assignment(actor, &command).await;
    let store = actor.runtime_store.clone();
    let mut tasks = store.open_room_messages().await.unwrap();
    tasks.retain(|message| message.target.as_ref().is_some_and(|it| it.id == id));
    let mut ids: Vec<_> = tasks.into_iter().map(|message| message.id).collect();
    let delivered = store.delivered_assignment_messages(&id).await.unwrap();
    ids.extend(delivered.into_iter().map(|message| message.id));
    let refused = actor.chat_files(&ids[0]).await.unwrap_err();
    let refused = refused.to_string();
    assert!(refused.contains("came from another computer"), "{refused}");
    drain(actor).await;
}

#[tokio::test]
async fn a_paired_phone_takes_work_over_hands_it_back_and_asks_the_lead() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let command = started(actor, Some("user")).await;
    let id = assignment(actor, &command).await;
    crate::terminal_host::server::remote_room_work_tests::pair_phone(actor).await;
    let payload = json!({"assignmentId":id});
    for (method, owner) in [
        ("mobile.management.takeOverPeerWork", PeerOwner::HostUser),
        ("mobile.management.handBackPeerWork", PeerOwner::RemoteUser),
    ] {
        let done = Box::pin(actor.handle_mobile_management_request(2, method, &payload)).await;
        done.unwrap();
        let control = actor.runtime_store.peer_control(&id).await.unwrap();
        assert_eq!(control.unwrap().owner, owner);
    }
    // Admitted, and then answered like the computer about a missing lead.
    let method = "mobile.management.askLeadForPeerWork";
    let asked = Box::pin(actor.handle_mobile_management_request(2, method, &payload)).await;
    let asked = asked
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    assert!(!asked.contains("not authorized"), "{asked}");
    let store = actor.runtime_store.clone();
    store.revoke_mobile_device("phone").await.unwrap();
    let method = "mobile.management.takeOverPeerWork";
    let refused = Box::pin(actor.handle_mobile_management_request(2, method, &payload)).await;
    assert!(refused.is_err());
    drain(actor).await;
}

#[tokio::test]
async fn a_model_this_computer_does_not_have_starts_nothing() {
    use crate::terminal_host::server::agent_models::{Model, Offered};
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let store = actor.runtime_store.clone();
    let profile = store.find_agent_profile("worker").await.unwrap().unwrap();
    let offered = Offered {
        models: vec![Model {
            id: "there".into(),
            name: "There".into(),
            efforts: None,
            cost: None,
        }],
        complete: true,
        problem: None,
    };
    let agent = crate::terminal_host::server::worker_choices::kind(&profile);
    actor.rooms.models.remember(agent, offered);
    let id = uuid::Uuid::new_v4().to_string();
    let task = json!({"commandId":id,"projectId":"project","workspaceId":"workspace",
        "profileId":"worker","text":"hello","origin":"user","model":"elsewhere"});
    let answer = actor
        .peer_work(peer(), "peer.dispatch", task)
        .await
        .unwrap();
    let why = answer["modelRefused"].as_str().unwrap();
    assert!(why.contains("elsewhere") && why.contains("there"), "{why}");
    let owner = json!(["account", "source", "key"]).to_string();
    let known = store.peer_command(&owner, &id).await.unwrap();
    assert!(known.is_none());
    drain(actor).await;
}

#[tokio::test]
async fn an_unchecked_model_is_told_with_the_events_of_the_work() {
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor).await;
    let command = started(actor, Some("user")).await;
    let id = assignment(actor, &command).await;
    let store = actor.runtime_store.clone();
    store.note_peer_model(&id, "Not checked.").await.unwrap();
    let page = store.peer_events(&id, 0).await.unwrap();
    let events = page["events"].as_array().unwrap();
    let note = events
        .iter()
        .find(|event| event["kind"] == "model")
        .unwrap();
    assert_eq!(note["detail"]["note"], "Not checked.");
    drain(actor).await;
}
