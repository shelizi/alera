use super::super::bot_dispatch_order::QuotaExhaustedLookup;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{add_phone, call, from_phone, let_phone, room};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::session::Session;
use alera_core::runtime::{AgentProfile, AgentProfileLaunchMode, ManagementMobileAccess};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

struct FakeQuotaLookup(HashMap<String, String>);

impl QuotaExhaustedLookup for FakeQuotaLookup {
    fn exhausted_reason(&self, agent_type: &str) -> Option<String> {
        self.0.get(agent_type).cloned()
    }
}

fn fake_profile(id: &str, name: &str, agent_type: &str) -> AgentProfile {
    let now = chrono::Utc::now();
    serde_json::from_value(json!({
        "id": id,
        "name": name,
        "agentType": agent_type,
        "command": "echo",
        "launchMode": "managed",
        "managedConfig": {},
        "createdAt": now,
        "updatedAt": now
    }))
    .unwrap()
}

fn stub_session(id: &str, workspace_id: &str) -> Session {
    let mut session = Session::driver_test_stub(id, 80, 24);
    session.workspace_id = workspace_id.into();
    session
}

async fn propose_raw(fixture: &mut Fixture, arguments: Value) -> Result<Value, String> {
    let request = json!({
        "generation": fixture.generation,
        "capability": fixture.token,
        "tool": "alera.propose_worker",
        "arguments": arguments,
    });
    fixture
        .actor
        .handle_management_mcp_request(2, "managementMcp.call", &request)
        .await
        .map_err(|error| error.to_string())
}

async fn mcp_call(fixture: &mut Fixture, tool: &str, arguments: Value) -> Result<Value, String> {
    let request = json!({
        "generation": fixture.generation,
        "capability": fixture.token,
        "tool": tool,
        "arguments": arguments,
    });
    fixture
        .actor
        .handle_management_mcp_request(2, "managementMcp.call", &request)
        .await
        .map_err(|error| error.to_string())
}

#[tokio::test]
async fn omitting_profile_id_fails_when_dispatch_order_is_empty() {
    let mut fixture = Fixture::new(false).await;
    let error = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap_err();
    assert!(error.contains("agents.dispatchOrder"), "{error}");
    assert!(error.contains("profileId"), "{error}");
}

#[tokio::test]
async fn omitting_profile_id_picks_first_available_and_records_skip_reasons() {
    let mut fixture = Fixture::new(false).await;
    let profiles = HashMap::from([
        ("agy".to_owned(), fake_profile("p-agy", "Agy", "agy")),
        (
            "codex".to_owned(),
            fake_profile("p-codex", "Codex", "codex"),
        ),
        (
            "claude".to_owned(),
            fake_profile("p-claude", "Claude", "claude"),
        ),
    ]);
    fixture.actor.rooms.dispatch_profile_lookup =
        Some(Arc::new(move |agent| profiles.get(agent).cloned()));
    fixture.actor.rooms.quota_lookup = Some(Arc::new(FakeQuotaLookup(HashMap::from([(
        "agy".to_owned(),
        "monthly quota exhausted".to_owned(),
    )]))));
    fixture.actor.sessions.insert(
        "stuck-codex".into(),
        stub_session("stuck-codex", "workspace"),
    );
    fixture
        .actor
        .agent_presence
        .update("stuck-codex", "codex".into(), AgentPresenceState::Waiting);
    fixture
        .actor
        .runtime_store
        .set_bot_dispatch_order(
            serde_json::from_value(json!([
                {"agent": "devin"},
                {"agent": "agy"},
                {"agent": "codex"},
                {"agent": "claude", "model": "sonnet", "effort": "high"}
            ]))
            .unwrap(),
        )
        .await
        .unwrap();

    let proposal = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI", "effort": "max"}),
    )
    .await
    .unwrap();
    assert_eq!(proposal["status"], "pendingApproval", "{proposal}");
    assert_eq!(proposal["action"]["target"]["profileId"], "p-claude");
    assert_eq!(proposal["action"]["target"]["model"], "sonnet");
    assert_eq!(proposal["action"]["target"]["effort"], "max");
    assert_eq!(
        proposal["dispatchSelection"],
        json!({
            "fromOrder": true,
            "mode": "auto",
            "reason": "first available in list order (quota unknown)",
            "selected": {
                "agent": "claude",
                "profileId": "p-claude",
                "profileName": "Claude",
                "model": "sonnet",
                "effort": "max"
            },
            "skipped": [
                {"agent": "devin", "reason": "not installed"},
                {"agent": "agy", "reason": "monthly quota exhausted"},
                {"agent": "codex", "reason": "waiting for confirmation"}
            ]
        })
    );
}

#[tokio::test]
async fn explicit_profile_id_is_honored_without_auto_swapping() {
    let mut fixture = Fixture::new(false).await;
    fixture.actor.rooms.quota_lookup = Some(Arc::new(FakeQuotaLookup(HashMap::from([(
        "codex".to_owned(),
        "quota exhausted".to_owned(),
    )]))));
    fixture.actor.sessions.insert(
        "stuck-codex".into(),
        stub_session("stuck-codex", "workspace"),
    );
    fixture
        .actor
        .agent_presence
        .update("stuck-codex", "codex".into(), AgentPresenceState::Blocked);
    fixture
        .actor
        .runtime_store
        .set_bot_dispatch_order(
            serde_json::from_value(json!([
                {"agent": "claude"}
            ]))
            .unwrap(),
        )
        .await
        .unwrap();

    let proposal = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "profileId": "worker", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(proposal["action"]["target"]["profileId"], "worker");
    assert_eq!(proposal["action"]["target"]["provider"], "codex");
    assert!(proposal.get("dispatchSelection").is_none());
}

#[tokio::test]
async fn an_order_model_uses_the_installed_agent_if_its_saved_profile_is_fixed() {
    let mut fixture = Fixture::new(false).await;
    let mut fixed = fake_profile("p-codex-fixed", "Codex fixed instructions", "codex");
    fixed.launch_mode = AgentProfileLaunchMode::Command;
    let installed = fake_profile("installed:codex", "Codex CLI", "codex");
    let profiles = HashMap::from([
        ("codex".to_owned(), fixed),
        ("installed:codex".to_owned(), installed),
    ]);
    fixture.actor.rooms.dispatch_profile_lookup =
        Some(Arc::new(move |agent| profiles.get(agent).cloned()));
    fixture
        .actor
        .runtime_store
        .set_bot_dispatch_order(
            serde_json::from_value(json!([
                {"agent":"codex","model":"gpt-5.5-mini","effort":"medium"}
            ]))
            .unwrap(),
        )
        .await
        .unwrap();

    let proposal = propose_raw(
        &mut fixture,
        json!({"workspaceId":"workspace","text":"Fix CI"}),
    )
    .await
    .unwrap();

    assert_eq!(proposal["action"]["target"]["profileId"], "installed:codex");
    assert_eq!(proposal["action"]["target"]["model"], "gpt-5.5-mini");
    assert_eq!(proposal["action"]["target"]["effort"], "medium");
    assert_eq!(proposal["dispatchSelection"]["selected"]["agent"], "codex");
    assert_eq!(
        proposal["dispatchSelection"]["selected"]["profileId"],
        "installed:codex"
    );
}

#[tokio::test]
async fn an_explicit_fixed_profile_keeps_its_model_rejection() {
    let mut fixture = Fixture::new(false).await;
    let mut fixed = fake_profile("fixed-codex", "Codex fixed instructions", "codex");
    fixed.launch_mode = AgentProfileLaunchMode::Command;
    fixture
        .actor
        .runtime_store
        .upsert_agent_profile(fixed, None)
        .await
        .unwrap();

    let error = propose_raw(
        &mut fixture,
        json!({
            "workspaceId":"workspace",
            "profileId":"fixed-codex",
            "model":"gpt-5.5-mini",
            "text":"Fix CI"
        }),
    )
    .await
    .unwrap_err();

    assert!(error.contains("fixed command"), "{error}");
    assert!(!error.contains("installed:codex"), "{error}");
}

#[tokio::test]
async fn all_candidates_unavailable_fails_and_lists_every_reason() {
    let mut fixture = Fixture::new(false).await;
    let profiles = HashMap::from([
        ("agy".to_owned(), fake_profile("p-agy", "Agy", "agy")),
        (
            "codex".to_owned(),
            fake_profile("p-codex", "Codex", "codex"),
        ),
    ]);
    fixture.actor.rooms.dispatch_profile_lookup =
        Some(Arc::new(move |agent| profiles.get(agent).cloned()));
    fixture.actor.rooms.quota_lookup = Some(Arc::new(FakeQuotaLookup(HashMap::from([(
        "agy".to_owned(),
        "quota exhausted".to_owned(),
    )]))));
    fixture.actor.sessions.insert(
        "stuck-codex".into(),
        stub_session("stuck-codex", "workspace"),
    );
    fixture
        .actor
        .agent_presence
        .update("stuck-codex", "codex".into(), AgentPresenceState::Waiting);
    fixture
        .actor
        .runtime_store
        .set_bot_dispatch_order(
            serde_json::from_value(json!([
                {"agent": "devin"},
                {"agent": "agy"},
                {"agent": "codex"}
            ]))
            .unwrap(),
        )
        .await
        .unwrap();

    let error = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap_err();
    assert!(error.contains("devin: not installed"), "{error}");
    assert!(error.contains("agy: quota exhausted"), "{error}");
    assert!(error.contains("codex: waiting for confirmation"), "{error}");
    assert!(fixture
        .actor
        .runtime_store
        .bot_assignments(&fixture.bot)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn lead_reads_and_proposes_dispatch_order_via_settings_tools() {
    let mut fixture = Fixture::new(true).await;
    let listed = mcp_call(
        &mut fixture,
        "alera.list_settings",
        json!({"query": "dispatch"}),
    )
    .await
    .unwrap();
    assert_eq!(listed["items"][0]["path"], "agents.dispatchOrder");

    let initial = mcp_call(
        &mut fixture,
        "alera.get_setting",
        json!({"path": "agents.dispatchOrder"}),
    )
    .await
    .unwrap();
    assert_eq!(initial["value"], json!([]));

    let desired = json!([
        {"agent": "claude", "model": "sonnet"},
        {"agent": "codex", "effort": "high"}
    ]);
    let proposed = mcp_call(
        &mut fixture,
        "alera.propose_settings",
        json!({"changes": [{"path": "agents.dispatchOrder", "value": desired}]}),
    )
    .await
    .unwrap();
    assert_eq!(proposed["status"], "applied", "{proposed}");

    let updated = mcp_call(
        &mut fixture,
        "alera.get_setting",
        json!({"path": "agents.dispatchOrder"}),
    )
    .await
    .unwrap();
    assert_eq!(updated["value"], desired);
}

#[tokio::test]
async fn room_rpc_saves_broadcasts_and_gates_phone_access() {
    let mut fixture = room().await;
    let order = json!([{"agent": "claude", "model": "sonnet"}, {"agent": "codex"}]);
    let saved = call(&mut fixture, "setBotDispatchOrder", json!({"order": order}))
        .await
        .unwrap();
    assert_eq!(saved["saved"], true);
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["dispatchOrder"], order);
    assert!(rooms["room"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item == "dispatchOrder"));
    assert!(call(
        &mut fixture,
        "setBotDispatchOrder",
        json!({"order": [{"agent": "claude"}, {"agent": "claude"}]})
    )
    .await
    .is_err());

    add_phone(&mut fixture).await;
    for (access, allowed) in [
        (ManagementMobileAccess::Disabled, false),
        (ManagementMobileAccess::ReadOnly, false),
        (ManagementMobileAccess::Control, true),
        (ManagementMobileAccess::Review, true),
    ] {
        let_phone(&fixture, access).await;
        let result = from_phone(&mut fixture, "setBotDispatchOrder", json!({"order": []})).await;
        assert_eq!(result.is_ok(), allowed, "{access:?} {result:?}");
    }
}

#[tokio::test]
async fn cached_quota_verdict_skips_only_fresh_confirmed_exhaustion() {
    use super::super::host_service_agent_quota::AGENT_QUOTA_CACHE_TTL;
    use std::time::{Duration, Instant};

    let mut fixture = Fixture::new(false).await;
    let profiles = HashMap::from([
        (
            "codex".to_owned(),
            fake_profile("p-codex", "Codex", "codex"),
        ),
        ("agy".to_owned(), fake_profile("p-agy", "Agy", "agy")),
        (
            "claude".to_owned(),
            fake_profile("p-claude", "Claude", "claude"),
        ),
    ]);
    fixture.actor.rooms.dispatch_profile_lookup =
        Some(Arc::new(move |agent| profiles.get(agent).cloned()));
    fixture
        .actor
        .runtime_store
        .set_bot_dispatch_order(
            serde_json::from_value(json!([
                {"agent": "codex"},
                {"agent": "agy"},
                {"agent": "claude"}
            ]))
            .unwrap(),
        )
        .await
        .unwrap();

    // Unread cache is Unknown, so the first entry stays available.
    let unread = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(unread["action"]["target"]["profileId"], "p-codex");

    // Fresh snapshot: codex blocking window is 100% exhausted; agy has only
    // model-specific buckets exhausted (Unknown); claude has room.
    let now_ms = chrono::Utc::now().timestamp_millis();
    let reset_ms = now_ms + 3_600_000;
    let fresh_snapshot = json!({
        "snapshots": [
            {
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now_ms,
                "windows": [{"label": "Session", "usedPercent": 100.0, "resetsAt": reset_ms}]
            },
            {
                "provider": "agy",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now_ms,
                "buckets": [{"label": "Gemini", "usedPercent": 100.0, "resetsAt": reset_ms}]
            },
            {
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now_ms,
                "windows": [{"label": "Session", "usedPercent": 10.0, "resetsAt": reset_ms}]
            }
        ]
    });
    fixture.actor.agent_quota_cache = Some((Instant::now(), 0, fresh_snapshot.clone()));
    let chosen = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(chosen["action"]["target"]["profileId"], "p-agy");
    let skipped = chosen["dispatchSelection"]["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0]["agent"], "codex");
    assert!(
        skipped[0]["reason"]
            .as_str()
            .unwrap()
            .contains("quota exhausted"),
        "{skipped:?}"
    );

    // Explicit profileId is still honored even when codex is freshly exhausted.
    let explicit = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "profileId": "worker", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(explicit["action"]["target"]["profileId"], "worker");

    // Stale cache is Unknown, so codex is not skipped.
    fixture.actor.agent_quota_cache = Some((
        Instant::now() - AGENT_QUOTA_CACHE_TTL - Duration::from_secs(5),
        0,
        fresh_snapshot,
    ));
    let stale = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(stale["action"]["target"]["profileId"], "p-codex");

    // Extra usage remaining after plan exhaustion is Unknown (not skipped).
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        json!({
            "snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now_ms,
                "windows": [{"label": "Session", "usedPercent": 100.0, "resetsAt": reset_ms}],
                "amounts": [{"label": "Credits", "remainingAmount": 5.0}]
            }]
        }),
    ));
    let extra = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(extra["action"]["target"]["profileId"], "p-codex");

    // One available account keeps a multi-account agent usable.
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        json!({
            "snapshots": [
                {
                    "provider": "codex",
                    "accountId": "one",
                    "status": "ok",
                    "updatedAt": now_ms,
                    "windows": [{"label": "Session", "usedPercent": 100.0, "resetsAt": reset_ms}]
                },
                {
                    "provider": "codex",
                    "accountId": "two",
                    "status": "ok",
                    "updatedAt": now_ms,
                    "windows": [{"label": "Session", "usedPercent": 40.0, "resetsAt": reset_ms}]
                }
            ]
        }),
    ));
    let multi = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(multi["action"]["target"]["profileId"], "p-codex");
}

#[tokio::test]
async fn restrictive_order_checks_the_explicit_agent_model_and_work_type() {
    let mut fixture = Fixture::new(false).await;
    let store = &fixture.actor.runtime_store;
    store
        .set_bot_dispatch_order(
            serde_json::from_value(json!([
                {"agent":"codex","model":"gpt-5.2","excludedWorkTypes":["refactor"]},
                {"agent":"claude","model":"sonnet"}
            ]))
            .unwrap(),
        )
        .await
        .unwrap();
    let mut request = json!({"workspaceId":"workspace","profileId":"worker","text":"Fix CI"});
    assert!(propose_raw(&mut fixture, request.clone()).await.is_ok());
    fixture
        .actor
        .runtime_store
        .set_metadata("agents.restrictDispatch", "1")
        .await
        .unwrap();
    let error = mcp_call(
        &mut fixture,
        "alera.propose_settings",
        json!({
            "changes":[{"path":"agents.dispatchOrder","value":[{"agent":"codex"}]}]
        }),
    )
    .await
    .unwrap_err();
    assert!(error.contains("Lead Settings"), "{error}");
    let error = propose_raw(&mut fixture, request.clone())
        .await
        .unwrap_err();
    assert!(error.contains("requires workType"), "{error}");
    request["workType"] = json!("REFACTOR");
    let error = propose_raw(&mut fixture, request.clone())
        .await
        .unwrap_err();
    assert!(
        error.contains("claude") && !error.contains("codex"),
        "{error}"
    );
    request["workType"] = json!("bugfix");
    request["model"] = json!("unlisted-model");
    assert!(propose_raw(&mut fixture, request)
        .await
        .unwrap_err()
        .contains("refused"));
}

#[tokio::test]
async fn quota_pacing_reorders_dispatch_honors_toggle_and_never_blocks_sole_over_target_agent() {
    let mut fixture = Fixture::new(false).await;
    let profiles = HashMap::from([
        (
            "codex".to_owned(),
            fake_profile("p-codex", "Codex", "codex"),
        ),
        (
            "claude".to_owned(),
            fake_profile("p-claude", "Claude", "claude"),
        ),
    ]);
    fixture.actor.rooms.dispatch_profile_lookup =
        Some(Arc::new(move |agent| profiles.get(agent).cloned()));
    fixture
        .actor
        .runtime_store
        .set_bot_dispatch_order(
            serde_json::from_value(json!([{"agent": "codex"}, {"agent": "claude"}])).unwrap(),
        )
        .await
        .unwrap();

    let now = chrono::Utc::now().timestamp_millis();
    let hour = 3_600_000;
    let codex_reset = now + 96 * hour;
    let claude_reset = now + 36 * hour;
    let snapshot = |at: i64, codex_used: f64, claude_used: f64| {
        json!({"snapshots": [
            {
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": at,
                "windows": [{"label": "Weekly", "usedPercent": codex_used, "resetsAt": codex_reset}]
            },
            {
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": at,
                "windows": [{"label": "Weekly", "usedPercent": claude_used, "resetsAt": claude_reset}]
            }
        ]})
    };
    let day_start = {
        use chrono::TimeZone;
        let date = chrono::DateTime::from_timestamp_millis(now)
            .unwrap()
            .with_timezone(&chrono::Local)
            .date_naive();
        chrono::Local
            .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
            .earliest()
            .unwrap()
            .timestamp_millis()
    };
    let baseline = day_start - 10 * 60_000;
    // Codex starts at 10% and reaches 40% today (30% used today > ~22% daily
    // target) while staying just behind weekly pace so reason reports today's
    // target rather than weekly ahead percentage.
    fixture.actor.note_quota_pace(&snapshot(baseline, 10.0, 60.0));
    fixture.actor.agent_quota_cache =
        Some((std::time::Instant::now(), 0, snapshot(now, 40.0, 62.0)));

    // Default Auto mode: behind-pace, soon-resetting Claude beats over-target Codex.
    let paced = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(paced["action"]["target"]["profileId"], "p-claude");
    assert_eq!(paced["dispatchSelection"]["mode"], "auto");
    assert!(paced["dispatchSelection"]["reason"]
        .as_str()
        .unwrap()
        .contains("behind"));
    assert!(paced["dispatchSelection"]["quotaStatus"]
        .as_str()
        .unwrap()
        .contains("claude:"));
    let preview = fixture.actor.dispatch_order_preview().await.unwrap();
    assert_eq!(preview[0]["agent"], "claude");
    assert_eq!(preview[0]["reasonKind"], "behindSoonReset");
    assert_eq!(preview[1]["agent"], "codex");

    // Switching to Manual mode preserves the saved list and strictly follows it
    // while still showing quotaStatus.
    let switched = fixture
        .actor
        .set_bot_dispatch_order(&json!({"mode": "manual"}))
        .await
        .unwrap();
    assert_eq!(switched["mode"], "manual");
    assert_eq!(switched["order"].as_array().unwrap().len(), 2);
    assert_eq!(switched["order"][0]["agent"], "codex");
    assert_eq!(switched["order"][1]["agent"], "claude");
    let unpaced = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(unpaced["action"]["target"]["profileId"], "p-codex");
    assert_eq!(unpaced["dispatchSelection"]["mode"], "manual");
    assert_eq!(
        unpaced["dispatchSelection"]["reason"],
        "first available in manual list order"
    );
    assert!(unpaced["dispatchSelection"]["quotaStatus"]
        .as_str()
        .unwrap()
        .contains("codex:"));

    // Switching back to Auto when only an over-target Agent is in the order
    // still dispatches it and records how far over today's target it is.
    fixture
        .actor
        .set_bot_dispatch_order(&json!({"mode": "auto"}))
        .await
        .unwrap();
    fixture
        .actor
        .runtime_store
        .set_bot_dispatch_order(serde_json::from_value(json!([{"agent": "codex"}])).unwrap())
        .await
        .unwrap();
    let fallback = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(fallback["action"]["target"]["profileId"], "p-codex");
    assert_eq!(fallback["dispatchSelection"]["mode"], "auto");
    assert!(fallback["dispatchSelection"]["reason"]
        .as_str()
        .unwrap()
        .contains("over today's target"));
    assert!(fallback["dispatchSelection"]["quotaPacingNote"]
        .as_str()
        .unwrap()
        .contains("over today's target"));
}

#[tokio::test]
async fn naming_an_agent_allows_a_model_the_list_does_not_have() {
    use super::super::room_delivery_tests::post;
    let mut fixture = room().await;
    let store = fixture.actor.runtime_store.clone();
    store
        .set_bot_dispatch_order(
            serde_json::from_value(json!([{"agent":"claude","model":"sonnet"}])).unwrap(),
        )
        .await
        .unwrap();
    store
        .set_metadata("agents.restrictDispatch", "1")
        .await
        .unwrap();
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let asked = post(&mut fixture, "Use claude with opus", bot)
        .await
        .unwrap();
    let chat = fixture.chat.clone();
    let mut choice = crate::management_actions::WorkerChoice {
        model: Some("opus".into()),
        effort: None,
    };
    let mut request = crate::management_actions::DispatchRequest::default();
    let refused = fixture
        .actor
        .enforce_dispatch(Some(&chat), "claude", &mut choice, &request)
        .await;
    assert!(refused.is_err());
    request.user_message_id = asked["id"].as_str().map(str::to_owned);
    let allowed = fixture
        .actor
        .enforce_dispatch(Some(&chat), "claude", &mut choice, &request)
        .await
        .unwrap();
    assert_eq!(allowed, request.user_message_id);
}

#[tokio::test]
async fn multi_account_agent_keeps_list_order_and_mode_read_error_falls_back_to_manual() {
    let mut fixture = Fixture::new(false).await;
    let profiles = HashMap::from([
        (
            "codex".to_owned(),
            fake_profile("p-codex", "Codex", "codex"),
        ),
        (
            "claude".to_owned(),
            fake_profile("p-claude", "Claude", "claude"),
        ),
    ]);
    fixture.actor.rooms.dispatch_profile_lookup =
        Some(Arc::new(move |agent| profiles.get(agent).cloned()));
    fixture
        .actor
        .runtime_store
        .set_bot_dispatch_order(
            serde_json::from_value(json!([{"agent": "codex"}, {"agent": "claude"}])).unwrap(),
        )
        .await
        .unwrap();

    let now = chrono::Utc::now().timestamp_millis();
    let hour = 3_600_000;
    let snapshot = |at: i64, codex_a: f64, codex_b: f64, claude_used: f64| {
        json!({"snapshots": [
            {
                "provider": "codex",
                "accountId": "acct-a",
                "status": "ok",
                "updatedAt": at,
                "windows": [{"label": "Weekly", "usedPercent": codex_a, "resetsAt": now + 96 * hour}]
            },
            {
                "provider": "codex",
                "accountId": "acct-b",
                "status": "ok",
                "updatedAt": at,
                "windows": [{"label": "Weekly", "usedPercent": codex_b, "resetsAt": now + 24 * hour}]
            },
            {
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": at,
                "windows": [{"label": "Weekly", "usedPercent": claude_used, "resetsAt": now + 96 * hour}]
            }
        ]})
    };
    fixture
        .actor
        .note_quota_pace(&snapshot(now - 25 * hour, 10.0, 50.0, 10.0));
    fixture.actor.agent_quota_cache = Some((
        std::time::Instant::now(),
        0,
        snapshot(now, 80.0, 52.0, 15.0),
    ));

    // Ambiguous multi-account codex must NOT borrow acct-b's behind-pace row.
    let multi = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(multi["action"]["target"]["profileId"], "p-codex");
    assert_eq!(
        multi["dispatchSelection"]["reason"],
        "first available in list order (quota unknown)"
    );
    assert_eq!(multi["workEstimate"]["status"], "noData");

    // Corrupt/unreadable mode keeps saved list order and records modeNote.
    fixture
        .actor
        .runtime_store
        .set_metadata(
            alera_core::runtime::DISPATCH_ORDER_MODE_KEY,
            "unreadable-mode",
        )
        .await
        .unwrap();
    let fallback = propose_raw(
        &mut fixture,
        json!({"workspaceId": "workspace", "text": "Fix CI"}),
    )
    .await
    .unwrap();
    assert_eq!(fallback["action"]["target"]["profileId"], "p-codex");
    assert_eq!(fallback["dispatchSelection"]["mode"], "manual");
    assert!(fallback["dispatchSelection"]["modeNote"]
        .as_str()
        .unwrap()
        .contains("kept list order"));
}

/// The names a screen puts into `setBotDispatchOrder`, read from its source
/// between two marks.
fn sent_fields<'a>(source: &'a str, from: &str, to: &str, pattern: &str) -> Vec<&'a str> {
    let start = source.find(from).expect("the request is still built here");
    let end = start + source[start..].find(to).expect("the end of the request");
    regex::Regex::new(pattern)
        .unwrap()
        .captures_iter(&source[start..end])
        .map(|found| found.get(1).unwrap().as_str())
        .collect()
}

#[test]
fn every_screen_sends_the_dispatch_order_fields_the_host_accepts() {
    let accepted: std::collections::BTreeSet<&str> =
        crate::terminal_host::mobile_management_fields("setBotDispatchOrder")
            .unwrap()
            .0
            .iter()
            .copied()
            .collect();
    // The GPUI app.
    let gpui = sent_fields(
        include_str!("../../../../../desktop_gpui/src/native_management_agent_ui/rooms_lead.rs"),
        "fn dispatch_order_request(",
        "fn order_summary(",
        r#"(?:request\["|\(")(\w+)(?:"\]|", &form)"#,
    );
    // Classic, the phone app and the web client.
    let flutter = sent_fields(
        include_str!("../../../../../packages/alera_management/lib/src/management_cache.dart"),
        "Future<void> setLeadOrder(",
        // The class ends after its last request.
        "\n}",
        r"'(\w+)':",
    );
    for sent in [gpui, flutter] {
        assert_eq!(
            sent.into_iter().collect::<std::collections::BTreeSet<_>>(),
            accepted
        );
    }
}
