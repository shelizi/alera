use super::*;
use crate::terminal_host::client::ClientFrame;
use crate::terminal_host::server::actor_test_harness::{mobile_client, test_actor};
use crate::terminal_host::server::mobile_gateway_surface::MOBILE_HELLO_CAPABILITIES;
use crate::terminal_host::server::{ClientState, ServerActor};
use alera_core::runtime::{MobileDevice, MobileDevicePermission};
use tokio::sync::mpsc::UnboundedReceiver;

const PHONE: u64 = 3;
const DESKTOP: u64 = 1;

struct Fixture {
    dir: tempfile::TempDir,
    actor: ServerActor,
    phone: UnboundedReceiver<ClientFrame>,
}

fn question(id: i64) -> String {
    json!({"id": id, "type": REQUEST, "payload": {}}).to_string()
}

/// A phone that may control Bots, with Agents nobody has to search for.
async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let (desktop, _) = ClientHandle::test_channels();
    let (handle, phone) = ClientHandle::test_channels();
    let clients = HashMap::from([
        (DESKTOP, ClientState::local(desktop, true)),
        (PHONE, mobile_client(handle.clone(), "phone")),
    ]);
    let actor = test_actor(&dir, clients, HashMap::new()).await;
    let store = actor.runtime_store.clone();
    store
        .upsert_mobile_device(MobileDevice {
            id: "phone".into(),
            display_name: "Phone".into(),
            token_hash: "hash".into(),
            public_key_b64: None,
            permission: MobileDevicePermission::FullControl,
            paired_at: Utc::now(),
            last_seen_at: None,
            last_ip: None,
            revoked_at: None,
        })
        .await
        .unwrap();
    let mut fixture = Fixture { dir, actor, phone };
    let stored = fixture.save(ManagementMobileAccess::Control).await;
    let desk = &fixture.actor.access_desk;
    desk.admit(PHONE, handle, store, "phone".into(), false);
    desk.test_found(stored.revision, vec![ManagementProvider::Codex]);
    fixture
}

impl Fixture {
    async fn save(&mut self, mode: ManagementMobileAccess) -> ManagementPreferencesSnapshot {
        let mut stored = self
            .actor
            .runtime_store
            .management_preferences()
            .await
            .unwrap();
        stored.preferences.mobile_access = mode;
        let payload = json!({
            "expectedRevision": stored.revision,
            "preferences": stored.preferences,
        });
        let saved = self
            .actor
            .handle_management_agent_request(DESKTOP, "managementAgent.setPreferences", &payload)
            .await
            .unwrap();
        serde_json::from_value(saved).unwrap()
    }

    async fn heard(&mut self) -> Value {
        let frame = tokio::time::timeout(Duration::from_secs(20), self.phone.recv())
            .await
            .expect("the phone hears something")
            .unwrap();
        let frame = match frame {
            ClientFrame::OrderedControl { frame, .. } => *frame,
            frame => frame,
        };
        match frame {
            ClientFrame::Json(value) => value,
            _ => panic!("expected a JSON message"),
        }
    }

    /// The Host itself does nothing here, as if it were held up.
    async fn asked(&mut self, id: i64) -> Value {
        assert!(self.actor.access_desk.ask(PHONE, &question(id)));
        let answer = self.heard().await;
        assert_eq!(answer["id"], id);
        answer
    }
}

fn changed() -> Value {
    json!({"event": "managementAccessChanged", "payload": {}})
}

#[test]
fn only_a_complete_question_about_access_is_taken() {
    assert_eq!(question_id(&question(7)), Some(7));
    for line in [
        json!({"id": 7, "type": "mobile.management.sessions", "payload": {}}),
        json!({"id": 7, "type": "mobile.management.prompt", "payload": {"text": REQUEST}}),
        json!({"id": 7, "type": REQUEST, "payload": {"more": true}}),
        json!({"id": 7, "type": REQUEST}),
        json!({"type": REQUEST, "payload": {}}),
    ] {
        assert_eq!(question_id(&line.to_string()), None, "{line}");
    }
    assert_eq!(question_id(REQUEST), None);
}

#[tokio::test]
async fn the_answer_is_the_one_the_host_gives() {
    let mut fixture = fixture().await;
    for (id, mode) in [
        ManagementMobileAccess::Review,
        ManagementMobileAccess::ReadOnly,
        ManagementMobileAccess::Disabled,
    ]
    .into_iter()
    .enumerate()
    {
        let stored = fixture.save(mode).await;
        assert_eq!(fixture.heard().await, changed());
        let desk = fixture.actor.access_desk.clone();
        desk.test_found(stored.revision, vec![ManagementProvider::Codex]);
        let answer = fixture.asked(id as i64).await;
        let own = fixture
            .actor
            .handle_mobile_management_request(PHONE, REQUEST, &json!({}))
            .await
            .unwrap();
        assert_eq!(answer["ok"], true);
        assert_eq!(answer["payload"], own);
        assert_eq!(own["mode"], json!(mode));
    }
}

#[tokio::test]
async fn a_blocked_database_delays_neither_the_answer_nor_taking_access_back() {
    let mut fixture = fixture().await;
    let store = fixture.actor.runtime_store.clone();
    assert_eq!(fixture.asked(1).await["payload"]["mode"], "control");
    let stored = store.management_preferences().await.unwrap();
    let mut held = Vec::new();
    for _ in 0..store.pool().options().get_max_connections() {
        held.push(store.pool().acquire().await.unwrap());
    }
    assert_eq!(fixture.asked(2).await["payload"]["mode"], "control");

    let mut disabled = stored;
    disabled.revision += 1;
    disabled.preferences.mobile_access = ManagementMobileAccess::Disabled;
    fixture.actor.access_desk.saved(&disabled);
    assert_eq!(fixture.heard().await, changed());
    assert_eq!(fixture.asked(3).await["payload"]["enabled"], false);
}

#[tokio::test]
async fn nothing_is_claimed_before_the_device_was_looked_up() {
    let mut fixture = fixture().await;
    let store = fixture.actor.runtime_store.clone();
    let mut held = Vec::new();
    for _ in 0..store.pool().options().get_max_connections() {
        held.push(store.pool().acquire().await.unwrap());
    }
    // Clients take this for no answer, not for a refusal.
    let answer = fixture.asked(1).await;
    assert_eq!(answer["ok"], false);
    assert!(answer
        .to_string()
        .contains("Management preferences unavailable."));
}

#[tokio::test]
async fn a_revoked_device_is_refused_and_then_forgotten() {
    let mut fixture = fixture().await;
    assert_eq!(fixture.asked(1).await["ok"], true);
    // Another program can do this while the Host runs.
    let store = fixture.actor.runtime_store.clone();
    store.revoke_mobile_device("phone").await.unwrap();
    let refused = fixture.asked(2).await;
    assert_eq!(refused["ok"], false);
    assert!(refused.to_string().contains("not authorized"));

    assert!(fixture.actor.access_desk.ask(PHONE, &question(3)));
    fixture
        .actor
        .handle_request(DESKTOP, "mobile.device.revoke", &json!({"id": "phone"}))
        .await
        .unwrap();
    // Nothing keeps the connection open.
    assert!(!fixture.actor.access_desk.ask(PHONE, &question(4)));
    assert!(!fixture.actor.clients.contains_key(&PHONE));
    while let Some(frame) = fixture.phone.recv().await {
        drop(frame);
    }
}

#[tokio::test]
async fn only_a_client_that_signed_in_is_answered() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _phone) = ClientHandle::test_channels();
    let mut client = mobile_client(handle, "relay");
    client.relay_client_id = Some("relay".into());
    client.authenticated = false;
    let clients = HashMap::from([(PHONE, client)]);
    let mut actor = test_actor(&dir, clients, HashMap::new()).await;
    assert!(!actor.access_desk.ask(PHONE, &question(1)));
    let hello = json!({
        "deviceId": "relay",
        "deviceToken": "",
        "relayClientId": "relay",
        "protocolVersion": crate::mobile_access::MOBILE_PROTOCOL_VERSION,
    });
    actor.handle_mobile_hello(PHONE, &hello).await.unwrap();
    assert!(actor.access_desk.ask(PHONE, &question(2)));
    actor.dispose_client(PHONE).await;
    assert!(!actor.access_desk.ask(PHONE, &question(3)));
}

#[tokio::test]
async fn agents_are_searched_for_behind_the_answer() {
    let mut fixture = fixture().await;
    let missing = fixture.dir.path().join("missing");
    let mut stored = fixture
        .actor
        .runtime_store
        .management_preferences()
        .await
        .unwrap();
    for provider in ManagementProvider::ALL {
        let program = format!(
            "{}{}",
            provider.launch_preset().executable,
            std::env::consts::EXE_SUFFIX
        );
        let program = missing.join(program).display().to_string();
        stored.preferences.adapter_paths.insert(provider, program);
    }
    let stored = fixture
        .actor
        .runtime_store
        .compare_and_set_management_preferences(stored.revision, stored.preferences)
        .await
        .unwrap();
    fixture.actor.access_desk.state().installed = Some(Installed {
        at: Instant::now(),
        revision: stored.revision - 1,
        paths: stored.preferences.adapter_paths,
        agents: vec![ManagementProvider::Claude],
    });
    assert_eq!(
        fixture.asked(1).await["payload"]["providers"],
        json!(["claude"])
    );
    // The search found something else, so the phone asks again.
    assert_eq!(fixture.heard().await, changed());
    assert_eq!(fixture.asked(2).await["payload"]["providers"], json!([]));
}

#[tokio::test]
async fn saving_the_same_settings_tells_nobody() {
    let mut fixture = fixture().await;
    fixture.save(ManagementMobileAccess::Control).await;
    assert!(fixture.phone.try_recv().is_err());
}

#[test]
fn a_phone_learns_that_it_hears_of_changes() {
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&"mobileManagementAccessEventsV1"));
}
