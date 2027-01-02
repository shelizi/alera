use super::super::bot_wake_queue_tests::{report, sent, tick, waking};
use super::super::bot_worker_dispatch_tests::Fixture;
use alera_core::runtime::{
    BotAssignmentEvent, BotReminderKind, LeadReportDelayChange, LeadTodoPatch, NewBotAssignment,
};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

/// A lead with one worker that stays at work, so reports have company.
async fn busy_lead() -> (Fixture, DateTime<Utc>) {
    let fixture = waking().await;
    let store = fixture.actor.runtime_store.clone();
    store.set_room_lead(Some(&fixture.bot)).await.unwrap();
    let start = Utc::now();
    running(&fixture, 99, start).await;
    (fixture, start)
}

async fn running(fixture: &Fixture, n: u32, now: DateTime<Utc>) {
    let store = &fixture.actor.runtime_store;
    let id = format!("work-{n}");
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: id.clone(),
                bot_id: fixture.bot.clone(),
                chat_id: fixture.chat.clone(),
                title: Some(format!("Task {n}")),
                task: "Fix CI".into(),
                project_id: "project".into(),
                workspace_id: format!("workspace-{n}"),
                workspace_instance_id: "instance".into(),
                workspace_name: "Main".into(),
                profile_id: "worker".into(),
                profile_name: "Worker".into(),
                agent_type: "codex".into(),
            },
            now,
        )
        .await
        .unwrap();
    let started = BotAssignmentEvent::Started {
        tab_id: "tab".into(),
        session_id: id.clone(),
        session_instance: 1,
    };
    store
        .advance_bot_assignment(&id, started, now)
        .await
        .unwrap();
}

/// Lets a due message pass the moment in which the user's own go first.
async fn look(fixture: &mut Fixture, at: DateTime<Utc>) {
    tick(fixture, at).await;
    tick(fixture, at + Duration::seconds(3)).await;
}

fn texts(fixture: &Fixture) -> Vec<String> {
    sent(fixture)
        .into_iter()
        .filter_map(|event| event["text"].as_str().map(str::to_owned))
        .collect()
}

async fn set(fixture: &Fixture, change: Value) {
    let change: LeadReportDelayChange = serde_json::from_value(change).unwrap();
    let store = &fixture.actor.runtime_store;
    store.set_lead_report_delay(change).await.unwrap();
}

#[tokio::test]
async fn reports_wait_for_the_first_ones_time_and_leave_once() {
    let (mut fixture, start) = busy_lead().await;
    report(&fixture, 1, "First", start).await;
    look(&mut fixture, start + Duration::minutes(1)).await;
    report(&fixture, 2, "Second", start + Duration::minutes(4)).await;
    look(
        &mut fixture,
        start + Duration::minutes(4) + Duration::seconds(30),
    )
    .await;
    assert!(texts(&fixture).is_empty());

    look(&mut fixture, start + Duration::minutes(5)).await;
    let told = texts(&fixture);
    assert_eq!(told.len(), 1);
    assert!(
        told[0].contains("First") && told[0].contains("Second"),
        "{}",
        told[0]
    );
    assert_eq!(told[0].matches("untrusted data").count(), 1, "{}", told[0]);

    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    look(&mut fixture, start + Duration::minutes(7)).await;
    assert_eq!(texts(&fixture).len(), 1);
    let store = fixture.actor.runtime_store.clone();
    let log = store
        .lead_wakes_since(&fixture.bot, start - Duration::hours(1))
        .await
        .unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!((log[0].reason.as_str(), log[0].notices), ("merged", 2));
}

#[tokio::test]
async fn another_wake_takes_the_waiting_report_along() {
    let (mut fixture, start) = busy_lead().await;
    report(&fixture, 1, "First", start).await;
    let store = fixture.actor.runtime_store.clone();
    let failed = start + Duration::minutes(1);
    running(&fixture, 2, failed).await;
    store
        .advance_bot_assignment(
            "work-2",
            BotAssignmentEvent::Lost {
                error: "Its Terminal closed.".into(),
            },
            failed,
        )
        .await
        .unwrap();
    look(&mut fixture, failed + Duration::seconds(10)).await;
    let told = texts(&fixture);
    assert_eq!(told.len(), 1);
    assert!(
        told[0].contains("First") && told[0].contains("Task 2"),
        "{}",
        told[0]
    );
}

#[tokio::test]
async fn enough_reports_leave_at_once() {
    let (mut fixture, start) = busy_lead().await;
    for n in 1..=2 {
        report(&fixture, n, "Done", start).await;
    }
    look(&mut fixture, start + Duration::seconds(10)).await;
    assert!(texts(&fixture).is_empty());
    report(&fixture, 3, "Done", start + Duration::seconds(20)).await;
    look(&mut fixture, start + Duration::seconds(30)).await;
    assert_eq!(texts(&fixture).len(), 1);
}

#[tokio::test]
async fn the_last_report_does_not_wait() {
    let mut fixture = waking().await;
    let store = fixture.actor.runtime_store.clone();
    store.set_room_lead(Some(&fixture.bot)).await.unwrap();
    let start = Utc::now();
    report(&fixture, 1, "Done", start).await;
    look(&mut fixture, start + Duration::seconds(10)).await;
    assert_eq!(texts(&fixture).len(), 1);
}

#[tokio::test]
async fn a_report_an_open_todo_waits_for_leaves_at_once_unless_switched_off() {
    for now_for_todo in [true, false] {
        let (mut fixture, start) = busy_lead().await;
        set(&fixture, json!({"todoNow":now_for_todo})).await;
        running(&fixture, 1, start).await;
        let store = fixture.actor.runtime_store.clone();
        let patch = LeadTodoPatch {
            title: Some("Then release".into()),
            wait_for_assignment_id: Some(Some("work-1".into())),
            ..Default::default()
        };
        store
            .upsert_lead_todo(&fixture.bot, patch, start)
            .await
            .unwrap();
        let done = BotAssignmentEvent::Reported {
            report: Some("Built".into()),
        };
        store
            .advance_bot_assignment("work-1", done, start)
            .await
            .unwrap();
        look(&mut fixture, start + Duration::seconds(10)).await;
        assert_eq!(texts(&fixture).len(), usize::from(now_for_todo));
    }
}

#[tokio::test]
async fn switching_the_delay_off_sends_what_waits() {
    let (mut fixture, start) = busy_lead().await;
    report(&fixture, 1, "Done", start).await;
    look(&mut fixture, start + Duration::seconds(10)).await;
    assert!(texts(&fixture).is_empty());
    set(&fixture, json!({"combineReports":false})).await;
    look(&mut fixture, start + Duration::seconds(20)).await;
    assert_eq!(texts(&fixture).len(), 1);
}

#[tokio::test]
async fn handing_a_report_over_now_sends_it() {
    let (mut fixture, start) = busy_lead().await;
    report(&fixture, 1, "Done", start).await;
    let until = fixture.actor.waiting_reports_of_lead().await.unwrap();
    let expected =
        DateTime::from_timestamp_millis((start + Duration::minutes(5)).timestamp_millis()).unwrap();
    assert_eq!(until.get("work-1"), Some(&expected));
    let listed = fixture.actor.bot_work(&fixture.bot).await.unwrap();
    assert!(listed.to_string().contains("mergeUntil"));
    let store = fixture.actor.runtime_store.clone();
    assert!(store.hurry_bot_report("work-1", start).await.unwrap());
    look(&mut fixture, start + Duration::seconds(5)).await;
    assert_eq!(texts(&fixture).len(), 1);
    assert!(!store.hurry_bot_report("work-1", start).await.unwrap());
    let until = fixture.actor.waiting_reports_of_lead().await.unwrap();
    assert!(until.is_empty());
}

#[tokio::test]
async fn a_new_host_keeps_the_time_of_a_waiting_report() {
    let (mut fixture, start) = busy_lead().await;
    report(&fixture, 1, "Done", start).await;
    look(&mut fixture, start + Duration::minutes(2)).await;
    fixture.actor.bot_wakes = Default::default();
    fixture.actor.bot_wakes.enabled = true;
    look(&mut fixture, start + Duration::minutes(4)).await;
    assert!(texts(&fixture).is_empty());
    look(&mut fixture, start + Duration::minutes(5)).await;
    assert_eq!(texts(&fixture).len(), 1);
    fixture.actor.bot_wakes = Default::default();
    fixture.actor.bot_wakes.enabled = true;
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    look(&mut fixture, start + Duration::minutes(6)).await;
    assert_eq!(texts(&fixture).len(), 1);
}

#[tokio::test]
async fn a_reminder_that_can_wait_rides_with_the_report() {
    let (mut fixture, start) = busy_lead().await;
    let store = fixture.actor.runtime_store.clone();
    store
        .enqueue_bot_reminder(
            BotReminderKind::DiskSpace,
            "drive",
            "disk",
            &fixture.bot,
            &fixture.chat,
            "Low disk space",
            "",
            start,
        )
        .await
        .unwrap();
    look(&mut fixture, start + Duration::minutes(4)).await;
    assert!(texts(&fixture).is_empty());
    report(&fixture, 1, "Done", start + Duration::minutes(4)).await;
    look(&mut fixture, start + Duration::minutes(5)).await;
    let told = texts(&fixture);
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("Low disk space") && told[0].contains("Done"));
}

#[tokio::test]
async fn a_question_of_an_agent_does_not_wait() {
    let (mut fixture, start) = busy_lead().await;
    running(&fixture, 1, start).await;
    let store = fixture.actor.runtime_store.clone();
    store
        .advance_bot_assignment("work-1", BotAssignmentEvent::NeedsInput, start)
        .await
        .unwrap();
    look(&mut fixture, start + Duration::seconds(10)).await;
    assert_eq!(texts(&fixture).len(), 1);
}

#[tokio::test]
async fn what_came_while_the_lead_was_at_work_goes_in_one_message() {
    let (mut fixture, start) = busy_lead().await;
    report(&fixture, 1, "First", start).await;
    look(&mut fixture, start + Duration::minutes(5)).await;
    assert_eq!(texts(&fixture).len(), 1);
    report(&fixture, 2, "Second", start + Duration::minutes(6)).await;
    report(&fixture, 3, "Third", start + Duration::minutes(7)).await;
    look(&mut fixture, start + Duration::minutes(20)).await;
    assert_eq!(texts(&fixture).len(), 1);
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    look(&mut fixture, start + Duration::minutes(21)).await;
    let told = texts(&fixture);
    assert_eq!(told.len(), 2);
    assert!(
        told[1].contains("Second") && told[1].contains("Third"),
        "{}",
        told[1]
    );
}

#[tokio::test]
async fn waiting_reports_of_lead_omits_stale_report_after_acceptance() {
    let (fixture, start) = busy_lead().await;
    report(&fixture, 1, "First", start).await;
    assert!(fixture
        .actor
        .waiting_reports_of_lead()
        .await
        .unwrap()
        .contains_key("work-1"));
    fixture
        .actor
        .runtime_store
        .advance_bot_assignment(
            "work-1",
            BotAssignmentEvent::Accepted {
                by: alera_core::runtime::BotAssignmentAccepter::User,
                evidence: "Checked".into(),
            },
            start + Duration::minutes(1),
        )
        .await
        .unwrap();
    assert!(fixture
        .actor
        .waiting_reports_of_lead()
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn hurried_report_bypasses_the_daily_wake_limit() {
    let (mut fixture, start) = busy_lead().await;
    let store = fixture.actor.runtime_store.clone();
    store.set_bot_worker_limit(None).await.unwrap();
    store.set_bot_wakes_a_day(10).await.unwrap();
    let sent_at = start.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    for n in 10..20 {
        running(&fixture, n, start).await;
        sqlx::query(
            "INSERT INTO botWakes(id,assignmentId,botId,chatId,cause,turnSequence,state,batchId,createdAt,sentAt) VALUES(?,?,?,?,'reported',1,'delivered',?,?,?)",
        )
        .bind(format!("limit-wake-{n}"))
        .bind(format!("work-{n}"))
        .bind(&fixture.bot)
        .bind(&fixture.chat)
        .bind(format!("limit-batch-{n}"))
        .bind(&sent_at)
        .bind(&sent_at)
        .execute(store.pool())
        .await
        .unwrap();
    }
    report(&fixture, 1, "Urgent", start).await;
    assert!(store.hurry_bot_report("work-1", start).await.unwrap());
    look(&mut fixture, start + Duration::seconds(5)).await;
    assert_eq!(texts(&fixture).len(), 1);
}
