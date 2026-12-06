//! Cross-process fixture. Uses the real account RPCs, SQLite RuntimeStore,
//! relay worker and mobile request dispatcher, with no real PTY or OS keyring.
use super::{
    actor_test_harness::{local_client, mobile_client, test_actor},
    ServerActor, ServerCommand,
};
use crate::terminal_host::alera_account::cloud_base_url::SERVER_ORIGIN_KEY;
use crate::terminal_host::client::{ClientFrame, ClientHandle};
use alera_core::runtime::RuntimeStore;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{timeout, Instant},
};

async fn rpc(
    actor: &mut ServerActor,
    inbox: &mut mpsc::UnboundedReceiver<ServerCommand>,
    output: &mut mpsc::UnboundedReceiver<ClientFrame>,
    client: u64,
    id: i64,
    method: &str,
    payload: Value,
) -> Value {
    actor
        .handle_line(
            client,
            json!({"id":id,"type":method,"payload":payload}).to_string(),
        )
        .await;
    timeout(Duration::from_secs(30), async {
        loop {
            tokio::select! {
                frame = output.recv() => {
                    let value = frame.expect("local fixture client disconnected").as_json();
                    if let Some(value) = value.filter(|v| v["id"] == id) {
                        assert_eq!(value["ok"], true, "{method} failed: {}", value["error"]["code"]);
                        return value["payload"].clone();
                    }
                }
                command = inbox.recv() => actor.handle(command.unwrap()).await,
            }
        }
    }).await.expect("local fixture RPC deadline")
}

async fn until(
    actor: &mut ServerActor,
    inbox: &mut mpsc::UnboundedReceiver<ServerCommand>,
    deadline: Duration,
    predicate: impl Fn(&ServerActor) -> bool,
) {
    let end = Instant::now() + deadline;
    loop {
        if predicate(actor) {
            return;
        }
        assert!(Instant::now() < end, "fixture state deadline");
        if let Ok(Some(command)) = timeout(Duration::from_millis(100), inbox.recv()).await {
            actor.handle(command).await;
        }
    }
}
fn mark(dir: &Path, name: &str, value: &Value) {
    let temp = dir.join(format!("{name}.tmp"));
    std::fs::write(&temp, serde_json::to_vec(value).unwrap()).unwrap();
    std::fs::rename(temp, dir.join(name)).unwrap();
}

#[tokio::test]
#[ignore = "run tool/testing/private_relay_integration.mjs"]
async fn private_cloud_host_interop_fixture() {
    let shared = PathBuf::from(
        std::env::var_os("ALERA_PRIVATE_RELAY_FIXTURE_DIR").expect("fixture directory"),
    );
    let config: Value =
        serde_json::from_slice(&std::fs::read(shared.join("cloud.json")).unwrap()).unwrap();
    let origin = config["origin"].as_str().unwrap();
    assert!(origin.starts_with("http://127.0.0.1:"));
    let runtime_id = config["runtimeId"].as_str().unwrap();
    assert!(uuid::Uuid::parse_str(runtime_id).is_ok());
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    store.set_metadata(SERVER_ORIGIN_KEY, origin).await.unwrap();
    store
        .set_metadata("runtime.identity.id", runtime_id)
        .await
        .unwrap();
    drop(store);

    let (desktop, mut desktop_out) = ClientHandle::test_channels();
    let (paired, mut paired_out) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([
            (1, local_client(desktop)),
            (2, mobile_client(paired, "phone")),
        ]),
        HashMap::new(),
    )
    .await;
    Arc::get_mut(&mut actor.account_push.service)
        .unwrap()
        .isolate_test_credentials();
    assert_eq!(actor.account_push.service.base_url(), origin);
    let (tx, mut inbox) = mpsc::unbounded_channel();
    actor.inbox = tx;
    assert!(!actor.account_push.private_cloud_enabled);
    let enabled = json!({"enabled":true,"expectedOrigin":origin});
    let status = rpc(
        &mut actor,
        &mut inbox,
        &mut desktop_out,
        1,
        1,
        "privateCloud.setEnabled",
        enabled.clone(),
    )
    .await;
    assert_eq!(status["relayStatus"]["state"], "sign_in_required");

    // Real desktop PKCE transaction / loopback callback / code exchange.
    // Only the test cloud's provider exchange is fake; never visit identity.test.
    let auth = rpc(
        &mut actor,
        &mut inbox,
        &mut desktop_out,
        1,
        2,
        "account.signIn.start",
        json!({"provider":"google"}),
    )
    .await;
    let url = url::Url::parse(auth["authorizationUrl"].as_str().unwrap()).unwrap();
    assert_eq!(url.host_str(), Some("identity.test"));
    let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
    let mut callback = url::Url::parse(&query["redirect_uri"]).unwrap();
    assert_eq!(callback.host_str(), Some("127.0.0.1"));
    callback
        .query_pairs_mut()
        .append_pair("state", &query["state"])
        .append_pair("code", "fixture-authorization-code");
    let page = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .get(callback)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!page.contains("alera.build"));
    until(&mut actor, &mut inbox, Duration::from_secs(30), |a| {
        a.account_push.cloud_jobs == 0 && a.account_push.relay_status["state"] == "blocked"
    })
    .await;
    let local = actor
        .account_push
        .service
        .local_account()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(local.account_id, config["accountId"]);
    mark(
        &shared,
        "runtime-pending.json",
        &json!({"runtimeId":runtime_id}),
    );
    until(&mut actor, &mut inbox, Duration::from_secs(15), |_| {
        shared.join("runtime-approved.json").is_file()
    })
    .await;

    rpc(
        &mut actor,
        &mut inbox,
        &mut desktop_out,
        1,
        3,
        "privateCloud.setEnabled",
        enabled,
    )
    .await;
    until(&mut actor, &mut inbox, Duration::from_secs(25), |a| {
        a.account_push.relay_status["state"] == "connected"
    })
    .await;
    let enrollment = rpc(
        &mut actor,
        &mut inbox,
        &mut paired_out,
        2,
        4,
        "mobile.cloudEnrollment.create",
        json!({}),
    )
    .await;
    assert_eq!(enrollment["cloudBaseUrl"], origin);
    assert_eq!(enrollment["runtimeId"], runtime_id);
    // The one-use code stays inside the temporary fixture directory.
    mark(&shared, "enrollment.json", &enrollment);
    println!("PRIVATE_HOST_READY: real account exchange, approval and enrollment");

    // Process real relay commands with the same dispatcher as the live Host.
    // Count successful authenticated peers, including replacement connections.
    let mut seen = std::collections::HashSet::new();
    let end = Instant::now() + Duration::from_secs(185);
    while !shared.join("mobile-done.json").is_file() {
        assert!(Instant::now() < end, "mobile fixture deadline");
        if let Ok(Some(command)) = timeout(Duration::from_millis(100), inbox.recv()).await {
            actor.handle(command).await;
        }
        for (id, client) in &actor.clients {
            if client.authenticated && client.relay_client_id.is_some() {
                seen.insert(*id);
            }
        }
        while desktop_out.try_recv().is_ok() {}
        while paired_out.try_recv().is_ok() {}
    }
    assert!(
        seen.len() >= 2,
        "reconnect did not authenticate a new actor peer"
    );
    until(&mut actor, &mut inbox, Duration::from_secs(12), |a| {
        a.clients.values().all(|c| c.relay_client_id.is_none())
    })
    .await;
    rpc(
        &mut actor,
        &mut inbox,
        &mut desktop_out,
        1,
        5,
        "privateCloud.setEnabled",
        json!({"enabled":false,"expectedOrigin":origin}),
    )
    .await;
    assert!(!actor.account_push.private_cloud_enabled);
    assert!(actor.account_push.relay_task.is_none());
    assert!(
        actor.clients.contains_key(&2),
        "local pairing must survive relay disable"
    );
    // Explicit opt-in is needed again to sign out from this server.
    rpc(
        &mut actor,
        &mut inbox,
        &mut desktop_out,
        1,
        6,
        "privateCloud.setEnabled",
        json!({"enabled":true,"expectedOrigin":origin}),
    )
    .await;
    rpc(
        &mut actor,
        &mut inbox,
        &mut desktop_out,
        1,
        7,
        "account.signOut",
        json!({}),
    )
    .await;
    assert!(actor
        .account_push
        .service
        .local_account()
        .await
        .unwrap()
        .is_none());
    rpc(
        &mut actor,
        &mut inbox,
        &mut desktop_out,
        1,
        8,
        "privateCloud.setEnabled",
        json!({"enabled":false,"expectedOrigin":origin}),
    )
    .await;
    mark(
        &shared,
        "host-done.json",
        &json!({"authenticatedConnections":seen.len()}),
    );
    println!(
        "PRIVATE_HOST_OK: reconnect, revoked peer removed, local pairing preserved, signed out"
    );
}
