use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{call, page, post, room};
use alera_core::runtime::WorkspaceTabRecord;
use chrono::Utc;
use serde_json::{json, Value};

async fn asked_to_send(fixture: &mut Fixture) -> Value {
    let now = Utc::now();
    let tab = WorkspaceTabRecord {
        id: "tab-waits".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Release".into(),
        created_at: now,
        updated_at: now,
        payload: json!({"terminalSessionId":"waits"}),
    };
    let store = fixture.actor.runtime_store.clone();
    store.upsert_workspace_tab(tab).await.unwrap();
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(fixture, "Release it", bot).await.unwrap();
    let ask = json!({
        "confirm":{"action":"Let that Agent push?","affects":"Everyone gets the version."},
        "agent":{"workspaceId":"workspace","tabId":"tab-waits","send":"Yes, push it."}
    });
    let asked = tool(fixture, "alera.ask_user", ask).await.unwrap();
    let page = page(fixture).await;
    let messages = page["messages"].as_array().unwrap();
    let card = messages
        .iter()
        .find(|message| message["id"] == asked["questionId"]);
    card.unwrap().clone()
}

#[tokio::test]
async fn a_card_names_the_agent_and_keeps_open_while_nothing_can_be_typed() {
    let mut fixture = room().await;
    fixture.actor.rooms.typed.desktops.insert(1);
    let card = asked_to_send(&mut fixture).await;
    let agent = &card["question"]["agent"];
    assert_eq!(agent["title"], "Release");
    assert_eq!(agent["projectId"], "project");
    assert_eq!(agent["send"], "Yes, push it.");

    let press = json!({"messageId":uuid::Uuid::new_v4().to_string(),
        "questionId":card["id"],"tabId":"tab-waits","text":"Yes, push it."});
    let mut other = press.clone();
    other["text"] = json!("Yes, push all of it.");
    assert!(call(&mut fixture, "sendQuestionToAgent", other)
        .await
        .is_err());
    // Its Terminal is not running, so nothing is stored as agreed.
    assert!(call(&mut fixture, "sendQuestionToAgent", press)
        .await
        .is_err());
    // The plain answer of an older app must not agree to words it never showed.
    let agree = json!({"messageId":uuid::Uuid::new_v4().to_string(),
        "questionId":card["id"],"choices":[[0]]});
    assert!(call(&mut fixture, "answerRoomQuestion", agree)
        .await
        .is_err());
    let store = fixture.actor.runtime_store.clone();
    assert_eq!(store.open_question_tabs().await.unwrap(), ["tab-waits"]);

    let refuse = json!({"messageId":uuid::Uuid::new_v4().to_string(),
        "questionId":card["id"],"choices":[[1]]});
    call(&mut fixture, "answerRoomQuestion", refuse)
        .await
        .unwrap();
    assert!(store.open_question_tabs().await.unwrap().is_empty());
}

#[tokio::test]
async fn words_need_a_confirmation_and_a_terminal_that_exists() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Release it", bot).await.unwrap();
    for wrong in [
        json!({"confirm":{"action":"Push?","affects":"All."},
            "agent":{"workspaceId":"workspace","tabId":"nowhere"}}),
        json!({"questions":[{"question":"Which?","options":[{"label":"A"},{"label":"B"}]}],
            "agent":{"workspaceId":"workspace","tabId":"tab-waits","send":"Go."}}),
    ] {
        assert!(tool(&mut fixture, "alera.ask_user", wrong).await.is_err());
    }
}
