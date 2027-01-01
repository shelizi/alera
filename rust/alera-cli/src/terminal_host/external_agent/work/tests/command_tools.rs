//! The command tools against real claims. The watch over a command reads the
//! real clock, so these claim at the present time.

use super::super::super::commands::CommandTools;
#[cfg(windows)]
use super::super::super::from_running_command;
use super::super::super::{ErrorCode, ExternalToolHandler};
use super::*;
use std::sync::Arc;

fn now_minutes() -> i64 {
    (Utc::now() - start()).num_minutes()
}

#[cfg(windows)]
const LONG_RUNNING: &str = "ping -n 60 127.0.0.1";
#[cfg(not(windows))]
const LONG_RUNNING: &str = "sleep 60";

async fn allow(store: &RuntimeStore, project: bool, agent: bool) {
    let shared = ExternalProject {
        project_id: "project".into(),
        allow_write: true,
        allow_commands: project,
    };
    let revision = store.external_settings().await.unwrap().revision;
    store
        .set_external_access(revision, true, &[shared], &[], start())
        .await
        .unwrap()
        .unwrap();
    store
        .set_external_agent_commands("dot", agent)
        .await
        .unwrap();
}

async fn command(tools: &CommandTools, tool: &str, value: Value) -> Value {
    let context = context("dot", now_minutes());
    match tools.call(&context, tool, &arguments(value)).await {
        Ok(value) => value,
        Err(error) => json!({"refused":error.code.as_str()}),
    }
}

async fn ended(store: &RuntimeStore, id: &str) -> String {
    for _ in 0..200 {
        let state = store.external_command(id).await.unwrap().unwrap().state;
        if state != "running" {
            return state;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    "running".into()
}

fn tools(fixture: &Fixture) -> CommandTools {
    let store = fixture.tools.store.clone();
    CommandTools {
        claims: Arc::new(WorkTools {
            store: store.clone(),
        }),
        store,
    }
}

/// The running commands and their limits are of the whole process, so the tests
/// that start some take turns.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Starts a child that would leave `late.txt` behind, and goes on itself.
#[cfg(windows)]
const WITH_A_CHILD: &str =
    "start /b cmd /c \"ping -n 4 127.0.0.1 >nul & echo x> late.txt\" & ping -n 60 127.0.0.1";
#[cfg(not(windows))]
const WITH_A_CHILD: &str = "(sleep 3; echo x > late.txt) & sleep 60";

struct Working {
    fixture: Fixture,
    tools: CommandTools,
    claim: String,
}

impl Working {
    async fn start() -> Self {
        let fixture = fixture().await;
        let tools = tools(&fixture);
        allow(&tools.store, true, true).await;
        let claim = fixture.claimed(now_minutes()).await;
        Self {
            fixture,
            tools,
            claim,
        }
    }

    async fn run(&self, command_line: &str, timeout: u64) -> Value {
        let value = json!({"claimId":self.claim,"command":command_line,"timeoutSeconds":timeout});
        command(&self.tools, "run_command", value).await
    }

    async fn started(&self, command_line: &str, timeout: u64) -> String {
        let started = self.run(command_line, timeout).await;
        started["commandId"].as_str().expect("started").to_owned()
    }

    async fn stop(&self, id: &str) -> Value {
        let value = json!({"claimId":self.claim,"commandId":id});
        command(&self.tools, "stop_command", value).await
    }
}

#[tokio::test]
async fn stopping_by_hand_ends_the_children_too() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let working = Working::start().await;
    let id = working.started(WITH_A_CHILD, 60).await;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(working.stop(&id).await["state"], "stopped");
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    assert!(!working.fixture.repo.path().join("late.txt").exists());
}

#[tokio::test]
async fn a_command_ends_when_its_time_runs_out_or_the_agent_is_revoked() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let working = Working::start().await;
    let store = &working.tools.store;
    let id = working.started(LONG_RUNNING, 1).await;
    assert_eq!(ended(store, &id).await, "timedOut");
    let id = working.started(LONG_RUNNING, 60).await;
    store
        .revoke_external_agent("dot", Utc::now())
        .await
        .unwrap();
    assert_eq!(ended(store, &id).await, "accessEnded");
}

#[tokio::test]
async fn an_agent_runs_two_commands_at_once() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let working = Working::start().await;
    let first = working.started(LONG_RUNNING, 60).await;
    let second = working.started(LONG_RUNNING, 60).await;
    let third = working.run(LONG_RUNNING, 60).await;
    assert_eq!(third["refused"], ErrorCode::CommandBusy.as_str());
    working.stop(&first).await;
    working.stop(&second).await;
}

#[cfg(windows)]
#[tokio::test]
async fn a_connection_from_a_command_is_told_from_any_other() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let working = Working::start().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let connect = format!(
        "powershell -NoProfile -Command \"$c = New-Object Net.Sockets.TcpClient('127.0.0.1', {port}); Start-Sleep 30\""
    );
    let id = working.started(&connect, 60).await;
    let wait = std::time::Duration::from_secs(30);
    let (inside, _) = tokio::time::timeout(wait, listener.accept())
        .await
        .expect("the command connected")
        .unwrap();
    assert!(from_running_command(&inside));
    let _own = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let (outside, _) = listener.accept().await.unwrap();
    assert!(!from_running_command(&outside));
    working.stop(&id).await;
}

#[tokio::test]
async fn commands_need_both_permissions_stay_in_the_work_and_end_with_them() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let fixture = fixture().await;
    let tools = tools(&fixture);
    let store = tools.store.clone();
    let claim = fixture.claimed(now_minutes()).await;
    let echo = json!({"claimId":claim,"command":"echo hello"});
    for (project, agent) in [(false, false), (true, false), (false, true)] {
        allow(&store, project, agent).await;
        let refused = command(&tools, "run_command", echo.clone()).await;
        assert_eq!(refused["refused"], ErrorCode::CommandsDisabled.as_str());
    }
    allow(&store, true, true).await;

    for cwd in ["..", "../x", "/", "C:/", "a\\b"] {
        let value = json!({"claimId":claim,"command":"echo hello","cwd":cwd});
        let refused = command(&tools, "run_command", value).await;
        assert_eq!(refused["refused"], ErrorCode::PathDenied.as_str(), "{cwd}");
    }

    let started = command(&tools, "run_command", echo).await;
    let id = started["commandId"].as_str().expect("started").to_owned();
    assert_eq!(ended(&store, &id).await, "exited");
    // A client that lost its connection reads the same again.
    let read = json!({"claimId":claim,"commandId":id,"offset":0});
    let first = command(&tools, "read_command", read.clone()).await;
    assert!(
        first["output"].as_str().unwrap().contains("hello"),
        "{first}"
    );
    assert_eq!(first["exitCode"], 0);
    let again = command(&tools, "read_command", read).await;
    assert_eq!(first["output"], again["output"]);

    // A command of other work is as unknown as one that never was.
    let mut other = store.external_command(&id).await.unwrap().unwrap();
    other.command_id = "cmd_other".into();
    other.assignment_id = "another".into();
    store.add_external_command(&other).await.unwrap();
    let read = json!({"claimId":claim,"commandId":"cmd_other"});
    let refused = command(&tools, "read_command", read).await;
    assert_eq!(refused["refused"], ErrorCode::NoSuchCommand.as_str());

    let long = json!({"claimId":claim,"command":LONG_RUNNING});
    let started = command(&tools, "run_command", long).await;
    let id = started["commandId"].as_str().expect("started").to_owned();
    allow(&store, true, false).await;
    assert_eq!(ended(&store, &id).await, "accessEnded");
}

#[tokio::test]
async fn a_lapsed_lease_runs_nothing() {
    let fixture = fixture().await;
    let tools = tools(&fixture);
    allow(&tools.store, true, true).await;
    let claim = fixture.claimed(now_minutes() - 40).await;
    let value = json!({"claimId":claim,"command":"echo hello"});
    let refused = command(&tools, "run_command", value).await;
    assert_eq!(refused["refused"], ErrorCode::LeaseExpired.as_str());
}
