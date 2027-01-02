#[cfg(feature = "isolated-host-conformance")]
use super::super::bot_worker_dispatch_tests::Fixture;
#[cfg(all(feature = "isolated-host-conformance", windows))]
use super::super::peer_dispatch_shell::take_peer_launch_note;
#[cfg(feature = "isolated-host-conformance")]
use crate::terminal_host::peer_access::scope::profile_risks;
#[cfg(feature = "isolated-host-conformance")]
use crate::terminal_host::peer_access::PeerIdentity;
#[cfg(feature = "isolated-host-conformance")]
use crate::terminal_host::server::peer_file_writing::PeerFileStep;
#[cfg(feature = "isolated-host-conformance")]
use crate::terminal_host::server::{ServerActor, ServerCommand};
#[cfg(feature = "isolated-host-conformance")]
use serde_json::json;
#[cfg(feature = "isolated-host-conformance")]
use serde_json::Value;

#[cfg(feature = "isolated-host-conformance")]
fn peer(key: &str) -> PeerIdentity {
    PeerIdentity {
        account_id: "account".into(),
        runtime_id: "source".into(),
        public_key: key.into(),
    }
}

#[cfg(feature = "isolated-host-conformance")]
fn body(id: &str, text: &str) -> Value {
    json!({"commandId":id,"projectId":"project","workspaceId":"workspace","profileId":"worker","text":text})
}

#[cfg(feature = "isolated-host-conformance")]
async fn allow(actor: &mut ServerActor, key: &str) {
    let store = actor.runtime_store.clone();
    actor.account_push.private_cloud_enabled = true;
    // Other computers are only known with a server of the user's own.
    let runtime_dir = actor.runtime_dir.clone();
    let private = actor
        .account_push
        .service
        .with_private_server(runtime_dir)
        .unwrap();
    actor.account_push.service = std::sync::Arc::new(private);
    actor
        .account_push
        .service
        .install_isolated_account("account")
        .await
        .unwrap();
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.enabled = true;
    settings.all_projects = false;
    settings.all_agents = false;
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

#[cfg(feature = "isolated-host-conformance")]
async fn drain(actor: &mut ServerActor) {
    for (_, mut session) in actor.sessions.drain() {
        drop(session.terminate(true, &actor.history, 1024));
    }
}

#[cfg(feature = "isolated-host-conformance")]
async fn set_profile(actor: &ServerActor, agent_type: &str, command: &str) {
    let store = actor.runtime_store.clone();
    let mut profile = store.find_agent_profile("worker").await.unwrap().unwrap();
    let revision = profile.revision;
    profile.agent_type = agent_type.to_string();
    profile.command = command.to_string();
    store
        .upsert_agent_profile(profile, Some(revision))
        .await
        .unwrap();
}

#[cfg(windows)]
fn python_exe() -> std::path::PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join("python.exe"))
        .find(|path| std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0))
        .expect("python.exe on PATH")
}

pub(crate) fn write_fake_agent(
    dir: &std::path::Path,
    delay: u64,
    gate: &str,
) -> std::path::PathBuf {
    let script = dir.join("agent.cmd");
    #[cfg(windows)]
    let python = python_exe();
    #[cfg(not(windows))]
    let python = std::path::PathBuf::from("python3");
    #[cfg(windows)]
    let node = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join("node.exe"))
        .find(|path| std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0))
        .expect("node.exe on PATH");
    #[cfg(not(windows))]
    let node = std::path::PathBuf::from("node");
    let script_text = format!(
        "@echo off\r\nsetlocal DisableDelayedExpansion\r\n>>\"%~dp0args.txt\" echo(%*\r\n>>\"%~dp0runs.txt\" echo ran\r\n\"{}\" \"%~dp0codex\"\r\n",
        node.display()
    );
    std::fs::write(&script, script_text).unwrap();
    let launcher = format!(
        r#"require('child_process').execFileSync({}, [__dirname+'/read.py'], {{stdio:'inherit'}});"#,
        serde_json::json!(python)
    );
    std::fs::write(dir.join("codex"), launcher).unwrap();
    // The fake Agent uses UTF-8 console input and records raw bytes because
    // libuv translates Windows key events.
    let program = r#"import os, sys, time
from pathlib import Path
root=Path(__file__).parent
if os.name=='nt':
    import ctypes
    from ctypes import wintypes
    kernel=ctypes.WinDLL("kernel32", use_last_error=True)
    handle=kernel.GetStdHandle(-10)
    mode=wintypes.DWORD()
    assert kernel.GetConsoleMode(handle,ctypes.byref(mode))
    assert kernel.SetConsoleCP(65001)
    assert kernel.SetConsoleMode(handle,(mode.value|0x0200)&~0x0007)
    kernel.SetConsoleOutputCP(65001)
    def read():
        count=wintypes.DWORD()
        buf=ctypes.create_string_buffer(512)
        kernel.ReadFile(handle,buf,512,ctypes.byref(count),None)
        return buf.raw[:count.value]
else:
    import tty
    tty.setraw(0)
    def read(): return os.read(0,512)
time.sleep(DELAY/1000)
(root/'ready').touch()
def paint(text):
    sys.stdout.write('\x1b[2J\x1b[H\x1b[?25h'+text)
    sys.stdout.flush()
paint('Please sign in' if 'GATE'=='login' else '\u203a Ask Codex to do anything\n? for shortcuts\x1b[1;3H')
data=b''
while True:
    data+=read()
    (root/'input.bin').write_bytes(data)
    if b'\x1b[201~' in data:
        paint('Trust this folder?' if 'GATE'=='after' else '\u203a pasted')
        if data.endswith(b'\r'):
            time.sleep(15)
            break
"#;
    std::fs::write(
        dir.join("read.py"),
        program
            .replace("DELAY", &delay.to_string())
            .replace("GATE", gate),
    )
    .unwrap();
    script
}

#[cfg(all(feature = "isolated-host-conformance", windows))]
async fn exercise_cmd(kind: &str) {
    use std::time::Duration;
    let _environment = crate::test_environment::set(&[
        ("ALERA_TEST_ISOLATED_HOST", "1"),
        ("ALERA_TEST_INTERACTIVE_SHELL", "cmd.exe"),
        ("ALERA_TEST_PTY_HARNESS_BOOTSTRAP", "1"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let script = write_fake_agent(dir.path(), if kind == "slow" { 5000 } else { 0 }, kind);
    if kind == "exit" {
        std::fs::write(&script, "@exit /b 1\r\n").unwrap();
    }
    let script = if kind == "missing" {
        dir.path().join("missing.cmd")
    } else {
        script
    };
    let pwned = dir.path().join("pwned.txt");
    let text = format!(
        "請用繁體中文保留「派工順序」與原文。\na %OS% !VAR! \"x&echo BROKEN\" \" --danger \"\nline\u{1b} & echo PWNED>\"{}\"\necho PWNED>\"{}\"",
        pwned.display(),
        pwned.display()
    );
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = tx;
    set_profile(actor, "codex", &script.display().to_string()).await;
    allow(actor, "key").await;
    let id = uuid::Uuid::new_v4().to_string();
    let request = body(&id, &text);
    let start = actor
        .authorized_peer_work(peer("key"), "peer.dispatch", request.clone())
        .await
        .unwrap();
    assert_eq!(start["events"][0]["state"], "preparing");
    assert_eq!(start["version"], 1);
    let note = take_peer_launch_note().unwrap();
    let session = actor.sessions.values().next().unwrap();
    let (sid, instance) = (session.id.clone(), session.instance_id());
    let path = dir.path().join("input.bin");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(36);
    let mut early = false;
    let mut result = Value::Null;
    while let Ok(Some(cmd)) = tokio::time::timeout_at(deadline, rx.recv()).await {
        Box::pin(actor.handle(cmd)).await;
        early |= path.exists() && !dir.path().join("ready").exists();
        if actor.agent_identity_probe.peer_starts.is_empty() {
            result = actor
                .authorized_peer_work(
                    peer("key"),
                    "peer.events",
                    json!({"commandId":id,"after":1}),
                )
                .await
                .unwrap();
            break;
        }
    }
    let delivered = actor
        .sessions
        .get(&sid)
        .is_some_and(|s| s.initial_agent_prompt_delivered);
    actor.handle_terminal_startup_input(
        sid.clone(),
        instance,
        note.shell.clone(),
        note.command.clone(),
        note.task.clone(),
    );
    let replay = actor
        .authorized_peer_work(peer("key"), "peer.dispatch", request)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let output = actor.sessions.get(&sid).map(|s| {
        let (_, a, b) = s.snapshot_tail_segments(480);
        String::from_utf8_lossy(&[a, b].concat()).to_string()
    });
    let sessions = actor.sessions.len();
    drain(actor).await;
    let input = std::fs::read(&path).unwrap_or_default();
    let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap_or_default();
    let runs = std::fs::read_to_string(dir.path().join("runs.txt")).unwrap_or_default();
    assert!(!pwned.exists(), "an extra command ran");
    assert_eq!(sessions, 1);
    assert_eq!(replay["version"], result["version"]);
    assert!(!early);
    assert!(note.shell.to_ascii_lowercase().ends_with("cmd.exe"));
    assert_eq!(note.arguments, ["/d"]);
    assert_eq!(note.command, script.display().to_string());
    for needle in ["%OS%", "!VAR!", "BROKEN", "--danger", "Windows_NT", "PWNED"] {
        assert!(
            !note.command.contains(needle)
                && !args.contains(needle)
                && note.arguments.iter().all(|a| !a.contains(needle))
        );
    }
    let success = matches!(kind, "ready" | "slow");
    assert_eq!(delivered, success, "{kind}: {result} {output:?} {runs:?}");
    if success {
        assert_eq!(result["events"][0]["state"], "running");
        assert_eq!(runs.lines().count(), 1);
        let task = note.task.unwrap();
        assert!(crate::terminal_host::orchestration::agent_prompt_injection::sanitize_agent_prompt_text(&task).contains("%OS% !VAR! \"x&echo BROKEN\" \" --danger \"\nline<0x1B>"));
        let mut expected=crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes(&task);
        expected.push(b'\r');
        assert_eq!(input, expected);
    } else {
        assert_eq!(result["events"][0]["state"], "failed", "{result}");
        assert_eq!(result["events"][0]["code"], "prompt_not_deliverable");
        if kind == "after" {
            assert!(input.ends_with(b"\x1b[201~"));
        } else {
            assert!(input.is_empty());
        }
    }
}

#[cfg(all(feature = "isolated-host-conformance", windows))]
#[tokio::test]
async fn peer_dispatch_cmd_agent_receives_task_as_input_not_arguments() {
    Box::pin(exercise_cmd("ready")).await;
}

#[cfg(all(feature = "isolated-host-conformance", windows))]
#[tokio::test]
async fn peer_dispatch_waits_five_seconds_for_the_real_composer() {
    Box::pin(exercise_cmd("slow")).await;
}

#[cfg(all(feature = "isolated-host-conformance", windows))]
#[tokio::test]
async fn peer_dispatch_never_pastes_into_a_shell_or_login_screen() {
    for kind in ["exit", "missing", "login"] {
        Box::pin(exercise_cmd(kind)).await;
    }
}

#[cfg(all(feature = "isolated-host-conformance", windows))]
#[tokio::test]
async fn peer_dispatch_rechecks_trust_before_enter() {
    Box::pin(exercise_cmd("after")).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn peer_dispatch_stdin_script_agent_is_refused_before_it_starts() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    set_profile(actor, "amp", "echo").await;
    allow(actor, "key").await;
    let id = uuid::Uuid::new_v4().to_string();
    let owner = json!(["account", "source", "key"]).to_string();
    assert_eq!(
        actor
            .authorized_peer_work(peer("key"), "peer.dispatch", body(&id, "hello"))
            .await,
        Err("prompt_not_deliverable")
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
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key-a").await;
    let id = uuid::Uuid::new_v4().to_string();
    let task = body(&id, "hello");
    let started = actor
        .authorized_peer_work(peer("key-a"), "peer.dispatch", task.clone())
        .await
        .unwrap();
    assert_eq!(started["events"][0]["state"], "preparing", "{started}");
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
    // It is there, so nobody may read this as a message that never came.
    for (kind, request) in [
        ("peer.events", json!({"commandId":id,"after":0})),
        ("peer.stop", json!({"commandId":id,"version":1})),
    ] {
        assert_eq!(
            actor
                .authorized_peer_work(peer("key-b"), kind, request)
                .await,
            Err("source_changed"),
            "{kind}"
        );
    }
    assert_eq!(actor.sessions.len(), 1);
    assert_eq!(
        actor
            .authorized_peer_work(
                peer("key-a"),
                "peer.stop",
                json!({"commandId":id,"version":1})
            )
            .await,
        Err("not_approved")
    );
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn peer_dispatch_approved_source_can_stop_after_scope_leaves() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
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
            json!({"commandId":first,"version":1}),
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
    settings.enabled = false;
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
            json!({"commandId":second,"version":1}),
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
                json!({"commandId":second,"version":2})
            )
            .await,
        Err("not_approved")
    );
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn closing_access_stops_a_task_the_agent_does_not_have_yet() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    for (choice, state) in [(None, "stopped"), (Some("keep"), "preparing")] {
        let mut fixture = Fixture::new(true).await;
        let actor = &mut fixture.actor;
        allow(actor, "key").await;
        let id = uuid::Uuid::new_v4().to_string();
        actor
            .authorized_peer_work(peer("key"), "peer.dispatch", body(&id, "hello"))
            .await
            .unwrap();
        let store = actor.runtime_store.clone();
        let owner = json!(["account", "source", "key"]).to_string();
        let (assignment, _) = store.peer_command(&owner, &id).await.unwrap().unwrap();
        assert!(actor.waits_for_peer_task(&assignment));

        let settings = store.peer_access_settings().await.unwrap();
        let mut off = settings.clone();
        off.enabled = false;
        let mut request = json!({"expected":settings,"settings":off});
        if let Some(choice) = choice {
            request["activeWork"] = json!(choice);
        }
        let status = actor
            .handle_peer_access("peerAccess.update", &request)
            .await
            .unwrap();
        assert_eq!(status["activeWorkAction"], json!(choice));
        assert_eq!(actor.waits_for_peer_task(&assignment), choice.is_some());
        // What the user kept is not stopped by the look before the task.
        let start = actor.agent_identity_probe.peer_starts.keys().next();
        if let Some(start) = start.cloned() {
            assert!(actor.may_give_peer_task(&start).await);
        }
        let item = store.bot_assignment(&assignment).await.unwrap().unwrap();
        assert_eq!(json!(item.state), state);
        drain(actor).await;
    }
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn failed_starts_and_a_new_key_do_not_reset_the_daily_limit() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    // This Agent is refused before it starts, and its record is dropped.
    set_profile(actor, "amp", "echo").await;
    allow(actor, "key-a").await;
    let store = actor.runtime_store.clone();
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.daily_limit = 2;
    store.set_peer_access_settings(&settings).await.unwrap();
    let ids: Vec<String> = (0..2).map(|_| uuid::Uuid::new_v4().to_string()).collect();
    // Trying the same command again is another start.
    for refusal in [
        "prompt_not_deliverable",
        "prompt_not_deliverable",
        "daily_limit",
        "daily_limit",
    ] {
        assert_eq!(
            actor
                .authorized_peer_work(peer("key-a"), "peer.dispatch", body(&ids[0], "hello"))
                .await,
            Err(refusal)
        );
    }
    let counts = store.peer_counts("account", "source").await.unwrap();
    assert_eq!(counts, (0, 2));
    allow(actor, "key-b").await;
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.daily_limit = 2;
    store.set_peer_access_settings(&settings).await.unwrap();
    assert_eq!(
        actor
            .authorized_peer_work(peer("key-b"), "peer.dispatch", body(&ids[1], "hello"))
            .await,
        Err("daily_limit")
    );
    for (account, runtime) in [("account", "other"), ("other", "source")] {
        let counts = store.peer_counts(account, runtime).await.unwrap();
        assert_eq!(counts, (0, 0));
    }
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn work_that_started_is_counted_once_and_answers_at_the_limit() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let store = actor.runtime_store.clone();
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.daily_limit = 1;
    store.set_peer_access_settings(&settings).await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    for _ in 0..3 {
        let told = actor
            .authorized_peer_work(peer("key"), "peer.dispatch", body(&id, "hello"))
            .await
            .unwrap();
        assert_eq!(told["events"][0]["state"], "preparing");
        let counts = store.peer_counts("account", "source").await.unwrap();
        assert_eq!(counts, (1, 1));
    }
    assert_eq!(actor.sessions.len(), 1);
    let other = uuid::Uuid::new_v4().to_string();
    assert_eq!(
        actor
            .authorized_peer_work(peer("key"), "peer.dispatch", body(&other, "hello"))
            .await,
        Err("daily_limit")
    );
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_task_still_to_be_given_is_not_taken_for_lost() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let id = uuid::Uuid::new_v4().to_string();
    actor
        .authorized_peer_work(peer("key"), "peer.dispatch", body(&id, "hello"))
        .await
        .unwrap();
    // The group chat is looked at while the Agent still starts.
    actor.rooms.enabled = true;
    actor.handle_room_tick(chrono::Utc::now()).await;
    let open = actor.runtime_store.open_room_messages().await.unwrap();
    let task = open.iter().find(|message| message.text == "hello").unwrap();
    assert_eq!(json!(task.delivery), "sending");
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_task_is_not_given_after_its_permission_is_gone() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    for change in ["none", "project", "profile", "source", "account", "key"] {
        let mut fixture = Fixture::new(true).await;
        let actor = &mut fixture.actor;
        allow(actor, "key").await;
        let id = uuid::Uuid::new_v4().to_string();
        actor
            .authorized_peer_work(peer("key"), "peer.dispatch", body(&id, "hello"))
            .await
            .unwrap();
        let store = actor.runtime_store.clone();
        let owner = json!(["account", "source", "key"]).to_string();
        let (assignment, _) = store.peer_command(&owner, &id).await.unwrap().unwrap();
        let start = actor.agent_identity_probe.peer_starts.keys().next();
        let start = start.unwrap().clone();

        let mut settings = store.peer_access_settings().await.unwrap();
        match change {
            "project" => {
                settings.project_ids = ["other".to_owned()].into_iter().collect();
            }
            "profile" => settings.profiles.clear(),
            "source" => {
                let none = Default::default();
                store
                    .limit_peer_source("account", "source", Some(&none), None)
                    .await
                    .unwrap();
            }
            "account" => store.clear_alera_account().await.unwrap(),
            "key" => store
                .approve_peer_source("account", "source", "Name", "new")
                .await
                .unwrap(),
            _ => {}
        }
        store.set_peer_access_settings(&settings).await.unwrap();

        let given = actor.may_give_peer_task(&start).await;
        assert_eq!(given, change == "none", "{change}");
        assert_eq!(actor.waits_for_peer_task(&assignment), given, "{change}");
        let item = store.bot_assignment(&assignment).await.unwrap().unwrap();
        let state = if given { "preparing" } else { "stopped" };
        assert_eq!(json!(item.state), state, "{change}");
        // Looking at old work leaves the newer approval alone.
        let source = store.peer_sources("account").await.unwrap().remove(0);
        assert_eq!(json!(source.state), "allowed", "{change}");
        drain(actor).await;
    }
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn received_files_stay_when_the_database_cannot_name_them() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let fixture = Fixture::new(true).await;
    let actor = &fixture.actor;
    let folder = actor
        .runtime_dir
        .join("peer-files")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("shot.png"), b"kept").unwrap();
    sqlx::query("ALTER TABLE peerIncomingFiles RENAME TO unreadable")
        .execute(actor.runtime_store.pool())
        .await
        .unwrap();
    actor.cleanup_peer_files().await;
    assert!(folder.join("shot.png").exists());
    sqlx::query("ALTER TABLE unreadable RENAME TO peerIncomingFiles")
        .execute(actor.runtime_store.pool())
        .await
        .unwrap();
    actor.cleanup_peer_files().await;
    assert!(!folder.exists());
}

#[cfg(feature = "isolated-host-conformance")]
fn with_file(command: &str, file: &str, content: &[u8]) -> Value {
    use sha2::Digest as _;
    let mut task = body(command, "Look at the file");
    task["attachments"] = json!([{"fileId":file,"name":"note.txt","size":content.len(),
        "sha256":hex::encode(sha2::Sha256::digest(content))}]);
    task
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_list_that_refuses_ends_a_task_with_files_without_an_assignment() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let store = actor.runtime_store.clone();
    let order = serde_json::from_value(json!([{"agent":"amp"}])).unwrap();
    store.set_bot_dispatch_order(order).await.unwrap();
    let [first, second, file] = [(); 3].map(|()| uuid::Uuid::new_v4().to_string());
    // Accepted while open, refused once the files are there.
    actor
        .authorized_peer_work(
            peer("key"),
            "peer.dispatch",
            with_file(&first, &file, b"hello"),
        )
        .await
        .unwrap();
    store
        .set_metadata("agents.restrictDispatch", "1")
        .await
        .unwrap();
    let kept = send_part(actor, chunk(&first, &file, b"hello"))
        .await
        .unwrap();
    assert_eq!(kept["started"], false);
    let read = json!({"commandId":first,"after":0});
    let ended = actor
        .authorized_peer_work(peer("key"), "peer.events", read)
        .await
        .unwrap();
    assert_ne!(ended["awaitingFiles"], true, "{ended}");
    assert!(actor.sessions.is_empty());
    // Refused before any room is taken.
    let refused = actor
        .authorized_peer_work(
            peer("key"),
            "peer.dispatch",
            with_file(&second, &file, b"hello"),
        )
        .await;
    assert_eq!(refused, Err("profile_denied"));
    let owner = json!(["account", "source", "key"]).to_string();
    assert!(store.peer_command(&owner, &first).await.unwrap().is_none());
    assert!(store
        .peer_pending_dispatch(&owner, &second)
        .await
        .unwrap()
        .is_none());
}

/// The steps of the server actor one after the other.
#[cfg(feature = "isolated-host-conformance")]
async fn send_part(actor: &mut ServerActor, part: Value) -> Result<Value, &'static str> {
    match actor.begin_peer_file(peer("key"), part).await? {
        PeerFileStep::Told(told) => Ok(told),
        PeerFileStep::Write(write) => actor.end_peer_file(write.run().await).await,
    }
}

#[cfg(feature = "isolated-host-conformance")]
fn chunk(command: &str, file: &str, content: &[u8]) -> Value {
    use base64::Engine as _;
    json!({"commandId":command,"fileId":file,"offset":0,
        "data":base64::engine::general_purpose::STANDARD.encode(content)})
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn complete_files_wait_for_a_free_place_and_then_start_once() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let [first, second, file] = [(); 3].map(|()| uuid::Uuid::new_v4().to_string());
    let task = with_file(&first, &file, b"hello");
    for task in [&task, &with_file(&second, &file, b"hello")] {
        let waiting = actor
            .authorized_peer_work(peer("key"), "peer.dispatch", task.clone())
            .await
            .unwrap();
        assert_eq!(waiting["awaitingFiles"], true);
    }
    let store = actor.runtime_store.clone();
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.max_concurrent = 1;
    store.set_peer_access_settings(&settings).await.unwrap();

    // The other task holds the only place that is left.
    for _ in 0..2 {
        let kept = send_part(actor, chunk(&first, &file, b"hello"))
            .await
            .unwrap();
        assert_eq!(kept["state"], "ready");
        assert_eq!(kept["started"], false);
    }
    let read = json!({"commandId":first,"after":0});
    let waiting = actor
        .authorized_peer_work(peer("key"), "peer.events", read.clone())
        .await
        .unwrap();
    assert_eq!(waiting["awaitingFiles"], true);
    assert!(actor.sessions.is_empty());

    actor
        .authorized_peer_work(
            peer("key"),
            "peer.stop",
            json!({"commandId":second,"version":0}),
        )
        .await
        .unwrap();
    let started = actor
        .authorized_peer_work(peer("key"), "peer.events", read)
        .await
        .unwrap();
    assert_eq!(started["events"][0]["state"], "preparing", "{started}");
    actor
        .authorized_peer_work(peer("key"), "peer.dispatch", task)
        .await
        .unwrap();
    assert_eq!(actor.sessions.len(), 1);
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_refused_start_with_files_ends_and_frees_the_space() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    set_profile(actor, "amp", "echo").await;
    allow(actor, "key").await;
    let [command, file] = [(); 2].map(|()| uuid::Uuid::new_v4().to_string());
    actor
        .authorized_peer_work(
            peer("key"),
            "peer.dispatch",
            with_file(&command, &file, b"hello"),
        )
        .await
        .unwrap();
    assert_eq!(
        send_part(actor, chunk(&command, &file, b"hello")).await,
        Err("prompt_not_deliverable")
    );
    let owner = json!(["account", "source", "key"]).to_string();
    let store = actor.runtime_store.clone();
    assert_eq!(store.peer_source_reserved_bytes(&owner).await.unwrap(), 0);
    let told = actor
        .authorized_peer_work(
            peer("key"),
            "peer.events",
            json!({"commandId":command,"after":0}),
        )
        .await
        .unwrap();
    assert_eq!(told["events"][0]["state"], "failed");
    assert_eq!(told["events"][0]["code"], "prompt_not_deliverable");
    assert!(actor.sessions.is_empty());
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn cancelling_files_of_work_that_just_began_tells_its_version() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let [command, file] = [(); 2].map(|()| uuid::Uuid::new_v4().to_string());
    let task = with_file(&command, &file, b"hello");
    actor
        .authorized_peer_work(peer("key"), "peer.dispatch", task)
        .await
        .unwrap();
    let part = chunk(&command, &file, b"hello");
    send_part(actor, part).await.unwrap();
    // It was sent before the other computer knew of the start.
    let mut version = json!(0);
    for state in ["preparing", "stopped"] {
        let told = actor
            .authorized_peer_work(
                peer("key"),
                "peer.stop",
                json!({"commandId":command,"version":version}),
            )
            .await
            .unwrap();
        assert_eq!(told["events"][0]["state"], state, "{told}");
        version = told["version"].clone();
    }
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_task_of_another_computer_is_never_sent_again_to_the_lead() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let [command, file] = [(); 2].map(|()| uuid::Uuid::new_v4().to_string());
    actor
        .authorized_peer_work(
            peer("key"),
            "peer.dispatch",
            with_file(&command, &file, b"hello"),
        )
        .await
        .unwrap();
    let store = actor.runtime_store.clone();
    let ended = store
        .expire_peer_pending_dispatches(chrono::Utc::now() + chrono::Duration::hours(25))
        .await
        .unwrap();
    let message = ended[0].1.clone();
    let retried = Box::pin(actor.dispatch_management_agent(
        "managementAgent.retryRoomMessage",
        &json!({"messageId":message}),
    ))
    .await;
    assert!(retried.is_err());
    let kept = store.room_message(&message).await.unwrap().unwrap();
    assert_eq!(
        kept.delivery,
        Some(alera_core::runtime::RoomDelivery::Failed)
    );
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_task_with_files_follows_the_same_limits_as_any_other() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let store = actor.runtime_store.clone();
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.daily_limit = 1;
    settings.max_concurrent = 1;
    store.set_peer_access_settings(&settings).await.unwrap();
    let [command, other, file] = [(); 3].map(|()| uuid::Uuid::new_v4().to_string());
    let task = with_file(&command, &file, b"hello");
    for _ in 0..3 {
        actor
            .authorized_peer_work(peer("key"), "peer.dispatch", task.clone())
            .await
            .unwrap();
        let counts = store.peer_counts("account", "source").await.unwrap();
        assert_eq!(counts, (1, 1));
    }
    let text = body(&other, "hello");
    let refused = actor
        .authorized_peer_work(peer("key"), "peer.dispatch", text.clone())
        .await;
    assert_eq!(refused, Err("busy"));
    // Its own count does not keep it from starting.
    let started = send_part(actor, chunk(&command, &file, b"hello"))
        .await
        .unwrap();
    assert_eq!(started["started"], true, "{started}");
    let counts = store.peer_counts("account", "source").await.unwrap();
    assert_eq!(counts, (1, 1));

    // The Agent does not get it when the approval ended while it started.
    let start = actor.agent_identity_probe.peer_starts.keys().next();
    let start = start.unwrap().clone();
    assert!(actor.may_give_peer_task(&start).await);
    settings.project_ids = ["other".to_owned()].into_iter().collect();
    store.set_peer_access_settings(&settings).await.unwrap();
    assert!(!actor.may_give_peer_task(&start).await);
    let counts = store.peer_counts("account", "source").await.unwrap();
    assert_eq!(counts, (0, 1));
    drain(actor).await;

    // A new key is the same computer.
    allow(actor, "new").await;
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.daily_limit = 1;
    store.set_peer_access_settings(&settings).await.unwrap();
    let again = with_file(&other, &file, b"hello");
    for task in [text, again] {
        let refused = actor
            .authorized_peer_work(peer("new"), "peer.dispatch", task)
            .await;
        assert_eq!(refused, Err("daily_limit"));
    }
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_task_that_ends_while_its_file_is_written_neither_starts_nor_keeps_it() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let [command, file] = [(); 2].map(|()| uuid::Uuid::new_v4().to_string());
    let task = with_file(&command, &file, b"hello");
    actor
        .authorized_peer_work(peer("key"), "peer.dispatch", task)
        .await
        .unwrap();
    let part = chunk(&command, &file, b"hello");
    let step = actor.begin_peer_file(peer("key"), part.clone()).await;
    let Ok(PeerFileStep::Write(write)) = step else {
        panic!("nothing to write");
    };
    // The same part on a new connection waits for the one under way.
    let again = actor.begin_peer_file(peer("key"), part).await;
    assert_eq!(again.err(), Some("unavailable"));
    let stop = json!({"commandId":command,"version":0});
    actor
        .authorized_peer_work(peer("key"), "peer.stop", stop)
        .await
        .unwrap();
    let written = write.run().await;
    assert_eq!(actor.end_peer_file(written).await, Err("not_waiting"));
    assert!(actor.sessions.is_empty());
    let owner = json!(["account", "source", "key"]).to_string();
    let store = actor.runtime_store.clone();
    let ended = store.peer_pending_dispatch(&owner, &command).await;
    let folder = actor
        .runtime_dir
        .join("peer-files")
        .join(ended.unwrap().unwrap().assignment_id);
    for _ in 0..100 {
        if !folder.exists() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the files are still there");
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn the_host_goes_on_while_a_file_is_written() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    let [command, file] = [(); 2].map(|()| uuid::Uuid::new_v4().to_string());
    let task = with_file(&command, &file, b"hello");
    actor
        .authorized_peer_work(peer("key"), "peer.dispatch", task)
        .await
        .unwrap();
    let (reply, mut told) = tokio::sync::oneshot::channel();
    let part = chunk(&command, &file, b"hello");
    actor
        .take_peer_request(peer("key"), "peer.file", part, reply)
        .await;
    assert!(told.try_recv().is_err());
    assert!(actor.sessions.is_empty());
    let written = loop {
        let command = commands.recv().await.unwrap();
        if matches!(command, ServerCommand::PeerFileWritten { .. }) {
            break command;
        }
    };
    Box::pin(actor.handle(written)).await;
    assert_eq!(told.await.unwrap().unwrap()["started"], true);
    assert_eq!(actor.sessions.len(), 1);
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn closing_access_cancels_tasks_that_wait_for_files_whatever_is_kept() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    for (revoke, choice) in [
        (true, None),
        (true, Some("keep")),
        (true, Some("stop")),
        (false, Some("keep")),
    ] {
        let mut fixture = Fixture::new(true).await;
        let actor = &mut fixture.actor;
        allow(actor, "key").await;
        let store = actor.runtime_store.clone();
        let [command, file] = [(); 2].map(|()| uuid::Uuid::new_v4().to_string());
        let task = with_file(&command, &file, b"hello");
        actor
            .authorized_peer_work(peer("key"), "peer.dispatch", task)
            .await
            .unwrap();
        let owner = json!(["account", "source", "key"]).to_string();
        assert_eq!(store.peer_source_reserved_bytes(&owner).await.unwrap(), 5);
        let part = chunk(&command, &file, b"hello");
        let step = actor.begin_peer_file(peer("key"), part).await;
        let Ok(PeerFileStep::Write(write)) = step else {
            panic!("nothing to write");
        };

        let (request, mut payload) = if revoke {
            ("peerAccess.revoke", json!({"runtimeId":"source"}))
        } else {
            let settings = store.peer_access_settings().await.unwrap();
            let mut off = settings.clone();
            off.enabled = false;
            (
                "peerAccess.update",
                json!({"expected":settings,"settings":off}),
            )
        };
        if let Some(choice) = choice {
            payload["activeWork"] = json!(choice);
        }
        let status = actor.handle_peer_access(request, &payload).await.unwrap();
        assert_eq!(status["cancelledWaiting"][0]["commandId"], json!(command));
        assert!(!status["cancelledWaiting"].to_string().contains("key"));
        // Nothing runs, so there is nothing to ask either.
        assert_eq!(status["activeWorkAction"], json!(null));

        let ended = store.peer_pending_dispatch(&owner, &command).await;
        assert_eq!(ended.unwrap().unwrap().state, "cancelled");
        assert_eq!(store.peer_source_reserved_bytes(&owner).await.unwrap(), 0);
        let counts = store.peer_counts("account", "source").await.unwrap();
        assert_eq!(counts, (0, 1));
        // A part that was still being written starts nothing.
        let written = write.run().await;
        assert_eq!(actor.end_peer_file(written).await, Err("not_waiting"));
        assert!(actor.sessions.is_empty());

        // Approved again, the same message starts over with all its files.
        let mut settings = store.peer_access_settings().await.unwrap();
        settings.enabled = true;
        store.set_peer_access_settings(&settings).await.unwrap();
        store
            .approve_peer_source("account", "source", "Name", "key")
            .await
            .unwrap();
        let task = with_file(&command, &file, b"hello");
        let again = actor
            .authorized_peer_work(peer("key"), "peer.dispatch", task)
            .await
            .unwrap();
        assert_eq!(again["awaitingFiles"], true, "{again}");
    }
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn results_stop_with_the_permission_also_while_being_read() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    let command = uuid::Uuid::new_v4().to_string();
    actor
        .authorized_peer_work(peer("key"), "peer.dispatch", body(&command, "hello"))
        .await
        .unwrap();
    let asked = json!({"commandId":command});
    for revoke in [false, true] {
        let (reply, told) = tokio::sync::oneshot::channel();
        actor
            .take_peer_request(peer("key"), "peer.results", asked.clone(), reply)
            .await;
        let read = loop {
            let command = commands.recv().await.unwrap();
            if matches!(command, ServerCommand::PeerResultRead { .. }) {
                break command;
            }
        };
        if revoke {
            let store = actor.runtime_store.clone();
            store.revoke_peer_source("account", "source").await.unwrap();
        }
        Box::pin(actor.handle(read)).await;
        match revoke {
            false => assert_eq!(told.await.unwrap().unwrap()["files"], json!([])),
            true => assert_eq!(told.await.unwrap(), Err("not_approved")),
        }
    }
    let (reply, told) = tokio::sync::oneshot::channel();
    actor
        .take_peer_request(peer("key"), "peer.results", asked, reply)
        .await;
    assert_eq!(told.await.unwrap(), Err("not_approved"));
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_waiting_task_answers_the_same_again_until_it_is_cancelled() {
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let [command, file] = [(); 2].map(|()| uuid::Uuid::new_v4().to_string());
    let task = with_file(&command, &file, b"hello");
    let read = json!({"commandId":command,"after":0});
    let mut ask = task.clone();
    for _ in 0..2 {
        let waiting = actor
            .authorized_peer_work(peer("key"), "peer.dispatch", ask.clone())
            .await
            .unwrap();
        assert_eq!(waiting["awaitingFiles"], true, "{waiting}");
        assert_eq!(waiting["version"], 0);
    }
    ask["text"] = json!("Something else");
    assert_eq!(
        actor
            .authorized_peer_work(peer("key"), "peer.dispatch", ask)
            .await,
        Err("command_conflict")
    );

    let stop = json!({"commandId":command,"version":0});
    let stopped = actor
        .authorized_peer_work(peer("key"), "peer.stop", stop.clone())
        .await
        .unwrap();
    assert_eq!(stopped["version"], 1);
    assert_eq!(stopped["events"][0]["state"], "stopped", "{stopped}");
    // Only closed access lets the same task start over, not a cancel.
    for (kind, payload) in [
        ("peer.stop", stop),
        ("peer.events", read),
        ("peer.dispatch", task),
    ] {
        let told = actor
            .authorized_peer_work(peer("key"), kind, payload)
            .await
            .unwrap();
        assert_eq!(told, stopped, "{kind}");
    }
    let owner = json!(["account", "source", "key"]).to_string();
    let store = actor.runtime_store.clone();
    assert_eq!(store.peer_source_reserved_bytes(&owner).await.unwrap(), 0);
    assert!(actor.sessions.is_empty());
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_task_whose_files_are_late_fails_and_stays_failed() {
    use crate::terminal_host::server::peer_pending_dispatch::build_incoming_entries;
    use crate::terminal_host::server::peer_task::task;
    use alera_core::runtime::NewPeerPendingDispatch;
    use chrono::{Duration, Utc};
    let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key").await;
    let [command, file, assignment_id, message_id] =
        [(); 4].map(|()| uuid::Uuid::new_v4().to_string());
    let sent = with_file(&command, &file, b"hello");
    let asked = task(sent.clone()).unwrap();
    let files = build_incoming_entries(
        &actor.runtime_dir,
        &assignment_id,
        &message_id,
        &asked.text,
        asked.attachments.as_deref().unwrap(),
    )
    .unwrap();
    let owner = json!(["account", "source", "key"]).to_string();
    let store = actor.runtime_store.clone();
    let now = Utc::now();
    let late = NewPeerPendingDispatch {
        source: owner.clone(),
        command: command.clone(),
        assignment_id,
        message_id,
        project_id: asked.project_id,
        workspace_id: asked.workspace_id,
        profile_id: asked.profile_id,
        text: asked.text,
        body: sent.to_string(),
        expires_at: now - Duration::seconds(1),
        files,
    };
    store
        .create_peer_pending_dispatch(&late, now)
        .await
        .unwrap();

    // Also a stop that comes after the deadline does not turn it into a cancel.
    let read = json!({"commandId":command,"after":0});
    let stop = json!({"commandId":command,"version":0});
    for (kind, payload) in [("peer.stop", stop), ("peer.events", read)] {
        let told = actor
            .authorized_peer_work(peer("key"), kind, payload)
            .await
            .unwrap();
        assert_eq!(told["events"][0]["state"], "failed", "{told}");
        assert_eq!(told["events"][0]["code"], "attachments_expired");
    }
    assert_eq!(store.peer_source_reserved_bytes(&owner).await.unwrap(), 0);
    assert!(actor.sessions.is_empty());
}
