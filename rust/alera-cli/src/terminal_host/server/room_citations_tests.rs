use super::super::bot_wake_queue_tests::{report, sent, tick, waking};
use super::super::bot_work_requests_tests::tool;
use super::super::room_delivery_tests::{answer, call, page, post, room};
use alera_core::runtime::{BotAssignmentAccepter, BotAssignmentEvent};
use chrono::{Duration, Utc};
use serde_json::{json, Value};

#[tokio::test]
async fn a_bot_refers_to_a_question_until_it_is_answered() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Add storage", bot).await.unwrap();
    let question = json!({"questions":[{"question":"Which database?","options":[
        {"label":"SQLite"},{"label":"Postgres"}]}]});
    let asked = tool(&mut fixture, "alera.ask_user", question)
        .await
        .unwrap();
    let id = asked["questionId"].clone();
    let link = format!("alera-message:{}", id.as_str().unwrap());
    assert_eq!(asked["link"], link);
    let open = async |fixture: &mut _| {
        let list = tool(fixture, "alera.list_assignments", json!({})).await;
        list.unwrap()["openQuestions"].clone()
    };
    assert_eq!(open(&mut fixture).await[0]["link"], link);

    let text = format!("[The database]({link}) waits, [this](alera-message:gone) does not.");
    answer(&mut fixture, 1, Some("room"), &text).await;
    let shown = async |fixture: &mut _| {
        let messages = page(fixture).await["messages"].clone();
        let messages = messages.as_array().unwrap().iter();
        let mut cited = messages.filter(|message| !message["citations"].is_null());
        let shown = cited.next().unwrap()["citations"].clone();
        assert!(cited.next().is_none());
        shown
    };
    let cited = shown(&mut fixture).await;
    assert_eq!(
        (&cited[0]["messageId"], &cited[0]["state"]),
        (&id, &json!("asks"))
    );
    assert!(cited[0]["text"]
        .as_str()
        .unwrap()
        .starts_with("Which database?"));
    assert_eq!(cited[1], json!({"messageId":"gone","state":"gone"}));

    let chosen =
        json!({"messageId":uuid::Uuid::new_v4().to_string(),"questionId":id,"choices":[[0]]});
    call(&mut fixture, "answerRoomQuestion", chosen)
        .await
        .unwrap();
    assert_eq!(shown(&mut fixture).await[0]["state"], Value::Null);
    let bot = fixture.bot.clone();
    assert!(fixture.actor.asked_by(&bot).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_work_update_names_the_card_that_waits() {
    let mut fixture = waking().await;
    let start = Utc::now();
    report(&fixture, 1, "Done", start).await;
    let store = fixture.actor.runtime_store.clone();
    let card = store.latest_room_reports(&["work-1"]).await.unwrap()["work-1"].clone();
    tick(&mut fixture, start + Duration::seconds(10)).await;
    tick(&mut fixture, start + Duration::seconds(12)).await;
    let update = sent(&fixture)[0]["text"].as_str().unwrap().to_owned();
    assert!(update.contains(&format!("\nLink: alera-message:{card}\n")));
    assert!(update.contains("link what you mean with its Link value"));

    let mut message = store.room_message(&card).await.unwrap().unwrap();
    message.id = "answer".into();
    message.text = format!("[Task 1](alera-message:{card}) and [again](alera-message:{card})");
    let cited = fixture
        .actor
        .citations_in(&[message.clone()])
        .await
        .unwrap();
    assert_eq!(
        cited["answer"],
        [json!({"messageId":card,"state":"checking","authorName":"Worker","text":"Task 1"})]
    );
    // What is wrong with a result is told to the Bot that checks it, also by an
    // app that names nobody.
    let answer = json!({"messageId":uuid::Uuid::new_v4().to_string(),"projectId":"project",
        "text":"It is still gray","replyTo":card});
    let posted = call(&mut fixture, "postRoomMessage", answer).await.unwrap();
    assert_eq!(
        (&posted["message"]["target"]["kind"], &posted["message"]["target"]["id"]),
        (&json!("bot"), &json!(fixture.bot))
    );
    // Only work without a Bot waits for the user.
    let own = |owner: String| {
        let store = store.clone();
        async move {
            sqlx::query("UPDATE botAssignments SET botId=? WHERE id='work-1'")
                .bind(owner)
                .execute(store.pool())
                .await
                .unwrap();
        }
    };
    own("user".into()).await;
    let cited = fixture
        .actor
        .citations_in(&[message.clone()])
        .await
        .unwrap();
    assert_eq!(cited["answer"][0]["state"], "reported");
    own(fixture.bot.clone()).await;
    let accepted = BotAssignmentEvent::Accepted {
        by: BotAssignmentAccepter::User,
        evidence: "Seen".into(),
    };
    store
        .advance_bot_assignment("work-1", accepted, start)
        .await
        .unwrap();
    let cited = fixture.actor.citations_in(&[message]).await.unwrap();
    assert_eq!(cited["answer"][0]["state"], Value::Null);
}
