use super::super::bot_worker_dispatch_tests::Fixture;
#[cfg(windows)]
use super::super::peer_dispatch_shell::take_peer_launch_note;
use crate::terminal_host::peer_access::scope::profile_risks;
use crate::terminal_host::peer_access::PeerIdentity;
use crate::terminal_host::server::ServerActor;
use serde_json::{json, Value};

struct EnvGuard {
    key: &'static str,
    previous: Option<String>,
}

impl EnvGuard {
    fn set(key: &'static str, value: &str) -> Self {
        let previous = std::env::var(key).ok();
        std::env::set_var(key, value);
        Self { key, previous }
    }

    fn unset(key: &'static str) -> Self {
        let previous = std::env::var(key).ok();
        std::env::remove_var(key);
        Self { key, previous }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        match &self.previous {
            Some(value) => std::env::set_var(self.key, value),
            None => std::env::remove_var(self.key),
        }
    }
}

fn peer(key: &str) -> PeerIdentity {
    PeerIdentity {
        account_id: "account".into(),
        runtime_id: "source".into(),
        public_key: key.into(),
    }
}

fn body(id: &str, text: &str) -> Value {
    json!({"commandId":id,"projectId":"project","workspaceId":"workspace","profileId":"worker","text":text})
}

async fn allow(actor: &ServerActor, key: &str) {
    let store = actor.runtime_store.clone();
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.enabled = true;
    settings.project_ids.insert("project".into());
    let profile = store.find_agent_profile("worker").await.unwrap().unwrap();
    settings
        .profiles
        .insert("worker".into(), profile_risks(&profile));
    store.set_peer_access_settings(&settings).await.unwrap();
    store
        .approve_peer_source("account", "source", "Name", key)
        .await
        .unwrap();
}

async fn drain(actor: &mut ServerActor) {
    for (_, mut session) in actor.sessions.drain() {
        let _ = session.terminate(true, &actor.history, 1024);
    }
}

#[cfg(all(feature = "isolated-host-conformance", windows))]
#[tokio::test]
async fn peer_dispatch_cmd_preference_starts_powershell_with_literal_text() {
    let _isolated = EnvGuard::set("ALERA_TEST_ISOLATED_HOST", "1");
    let _prefer_cmd = EnvGuard::set("ALERA_TEST_INTERACTIVE_SHELL", "cmd.exe");
    let _real_powershell = EnvGuard::unset("ALERA_TEST_PEER_POWERSHELL");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let id = uuid::Uuid::new_v4().to_string();
    let text = "say %USERNAME% !VAR! \"quoted\" & echo BROKEN";
    let started = actor
        .authorized_peer_work(peer("key"), "peer.dispatch", body(&id, text))
        .await
        .expect("powershell launch");
    assert_eq!(started["events"][1]["state"], "running", "{started}");
    assert_eq!(actor.sessions.len(), 1);
    let note = take_peer_launch_note().expect("launch note");
    let shell = note.shell.replace('\\', "/").to_ascii_lowercase();
    assert!(
        shell.ends_with("pwsh.exe") || shell.ends_with("powershell.exe"),
        "{}",
        note.shell
    );
    assert_eq!(note.arguments, ["-NoLogo", "-NoProfile"]);
    assert!(note.command.contains("%USERNAME%"), "{}", note.command);
    assert!(note.command.contains("!VAR!"), "{}", note.command);
    assert!(note.command.contains("\"quoted\""), "{}", note.command);
    assert!(note.command.contains("& echo BROKEN"), "{}", note.command);
    assert!(note.command.contains('\''), "{}", note.command);
    drain(actor).await;
}

#[cfg(all(feature = "isolated-host-conformance", windows))]
#[tokio::test]
async fn peer_dispatch_missing_powershell_refuses_cmd_without_a_session() {
    let _isolated = EnvGuard::set("ALERA_TEST_ISOLATED_HOST", "1");
    let _prefer_cmd = EnvGuard::set("ALERA_TEST_INTERACTIVE_SHELL", "cmd.exe");
    let _missing = EnvGuard::set("ALERA_TEST_PEER_POWERSHELL", "missing");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let id = uuid::Uuid::new_v4().to_string();
    let owner = json!(["account", "source", "key"]).to_string();
    assert_eq!(
        actor
            .authorized_peer_work(peer("key"), "peer.dispatch", body(&id, "hello"))
            .await,
        Err("shell_not_supported")
    );
    assert!(actor.sessions.is_empty());
    assert!(actor
        .runtime_store
        .peer_command(&owner, &id)
        .await
        .unwrap()
        .is_none());
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn peer_dispatch_rekey_is_command_conflict_and_old_key_stops_nothing() {
    let _isolated = EnvGuard::set("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key-a").await;
    let id = uuid::Uuid::new_v4().to_string();
    let task = body(&id, "hello");
    let started = actor
        .authorized_peer_work(peer("key-a"), "peer.dispatch", task.clone())
        .await
        .unwrap();
    assert_eq!(started["events"][1]["state"], "running", "{started}");
    assert_eq!(actor.sessions.len(), 1);
    actor
        .runtime_store
        .approve_peer_source("account", "source", "Name", "key-b")
        .await
        .unwrap();
    assert_eq!(
        actor
            .authorized_peer_work(peer("key-b"), "peer.dispatch", task)
            .await,
        Err("command_conflict")
    );
    assert_eq!(actor.sessions.len(), 1);
    assert_eq!(
        actor
            .authorized_peer_work(
                peer("key-a"),
                "peer.stop",
                json!({"commandId":id,"version":2})
            )
            .await,
        Err("not_approved")
    );
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn peer_dispatch_approved_source_can_stop_after_scope_leaves() {
    let _isolated = EnvGuard::set("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let first = uuid::Uuid::new_v4().to_string();
    let second = uuid::Uuid::new_v4().to_string();
    actor
        .authorized_peer_work(peer("key"), "peer.dispatch", body(&first, "one"))
        .await
        .unwrap();
    assert_eq!(actor.sessions.len(), 1);
    let store = actor.runtime_store.clone();
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.profiles.remove("worker");
    store.set_peer_access_settings(&settings).await.unwrap();
    assert_eq!(
        actor
            .authorized_peer_work(
                peer("key"),
                "peer.events",
                json!({"commandId":first,"after":0})
            )
            .await,
        Err("profile_denied")
    );
    assert_eq!(
        actor
            .authorized_peer_work(peer("key"), "peer.dispatch", body(&first, "one"))
            .await,
        Err("profile_denied")
    );
    let stopped = actor
        .authorized_peer_work(
            peer("key"),
            "peer.stop",
            json!({"commandId":first,"version":2}),
        )
        .await
        .unwrap();
    assert_eq!(stopped["events"][0]["state"], "stopped");
    drain(actor).await;
    settings.profiles.insert(
        "worker".into(),
        profile_risks(&store.find_agent_profile("worker").await.unwrap().unwrap()),
    );
    store.set_peer_access_settings(&settings).await.unwrap();
    actor
        .authorized_peer_work(peer("key"), "peer.dispatch", body(&second, "two"))
        .await
        .unwrap();
    settings.project_ids.clear();
    store.set_peer_access_settings(&settings).await.unwrap();
    assert_eq!(
        actor
            .authorized_peer_work(
                peer("key"),
                "peer.events",
                json!({"commandId":second,"after":0})
            )
            .await,
        Err("not_approved")
    );
    let stopped = actor
        .authorized_peer_work(
            peer("key"),
            "peer.stop",
            json!({"commandId":second,"version":2}),
        )
        .await
        .unwrap();
    assert_eq!(stopped["events"][0]["state"], "stopped");
    store.revoke_peer_source("account", "source").await.unwrap();
    assert_eq!(
        actor
            .authorized_peer_work(
                peer("key"),
                "peer.stop",
                json!({"commandId":second,"version":3})
            )
            .await,
        Err("not_approved")
    );
    drain(actor).await;
}
