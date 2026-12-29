use super::super::bot_worker_dispatch_tests::Fixture;
#[cfg(windows)]
use super::super::peer_dispatch_shell::take_peer_launch_note;
use crate::terminal_host::peer_access::scope::profile_risks;
use crate::terminal_host::peer_access::PeerIdentity;
use crate::terminal_host::server::ServerActor;
use serde_json::{json, Value};

struct EnvGuard {
    key: &'static str,
    previous: Option<String>,
}

impl EnvGuard {
    fn set(key: &'static str, value: &str) -> Self {
        let previous = std::env::var(key).ok();
        std::env::set_var(key, value);
        Self { key, previous }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        match &self.previous {
            Some(value) => std::env::set_var(self.key, value),
            None => std::env::remove_var(self.key),
        }
    }
}

fn peer(key: &str) -> PeerIdentity {
    PeerIdentity {
        account_id: "account".into(),
        runtime_id: "source".into(),
        public_key: key.into(),
    }
}

fn body(id: &str, text: &str) -> Value {
    json!({"commandId":id,"projectId":"project","workspaceId":"workspace","profileId":"worker","text":text})
}

async fn allow(actor: &ServerActor, key: &str) {
    let store = actor.runtime_store.clone();
    let mut settings = store.peer_access_settings().await.unwrap();
    settings.enabled = true;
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

async fn drain(actor: &mut ServerActor) {
    for (_, mut session) in actor.sessions.drain() {
        let _ = session.terminate(true, &actor.history, 1024);
    }
}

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

#[cfg(windows)]
fn write_fake_agent(dir: &std::path::Path) -> std::path::PathBuf {
    let script = dir.join("agent.cmd");
    let python = python_exe();
    let body = format!(
        "@echo off\r\nsetlocal DisableDelayedExpansion\r\n>>\"%~dp0args.txt\" echo(%*\r\n>>\"%~dp0runs.txt\" echo ran\r\n>>\"%~dp0py.txt\" echo start\r\n\"{}\" \"%~dp0read.py\" \"%~dp0input.bin\"\r\n",
        python.display()
    );
    std::fs::write(&script, body).unwrap();
    // Cooked console input hides the paste markers. Read the console raw so
    // the file is the bytes the Agent actually received.
    std::fs::write(
        dir.join("read.py"),
        r#"import sys, time, ctypes
from ctypes import wintypes
kernel = ctypes.WinDLL("kernel32", use_last_error=True)
handle = kernel.GetStdHandle(-10)
mode = wintypes.DWORD()
if kernel.GetConsoleMode(handle, ctypes.byref(mode)):
    kernel.SetConsoleMode(handle, (mode.value | 0x0200) & ~0x0007)
out = sys.argv[1]
data = bytearray()
deadline = time.time() + 6
while b"\x1b[201~" not in data and time.time() < deadline:
    pending = wintypes.DWORD()
    if not kernel.GetNumberOfConsoleInputEvents(handle, ctypes.byref(pending)) or pending.value == 0:
        time.sleep(0.05)
        continue
    count = wintypes.DWORD()
    buf = ctypes.create_string_buffer(512)
    if not kernel.ReadFile(handle, buf, 512, ctypes.byref(count), None) or count.value == 0:
        time.sleep(0.05)
        continue
    data.extend(buf.raw[: count.value])
    open(out, "wb").write(data)
    if len(data) > 100000:
        break
if not data:
    open(out, "wb").write(b"")
"#,
    )
    .unwrap();
    script
}

#[cfg(windows)]
async fn pasted(path: &std::path::Path) -> Vec<u8> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
    loop {
        if let Ok(bytes) = std::fs::read(path) {
            if bytes.windows(6).any(|item| item == b"\x1b[201~") {
                return bytes;
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return std::fs::read(path).unwrap_or_default();
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

#[cfg(all(feature = "isolated-host-conformance", windows))]
#[tokio::test]
async fn peer_dispatch_cmd_agent_receives_task_as_input_not_arguments() {
    let _isolated = EnvGuard::set("ALERA_TEST_ISOLATED_HOST", "1");
    let _prefer_cmd = EnvGuard::set("ALERA_TEST_INTERACTIVE_SHELL", "cmd.exe");
    // The test binary's main is the harness, so the PTY bootstrap has to
    // re-enter through a named test. Production still uses the real binary.
    let _harness = EnvGuard::set("ALERA_TEST_PTY_HARNESS_BOOTSTRAP", "1");
    super::super::pty_event_forwarder::clear_discarded_pty_output();
    let dir = tempfile::tempdir().unwrap();
    let script = write_fake_agent(dir.path());
    let pwned = dir.path().join("pwned.txt");
    let text = format!(
        "a %OS% !VAR! \"x&echo BROKEN\" \" --danger \"\nline\u{1b} & echo PWNED>\"{}\"",
        pwned.display()
    );
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    set_profile(actor, "codex", &script.display().to_string()).await;
    allow(actor, "key").await;
    let id = uuid::Uuid::new_v4().to_string();
    let request = body(&id, &text);
    let started = actor
        .authorized_peer_work(peer("key"), "peer.dispatch", request.clone())
        .await
        .expect("cmd launch");
    assert_eq!(started["events"][1]["state"], "running", "{started}");
    assert_eq!(actor.sessions.len(), 1);
    let note = take_peer_launch_note().expect("launch note");
    let shell = note.shell.replace('\\', "/").to_ascii_lowercase();
    let (session_id, instance_id) = {
        let session = actor.sessions.values().next().expect("session");
        (session.id.clone(), session.instance_id())
    };
    // The fixture drops the actor inbox, so the host never answers ConPTY's
    // opening cursor query. Reply the same bytes the live actor would.
    let query_seen = {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(1);
        loop {
            if super::super::pty_event_forwarder::discarded_pty_output()
                .windows(4)
                .any(|item| item == b"\x1b[6n")
            {
                break true;
            }
            if tokio::time::Instant::now() >= deadline {
                break false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    if query_seen {
        actor
            .sessions
            .get_mut(&session_id)
            .expect("session")
            .queue_write(
                crate::terminal_host::session::PtyWriteCompletion::ConPtyStartupCursorResponse {
                    session_instance_id: instance_id,
                },
                b"\x1b[1;1R",
            )
            .expect("cursor reply");
    }
    let shell_ready = {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let output = super::super::pty_event_forwarder::discarded_pty_output();
            if output.windows(18).any(|item| item == b"Microsoft Windows")
                || output.contains(&b'>')
            {
                break true;
            }
            if tokio::time::Instant::now() >= deadline {
                break false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    actor.handle_terminal_startup_input(
        session_id.clone(),
        instance_id,
        note.shell.clone(),
        note.command.clone(),
        note.task.clone(),
    );
    let delivered = actor
        .sessions
        .get(&session_id)
        .is_some_and(|session| session.initial_agent_prompt_delivered);
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    actor.handle_terminal_startup_submit(session_id.clone(), instance_id);
    let input = pasted(&dir.path().join("input.bin")).await;
    actor.handle_terminal_startup_input(
        session_id.clone(),
        instance_id,
        note.shell.clone(),
        note.command.clone(),
        note.task.clone(),
    );
    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
    let replay = actor
        .authorized_peer_work(peer("key"), "peer.dispatch", request)
        .await;
    let runs = std::fs::read_to_string(dir.path().join("runs.txt")).unwrap_or_default();
    let py = std::fs::read_to_string(dir.path().join("py.txt")).unwrap_or_default();
    let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap_or_default();
    let input_again = std::fs::read(dir.path().join("input.bin")).unwrap_or_default();
    let sessions = actor.sessions.len();
    let screen = String::from_utf8_lossy(&super::super::pty_event_forwarder::discarded_pty_output())
        .chars()
        .take(1500)
        .collect::<String>();
    drain(actor).await;
    assert!(shell.ends_with("cmd.exe"), "{}", note.shell);
    assert_eq!(note.arguments, ["/d"]);
    assert_eq!(note.command, script.display().to_string(), "{}", note.command);
    assert!(note.task.as_deref().is_some_and(|task| task.contains("%OS%")));
    for needle in ["%OS%", "!VAR!", "BROKEN", "--danger", "Windows_NT", "PWNED"] {
        assert!(!note.command.contains(needle), "{needle} in {}", note.command);
        assert!(
            note.arguments.iter().all(|argument| !argument.contains(needle)),
            "{needle} in {:?}",
            note.arguments
        );
        assert!(!args.contains(needle), "{needle} in args {args:?}");
    }
    let received = String::from_utf8_lossy(&input);
    assert!(
        received.contains("%OS%"),
        "query_seen={query_seen} shell_ready={shell_ready} delivered={delivered} runs={runs:?} py={py:?} args={args:?} input={received:?} screen={screen:?}"
    );
    assert!(received.contains("!VAR!"), "{received}");
    assert!(received.contains("\"x&echo BROKEN\""), "{received}");
    assert!(received.contains("\" --danger \""), "{received}");
    assert!(received.contains("\nline<0x1B>"), "{received}");
    assert_eq!(input.iter().filter(|byte| **byte == 0x1b).count(), 2, "{received:?}");
    assert!(!pwned.exists(), "an extra command ran");
    assert_eq!(runs.lines().filter(|line| line.trim() == "ran").count(), 1, "{runs:?}");
    assert_eq!(input_again, input);
    assert!(replay.is_ok(), "{replay:?}");
    assert_eq!(sessions, 1);
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn peer_dispatch_stdin_script_agent_is_refused_before_it_starts() {
    let _isolated = EnvGuard::set("ALERA_TEST_ISOLATED_HOST", "1");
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
    let _isolated = EnvGuard::set("ALERA_TEST_ISOLATED_HOST", "1");
    let mut fixture = Fixture::new(true).await;
    let actor = &mut fixture.actor;
    allow(actor, "key-a").await;
    let id = uuid::Uuid::new_v4().to_string();
    let task = body(&id, "hello");
    let started = actor
        .authorized_peer_work(peer("key-a"), "peer.dispatch", task.clone())
        .await
        .unwrap();
    assert_eq!(started["events"][1]["state"], "running", "{started}");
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
    assert_eq!(actor.sessions.len(), 1);
    assert_eq!(
        actor
            .authorized_peer_work(
                peer("key-a"),
                "peer.stop",
                json!({"commandId":id,"version":2})
            )
            .await,
        Err("not_approved")
    );
    drain(actor).await;
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn peer_dispatch_approved_source_can_stop_after_scope_leaves() {
    let _isolated = EnvGuard::set("ALERA_TEST_ISOLATED_HOST", "1");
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
            json!({"commandId":first,"version":2}),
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
    settings.project_ids.clear();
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
            json!({"commandId":second,"version":2}),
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
                json!({"commandId":second,"version":3})
            )
            .await,
        Err("not_approved")
    );
    drain(actor).await;
}
