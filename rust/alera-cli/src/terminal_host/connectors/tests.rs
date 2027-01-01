use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use alera_core::runtime::{ExternalMessage, SlackConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::*;

const TOKEN: &str = "xoxp-fixture-not-a-real-token";

#[derive(Default)]
pub(crate) struct MemorySecrets(pub(crate) Mutex<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn load(&self, name: &str) -> Result<Option<String>, ()> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }

    fn save(&self, name: &str, value: &str) -> Result<(), ()> {
        self.0.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), ()> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

/// Answers on this computer only, one prepared answer for each request, and
/// keeps what was asked.
pub(crate) struct FakeSlack {
    pub(crate) endpoints: SlackEndpoints,
    pub(crate) asked: Arc<Mutex<Vec<String>>>,
    answers: Arc<Mutex<VecDeque<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FakeSlack {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeSlack {
    pub(crate) async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let asked: Arc<Mutex<Vec<String>>> = Default::default();
        let answers: Arc<Mutex<VecDeque<String>>> = Default::default();
        let (seen, prepared) = (asked.clone(), answers.clone());
        let task = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = Vec::new();
                let mut part = [0; 4096];
                // The body of these requests ends with the closing brace.
                while !request.ends_with(b"}") {
                    match socket.read(&mut part).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => request.extend_from_slice(&part[..read]),
                    }
                }
                seen.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&request).into_owned());
                let answer = prepared.lock().unwrap().pop_front().unwrap_or_default();
                // An empty answer closes the connection after the request.
                let _ = socket.write_all(answer.as_bytes()).await;
            }
        });
        Self {
            endpoints: SlackEndpoints {
                post_message: format!("http://{address}/api/chat.postMessage"),
                webhook_prefix: format!("http://{address}/services/"),
            },
            asked,
            answers,
            task,
        }
    }

    pub(crate) fn answer(&self, status: &str, headers: &str, body: &str) {
        self.answers.lock().unwrap().push_back(format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",
            body.len()
        ));
    }

    pub(crate) fn close_without_answer(&self) {
        self.answers.lock().unwrap().push_back(String::new());
    }

    pub(crate) fn client(&self) -> SlackClient {
        SlackClient::new(self.endpoints.clone()).unwrap()
    }
}

#[test]
fn answers_of_post_message_are_read_as_the_interface_says() {
    use slack::post_message_outcome as read;
    let failed = |code: &str| read(200, None, &format!(r#"{{"ok":false,"error":"{code}"}}"#));
    assert_eq!(
        read(200, None, r#"{"ok":true,"ts":"1.5"}"#),
        Outcome::Sent(Some("1.5".into()))
    );
    let after = Some(Duration::from_secs(7));
    assert_eq!(read(429, after, ""), Outcome::Retry(after));
    assert_eq!(failed("rate_limited"), Outcome::Retry(None));
    for code in ["invalid_auth", "token_revoked", "ekm_access_denied"] {
        assert!(matches!(failed(code), Outcome::Failed(c, Disable::Connector) if c == code));
    }
    for code in ["channel_not_found", "is_archived"] {
        assert!(matches!(failed(code), Outcome::Failed(c, Disable::Connector) if c == code));
    }
    assert_eq!(
        failed("message_limit_exceeded"),
        Outcome::Failed("message_limit_exceeded", Disable::Nothing)
    );
    for code in ["internal_error", "fatal_error", "request_timeout"] {
        assert_eq!(failed(code), Outcome::Uncertain);
    }
    assert_eq!(read(500, None, "<html>"), Outcome::Uncertain);
    assert_eq!(
        failed("something_new"),
        Outcome::Failed("refused", Disable::Nothing)
    );
}

#[test]
fn answers_of_a_webhook_are_read_as_the_interface_says() {
    use slack::webhook_outcome as read;
    assert_eq!(read(200, None, "ok"), Outcome::Sent(None));
    assert_eq!(read(429, None, ""), Outcome::Retry(None));
    assert_eq!(
        read(404, None, "no_service"),
        Outcome::Failed("no_service", Disable::Notices)
    );
    assert_eq!(
        read(400, None, "invalid_payload"),
        Outcome::Failed("refused", Disable::Nothing)
    );
    assert_eq!(read(503, None, "busy"), Outcome::Uncertain);
    assert_eq!(read(200, None, "<html>"), Outcome::Uncertain);
}

#[test]
fn retries_double_to_five_minutes_and_end_after_eight() {
    let seconds: Vec<u64> = (1..slack::MAX_TRIES)
        .map(|tries| retry_delay(tries, None).unwrap().as_secs())
        .collect();
    assert_eq!(seconds, [10, 20, 40, 80, 160, 300, 300]);
    assert_eq!(retry_delay(slack::MAX_TRIES, None), None);
    let asked = Duration::from_secs(3);
    assert_eq!(retry_delay(1, Some(asked)), Some(asked));
}

#[test]
fn only_a_plain_webhook_of_slack_is_taken() {
    assert!(is_slack_webhook("https://hooks.slack.com/services/T0/B0/x"));
    for address in [
        "http://hooks.slack.com/services/T0/B0/x",
        "https://hooks.slack.com.example.com/services/T0",
        "https://example.com/services/T0",
        "https://hooks.slack.com/other",
        "https://user@hooks.slack.com/services/T0",
        "https://hooks.slack.com:8443/services/T0",
        "https://hooks.slack.com/services/T0?to=other",
        "https://hooks.slack.com/services/",
    ] {
        assert!(!is_slack_webhook(address), "{address}");
    }
}

fn message(author: &str, kind: &str, read: bool) -> ExternalMessage {
    ExternalMessage {
        id: String::new(),
        author: author.into(),
        kind: kind.into(),
        text: String::new(),
        created_at: Utc::now(),
        read,
    }
}

#[test]
fn each_happening_has_its_own_attempt() {
    use BotAssignmentState as State;
    let found = |events: &[Event], kind: Kind| {
        events
            .iter()
            .find(|event| event.kind == kind)
            .map(|event| (event.attempt, event.wanted))
    };
    let new = events(State::Preparing, false, &[]);
    assert_eq!(found(&new, Kind::Wake), Some((1, true)));
    assert_eq!(new.len(), 1);
    let claimed = events(State::Running, true, &[]);
    assert_eq!(found(&claimed, Kind::Wake), Some((1, false)));
    assert_eq!(found(&claimed, Kind::Claimed), Some((1, true)));
    let asked = [message("agent", "question", false)];
    let waiting = events(State::NeedsInput, true, &asked);
    assert_eq!(found(&waiting, Kind::Wake), Some((1, false)));
    assert_eq!(found(&waiting, Kind::Question), Some((1, true)));
    let answered = [
        message("agent", "question", true),
        message("user", "answer", false),
    ];
    let resumed = events(State::NeedsInput, true, &answered);
    assert_eq!(found(&resumed, Kind::Wake), Some((2, true)));
    let reported = [message("agent", "report", false)];
    let done = events(State::Accepted, true, &reported);
    assert_eq!(found(&done, Kind::Reported), Some((1, true)));
    assert_eq!(found(&done, Kind::Accepted), Some((1, true)));
}

#[test]
fn the_words_are_fixed() {
    assert_eq!(
        wake_words(7, false, true, Some("U1")),
        "<@U1> 【開新 agent】去領工作 #7"
    );
    assert_eq!(wake_words(7, false, false, Some("U1")), "<@U1> 去領工作 #7");
    assert_eq!(wake_words(7, true, true, None), "【接續】工作 #7");
    let words = |kind, failed| notice_words(kind, 7, failed).unwrap();
    assert_eq!(words(Kind::Claimed, false), "工作 #7 已領取");
    assert_eq!(
        words(Kind::Question, false),
        "工作 #7 需要回答，請到 Alera 查看"
    );
    assert_eq!(words(Kind::Reported, false), "工作 #7 已回報，組長檢查中");
    assert_eq!(
        words(Kind::Reported, true),
        "工作 #7 回報失敗，請到 Alera 查看"
    );
    assert_eq!(words(Kind::Accepted, false), "工作 #7 已驗收");
    assert_eq!(notice_words(Kind::Wake, 7, false), None);
}

/// The next command that is not about refreshing a card.
fn told(commands: &mut UnboundedReceiver<ServerCommand>) -> Option<ServerCommand> {
    std::iter::from_fn(|| commands.try_recv().ok())
        .find(|command| !matches!(command, ServerCommand::ExternalWakeChanged { .. }))
}

/// A Host with external access on, one waiting work and a connector for it.
async fn worker(
    fake: &FakeSlack,
) -> (
    tempfile::TempDir,
    ConnectorWorker,
    UnboundedReceiver<ServerCommand>,
) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let now = Utc::now();
    store
        .set_external_access(0, true, &[], &[], now)
        .await
        .unwrap();
    sqlx::query("INSERT INTO botAssignments(id,botId,chatId,title,task,projectId,workspaceId,workspaceInstanceId,workspaceName,profileId,profileName,agentType,state,createdAt,updatedAt) VALUES('work','user','chat','Title','Task','project','workspace','instance','name','external:agent','Dot','external','preparing',?,?)")
        .bind(now.to_rfc3339())
        .bind(now.to_rfc3339())
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO externalWork(assignmentId,agentId,baseCommit,branch) VALUES('work','agent','base','branch')")
        .execute(store.pool())
        .await
        .unwrap();
    let connector = Connector {
        id: "con".into(),
        kind: SLACK.into(),
        name: "Slack".into(),
        enabled: true,
        projects: vec!["project".into()],
        config: SlackConfig {
            channel_id: "C0FIXTURE".into(),
            dot_member_id: "U0FIXTURE".into(),
            ..SlackConfig::default()
        },
        token_ref: None,
        webhook_ref: None,
        problem: None,
        notify_problem: None,
    };
    store.save_connector(&connector, now).await.unwrap();
    store
        .set_connector_token_ref("con", Some("token"))
        .await
        .unwrap();
    let secrets = Arc::new(MemorySecrets::default());
    secrets.save("token", TOKEN).unwrap();
    let (inbox, commands) = unbounded_channel();
    let worker = ConnectorWorker {
        store,
        secrets,
        slack: fake.client(),
        inbox,
        pause: Duration::ZERO,
        seen: Mutex::default(),
    };
    (dir, worker, commands)
}

fn wake(attempt: i64) -> ConnectorSendKey {
    ConnectorSendKey {
        assignment_id: "work".into(),
        connector_id: "con".into(),
        kind: "wake".into(),
        attempt,
    }
}

async fn state(worker: &ConnectorWorker) -> (String, Option<String>) {
    let send = worker
        .store
        .connector_send(&wake(1))
        .await
        .unwrap()
        .unwrap();
    (send.state, send.external_id)
}

#[tokio::test]
async fn a_wake_goes_once_to_the_stored_channel_and_asks_later_about_silence() {
    let fake = FakeSlack::start().await;
    let (_dir, worker, mut commands) = worker(&fake).await;
    fake.answer("200 OK", "", r#"{"ok":true,"ts":"1.5"}"#);
    let now = Utc::now();
    worker.tick(now).await.unwrap();
    worker.tick(now).await.unwrap();
    assert_eq!(state(&worker).await, ("sent".into(), Some("1.5".into())));
    let asked = fake.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains(r#""channel":"C0FIXTURE""#));
    assert!(asked[0].contains("<@U0FIXTURE> 【開新 agent】去領工作 #1"));
    assert!(asked[0].contains(&format!("Bearer {TOKEN}")));

    let later = now + chrono::Duration::minutes(11);
    worker.tick(later).await.unwrap();
    worker.tick(later).await.unwrap();
    assert!(matches!(
        told(&mut commands),
        Some(ServerCommand::ExternalWakeUnclaimed { attempt: 1, .. })
    ));
    assert!(told(&mut commands).is_none());
}

#[tokio::test]
async fn a_lost_answer_is_not_sent_again_and_a_limit_is_waited_out() {
    let fake = FakeSlack::start().await;
    let (_dir, worker, _commands) = worker(&fake).await;
    let now = Utc::now();
    fake.answer("429 Too Many Requests", "Retry-After: 30\r\n", "");
    worker.tick(now).await.unwrap();
    assert_eq!(state(&worker).await.0, "queued");
    worker
        .tick(now + chrono::Duration::seconds(29))
        .await
        .unwrap();
    assert_eq!(fake.asked.lock().unwrap().len(), 1);
    fake.close_without_answer();
    worker
        .tick(now + chrono::Duration::seconds(31))
        .await
        .unwrap();
    assert_eq!(state(&worker).await.0, "uncertain");
    worker.tick(now + chrono::Duration::hours(1)).await.unwrap();
    assert_eq!(fake.asked.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_refused_token_turns_the_connector_off() {
    let fake = FakeSlack::start().await;
    let (_dir, worker, mut commands) = worker(&fake).await;
    fake.answer("200 OK", "", r#"{"ok":false,"error":"token_revoked"}"#);
    worker.tick(Utc::now()).await.unwrap();
    let connector = worker.store.connector("con").await.unwrap().unwrap();
    assert!(!connector.enabled);
    assert_eq!(connector.problem.as_deref(), Some("token_revoked"));
    assert!(matches!(
        told(&mut commands),
        Some(ServerCommand::ConnectorsChanged)
    ));
}

#[tokio::test]
async fn a_redirect_is_not_followed() {
    let fake = FakeSlack::start().await;
    let other = FakeSlack::start().await;
    let location = format!("Location: {}\r\n", other.endpoints.post_message);
    fake.answer("307 Temporary Redirect", &location, "");
    let outcome = fake.client().post_message(TOKEN, "C0FIXTURE", "x").await;
    assert_eq!(outcome, Outcome::Uncertain);
    assert!(other.asked.lock().unwrap().is_empty());
    let elsewhere = fake
        .client()
        .post_webhook("http://example.com/x", "x")
        .await;
    assert_eq!(elsewhere, Outcome::Failed("refused", Disable::Notices));
}

#[tokio::test]
async fn what_happened_before_a_connector_is_never_sent() {
    let fake = FakeSlack::start().await;
    let (_dir, worker, _commands) = worker(&fake).await;
    let now = Utc::now();
    skip_past_events(&worker.store, "con", &["project".into()], now)
        .await
        .unwrap();
    worker.tick(now).await.unwrap();
    assert_eq!(state(&worker).await.0, "skipped");
    assert!(fake.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn more_for_work_that_is_not_claimed_wakes_nobody_twice() {
    let fake = FakeSlack::start().await;
    let (_dir, worker, _commands) = worker(&fake).await;
    let now = Utc::now();
    fake.answer("429 Too Many Requests", "Retry-After: 30\r\n", "");
    worker.tick(now).await.unwrap();
    worker
        .store
        .post_external_message("work", "lead", "Also this", now)
        .await
        .unwrap();
    fake.answer("200 OK", "", r#"{"ok":true,"ts":"1.5"}"#);
    // The first wake, still waiting for its retry, goes out all the same.
    worker
        .tick(now + chrono::Duration::seconds(31))
        .await
        .unwrap();
    assert_eq!(state(&worker).await.0, "sent");
    let second = worker
        .store
        .connector_send(&wake(2))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.state, "skipped");
    assert_eq!(fake.asked.lock().unwrap().len(), 2);
}

struct Locked;

impl SecretStore for Locked {
    fn load(&self, _: &str) -> Result<Option<String>, ()> {
        Err(())
    }

    fn save(&self, _: &str, _: &str) -> Result<(), ()> {
        Err(())
    }

    fn delete(&self, _: &str) -> Result<(), ()> {
        Err(())
    }
}

#[tokio::test]
async fn a_locked_keyring_is_tried_again_before_the_connector_says_why() {
    let fake = FakeSlack::start().await;
    let (_dir, mut worker, _commands) = worker(&fake).await;
    worker.secrets = Arc::new(Locked);
    let now = Utc::now();
    worker.tick(now).await.unwrap();
    assert_eq!(state(&worker).await.0, "queued");
    for hours in 1..slack::MAX_TRIES {
        worker
            .tick(now + chrono::Duration::hours(i64::from(hours)))
            .await
            .unwrap();
    }
    assert_eq!(state(&worker).await.0, "failed");
    let connector = worker.store.connector("con").await.unwrap().unwrap();
    assert_eq!(connector.problem.as_deref(), Some("secret_unavailable"));
    assert!(fake.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn without_subagents_an_agent_has_one_work_at_once() {
    let fake = FakeSlack::start().await;
    let (_dir, worker, _commands) = worker(&fake).await;
    assert!(worker.store.external_uses_subagents().await.unwrap());
    let mut connector = worker.store.connector("con").await.unwrap().unwrap();
    connector.config.use_subagents = false;
    worker
        .store
        .save_connector(&connector, Utc::now())
        .await
        .unwrap();
    assert!(!worker.store.external_uses_subagents().await.unwrap());
}
