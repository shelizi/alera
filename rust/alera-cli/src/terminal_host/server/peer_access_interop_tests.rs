#![cfg(test)]
//! Two whole Hosts, each with a folder of its own, and the real private
//! server on this computer. The keyring and real accounts are not touched.
use super::{
    actor_test_harness::{local_client, mobile_client, test_actor},
    ServerCommand,
};
use crate::terminal_host::alera_account::{cloud_base_url::SERVER_ORIGIN_KEY, AleraAccountService};
use crate::terminal_host::client::{ClientFrame, ClientHandle};
use crate::terminal_host::peer_access::connection::{PeerConnection, PeerError};
use alera_core::runtime::{Project, ProjectKind, RuntimeStore};
use chrono::Utc;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Write,
    path::Path,
    process::{Child, Stdio},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{sleep, timeout, Instant},
};

const PASSWORD: &str = "a fixture passphrase";

struct Cloud {
    process: Child,
    origin: String,
}
impl Drop for Cloud {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
impl Cloud {
    async fn start(dir: &Path) -> Self {
        let program = std::env::var_os("ALERA_TEST_CLOUD").expect("path of alera-cloud");
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = free.local_addr().unwrap();
        drop(free);
        let origin = format!("http://{address}");
        let command = |args: &[&str]| {
            let mut command = alera_core::child_process::windowless_command(&program);
            command
                .arg("private")
                .args(args)
                .env("ALERA_SQLITE_PATH", dir.join("cloud.sqlite"))
                .env("ALERA_BIND", address.to_string())
                .env("ALERA_PUBLIC_BASE_URL", &origin)
                .env("ALERA_SIGNING_KEY_ID", "fixture")
                .env(
                    "ALERA_SIGNING_SEED_B64URL",
                    "CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk",
                )
                .env_remove("DATABASE_URL")
                .env_remove("DATABASE_DRIVER")
                .stdin(Stdio::piped())
                .stdout(Stdio::null());
            command
        };
        assert!(command(&["init"]).status().unwrap().success());
        let mut add = command(&["local-account-add", "owner@example.test"])
            .spawn()
            .unwrap();
        let mut input = add.stdin.take().unwrap();
        input.write_all(PASSWORD.as_bytes()).unwrap();
        drop(input);
        assert!(add.wait().unwrap().success());
        let process = command(&["serve"]).spawn().unwrap();
        let cloud = Self { process, origin };
        let end = Instant::now() + Duration::from_secs(20);
        while tokio::net::TcpStream::connect(address).await.is_err() {
            assert!(Instant::now() < end, "the local server did not start");
            sleep(Duration::from_millis(100)).await;
        }
        cloud
    }
}

struct Host {
    id: String,
    dir: tempfile::TempDir,
    store: RuntimeStore,
    service: Arc<AleraAccountService>,
    commands: mpsc::UnboundedSender<ServerCommand>,
    output: mpsc::UnboundedReceiver<ClientFrame>,
    phone: mpsc::UnboundedReceiver<ClientFrame>,
    next: i64,
    actor: tokio::task::JoinHandle<()>,
}
impl Drop for Host {
    fn drop(&mut self) {
        self.actor.abort();
    }
}

async fn answer(output: &mut mpsc::UnboundedReceiver<ClientFrame>, id: i64) -> Value {
    let find = async {
        loop {
            let frame = output.recv().await.expect("the Host ended").as_json();
            if let Some(frame) = frame.filter(|frame| frame["id"] == id) {
                return frame;
            }
        }
    };
    timeout(Duration::from_secs(30), find)
        .await
        .expect("answer")
}

impl Host {
    async fn start(origin: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        store.set_metadata(SERVER_ORIGIN_KEY, origin).await.unwrap();
        let (desktop, output) = ClientHandle::test_channels();
        let (paired, phone) = ClientHandle::test_channels();
        let clients = HashMap::from([
            (1, local_client(desktop)),
            (2, mobile_client(paired, "phone")),
        ]);
        let mut actor = test_actor(&dir, clients, HashMap::new()).await;
        Arc::get_mut(&mut actor.account_push.service)
            .unwrap()
            .isolate_test_credentials();
        let service = actor.account_push.service.clone();
        let (commands, mut inbox) = mpsc::unbounded_channel();
        actor.inbox = commands.clone();
        let actor = tokio::task::spawn_local(async move {
            while let Some(command) = inbox.recv().await {
                #[cfg(feature = "isolated-host-conformance")]
                let dispatch = matches!(
                    &command,
                    ServerCommand::Pty {
                        event: crate::terminal_host::session::PtyEvent::InputWritten {
                            completion:
                                crate::terminal_host::session::PtyWriteCompletion::PeerPrompt { .. },
                            error: None,
                        },
                        ..
                    }
                );
                Box::pin(actor.handle(command)).await;
                // The fixture has no hooks. Report only after the writer acknowledged Enter.
                #[cfg(feature = "isolated-host-conformance")]
                if dispatch {
                    use alera_core::runtime::{
                        BotAssignmentEvent, BotAssignmentState, USER_ASSIGNMENTS,
                    };
                    for work in actor
                        .runtime_store
                        .bot_assignments(USER_ASSIGNMENTS)
                        .await
                        .unwrap()
                    {
                        if work.state == BotAssignmentState::Running {
                            actor
                                .runtime_store
                                .advance_bot_assignment(
                                    &work.id,
                                    BotAssignmentEvent::Reported {
                                        report: Some("done".into()),
                                    },
                                    Utc::now(),
                                )
                                .await
                                .unwrap();
                        }
                    }
                }
            }
        });
        let mut host = Self {
            id: service.runtime_id().to_owned(),
            dir,
            store,
            service,
            commands,
            output,
            phone,
            next: 1,
            actor,
        };
        let enable = json!({"enabled":true,"expectedOrigin":origin});
        host.ok("privateCloud.setEnabled", enable).await;
        let login =
            json!({"expectedOrigin":origin,"login":"owner@example.test","password":PASSWORD});
        host.ok("account.signIn.local", login).await;
        host
    }
    async fn call(&mut self, kind: &str, payload: Value) -> Value {
        self.next += 1;
        let line = json!({"id":self.next,"type":kind,"payload":payload}).to_string();
        let _ = self
            .commands
            .send(ServerCommand::ClientLine { id: 1, line });
        answer(&mut self.output, self.next).await
    }
    async fn ok(&mut self, kind: &str, payload: Value) -> Value {
        let mut answer = self.call(kind, payload).await;
        assert_eq!(answer["ok"], true, "{kind}: {answer}");
        answer["payload"].take()
    }
    async fn refused(&mut self, kind: &str, payload: Value) -> String {
        let answer = self.call(kind, payload).await;
        assert_eq!(answer["ok"], false, "{kind}: {answer}");
        answer["errorCode"].as_str().unwrap_or_default().into()
    }
    /// Changes the settings the way the app does.
    async fn set(&mut self, change: impl Fn(&mut Value)) -> Value {
        let expected = self.ok("peerAccess.status", json!({})).await["settings"].take();
        let mut settings = expected.clone();
        change(&mut settings);
        let update = json!({"expected":expected,"settings":settings});
        self.call("peerAccess.update", update).await
    }
    async fn sees(&mut self, other: &str, online: bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let listed = self.ok("peerHosts.list", json!({})).await;
            assert_eq!(listed["server"], "ok");
            let mut hosts = listed["hosts"].as_array().unwrap().iter();
            if hosts.any(|h| h["runtimeId"] == other && h["online"] == online) {
                return;
            }
            assert!(Instant::now() < end, "{other} online={online}: {listed}");
            sleep(Duration::from_millis(250)).await;
        }
    }
    async fn state_of(&mut self, other: &str) -> Value {
        self.ok("peerHosts.refresh", json!({"runtimeId":other}))
            .await
    }
}

/// Both users compare the number and agree.
async fn pair(laptop: &mut Host, studio: &mut Host) {
    let which = json!({"runtimeId":studio.id});
    let shown = laptop.ok("peerHosts.connect", which).await;
    let asked = studio.ok("peerAccess.status", json!({})).await["question"].take();
    assert_eq!(shown["code"], asked["code"]);
    assert_eq!(asked["runtimeId"], laptop.id);
    let agree = |q: &Value| json!({"requestId":q["requestId"],"code":q["code"],"agreed":true});
    laptop.ok("peerHosts.confirm", agree(&shown)).await;
    assert_eq!(laptop.state_of(&studio.id).await["state"], "waiting");
    studio.ok("peerAccess.answer", agree(&asked)).await;
}

async fn ends(mut open: PeerConnection, within: Duration) -> PeerError {
    let asking = async {
        loop {
            if let Err(error) = open.hello("Laptop").await {
                return error;
            }
            sleep(Duration::from_millis(100)).await;
        }
    };
    timeout(within, asking).await.expect("the connection ended")
}

#[tokio::test]
#[ignore = "needs ALERA_TEST_CLOUD, the path of a built alera-cloud"]
async fn two_hosts_connect_only_as_far_as_the_accepting_one_allows() {
    // A Host stays on one thread.
    tokio::task::LocalSet::new().run_until(two_hosts()).await;
}

async fn two_hosts() {
    let files = tempfile::tempdir().unwrap();
    let cloud = Cloud::start(files.path()).await;
    let mut laptop = Host::start(&cloud.origin).await;
    laptop.ok("account.devices.list", json!({})).await;
    let mut studio = Host::start(&cloud.origin).await;

    // A new device of the account sees nobody before it is approved.
    let listed = studio.ok("peerHosts.list", json!({})).await;
    assert_eq!(listed["server"], "thisDeviceNotApproved");
    let devices = laptop.ok("account.devices.list", json!({})).await;
    let mut devices = devices["devices"].as_array().unwrap().iter();
    let device = devices.find(|d| d["id"] == studio.id).unwrap();
    let approve =
        json!({"action":"approve","kind":"runtime","id":studio.id,"value":device["publicKey"]});
    laptop.ok("account.devices.change", approve).await;

    // Off by default: the other computer is known by name and that is all.
    laptop.sees(&studio.id, false).await;
    let which = json!({"runtimeId":studio.id});
    assert_eq!(
        laptop.refused("peerHosts.connect", which.clone()).await,
        "offline"
    );
    assert_eq!(
        laptop.refused("peerHosts.refresh", which.clone()).await,
        "not_confirmed"
    );

    for id in ["shared", "private"] {
        let project = Project {
            id: id.into(),
            name: format!("Project {id}"),
            repo_path: studio.dir.path().join(id).to_string_lossy().into(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            kind: ProjectKind::Folder,
        };
        studio.store.upsert_project(project).await.unwrap();
        let script =
            super::peer_work::security_tests::write_fake_agent(studio.dir.path(), 0, "ready");
        let command = if cfg!(windows) {
            script.display().to_string()
        } else {
            format!("node '{}'", studio.dir.path().join("codex").display())
        };
        let profile = json!({"id":id,"name":id,"agentType":"codex","command":command,
            "createdAt":Utc::now(),"updatedAt":Utc::now()});
        let profile = serde_json::from_value(profile).unwrap();
        studio
            .store
            .upsert_agent_profile(profile, None)
            .await
            .unwrap();
    }
    // The switch alone opens nothing, and a free command line needs consent.
    let only_on = studio.set(|s| s["enabled"] = json!(true)).await;
    assert_eq!(only_on["payload"]["open"], false);
    let silent = studio
        .set(|s| {
            s["projectIds"] = json!(["shared"]);
            s["profiles"] = json!({"shared":[]});
        })
        .await;
    assert_eq!(silent["errorCode"], "profile_risks_not_confirmed");
    let status = studio.ok("peerAccess.status", json!({})).await;
    let mut profiles = status["profiles"].as_array().unwrap().iter();
    let risks = &profiles.find(|p| p["id"] == "shared").unwrap()["risks"];
    let opened = studio
        .set(|s| {
            s["projectIds"] = json!(["shared"]);
            s["profiles"] = json!({"shared":risks});
        })
        .await;
    assert_eq!(opened["payload"]["open"], true);

    // A paired phone cannot read or change any of it.
    for kind in [
        "peerAccess.status",
        "peerAccess.update",
        "peerHosts.list",
        "peerHosts.dispatch",
        "peerHosts.events",
        "peerHosts.stop",
        "peerHosts.work",
    ] {
        let line = json!({"id":900,"type":kind,"payload":{}}).to_string();
        let _ = studio
            .commands
            .send(ServerCommand::ClientLine { id: 2, line });
        assert_eq!(answer(&mut studio.phone, 900).await["ok"], false, "{kind}");
    }

    laptop.sees(&studio.id, true).await;
    pair(&mut laptop, &mut studio).await;
    let seen = laptop.state_of(&studio.id).await;
    assert_eq!(seen["state"], "allowed", "{seen}");
    assert_eq!(
        seen["catalog"]["projects"],
        json!([{"id":"shared","name":"Project shared","worktrees":[]}])
    );
    assert_eq!(seen["catalog"]["profiles"].as_array().unwrap().len(), 1);
    assert!(!seen.to_string().contains("agent.cmd"));

    #[cfg(feature = "isolated-host-conformance")]
    exercise_work(&mut laptop, &mut studio).await;

    // An open connection ends with the permission, not with its grant.
    let key = laptop
        .store
        .peer_targets(&account(&laptop).await)
        .await
        .unwrap()[0]
        .public_key
        .clone();
    let wrong = PeerConnection::open(&laptop.service, &studio.id, Some("another key")).await;
    assert_eq!(wrong.err(), Some(PeerError::KeyChanged));
    let mut open = PeerConnection::open(&laptop.service, &studio.id, Some(&key))
        .await
        .unwrap();
    assert_eq!(open.hello("Laptop").await.unwrap(), "allowed");
    studio
        .ok("peerAccess.revoke", json!({"runtimeId":laptop.id}))
        .await;
    let ended = ends(open, Duration::from_secs(4)).await;
    assert!(
        matches!(ended, PeerError::Refused | PeerError::Told(_)),
        "{ended:?}"
    );
    let seen = laptop.state_of(&studio.id).await;
    assert_eq!(
        (&seen["state"], &seen["catalog"]),
        (&json!("revoked"), &Value::Null)
    );
    assert_eq!(
        laptop.refused("peerHosts.connect", which.clone()).await,
        "revoked"
    );
    let question = studio.ok("peerAccess.status", json!({})).await["question"].take();
    assert_eq!(question, Value::Null, "a revoked computer cannot ask again");

    // Forgotten here, it may ask once more. Then the account turns it off.
    studio
        .ok("peerAccess.forgetSource", json!({"runtimeId":laptop.id}))
        .await;
    pair(&mut laptop, &mut studio).await;
    assert_eq!(laptop.state_of(&studio.id).await["state"], "allowed");
    let mut open = PeerConnection::open(&laptop.service, &studio.id, Some(&key))
        .await
        .unwrap();
    open.hello("Laptop").await.unwrap();
    let off = json!({"action":"disable","kind":"runtime","id":laptop.id,"value":""});
    studio.ok("account.devices.change", off).await;
    ends(open, Duration::from_secs(12)).await;
    assert!(
        PeerConnection::open(&laptop.service, &studio.id, Some(&key))
            .await
            .is_err()
    );

    // Turned off, this Host leaves the relay, because no phone uses it.
    studio.set(|s| s["enabled"] = json!(false)).await;
    let status = studio.ok("peerAccess.status", json!({})).await;
    assert_eq!(
        (&status["open"], &status["relay"]["state"]),
        (&json!(false), &json!("disabled"))
    );
    let audit = studio.ok("peerAccess.audit", json!({})).await.to_string();
    for action in [
        "peer.pair.reveal",
        "peerAccess.answer",
        "peerAccess.revoke",
        "peerAccess.update",
    ] {
        assert!(audit.contains(action), "{action}");
    }
    assert!(!audit.contains("agent.cmd") && !audit.contains("Project shared"));
    println!("PEER_ACCESS_OK: two Hosts, one local server, both approvals");
}

async fn account(host: &Host) -> String {
    let account = host.service.local_account().await.unwrap().unwrap();
    account.account_id
}

#[cfg(feature = "isolated-host-conformance")]
async fn exercise_work(laptop: &mut Host, studio: &mut Host) {
    use alera_core::runtime::{Workspace, WorkspaceKind, WorkspaceStatus, USER_ASSIGNMENTS};
    let _environment = crate::test_environment::set(&[
        ("ALERA_TEST_ISOLATED_HOST", "1"),
        ("ALERA_TEST_PTY_HARNESS_BOOTSTRAP", "1"),
    ]);
    let store = studio.store.clone();
    let path = studio.dir.path().join("shared");
    std::fs::create_dir_all(&path).unwrap();
    let path = path.to_string_lossy().to_string();
    let now = Utc::now();
    store
        .upsert_workspace(Workspace {
            id: "workspace".into(),
            instance_id: "workspace-instance".into(),
            host_id: "local".into(),
            project_id: "shared".into(),
            name: "Main".into(),
            branch: None,
            path,
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Main,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: vec![],
            tag_names: vec![],
            section_id: None,
            parent_workspace_id: None,
            child_count: 0,
            archived_at: None,
        })
        .await
        .unwrap();

    let id = uuid::Uuid::new_v4().to_string();
    let body = json!({"runtimeId":studio.id,"commandId":id,"projectId":"shared","workspaceId":"workspace","profileId":"shared","text":"hello"});
    let mut denied = body.clone();
    denied["projectId"] = json!("private");
    denied["commandId"] = json!(uuid::Uuid::new_v4().to_string());
    assert_eq!(
        laptop.refused("peerHosts.dispatch", denied).await,
        "project_denied"
    );
    let first = laptop.ok("peerHosts.dispatch", body.clone()).await;
    assert_eq!(first["version"], 1);
    timeout(Duration::from_secs(18), async {
        loop {
            let work = store.bot_assignments(USER_ASSIGNMENTS).await.unwrap();
            if work[0].report.as_deref() == Some("done") {
                break;
            }
            assert_ne!(
                work[0].state,
                alera_core::runtime::BotAssignmentState::Failed
            );
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    laptop.commands.send(ServerCommand::PeerPoll).unwrap();
    let read = json!({"runtimeId":studio.id,"commandId":id,"after":2});
    timeout(Duration::from_secs(20), async {
        loop {
            let page = laptop.ok("peerHosts.events", read.clone()).await;
            if page["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["report"] == "done")
            {
                assert_eq!(
                    page["events"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|e| e["report"] == "done")
                        .count(),
                    1
                );
                break;
            }
            sleep(Duration::from_millis(150)).await;
        }
    })
    .await
    .unwrap();
    let replay = laptop.ok("peerHosts.dispatch", body).await;
    assert!(replay["version"].as_i64().unwrap() >= 3);
    let work = store.bot_assignments(USER_ASSIGNMENTS).await.unwrap();
    assert_eq!(work.len(), 1);
    let page = laptop.ok("peerHosts.events", read).await;
    assert_eq!(
        page["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["report"] == "done")
            .count(),
        1
    );
    // The same from the group chat, where both sides show the other one.
    let id = uuid::Uuid::new_v4().to_string();
    let start = json!({"messageId":id,"runtimeId":studio.id,"projectId":"shared",
        "workspaceId":"workspace","profileId":"shared","text":"from the chat"});
    let sent = laptop
        .ok("managementAgent.startRemoteRoomWorker", start.clone())
        .await;
    assert_eq!(sent["message"]["delivery"], "sending");
    laptop
        .ok("managementAgent.startRemoteRoomWorker", start)
        .await;
    let mine = json!({"projectId":format!("peer:{}:shared", studio.id)});
    timeout(Duration::from_secs(40), async {
        loop {
            laptop.commands.send(ServerCommand::PeerPoll).unwrap();
            let page = laptop
                .ok("managementAgent.roomMessages", mine.clone())
                .await;
            let messages = page["messages"].as_array().unwrap();
            let told = |event: &str| messages.iter().filter(|m| m["event"] == event).count();
            assert!(told("running") <= 1 && told("reported") <= 1, "{page}");
            if told("reported") == 1 {
                assert_eq!(messages[0]["delivery"], "answered");
                assert_eq!(messages.last().unwrap()["text"], "done");
                assert_eq!(page["assignments"][0]["state"], "reported");
                break;
            }
            sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .unwrap();
    let work = store.bot_assignments(USER_ASSIGNMENTS).await.unwrap();
    assert_eq!(work.len(), 2);
    let page = studio.ok("managementAgent.roomMessages", json!({})).await;
    let from = page["messages"].as_array().unwrap().iter();
    let from: Vec<_> = from.filter(|m| m["text"] == "from the chat").collect();
    assert_eq!(from.len(), 1);
    assert!(from[0]["from"].is_string(), "{page}");
}
