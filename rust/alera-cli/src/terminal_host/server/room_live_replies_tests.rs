use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::working;
use super::super::server_command::ServerCommand;
use crate::agent_status::AgentHookEvent;
use alera_core::runtime::{RoomAuthor, RoomPage, RuntimeClaudeQuotaProfile};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

/// A Claude worker whose transcript is a real file.
struct Worker {
    fixture: Fixture,
    inbox: UnboundedReceiver<ServerCommand>,
    native: String,
    file: PathBuf,
}

impl Worker {
    async fn new() -> Self {
        let mut fixture = working("claude").await;
        let store = fixture.actor.runtime_store.clone();
        let account = fixture.dir.path().join("account");
        let folder = account.join("projects/-project");
        std::fs::create_dir_all(&folder).unwrap();
        let mut settings = store.agent_quota_settings().await.unwrap();
        settings.claude_profiles = vec![RuntimeClaudeQuotaProfile {
            alias: "Test".into(),
            profile: account.to_string_lossy().into_owned(),
            show_in_usage: true,
            usage_display_name: None,
        }];
        store.set_agent_quota_settings(settings).await.unwrap();
        store.set_room_live_replies(true).await.unwrap();
        let (sender, inbox) = unbounded_channel();
        fixture.actor.inbox = sender;
        let native = uuid::Uuid::new_v4().to_string();
        let file = folder.join(format!("{native}.jsonl"));
        Self { fixture, inbox, native, file }
    }

    async fn write(&self, role: &str, content: Value, at: DateTime<Utc>) {
        let store = &self.fixture.actor.runtime_store;
        let place = store.find_workspace("workspace").await.unwrap().unwrap();
        let line = json!({"type":role,"sessionId":self.native,"cwd":place.path,
            "timestamp":at.to_rfc3339_opts(SecondsFormat::Millis, true),
            "message":{"role":role,"content":content}});
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&self.file).unwrap();
        writeln!(file, "{line}").unwrap();
    }

    async fn says(&self, text: &str) {
        self.write("assistant", json!([{"type":"text","text":text}]), Utc::now()).await;
    }

    async fn is_asked(&self, text: &str) {
        self.write("user", json!(text), Utc::now()).await;
    }

    /// Handles the Hook and everything it causes.
    async fn hook(&mut self, name: &str, more: Value) {
        let mut payload = json!({"hook_event_name":name,"session_id":self.native,
            "transcript_path":self.file,"cwd":self.fixture.dir.path()});
        payload.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let actor = &mut self.fixture.actor;
        actor
            .handle_agent_hook_event(AgentHookEvent {
                terminal_session_id: "recipient".into(),
                workspace_id: "workspace".into(),
                tab_id: "tab-recipient".into(),
                agent_type: "claude".into(),
                event_name: Some(name.into()),
                payload,
            })
            .await;
        // Each step is read, however quickly the test goes.
        let reads = actor.rooms.live.forget_reads();
        let wait = std::time::Duration::from_millis(if reads { 1500 } else { 50 });
        while let Ok(Some(command)) = tokio::time::timeout(wait, self.inbox.recv()).await {
            if let ServerCommand::RoomWorkerStep { assignment, text, said_at } = command {
                actor.handle_room_worker_step(&assignment, &text, said_at).await;
                break;
            }
        }
    }

    async fn texts(&self) -> Vec<String> {
        let store = &self.fixture.actor.runtime_store;
        let page = store.room_messages(RoomPage { limit: 50, ..Default::default() }).await.unwrap();
        page.into_iter()
            .filter(|message| message.author == RoomAuthor::Worker && !message.text.is_empty())
            .map(|message| message.text)
            .collect()
    }
}

#[tokio::test]
async fn a_new_turn_does_not_repeat_the_report_of_the_one_before() {
    let mut worker = Worker::new().await;
    let report = "Report. ".repeat(700);
    worker.is_asked("Fix CI").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Fix CI"})).await;
    worker.says("I look.").await;
    worker.hook("PreToolUse", json!({"tool_name":"Bash"})).await;
    worker.says(&report).await;
    worker.hook("Stop", json!({"last_assistant_message":report})).await;
    let first = worker.texts().await;
    assert_eq!(first.len(), 3, "{first:?}");
    assert_eq!(first[1], "I look.");
    assert!(first[2].contains("[...]"));

    // The Hook of a prompt can be faster than the transcript, and so can the
    // first tool of the turn.
    worker.hook("UserPromptSubmit", json!({"prompt":"Go on"})).await;
    worker.hook("PreToolUse", json!({"tool_name":"Bash"})).await;
    assert_eq!(worker.texts().await, first);
    worker.is_asked("Go on").await;
    worker.says("I look.").await;
    worker.hook("PostToolUse", json!({"tool_name":"Bash"})).await;
    worker.hook("PreToolUse", json!({"tool_name":"Bash"})).await;
    let texts = worker.texts().await;
    assert_eq!(texts[3..], ["I look."], "said again in another turn");
    // An answer to a message in the middle of the turn.
    worker.hook("UserPromptSubmit", json!({"prompt":"How far?"})).await;
    worker.says("Half way.").await;
    worker.hook("PreToolUse", json!({"tool_name":"Bash"})).await;
    let texts = worker.texts().await;
    assert_eq!(texts[3..], ["I look.", "Half way."]);
}

#[tokio::test]
async fn what_was_said_before_an_agent_is_followed_again_is_not_posted() {
    let mut worker = Worker::new().await;
    worker.is_asked("Fix CI").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Fix CI"})).await;
    let store = worker.fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let at = |seconds| item.created_at + Duration::seconds(seconds);
    let post = |text, seconds| store.post_worker_step(&item, text, at(seconds), Utc::now());
    assert!(!post("Said for other work", -5).await.unwrap());
    assert!(post("Said for this work", 1).await.unwrap());
    let before = worker.texts().await.len();
    // The Host starts again and knows nothing but what is stored.
    let ended = alera_core::runtime::FinishedAgentTurn {
        tab_id: item.tab_id.clone().unwrap(),
        session_id: "recipient".into(),
        agent_type: "claude".into(),
        finished_at: at(10).timestamp_micros(),
        interrupted: false,
        preview: String::new(),
    };
    store.record_finished_agent_turn(&ended).await.unwrap();
    assert!(!post("The end of the turn before", 9).await.unwrap());
    assert!(post("A new turn", 11).await.unwrap());
    assert_eq!(worker.texts().await.len(), before + 1);
}

#[tokio::test]
async fn a_turn_that_ends_without_words_reports_none_of_the_turn_before() {
    let mut worker = Worker::new().await;
    worker.is_asked("Fix CI").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Fix CI"})).await;
    worker.says("First").await;
    worker.hook("Stop", json!({})).await;
    let store = worker.fixture.actor.runtime_store.clone();
    let item = || async { store.bot_assignment("assignment").await.unwrap().unwrap() };
    assert_eq!(item().await.report.as_deref(), Some("First"));
    // Background work may begin a turn without a message of the user.
    worker.hook("PreToolUse", json!({"tool_name":"Bash"})).await;
    worker.hook("Stop", json!({})).await;
    assert_eq!((item().await.turn_sequence, item().await.report), (2, None));
}

#[tokio::test]
async fn a_message_the_agent_has_not_read_is_not_answered_yet() {
    use alera_core::runtime::{BotWakeCause, RoomDelivery};
    let mut worker = Worker::new().await;
    let store = worker.fixture.actor.runtime_store.clone();
    worker.is_asked("Fix CI").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Fix CI"})).await;
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let sent = store.post_bot_instruction("Lead", &item, "Which  port?\nTell me.", None, Utc::now());
    let sent = sent.await.unwrap().id;
    for (from, to) in [
        (RoomDelivery::Queued, RoomDelivery::Sending),
        (RoomDelivery::Sending, RoomDelivery::Delivered),
    ] {
        store.move_room_message(&sent, from, to, None).await.unwrap();
    }
    let queue = |operation: &str, content: Value| {
        let line = json!({"type":"queue-operation","operation":operation,"sessionId":worker.native,"content":content});
        let mut file = std::fs::OpenOptions::new().append(true).open(&worker.file).unwrap();
        writeln!(file, "{line}").unwrap();
    };
    queue("enqueue", json!("Which port?\nTell me."));
    let tests = json!({"last_assistant_message":"The tests run.","background_tasks":[
        {"id":"tests","type":"shell","status":"running","command":"cargo test"}]});
    worker.says("The tests run.").await;
    worker.hook("Stop", tests.clone()).await;
    let state = store.room_message(&sent).await.unwrap().unwrap().delivery;
    assert_eq!(state, Some(RoomDelivery::Delivered));
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());

    let line = json!({"type":"queue-operation","operation":"dequeue","sessionId":worker.native});
    let mut file = std::fs::OpenOptions::new().append(true).open(&worker.file).unwrap();
    writeln!(file, "{line}").unwrap();
    worker.is_asked("Which port?\nTell me.").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Which port?\nTell me."})).await;
    worker.says("Port 8080.").await;
    let mut answers = tests;
    answers["last_assistant_message"] = json!("Port 8080.");
    worker.hook("Stop", answers).await;
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert_eq!(wakes.len(), 1);
    assert_eq!(wakes[0].cause, BotWakeCause::Answered);
}

impl Worker {
    /// Alera typed it to the Agent.
    async fn is_sent(&self, text: &str) -> String {
        use alera_core::runtime::RoomDelivery;
        let store = &self.fixture.actor.runtime_store;
        let item = store.bot_assignment("assignment").await.unwrap().unwrap();
        let sent = store.post_bot_instruction("Lead", &item, text, None, Utc::now());
        let id = sent.await.unwrap().id;
        for (from, to) in [
            (RoomDelivery::Queued, RoomDelivery::Sending),
            (RoomDelivery::Sending, RoomDelivery::Delivered),
        ] {
            assert!(store.move_room_message(&id, from, to, None).await.unwrap());
        }
        id
    }

    async fn is_answered(&self, id: &str) -> bool {
        use alera_core::runtime::RoomDelivery;
        let store = &self.fixture.actor.runtime_store;
        match store.room_message(id).await.unwrap().unwrap().delivery {
            Some(RoomDelivery::Answered) => true,
            Some(RoomDelivery::Delivered) => false,
            other => panic!("{other:?}"),
        }
    }

    fn queue(&self, operation: &str, content: Value) {
        let line = json!({"type":"queue-operation","operation":operation,
            "sessionId":self.native,"content":content});
        let mut file = std::fs::OpenOptions::new().append(true).open(&self.file).unwrap();
        writeln!(file, "{line}").unwrap();
    }
}

/// The user typed in the Terminal while Alera sent work, and the Agent read
/// both at once.
#[tokio::test]
async fn a_short_reply_to_the_terminal_does_not_answer_the_work_sent_with_it() {
    let mut worker = Worker::new().await;
    worker.is_asked("Just say OK").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Just say OK"})).await;
    let sent = worker.is_sent("Fix the build").await;
    worker.is_asked("Fix the build").await;
    worker.says("OK").await;
    worker.hook("Stop", json!({"last_assistant_message":"OK"})).await;
    let store = worker.fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    assert_eq!(item.report.as_deref(), Some("OK"), "the turn is still reported");
    assert!(!worker.is_answered(&sent).await);

    // Another short turn says nothing about it either.
    worker.is_asked("Thanks").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Thanks"})).await;
    worker.says("Welcome").await;
    worker.hook("Stop", json!({"last_assistant_message":"Welcome"})).await;
    assert!(!worker.is_answered(&sent).await);
}

#[tokio::test]
async fn a_report_answers_only_the_messages_that_were_read() {
    let mut worker = Worker::new().await;
    worker.is_asked("Fix CI").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Fix CI"})).await;
    let read = worker.is_sent("Run the tests too").await;
    let waits = worker.is_sent("Then update the docs").await;
    worker.write("assistant", json!([{"type":"tool_use","name":"Bash"}]), Utc::now()).await;
    worker.queue("enqueue", json!("Run the tests too"));
    worker.queue("enqueue", json!("Then update the docs"));
    worker.queue("dequeue", Value::Null);
    worker.is_asked("Run the tests too").await;
    worker.says("All green.").await;
    worker.hook("Stop", json!({"last_assistant_message":"All green."})).await;
    assert!(worker.is_answered(&read).await);
    assert!(!worker.is_answered(&waits).await);

    worker.queue("dequeue", Value::Null);
    worker.is_asked("Then update the docs").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Then update the docs"})).await;
    worker.says("Updated.").await;
    worker.hook("Stop", json!({"last_assistant_message":"Updated."})).await;
    assert!(worker.is_answered(&waits).await);
}

#[tokio::test]
async fn accepted_work_keeps_what_was_read_before_the_next_turn() {
    use alera_core::runtime::{BotAssignmentAccepter, BotAssignmentEvent};
    let mut worker = Worker::new().await;
    worker.is_asked("Just say OK").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Just say OK"})).await;
    let unsure = worker.is_sent("Fix the build").await;
    worker.is_asked("Fix the build").await;
    worker.says("OK").await;
    worker.hook("Stop", json!({"last_assistant_message":"OK"})).await;
    let store = worker.fixture.actor.runtime_store.clone();
    let accept = BotAssignmentEvent::Accepted {
        by: BotAssignmentAccepter::User,
        evidence: "Seen".into(),
    };
    store.advance_bot_assignment("assignment", accept, Utc::now()).await.unwrap();

    let next = worker.is_sent("Now the docs").await;
    worker.is_asked("Now the docs").await;
    worker.hook("UserPromptSubmit", json!({"prompt":"Now the docs"})).await;
    let new = store.newest_continuation("assignment").await.unwrap();
    assert_ne!(new, "assignment");
    for (message, work) in [(&unsure, "assignment"), (&next, new.as_str())] {
        let stored = store.room_message(message).await.unwrap().unwrap();
        assert_eq!(stored.target.unwrap().id, work);
        let asked = store.bot_requirements(work).await.unwrap();
        let asked: Vec<_> = asked.into_iter().filter_map(|asked| asked.message_id).collect();
        assert_eq!(&asked, std::slice::from_ref(message));
    }
    worker.says("Done.").await;
    worker.hook("Stop", json!({"last_assistant_message":"Done."})).await;
    assert!(worker.is_answered(&next).await);
    assert!(!worker.is_answered(&unsure).await);
}
