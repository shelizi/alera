#![cfg(test)]

use super::bot_worker_dispatch_tests::Fixture;
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::session::Session;
use alera_core::runtime::{
    BotAssignmentAccepter, BotAssignmentEvent as Event, BotAssignmentState as State, BotWakeCause,
    ManagementBot, NewBotAssignment,
};
use chrono::Utc;
use serde_json::{json, Value};

async fn work(fixture: &Fixture, bot: &str, events: Vec<Event>) -> String {
    let store = &fixture.actor.runtime_store;
    let id = uuid::Uuid::new_v4().to_string();
    let chat = store
        .management_bots()
        .await
        .unwrap()
        .bot(bot)
        .unwrap()
        .session_ids[0]
        .clone();
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: id.clone(),
                bot_id: bot.into(),
                chat_id: chat,
                title: Some("Fix CI".into()),
                task: "Fix the failing build".into(),
                project_id: "project".into(),
                workspace_id: id.clone(),
                workspace_instance_id: "instance".into(),
                workspace_name: "Main".into(),
                profile_id: "worker".into(),
                profile_name: "Worker".into(),
                agent_type: "codex".into(),
            },
            Utc::now(),
        )
        .await
        .unwrap();
    for event in events {
        store
            .advance_bot_assignment(&id, event, Utc::now())
            .await
            .unwrap();
    }
    id
}

fn started(session: &Session) -> Event {
    Event::Started {
        tab_id: session.tab_id.clone(),
        session_id: session.id.clone(),
        session_instance: session.instance_id(),
    }
}

fn reported() -> Event {
    Event::Reported {
        report: Some("All green".into()),
    }
}

pub(super) async fn tool(fixture: &mut Fixture, name: &str, arguments: Value) -> Result<Value, String> {
    let request = json!({"generation":fixture.generation,"capability":fixture.token,
        "tool":name,"arguments":arguments});
    fixture
        .actor
        .handle_management_mcp_request(2, "managementMcp.call", &request)
        .await
        .map_err(|error| error.to_string())
}

async fn state(fixture: &Fixture, id: &str) -> State {
    let store = &fixture.actor.runtime_store;
    store.bot_assignment(id).await.unwrap().unwrap().state
}

#[tokio::test]
async fn a_bot_reads_and_accepts_only_its_own_work() {
    let mut fixture = Fixture::new(true).await;
    let other = uuid::Uuid::new_v4().to_string();
    fixture
        .actor
        .runtime_store
        .edit_management_bots(None, |all| {
            all.bots.push(ManagementBot {
                id: other.clone(),
                name: "Other".into(),
                session_ids: vec![uuid::Uuid::new_v4().to_string()],
                ..Default::default()
            });
            Ok(())
        })
        .await
        .unwrap();
    let bot = fixture.bot.clone();
    let session = Session::driver_test_stub("worker", 80, 24);
    let own = work(&fixture, &bot, vec![started(&session), reported()]).await;
    let foreign = work(&fixture, &other, vec![started(&session), reported()]).await;

    let list = tool(&mut fixture, "alera.list_assignments", json!({}))
        .await
        .unwrap();
    assert_eq!(list["total"], 1);
    assert!(list["items"][0]["report"].is_null());
    let read = |id: &str| json!({"assignmentId":id});
    let item = tool(&mut fixture, "alera.get_assignment", read(&own))
        .await
        .unwrap();
    assert_eq!(item["assignment"]["report"], "All green");
    assert_eq!(item["assignment"]["taskSuccessVerified"], false);
    // It has read the report, so only the other Bot still has a notice.
    let wakes = fixture
        .actor
        .runtime_store
        .queued_bot_wakes()
        .await
        .unwrap();
    assert_eq!(wakes.len(), 1);
    assert_eq!(wakes[0].bot_id, other);

    let accept = |id: &str, text: &str| json!({"assignmentId":id,"evidence":text});
    assert!(tool(&mut fixture, "alera.get_assignment", read(&foreign))
        .await
        .is_err());
    let stolen = tool(
        &mut fixture,
        "alera.accept_assignment",
        accept(&foreign, "x"),
    )
    .await;
    assert!(stolen.is_err());
    assert!(
        tool(&mut fixture, "alera.accept_assignment", accept(&own, " "))
            .await
            .is_err()
    );
    assert_eq!(state(&fixture, &foreign).await, State::Reported);
    let keep = |id: &str| json!({"assignmentId":id,"reason":"The user pushes first"});
    let stolen = tool(&mut fixture, "alera.keep_assignment_open", keep(&foreign)).await;
    assert!(stolen.is_err());
    tool(&mut fixture, "alera.keep_assignment_open", keep(&own)).await.unwrap();
    let item = tool(&mut fixture, "alera.get_assignment", read(&own)).await.unwrap();
    assert_eq!(item["assignment"]["openReason"], "The user pushes first");
    assert_eq!(state(&fixture, &own).await, State::Reported);
    tool(
        &mut fixture,
        "alera.accept_assignment",
        accept(&own, "Ran the tests"),
    )
    .await
    .unwrap();
    let store = &fixture.actor.runtime_store;
    let accepted = store.bot_assignment(&own).await.unwrap().unwrap();
    assert_eq!(accepted.accepted_by, Some(BotAssignmentAccepter::Bot));
    // The apps get everything they show, but not the whole task each time.
    let shown = fixture.actor.bot_work(&bot).await.unwrap();
    assert_eq!(shown["assignments"][0]["report"], "All green");
    assert_eq!(shown["assignments"][0]["task"], "");
    assert!(!accepted.task.is_empty());
}

#[tokio::test]
async fn only_the_desktop_app_decides_about_work() {
    let mut fixture = Fixture::new(true).await;
    let (phone, _) = ClientHandle::test_channels();
    fixture
        .actor
        .clients
        .insert(3, super::actor_test_harness::mobile_client(phone, "phone"));
    let bot = fixture.bot.clone();
    let session = Session::driver_test_stub("worker", 80, 24);
    let id = work(&fixture, &bot, vec![started(&session)]).await;
    for (method, payload) in [
        ("botWork", json!({"botId":bot})),
        ("setBotWorkPaused", json!({"botId":bot,"paused":true})),
        (
            "acceptAssignment",
            json!({"assignmentId":id,"evidence":"ok"}),
        ),
        ("stopAssignment", json!({"assignmentId":id})),
    ] {
        let desktop = format!("managementAgent.{method}");
        for client in [2, 3] {
            let result = fixture
                .actor
                .handle_management_agent_request(client, &desktop, &payload)
                .await;
            assert!(result.is_err(), "{method} {client}");
        }
        // A phone that may control accepts a result and interrupts a worker.
        assert_eq!(
            super::management_mobile_requests::mobile_fields(method).is_some(),
            matches!(method, "acceptAssignment" | "stopAssignment"),
            "{method}"
        );
    }
    let mut call = async |method: &str, payload: Value| {
        fixture
            .actor
            .handle_management_agent_request(1, &format!("managementAgent.{method}"), &payload)
            .await
            .unwrap()
    };
    let paused = call("setBotWorkPaused", json!({"botId":bot,"paused":true})).await;
    assert_eq!(paused["dispatch"]["pausedReason"], "user");
    let resumed = call("setBotWorkPaused", json!({"botId":bot,"paused":false})).await;
    assert!(resumed["dispatch"]["pausedReason"].is_null());
    let stopped = call("stopAssignment", json!({"assignmentId":id})).await;
    assert_eq!(stopped["assignments"][0]["state"], "stopped");
    assert_eq!(stopped["waitingNotices"], json!([]));
}

#[tokio::test]
async fn a_new_host_keeps_running_workers_and_reports_the_others() {
    let mut fixture = Fixture::new(true).await;
    fixture
        .actor
        .runtime_store
        .edit_management_bots(None, |all| {
            // Six cases at once, and only two workers fit into one Bot.
            for _ in 0..5 {
                all.bots.push(ManagementBot {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: "Extra".into(),
                    session_ids: vec![uuid::Uuid::new_v4().to_string()],
                    ..Default::default()
                });
            }
            Ok(())
        })
        .await
        .unwrap();
    let bots = fixture
        .actor
        .runtime_store
        .management_bots()
        .await
        .unwrap()
        .bots;
    let mut recovered = Session::driver_test_stub("recovered", 80, 24);
    recovered.recovered = true;
    // Same Terminal, but a new process: the Agent resumed with nothing to do.
    let restarted = Session::driver_test_stub("restarted", 80, 24);
    let gone = Session::driver_test_stub("gone", 80, 24);
    let old = |session: &Session| Event::Started {
        tab_id: session.tab_id.clone(),
        session_id: session.id.clone(),
        session_instance: 1,
    };
    let kept = work(&fixture, &bots[0].id, vec![old(&recovered)]).await;
    let resumed = work(&fixture, &bots[1].id, vec![old(&restarted)]).await;
    let lost = work(&fixture, &bots[2].id, vec![old(&gone), Event::NeedsInput]).await;
    let starting = work(&fixture, &bots[3].id, vec![]).await;
    let done = work(&fixture, &bots[4].id, vec![old(&gone), reported()]).await;
    let sending = work(&fixture, &bots[5].id, vec![old(&gone), reported()]).await;
    let store = fixture.actor.runtime_store.clone();
    let wakes = store.queued_bot_wakes().await.unwrap();
    let wake = wakes
        .iter()
        .find(|wake| wake.assignment_id == sending)
        .unwrap();
    store
        .claim_bot_wakes(&[wake.id.clone()], "batch", Utc::now())
        .await
        .unwrap();
    let instance = recovered.instance_id();
    fixture.actor.sessions.insert("recovered".into(), recovered);
    fixture.actor.sessions.insert("restarted".into(), restarted);

    fixture.actor.recover_bot_work().await;
    assert!(fixture.actor.bot_wakes.enabled && fixture.actor.bot_wakes.keeps_host);
    let item = store.bot_assignment(&kept).await.unwrap().unwrap();
    assert_eq!(
        (item.state, item.session_instance),
        (State::Running, Some(instance))
    );
    assert_eq!(state(&fixture, &resumed).await, State::Lost);
    assert_eq!(state(&fixture, &lost).await, State::Lost);
    assert_eq!(state(&fixture, &starting).await, State::Uncertain);
    assert_eq!(state(&fixture, &done).await, State::Reported);
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert!(wakes.iter().all(|wake| wake.assignment_id != sending));
    assert!(wakes
        .iter()
        .any(|wake| wake.assignment_id == done && wake.cause == BotWakeCause::Reported));
}

#[tokio::test]
async fn long_report_keeps_full_text_for_paging_and_sends_summary_in_wake() {
    let mut fixture = Fixture::new(true).await;
    let bot = fixture.bot.clone();
    let session = Session::driver_test_stub("worker", 80, 24);
    let middle_marker = "UNIQUE_MIDDLE_DETAIL_7890";
    let body = format!(
        "Start section.\n{}\n{middle_marker}\n{}\nALERA_SUMMARY\n- Done: updated handler\n- Tests: cargo test passed\n- Unfinished: docs follow-up\n",
        "detail line A\n".repeat(250),
        "detail line B\n".repeat(250),
    );
    assert!(body.len() > 4096);
    let id = work(
        &fixture,
        &bot,
        vec![
            started(&session),
            Event::Reported {
                report: Some(body.clone()),
            },
        ],
    )
    .await;
    let store = fixture.actor.runtime_store.clone();
    let stored = store.bot_assignment(&id).await.unwrap().unwrap();
    assert!(stored.report_truncated);
    assert!(
        !stored.report.as_deref().unwrap().contains(middle_marker),
        "legacy 4 KB excerpt stays unchanged for older apps"
    );
    let full = store.assignment_full_report(&id).await.unwrap().unwrap();
    assert!(!full.truncated);
    assert!(full.report.contains(middle_marker));

    // Paging reads back the entire stored report including the omitted middle.
    let mut rebuilt = String::new();
    let mut offset = 0usize;
    loop {
        let res = tool(
            &mut fixture,
            "alera.get_assignment",
            json!({"assignmentId":id,"reportOffset":offset,"reportLimit":2000}),
        )
        .await
        .unwrap();
        let a = &res["assignment"];
        if offset == 0 {
            let summary = a["reportSummary"].as_str().unwrap();
            assert!(summary.contains("Unfinished: docs follow-up"));
        } else {
            assert!(a.get("reportSummary").is_none());
        }
        rebuilt.push_str(a["report"].as_str().unwrap());
        let page = &a["reportPage"];
        assert_eq!(page["fullReportSaved"], true);
        if let Some(next) = page["nextOffset"].as_u64() {
            offset = next as usize;
        } else {
            break;
        }
    }
    assert_eq!(rebuilt, body.trim());

    // Lead wake carries only the summary, not the full verbose body.
    let (wake_text, used) = super::bot_wake_message::compose(
        &[super::bot_wake_message::Update {
            assignment: stored,
            cause: BotWakeCause::Reported,
            detail: String::new(),
            continues: None,
            from_user: Vec::new(),
            project: "Project".into(),
            link: None,
            full_report: Some(full),
            risk_paths: Vec::new(),
        }],
        "",
    );
    assert_eq!(used, 1);
    assert!(wake_text.contains("Summary ("));
    assert!(wake_text.contains("Unfinished: docs follow-up"));
    assert!(!wake_text.contains(middle_marker));

    // A single page containing the full report does not repeat reportSummary.
    let single_page = tool(
        &mut fixture,
        "alera.get_assignment",
        json!({"assignmentId":id,"reportOffset":0,"reportLimit":16384}),
    )
    .await
    .unwrap();
    assert_eq!(single_page["assignment"]["reportPage"]["hasMore"], false);
    assert!(single_page["assignment"].get("reportSummary").is_none());
}

#[tokio::test]
async fn list_assignments_omits_ended_work_by_default_and_reports_counts() {
    let mut fixture = Fixture::new(true).await;
    let bot = fixture.bot.clone();
    let session = Session::driver_test_stub("worker", 80, 24);
    let _open = work(&fixture, &bot, vec![started(&session), reported()]).await;
    let _accepted = work(
        &fixture,
        &bot,
        vec![
            started(&session),
            reported(),
            Event::Accepted {
                by: BotAssignmentAccepter::Bot,
                evidence: "Checked".into(),
            },
        ],
    )
    .await;
    let _failed = work(
        &fixture,
        &bot,
        vec![Event::Failed {
            error: "Could not launch".into(),
        }],
    )
    .await;

    let default_list = tool(&mut fixture, "alera.list_assignments", json!({}))
        .await
        .unwrap();
    assert_eq!(default_list["total"], 3);
    assert_eq!(default_list["items"].as_array().unwrap().len(), 1);
    assert_eq!(default_list["includeCompleted"], false);
    assert_eq!(default_list["omittedCount"], 2);
    assert_eq!(default_list["omittedByState"]["accepted"], 1);
    assert_eq!(default_list["omittedByState"]["failed"], 1);
    assert!(default_list["note"].as_str().unwrap().contains("includeCompleted=true"));

    let all_list = tool(
        &mut fixture,
        "alera.list_assignments",
        json!({"includeCompleted":true}),
    )
    .await
    .unwrap();
    assert_eq!(all_list["total"], 3);
    assert_eq!(all_list["items"].as_array().unwrap().len(), 3);
    assert_eq!(all_list["omittedCount"], 0);
}
