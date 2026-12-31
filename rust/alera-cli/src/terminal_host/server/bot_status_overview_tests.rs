use super::super::bot_status_overview::quotas_left;
use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::first_agent_message::{
    CONFIRM_PHRASES, HOOK_REVIEW_PHRASES, LOGIN_PHRASES, TRUST_PHRASES,
};
use crate::terminal_output_cleaning::is_important;
use alera_core::runtime::{BotAssignmentEvent as Event, NewBotAssignment};
use chrono::Utc;
use serde_json::{json, Value};

const SAID: &str = "The build fails in the store.\nShall I change the order of the keys?";

async fn overview(fixture: &mut Fixture) -> Value {
    tool(fixture, "alera.list_assignments", json!({"overview":true}))
        .await
        .unwrap()
}

fn set_quotas(fixture: &mut Fixture) {
    let now = Utc::now().timestamp_millis();
    fixture.actor.agent_quota_cache = Some((
        std::time::Instant::now(),
        0,
        json!({"snapshots":[
            {"provider":"codex","accountId":"default","displayName":"someone@example.com","status":"ok",
                "updatedAt":now,"windows":[{"label":"Session","usedPercent":20.0,"resetsAt":now},
                    {"label":"Week","usedPercent":71.4,"resetsAt":now + 86_400_000}]},
            {"provider":"claude","accountId":"default","status":"ok","updatedAt":now,
                "windows":[{"label":"Week","usedPercent":100.0,"resetsAt":now + 3_600_000}]}
        ]}),
    ));
}

async fn more_work(fixture: &Fixture, id: &str, event: Option<Event>) {
    let store = &fixture.actor.runtime_store;
    let new = NewBotAssignment {
        id: id.into(),
        bot_id: fixture.bot.clone(),
        chat_id: fixture.chat.clone(),
        title: Some(format!("Work {id}")),
        task: "Look at it".into(),
        project_id: "project".into(),
        workspace_id: id.into(),
        workspace_instance_id: "instance".into(),
        workspace_name: format!("Tree {id}"),
        profile_id: "worker".into(),
        profile_name: "Worker".into(),
        agent_type: "codex".into(),
    };
    store.create_bot_assignment(new, Utc::now()).await.unwrap();
    if let Some(event) = event {
        store
            .advance_bot_assignment(id, event, Utc::now())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn one_answer_shows_all_work_questions_and_quotas() {
    let mut fixture = working("claude").await;
    set_quotas(&mut fixture);
    let conversation = uuid::Uuid::new_v4().to_string();
    hook(
        &mut fixture,
        "claude",
        &conversation,
        "UserPromptSubmit",
        "",
    )
    .await;
    let now = overview(&mut fixture).await;
    let row = &now["items"][0];
    assert_eq!(row["state"], "running");
    assert_eq!(
        (&row["agent"], &row["workspace"]),
        (&json!("Worker"), &json!("Main"))
    );
    assert_eq!(
        (&row["workspaceId"], &row["tabId"], &row["handle"]),
        (
            &json!("workspace"),
            &json!("tab-recipient"),
            &json!("recipient")
        )
    );
    assert!(row.get("waitsForUser").is_none());
    assert!(row["lastActionAt"].as_str().unwrap().ends_with('Z'));

    hook(&mut fixture, "claude", &conversation, "Stop", SAID).await;
    let failed = Event::Failed {
        error: "Could not launch".into(),
    };
    more_work(&fixture, "gone", Some(failed)).await;
    let now = overview(&mut fixture).await;
    assert_eq!(now["items"].as_array().unwrap().len(), 1);
    assert_eq!(now["items"][0]["state"], "reported");
    assert_eq!(now["items"][0]["tabId"], "tab-recipient");
    let words = now["items"][0]["lastWords"].as_str().unwrap();
    assert!(words.starts_with("The build fails in the store. Shall I"));
    assert_eq!(now["omittedByState"]["failed"], 1);
    let all = json!({"overview":true,"includeCompleted":true});
    let all = tool(&mut fixture, "alera.list_assignments", all)
        .await
        .unwrap();
    let rows = all["items"].as_array().unwrap();
    let gone = rows.iter().find(|row| row["state"] == "failed").unwrap();
    assert!(["workspaceId", "tabId", "handle"]
        .iter()
        .all(|name| gone.get(*name).is_none()));

    let encoded = now.to_string();
    assert!(!encoded.contains("example.com"));
    let quota = |agent: &str| {
        let rows = now["quotas"].as_array().unwrap();
        rows.iter()
            .find(|row| row["agent"] == agent)
            .unwrap()
            .clone()
    };
    assert_eq!(
        (&quota("codex")["leftPercent"], &quota("codex")["period"]),
        (&json!(29.0), &json!("Week"))
    );
    assert_eq!(quota("claude")["exhausted"], true);
    assert!(quota("claude")["resetsAt"].is_string());
    assert!(now.get("quotaNote").is_none());
}

#[tokio::test]
async fn a_question_is_marked_and_the_same_words_are_given_once() {
    let mut fixture = working("claude").await;
    let conversation = uuid::Uuid::new_v4().to_string();
    hook(
        &mut fixture,
        "claude",
        &conversation,
        "UserPromptSubmit",
        "",
    )
    .await;
    hook(
        &mut fixture,
        "claude",
        &conversation,
        "PermissionRequest",
        "",
    )
    .await;
    let now = overview(&mut fixture).await;
    assert_eq!(now["items"][0]["waitsForUser"], true, "{now}");
    // Nobody read a quota yet, and the answer says so.
    assert_eq!(now["quotas"], json!([]));
    assert!(now["quotaNote"]
        .as_str()
        .unwrap()
        .contains("list_agent_quotas"));

    let store = fixture.actor.runtime_store.clone();
    more_work(&fixture, "one", None).await;
    more_work(&fixture, "two", None).await;
    for id in ["one", "two"] {
        sqlx::query("UPDATE botAssignments SET report = ?, state = 'reported' WHERE id = ?")
            .bind(SAID)
            .bind(id)
            .execute(store.pool())
            .await
            .unwrap();
    }
    let now = overview(&mut fixture).await;
    let rows = now["items"].as_array().unwrap();
    let same: Vec<_> = rows
        .iter()
        .filter(|row| row["lastWordsSameAs"].is_string())
        .collect();
    assert_eq!(same.len(), 1, "{now}");
    assert_eq!(now.to_string().matches("The build fails").count(), 1);
    let wrong = json!({"overview":"yes"});
    assert!(tool(&mut fixture, "alera.list_assignments", wrong)
        .await
        .is_err());
}

#[tokio::test]
async fn a_handle_that_is_the_tab_id_is_not_repeated() {
    let mut fixture = working("claude").await;
    sqlx::query("UPDATE botAssignments SET tabId = sessionId")
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
    let now = overview(&mut fixture).await;
    assert_eq!(now["items"][0]["tabId"], "recipient");
    assert!(now["items"][0].get("handle").is_none());
}

#[test]
fn a_paid_rest_is_not_shown_as_plan_quota() {
    let view = json!({"agents":[
        {"agent":"amp","status":"unavailable","verdict":"unknown","reason":"No quota"},
        {"agent":"codex","status":"ok","verdict":"unknown","reason":"Paid extra usage remains.",
            "periods":[{"label":"Week","scope":"blocking","remainingPercent":0.0},
                {"label":"Credits","scope":"extra","remainingPercent":80.0}]}]});
    let rows = quotas_left(&view);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["leftPercent"], 0.0);
    assert_eq!(rows[0]["reason"], "Paid extra usage remains.");
}

/// What stops Alera from typing into a screen must also reach the Bot.
#[test]
fn cleaned_output_keeps_every_phrase_that_guards_a_screen() {
    for phrase in [
        CONFIRM_PHRASES,
        HOOK_REVIEW_PHRASES,
        LOGIN_PHRASES,
        TRUST_PHRASES,
    ]
    .concat()
    {
        assert!(is_important(phrase), "{phrase}");
    }
}

/// Compares the one answer with the tools it stands for. Run it with
/// `--ignored --nocapture`.
#[tokio::test]
#[ignore]
async fn measure_overview() {
    println!(
        "works,overview,listAssignments,listAgents,quotas,getAssignmentEach,before,savedPercent"
    );
    for works in [1, 4, 10] {
        let mut fixture = working("claude").await;
        set_quotas(&mut fixture);
        let conversation = uuid::Uuid::new_v4().to_string();
        hook(
            &mut fixture,
            "claude",
            &conversation,
            "UserPromptSubmit",
            "",
        )
        .await;
        hook(&mut fixture, "claude", &conversation, "Stop", SAID).await;
        let first = overview(&mut fixture).await["items"][0]["assignmentId"].clone();
        let mut ids = vec![first.as_str().unwrap().to_owned()];
        for index in 1..works {
            let id = uuid::Uuid::new_v4().to_string();
            more_work(&fixture, &id, None).await;
            let report = format!(
                "Work {index} is done. {}",
                "The change keeps the order of the keys. ".repeat(20)
            );
            sqlx::query("UPDATE botAssignments SET report = ?, state = 'reported' WHERE id = ?")
                .bind(report)
                .bind(&id)
                .execute(fixture.actor.runtime_store.pool())
                .await
                .unwrap();
            ids.push(id);
        }
        let short = overview(&mut fixture).await.to_string().len();
        let mut sizes = Vec::new();
        for name in [
            "alera.list_assignments",
            "alera.list_agents",
            "alera.list_agent_quotas",
        ] {
            sizes.push(
                tool(&mut fixture, name, json!({}))
                    .await
                    .unwrap()
                    .to_string()
                    .len(),
            );
        }
        let mut each = 0;
        for id in &ids {
            let read = json!({"assignmentId":id});
            each += tool(&mut fixture, "alera.get_assignment", read)
                .await
                .unwrap()
                .to_string()
                .len();
        }
        let before = sizes.iter().sum::<usize>() + each;
        println!(
            "{works},{short},{},{},{},{each},{before},{:.0}",
            sizes[0],
            sizes[1],
            sizes[2],
            100.0 - short as f64 * 100.0 / before as f64
        );
    }
}
