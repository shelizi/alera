#![cfg(test)]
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
    // The whole fixture is one future on a 2 MiB test stack.
    Box::pin(actor.handle_line(
        client,
        json!({"id":id,"type":method,"payload":payload}).to_string(),
    ))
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
                command = inbox.recv() => Box::pin(actor.handle(command.unwrap())).await,
            }
        }
    }).await.expect("local fixture RPC deadline")
}

/// Exercise the same local-only RPCs used by the GPUI bridge; the
/// original Classic settings RPC writes the authoritative local setting.
async fn publish_desktop_preference(
    actor: &mut ServerActor,
    inbox: &mut mpsc::UnboundedReceiver<ServerCommand>,
    output: &mut mpsc::UnboundedReceiver<ClientFrame>,
    origin: &str,
    account: &str,
    font_size: u64,
    expected_head: Option<u64>,
    first_id: i64,
) {
    rpc(
        actor,
        inbox,
        output,
        1,
        first_id,
        "configuration.settings.update",
        json!({"settings":{"terminal":{"fontSize":font_size}}}),
    )
    .await;
    let review = rpc(
        actor,
        inbox,
        output,
        1,
        first_id + 1,
        "configuration.cloud.nativeReview",
        json!({"accountId":account,"expectedOrigin":origin,"operation":{}}),
    )
    .await;
    assert_eq!(review["headRevision"].as_u64(), expected_head);
    assert_eq!(review["pending"], false);
    let choices: serde_json::Map<String, Value> = review["differences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["path"].as_str().unwrap().to_owned(), json!("local")))
        .collect();
    assert_eq!(
        choices.get("/desktop/settings/terminal/fontSize"),
        Some(&json!("local"))
    );
    let applied = rpc(
        actor,
        inbox,
        output,
        1,
        first_id + 2,
        "configuration.cloud.nativeApply",
        json!({"accountId":account,"expectedOrigin":origin,"operation":{
            "fingerprint":review["fingerprint"],"reviewStamp":review["reviewStamp"],
            "headRevision":review["headRevision"],"sourceRevision":review["sourceRevision"],
            "choices":choices,"upload":true,
        }}),
    )
    .await;
    assert_eq!(applied["localApplied"], true);
    assert_eq!(applied["pending"], false);
    let shared = rpc(
        actor,
        inbox,
        output,
        1,
        first_id + 3,
        "desktopSettings.get",
        json!({}),
    )
    .await;
    assert_eq!(
        shared["values"]["terminal.fontSize"].as_f64(),
        Some(font_size as f64)
    );
    let head = rpc(
        actor,
        inbox,
        output,
        1,
        first_id + 4,
        "configuration.cloud.head",
        json!({"accountId":account,"expectedOrigin":origin}),
    )
    .await;
    assert_eq!(head["head"]["revision"], expected_head.unwrap_or(0) + 1);
    assert_eq!(
        head["head"]["document"]["desktop"]["settings"]["terminal"]["fontSize"],
        font_size
    );
    if expected_head == Some(2) {
        assert_eq!(
            head["head"]["document"]["mobile"]["dictation"]["language"],
            "ja"
        );
    }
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
        assert!(
            Instant::now() < end,
            "fixture state deadline (relay state: {}, cloud jobs: {}, gateway: {})",
            actor.account_push.relay_status["state"],
            actor.account_push.cloud_jobs,
            actor.mobile_gateway.is_some()
        );
        if let Ok(Some(command)) = timeout(Duration::from_millis(100), inbox.recv()).await {
            Box::pin(actor.handle(command)).await;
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
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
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
    // The production Relay worker now requires the mobile gateway to be
    // active. Bind a real, isolated loopback listener rather than bypassing
    // that consent/access guard or exposing a LAN port.
    let gateway = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    actor.mobile_gateway = Some(
        crate::terminal_host::mobile_gateway::spawn_mobile_gateway_accept_loop(
            gateway,
            actor.inbox.clone(),
            actor.next_client_id.clone(),
            None,
            actor.access_desk.clone(),
        ),
    );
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
        a.account_push.cloud_jobs == 0 && a.account_push.relay_status["state"] == "connected"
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
    // Use only the disposable Runtime's preferences; no real workspace data.
    publish_desktop_preference(
        &mut actor,
        &mut inbox,
        &mut desktop_out,
        origin,
        &local.account_id,
        18,
        None,
        100,
    )
    .await;
    println!("PRIVATE_PREFERENCES_DESKTOP_V1: native review/publish and shared local readback");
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
    let end = Instant::now() + Duration::from_secs(250);
    let mut preferences_verified = false;
    let mut phone_approved = false;
    while !shared.join("mobile-done.json").is_file() {
        if !preferences_verified && shared.join("mobile-preferences-published.json").is_file() {
            // Refill the same-source configuration admission bucket. Keep
            // production rate limits enabled in this end-to-end test.
            tokio::time::sleep(Duration::from_secs(6)).await;
            publish_desktop_preference(
                &mut actor,
                &mut inbox,
                &mut desktop_out,
                origin,
                &local.account_id,
                20,
                Some(2),
                110,
            )
            .await;
            mark(
                &shared,
                "host-preferences-done.json",
                &json!({"revision":3}),
            );
            preferences_verified = true;
            println!("PRIVATE_PREFERENCES_DESKTOP_V3: phone preference preserved");
        }
        if !phone_approved && shared.join("mobile-pending.json").is_file() {
            // The desktop reviews the phone, as its owner would.
            let report = rpc(
                &mut actor,
                &mut inbox,
                &mut desktop_out,
                1,
                30,
                "account.devices.list",
                json!({}),
            )
            .await;
            assert_eq!(report["approved"], true);
            let devices = report["devices"].as_array().unwrap();
            let phone = devices.iter().find(|d| d["kind"] == "mobile").unwrap();
            assert_eq!(phone["approved"], false);
            assert_eq!(phone["platform"], "phone");
            assert_eq!(phone["fingerprint"].as_str().unwrap().len(), 64);
            rpc(
                &mut actor,
                &mut inbox,
                &mut desktop_out,
                1,
                31,
                "account.devices.change",
                json!({"action":"approve","kind":"mobile","id":phone["id"],"value":phone["publicKey"]}),
            )
            .await;
            mark(&shared, "mobile-approved.json", &json!({}));
            phone_approved = true;
            println!("PRIVATE_HOST_APPROVED_PHONE");
        }
        assert!(Instant::now() < end, "mobile fixture deadline");
        if let Ok(Some(command)) = timeout(Duration::from_millis(100), inbox.recv()).await {
            Box::pin(actor.handle(command)).await;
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
        preferences_verified,
        "desktop and mobile configuration interop did not complete"
    );
    assert!(
        seen.len() >= 4,
        "reconnect did not authenticate a new actor peer"
    );
    let health = &actor.account_push.relay_status["diagnostics"];
    assert_eq!(health["outages"], 1);
    assert_eq!(health["recovered"], 1);
    assert_eq!(health["recovering"], false);
    assert!(health["recoveryAttempts"].as_u64().unwrap() >= 1);
    let runtime_recovery_ms = health["lastRecoveryMillis"].as_u64().unwrap();
    println!("PRIVATE_HOST_AUTORECOVERY_OK: {} ms", runtime_recovery_ms);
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
        &json!({"authenticatedConnections":seen.len(),"configurationRevisions":3,"runtimeRecoveryMs":runtime_recovery_ms}),
    );
    println!(
        "PRIVATE_HOST_OK: reconnect, revoked peer removed, local pairing preserved, signed out"
    );
    if let Some(gateway) = actor.mobile_gateway.take() {
        gateway.abort();
        let _ = gateway.await;
    }
}
