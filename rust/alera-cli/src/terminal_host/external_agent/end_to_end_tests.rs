//! One piece of work from the relay frame to the notice, through the real
//! dispatcher, tools, store and connector worker.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use alera_core::runtime::{
    BotAssignmentState, BotWakeCause, Connector, ExternalAgentChoice, ExternalProject,
    ManagementBot, NewBotAssignment, Project, ProjectKind, RuntimeStore, SlackConfig, Workspace,
    WorkspaceKind, WorkspaceStatus, EXTERNAL_AGENT_TYPE,
};
use chrono::Utc;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use tokio::sync::mpsc::unbounded_channel;

use super::{sha256_hex, ExternalDispatcher};
use crate::terminal_host::connectors::tests::{FakeSlack, MemorySecrets};
use crate::terminal_host::connectors::{ConnectorWorker, SecretStore, SLACK};
use crate::terminal_host::relay_mcp::{McpLink, McpRelayConfig, MCP_CLIENT_ID};
use crate::terminal_host::relay_runtime_auth::{encode, GrantVerifier};
use crate::terminal_host::relay_wire;
use crate::terminal_host::remote_mcp_executor::tests::fixture_keys;
use crate::terminal_host::remote_mcp_policy::McpAccess;

const BOT: &str = "00000002-0000-4000-8000-000000000002";
const CHAT: &str = "00000012-0000-4000-8000-000000000002";
const WORK: &str = "00001002-0000-4000-8000-000000000002";
const GRANT: &str = "e2e-grant";
const AGENT: &str = "e2e-dot";

/// A shared project whose one worktree has work that waits for the Agent.
async fn waiting(store: &RuntimeStore, repo: &std::path::Path) {
    let repository = git2::Repository::init(repo).unwrap();
    let mut config = repository.config().unwrap();
    config.set_str("user.name", "Fixture").unwrap();
    config
        .set_str("user.email", "fixture@example.invalid")
        .unwrap();
    config.set_bool("commit.gpgsign", false).unwrap();
    config.set_bool("core.autocrlf", false).unwrap();
    std::fs::write(repo.join("a.txt"), "base\n").unwrap();
    let mut index = repository.index().unwrap();
    index.add_path(std::path::Path::new("a.txt")).unwrap();
    index.write().unwrap();
    let tree = repository.find_tree(index.write_tree().unwrap()).unwrap();
    let author = repository.signature().unwrap();
    let base = repository
        .commit(Some("HEAD"), &author, &author, "base", &tree, &[])
        .unwrap()
        .to_string();
    let branch = repository.head().unwrap().shorthand().unwrap().to_owned();
    let path = repo.to_string_lossy().into_owned();
    let now = Utc::now();
    store
        .edit_management_bots(None, |all| {
            all.bots = vec![ManagementBot {
                id: BOT.into(),
                name: "Lead".into(),
                session_ids: vec![CHAT.into()],
                ..Default::default()
            }];
            Ok(())
        })
        .await
        .unwrap();
    store
        .upsert_project(Project {
            id: "project".into(),
            name: "Fixture".into(),
            repo_path: path.clone(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    store
        .upsert_workspace(Workspace {
            id: "workspace".into(),
            instance_id: "instance".into(),
            host_id: "local".into(),
            project_id: "project".into(),
            name: "Work".into(),
            branch: Some(branch),
            path,
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Linked,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: Vec::new(),
            tag_names: Vec::new(),
            parent_workspace_id: None,
            section_id: None,
            child_count: 0,
            archived_at: None,
        })
        .await
        .unwrap();
    let shared = ExternalProject {
        project_id: "project".into(),
        allow_write: true,
        allow_commands: false,
    };
    store
        .set_external_access(0, true, &[shared], &[], now)
        .await
        .unwrap()
        .unwrap();
    store
        .see_external_grant(GRANT, "Dot", true, now)
        .await
        .unwrap();
    let agent = ExternalAgentChoice::New {
        agent_id: AGENT.into(),
        display_name: "Dot".into(),
    };
    store
        .confirm_external_grant(GRANT, agent, true, now)
        .await
        .unwrap();
    store
        .record_external_worktree("instance", &base, now)
        .await
        .unwrap();
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: WORK.into(),
                bot_id: BOT.into(),
                chat_id: CHAT.into(),
                title: None,
                task: "Change a file".into(),
                project_id: "project".into(),
                workspace_id: "workspace".into(),
                workspace_instance_id: "instance".into(),
                workspace_name: "Work".into(),
                profile_id: format!("external:{AGENT}"),
                profile_name: "Dot".into(),
                agent_type: EXTERNAL_AGENT_TYPE.into(),
            },
            now,
        )
        .await
        .unwrap();
}

/// The cloud side: it signs exactly the argument bytes it sends.
struct Cloud {
    key: SigningKey,
    link: McpLink,
    grant: &'static str,
    can_write: bool,
}

impl Cloud {
    fn new(
        dispatcher: Arc<ExternalDispatcher>,
        runtime_dir: &std::path::Path,
        key: SigningKey,
        verifier: GrantVerifier,
    ) -> Self {
        let link = McpLink::new(
            Some(McpRelayConfig {
                runtime_dir: runtime_dir.to_owned(),
                access: tokio::sync::watch::channel(McpAccess::Off).1,
                external: Some(dispatcher),
            }),
            "account".into(),
            "runtime".into(),
            verifier,
        );
        Self {
            key,
            link,
            grant: GRANT,
            can_write: true,
        }
    }

    fn signed(&self, id: &str, tool: &str, access: &str, digest: &str) -> String {
        let now = Utc::now().timestamp();
        let header = encode(
            serde_json::to_vec(&json!({"alg":"EdDSA","typ":"mcp-call+jwt","kid":"fixture"}))
                .unwrap(),
        );
        let claims = encode(
            serde_json::to_vec(&json!({
                "iss":"https://fixture.test","sub":"account","aud":"alera-runtime-mcp",
                "iat":now,"nbf":now-5,"exp":now+120,"jti":id,"accountId":"account",
                "runtimeId":"runtime","grantId":self.grant,"clientId":"client",
                "clientName":"Fixture","tool":tool,"access":access,
                "canWrite":self.can_write,"argsSha256":digest
            }))
            .unwrap(),
        );
        let input = format!("{header}.{claims}");
        let signature = encode(self.key.sign(input.as_bytes()).to_bytes());
        format!("{input}.{signature}")
    }

    async fn send(&mut self, frame: Value) -> Value {
        let payload = serde_json::to_vec(&frame).unwrap();
        let frame = match self.link.handle_frame(&payload).unwrap() {
            Some(frame) => frame,
            None => tokio::time::timeout(Duration::from_secs(20), self.link.next_result())
                .await
                .unwrap()
                .unwrap()
                .unwrap(),
        };
        let (client, payload) = relay_wire::unwrap(&frame).unwrap();
        assert_eq!(client, MCP_CLIENT_ID);
        serde_json::from_slice(payload).unwrap()
    }

    async fn call(&mut self, tool: &str, access: &str, arguments: Value) -> Value {
        let id = uuid::Uuid::new_v4().to_string();
        let arguments = arguments.to_string();
        let grant = self.signed(&id, tool, access, &sha256_hex(arguments.as_bytes()));
        self.send(
            json!({"type":"mcp.call","v":2,"id":id,"grant":grant,"tool":tool,
            "argumentsJson":arguments,"timeoutMs":30000}),
        )
        .await
    }

    async fn ok(&mut self, tool: &str, access: &str, arguments: Value) -> Value {
        let reply = self.call(tool, access, arguments).await;
        assert_eq!(reply["result"]["isError"], false, "{tool}: {reply}");
        reply["result"]["structuredContent"].clone()
    }
}

#[tokio::test]
async fn work_goes_from_the_relay_to_the_notice_and_ends_with_the_grant() {
    let dir = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    waiting(&store, repo.path()).await;

    let fake = FakeSlack::start().await;
    let now = Utc::now();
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
        .set_connector_webhook_ref("con", Some("hook"))
        .await
        .unwrap();
    let secrets = Arc::new(MemorySecrets::default());
    let address = format!("{}T0/B0/fixture", fake.endpoints.webhook_prefix);
    secrets.save("hook", &address).unwrap();

    let key = SigningKey::from_bytes(&[41; 32]);
    let (verifier, server) = fixture_keys(&key).await;
    let (inbox, _commands) = unbounded_channel();
    let runtime_dir = dir.path().to_owned();
    let dispatcher = |inbox| {
        Arc::new(ExternalDispatcher::new(
            store.clone(),
            inbox,
            runtime_dir.clone(),
        ))
    };
    let mut cloud = Cloud::new(
        dispatcher(inbox.clone()),
        dir.path(),
        key.clone(),
        verifier.clone(),
    );

    let listed = cloud.ok("work_list", "read", json!({})).await;
    let number = listed["work"][0]["work"].as_i64().unwrap();
    let claimed = cloud
        .ok("work_claim", "read", json!({ "work": number }))
        .await;
    let claim = claimed["claimId"].as_str().unwrap().to_owned();

    let files = cloud
        .ok("list_files", "read", json!({ "claimId": claim }))
        .await;
    assert_eq!(files["entries"][0]["path"], "a.txt");
    let read = cloud
        .ok(
            "read_file",
            "read",
            json!({ "claimId": claim, "path": "a.txt" }),
        )
        .await;
    cloud
        .ok(
            "apply_patch",
            "execute",
            json!({ "claimId": claim, "requestId": "request-patch", "changes": [
                { "op": "update", "path": "a.txt", "expectedSha256": read["sha256"],
                  "content": "changed\n" }
            ]}),
        )
        .await;
    let committed = cloud
        .ok(
            "commit",
            "execute",
            json!({ "claimId": claim, "requestId": "request-commit", "message": "change" }),
        )
        .await;
    assert_eq!(committed["files"], 1);
    let report = json!({ "claimId": claim, "requestId": "request-report",
        "outcome": "done", "summary": "Changed the file." });
    let reported = cloud.ok("work_report", "read", report.clone()).await;
    assert_eq!(reported["state"], "reported");
    assert_eq!(reported["commits"][0]["id"], committed["commit"]);

    let item = store.bot_assignment(WORK).await.unwrap().unwrap();
    assert_eq!(item.state, BotAssignmentState::Reported);
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert!(wakes
        .iter()
        .any(|wake| wake.assignment_id == WORK && wake.cause == BotWakeCause::Reported));

    let (commands, _received) = unbounded_channel();
    let connectors = ConnectorWorker {
        store: store.clone(),
        secrets,
        slack: fake.client(),
        inbox: commands,
        pause: Duration::ZERO,
        seen: Mutex::default(),
    };
    fake.answer("200 OK", "", "ok");
    fake.answer("200 OK", "", "ok");
    connectors.tick(Utc::now()).await.unwrap();
    connectors.tick(Utc::now()).await.unwrap();
    let asked = fake.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].contains(&format!("工作 #{number} 已領取")));
    assert!(asked[1].contains(&format!("工作 #{number} 已回報，組長檢查中")));

    // A new Host answers the repeated report from what was stored.
    let mut cloud = Cloud::new(dispatcher(inbox), dir.path(), key, verifier);
    let again = cloud.ok("work_report", "read", report.clone()).await;
    assert_eq!(again, reported);

    let revoked = cloud
        .send(json!({"type":"mcp.revoke","grantId":GRANT}))
        .await;
    assert_eq!(revoked, json!({"type":"mcp.revoked","grantId":GRANT}));
    let refused = cloud.call("work_report", "read", report).await;
    assert_eq!(refused["error"]["code"], "access_denied");
    store.disable_external_access().await.unwrap();
    let off = cloud.call("work_list", "read", json!({})).await;
    assert_eq!(off["error"]["code"], "external_disabled");
    server.abort();
}

/// A started Host with the work waiting and a cloud that signs for `GRANT`.
async fn connected() -> (
    tempfile::TempDir,
    tempfile::TempDir,
    RuntimeStore,
    Cloud,
    tokio::task::JoinHandle<()>,
) {
    let dir = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    waiting(&store, repo.path()).await;
    let key = SigningKey::from_bytes(&[43; 32]);
    let (verifier, server) = fixture_keys(&key).await;
    let (inbox, _commands) = unbounded_channel();
    let dispatcher = Arc::new(ExternalDispatcher::new(
        store.clone(),
        inbox,
        dir.path().to_owned(),
    ));
    let cloud = Cloud::new(dispatcher, dir.path(), key, verifier);
    (dir, repo, store, cloud, server)
}

#[tokio::test]
async fn a_new_read_only_connection_waits_then_reports_but_changes_nothing() {
    let (_dir, repo, store, mut cloud, server) = connected().await;
    cloud.grant = "e2e-reader";
    cloud.can_write = false;

    let unconfirmed = cloud.call("work_list", "read", json!({})).await;
    assert_eq!(unconfirmed["error"]["code"], "agent_unconfirmed");
    let grants = store.external_grants(Utc::now()).await.unwrap();
    let pending = grants.iter().find(|grant| grant.grant_id == "e2e-reader");
    // What was consented, not what the first tool needed.
    assert!(!pending.unwrap().can_write);
    // The user of this computer may allow the Agent more than this consent.
    let known = ExternalAgentChoice::Existing(AGENT.into());
    store
        .confirm_external_grant("e2e-reader", known, true, Utc::now())
        .await
        .unwrap();

    let listed = cloud.ok("work_list", "read", json!({})).await;
    let number = listed["work"][0]["work"].as_i64().unwrap();
    let claimed = cloud
        .ok("work_claim", "read", json!({ "work": number }))
        .await;
    assert_eq!(claimed["writable"], false);
    assert!(claimed["rules"].as_str().unwrap().contains("read only"));
    let claim = claimed["claimId"].as_str().unwrap().to_owned();
    let refused = cloud
        .call(
            "apply_patch",
            "execute",
            json!({ "claimId": claim, "requestId": "request-patch-read-only", "changes": [
                { "op": "create", "path": "b.txt", "content": "new\n" }
            ]}),
        )
        .await;
    assert_eq!(refused["error"]["code"], "write_disabled", "{refused}");
    assert!(!repo.path().join("b.txt").exists());
    let reported = cloud
        .ok(
            "work_report",
            "read",
            json!({ "claimId": claim, "requestId": "request-report-read-only",
                "outcome": "done", "summary": "Read the file." }),
        )
        .await;
    assert_eq!(reported["state"], "reported");
    server.abort();
}

#[tokio::test]
async fn a_revocation_waits_for_the_writes_and_stops_one_not_yet_made() {
    let (_dir, repo, _store, mut cloud, server) = connected().await;
    let listed = cloud.ok("work_list", "read", json!({})).await;
    let number = listed["work"][0]["work"].as_i64().unwrap();
    let claimed = cloud
        .ok("work_claim", "read", json!({ "work": number }))
        .await;
    assert_eq!(claimed["writable"], true);
    let claim = claimed["claimId"].as_str().unwrap().to_owned();

    // Stands for a change that is being written.
    let worktree = dunce::canonicalize(repo.path()).unwrap();
    let lock = super::super::worktree_lock(&worktree);
    let writing = lock.clone().lock_owned().await;
    let id = uuid::Uuid::new_v4().to_string();
    let arguments = json!({ "claimId": claim, "requestId": "request-patch-revoked", "changes": [
        { "op": "create", "path": "b.txt", "content": "new\n" }
    ]})
    .to_string();
    let grant = cloud.signed(
        &id,
        "apply_patch",
        "execute",
        &sha256_hex(arguments.as_bytes()),
    );
    let patch = serde_json::to_vec(
        &json!({"type":"mcp.call","v":2,"id":id,"grant":grant,"tool":"apply_patch",
        "argumentsJson":arguments,"timeoutMs":30000}),
    )
    .unwrap();
    assert!(cloud.link.handle_frame(&patch).unwrap().is_none());
    // Revoked before it waits for the lock, it is refused at once instead. This
    // test and its guard hold the lock twice; the waiting change is the third.
    tokio::time::timeout(Duration::from_secs(20), async {
        while Arc::strong_count(&lock) < 3 {
            tokio::select! {
                reply = cloud.link.next_result() => panic!("answered early: {reply:?}"),
                () = tokio::time::sleep(Duration::from_millis(10)) => {}
            }
        }
    })
    .await
    .unwrap();
    let short = Duration::from_millis(500);
    assert!(tokio::time::timeout(short, cloud.link.next_result())
        .await
        .is_err());
    let revoke = serde_json::to_vec(&json!({"type":"mcp.revoke","grantId":GRANT})).unwrap();
    assert!(cloud.link.handle_frame(&revoke).unwrap().is_none());
    assert!(tokio::time::timeout(short, cloud.link.next_result())
        .await
        .is_err());

    drop(writing);
    let mut replies = Vec::new();
    for _ in 0..2 {
        let frame = tokio::time::timeout(Duration::from_secs(20), cloud.link.next_result())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let (_, payload) = relay_wire::unwrap(&frame).unwrap();
        replies.push(serde_json::from_slice::<Value>(payload).unwrap());
    }
    assert!(replies.iter().any(|reply| reply["type"] == "mcp.revoked"));
    let patched = replies.iter().find(|reply| reply["id"] == id.as_str());
    assert_eq!(patched.unwrap()["error"]["code"], "access_denied");
    assert!(!repo.path().join("b.txt").exists());
    server.abort();
}
