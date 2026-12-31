#![cfg(test)]

use super::room_delivery_tests::{add_phone, call, from_phone, let_phone, post, room};
use alera_core::runtime::ManagementMobileAccess;
use serde_json::json;

#[tokio::test]
async fn an_approval_of_the_lead_is_answered_from_the_group_chat() {
    let mut fixture = room().await;
    let lead = json!({"botId":fixture.bot});
    call(&mut fixture, "setRoomLead", lead).await.unwrap();
    post(&mut fixture, "Run the tests", json!({}))
        .await
        .unwrap();
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert!(rooms["room"]["lead"]["approval"].is_null());

    let agent = &fixture.actor.management_agent;
    let options = json!([{"optionId":"once","name":"Allow","kind":"allow_once"},
        {"optionId":"no","name":"Deny","kind":"reject_once"}]);
    agent.test_ask_permission(&fixture.generation, options);
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    let asked = rooms["room"]["lead"]["approval"].clone();
    assert_eq!(
        (&asked["id"], &asked["title"]),
        (&json!("key"), &json!("Run tests"))
    );
    assert!(asked["detail"].as_str().unwrap().contains("cargo test"));
    assert!(asked["since"].is_string());
    assert_eq!(
        asked["permission"]["review"]["selectableOptionIds"],
        json!(["once", "no"])
    );

    // A phone does not get it with the list.
    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::Review).await;
    let seen = from_phone(&mut fixture, "rooms", json!({})).await.unwrap();
    assert!(seen["room"]["lead"].get("approval").is_none());

    let answer = json!({"managementSessionId":asked["managementSessionId"],
        "generation":asked["generation"],"turnId":asked["turnId"],
        "permissionKey":asked["id"],"optionId":"once"});
    call(&mut fixture, "permission", answer.clone())
        .await
        .unwrap();
    // It counts once and is gone from the group chat.
    assert!(call(&mut fixture, "permission", answer).await.is_err());
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert!(rooms["room"]["lead"]["approval"].is_null());
}
