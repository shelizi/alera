use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use crate::management_work_mcp::WorkRequest;
use alera_core::runtime::{BotAssignment, RoomDelivery};
use chrono::Utc;
use serde_json::{json, Value};

const NATIVE: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";

/// A followed Agent, because its assignment has an ID like a real one.
async fn followed() -> (Fixture, BotAssignment) {
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    sqlx::query("DELETE FROM botAssignments")
        .execute(store.pool())
        .await
        .unwrap();
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    let target = json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"});
    let agent = tool(&mut fixture, "alera.follow_agent", target)
        .await
        .unwrap();
    let id = agent["assignmentId"].as_str().unwrap();
    let item = store.bot_assignment(id).await.unwrap().unwrap();
    (fixture, item)
}

/// Stored without being typed, so it still waits.
async fn queue(fixture: &Fixture, item: &BotAssignment, text: &str) -> String {
    let store = &fixture.actor.runtime_store;
    let sent = store
        .post_bot_instruction("Scout", item, text, None, Utc::now())
        .await;
    sent.unwrap().id
}

fn texts(items: &Value) -> Vec<&str> {
    let items = items.as_array().unwrap();
    items
        .iter()
        .map(|item| item["text"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_bot_sees_moves_and_takes_back_what_still_waits() {
    let (mut fixture, item) = followed().await;
    let one = queue(&fixture, &item, "one").await;
    let two = queue(&fixture, &item, "two").await;
    let three = queue(&fixture, &item, "three").await;
    let list = tool(&mut fixture, "alera.list_sent_messages", json!({}))
        .await
        .unwrap();
    assert_eq!(texts(&list["items"]), ["one", "two", "three"]);
    assert_eq!(list["items"][0]["deliveryStatus"], "queued");

    let order = json!({"assignmentId":item.id,"messageIds":[three,one]});
    let moved = tool(&mut fixture, "alera.reorder_sent_messages", order.clone())
        .await
        .unwrap();
    assert_eq!(moved["changed"], true);
    let queued_ids: Vec<&str> = moved["queued"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["messageId"].as_str().unwrap())
        .collect();
    assert_eq!(queued_ids, [three.as_str(), two.as_str(), one.as_str()]);
    // Short texts stay intact when omission metadata would be longer.
    assert_eq!(moved["queued"][0]["text"], "three");
    assert!(moved["queued"][0].get("textOmitted").is_none());

    let gone = tool(
        &mut fixture,
        "alera.cancel_sent_message",
        json!({"messageId":two}),
    )
    .await
    .unwrap();
    assert_eq!(
        (&gone["cancelled"], &gone["deliveryStatus"]),
        (&json!(true), &json!("cancelled"))
    );
    assert_eq!(gone["text"], "two");
    assert!(gone.get("textOmitted").is_none());
    let store = fixture.actor.runtime_store.clone();
    store
        .move_room_message(
            &three,
            RoomDelivery::Queued,
            RoomDelivery::Failed,
            Some("It closed."),
        )
        .await
        .unwrap();
    let late = tool(
        &mut fixture,
        "alera.cancel_sent_message",
        json!({"messageId":three}),
    )
    .await
    .unwrap();
    assert_eq!(
        (&late["cancelled"], &late["reason"]),
        (&json!(false), &json!("It closed."))
    );
    let same = tool(&mut fixture, "alera.reorder_sent_messages", order)
        .await
        .unwrap();
    assert_eq!(same["changed"], false);

    // The tool for Agent messages knows the ID too, without a workspace.
    let request =
        json!({"generation":fixture.generation,"capability":fixture.token,"messageId":three});
    let status = fixture
        .actor
        .handle_mcp_agent_request(2, "agentControl.messageStatus", &request)
        .await
        .unwrap();
    assert_eq!(
        (&status["deliveryStatus"], &status["reason"]),
        (&json!("failed"), &json!("It closed."))
    );
    assert_eq!(status["text"], "three");
    assert!(status.get("textOmitted").is_none());
    assert_eq!(status["completionConfirmed"], false);

    // Nothing of another Bot is shown or changed.
    let mut other = item.clone();
    other.bot_id = "other".into();
    let foreign = queue(&fixture, &other, "foreign").await;
    let foreign = json!({"messageId":foreign});
    assert!(tool(&mut fixture, "alera.cancel_sent_message", foreign)
        .await
        .is_err());
    let list = tool(&mut fixture, "alera.list_sent_messages", json!({}))
        .await
        .unwrap();
    assert!(!texts(&list["items"]).contains(&"foreign"));
}

#[tokio::test]
async fn an_assignment_shows_each_requirement_and_who_checked_it() {
    let (mut fixture, item) = followed().await;
    let second = queue(&fixture, &item, "Add a test").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "All done").await;
    let read = json!({"assignmentId":item.id});
    let seen = tool(&mut fixture, "alera.get_assignment", read.clone())
        .await
        .unwrap();
    let all = &seen["assignment"]["requirements"];
    assert_eq!(texts(all), [item.task.as_str(), "Add a test"]);
    assert_eq!(
        (&all[0]["state"], &all[1]["state"]),
        (&json!("notStarted"), &json!("notStarted"))
    );
    assert_eq!(all[1]["messageId"], second);

    let done =
        json!({"assignmentId":item.id,"requirementId":second,"state":"done","note":"Ran it"});
    tool(&mut fixture, "alera.set_requirement_state", done)
        .await
        .unwrap();
    let list = tool(&mut fixture, "alera.list_assignments", json!({}))
        .await
        .unwrap();
    let progress = &list["items"][0]["progress"];
    assert_eq!(
        (&progress["total"], &progress["done"]),
        (&json!(2), &json!(1))
    );
    let wrong = json!({"assignmentId":item.id,"requirementId":NATIVE,"state":"done"});
    assert!(tool(&mut fixture, "alera.set_requirement_state", wrong)
        .await
        .is_err());

    // Long sent messages and requirements are previewed by default and
    // retrievable in full on demand.
    let long_req = "Long requirement detail. ".repeat(12);
    let long_id = queue(&fixture, &item, &long_req).await;
    let preview_list = tool(&mut fixture, "alera.list_sent_messages", json!({}))
        .await
        .unwrap();
    let long_entry = preview_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["messageId"] == long_id)
        .unwrap();
    assert_eq!(long_entry["textTruncated"], true);
    assert_eq!(long_entry["readWith"], "alera.read_room_message");
    assert_eq!(long_entry["text"].as_str().unwrap().chars().count(), 80);

    let cancelled_long = tool(
        &mut fixture,
        "alera.cancel_sent_message",
        json!({"messageId":long_id}),
    )
    .await
    .unwrap();
    assert!(cancelled_long.get("text").is_none());
    assert_eq!(cancelled_long["textOmitted"], true);
    assert_eq!(cancelled_long["textChars"], long_req.chars().count());

    let full_list = tool(
        &mut fixture,
        "alera.list_sent_messages",
        json!({"includeText":true}),
    )
    .await
    .unwrap();
    let full_entry = full_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["messageId"] == long_id)
        .unwrap();
    assert_eq!(full_entry["text"].as_str().unwrap(), long_req);

    let preview_assignment = tool(&mut fixture, "alera.get_assignment", read.clone())
        .await
        .unwrap();
    let req_preview = preview_assignment["assignment"]["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["messageId"] == long_id)
        .unwrap();
    assert_eq!(req_preview["textTruncated"], true);
    assert_eq!(req_preview["text"].as_str().unwrap().chars().count(), 120);

    let full_assignment = tool(
        &mut fixture,
        "alera.get_assignment",
        json!({"assignmentId":item.id,"includeFullRequirements":true}),
    )
    .await
    .unwrap();
    let req_full = full_assignment["assignment"]["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["messageId"] == long_id)
        .unwrap();
    assert_eq!(req_full["text"].as_str().unwrap(), long_req);
}

async fn look(fixture: &Fixture, request: WorkRequest) -> Value {
    let task = fixture
        .actor
        .management_lookup(&fixture.generation, request)
        .await;
    task.unwrap()().unwrap()
}

#[tokio::test]
async fn changes_and_health_say_only_what_is_known() {
    let (mut fixture, item) = followed().await;
    let changes = || WorkRequest::Changes {
        assignment_id: item.id.clone(),
    };
    let plain = look(&fixture, changes()).await;
    assert_eq!(
        (&plain["repository"], &plain["deployment"]),
        (&json!(false), &json!("unknown"))
    );

    let folder = fixture.dir.path().join("project");
    git2::Repository::init(&folder).unwrap();
    std::fs::write(folder.join("new.txt"), "new").unwrap();
    hook(&mut fixture, "claude", NATIVE, "Stop", "12 tests pass").await;
    let found = look(&fixture, changes()).await;
    assert_eq!(found["git"]["uncommittedFiles"][0]["path"], "new.txt");
    assert_eq!(
        (&found["committed"], &found["pushState"]),
        (&json!(false), &json!("noCommits"))
    );
    assert_eq!(
        (&found["workerReport"], &found["tests"]["verified"]),
        (&json!("12 tests pass"), &json!(false))
    );
    let foreign = WorkRequest::Changes {
        assignment_id: NATIVE.into(),
    };
    assert!(fixture
        .actor
        .management_lookup(&fixture.generation, foreign)
        .await
        .is_err());

    let client = fixture.actor.clients.get_mut(&1).unwrap();
    client.app_version = Some("Classic 1.2.0".into());
    let health = look(&fixture, WorkRequest::Health).await;
    assert_eq!(
        health["connectedApps"],
        json!([{"kind":"desktop","version":"Classic 1.2.0"}])
    );
    assert_eq!(health["terminals"]["agents"]["done"], 1);
    assert_eq!(health["relay"]["state"], "disabled");
    assert!(health["host"]["uptimeSeconds"].is_i64() || health["host"]["uptimeSeconds"].is_u64());
}

#[tokio::test]
async fn only_the_lead_is_told_how_to_read_a_large_change() {
    let (fixture, item) = followed().await;
    let store = &fixture.actor.runtime_store;
    let check = || WorkRequest::CheckAssignment {
        assignment_id: item.id.clone(),
        target_branch: None,
    };
    // Nobody can tell how large a change without Git is.
    assert_eq!(look(&fixture, check()).await["howToRead"], Value::Null);
    store.set_room_lead(Some(&item.bot_id)).await.unwrap();
    let told = look(&fixture, check()).await;
    let told = told["howToRead"].as_str().unwrap();
    // This conversation runs in Codex.
    assert!(told.contains("fork_turns \"all\"") && !told.contains("subagent_type"));

    let folder = fixture.dir.path().join("project");
    git2::Repository::init(&folder).unwrap();
    std::fs::write(folder.join("new.txt"), "new\n").unwrap();
    let small = look(&fixture, check()).await;
    assert_eq!(small["repository"], true);
    assert_eq!(small["howToRead"], Value::Null);
}

#[tokio::test]
async fn acceptance_check_returns_one_page_of_git_risk_and_transcript_facts() {
    let (fixture, item) = followed().await;
    let folder = fixture.dir.path().join("project");
    let repo = git2::Repository::init(&folder).unwrap();
    std::fs::write(folder.join("lib.rs"), "pub fn a() {}\n").unwrap();
    std::fs::write(folder.join(".env.local"), "DUMMY=1\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("lib.rs")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Worker", "worker@example.com").unwrap();
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    repo.branch("main", &repo.find_commit(oid).unwrap(), true)
        .unwrap();

    // Update assignment with a non-git transcript unavailable check first.
    let check = WorkRequest::CheckAssignment {
        assignment_id: item.id.clone(),
        target_branch: Some("main".into()),
    };
    let page = look(&fixture, check).await;
    assert_eq!(page["kind"], "assignmentCheck");
    assert_eq!(page["repository"], true);
    assert_eq!(page["targetBranch"], "main");
    assert_eq!(page["targetConflict"]["status"], "sameCommit");
    assert_eq!(page["riskSummary"]["secret"], 1);
    assert_eq!(page["tests"]["verified"], false);
    assert_eq!(page["tests"]["source"], "unavailable");

    // Foreign assignment ID is rejected.
    let foreign = WorkRequest::CheckAssignment {
        assignment_id: NATIVE.into(),
        target_branch: None,
    };
    assert!(fixture
        .actor
        .management_lookup(&fixture.generation, foreign)
        .await
        .is_err());

    // Direct call to build_acceptance_check with a verified Claude transcript extracts raw test output.
    let store = fixture.actor.runtime_store.clone();
    let workspace = store
        .find_workspace(&item.workspace_id)
        .await
        .unwrap()
        .unwrap();
    let claude_root = fixture.dir.path().join(".claude/projects");
    let proj_dir = claude_root.join("-project");
    std::fs::create_dir_all(&proj_dir).unwrap();
    let transcript = proj_dir.join(format!("{NATIVE}.jsonl"));
    let ts_now = (Utc::now() + chrono::Duration::seconds(5)).to_rfc3339();
    let lines = [
        json!({"type":"user","sessionId":NATIVE,"cwd":folder,"timestamp":ts_now,"message":{"role":"user","content":"Check"}}),
        json!({"type":"assistant","sessionId":NATIVE,"timestamp":ts_now,"message":{"role":"assistant","content":[{"type":"tool_use","id":"tu1","name":"Bash","input":{"command":"cargo test -p alera-core"}}]}}),
        json!({"type":"user","sessionId":NATIVE,"timestamp":ts_now,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu1","is_error":true,"content":"test result: FAILED. 0 passed; 1 failed"}]}}),
    ];
    std::fs::write(
        &transcript,
        lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    let roots = vec![crate::agent_session_history_scan::ProviderHistoryRoot {
        provider: "claude",
        account_id: "default".into(),
        path: claude_root,
    }];
    let with_tests = super::super::acceptance_check_lookup::build_acceptance_check(
        &item,
        Some(workspace),
        Some(NATIVE.into()),
        roots,
        Some("main".into()),
    );
    assert_eq!(with_tests["tests"]["source"], "nativeTranscript");
    assert_eq!(with_tests["tests"]["verified"], false);
    assert_eq!(with_tests["tests"]["runs"][0]["isError"], true);
    assert!(with_tests["tests"]["runs"][0]["output"]
        .as_str()
        .unwrap()
        .contains("FAILED. 0 passed; 1 failed"));
}
