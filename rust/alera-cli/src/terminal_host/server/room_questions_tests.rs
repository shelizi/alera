#![cfg(test)]

use super::bot_work_requests_tests::tool;
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::room_delivery_tests::{
    add_phone, answer, call, from_phone, let_phone, page, post, prompts, room, room_with, state,
};
use crate::agent_status::AgentHookEvent;
use crate::management_agent::known_options;
use crate::management_bot_instructions::conversation_folder;
use alera_core::management_acp::{ManagementConfigOption, ManagementProvider};
use alera_core::runtime::{ManagementStoredEvent, RoomDelivery};
use chrono::Utc;
use serde_json::{json, Value};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn question(multiple: bool) -> Value {
    json!({"questions":[{"question":"Which database?","multiple":multiple,"options":[
        {"label":"SQLite","description":"One file"},{"label":"Postgres"},{"label":"MySQL"}]}]})
}

async fn choose(fixture: &mut Fixture, asked: &Value, choices: Value) -> Result<Value, String> {
    let request = json!({"messageId":id(),"questionId":asked["id"],"choices":choices});
    Ok(call(fixture, "answerRoomQuestion", request).await?["message"].clone())
}

async fn last(fixture: &mut Fixture) -> Value {
    let page = page(fixture).await;
    page["messages"].as_array().unwrap().last().unwrap().clone()
}

fn test_adapter(fixture: &Fixture, name: &str) -> std::path::PathBuf {
    let suffix = if cfg!(windows) { ".cmd" } else { "" };
    let adapter = fixture.dir.path().join(format!("{name}{suffix}"));
    std::fs::write(&adapter, "test adapter").unwrap();
    adapter
}

pub(super) async fn bot_creation_room(auto_approve: bool) -> (Fixture, std::path::PathBuf) {
    let mut fixture = room_with(auto_approve).await;
    fixture
        .actor
        .management_agent
        .test_begin_action_turn(&fixture.generation);
    let lead = json!({"projectId":"project","botId":fixture.bot});
    call(&mut fixture, "setRoomLead", lead).await.unwrap();
    let adapter = test_adapter(&fixture, "codex-acp");
    let store = fixture.actor.runtime_store.clone();
    let mut preferences = store.management_preferences().await.unwrap();
    preferences.preferences.adapter_paths.insert(
        ManagementProvider::Codex,
        adapter.to_string_lossy().into_owned(),
    );
    store
        .compare_and_set_management_preferences(preferences.revision, preferences.preferences)
        .await
        .unwrap();
    let options: Vec<ManagementConfigOption> = serde_json::from_value(json!([
        {"id":"model","name":"Model","category":"model","currentValue":"m1",
            "options":[{"value":"m1","name":"Model One"},{"value":"m2","name":"Model Two"}]},
        {"id":"effort","name":"Thinking Level","category":"thought_level","currentValue":"low",
            "options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}
    ]))
    .unwrap();
    let folder = conversation_folder(&fixture.actor.runtime_dir, &fixture.chat);
    known_options::write(&folder, ManagementProvider::Codex, &options).unwrap();
    (fixture, adapter)
}

fn bot_draft(name: &str) -> Value {
    json!({"name":name,"purpose":"Review changes","avatar":"review","provider":"codex",
        "model":"m2","effort":"high"})
}

pub(super) async fn propose_bot(fixture: &mut Fixture, name: &str) -> Value {
    let result = tool(fixture, "alera.propose_bot_creation", bot_draft(name))
        .await
        .unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    result
}

/// What the Hook of Claude Code says while its question is on screen.
async fn worker_asks(fixture: &mut Fixture, native: &str, name: &str, input: Value) {
    let payload = json!({"hook_event_name":name,"session_id":native,
        "cwd":fixture.dir.path(),"tool_name":"AskUserQuestion","tool_input":input});
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "claude".into(),
            event_name: Some(name.into()),
            payload,
        })
        .await;
}

#[tokio::test]
async fn a_choice_answers_the_bot_once() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let ask = post(&mut fixture, "Add storage", bot).await.unwrap();
    tool(&mut fixture, "alera.ask_user", question(true))
        .await
        .unwrap();
    let asked = last(&mut fixture).await;
    assert_eq!(
        (&asked["author"], &asked["replyTo"], &asked["projectId"]),
        (&json!("bot"), &ask["id"], &json!("project"))
    );
    assert_eq!(asked["question"]["open"], true);
    assert_eq!(asked["question"]["items"][0]["multiple"], true);
    // An app that knows no choices shows all of it as text.
    let text = asked["text"].as_str().unwrap();
    assert!(text.contains("- SQLite: One file") && text.contains("- MySQL"));

    for wrong in [
        json!([]),
        json!([[]]),
        json!([[3]]),
        json!([[0, 0]]),
        json!([[0], [1]]),
    ] {
        assert!(choose(&mut fixture, &asked, wrong).await.is_err());
    }
    let chosen = choose(&mut fixture, &asked, json!([[2, 0]])).await.unwrap();
    assert_eq!(chosen["text"], "SQLite, MySQL");
    assert_eq!(chosen["target"]["id"], json!(fixture.bot));
    assert!(choose(&mut fixture, &asked, json!([[1]])).await.is_err());
    let messages = page(&mut fixture).await["messages"].clone();
    let shown = &messages[messages.as_array().unwrap().len() - 2]["question"];
    assert_eq!(
        (&shown["open"], &shown["answers"]),
        (&json!(false), &json!([[2, 0]]))
    );

    // It waits for the end of the turn that asked, and brings the question.
    assert_eq!(prompts(&fixture).len(), 1);
    answer(&mut fixture, 1, Some("room"), "").await;
    assert_eq!(
        state(&fixture, &chosen).await,
        Some(RoomDelivery::Answering)
    );
    let sent = prompts(&fixture);
    let text = sent[1]["text"].as_str().unwrap();
    assert!(text.contains("Which database?") && text.ends_with("SQLite, MySQL"));
}

#[tokio::test]
async fn words_answer_a_question_too() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Add storage", bot).await.unwrap();
    for wrong in [
        json!({"questions":[]}),
        json!({"questions":[{"question":"Sure?","options":[{"label":"Yes"}]}]}),
        json!({"questions":[{"question":"Sure?","options":[{"label":"Yes"},{"label":"Yes"}]}]}),
    ] {
        assert!(tool(&mut fixture, "alera.ask_user", wrong).await.is_err());
    }
    tool(&mut fixture, "alera.ask_user", question(false))
        .await
        .unwrap();
    let asked = last(&mut fixture).await;
    assert!(choose(&mut fixture, &asked, json!([[0, 1]])).await.is_err());
    let reply = json!({"replyTo":asked["id"]});
    post(&mut fixture, "None of them", reply).await.unwrap();
    assert!(choose(&mut fixture, &asked, json!([[0]])).await.is_err());
}

#[tokio::test]
async fn a_chat_outside_the_group_chat_shows_no_choices() {
    let mut fixture = Fixture::new(true).await;
    let refused = tool(&mut fixture, "alera.ask_user", question(false)).await;
    assert!(refused.unwrap_err().contains("group chat"));
}

#[tokio::test]
async fn the_question_of_a_worker_is_answered_in_its_terminal() {
    let native = id();
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let input = json!({"questions":[{"question":"Which database?","header":"DB",
        "multiSelect":false,"options":[{"label":"SQLite","description":"One file"},
        {"label":"Postgres","description":""}]}]});
    worker_asks(&mut fixture, &native, "PreToolUse", input.clone()).await;
    worker_asks(&mut fixture, &native, "PermissionRequest", input.clone()).await;
    let messages = page(&mut fixture).await["messages"].clone();
    let asked: Vec<_> = messages
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| !message["question"].is_null())
        .cloned()
        .collect();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["author"], "worker");

    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let chosen = choose(&mut fixture, &asked[0], json!([[1]])).await.unwrap();
    assert_eq!(state(&fixture, &chosen).await, Some(RoomDelivery::Sending));
    // Ctrl+C does not close a question of Claude Code.
    assert_eq!(typed().unwrap().0, b"\x1b");
    let message = chosen["id"].as_str().unwrap();
    fixture.actor.handle_room_worker_interrupted(message).await;
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("Postgres"));

    // Answered in the Terminal instead, so nobody can answer it here.
    worker_asks(&mut fixture, &native, "PreToolUse", input).await;
    let again = last(&mut fixture).await;
    assert_eq!(again["question"]["open"], true);
    hook(&mut fixture, "claude", &native, "PostToolUse", "").await;
    assert_eq!(last(&mut fixture).await["question"]["open"], false);
    assert!(choose(&mut fixture, &again, json!([[0]])).await.is_err());
}

#[tokio::test]
async fn part_of_a_question_is_never_shown() {
    let native = id();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    for input in [
        json!({"questions":[{"question":"Password?","isSecret":true,"options":[{"label":"a"},{"label":"b"}]}]}),
        json!({"questions":[{"question":"Which?","options":[]}]}),
        json!({"command":"dir"}),
    ] {
        worker_asks(&mut fixture, &native, "PreToolUse", input).await;
    }
    let messages = page(&mut fixture).await["messages"].clone();
    assert!(messages
        .as_array()
        .unwrap()
        .iter()
        .all(|message| message["question"].is_null()));
}

#[tokio::test]
async fn an_own_answer_reaches_the_bot_as_words_of_the_user() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Add storage", bot).await.unwrap();
    tool(&mut fixture, "alera.ask_user", question(true))
        .await
        .unwrap();
    let asked = last(&mut fixture).await;
    let request =
        |own: Value| json!({"messageId":id(),"questionId":asked["id"],"choices":[[0]],"own":own});
    let blank = call(&mut fixture, "answerRoomQuestion", request(json!([" "]))).await;
    assert!(blank.is_err());
    let sent = call(
        &mut fixture,
        "answerRoomQuestion",
        request(json!(["DuckDB as well"])),
    )
    .await
    .unwrap();
    assert_eq!(
        sent["message"]["text"],
        "SQLite, Other (typed by the user): DuckDB as well"
    );
    let messages = page(&mut fixture).await["messages"].clone();
    let shown = &messages[messages.as_array().unwrap().len() - 2]["question"];
    assert_eq!(shown["own"], json!(["DuckDB as well"]));
    assert_eq!(shown["answeredBy"], json!({"id":sent["message"]["id"]}));
}

#[tokio::test]
async fn a_card_choice_has_no_answer_text_when_read_from_a_page() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Add storage", bot).await.unwrap();
    tool(&mut fixture, "alera.ask_user", question(false))
        .await
        .unwrap();
    let asked = last(&mut fixture).await;
    let sent = choose(&mut fixture, &asked, json!([[0]])).await.unwrap();

    let messages = page(&mut fixture).await["messages"].clone();
    let shown = &messages[messages.as_array().unwrap().len() - 2]["question"];
    assert_eq!(shown["answeredBy"], json!({"id":sent["id"]}));
}

#[tokio::test]
async fn a_message_that_answers_a_question_is_named_in_it() {
    let mut fixture = room().await;
    let bot = json!({"kind":"bot","id":fixture.bot});
    let ask = json!({"target":bot});
    post(&mut fixture, "Add storage", ask).await.unwrap();
    tool(&mut fixture, "alera.ask_user", question(false))
        .await
        .unwrap();
    let asked = last(&mut fixture).await;
    let reply = json!({"target":bot,"replyTo":asked["id"]});
    let sent = post(&mut fixture, "The small one", reply).await.unwrap();
    let messages = page(&mut fixture).await["messages"].clone();
    let shown = &messages[messages.as_array().unwrap().len() - 2]["question"];
    assert_eq!(
        shown["answeredBy"],
        json!({"id":sent["id"],"text":"The small one"})
    );
    assert_eq!(
        (&shown["open"], &shown["answers"]),
        (&json!(false), &Value::Null)
    );
}

#[tokio::test]
async fn bot_creation_requires_the_room_control_in_direct_and_manual_modes() {
    for auto_approve in [true, false] {
        let (mut fixture, _) = bot_creation_room(auto_approve).await;
        let result = propose_bot(&mut fixture, "Review Bot").await;
        let question_id = result["questionId"].as_str().unwrap().to_owned();
        assert_eq!(
            fixture
                .actor
                .runtime_store
                .management_bots()
                .await
                .unwrap()
                .bots
                .len(),
            1
        );
        let asked = fixture
            .actor
            .runtime_store
            .room_questions(&question_id)
            .await
            .unwrap()
            .unwrap();
        assert!(asked.open);
        let draft = asked.confirm.unwrap().bot_creation.unwrap();
        assert_eq!(draft.name, "Review Bot");
        assert_eq!(draft.purpose, "Review changes");
        assert_eq!(draft.avatar, "review");
        assert_eq!(draft.provider, "codex");
        assert_eq!(draft.model.as_deref(), Some("m2"));
        assert_eq!(draft.effort.as_deref(), Some("high"));

        let legacy = json!({"messageId":id(),"questionId":question_id,"choices":[[0]]});
        assert!(call(&mut fixture, "answerRoomQuestion", legacy)
            .await
            .is_err());
        let dismiss = json!({"messageId":id(),"questionId":question_id,"text":"Not needed."});
        assert!(call(&mut fixture, "dismissRoomQuestion", dismiss)
            .await
            .is_err());
        let fake_agent = fixture
            .actor
            .handle_management_agent_request(
                2,
                "managementAgent.resolveBotCreationQuestion",
                &json!({"messageId":id(),"questionId":question_id,"approved":true}),
            )
            .await;
        assert!(fake_agent.is_err());
        assert!(tool(
            &mut fixture,
            "alera.resolve_bot_creation_question",
            json!({
                "questionId":question_id,"approved":true
            })
        )
        .await
        .is_err());
        assert_eq!(
            fixture
                .actor
                .runtime_store
                .management_bots()
                .await
                .unwrap()
                .bots
                .len(),
            1
        );

        let decide = |message_id: String| {
            json!({"messageId":message_id,
            "questionId":question_id,"approved":true})
        };
        let created = call(&mut fixture, "resolveBotCreationQuestion", decide(id()))
            .await
            .unwrap();
        assert_eq!(created["kind"], "botCreated");
        let all = fixture.actor.runtime_store.management_bots().await.unwrap();
        assert_eq!(all.bots.len(), 2);
        let bot = all
            .bots
            .iter()
            .find(|bot| bot.name == "Review Bot")
            .unwrap();
        assert_eq!(
            (bot.model.as_deref(), bot.effort.as_deref()),
            (Some("m2"), Some("high"))
        );

        let replayed = call(&mut fixture, "resolveBotCreationQuestion", decide(id()))
            .await
            .unwrap();
        assert_eq!(replayed["replayed"], true);
        assert_eq!(
            fixture
                .actor
                .runtime_store
                .management_bots()
                .await
                .unwrap()
                .bots
                .len(),
            2
        );
    }
}

#[tokio::test]
async fn omitted_bot_settings_use_the_new_agents_defaults() {
    let (mut fixture, _) = bot_creation_room(true).await;
    // Not the Agent of the lead, and not whatever this computer has installed.
    let adapter = test_adapter(&fixture, "claude-agent-acp");
    let store = fixture.actor.runtime_store.clone();
    let mut preferences = store.management_preferences().await.unwrap();
    preferences.preferences.default_provider = Some(ManagementProvider::Claude);
    preferences.preferences.adapter_paths.insert(
        ManagementProvider::Claude,
        adapter.to_string_lossy().into_owned(),
    );
    store
        .compare_and_set_management_preferences(preferences.revision, preferences.preferences)
        .await
        .unwrap();
    let result = tool(
        &mut fixture,
        "alera.propose_bot_creation",
        json!({"name":"Default Bot"}),
    )
    .await
    .unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    let asked = fixture
        .actor
        .runtime_store
        .room_questions(result["questionId"].as_str().unwrap())
        .await
        .unwrap()
        .unwrap();
    let preview = asked.confirm.unwrap().bot_creation.unwrap();
    assert_eq!(preview.name, "Default Bot");
    assert_eq!(preview.purpose, "");
    assert_eq!(preview.avatar, "bot");
    assert_eq!(preview.provider, "claude");
    assert_eq!(preview.model, None);
    assert_eq!(preview.effort, None);
}

#[tokio::test]
async fn only_the_current_group_chat_lead_can_propose_a_bot() {
    let (mut fixture, _) = bot_creation_room(true).await;
    let other_bot = id();
    let other_chat = id();
    fixture
        .actor
        .runtime_store
        .create_management_session(&other_chat, ManagementProvider::Codex, "Other", true)
        .await
        .unwrap();
    fixture
        .actor
        .runtime_store
        .edit_management_bots(None, |all| {
            all.bots.push(alera_core::runtime::ManagementBot {
                id: other_bot.clone(),
                name: "Other".into(),
                session_ids: vec![other_chat.clone()],
                own_session_ids: vec![other_chat.clone()],
                ..Default::default()
            });
            Ok(())
        })
        .await
        .unwrap();
    fixture
        .actor
        .runtime_store
        .set_room_chat(&other_bot, &other_chat)
        .await
        .unwrap();
    let (generation, token) = fixture
        .actor
        .management_agent
        .test_named_capability(&other_chat);
    let request = json!({"generation":generation,"capability":token,
        "tool":"alera.propose_bot_creation","arguments":bot_draft("Wrong Lead")});
    let refused = fixture
        .actor
        .handle_management_mcp_request(2, "managementMcp.call", &request)
        .await;
    assert!(refused.is_err());
    assert_eq!(
        fixture
            .actor
            .runtime_store
            .management_bots()
            .await
            .unwrap()
            .bots
            .len(),
        2
    );
}

#[tokio::test]
async fn a_removed_agent_leaves_the_bot_preview_open_without_creating_it() {
    let (mut fixture, adapter) = bot_creation_room(true).await;
    let question_id = propose_bot(&mut fixture, "Review Bot").await["questionId"]
        .as_str()
        .unwrap()
        .to_owned();
    std::fs::remove_file(adapter).unwrap();
    let decision = json!({"messageId":id(),"questionId":question_id,"approved":true});
    let refused = call(&mut fixture, "resolveBotCreationQuestion", decision).await;
    assert!(refused
        .unwrap_err()
        .contains("no longer available on this computer"));
    assert_eq!(
        fixture
            .actor
            .runtime_store
            .management_bots()
            .await
            .unwrap()
            .bots
            .len(),
        1
    );
    assert!(
        fixture
            .actor
            .runtime_store
            .room_questions(&question_id)
            .await
            .unwrap()
            .unwrap()
            .open
    );
}

#[tokio::test]
async fn a_removed_model_leaves_the_bot_preview_open_without_creating_it() {
    let (mut fixture, _) = bot_creation_room(true).await;
    let question_id = propose_bot(&mut fixture, "Review Bot").await["questionId"]
        .as_str()
        .unwrap()
        .to_owned();
    let folder = conversation_folder(&fixture.actor.runtime_dir, &fixture.chat);
    let options: Vec<ManagementConfigOption> = serde_json::from_value(json!([
        {"id":"model","name":"Model","category":"model","currentValue":"m1",
            "options":[{"value":"m1","name":"Model One"}]},
        {"id":"effort","name":"Thinking Level","category":"thought_level","currentValue":"low",
            "options":[{"value":"low","name":"Low"}]}
    ]))
    .unwrap();
    known_options::write(&folder, ManagementProvider::Codex, &options).unwrap();

    let decision = json!({"messageId":id(),"questionId":question_id,"approved":true});
    let refused = call(&mut fixture, "resolveBotCreationQuestion", decision).await;
    assert!(refused
        .unwrap_err()
        .contains("model is no longer available"));
    assert_eq!(
        fixture
            .actor
            .runtime_store
            .management_bots()
            .await
            .unwrap()
            .bots
            .len(),
        1
    );
    assert!(
        fixture
            .actor
            .runtime_store
            .room_questions(&question_id)
            .await
            .unwrap()
            .unwrap()
            .open
    );
}

#[tokio::test]
async fn cancelling_bot_creation_reports_the_result_to_the_lead() {
    let (mut fixture, _) = bot_creation_room(false).await;
    let question_id = propose_bot(&mut fixture, "Review Bot").await["questionId"]
        .as_str()
        .unwrap()
        .to_owned();
    let decision = json!({"messageId":id(),"questionId":question_id,"approved":false});
    let result = call(&mut fixture, "resolveBotCreationQuestion", decision)
        .await
        .unwrap();
    assert_eq!(result["kind"], "botCreationCancelled");
    assert_eq!(result["replayed"], false);
    assert_eq!(
        fixture
            .actor
            .runtime_store
            .management_bots()
            .await
            .unwrap()
            .bots
            .len(),
        1
    );
    let page = call(&mut fixture, "roomMessages", json!({})).await.unwrap();
    assert!(
        page["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["replyTo"] == question_id
                && message["text"] == "Bot creation for \"Review Bot\" was cancelled."),
        "{page}"
    );
}

#[tokio::test]
async fn a_phone_user_can_confirm_a_bot_preview() {
    let (mut fixture, _) = bot_creation_room(false).await;
    add_phone(&mut fixture).await;
    let_phone(
        &fixture,
        alera_core::runtime::ManagementMobileAccess::Control,
    )
    .await;
    let question_id = propose_bot(&mut fixture, "Review Bot").await["questionId"]
        .as_str()
        .unwrap()
        .to_owned();
    let decision = json!({"messageId":id(),"questionId":question_id,"approved":true});
    let result = from_phone(&mut fixture, "resolveBotCreationQuestion", decision)
        .await
        .unwrap();
    assert_eq!(result["kind"], "botCreated");
    assert_eq!(
        fixture
            .actor
            .runtime_store
            .management_bots()
            .await
            .unwrap()
            .bots
            .len(),
        2
    );
}

fn explained() -> Value {
    let mut ask = question(false);
    ask["details"] = json!("The app writes often.\nI recommend SQLite.");
    ask
}

#[tokio::test]
async fn details_are_in_the_card_and_never_stand_for_the_question() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Add storage", bot).await.unwrap();
    let mut wrong = question(false);
    wrong["details"] = json!("x".repeat(4001));
    assert!(tool(&mut fixture, "alera.ask_user", wrong).await.is_err());
    tool(&mut fixture, "alera.ask_user", explained())
        .await
        .unwrap();
    let asked = last(&mut fixture).await;
    let details = "The app writes often.\nI recommend SQLite.";
    assert_eq!(asked["question"]["details"], details);
    // An older app reads the explanation first and then the question.
    let text = asked["text"].as_str().unwrap();
    assert!(text.starts_with(&format!("{details}\n\nWhich database?")));
    let answer = choose(&mut fixture, &asked, json!([[0]])).await.unwrap();
    assert_eq!(answer["text"], "SQLite");
    let answer = last(&mut fixture).await;
    let quote = answer["quote"]["text"].as_str().unwrap();
    assert!(quote.starts_with("Which database?"), "{quote}");
}

#[tokio::test]
async fn a_question_answers_the_user_without_a_second_message() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let ask = post(&mut fixture, "Add storage", bot).await.unwrap();
    tool(&mut fixture, "alera.ask_user", explained())
        .await
        .unwrap();
    answer(&mut fixture, 1, Some("room"), "ALERA_OK").await;
    let all = page(&mut fixture).await["messages"].clone();
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(all[0]["delivery"], "answered");
    assert_eq!(all[1]["replyTo"], ask["id"]);
    assert_eq!(all[1]["question"]["open"], true);
}

#[tokio::test]
async fn a_question_answers_only_the_message_it_came_from() {
    let mut fixture = room().await;
    let generation = fixture.generation.clone();
    fixture
        .actor
        .management_agent
        .test_connect_native(&generation);
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let first = post(&mut fixture, "Why is it slow?", bot.clone())
        .await
        .unwrap();
    let second = post(&mut fixture, "Add storage", bot).await.unwrap();
    fixture.actor.management_agent.test_join(&generation);
    tool(&mut fixture, "alera.ask_user", explained())
        .await
        .unwrap();
    let asked = last(&mut fixture).await;
    assert_eq!(asked["replyTo"], second["id"]);

    let mut events = prompts(&fixture);
    assert_eq!(events.len(), 2);
    events.push(
        json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk",
        "content":{"type":"text","text":"ALERA_OK"}}}),
    );
    events.push(json!({"kind":"promptFinished","stopReason":"end_turn"}));
    let events: Vec<_> = (1..)
        .zip(events)
        .map(|(cursor, event)| ManagementStoredEvent { cursor, event })
        .collect();
    let store = fixture.actor.runtime_store.clone();
    store
        .append_management_history(&fixture.chat, &generation, &events)
        .await
        .unwrap();
    fixture.actor.management_agent.test_finish(&generation);
    // Looking twice must not say it twice.
    fixture.actor.handle_room_tick(Utc::now()).await;
    fixture.actor.handle_room_tick(Utc::now()).await;

    let all = page(&mut fixture).await["messages"].clone();
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), 4, "{all:?}");
    assert_eq!(all[3]["text"], "This turn ended without an answer.");
    assert_eq!(all[3]["replyTo"], first["id"]);
    assert!(all[2]["alsoAnswers"].is_null() && all[3]["alsoAnswers"].is_null());
    for message in [&first, &second] {
        assert_eq!(state(&fixture, message).await, Some(RoomDelivery::Answered));
    }
}

#[tokio::test]
async fn a_turn_without_a_question_never_leaves_the_user_without_an_answer() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let ask = post(&mut fixture, "Add storage", bot).await.unwrap();
    answer(&mut fixture, 1, Some("room"), "ALERA_OK").await;
    let said = last(&mut fixture).await;
    assert_eq!(said["replyTo"], ask["id"]);
    assert_eq!(said["text"], "This turn ended without an answer.");
}
