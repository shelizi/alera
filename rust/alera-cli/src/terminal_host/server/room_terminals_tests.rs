use super::super::bot_work_requests_tests::tool;
use super::super::room_delivery_tests::{call, page, post, room};
use alera_core::runtime::WorkspaceTabRecord;
use chrono::Utc;
use serde_json::json;

#[tokio::test]
async fn a_shown_terminal_answers_the_message_that_asked_for_it() {
    let mut fixture = room().await;
    let now = Utc::now();
    let tab = WorkspaceTabRecord {
        id: "tab-shown".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Build".into(),
        created_at: now,
        updated_at: now,
        payload: json!({"terminalSessionId":"shown"}),
    };
    let store = fixture.actor.runtime_store.clone();
    store.upsert_workspace_tab(tab).await.unwrap();
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let ask = post(&mut fixture, "Open that Terminal", bot).await.unwrap();
    let wanted = json!({"workspaceId":"workspace","tabId":"tab-shown"});
    let have = call(&mut fixture, "roomMessages", json!({"have":""})).await.unwrap();
    let shown = tool(&mut fixture, "alera.show_terminal", wanted)
        .await
        .unwrap();
    let page = page(&mut fixture).await;
    let message = page["messages"].as_array().unwrap().last().unwrap().clone();
    // An app that reads only what changed gets it too.
    let have = json!({"have":have["version"]});
    let change = call(&mut fixture, "roomMessages", have).await.unwrap()["change"].to_string();
    assert!(change.contains("opensTerminal") && change.contains("tab-shown"), "{change}");
    // The app that sent the request knows by this that it was asked there.
    assert_eq!(message["replyTo"], ask["id"]);
    assert_eq!(message["id"], shown["messageId"]);
    let terminal = &message["opensTerminal"];
    assert_eq!(terminal["workspaceId"], "workspace");
    assert_eq!(terminal["tabId"], "tab-shown");
    assert_eq!(terminal["projectId"], "project");
    assert!(terminal["workspaceInstanceId"].is_string());
    assert!(!message["text"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn only_a_terminal_that_exists_is_shown() {
    let mut fixture = room().await;
    for wrong in [
        json!({"workspaceId":"workspace","tabId":"nowhere"}),
        json!({"workspaceId":"nowhere","tabId":"tab-shown"}),
    ] {
        assert!(tool(&mut fixture, "alera.show_terminal", wrong)
            .await
            .is_err());
    }
}
