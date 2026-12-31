use super::*;

#[tokio::test]
async fn slow_provider_timeout_returns_an_error_snapshot() {
    let snapshot = fetch_quota_provider(
        "codex",
        "default".to_string(),
        "Codex".to_string(),
        Duration::from_millis(5),
        async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            QuotaSnapshot::ok("codex", "default", "Codex", Vec::new(), Vec::new())
        },
    )
    .await;

    assert_eq!(snapshot.provider, "codex");
    assert_eq!(snapshot.account_id, "default");
    assert_eq!(snapshot.status, "error");
    assert_eq!(
        snapshot.error.as_deref(),
        Some("Quota provider request timed out")
    );
}

#[tokio::test(start_paused = true)]
async fn a_slow_provider_does_not_hold_up_or_spoil_the_others() {
    let mut tasks = tokio::task::JoinSet::new();
    spawn_quota_provider(
        &mut tasks,
        "codex",
        "default".to_string(),
        "Codex".to_string(),
        std::future::pending(),
    );
    spawn_quota_provider(
        &mut tasks,
        "claude",
        "default".to_string(),
        "Claude".to_string(),
        async { QuotaSnapshot::ok("claude", "default", "Claude", Vec::new(), Vec::new()) },
    );
    let started = tokio::time::Instant::now();

    let first = tasks.join_next().await.unwrap().unwrap();
    assert_eq!(first.provider, "claude");
    assert_eq!(first.status, "ok");
    assert!(started.elapsed() < PROVIDER_QUOTA_TIMEOUT);

    let second = tasks.join_next().await.unwrap().unwrap();
    assert_eq!(second.provider, "codex");
    assert_eq!(second.status, "error");
    assert!(tasks.join_next().await.is_none());
}

#[tokio::test]
async fn detached_provider_timeout_does_not_cancel_credential_writeback() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let writeback_finished = Arc::new(AtomicBool::new(false));
    let snapshot = fetch_quota_provider_detached(
        "grok",
        "default".to_string(),
        "Grok Build".to_string(),
        Duration::from_millis(5),
        {
            let writeback_finished = Arc::clone(&writeback_finished);
            async move {
                tokio::time::sleep(Duration::from_millis(25)).await;
                writeback_finished.store(true, Ordering::SeqCst);
                QuotaSnapshot::ok("grok", "default", "Grok Build", Vec::new(), Vec::new())
            }
        },
    )
    .await;

    assert_eq!(snapshot.status, "error");
    assert_eq!(
        snapshot.error.as_deref(),
        Some("Quota provider request timed out")
    );
    tokio::time::sleep(Duration::from_millis(35)).await;
    assert!(writeback_finished.load(Ordering::SeqCst));
}

#[test]
fn quota_request_accepts_a_configured_grok_executable_path() {
    let request: AgentQuotaFetchRequest =
        serde_json::from_value(json!({"grokExecutablePath": "fixture/grok.cmd"})).unwrap();

    assert_eq!(
        request.grok_executable_path.as_deref(),
        Some("fixture/grok.cmd")
    );
}

#[test]
fn agy_quota_must_not_substitute_default_login_for_another_account() {
    // The current AGY CLI has one OS-keyring login per Windows user. Alera
    // must never report that login's quota under a requested other account.
    assert!(agy_default_account_requested(&None));
    assert!(agy_default_account_requested(&Some("default".to_string())));
    assert!(!agy_default_account_requested(&Some("work".to_string())));
    assert!(!agy_default_account_requested(&Some(
        "C:/other/profile".to_string()
    )));
}

#[tokio::test]
async fn agy_other_account_filter_returns_no_default_snapshot() {
    // No external AGY process should start for an unsupported account ID.
    for provider in ["agy", "antigravity"] {
        let payload = fetch_agent_quotas(json!({
            "providers": [provider],
            "accountId": "work"
        }))
        .await
        .expect("filtered quota payload");
        assert_eq!(payload["snapshots"], json!([]), "{provider}");
    }
}

#[tokio::test]
async fn agy_registered_account_is_unavailable_without_touching_default_keyring() {
    for provider in ["agy", "antigravity"] {
        let payload = fetch_agent_quotas(json!({
            "providers": [provider],
            "accountId": "research",
            "agyProfiles": [{"alias": "Research", "accountId": "research"}]
        }))
        .await
        .expect("isolated response");
        let rows = payload["snapshots"].as_array().expect("snapshots");
        assert_eq!(rows.len(), 1, "{provider}");
        assert_eq!(rows[0]["provider"], "agy");
        assert_eq!(rows[0]["accountId"], "research");
        assert_eq!(rows[0]["displayName"], "Research");
        assert_eq!(rows[0]["status"], "unavailable");
        assert!(rows[0]["windows"].as_array().unwrap().is_empty());
        assert!(rows[0]["error"]
            .as_str()
            .unwrap()
            .contains("not yet verified"));
    }
}

#[tokio::test]
async fn accepts_only_configured_transient_environment_values() {
    let secret = "quota-secret-must-not-be-returned";
    let payload = fetch_agent_quotas(json!({
        "providers": ["__none__"],
        "environmentNames": {
            "kimiApiKey": "ALERA_TEST_KIMI_KEY",
            "zaiApiKey": "ALERA_TEST_ZAI_KEY",
            "zaiBaseUrl": "ALERA_TEST_ZAI_URL",
            "minimaxApiKey": "ALERA_TEST_MINIMAX_KEY",
            "minimaxApiHost": "ALERA_TEST_MINIMAX_HOST"
        },
        "environmentValues": {
            "ALERA_TEST_KIMI_KEY": secret,
            "UNCONFIGURED_SECRET": secret
        }
    }))
    .await
    .expect("quota payload");

    assert_eq!(
        payload["environment"]["ALERA_TEST_KIMI_KEY"],
        Value::Bool(true)
    );
    assert!(payload["environment"].get("UNCONFIGURED_SECRET").is_none());
    assert!(!payload.to_string().contains(secret));
}

#[test]
fn parses_tui_used_and_remaining_percentages() {
    let snapshot = parse_tui_snapshot(
        "claude",
        "default",
        "Default",
        "Current session 20% used resets at 2 PM\nCurrent week 35% left",
    );
    assert_eq!(snapshot.status, "ok");
    assert_eq!(snapshot.windows.len(), 2);
    assert!(snapshot
        .windows
        .iter()
        .any(|window| window.used_percent == 20.0));
    assert!(snapshot
        .windows
        .iter()
        .any(|window| window.used_percent == 65.0));
}

#[test]
fn maps_minimax_usage_counts_as_used() {
    let model = json!({
        "current_interval_total_count": 100,
        "current_interval_usage_count": 25,
        "end_time": 1234,
    });
    let bucket = minimax_bucket(&model, "general", false).unwrap();
    assert_eq!(bucket.used_percent, 25.0);
}

#[test]
fn maps_kimi_api_usage_windows() {
    let snapshot = parse_kimi_usage(&json!({
        "usage": {
            "limit": 1000,
            "used": 250,
            "resetTime": "2026-07-20T00:00:00Z",
        },
        "limits": [{
            "window": { "duration": 5, "timeUnit": "HOUR" },
            "detail": {
                "limit": 100,
                "remaining": 80,
                "resetTime": "2026-07-16T20:00:00Z",
            },
        }],
    }));

    assert_eq!(snapshot.status, "ok");
    assert_eq!(snapshot.windows.len(), 2);
    assert_eq!(snapshot.windows[0].label, "5 Hour");
    assert_eq!(snapshot.windows[0].used_percent, 20.0);
    assert_eq!(snapshot.windows[1].label, "Weekly");
    assert_eq!(snapshot.windows[1].used_percent, 25.0);
}

#[test]
fn maps_cursor_period_usage_like_cli_usage_panel() {
    // Matches cursor-agent /usage: Included/Auto/API percentages, not spend/limit.
    let snapshot = parse_cursor_period_usage(&json!({
        "billingCycleStart": "1783357994000",
        "billingCycleEnd": "1786036394000",
        "planUsage": {
            "totalSpend": 625,
            "includedSpend": 625,
            "remaining": 1375,
            "limit": 2000,
            "autoPercentUsed": 0,
            "apiPercentUsed": 14.08888888888889,
            "totalPercentUsed": 1.8376811594202898
        },
        "displayMessage": "You've used 32% of your included usage"
    }));

    assert_eq!(snapshot.status, "ok");
    assert_eq!(snapshot.provider, "cursor");
    assert_eq!(snapshot.windows.len(), 3);
    assert_eq!(snapshot.windows[0].label, "Included");
    assert!((snapshot.windows[0].used_percent - 1.8376811594202898).abs() < 1e-9);
    assert_eq!(snapshot.windows[0].resets_at, Some(1_786_036_394_000));
    assert_eq!(snapshot.windows[1].label, "Auto");
    assert_eq!(snapshot.windows[1].used_percent, 0.0);
    assert_eq!(snapshot.windows[2].label, "API");
    assert!((snapshot.windows[2].used_percent - 14.08888888888889).abs() < 1e-9);
    // Spend/limit must not drive Included (would incorrectly be ~31%).
    assert!(snapshot.windows[0].used_percent < 5.0);
}

#[test]
fn cursor_period_usage_without_percentages_is_error() {
    let snapshot = parse_cursor_period_usage(&json!({
        "planUsage": {
            "limit": 2000,
            "remaining": 1000
        }
    }));
    assert_eq!(snapshot.status, "error");
    assert!(snapshot.windows.is_empty());
}

#[test]
fn maps_claude_oauth_usage_windows() {
    let value = json!({
        "utilization": 42,
        "resets_at": 1_800_000_000,
    });
    let window = map_claude_oauth_window(Some(&value), "5 Hour", SESSION_WINDOW_MINUTES).unwrap();
    assert_eq!(window.used_percent, 42.0);
    assert_eq!(window.resets_at, Some(1_800_000_000_000));
}

#[test]
fn claude_extra_usage_maps_actual_usd_cents() {
    let raw = json!({"is_enabled":true,"used_credits":283,"monthly_limit":5000});
    let amount = map_claude_extra_usage(Some(&raw)).expect("native overage");
    assert_eq!(amount.label, "Extra Usage");
    assert_eq!(amount.spent_amount, Some(2.83));
    assert!((amount.remaining_amount.unwrap() - 47.17).abs() < 0.00001);
    assert_eq!(amount.limit_amount, Some(50.0));
    assert_eq!(amount.currency, "USD");
    assert_eq!(
        map_claude_extra_usage(Some(
            &json!({"is_enabled":true,"used_credits":6000,"monthly_limit":5000})
        ))
        .unwrap()
        .remaining_amount,
        Some(0.0),
    );
    assert_eq!(
        map_claude_extra_usage(Some(&json!({"is_enabled":true,"used_credits":1200})))
            .unwrap()
            .remaining_amount,
        None,
    );
    assert!(
        map_claude_extra_usage(Some(&json!({"is_enabled":false,"used_credits":400}))).is_none()
    );
    assert!(map_claude_extra_usage(Some(&json!({"is_enabled":true}))).is_none());
    assert!(map_claude_extra_usage(Some(
        &json!({"is_enabled":true,"currency":"JPY","used_credits":200})
    ))
    .is_none());
}

#[test]
fn codex_native_credits_never_invent_billable_usd_cost() {
    let balance =
        map_codex_credit_balance(Some(&json!({"has_credits":true,"balance":"12.5"}))).unwrap();
    assert_eq!(balance.remaining_amount, Some(12.5));
    assert_eq!(balance.spent_amount, None);
    assert_eq!(balance.currency, "credits");
    assert!(map_codex_credit_balance(Some(&json!({"has_credits":false,"balance":20}))).is_none());
    let monthly =
        map_codex_monthly_credit_limit(Some(&json!({"used":2,"limit":10,"remaining":8}))).unwrap();
    assert_eq!(monthly.spent_amount, Some(2.0));
    assert_eq!(monthly.limit_amount, Some(10.0));
    assert_eq!(monthly.currency, "credits");
}

#[test]
fn claude_model_limits_skip_unscoped_weekly_all_and_keep_fable() {
    let weekly_all = json!({
        "is_active": true,
        "kind": "weekly_all",
        "percent": 48,
        "scope": null,
    });
    assert!(map_claude_oauth_model_limit(&weekly_all).is_none());

    let fable = json!({
        "is_active": true,
        "kind": "weekly_model",
        "percent": 31,
        "scope": {
            "model": {
                "id": "claude-fable",
                "display_name": "Fable"
            }
        }
    });
    let bucket = map_claude_oauth_model_limit(&fable).expect("Fable model quota");
    assert_eq!(bucket.name, "Fable Weekly");
    assert_eq!(bucket.used_percent, 31.0);
    assert_eq!(bucket.window_minutes, Some(WEEKLY_WINDOW_MINUTES));
}

#[test]
fn claude_model_limits_keep_inactive_scoped_fable() {
    // Shape observed from `/api/oauth/usage`: an unused scoped limit is not the
    // binding one, so it arrives inactive.
    let fable = json!({
        "kind": "weekly_scoped",
        "group": "weekly",
        "percent": 0,
        "severity": "normal",
        "resets_at": "2026-10-01T03:00:00+00:00",
        "scope": {
            "model": { "id": null, "display_name": "Fable" },
            "surface": null
        },
        "is_active": false
    });
    let bucket = map_claude_oauth_model_limit(&fable).expect("inactive Fable quota");
    assert_eq!(bucket.name, "Fable Weekly");
    assert_eq!(bucket.used_percent, 0.0);
    assert!(bucket.resets_at.is_some());

    let inactive_weekly_all = json!({
        "kind": "weekly_all",
        "percent": 5,
        "scope": null,
        "is_active": false
    });
    assert!(map_claude_oauth_model_limit(&inactive_weekly_all).is_none());
}

#[test]
fn parses_claude_auth_status_without_exposing_credentials() {
    assert_eq!(
        parse_claude_auth_status(br#"{"loggedIn":true,"authMethod":"oauth"}"#),
        Some(true)
    );
    assert_eq!(
        parse_claude_auth_status(br#"{"loggedIn":false,"authMethod":"none"}"#),
        Some(false)
    );
    assert_eq!(parse_claude_auth_status(b"not-json"), None);
}

#[cfg(target_os = "macos")]
#[test]
fn isolates_custom_claude_profiles_to_their_scoped_keychain() {
    let services = claude_keychain_services(std::path::Path::new("/tmp/claude-profile"));
    assert_eq!(services.len(), 1);
    assert!(services[0].starts_with("Claude Code-credentials-"));
    assert_eq!(services[0].len(), "Claude Code-credentials-".len() + 8);
}

#[cfg(target_os = "macos")]
#[test]
fn default_claude_profile_falls_back_to_legacy_keychain() {
    let services = claude_keychain_services(&home_dir().unwrap().join(".claude"));
    assert_eq!(services.len(), 2);
    assert_eq!(services[1], "Claude Code-credentials");
}

#[test]
fn each_available_credential_gap_says_something_different() {
    // These collapsed into "Not signed in to Claude", which sent users to
    // re-authenticate an account that was signed in the whole time.
    let messages = [
        ClaudeCredentialGap::Absent.message(),
        ClaudeCredentialGap::NotOauth.message(),
    ];
    assert_eq!(
        messages
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        2
    );
    assert_eq!(
        ClaudeCredentialGap::Absent.message(),
        "Not signed in to Claude"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn unreadable_credential_gap_explains_keychain_access() {
    assert!(ClaudeCredentialGap::Unreadable
        .message()
        .contains("keychain"));
}

#[test]
fn a_quota_command_runs_with_the_shell_environment_and_the_callers_overrides() {
    // The CLI is exec'd directly, so unlike a terminal tab nothing re-sources
    // the user's rc files for it.
    let environment = tui_command_environment(
        Some(BTreeMap::from([
            ("PATH".to_string(), "/opt/homebrew/bin".to_string()),
            ("CCS_DIR".to_string(), "/home/user/.ccs".to_string()),
            ("TERM".to_string(), "dumb".to_string()),
        ])),
        BTreeMap::from([(
            "CLAUDE_CONFIG_DIR".to_string(),
            "/home/user/.ccs/instances/work".to_string(),
        )]),
    )
    .expect("hydrated environment");

    assert_eq!(environment["PATH"], "/opt/homebrew/bin");
    assert_eq!(environment["CCS_DIR"], "/home/user/.ccs");
    assert_eq!(
        environment["CLAUDE_CONFIG_DIR"],
        "/home/user/.ccs/instances/work"
    );
    // The PTY is the reason this one is not negotiable.
    assert_eq!(environment["TERM"], "xterm-256color");
}

#[test]
fn a_quota_command_inherits_when_the_shell_cannot_be_probed() {
    // Clearing the inherited environment on a failed probe would leave the
    // child with nothing at all, which is worse than the minimal environment.
    assert!(tui_command_environment(None, BTreeMap::new()).is_none());
}

#[test]
fn preserves_gpt_acronym_and_uses_normal_hyphens() {
    let snapshot = parse_tui_snapshot(
        "agy",
        "default",
        "Antigravity",
        "Gemini Models\nWeekly limit\n99% left\n5 hour limit\n100% left\nclaude and gpt models\nWeekly limit\n75% left\n5 hour limit\n100% left",
    );
    assert_eq!(snapshot.buckets.len(), 4);
    assert!(snapshot.buckets.iter().any(|bucket| bucket.name == "Claude And GPT Models - Weekly"));
}

#[test]
fn parses_decorated_agy_groups_and_split_reset_descriptions() {
    let output = [
        "│ GEMINI MODELS │",
        "│ Weekly Limit │",
        "│ 95% remaining │",
        "│ Refreshes in 6d 19h │",
        "│ Five Hour Limit │",
        "│ 62.5% remaining │",
        "│ Refreshes in 7m │",
        "│ CLAUDE AND GPT MODELS │",
        "│ Weekly Limit │",
        "│ 7% remaining │",
        "│ Refreshes in 2d 20h │",
        "│ Five Hour Limit │",
        "│ 0% remaining │",
        "│ Refreshes in 19m │",
    ]
    .join("\n");

    let snapshot = parse_tui_snapshot("agy", "default", "Antigravity", &output);

    assert!(agy_usage_complete(&output));
    assert_eq!(snapshot.buckets.len(), 4);
    assert_eq!(
        snapshot
            .buckets
            .iter()
            .find(|bucket| bucket.name == "Gemini Models - Weekly")
            .expect("Gemini weekly quota")
            .used_percent,
        5.0
    );
    assert_eq!(
        snapshot
            .buckets
            .iter()
            .find(|bucket| bucket.name == "Gemini Models - 5 Hour")
            .expect("Gemini five-hour quota")
            .used_percent,
        37.5
    );
    let claude_weekly = snapshot
        .buckets
        .iter()
        .find(|bucket| bucket.name == "Claude And GPT Models - Weekly")
        .expect("Claude and GPT weekly quota");
    assert_eq!(claude_weekly.used_percent, 93.0);
    assert!(claude_weekly
        .reset_description
        .as_deref()
        .is_some_and(|description| description.contains("2d 20h")));
    assert_eq!(
        snapshot
            .buckets
            .iter()
            .find(|bucket| bucket.name == "Claude And GPT Models - 5 Hour")
            .expect("Claude and GPT five-hour quota")
            .used_percent,
        100.0
    );
}

#[test]
fn detects_complete_agy_usage_without_fixed_delay() {
    let complete = [
        "Gemini Models",
        "Weekly limit",
        "99% left",
        "5 hour limit",
        "100% left",
        "Claude and GPT Models",
        "Weekly limit",
        "75% left",
        "5 hour limit",
        "100% left",
    ]
    .join("\n");
    assert!(agy_usage_complete(&complete));
    assert!(!agy_usage_complete("Gemini Models\nWeekly limit\n99% left"));
}

#[test]
fn agy_rejects_partial_and_legacy_only_quota_output() {
    for output in [
        "Gemini Models\nWeekly limit\n99% left",
        "Gemini Models\nWeekly limit\n99% left\nClaude and GPT Models\nWeekly limit\n100% left\n5 hour limit\n100% left",
        "Gemini 4 Argon\nWeekly limit\n99% left\n5 hour limit\n100% left\nClaude and GPT Models\nWeekly limit\n100% left\n5 hour limit\n100% left",
        "Gemini Models\nModels within this group: Gemini 4 Neon\nGemini 4 Argon\nWeekly limit\n99% left\n5 hour limit\n100% left\nClaude and GPT Models\nWeekly limit\n100% left\n5 hour limit\n100% left",
    ] {
        let snapshot = parse_tui_snapshot("agy", "default", "Antigravity", output);
        assert_eq!(snapshot.status, "error");
        assert!(snapshot.buckets.is_empty());
        assert!(snapshot.error.as_deref().unwrap().contains("missing:"));
        assert!(!agy_usage_complete(output));
    }
}

#[test]
fn agy_parses_argon_inside_live_shared_gemini_model_list() {
    for models in [
        "Gemini 4 Neon, Gemini 4 Carbon, Gemini 4 Argon, Gemini 4 Hydrogen, Gemini 3.8 Flash",
        "Gemini 4 Neon, Gemini 4 Carbon,\nGemini 4 Argon, Gemini 4 Hydrogen, Gemini 3.8 Flash",
        "Gemini 4 Neon, Gemini 4 Argon",
    ] {
        let output = format!(
            "GEMINI MODELS\nModels within this group: {models}  Weekly Limit Remaining[###] 73.46%Refreshes in 143h 11m  Five Hour Limit Remaining[#####] 100.00%Quota availableCLAUDE AND GPT MODELS\nModels within this group: Claude Opus 5.5, Claude Sonnet 5.5, GPT-OSS 120B  Weekly Limit Remaining[#####] 100.00%Quota available  Five Hour Limit Remaining[#####] 100.00%Quota available"
        );
        let snapshot = parse_tui_snapshot("agy", "default", "Antigravity", &output);
        assert!(agy_usage_complete(&output));
        assert_eq!(snapshot.status, "ok");
        assert_eq!(snapshot.buckets.len(), 4);
        for (name, expected_used) in [
            ("Gemini Models - Weekly", 26.54),
            ("Gemini Models - 5 Hour", 0.0),
            ("Claude And GPT Models - Weekly", 0.0),
            ("Claude And GPT Models - 5 Hour", 0.0),
        ] {
            let quota = snapshot.buckets.iter().find(|bucket| bucket.name == name).unwrap();
            assert!((quota.used_percent - expected_used).abs() < 0.001, "{name}");
        }
        assert!(snapshot.buckets[0].reset_description.as_deref().unwrap().contains("143h 11m"));
    }
}

#[test]
fn ignores_removed_agy_argon_weekly_quota() {
    let output = [
        "│ GEMINI MODELS │",
        "│ Weekly Limit │",
        "│ 95% remaining │",
        "│ Five Hour Limit │",
        "│ 80% remaining │",
        "│ CLAUDE AND GPT MODELS │",
        "│ Weekly Limit │",
        "│ 70% remaining │",
        "│ Five Hour Limit │",
        "│ 60% remaining │",
        "│ GEMINI 4 ARGON │",
        "│ Weekly Limit │",
        "│ 81.5% remaining │",
        "│ Refreshes in 5d 7h │",
    ]
    .join("\n");

    let snapshot = parse_tui_snapshot("agy", "default", "Antigravity", &output);
    assert!(agy_usage_complete(&output));
    assert_eq!(snapshot.buckets.len(), 4);
    assert_eq!(
        snapshot.buckets.iter().find(|b| b.name == "Claude And GPT Models - 5 Hour").unwrap().used_percent,
        40.0
    );
}

#[test]
fn agy_does_not_wait_for_removed_argon_pool() {
    let four = [
        "Gemini Models",
        "Weekly limit",
        "99% left",
        "5 hour limit",
        "90% left",
        "Claude and GPT Models",
        "Weekly limit",
        "75% left",
        "5 hour limit",
        "80% left",
    ]
    .join("\n");

    assert!(agy_usage_complete(&four));
    for suffix in [
        "Gemini 4 Argon",
        "Gemini 4 Argon\nWeekly Limit",
        "Gemini 4 Argon\nWeekly Limit\n80% remaining",
    ] {
        let output = format!("{four}\n{suffix}");
        assert!(agy_usage_complete(&output));
        assert_eq!(parse_tui_snapshot("agy", "default", "Antigravity", &output).buckets.len(), 4);
    }
}

#[test]
fn agy_ignores_inline_removed_argon_quota() {
    let output = [
        "Gemini Models",
        "Weekly limit",
        "99% left",
        "5 hour limit",
        "90% left",
        "Claude and GPT Models",
        "Weekly limit",
        "75% left",
        "5 hour limit",
        "80% left",
        "Gemini 4 Argon Weekly Limit Remaining 44%",
    ]
    .join("\n");

    let snapshot = parse_tui_snapshot("agy", "default", "Antigravity", &output);
    assert!(agy_usage_complete(&output));
    assert_eq!(snapshot.buckets.len(), 4);
    assert_eq!(
        snapshot.buckets.iter().find(|b| b.name == "Claude And GPT Models - 5 Hour").unwrap().used_percent,
        20.0
    );
}

#[test]
fn parses_four_agy_quotas_from_real_pty_redraw_with_fused_lines() {
    // Matches the field layout observed from AGY 1.5.0 on Windows: quotas
    // on one line, percentages touching reset text, and the next group
    // heading glued to "Quota available" by terminal screen redraws.
    let output = [
        "GEMINI MODELS",
        "Models within this group: Gemini Flash, Gemini Pro",
        "Weekly Limit Remaining[████░] 89.29%Refreshes in 115h 53m  Five Hour Limit Remaining[█████] 100.00%Quota availableCLAUDE AND GPT MODELS",
        "Models within this group: Claude Opus, Claude Sonnet, GPT-OSS  Weekly Limit Remaining[█░░░] 20.89%Refreshes in 100h 16m  Five Hour Limit Remaining[█████] 100.00%Quota availableGEMINI 4 ARGON",
        "For paid Pro plans, Argon quota is separate. Higher Argon quota (included as part of the larger Gemini quota bucket) is available on Ultra plans.",
        "Gemini 4 Argon Weekly Limit[████░] 83.77%Refreshes in 114h 40m",
    ]
    .join("\r\n");

    let snapshot = parse_tui_snapshot("agy", "default", "Antigravity", &output);
    assert!(agy_usage_complete(&output));
    assert_eq!(snapshot.buckets.len(), 4, "{:?}", snapshot.buckets);
    for (name, used) in [
        ("Gemini Models - Weekly", 10.71),
        ("Gemini Models - 5 Hour", 0.0),
        ("Claude And GPT Models - Weekly", 79.11),
        ("Claude And GPT Models - 5 Hour", 0.0),
    ] {
        let quota = snapshot.buckets.iter().find(|value| value.name == name);
        assert!(quota.is_some(), "missing {name}: {:?}", snapshot.buckets);
        assert!(
            (quota.unwrap().used_percent - used).abs() < 0.001,
            "wrong remaining percentage for {name}",
        );
    }
}

#[test]
fn canonicalizes_legacy_quota_provider_ids_at_the_wire_boundary() {
    assert_eq!(
        canonicalize_quota_provider_ids(vec![
            "antigravity".to_string(),
            "agy".to_string(),
            "kimi".to_string(),
        ]),
        vec!["agy".to_string(), "kimi".to_string()]
    );
}

#[test]
fn redacts_bearer_and_api_keys() {
    let redacted = redact_error("Bearer sk-example-secret-value-1234567890");
    assert!(!redacted.contains("secret-value"));
}

#[test]
fn defaults_claude_default_to_enabled_for_older_clients() {
    let request: AgentQuotaFetchRequest = serde_json::from_value(json!({})).unwrap();
    assert!(request.claude_default_enabled);
    assert!(!request.allow_cli_fallback);
    assert_eq!(request.environment_names.kimi_api_key, KIMI_API_KEY_ENV);
}

#[test]
fn accepts_disabling_claude_default_independently() {
    let request: AgentQuotaFetchRequest =
        serde_json::from_value(json!({ "claudeDefaultEnabled": false })).unwrap();
    assert!(!request.claude_default_enabled);
}

#[test]
fn accepts_legacy_cli_fallback_flag_without_enabling_tui() {
    let request: AgentQuotaFetchRequest =
        serde_json::from_value(json!({ "allowCliFallback": true })).unwrap();
    assert!(request.allow_cli_fallback);
}

#[test]
fn maps_codex_reset_credits_and_scopes_offer_revision_to_account() {
    let raw = json!({
        "available_count": 2,
        "total_earned_count": 5,
        "credits": [
            {
                "status": "available",
                "expires_at": "2030-01-02T03:04:05Z"
            },
            {
                "status": "used",
                "expires_at": "2030-01-01T03:04:05Z"
            }
        ]
    });
    let first = map_codex_reset_credits(&raw, Some("account-a")).unwrap();
    let second = map_codex_reset_credits(&raw, Some("account-b")).unwrap();
    assert_eq!(first.available_count, 2);
    assert_eq!(first.total_earned_count, Some(5));
    assert_eq!(
        first.next_expires_at,
        parse_timestamp_millis("2030-01-02T03:04:05Z")
    );
    assert!(first.can_consume);
    assert_ne!(first.offer_revision, second.offer_revision);
    assert!(!map_codex_reset_credits(&raw, None).unwrap().can_consume);
}

#[tokio::test]
async fn codex_reset_attempt_reuses_pending_idempotency_key() {
    let runtime = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(runtime.path()).await.unwrap();
    let first = prepare_codex_reset_attempt(&store, "account-a", "offer-a")
        .await
        .unwrap();
    let first_key = match first {
        PreparedCodexReset::Pending { idempotency_key } => idempotency_key,
        PreparedCodexReset::Settled { .. } => panic!("expected pending attempt"),
    };
    drop(store);
    let store = RuntimeStore::open(runtime.path()).await.unwrap();
    let retry = prepare_codex_reset_attempt(&store, "account-a", "offer-b")
        .await
        .unwrap();
    let retry_key = match retry {
        PreparedCodexReset::Pending { idempotency_key } => idempotency_key,
        PreparedCodexReset::Settled { .. } => panic!("expected pending retry"),
    };
    assert_eq!(retry_key, first_key);
    assert_eq!(
        settle_codex_reset_attempt(&store, "account-a", &first_key, "reset")
            .await
            .unwrap(),
        "reset"
    );
    assert_eq!(
        settle_codex_reset_attempt(&store, "account-a", &first_key, "alreadyRedeemed")
            .await
            .unwrap(),
        "reset"
    );
    let settled = prepare_codex_reset_attempt(&store, "account-a", "offer-a")
        .await
        .unwrap();
    assert!(matches!(
        settled,
        PreparedCodexReset::Settled { outcome } if outcome == "reset"
    ));
}

#[tokio::test]
#[ignore = "network smoke; run with --ignored when signed into cursor-agent"]
async fn live_fetch_cursor_period_usage_when_signed_in() {
    let payload = fetch_agent_quotas(json!({ "providers": ["cursor"] }))
        .await
        .expect("cursor quota fetch");
    let snapshots = payload["snapshots"].as_array().expect("snapshots");
    assert_eq!(snapshots.len(), 1);
    let snapshot = &snapshots[0];
    assert_eq!(snapshot["provider"], "cursor");
    assert_eq!(snapshot["status"], "ok");
    let windows = snapshot["windows"].as_array().expect("windows");
    assert!(windows.iter().any(|w| w["label"] == "Included"));
    assert!(windows.iter().any(|w| w["label"] == "API"));
    println!("{}", serde_json::to_string_pretty(snapshot).unwrap());
}
