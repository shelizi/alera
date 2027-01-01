use super::super::bot_wake_queue_tests::{report, sent, tick, waiting, waking};
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{add_phone, call, from_phone, let_phone, room};
use super::super::ServerCommand;
use alera_core::runtime::ManagementMobileAccess;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

/// Turns the Bot took at `at`, besides the reports that wait.
async fn used(fixture: &Fixture, count: i64, at: DateTime<Utc>) {
    for n in 0..count {
        sqlx::query("INSERT INTO botWakes(id,assignmentId,cause,turnSequence,botId,chatId,state,batchId,createdAt,sentAt) SELECT ?1,assignmentId,cause,?2,botId,chatId,'delivered',?1,?3,?3 FROM botWakes WHERE state='queued' LIMIT 1")
            .bind(format!("old-{n}"))
            .bind(100 + n)
            .bind(at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            .execute(fixture.actor.runtime_store.pool())
            .await
            .unwrap();
    }
}

async fn notices(fixture: &mut Fixture) -> Vec<Value> {
    let page = call(fixture, "roomMessages", json!({})).await.unwrap();
    let all = page["messages"].as_array().unwrap().iter();
    all.filter(|item| item["wakes"].is_object())
        .cloned()
        .collect()
}

async fn unread(fixture: &mut Fixture) -> i64 {
    let rooms = call(fixture, "rooms", json!({})).await.unwrap();
    rooms["room"]["unread"].as_i64().unwrap()
}

async fn set(fixture: &mut Fixture, limit: Value) -> Result<Value, String> {
    call(fixture, "setBotWakesADay", json!({"limit":limit})).await
}

/// Collects, waits for a quiet chat and sends.
async fn send(fixture: &mut Fixture, start: DateTime<Utc>) {
    tick(fixture, start + Duration::seconds(10)).await;
    tick(fixture, start + Duration::seconds(12)).await;
}

#[tokio::test]
async fn the_limit_is_200_until_another_valid_one_is_stored() {
    let mut fixture = room().await;
    for (limit, expected) in [
        (Value::Null, 200),
        (json!(9), 200),
        (json!(1001), 200),
        (json!(50.5), 200),
        (json!("50"), 200),
        (json!(10), 10),
        (json!(1000), 1000),
        (json!(0), 1000),
    ] {
        let valid = [10, 1000].contains(&limit.as_i64().unwrap_or_default());
        assert_eq!(
            set(&mut fixture, limit.clone()).await.is_ok(),
            valid,
            "{limit}"
        );
        let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
        assert_eq!(rooms["room"]["wakesADay"], expected, "{limit}");
        let bot = json!({"botId":fixture.bot});
        let work = call(&mut fixture, "botWork", bot).await.unwrap();
        assert_eq!(work["maxWakesADay"], expected, "{limit}");
    }
}

#[tokio::test]
async fn the_user_hears_once_that_a_limit_is_close() {
    let mut fixture = waking().await;
    let start = Utc::now();
    set(&mut fixture, json!(10)).await.unwrap();
    report(&fixture, 1, "Done", start).await;
    used(&fixture, 8, start).await;
    let before = unread(&mut fixture).await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    send(&mut fixture, start).await;
    assert_eq!(sent(&fixture).len(), 1);
    let told = notices(&mut fixture).await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["event"], "wakesLow");
    assert_eq!(told[0]["wakes"], json!({"used":9,"limit":10}));
    let text = told[0]["text"].as_str().unwrap();
    assert!(text.contains("9 of 10 automatic turns"), "{text}");
    // It is unread, and it wakes nobody.
    assert_eq!(unread(&mut fixture).await, before + 1);
    assert!(waiting(&fixture).await.is_empty());
    let mut announced = 0;
    while let Ok(command) = commands.try_recv() {
        if let ServerCommand::RoomNotice(notice) = command {
            assert_eq!(
                (notice.kind, json!(notice.id)),
                ("wakesLow", told[0]["id"].clone())
            );
            announced += 1;
        }
    }
    assert_eq!(announced, 1);
    let bot = fixture.actor.bots().await.unwrap().bots[0].clone();
    fixture.actor.tell_wake_limit(&bot, start).await;
    assert_eq!(notices(&mut fixture).await.len(), 1);
}

#[tokio::test]
async fn a_used_up_limit_keeps_reports_until_it_is_raised() {
    let mut fixture = waking().await;
    let start = Utc::now();
    set(&mut fixture, json!(10)).await.unwrap();
    report(&fixture, 1, "Done", start).await;
    used(&fixture, 10, start).await;
    send(&mut fixture, start).await;
    tick(&mut fixture, start + Duration::seconds(20)).await;
    assert!(sent(&fixture).is_empty());
    assert_eq!(waiting(&fixture).await.len(), 1);
    // The report goes out tomorrow, also without an app.
    assert!(fixture.actor.bot_wakes.keeps_host);
    let told = notices(&mut fixture).await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["event"], "wakesUsedUp");

    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    // A look queued in the inbox that was replaced never begins.
    fixture.actor.bot_wakes.tick.began();
    set(&mut fixture, json!(100)).await.unwrap();
    let mut looks = false;
    while let Ok(command) = commands.try_recv() {
        looks |= matches!(command, ServerCommand::BotWakeTick);
    }
    assert!(looks);
    tick(&mut fixture, start + Duration::seconds(21)).await;
    tick(&mut fixture, start + Duration::seconds(23)).await;
    assert_eq!(sent(&fixture).len(), 1);
    assert!(waiting(&fixture).await.is_empty());
}

#[tokio::test]
async fn the_next_day_begins_anew() {
    let mut fixture = waking().await;
    let start = Utc::now();
    set(&mut fixture, json!(10)).await.unwrap();
    report(&fixture, 1, "Done", start).await;
    used(&fixture, 10, start).await;
    send(&mut fixture, start).await;
    assert!(sent(&fixture).is_empty());
    send(&mut fixture, start + Duration::days(1)).await;
    assert_eq!(sent(&fixture).len(), 1);
    // The same limit is told again on another day.
    let bot = fixture.actor.bots().await.unwrap().bots[0].clone();
    let day = Duration::days(1);
    sqlx::query("UPDATE botWakes SET sentAt=?")
        .bind((start + day).to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
    fixture.actor.tell_wake_limit(&bot, start + day).await;
    fixture.actor.tell_wake_limit(&bot, start + day).await;
    assert_eq!(notices(&mut fixture).await.len(), 2);
}

#[tokio::test]
async fn a_phone_sets_the_limit_only_as_far_as_the_desktop_allows() {
    let mut fixture = room().await;
    add_phone(&mut fixture).await;
    for (access, allowed) in [
        (ManagementMobileAccess::Disabled, false),
        (ManagementMobileAccess::ReadOnly, false),
        (ManagementMobileAccess::Control, true),
        (ManagementMobileAccess::Review, true),
    ] {
        let_phone(&fixture, access).await;
        let set = from_phone(&mut fixture, "setBotWakesADay", json!({"limit":50})).await;
        assert_eq!(set.is_ok(), allowed, "{access:?} {set:?}");
    }
}
