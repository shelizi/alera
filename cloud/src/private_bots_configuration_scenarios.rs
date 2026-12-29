//! The document of the synchronized Bots over the real HTTP surface. Both
//! private storage engines include this file.
use super::*;

const BOTS: &str = "/v1/configuration/bots";
const SETTINGS: &str = "/v1/configuration";

fn bots(purpose: &str, expected: Option<i64>) -> Value {
    json!({"operationId":Uuid::new_v4(),"expectedRevision":expected,
        "document":{"schemaVersion":1,
            "lead":{"id":"10000000-0000-4000-8000-000000000001","name":"Lead","purpose":purpose,
                "avatar":null,"pinned":false,
                "agent":{"provider":"codex","model":null,"effort":null}},
            "groupChat":{"asksFirst":true,"wakesADay":200}},
        "deviceName":"PC","summary":"2 settings"})
}
fn settings(expected: Option<i64>) -> Value {
    json!({"operationId":Uuid::new_v4(),"expectedRevision":expected,
        "document":{"schemaVersion":1,"shared":{},"desktop":{},"mobile":{}},
        "deviceName":"Old","summary":"Old client"})
}

impl Fixture {
    /// One source may send only eight of these requests in a row.
    async fn patiently(&self, request: reqwest::RequestBuilder) -> (u16, Value) {
        loop {
            let reply = request.try_clone().unwrap().send().await.unwrap();
            let status = reply.status().as_u16();
            if status != 429 {
                return (status, reply.json().await.unwrap());
            }
            sleep(Duration::from_secs(1)).await;
        }
    }
    async fn publish(&self, path: &str, body: &Value, token: &str) -> (u16, Value) {
        self.patiently(self.post(path, body.clone(), Some(token)))
            .await
    }
    async fn fetch(&self, path: &str, token: &str) -> (u16, Value) {
        let request = self.client.get(format!("{}{path}", self.base));
        self.patiently(request.bearer_auth(token)).await
    }
}

pub(super) async fn bots_have_revisions_of_their_own(f: Fixture) {
    let login = f.login("bots-runtime", "runtime").await;
    let token = access(&login);
    // A password alone reaches neither document.
    assert_eq!(f.fetch(BOTS, token).await.0, 403);
    assert_eq!(f.publish(BOTS, &bots("a", None), token).await.0, 403);
    f.approve(f.account, token, "bots-runtime", 1).await;
    assert_eq!(f.fetch(BOTS, token).await, (200, json!({"head":null})));

    let first = bots("Plan first.", None);
    let (status, saved) = f.publish(BOTS, &first, token).await;
    assert_eq!((status, &saved["revision"]), (200, &json!(1)));
    assert_eq!(saved["document"], first["document"]);
    // A lost reply is asked for again with the same operation.
    assert_eq!(f.publish(BOTS, &first, token).await, (200, saved.clone()));

    // An old client sees and changes only its own document.
    assert_eq!(f.fetch(SETTINGS, token).await, (200, json!({"head":null})));
    assert_eq!(f.publish(SETTINGS, &settings(None), token).await.0, 200);
    assert_eq!(f.publish(SETTINGS, &settings(Some(1)), token).await.0, 200);
    assert_eq!(f.fetch(BOTS, token).await.1["head"], saved);

    // Two computers that both changed it: the second one has to look again.
    assert_eq!(
        f.publish(BOTS, &bots("Check first.", Some(1)), token)
            .await
            .0,
        200
    );
    let (status, late) = f.publish(BOTS, &bots("Ask first.", Some(1)), token).await;
    assert_eq!(status, 409);
    assert_eq!(late["error"]["code"], "configuration_revision_conflict");

    let (_, history) = f.fetch(&format!("{BOTS}/history"), token).await;
    let revisions = history["revisions"].as_array().unwrap();
    assert_eq!(revisions.len(), 2);
    assert!(!history.to_string().contains("first."));
    let old = f.fetch(&format!("{BOTS}/revisions/1"), token).await;
    assert_eq!(old, (200, saved));
    assert_eq!(
        f.fetch(&format!("{SETTINGS}/revisions/2"), token).await.0,
        200
    );
    assert_eq!(f.fetch(&format!("{BOTS}/revisions/3"), token).await.0, 404);
}

pub(super) async fn bots_are_checked_and_belong_to_one_account(f: Fixture) {
    let _fixture = crate::local_credentials::LOGIN_FIXTURE_LOCK.lock().await;
    let login = f.login("bots-runtime", "runtime").await;
    let token = access(&login);
    f.approve(f.account, token, "bots-runtime", 1).await;
    let mut unknown = bots("secret-text", None);
    unknown["document"]["lead"]["memory"] = json!("notes");
    for body in [
        unknown,
        bots(&"secret-text".repeat(60), None),
        settings(None),
    ] {
        let (status, error) = f.publish(BOTS, &body, token).await;
        assert_eq!(status, 400);
        assert_eq!(error["error"]["code"], "invalid_bots_configuration");
        assert!(!error.to_string().contains("secret-text"));
    }
    // The settings keep refusing what is not theirs.
    assert_eq!(f.publish(SETTINGS, &bots("a", None), token).await.0, 400);
    assert_eq!(f.publish(BOTS, &bots("Mine", None), token).await.0, 200);

    let other = crate::local_credentials::add(
        &f.store,
        "second@example.test",
        "second fixture password".into(),
    )
    .await
    .unwrap();
    let auth = Auth::new(
        f.store.clone(),
        f.tokens.clone(),
        OAuthProviderRegistry::new(vec![]),
    );
    let second = auth
        .local_login(
            "second@example.test",
            "second fixture password".into(),
            "other-runtime".into(),
            ClientKind::Runtime,
            "Other",
        )
        .await
        .unwrap();
    let second = second.access_token;
    f.approve(other, &second, "other-runtime", 2).await;
    assert_eq!(f.fetch(BOTS, &second).await, (200, json!({"head":null})));
    assert_eq!(
        f.fetch(&format!("{BOTS}/revisions/1"), &second).await.0,
        404
    );
    f.store.revoke_account(f.account).await.unwrap();
    assert_eq!(f.fetch(BOTS, token).await.0, 401);
}
