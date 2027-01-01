//! Owner device management over the real HTTP surface. Both private storage
//! engines include this file, so they cannot come to behave differently.
use super::*;
use crate::relay::devices::test_proof;
use aws_lc_rs::agreement::{PrivateKey, X25519};

pub(super) fn private(seed: u8) -> PrivateKey {
    PrivateKey::from_private_key(&X25519, &[seed; 32]).unwrap()
}
pub(super) fn public(key: &PrivateKey) -> [u8; 32] {
    key.compute_public_key()
        .unwrap()
        .as_ref()
        .try_into()
        .unwrap()
}
pub(super) fn encoded(key: &PrivateKey) -> String {
    URL_SAFE_NO_PAD.encode(public(key))
}

pub(super) struct Actor<'a> {
    pub(super) id: &'a str,
    pub(super) token: String,
    pub(super) key: PrivateKey,
}
impl Fixture {
    /// Signs in below the HTTP layer, whose per-source limit allows only two
    /// logins in a row.
    async fn session(&self, id: &str, kind: &str) -> String {
        let auth = Auth::new(self.store.clone(), self.tokens.clone(), self.oauth.clone());
        let verifier = "a".repeat(43);
        let transaction = auth
            .create_transaction(
                serde_json::from_value(json!({"provider":"google",
                    "redirectUri":"http://127.0.0.1:43121/callback/google",
                    "codeChallenge":URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
                    "clientId":id,"clientKind":kind,"deviceName":id}))
                .unwrap(),
            )
            .await
            .unwrap();
        let transaction = serde_json::to_value(transaction).unwrap();
        let exchange = json!({"transactionId":transaction["transactionId"],
            "state":transaction["state"],"code":"fixture-authorization-code","codeVerifier":verifier});
        auth.exchange(serde_json::from_value(exchange).unwrap())
            .await
            .unwrap()
            .access_token
    }
    pub(super) async fn device<'a>(&self, id: &'a str, kind: &str, seed: u8) -> Actor<'a> {
        let token = self.session(id, kind).await;
        let key = private(seed);
        assert_eq!(self.key(&token, public(&key), 1).await.status(), 200);
        Actor { id, token, key }
    }
    pub(super) async fn approved<'a>(
        &self,
        id: &'a str,
        kind: &str,
        role: Role,
        seed: u8,
    ) -> Actor<'a> {
        let actor = self.device(id, kind, seed).await;
        self.store
            .set_policy(self.account, role, id, true, McpAccess::Off)
            .await
            .unwrap();
        actor
    }
    pub(super) async fn approve(&self, account: Uuid, token: &str, runtime: &str, seed: u8) {
        assert_eq!(
            self.key(token, public(&private(seed)), 1).await.status(),
            200
        );
        self.store
            .set_policy(account, Role::Runtime, runtime, true, McpAccess::Off)
            .await
            .unwrap();
    }
    pub(super) async fn read(&self, token: &str, path: &str) -> (u16, Value) {
        let response = self
            .client
            .get(format!("{}{path}", self.base))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        (
            response.status().as_u16(),
            response.json().await.unwrap_or_default(),
        )
    }
    async fn challenge(&self, token: &str) -> reqwest::Response {
        self.post("/v1/devices/challenge", json!({}), Some(token))
            .send()
            .await
            .unwrap()
    }
    /// The body a client holding `actor.key` would send.
    async fn signed(&self, actor: &Actor<'_>, change: [&str; 4]) -> Value {
        let challenge: Value = self.challenge(&actor.token).await.json().await.unwrap();
        let id = challenge["challengeId"].as_str().unwrap();
        let server = URL_SAFE_NO_PAD
            .decode(challenge["publicKey"].as_str().unwrap())
            .unwrap();
        let account = self.account.to_string();
        let [action, kind, target, value] = change;
        let fields = [id, &account, actor.id, action, kind, target, value];
        json!({"challengeId":id,"proof":test_proof(&actor.key, &server, &fields).unwrap(),
            "action":action,"kind":kind,"id":target,"value":value})
    }
    async fn send(&self, token: &str, body: Value) -> (u16, String) {
        let response = self
            .post("/v1/devices/change", body, Some(token))
            .send()
            .await
            .unwrap();
        let status = response.status().as_u16();
        let body: Value = response.json().await.unwrap_or_default();
        (status, body["error"]["code"].as_str().unwrap_or("").into())
    }
    pub(super) async fn change(&self, actor: &Actor<'_>, change: [&str; 4]) -> (u16, String) {
        let body = self.signed(actor, change).await;
        self.send(&actor.token, body).await
    }
    async fn listed(&self, token: &str) -> Vec<Value> {
        let response = self
            .client
            .get(format!("{}/v1/devices", self.base))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let mut list: Value = response.json().await.unwrap();
        serde_json::from_value(list["devices"].take()).unwrap()
    }
}
fn named<'a>(devices: &'a [Value], id: &str) -> &'a Value {
    devices.iter().find(|d| d["id"] == id).unwrap()
}
pub(super) fn ok() -> (u16, String) {
    (204, String::new())
}
fn refused(status: u16, code: &str) -> (u16, String) {
    (status, code.into())
}

pub(super) async fn owner_reviews_renames_disables_and_removes(f: Fixture) {
    // The first desktop needs nobody, whoever registered before it.
    let phone = f.device("phone", "mobile", 3).await;
    let desktop = f.device("desktop", "runtime", 7).await;
    let owner = f.approved("web-browser", "mobile", Role::Mobile, 1).await;
    let host = f.approved("host", "runtime", Role::Runtime, 2).await;
    let host_key = encoded(&host.key);

    let devices = f.listed(&owner.token).await;
    assert_eq!(devices.len(), 4);
    for (id, platform) in [
        ("phone", "phone"),
        ("web-browser", "web"),
        ("host", "desktop"),
    ] {
        assert_eq!(named(&devices, id)["platform"], platform);
    }
    assert_eq!(named(&devices, "phone")["approved"], false);
    assert_eq!(named(&devices, "phone")["publicKey"], encoded(&phone.key));
    // An approved Host stays listed while it is offline.
    assert_eq!(named(&devices, "host")["approved"], true);
    assert_eq!(named(&devices, "host")["online"], false);

    let reviewed = encoded(&phone.key);
    let other = encoded(&private(9));
    assert_eq!(
        f.change(&owner, ["approve", "mobile", "phone", &reviewed])
            .await,
        refused(403, "desktop_approval_required")
    );
    assert_eq!(
        f.change(&desktop, ["approve", "mobile", "phone", &other])
            .await,
        refused(409, "device_changed")
    );
    assert_eq!(
        f.change(&desktop, ["approve", "mobile", "phone", &reviewed])
            .await,
        ok()
    );
    assert_eq!(f.discover(&phone.token).await["runtimes"], json!([]));

    assert_eq!(
        f.change(&phone, ["rename", "runtime", "host", " 辦公室 "])
            .await,
        ok()
    );
    assert_eq!(
        f.change(&phone, ["rename", "mobile", "phone", "Phone"])
            .await,
        ok()
    );
    assert_eq!(f.grant(&phone.token, "host").await.status(), 200);
    assert_eq!(
        f.change(&owner, ["disable", "runtime", "host", ""]).await,
        ok()
    );
    assert_eq!(f.grant(&phone.token, "host").await.status(), 404);
    let devices = f.listed(&owner.token).await;
    assert_eq!(named(&devices, "host")["name"], "辦公室");
    assert_eq!(named(&devices, "host")["approved"], false);
    // Connecting again does not undo turning a Host off.
    assert_eq!(f.key(&host.token, public(&host.key), 1).await.status(), 200);
    let devices = f.listed(&owner.token).await;
    assert_eq!(named(&devices, "host")["approved"], false);
    assert_eq!(
        f.change(&desktop, ["approve", "runtime", "host", &host_key])
            .await,
        ok()
    );

    // One source may send 32 requests in a row, then five a second.
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    assert_eq!(
        f.change(&owner, ["remove", "runtime", "host", ""]).await,
        refused(400, "host_not_removable")
    );
    for action in ["disable", "remove"] {
        assert_eq!(
            f.change(&owner, [action, "mobile", "web-browser", ""])
                .await,
            refused(409, "own_device")
        );
    }
    assert_eq!(
        f.change(&owner, ["remove", "mobile", "phone", ""]).await,
        ok()
    );
    assert_eq!(f.challenge(&phone.token).await.status(), 401);
    assert_eq!(f.listed(&owner.token).await.len(), 3);
    assert_eq!(
        f.change(&owner, ["rename", "mobile", "phone", "Ghost"])
            .await,
        refused(409, "device_changed")
    );
}

pub(super) async fn changes_need_the_approved_key_and_not_just_a_session(f: Fixture) {
    let owner = f.approved("host", "runtime", Role::Runtime, 1).await;
    let intruder = f.device("intruder", "mobile", 4).await;
    let wanted = encoded(&intruder.key);
    let approve = ["approve", "mobile", "intruder", wanted.as_str()];

    // An unapproved device can neither list, start nor finish a change.
    assert_eq!(f.challenge(&intruder.token).await.status(), 403);
    let response = f
        .client
        .get(format!("{}/v1/devices", f.base))
        .bearer_auth(&intruder.token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 403);

    // Someone with the password who learned the approved device id signs in
    // under it, but does not hold that device's key.
    let stolen = Actor {
        id: "host",
        token: f.session("host", "runtime").await,
        key: private(4),
    };
    assert_eq!(
        f.change(&stolen, approve).await,
        refused(403, "invalid_device_proof")
    );

    // A captured proof covers one change, once, for one device.
    let body = f
        .signed(&owner, ["rename", "mobile", "intruder", "Guest"])
        .await;
    let mut altered = body.clone();
    altered["value"] = json!("Other");
    assert_eq!(
        f.send(&owner.token, altered).await,
        refused(403, "invalid_device_proof")
    );
    assert_eq!(
        f.send(&owner.token, body).await,
        refused(403, "invalid_device_proof")
    );
    let body = f.signed(&owner, approve).await;
    assert_eq!(
        f.send(&intruder.token, body).await,
        refused(403, "desktop_approval_required")
    );

    // Neither does a second desktop, nor the known one with another key.
    let second = f.device("second", "runtime", 4).await;
    assert_eq!(f.challenge(&second.token).await.status(), 403);
    assert_eq!(
        f.key(&stolen.token, public(&stolen.key), 2).await.status(),
        200
    );
    assert_eq!(f.challenge(&stolen.token).await.status(), 403);
    // The operator can start over; the next desktop is then the first again.
    assert!(f.store.forget_device_keys(f.account).await.unwrap());
    assert_eq!(
        f.key(&second.token, public(&second.key), 1).await.status(),
        200
    );
    assert_eq!(f.challenge(&second.token).await.status(), 200);
    assert_eq!(
        named(&f.listed(&second.token).await, "intruder")["approved"],
        false
    );
}

/// Someone who only knows the password can sign in as any kind of new device.
pub(super) async fn a_password_alone_reaches_no_configuration_or_device_id(f: Fixture) {
    let owner = f.approved("browser", "mobile", Role::Mobile, 1).await;
    let host = f.approved("host", "runtime", Role::Runtime, 2).await;
    let body = json!({"operationId":Uuid::new_v4(),"expectedRevision":null,
        "document":{"schemaVersion":1,"shared":{},"desktop":{},"mobile":{}},
        "deviceName":"Host","summary":"First"});
    let publish = async |token: &str| {
        f.post("/v1/configuration", body.clone(), Some(token))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    };
    // One source may send eight configuration requests in a row.
    let every = ["", "/history", "/revisions/1"].as_slice();
    for (id, kind, paths) in [
        ("new-host", "runtime", every),
        ("new-phone", "mobile", &every[..1]),
    ] {
        let intruder = f.device(id, kind, 5).await;
        for path in paths {
            let (status, body) = f
                .read(&intruder.token, &format!("/v1/configuration{path}"))
                .await;
            assert_eq!(status, 403);
            assert_eq!(body["error"]["code"], "relay_disabled");
        }
        if kind == "runtime" {
            assert_eq!(publish(&intruder.token).await, 403);
        }
        // Signing in under an approved id would pass for that device here.
        let (status, account) = f.read(&intruder.token, "/v1/account").await;
        assert_eq!(status, 200);
        let mut seen = account["runtimes"].as_array().unwrap().clone();
        seen.extend(account["mobileDevices"].as_array().unwrap().clone());
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0]["id"], id);
    }

    assert_eq!(publish(&host.token).await, 200);
    let (status, head) = f.read(&owner.token, "/v1/configuration").await;
    assert_eq!((status, &head["head"]["revision"]), (200, &json!(1)));
    let (_, account) = f.read(&owner.token, "/v1/account").await;
    assert_eq!(account["runtimes"].as_array().unwrap().len(), 2);
    assert_eq!(account["mobileDevices"].as_array().unwrap().len(), 2);

    let turn_off = ["disable", "runtime", "host", ""];
    assert_eq!(f.change(&owner, turn_off).await, ok());
    assert_eq!(f.read(&host.token, "/v1/configuration").await.0, 403);
}

impl Fixture {
    /// What a computer holding `key` would send along to ask for a grant.
    pub(super) async fn relay_proof(
        &self,
        (token, id, key): (&str, &str, &PrivateKey),
        runtime: &str,
        role: &str,
    ) -> Value {
        let response = self
            .post("/v1/relay/grants/challenge", json!({}), Some(token))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let challenge: Value = response.json().await.unwrap();
        let challenge_id = challenge["challengeId"].as_str().unwrap();
        let server = URL_SAFE_NO_PAD
            .decode(challenge["publicKey"].as_str().unwrap())
            .unwrap();
        let account = self.account.to_string();
        let fields = [challenge_id, &account, id, "relay-grant", runtime, role];
        json!({"challengeId":challenge_id,"proof":test_proof(key, &server, &fields).unwrap()})
    }
    pub(super) async fn grant_with(
        &self,
        token: &str,
        runtime: &str,
        proof: &Value,
    ) -> (u16, Value) {
        let body = json!({"runtimeId":runtime,"deviceProof":proof});
        let response = self
            .post("/v1/relay/grants", body, Some(token))
            .send()
            .await
            .unwrap();
        (response.status().as_u16(), response.json().await.unwrap())
    }
}
fn code((status, body): (u16, Value)) -> (u16, String) {
    (status, body["error"]["code"].as_str().unwrap_or("").into())
}

/// A computer that MCP clients may reach is more than its login.
pub(super) async fn an_external_computer_must_prove_its_key(f: Fixture) {
    let host = f.approved("host", "runtime", Role::Runtime, 2).await;
    f.store
        .set_policy(f.account, Role::Runtime, "host", true, McpAccess::Read)
        .await
        .unwrap();
    // Signed in with the password under the same ID, without the key.
    let thief = f.session("host", "runtime").await;
    for token in [&host.token, &thief] {
        assert_eq!(
            code(f.grant_with(token, "host", &Value::Null).await),
            refused(403, "device_proof_required")
        );
        assert_eq!(
            code(f.read(token, "/v1/configuration").await),
            refused(403, "device_proof_required")
        );
    }
    let forged = f
        .relay_proof((&thief, "host", &private(4)), "host", "runtime")
        .await;
    assert_eq!(
        code(f.grant_with(&thief, "host", &forged).await),
        refused(403, "invalid_device_proof")
    );

    let proof = f
        .relay_proof((&host.token, "host", &host.key), "host", "runtime")
        .await;
    // A captured proof is of no use to another login, nor a second time.
    assert_eq!(
        code(f.grant_with(&thief, "host", &proof).await),
        refused(403, "invalid_device_proof")
    );
    let proof = f
        .relay_proof((&host.token, "host", &host.key), "host", "runtime")
        .await;
    assert_eq!(f.grant_with(&host.token, "host", &proof).await.0, 200);
    assert_eq!(
        code(f.grant_with(&host.token, "host", &proof).await),
        refused(403, "invalid_device_proof")
    );
    // Only the login that proved the key passes as the computer.
    assert_eq!(f.read(&host.token, "/v1/configuration").await.0, 200);
    assert_eq!(
        code(f.read(&thief, "/v1/configuration").await),
        refused(403, "device_proof_required")
    );

    // A new key waits for an approval again, whatever was proven before.
    let proof = f
        .relay_proof((&host.token, "host", &host.key), "host", "runtime")
        .await;
    assert_eq!(
        f.key(&host.token, public(&private(9)), 2).await.status(),
        200
    );
    assert_eq!(f.grant_with(&host.token, "host", &proof).await.0, 404);
    assert_eq!(f.read(&host.token, "/v1/configuration").await.0, 403);
}

/// Alera 1.36 sends no proof, and keeps working while nothing external can
/// reach the computer.
pub(super) async fn an_older_computer_connects_without_a_proof(f: Fixture) {
    let host = f.approved("host", "runtime", Role::Runtime, 2).await;
    assert_eq!(f.grant(&host.token, "host").await.status(), 200);
    assert_eq!(f.read(&host.token, "/v1/configuration").await.0, 200);
    // A wrong proof is not the same as none.
    let forged = f
        .relay_proof((&host.token, "host", &private(4)), "host", "runtime")
        .await;
    assert_eq!(
        code(f.grant_with(&host.token, "host", &forged).await),
        refused(403, "invalid_device_proof")
    );
}
