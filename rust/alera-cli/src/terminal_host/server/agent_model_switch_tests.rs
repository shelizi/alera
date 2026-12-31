use super::super::agent_context_copilot::read_model_in;
use super::super::agent_model_switch::MODEL_SWITCH;
use super::super::agent_model_switch_plan::{
    allowed_terminal_efforts, parse_transcript_model, terminal_switch_commands,
    terminal_switch_support,
};
use super::super::agent_models::{Model, Offered};
use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use crate::management_agent::known_options;
use crate::management_bot_instructions::conversation_folder;
use alera_core::management_acp::{ManagementConfigOption, ManagementProvider};
use alera_core::runtime::{BotAssignment, BotAssignmentState, ManagementBot};
use chrono::Utc;
use serde_json::{json, Value};
use uuid::Uuid;

const NATIVE: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";

async fn follow_with_event(agent_type: &str, start_event: &str) -> (Fixture, BotAssignment) {
    let mut fixture = working(agent_type).await;
    let store = fixture.actor.runtime_store.clone();
    store
        .set_metadata(
            "settings.agents.agentStatusHooks",
            r#"{"claude":true,"codex":true,"copilot":true,"pi":true,"devin":true}"#,
        )
        .await
        .unwrap();
    sqlx::query("DELETE FROM botAssignments")
        .execute(store.pool())
        .await
        .unwrap();
    hook(&mut fixture, agent_type, NATIVE, start_event, "").await;
    let target = json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"});
    let agent = tool(&mut fixture, "alera.follow_agent", target)
        .await
        .unwrap();
    let id = agent["assignmentId"].as_str().unwrap();
    let item = store.bot_assignment(id).await.unwrap().unwrap();
    (fixture, item)
}

async fn follow(agent_type: &str) -> (Fixture, BotAssignment) {
    let start_event = match agent_type {
        "pi" => "agent_start",
        _ => "UserPromptSubmit",
    };
    follow_with_event(agent_type, start_event).await
}

async fn room_texts(fixture: &Fixture) -> Vec<String> {
    let rows: Vec<(String,)> = sqlx::query_as("SELECT text FROM roomMessages ORDER BY sequence")
        .fetch_all(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
    rows.into_iter().map(|(text,)| text).collect()
}

#[test]
fn capability_table_covers_all_terminal_agents_honestly() {
    for id in ["copilot", "pi"] {
        let support = terminal_switch_support(id);
        assert!(support.model, "{id} should support model switch");
    }
    assert!(terminal_switch_support("pi").effort);
    assert!(terminal_switch_support("claude").effort);
    assert_eq!(allowed_terminal_efforts("claude"), &["max"]);
    assert!(!terminal_switch_support("claude").model);
    assert!(terminal_switch_support("copilot").reads_back);
    for unsupported in [
        "devin",
        "codex",
        "grok",
        "agy",
        "cursor",
        "amp",
        "fx",
        "opencode",
        "opencode2",
        "vibe",
    ] {
        let support = terminal_switch_support(unsupported);
        assert!(!support.model && !support.effort, "{unsupported}");
        assert_eq!(support.method, "unsupported", "{unsupported}");
        assert!(
            support.reason.unwrap().to_lowercase().contains("restart"),
            "{unsupported} reason should say to restart"
        );
    }
    assert_eq!(
        terminal_switch_commands("copilot", Some("gpt-5"), None),
        vec!["/model --session gpt-5"]
    );
    assert_eq!(
        terminal_switch_commands("pi", Some("openai/gpt-5"), Some("high")),
        vec!["/model openai/gpt-5", "/thinking high"]
    );
    assert_eq!(
        terminal_switch_commands("claude", None, Some("max")),
        vec!["/effort max"]
    );
    assert_eq!(
        terminal_switch_commands("claude", None, Some("high")),
        Vec::<String>::new()
    );
    assert_eq!(
        terminal_switch_commands("devin", Some("opus"), None),
        Vec::<String>::new()
    );
    assert_eq!(
        terminal_switch_commands("codex", Some("gpt-5"), Some("high")),
        Vec::<String>::new()
    );
}

#[test]
fn transcript_and_copilot_event_readers_extract_latest_model() {
    let claude = [
        json!({"type":"assistant","sessionId":NATIVE,"isSidechain":false,"message":{"model":"claude-sonnet-4"}}),
        json!({"type":"assistant","sessionId":NATIVE,"isSidechain":true,"message":{"model":"sidechain-model"}}),
        json!({"type":"assistant","sessionId":NATIVE,"isSidechain":false,"message":{"model":"<synthetic>"}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n");
    assert_eq!(
        parse_transcript_model("claude", NATIVE, claude.as_bytes(), false),
        (Some("claude-sonnet-4".into()), None)
    );

    let codex = [
        json!({"type":"turn_context","payload":{"model":"gpt-5.1","effort":"medium"}}),
        json!({"type":"turn_context","payload":{"model":"gpt-5.2","effort":"high"}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n");
    assert_eq!(
        parse_transcript_model("codex", NATIVE, codex.as_bytes(), false),
        (Some("gpt-5.2".into()), Some("high".into()))
    );

    let home = tempfile::tempdir().unwrap();
    let native = Uuid::new_v4().to_string();
    let log = home.path().join(&native).join("events.jsonl");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let events = [
        json!({"type":"session.start","data":{"selectedModel":"gpt-4.1"}}),
        json!({"type":"session.model_change","data":{"previousModel":"gpt-4.1","newModel":"claude-sonnet-4.5"}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n");
    std::fs::write(&log, events).unwrap();
    assert_eq!(
        read_model_in(home.path(), &native).as_deref(),
        Some("claude-sonnet-4.5")
    );
    assert_eq!(read_model_in(home.path(), "../escape"), None);
}

#[tokio::test]
async fn refuses_unsupported_agents_foreign_work_and_invalid_choices() {
    let (mut fixture, item) = follow("codex").await;
    let err = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":item.id,"model":"gpt-5"}),
    )
    .await
    .unwrap_err();
    assert!(
        err.contains("Codex") && err.to_lowercase().contains("restart"),
        "{err}"
    );

    let foreign = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":NATIVE,"model":"gpt-5"}),
    )
    .await
    .unwrap_err();
    assert!(foreign.contains("no such assignment"), "{foreign}");

    let (mut fixture, claude_item) = follow("claude").await;
    let err_model = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":claude_item.id,"model":"opus"}),
    )
    .await
    .unwrap_err();
    assert!(err_model.to_lowercase().contains("restart"), "{err_model}");
    let err_effort = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":claude_item.id,"effort":"turbo"}),
    )
    .await
    .unwrap_err();
    assert!(
        err_effort.contains("turbo") && err_effort.contains("max"),
        "{err_effort}"
    );
    for persistent in ["low", "medium", "high", "xhigh"] {
        let err_default = tool(
            &mut fixture,
            "alera.set_agent_model",
            json!({"assignmentId":claude_item.id,"effort":persistent}),
        )
        .await
        .unwrap_err();
        assert!(
            err_default.contains("defaults") && err_default.contains("max"),
            "{persistent}: {err_default}"
        );
    }

    let (mut fixture, devin_item) = follow("devin").await;
    let err_devin = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":devin_item.id,"model":"opus"}),
    )
    .await
    .unwrap_err();
    assert!(
        err_devin.contains("config.json") && err_devin.to_lowercase().contains("restart"),
        "{err_devin}"
    );
}

#[tokio::test]
async fn queues_terminal_switch_while_busy_and_posts_unconfirmed_notice_after_turn() {
    let (mut fixture, item) = follow("claude").await;
    let mut writes = fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .capture_test_write_receipts();
    // The worker is currently Working after UserPromptSubmit.
    let receipt = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":item.id,"effort":"max"}),
    )
    .await
    .unwrap();
    assert_eq!(receipt["status"], "queued");
    assert_eq!(receipt["appliesWhen"], "afterCurrentTurn");
    assert_eq!(receipt["confirmed"], false);
    assert!(writes().is_none(), "must not interrupt while busy");

    // Finish the turn so presence becomes Done.
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    fixture.actor.tick_model_switches().await;
    let (_, bytes, submit) = writes().expect("expected /effort max written after turn");
    assert!(String::from_utf8_lossy(&bytes).contains("/effort max"));
    assert_eq!(submit, b"\r");
    fixture
        .actor
        .finish_model_switch_write(&item.id, None)
        .await;
    let texts = room_texts(&fixture).await;
    assert!(
        texts
            .iter()
            .any(|t| t.contains("effort max") && t.contains("sent, unconfirmed")),
        "missing notice in {texts:?}"
    );
    // Sanity check MODEL_SWITCH prefix matches room_delivery dispatch.
    assert!(format!("{MODEL_SWITCH}{}", item.id).starts_with("model-switch:"));
}

#[tokio::test]
async fn pi_validates_against_offered_models_and_sends_model_then_thinking() {
    let (mut fixture, item) = follow("pi").await;
    let mut writes = fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .capture_test_write_receipts();
    fixture.actor.rooms.models.remember(
        "pi",
        Offered {
            models: vec![Model {
                id: "openai/gpt-5".into(),
                name: "GPT-5".into(),
                efforts: None,
                cost: None,
            }],
            complete: true,
            problem: None,
        },
    );
    let err = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":item.id,"model":"openai/nope"}),
    )
    .await
    .unwrap_err();
    assert!(err.contains("openai/gpt-5"), "{err}");

    // Make Pi idle and switch both model and thinking level.
    hook(&mut fixture, "pi", NATIVE, "agent_settled", "Ready").await;
    let receipt = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":item.id,"model":"openai/gpt-5","effort":"high"}),
    )
    .await
    .unwrap();
    assert_eq!(receipt["status"], "applying");
    assert_eq!(receipt["appliesWhen"], "now");

    let (_, first_bytes, first_submit) = writes().expect("expected /model command");
    assert!(String::from_utf8_lossy(&first_bytes).contains("/model openai/gpt-5"));
    assert_eq!(first_submit, b"\r");

    // First command finishes, second command is sent on tick, then settles.
    fixture
        .actor
        .agent_presence
        .revoke_management_input("recipient");
    fixture
        .actor
        .finish_model_switch_write(&item.id, None)
        .await;
    fixture.actor.tick_model_switches().await;
    let (_, second_bytes, second_submit) = writes().expect("expected /thinking command");
    assert!(String::from_utf8_lossy(&second_bytes).contains("/thinking high"));
    assert_eq!(second_submit, b"\r");
    fixture
        .actor
        .agent_presence
        .revoke_management_input("recipient");
    fixture
        .actor
        .finish_model_switch_write(&item.id, None)
        .await;
    let tab = fixture
        .actor
        .runtime_store
        .find_workspace_tab(item.tab_id.as_deref().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        super::super::agent_title_state::AgentTitleState::read(&tab)
            .unwrap()
            .known_model
            .as_deref(),
        Some("openai/gpt-5")
    );
    let texts = room_texts(&fixture).await;
    assert!(
        texts
            .iter()
            .any(|t| t.contains("model openai/gpt-5") && t.contains("effort high")),
        "missing notice in {texts:?}"
    );
}

#[tokio::test]
async fn acp_bot_validates_and_saves_choice_per_chat_without_changing_defaults() {
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    let worker_bot_id = Uuid::new_v4().to_string();
    let worker_chat_id = Uuid::new_v4().to_string();

    let bot = ManagementBot {
        id: worker_bot_id.clone(),
        name: "Helper".into(),
        purpose: "Check things".into(),
        session_ids: vec![worker_chat_id.clone()],
        own_session_ids: vec![worker_chat_id.clone()],
        ..Default::default()
    };
    store
        .edit_management_bots(None, |all| {
            all.bots.push(bot);
            Ok(())
        })
        .await
        .unwrap();
    store
        .create_management_session(&worker_chat_id, ManagementProvider::Claude, "Helper", true)
        .await
        .unwrap();
    store
        .set_room_chat(&worker_bot_id, &worker_chat_id)
        .await
        .unwrap();

    let options: Vec<ManagementConfigOption> = serde_json::from_value(json!([
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "currentValue": "claude-sonnet",
            "options": [
                {"value": "claude-sonnet", "name": "Sonnet"},
                {"value": "claude-opus", "name": "Opus"}
            ]
        },
        {
            "id": "effort",
            "name": "Effort",
            "category": "thought_level",
            "currentValue": "medium",
            "options": [
                {"value": "low", "name": "Low"},
                {"value": "medium", "name": "Medium"},
                {"value": "high", "name": "High"}
            ]
        }
    ]))
    .unwrap();
    let folder = conversation_folder(&fixture.actor.runtime_dir, &worker_chat_id);
    std::fs::create_dir_all(&folder).unwrap();
    known_options::write(&folder, ManagementProvider::Claude, &options).unwrap();

    let assignment_id = Uuid::new_v4().to_string();
    let now = Utc::now();
    sqlx::query("INSERT INTO botAssignments(id,botId,chatId,projectId,workspaceId,workspaceInstanceId,workspaceName,profileId,profileName,agentType,title,task,state,workerBotId,createdAt,updatedAt) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
        .bind(&assignment_id)
        .bind(&fixture.bot)
        .bind(&fixture.chat)
        .bind("project")
        .bind("workspace")
        .bind("workspace-instance")
        .bind("workspace")
        .bind("bot")
        .bind("Helper")
        .bind("claude")
        .bind("Helper task")
        .bind("Do work")
        .bind(serde_json::to_value(BotAssignmentState::Running).unwrap().as_str().unwrap())
        .bind(&worker_bot_id)
        .bind(now.to_rfc3339())
        .bind(now.to_rfc3339())
        .execute(store.pool())
        .await
        .unwrap();

    // Unsupported model is refused with available choices listed.
    let err = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":assignment_id,"model":"nonexistent"}),
    )
    .await
    .unwrap_err();
    assert!(
        err.contains("claude-sonnet") && err.contains("claude-opus"),
        "{err}"
    );

    // Valid switch saves per-chat without changing global defaults.
    let receipt = tool(
        &mut fixture,
        "alera.set_agent_model",
        json!({"assignmentId":assignment_id,"model":"claude-opus","effort":"high"}),
    )
    .await
    .unwrap();
    assert_eq!(receipt["targetKind"], "acpBot");
    assert_eq!(receipt["status"], "savedForNextStart");
    let chat_opts =
        known_options::of_chat(&folder, &worker_chat_id, ManagementProvider::Claude, true);
    assert_eq!(chat_opts[0].current_value, "claude-opus");
    assert_eq!(chat_opts[1].current_value, "high");
    let global_defaults = known_options::read(&folder, ManagementProvider::Claude);
    assert_eq!(global_defaults[0].current_value, "claude-sonnet");
    assert_eq!(global_defaults[1].current_value, "medium");

    let texts = room_texts(&fixture).await;
    assert!(
        texts
            .iter()
            .any(|t| t.contains("claude-opus") && t.contains("effort high")),
        "missing ACP notice in {texts:?}"
    );
}
