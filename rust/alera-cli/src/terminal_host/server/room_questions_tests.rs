use super::bot_work_requests_tests::tool;
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::room_delivery_tests::{answer, call, page, post, prompts, room, state};
use crate::agent_status::AgentHookEvent;
use alera_core::runtime::RoomDelivery;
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
}
