//! Two computers with one account, and a small server in this process.
use super::super::cloud_base_url::PRIVATE_CLOUD_CONSENT_KEY;
use super::super::credential_store::StoredAccountCredential;
use super::{AccessSession, AleraAccountService, LeadAgents};
use alera_core::runtime::{LeadAgent, LocalAleraAccount, ManagementBot, RuntimeStore};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[derive(Default)]
struct Shared {
    revisions: Vec<Value>,
    /// Older than the endpoint.
    old: bool,
    /// Keeps an upload, but its answer gets lost.
    lose_answer: bool,
}

struct Cloud {
    base: String,
    shared: Arc<Mutex<Shared>>,
}

fn answer(shared: &mut Shared, request: &str, body: &[u8]) -> (u16, Value) {
    let error = |status, code: &str| (status, json!({"error":{"code":code,"message":code}}));
    if shared.old {
        return (404, Value::Null);
    }
    let head = shared.revisions.last().cloned();
    if request.starts_with("GET /v1/configuration/bots ") {
        return (200, json!({"head":head}));
    }
    if request.starts_with("GET /v1/configuration/bots/history ") {
        return (200, json!({"revisions":shared.revisions}));
    }
    if let Some(rest) = request.strip_prefix("GET /v1/configuration/bots/revisions/") {
        let number = rest.split(' ').next().unwrap().parse::<usize>().unwrap();
        return match shared.revisions.get(number - 1) {
            Some(known) => (200, known.clone()),
            None => error(404, "configuration_not_found"),
        };
    }
    assert!(
        request.starts_with("POST /v1/configuration/bots "),
        "{request}"
    );
    let body: Value = serde_json::from_slice(body).unwrap();
    let known = |row: &&Value| row["operationId"] == body["operationId"];
    if let Some(known) = shared.revisions.iter().find(known) {
        return (200, known.clone());
    }
    let head = head.map_or(Value::Null, |head| head["revision"].clone());
    if body["expectedRevision"] != head {
        return error(409, "configuration_revision_conflict");
    }
    let mut saved = body;
    saved["revision"] = json!(shared.revisions.len() + 1);
    shared.revisions.push(saved.clone());
    if std::mem::take(&mut shared.lose_answer) {
        return error(503, "unavailable");
    }
    (200, saved)
}

impl Cloud {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let shared = Arc::new(Mutex::new(Shared::default()));
        let state = shared.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let mut socket = BufReader::new(socket);
                let mut first = String::new();
                socket.read_line(&mut first).await.unwrap();
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    if socket.read_line(&mut header).await.unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                    let (name, value) = header.split_once(':').unwrap();
                    if name.eq_ignore_ascii_case("content-length") {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                socket.read_exact(&mut body).await.unwrap();
                let (status, reply) = answer(&mut state.lock().unwrap(), &first, &body);
                let reply = if reply.is_null() {
                    String::new()
                } else {
                    reply.to_string()
                };
                let reply = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
                socket.get_mut().write_all(reply.as_bytes()).await.unwrap();
            }
        });
        Self { base, shared }
    }

    fn head(&self) -> Value {
        let shared = self.shared.lock().unwrap();
        shared.revisions.last().cloned().unwrap_or_default()
    }
}

struct Computer {
    _dir: tempfile::TempDir,
    store: RuntimeStore,
    service: AleraAccountService,
    agents: LeadAgents,
}

fn agent(provider: &str, model: Option<&str>) -> LeadAgent {
    LeadAgent {
        provider: provider.into(),
        model: model.map(str::to_owned),
        effort: None,
    }
}

impl Computer {
    async fn new(cloud: &Cloud, purpose: Option<&str>, installed: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let (path, base) = (dir.path().to_path_buf(), cloud.base.clone());
        let service = AleraAccountService::with_base_url(path, store.clone(), base.clone()).await;
        let mut service = service.unwrap();
        service.isolate_test_credentials();
        store
            .set_metadata(PRIVATE_CLOUD_CONSENT_KEY, &base)
            .await
            .unwrap();
        let later = Utc::now() + Duration::hours(1);
        let account = LocalAleraAccount {
            account_id: "account".into(),
            email: "user@example.test".into(),
            providers: vec![],
            runtime_id: service.runtime_id().into(),
            cloud_base_url: base,
            signed_in_at: Utc::now(),
            access_token_expires_at: later,
            push_subscription_count: 0,
        };
        store.set_alera_account(&account).await.unwrap();
        let credential = StoredAccountCredential {
            account_id: Some("account".into()),
            refresh_token: "fixture".into(),
            relay_private_key_b64: None,
            relay_key_version: 1,
        };
        service.credentials.save(&credential).await.unwrap();
        *service.session.lock().await = Some(AccessSession {
            token: "fixture".into(),
            expires_at: later,
        });
        if let Some(purpose) = purpose {
            let id = uuid::Uuid::new_v4().to_string();
            let bot = ManagementBot {
                id: id.clone(),
                name: "Lead".into(),
                purpose: purpose.into(),
                shares_purpose: Some(true),
                ..ManagementBot::default()
            };
            let added = store.edit_management_bots(None, move |all| {
                all.bots.push(bot);
                Ok(())
            });
            added.await.unwrap();
            store.save_room_lead(&id, false).await.unwrap();
        }
        let agents = LeadAgents {
            in_use: purpose.map(|_| agent(installed[0], None)),
            installed: installed.iter().map(|&name| name.into()).collect(),
            models: BTreeMap::new(),
        };
        Self {
            _dir: dir,
            store,
            service,
            agents,
        }
    }

    async fn review(&self, payload: Value) -> Value {
        let review = self
            .service
            .review_lead_settings("account", payload, &self.agents);
        review.await.unwrap()
    }

    async fn apply(&self, payload: Value) -> anyhow::Result<Value> {
        let apply = self
            .service
            .apply_lead_settings("account", payload, &self.agents);
        apply.await
    }

    /// Reviews and takes one side for everything.
    async fn take(&self, side: &str) -> Value {
        let review = self.review(json!({})).await;
        self.apply(everything(&review, side)).await.unwrap()
    }

    async fn purpose(&self) -> String {
        let settings = self.store.lead_settings("account").await.unwrap();
        settings.lead.unwrap().purpose
    }
}

fn everything(review: &Value, side: &str) -> Value {
    let items = review["items"].as_array().unwrap();
    let choices: BTreeMap<&str, &str> = items
        .iter()
        .map(|item| (item["id"].as_str().unwrap(), side))
        .collect();
    json!({"reviewStamp":review["reviewStamp"],"revision":review["revision"],"choices":choices,
        "sharePurpose":true,"confirmed":["purpose","asksFirst"],"upload":true})
}

fn item<'a>(review: &'a Value, id: &str) -> &'a Value {
    let items = review["items"].as_array().unwrap();
    items.iter().find(|item| item["id"] == id).unwrap()
}

#[tokio::test]
async fn two_computers_end_with_one_lead_each_and_the_same_instructions() {
    let cloud = Cloud::start().await;
    let one = Computer::new(&cloud, Some("Text of one"), &["claude"]).await;
    let two = Computer::new(&cloud, Some("Text of two"), &["claude"]).await;
    let review = one.review(json!({})).await;
    assert_eq!(
        (&review["firstSync"], &review["headRevision"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(review["purpose"]["text"], "Text of one");
    let done = one.apply(everything(&review, "local")).await.unwrap();
    assert_eq!(
        (&done["uploaded"], &done["pending"]),
        (&json!(true), &json!(false))
    );

    let before = two.store.management_bots().await.unwrap();
    assert_eq!(
        two.service.lead_settings_news().await.unwrap()["revision"],
        1
    );
    let review = two.review(json!({})).await;
    let purpose = item(&review, "purpose");
    assert_eq!(purpose["change"], "both");
    assert_eq!(purpose["suggested"], Value::Null);
    assert_eq!(review["items"].as_array().unwrap().len(), 1);
    let done = two.apply(everything(&review, "shared")).await.unwrap();
    assert_eq!(done["botChanged"], true);
    assert_eq!(two.purpose().await, "Text of one");
    let after = two.store.management_bots().await.unwrap();
    assert_eq!(after.bots.len(), 1);
    assert_eq!(after.bots[0].id, before.bots[0].id);
    assert_eq!(after.bots[0].session_ids, before.bots[0].session_ids);
    let ids = |computer: &Computer| computer.store.clone();
    let of = |store: RuntimeStore| async move { store.lead_settings("account").await.unwrap() };
    let (a, b) = (of(ids(&one)).await, of(ids(&two)).await);
    assert!(a.sync_id.is_some() && a.sync_id == b.sync_id);
    assert_ne!(a.lead.unwrap().bot_id, b.lead.unwrap().bot_id);
    // Nothing is left to do on either side.
    assert_eq!(cloud.head()["revision"], 1);
    for computer in [&one, &two] {
        assert!(computer
            .service
            .lead_settings_news()
            .await
            .unwrap()
            .is_null());
        assert_eq!(computer.review(json!({})).await["items"], json!([]));
    }
}

#[tokio::test]
async fn an_outdated_review_changes_nothing() {
    let cloud = Cloud::start().await;
    let one = Computer::new(&cloud, Some("Text of one"), &["claude"]).await;
    let two = Computer::new(&cloud, Some("Text of two"), &["claude"]).await;
    let old = two.review(json!({})).await;
    one.take("local").await;
    assert!(two.apply(everything(&old, "local")).await.is_err());
    assert_eq!(two.purpose().await, "Text of two");
    let review = two.review(json!({})).await;
    let mut unsure = everything(&review, "shared");
    unsure["confirmed"] = json!([]);
    assert!(two.apply(unsure).await.is_err());
    two.store.set_bot_wakes_a_day(33).await.unwrap();
    assert!(two.apply(everything(&review, "shared")).await.is_err());
    assert_eq!(two.purpose().await, "Text of two");
}

#[tokio::test]
async fn a_lost_answer_is_asked_for_again_with_the_same_upload() {
    let cloud = Cloud::start().await;
    let one = Computer::new(&cloud, Some("Text of one"), &["claude"]).await;
    cloud.shared.lock().unwrap().lose_answer = true;
    let done = one.take("local").await;
    assert_eq!(
        (&done["uploaded"], &done["pending"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(one.review(json!({})).await["pending"], true);
    one.service.retry_lead_settings("account").await.unwrap();
    assert_eq!(cloud.head()["revision"], 1);
    let review = one.review(json!({})).await;
    assert_eq!(
        (&review["pending"], &review["items"]),
        (&json!(false), &json!([]))
    );
    assert!(one.service.retry_lead_settings("account").await.is_err());
}

#[tokio::test]
async fn an_older_server_is_named_and_nothing_changes() {
    let cloud = Cloud::start().await;
    cloud.shared.lock().unwrap().old = true;
    let one = Computer::new(&cloud, Some("Text of one"), &["claude"]).await;
    assert_eq!(one.review(json!({})).await, json!({"supported":false}));
    assert!(one.service.lead_settings_news().await.is_err());
}

#[tokio::test]
async fn a_purpose_with_a_key_or_a_folder_is_not_ticked() {
    let cloud = Cloud::start().await;
    let text = "Work in E:/work/alera with sk-abcdefghijklmnop.";
    let one = Computer::new(&cloud, Some(text), &["claude"]).await;
    let review = one.review(json!({})).await;
    assert_eq!(review["purpose"]["share"], false);
    let found = review["purpose"]["findings"].as_array().unwrap();
    assert_eq!(found.len(), 2);
    let mut kept = everything(&review, "local");
    kept["sharePurpose"] = json!(false);
    one.apply(kept).await.unwrap();
    assert!(!cloud.head().to_string().contains("alera with"));
    assert_eq!(one.purpose().await, text);

    // The user removes them in the review. The summary never has the text.
    let draft = json!({"purposeDraft":"Work well."});
    let review = one.review(draft).await;
    assert_eq!(review["purpose"]["share"], true);
    let mut edited = everything(&review, "local");
    edited["purposeDraft"] = json!("Work well.");
    one.apply(edited).await.unwrap();
    assert_eq!(one.purpose().await, "Work well.");
    let head = cloud.head();
    assert_eq!(head["document"]["lead"]["purpose"], "Work well.");
    assert!(!head["summary"].to_string().contains("Work"));
}

#[tokio::test]
async fn a_missing_agent_stays_the_wish_of_the_account() {
    let cloud = Cloud::start().await;
    let mut one = Computer::new(&cloud, Some(""), &["codex"]).await;
    one.agents.in_use = Some(agent("codex", Some("large")));
    one.take("local").await;
    let mut two = Computer::new(&cloud, Some(""), &["claude"]).await;
    let review = two.review(json!({})).await;
    let shared = &item(&review, "agent")["sharedAgent"];
    assert_eq!(
        (&shared["provider"], &shared["readiness"]),
        (&json!("codex"), &json!("agentMissing"))
    );
    two.apply(everything(&review, "shared")).await.unwrap();
    // It goes on with its own Agent, and that is not uploaded.
    let review = two.review(json!({})).await;
    assert_eq!(review["items"], json!([]));
    assert_eq!(review["agent"]["wanted"]["provider"], "codex");
    assert_eq!(review["agent"]["inUse"]["provider"], "claude");
    // Later it is installed, without this model.
    two.agents.installed.push("codex".into());
    let small = BTreeMap::from([("small".to_owned(), "Small".to_owned())]);
    two.agents.models.insert("codex".into(), small);
    let review = two.review(json!({})).await;
    assert_eq!(review["agent"]["wanted"]["readiness"], "modelMissing");
    assert_eq!(review["items"], json!([]));
}

#[tokio::test]
async fn an_older_version_can_be_restored() {
    let cloud = Cloud::start().await;
    let one = Computer::new(&cloud, Some("First"), &["claude"]).await;
    one.take("local").await;
    let review = one.review(json!({"purposeDraft":"Second"})).await;
    let mut second = everything(&review, "local");
    second["purposeDraft"] = json!("Second");
    one.apply(second).await.unwrap();
    let history = one.service.lead_settings_history("account").await.unwrap();
    assert_eq!(history["revisions"].as_array().unwrap().len(), 2);
    assert!(!history.to_string().contains("Second"));
    let review = one.review(json!({"revision":1})).await;
    assert_eq!(
        (&review["headRevision"], &review["revision"]),
        (&json!(2), &json!(1))
    );
    one.apply(everything(&review, "shared")).await.unwrap();
    assert_eq!(one.purpose().await, "First");
    assert_eq!(cloud.head()["revision"], 3);
    assert_eq!(cloud.head()["document"]["lead"]["purpose"], "First");
}
