//! The command tools against real claims. The watch over a command reads the
//! real clock, so these claim at the present time.

use super::super::super::commands::CommandTools;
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

/// One test, because the limits on running commands are of the whole process.
#[tokio::test]
async fn commands_need_both_permissions_stay_in_the_work_and_end_with_them() {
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
