use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{
    add_phone, answer, call, from_phone, let_phone, page, post, prompts, room,
};
use alera_core::runtime::ManagementMobileAccess;
use serde_json::{json, Value};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn push() -> Value {
    json!({"confirm":{"action":"Push main?","affects":"Everyone gets it."}})
}

async fn lead() -> Fixture {
    let mut fixture = room().await;
    let bot = json!({"botId":fixture.bot});
    call(&mut fixture, "setRoomLead", bot).await.unwrap();
    post(&mut fixture, "Finish it", json!({})).await.unwrap();
    fixture
}

async fn shown(fixture: &mut Fixture) -> Value {
    call(fixture, "rooms", json!({})).await.unwrap()["room"].clone()
}

fn choose(asked: &Value, choice: usize) -> Value {
    json!({"messageId":id(),"questionId":asked["id"],"choices":[[choice]]})
}

#[tokio::test]
async fn a_confirmation_waits_in_the_list_until_it_is_answered() {
    let mut fixture = lead().await;
    let asked = tool(&mut fixture, "alera.ask_user", push()).await.unwrap();
    let now = shown(&mut fixture).await;
    let waits = now["questions"][0].clone();
    assert_eq!(asked["questionId"], waits["id"]);
    assert_eq!(waits["question"]["confirm"]["affects"], "Everyone gets it.");
    assert!(now["features"]
        .as_array()
        .unwrap()
        .contains(&json!("waiting")));
    call(&mut fixture, "answerRoomQuestion", choose(&waits, 0))
        .await
        .unwrap();
    assert_eq!(shown(&mut fixture).await["questions"], json!([]));
}

#[tokio::test]
async fn words_in_reply_to_a_question_answer_it() {
    let mut fixture = lead().await;
    tool(&mut fixture, "alera.ask_user", push()).await.unwrap();
    let waits = shown(&mut fixture).await["questions"][0].clone();
    let reply = json!({"replyTo":waits["id"]});
    post(&mut fixture, "Tomorrow", reply).await.unwrap();
    assert_eq!(shown(&mut fixture).await["questions"], json!([]));
}

#[tokio::test]
async fn the_lead_withdraws_a_question_and_nobody_can_answer_it() {
    let mut fixture = lead().await;
    let asked = tool(&mut fixture, "alera.ask_user", push()).await.unwrap();
    let waits = shown(&mut fixture).await["questions"][0].clone();
    let listed = tool(&mut fixture, "alera.list_assignments", json!({}))
        .await
        .unwrap();
    assert_eq!(listed["openQuestions"][0]["link"], asked["link"]);
    let short = json!({"overview":true});
    let short = tool(&mut fixture, "alera.list_assignments", short)
        .await
        .unwrap();
    assert_eq!(short["openQuestions"][0]["link"], asked["link"]);
    let without_reason = json!({"question":asked["link"],"reason":" "});
    assert!(
        tool(&mut fixture, "alera.withdraw_question", without_reason)
            .await
            .is_err()
    );
    let withdraw = json!({"question":asked["link"],"reason":"Already pushed"});
    tool(&mut fixture, "alera.withdraw_question", withdraw.clone())
        .await
        .unwrap();
    assert_eq!(shown(&mut fixture).await["questions"], json!([]));
    // The card stays and says why. An older app still has the choices.
    let page = page(&mut fixture).await;
    let card = page["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(card["question"]["ended"]["how"], "withdrawn");
    assert_eq!(card["question"]["ended"]["reason"], "Already pushed");
    let late = call(&mut fixture, "answerRoomQuestion", choose(&waits, 0)).await;
    assert!(late.unwrap_err().contains("no longer open"));
    assert!(tool(&mut fixture, "alera.withdraw_question", withdraw)
        .await
        .is_err());
}

#[tokio::test]
async fn the_bot_hears_what_waits_and_what_the_user_does_not_need() {
    let mut fixture = lead().await;
    tool(&mut fixture, "alera.ask_user", push()).await.unwrap();
    let other =
        json!({"questions":[{"question":"Which one?","options":[{"label":"A"},{"label":"B"}]}]});
    tool(&mut fixture, "alera.ask_user", other).await.unwrap();
    let waits = shown(&mut fixture).await["questions"].clone();
    let dismiss = json!({"messageId":id(),"questionId":waits[0]["id"],"text":"Not needed"});
    call(&mut fixture, "dismissRoomQuestion", dismiss.clone())
        .await
        .unwrap();
    assert!(call(&mut fixture, "dismissRoomQuestion", dismiss)
        .await
        .is_err());
    let left = shown(&mut fixture).await["questions"].clone();
    assert_eq!(left.as_array().unwrap().len(), 1);
    answer(&mut fixture, 1, Some("room"), "I asked you").await;
    for (text, first, told) in [("Go on", 4, true), ("And now?", 7, false)] {
        post(&mut fixture, text, json!({})).await.unwrap();
        let sent = prompts(&fixture).pop().unwrap();
        let sent = sent["text"].as_str().unwrap().to_owned();
        assert!(sent.contains("still wait for the user") && sent.contains("Which one?"));
        assert_eq!(sent.contains("not needed, which is no agreement"), told);
        assert!(sent.ends_with(&format!("Message from the user:\n{text}")));
        answer(&mut fixture, first, Some("room"), "Done").await;
    }
}

#[tokio::test]
async fn an_approval_is_listed_and_cannot_be_withdrawn() {
    let mut fixture = lead().await;
    let options = json!([{"optionId":"once","name":"Allow","kind":"allow_once"},
        {"optionId":"no","name":"Deny","kind":"reject_once"}]);
    let agent = &fixture.actor.management_agent;
    agent.test_ask_permission(&fixture.generation, options);
    let waits = shown(&mut fixture).await["waiting"][0].clone();
    assert_eq!(
        (&waits["kind"], &waits["title"], &waits["botId"]),
        (&json!("approval"), &json!("Run tests"), &json!(fixture.bot))
    );
    for name in [waits["id"].as_str().unwrap(), "key"] {
        let withdraw = json!({"question":name.chars().take(64).collect::<String>(),"reason":"Old"});
        assert!(tool(&mut fixture, "alera.withdraw_question", withdraw)
            .await
            .is_err());
    }
    // A phone learns that it waits, not what for.
    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::Review).await;
    let seen = from_phone(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(seen["room"]["waiting"][0]["kind"], "approval");
    assert!(seen["room"]["waiting"][0]["title"].is_null());
}

#[tokio::test]
async fn a_phone_answers_and_dismisses_with_its_usual_access() {
    let mut fixture = lead().await;
    tool(&mut fixture, "alera.ask_user", push()).await.unwrap();
    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    let seen = from_phone(&mut fixture, "rooms", json!({})).await.unwrap();
    let asked = seen["room"]["questions"][0]["id"].clone();
    let dismiss = json!({"messageId":id(),"questionId":asked,"text":"Not needed"});
    assert!(
        from_phone(&mut fixture, "dismissRoomQuestion", dismiss.clone())
            .await
            .is_err()
    );
    let_phone(&fixture, ManagementMobileAccess::Control).await;
    from_phone(&mut fixture, "dismissRoomQuestion", dismiss)
        .await
        .unwrap();
    assert_eq!(shown(&mut fixture).await["questions"], json!([]));
}
