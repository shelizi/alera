use super::super::bot_wake_queue_tests::{report, sent, tick, waking};
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{call, post};
use alera_core::runtime::{BotAssignmentAccepter, BotAssignmentEvent, BotAssignmentState as State};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

const WORK: &str = "work-1";

async fn led() -> Fixture {
    let fixture = waking().await;
    let store = &fixture.actor.runtime_store;
    store
        .set_room_chat(&fixture.bot, &fixture.chat)
        .await
        .unwrap();
    store.set_room_lead(Some(&fixture.bot)).await.unwrap();
    fixture
}

/// Work the user gave out without a Bot, which nobody was told about.
async fn of_the_user(fixture: &Fixture) {
    let pool = fixture.actor.runtime_store.pool();
    for change in [
        "UPDATE botAssignments SET botId='user',chatId=''",
        "DELETE FROM botWakes",
    ] {
        sqlx::query(change).execute(pool).await.unwrap();
    }
}

async fn shown(fixture: &mut Fixture) -> Value {
    let board = call(fixture, "roomBoard", json!({})).await.unwrap();
    let all = board["assignments"].as_array().unwrap();
    all.iter().find(|item| item["id"] == WORK).unwrap().clone()
}

async fn ask(fixture: &mut Fixture) -> Result<Value, String> {
    call(fixture, "askLeadToCheck", json!({"assignmentId":WORK})).await
}

/// Until the chat got everything that waited at `from`.
async fn tell(fixture: &mut Fixture, from: DateTime<Utc>) {
    tick(fixture, from + Duration::seconds(11)).await;
    tick(fixture, from + Duration::seconds(14)).await;
}

fn text(fixture: &Fixture) -> String {
    sent(fixture).last().unwrap()["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn work_of_the_user_goes_to_the_lead_that_checks_it() {
    let mut fixture = led().await;
    report(&fixture, 1, "All green", Utc::now()).await;
    of_the_user(&fixture).await;
    let before = shown(&mut fixture).await;
    assert_eq!(
        (&before["botId"], &before["leadCheck"]),
        (&json!("user"), &json!("open"))
    );

    ask(&mut fixture).await.unwrap();
    let asked = shown(&mut fixture).await;
    assert_eq!(asked["state"], "reported", "asking accepts nothing");
    assert_eq!(
        (&asked["botId"], &asked["leadCheck"]),
        (&json!(fixture.bot), &json!("asked"))
    );
    // Pressed again, or on another device.
    ask(&mut fixture).await.unwrap();
    tell(&mut fixture, Utc::now()).await;
    assert_eq!(sent(&fixture).len(), 1);
    let told = text(&fixture);
    assert!(told.contains("the user asks you to check it now"), "{told}");
    assert!(
        told.contains("All green") && told.contains("The user did not accept it"),
        "{told}"
    );
    assert_eq!(shown(&mut fixture).await["leadCheck"], "checking");
    ask(&mut fixture).await.unwrap();
    let store = fixture.actor.runtime_store.clone();
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());

    // The lead ends its turn without a decision, so it can be asked again.
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    assert_eq!(shown(&mut fixture).await["leadCheck"], "open");
    ask(&mut fixture).await.unwrap();
    let by = BotAssignmentAccepter::Bot;
    let accepted = BotAssignmentEvent::Accepted {
        by,
        evidence: "Ran the tests".into(),
    };
    store
        .advance_bot_assignment(WORK, accepted, Utc::now())
        .await
        .unwrap();
    tell(&mut fixture, Utc::now()).await;
    assert_eq!(sent(&fixture).len(), 1, "what was accepted needs no check");
    let done = shown(&mut fixture).await;
    assert_eq!(
        (&done["state"], &done["leadCheck"]),
        (&json!("accepted"), &Value::Null)
    );
    assert!(ask(&mut fixture)
        .await
        .unwrap_err()
        .contains("no report to check"));
}

#[tokio::test]
async fn a_report_the_lead_forgot_can_be_brought_up() {
    let mut fixture = led().await;
    let start = Utc::now();
    report(&fixture, 1, "All green", start).await;
    // The usual notice is on its way.
    assert_eq!(shown(&mut fixture).await["leadCheck"], "asked");
    ask(&mut fixture).await.unwrap();
    tell(&mut fixture, start).await;
    assert_eq!(sent(&fixture).len(), 1);
    assert!(!text(&fixture).contains("the user asks you"));
    assert_eq!(shown(&mut fixture).await["leadCheck"], "checking");
    ask(&mut fixture).await.unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    assert_eq!(shown(&mut fixture).await["leadCheck"], "open");
    ask(&mut fixture).await.unwrap();
    let item = fixture
        .actor
        .runtime_store
        .bot_assignment(WORK)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (item.state, &item.chat_id),
        (State::Reported, &fixture.chat)
    );
    tell(&mut fixture, Utc::now()).await;
    assert_eq!(sent(&fixture).len(), 2);
    assert!(text(&fixture).contains("the user asks you to check it now"));
}

#[tokio::test]
async fn a_message_in_between_does_not_end_the_check() {
    let mut fixture = led().await;
    fixture.actor.rooms.enabled = true;
    let start = Utc::now();
    report(&fixture, 1, "All green", start).await;
    tell(&mut fixture, start).await;
    let agents = &fixture.actor.management_agent;
    agents.test_connect_native(&fixture.generation);
    post(&mut fixture, "What time is it?", json!({}))
        .await
        .unwrap();
    fixture
        .actor
        .management_agent
        .test_join(&fixture.generation);
    assert!(text(&fixture).contains("What time is it?"));
    assert_eq!(shown(&mut fixture).await["leadCheck"], "checking");
    fixture
        .actor
        .management_agent
        .test_finish(&fixture.generation);
    assert_eq!(shown(&mut fixture).await["leadCheck"], "open");
}

#[tokio::test]
async fn without_a_lead_the_user_still_ends_the_work() {
    let mut fixture = waking().await;
    report(&fixture, 1, "Done", Utc::now()).await;
    of_the_user(&fixture).await;
    assert_eq!(shown(&mut fixture).await["leadCheck"], Value::Null);
    assert!(ask(&mut fixture).await.unwrap_err().contains("no lead"));
    let done = json!({"assignmentId":WORK,"evidence":"Marked as done by the user in Alera."});
    call(&mut fixture, "acceptAssignment", done).await.unwrap();
    assert_eq!(shown(&mut fixture).await["acceptedBy"], "user");
}

#[tokio::test]
async fn an_older_app_still_ends_work_that_a_lead_could_check() {
    let mut fixture = led().await;
    report(&fixture, 1, "Done", Utc::now()).await;
    of_the_user(&fixture).await;
    let done = json!({"assignmentId":WORK,"evidence":"Marked as done by the user in Alera."});
    call(&mut fixture, "acceptAssignment", done).await.unwrap();
    let item = shown(&mut fixture).await;
    assert_eq!(
        (&item["state"], &item["botId"]),
        (&json!("accepted"), &json!("user"))
    );
}

#[tokio::test]
async fn a_paused_lead_says_so_and_the_daily_limit_does_not_hold_the_user_back() {
    let mut fixture = led().await;
    let start = Utc::now();
    report(&fixture, 1, "Done", start).await;
    let store = fixture.actor.runtime_store.clone();
    store.pause_bot_dispatch(&fixture.bot).await.unwrap();
    tell(&mut fixture, start).await;
    let held = shown(&mut fixture).await;
    assert_eq!(held["leadCheck"], "open", "the notice cannot leave");
    assert!(ask(&mut fixture)
        .await
        .unwrap_err()
        .contains("paused this Bot"));
    store
        .resume_bot_dispatch(&fixture.bot, Utc::now())
        .await
        .unwrap();

    for n in 0..200 {
        sqlx::query("INSERT INTO botWakes(id,assignmentId,cause,turnSequence,botId,chatId,state,batchId,createdAt,sentAt) SELECT ?,assignmentId,cause,?,botId,chatId,'delivered',?,createdAt,createdAt FROM botWakes WHERE state='queued'")
            .bind(format!("old-{n}"))
            .bind(100 + n)
            .bind(format!("batch-{n}"))
            .execute(store.pool())
            .await
            .unwrap();
    }
    tell(&mut fixture, start).await;
    assert!(sent(&fixture).is_empty());
    assert_eq!(shown(&mut fixture).await["leadCheck"], "open");
    ask(&mut fixture).await.unwrap();
    tell(&mut fixture, Utc::now()).await;
    assert_eq!(sent(&fixture).len(), 1);
}
