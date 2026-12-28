use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::working;
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::server::ServerCommand;
use alera_core::runtime::{BotAssignmentState as State, RuntimeClaudeQuotaProfile};
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use std::path::PathBuf;
use tokio::sync::mpsc::UnboundedReceiver;

const NATIVE: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";
const STOPPED: &str = "[Request interrupted by user for tool use]";

struct Claude {
    fixture: Fixture,
    transcript: PathBuf,
    inbox: UnboundedReceiver<ServerCommand>,
}

impl Claude {
    /// A worker whose approval is open, with a conversation on disk.
    async fn asking() -> Self {
        let mut fixture = working("claude").await;
        let account = dunce::canonicalize(fixture.dir.path()).unwrap().join("account");
        let folder = account.join("projects").join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let store = fixture.actor.runtime_store.clone();
        let mut settings = store.agent_quota_settings().await.unwrap();
        settings.claude_profiles.push(RuntimeClaudeQuotaProfile {
            alias: "test".into(),
            profile: account.to_string_lossy().into_owned(),
            show_in_usage: true,
            usage_display_name: None,
        });
        store.set_agent_quota_settings(settings).await.unwrap();
        let (sender, inbox) = tokio::sync::mpsc::unbounded_channel();
        fixture.actor.inbox = sender;
        let transcript = folder.join(format!("{NATIVE}.jsonl"));
        let mut claude = Self {
            fixture,
            transcript,
            inbox,
        };
        claude.write("Fix CI", Utc::now());
        claude.hook("UserPromptSubmit").await;
        claude.hook("PermissionRequest").await;
        // An approval counts as a question once it is open for a while.
        let actor = &claude.fixture.actor;
        let later = Utc::now() + TimeDelta::seconds(61);
        actor.handle_bot_worker_still_waiting("assignment", later).await;
        assert_eq!(claude.state().await, State::NeedsInput);
        claude
    }

    fn write(&self, text: &str, at: DateTime<Utc>) {
        let line = json!({"type":"user","sessionId":NATIVE,"uuid":uuid::Uuid::new_v4(),
            "cwd":self.fixture.dir.path().join("project"),"timestamp":at.to_rfc3339(),
            "message":{"role":"user","content":[{"type":"text","text":text}]}});
        let before = std::fs::read_to_string(&self.transcript).unwrap_or_default();
        std::fs::write(&self.transcript, format!("{before}{line}\n")).unwrap();
    }

    async fn hook(&mut self, name: &str) {
        let payload = json!({"hook_event_name":name,"session_id":NATIVE,"prompt":"Fix CI",
            "tool_name":"Bash","cwd":self.fixture.dir.path().join("project"),
            "transcript_path":self.transcript});
        let event = AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "claude".into(),
            event_name: Some(name.into()),
            payload,
        };
        self.fixture.actor.handle_agent_hook_event(event).await;
    }

    fn press(&mut self, key: &[u8]) {
        self.fixture.actor.watch_claude_interrupt("recipient", key);
    }

    /// What the Host reads after a key, without the wait before it.
    async fn read(&mut self) -> bool {
        self.fixture
            .actor
            .handle_claude_interrupt_tick("recipient".into());
        loop {
            if let ServerCommand::ClaudeInterruptRead {
                event,
                instance,
                since,
                interrupted,
            } = self.inbox.recv().await.unwrap()
            {
                self.fixture
                    .actor
                    .handle_claude_interrupt_read(event, instance, since, interrupted)
                    .await;
                return interrupted;
            }
        }
    }

    async fn state(&self) -> State {
        let store = &self.fixture.actor.runtime_store;
        store.bot_assignment("assignment").await.unwrap().unwrap().state
    }
}

#[tokio::test]
async fn a_refused_tool_ends_the_turn() {
    let mut claude = Claude::asking().await;
    claude.press(b"\x1b");
    claude.write(STOPPED, Utc::now());
    assert!(claude.read().await);
    assert_eq!(claude.state().await, State::Stopped);
    assert!(!claude.fixture.actor.agent_presence.asks_the_user("recipient"));
}

#[tokio::test]
async fn an_open_approval_stays_open() {
    let mut claude = Claude::asking().await;
    claude.press(b"\x1b[B");
    assert!(!claude.read().await);
    assert_eq!(claude.state().await, State::NeedsInput);
}

#[tokio::test]
async fn an_earlier_interrupt_does_not_count() {
    let mut claude = Claude::asking().await;
    claude.write(STOPPED, Utc::now() - TimeDelta::minutes(5));
    claude.press(b"3");
    assert!(!claude.read().await);
    assert_eq!(claude.state().await, State::NeedsInput);
}

#[tokio::test]
async fn a_hook_that_came_meanwhile_wins() {
    let mut claude = Claude::asking().await;
    claude.press(b"\x1b");
    claude.write(STOPPED, Utc::now());
    let actor = &mut claude.fixture.actor;
    actor.handle_claude_interrupt_tick("recipient".into());
    let read = loop {
        match claude.inbox.recv().await.unwrap() {
            ServerCommand::ClaudeInterruptRead {
                event,
                instance,
                since,
                interrupted,
            } => break (event, instance, since, interrupted),
            _ => continue,
        }
    };
    claude.hook("UserPromptSubmit").await;
    let actor = &mut claude.fixture.actor;
    actor
        .handle_claude_interrupt_read(read.0, read.1, read.2, read.3)
        .await;
    assert_eq!(claude.state().await, State::Running);
}

#[test]
fn only_the_keys_that_stop_a_turn_are_watched_while_it_works() {
    for key in [&b"\x1b"[..], b"\x1b[27u", b"\x03"] {
        assert!(super::stops_a_turn(key));
    }
    for key in [&b"a"[..], b"\r", b"\x1b[A", b"\x1b[<0;1;1M"] {
        assert!(!super::stops_a_turn(key));
    }
}
