use std::collections::HashMap;

use alera_core::runtime::{Project, ProjectKind};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::*;
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::server::actor_test_harness::{local_client, test_actor};

/// The desktop app is client 1 and a phone is client 2.
async fn actor(directory: &tempfile::TempDir) -> (ServerActor, UnboundedReceiver<ServerCommand>) {
    let (local, _local_frames) = ClientHandle::test_channels();
    let (phone, _phone_frames) = ClientHandle::test_channels();
    let mut phone = local_client(phone);
    phone.kind = ClientKind::Mobile;
    let mut actor = test_actor(
        directory,
        HashMap::from([(1, local_client(local)), (2, phone)]),
        HashMap::new(),
    )
    .await;
    let (inbox, commands) = unbounded_channel();
    actor.inbox = inbox;
    (actor, commands)
}

async fn ask(
    actor: &mut ServerActor,
    commands: &mut UnboundedReceiver<ServerCommand>,
    request_type: &str,
    payload: Value,
) -> HostResult<Value> {
    actor
        .handle_external_request(1, 1, request_type, &payload)
        .await?;
    let reply = async {
        loop {
            if let Some(ServerCommand::ExternalReply { result, .. }) = commands.recv().await {
                return result;
            }
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), reply)
        .await
        .expect("the request is answered")
}

/// A repository with one file in its index.
async fn project(actor: &ServerActor, directory: &tempfile::TempDir) -> git2::Repository {
    let path = directory.path().join("repository");
    let repository = git2::Repository::init(&path).unwrap();
    track(&repository, "main.rs");
    let now = Utc::now();
    actor
        .runtime_store
        .upsert_project(Project {
            id: "project".into(),
            name: "Project".into(),
            repo_path: path.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    repository
}

fn track(repository: &git2::Repository, name: &str) {
    std::fs::write(repository.workdir().unwrap().join(name), "x").unwrap();
    let mut index = repository.index().unwrap();
    index.add_path(std::path::Path::new(name)).unwrap();
    index.write().unwrap();
}

fn access(revision: i64, enabled: bool, projects: Value) -> Value {
    json!({"expectedRevision":revision,"enabled":enabled,"projects":projects,"denyGlobs":[]})
}

#[tokio::test]
async fn access_starts_off_and_only_the_desktop_app_changes_it() {
    let directory = tempfile::tempdir().unwrap();
    let (mut actor, mut commands) = actor(&directory).await;
    let view = ask(&mut actor, &mut commands, "external.access", json!({}))
        .await
        .unwrap();
    assert_eq!(view["enabled"], false);
    assert_eq!(view["projects"], json!([]));
    let set = access(0, true, json!([]));
    assert!(actor
        .handle_external_request(2, 1, "external.setAccess", &set)
        .await
        .is_err());
    let unknown = json!({"expectedRevision":0,"enabled":true,"projects":[],
        "denyGlobs":[],"more":1});
    assert!(actor
        .handle_external_request(1, 2, "external.setAccess", &unknown)
        .await
        .is_err());
    let settings = actor.runtime_store.external_settings().await.unwrap();
    assert!(!settings.enabled);
}

#[tokio::test]
async fn a_key_that_appears_later_never_stops_narrowing_or_closing() {
    let directory = tempfile::tempdir().unwrap();
    let (mut actor, mut commands) = actor(&directory).await;
    let repository = project(&actor, &directory).await;
    let shared = |write: bool| json!([{"projectId":"project","allowWrite":write}]);
    let view = ask(
        &mut actor,
        &mut commands,
        "external.setAccess",
        access(0, true, shared(true)),
    )
    .await
    .unwrap();
    assert_eq!(view["projects"][0]["allowWrite"], true);

    track(&repository, "server.pem");
    let view = ask(&mut actor, &mut commands, "external.access", json!({}))
        .await
        .unwrap();
    assert!(view["projects"][0]["blockedReason"]
        .as_str()
        .unwrap()
        .contains("server.pem"));
    // A phone gets no reasons and no deny list.
    let phone = actor
        .handle_mobile_external("externalAccess", &json!({}))
        .await
        .unwrap();
    assert_eq!(phone["projects"][0].get("blockedReason"), None);
    assert_eq!(phone.get("denyGlobs"), None);

    let narrowed = access(1, true, shared(false));
    ask(&mut actor, &mut commands, "external.setAccess", narrowed)
        .await
        .unwrap();
    let widened = access(2, true, shared(true));
    assert!(
        ask(&mut actor, &mut commands, "external.setAccess", widened)
            .await
            .is_err()
    );
    let closed = access(2, false, shared(false));
    let view = ask(&mut actor, &mut commands, "external.setAccess", closed)
        .await
        .unwrap();
    assert_eq!(view["enabled"], false);
    // Opening again checks every project, changed or not.
    let opened = access(3, true, shared(false));
    assert!(ask(&mut actor, &mut commands, "external.setAccess", opened)
        .await
        .is_err());
    let removed = access(3, true, json!([]));
    ask(&mut actor, &mut commands, "external.setAccess", removed)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_grant_is_confirmed_read_only_unless_the_user_says_otherwise() {
    let directory = tempfile::tempdir().unwrap();
    let (mut actor, mut commands) = actor(&directory).await;
    for grant in ["one", "two"] {
        actor
            .runtime_store
            .see_external_grant(grant, "Dot", true, Utc::now())
            .await
            .unwrap();
    }
    let both = json!({"grantId":"one","agentId":"a","displayName":"Dot"});
    assert!(actor
        .handle_external_request(1, 1, "external.confirmGrant", &both)
        .await
        .is_err());
    let view = ask(
        &mut actor,
        &mut commands,
        "external.confirmGrant",
        json!({"grantId":"one","displayName":"Dot"}),
    )
    .await
    .unwrap();
    assert_eq!(view["agents"][0]["access"], "read");
    assert_eq!(view["agents"][0]["grant"]["grantId"], "one");
    let agent = view["agents"][0]["agentId"].as_str().unwrap().to_owned();
    let view = ask(
        &mut actor,
        &mut commands,
        "external.confirmGrant",
        json!({"grantId":"two","agentId":agent,"access":"write"}),
    )
    .await
    .unwrap();
    assert_eq!(view["agents"][0]["access"], "write");
    assert_eq!(view["agents"][0]["grant"]["grantId"], "two");
    assert_eq!(view["pendingGrants"], json!([]));
    let view = ask(
        &mut actor,
        &mut commands,
        "external.updateAgent",
        json!({"agentId":agent,"access":"read"}),
    )
    .await
    .unwrap();
    assert_eq!(view["agents"][0]["access"], "read");
}

#[tokio::test]
async fn a_phone_turns_external_access_off() {
    let directory = tempfile::tempdir().unwrap();
    let (mut actor, mut commands) = actor(&directory).await;
    // Even before anything was set, an earlier read of the settings is stale.
    actor
        .handle_mobile_external("disableExternalAccess", &json!({}))
        .await
        .unwrap();
    let stale = access(0, true, json!([]));
    assert!(ask(&mut actor, &mut commands, "external.setAccess", stale)
        .await
        .is_err());
    ask(
        &mut actor,
        &mut commands,
        "external.setAccess",
        access(1, true, json!([])),
    )
    .await
    .unwrap();
    actor
        .handle_mobile_external("disableExternalAccess", &json!({}))
        .await
        .unwrap();
    let settings = actor.runtime_store.external_settings().await.unwrap();
    assert!(!settings.enabled);
}

#[tokio::test]
async fn the_relay_follows_the_switch_unless_it_serves_somebody_else() {
    let directory = tempfile::tempdir().unwrap();
    let (mut actor, mut commands) = actor(&directory).await;
    actor.account_push.private_cloud_enabled = true;
    // Without an account, starting the relay ends in asking to sign in, which
    // shows that it was tried.
    ask(
        &mut actor,
        &mut commands,
        "external.setAccess",
        access(0, true, json!([])),
    )
    .await
    .unwrap();
    actor.external_changed().await;
    assert_eq!(actor.account_push.relay_status["state"], "sign_in_required");

    // A relay that runs only for external Agents is stopped with them.
    actor.account_push.relay_task = Some(tokio::spawn(std::future::pending()));
    actor
        .handle_mobile_external("disableExternalAccess", &json!({}))
        .await
        .unwrap();
    assert!(actor.account_push.relay_task.is_none());

    // Off and not running: nothing is started.
    actor.account_push.relay_status = json!({"state":"disabled"});
    actor.external_changed().await;
    assert_eq!(actor.account_push.relay_status["state"], "disabled");
}
