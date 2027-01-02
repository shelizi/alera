/// Vibe starts a Python runtime, so a cold start alone can take tens of seconds.
const VIBE_ACCOUNT_TIMEOUT: Duration = Duration::from_secs(40);
const VIBE_SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
const VIBE_DISPLAY_NAME: &str = "Mistral Vibe";

/// Ask the installed Vibe for its own account status. Vibe keeps ownership of
/// the credential: Alera never reads its key files, and the masked key preview
/// in the reply is dropped here.
async fn fetch_vibe() -> QuotaSnapshot {
    let unavailable =
        |message: &str| QuotaSnapshot::unavailable("vibe", "default", VIBE_DISPLAY_NAME, message);
    let inherited = std::env::var("PATH").ok();
    let path = crate::login_shell_environment::login_shell_merged_path(inherited.as_deref())
        .await
        .or(inherited)
        .unwrap_or_default();
    let executable =
        crate::management_agent::find_installed_program("vibe-acp", std::ffi::OsStr::new(&path));
    let Some(executable) = executable else {
        return unavailable("Mistral Vibe is not installed").without_setup();
    };
    match tokio::time::timeout(VIBE_ACCOUNT_TIMEOUT, read_vibe_account(&executable)).await {
        Ok(Ok(account)) => vibe_quota_snapshot(&account),
        // Vibe refuses to open a session while nobody is signed in.
        Ok(Err(crate::management_acp_transport::AcpError::Remote(-32000))) => {
            unavailable("Not signed in to Mistral Vibe").without_setup()
        }
        Ok(Err(_)) => QuotaSnapshot::error(
            "vibe",
            "default",
            VIBE_DISPLAY_NAME,
            "Mistral Vibe did not report its account usage",
        ),
        Err(_) => QuotaSnapshot::error(
            "vibe",
            "default",
            VIBE_DISPLAY_NAME,
            "Mistral Vibe took too long to report its account usage",
        ),
    }
}

async fn read_vibe_account(
    executable: &std::path::Path,
) -> std::result::Result<Value, crate::management_acp_transport::AcpError> {
    // An empty folder keeps project configuration out of this session.
    let cwd = tempfile::tempdir()?;
    let mut environment = crate::login_shell_environment::login_shell_command_environment()
        .await
        .unwrap_or_default();
    // Usage needs none of the user's servers. Session logging stays on: an
    // unused session is not stored, while turning it off makes Vibe leave a
    // temporary store behind on Windows after every read.
    for (name, value) in [
        ("VIBE_ENABLE_MCP", "false"),
        ("VIBE_ENABLE_CONNECTORS", "false"),
        ("VIBE_ENABLE_UPDATE_CHECKS", "false"),
    ] {
        environment.insert(name.to_string(), value.to_string());
    }
    let mut process = crate::management_acp_transport::AcpProcess::spawn_with_environment(
        alera_core::management_acp::ManagementProvider::Vibe,
        executable,
        cwd.path(),
        env!("CARGO_PKG_VERSION"),
        &environment,
    )
    .await?;
    process.session.open(cwd.path(), &[], None).await?;
    let account = process.session.read_vibe_account().await;
    let _ = process.shutdown_gracefully(VIBE_SHUTDOWN_GRACE).await;
    account
}

fn vibe_quota_snapshot(account: &Value) -> QuotaSnapshot {
    let unavailable =
        |message: &str| QuotaSnapshot::unavailable("vibe", "default", VIBE_DISPLAY_NAME, message);
    if matches!(account["status"].as_str(), Some("missing_key" | "unauthorized")) {
        return unavailable("Not signed in to Mistral Vibe").without_setup();
    }
    let budget = &account["budget"];
    let mut windows = Vec::new();
    // The budget's own percentage is the month; Vibe lists the others apart.
    if let Some(window) = vibe_quota_window("Monthly", Some(43_200), budget, "resetAt") {
        windows.push(window);
    }
    for row in budget["windows"].as_array().into_iter().flatten().take(8) {
        let (label, minutes) = match row["name"].as_str() {
            Some("week") => ("Weekly", Some(WEEKLY_WINDOW_MINUTES)),
            Some("day") => ("Daily", Some(1_440)),
            _ => continue,
        };
        if let Some(window) = vibe_quota_window(label, minutes, row, "resetsAt") {
            windows.push(window);
        }
    }
    if !windows.is_empty() {
        return QuotaSnapshot::ok("vibe", "default", VIBE_DISPLAY_NAME, windows, Vec::new());
    }
    if account["status"] == "ready" {
        unavailable("This Mistral account has no Vibe plan allowance to report")
    } else {
        unavailable("Mistral Vibe could not read its plan usage")
    }
}

fn vibe_quota_window(
    label: &str,
    window_minutes: Option<i64>,
    row: &Value,
    reset_field: &str,
) -> Option<QuotaWindow> {
    let used = row["usagePercentage"].as_f64().filter(|value| value.is_finite())?;
    Some(QuotaWindow {
        label: label.to_string(),
        used_percent: used.clamp(0.0, 100.0),
        window_minutes,
        resets_at: row[reset_field]
            .as_str()
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
            .map(|value| value.timestamp_millis()),
        reset_description: None,
    })
}

#[cfg(test)]
mod vibe_tests {
    use super::*;

    #[test]
    fn maps_the_month_and_the_week_without_the_key_preview() {
        let snapshot = vibe_quota_snapshot(&json!({
            "status":"ready","plan":{"kind":"chat","name":"INDIVIDUAL","title":"Pro"},
            "apiKey":{"preview":"****0000","scope":"vibe"},
            "budget":{"usagePercentage":42.6,"resetAt":"2027-01-01T00:00:00Z","paygEnabled":false,
                "windows":[{"name":"week","usagePercentage":12.5,"resetsAt":"2026-12-28T00:00:00Z"},
                    {"name":"later","usagePercentage":1.0}]}
        }));
        assert_eq!(snapshot.status, "ok");
        let labels: Vec<_> = snapshot.windows.iter().map(|w| (w.label.as_str(), w.used_percent)).collect();
        assert_eq!(labels, [("Monthly", 42.6), ("Weekly", 12.5)]);
        assert_eq!(snapshot.windows[0].resets_at, Some(1_798_761_600_000));
        assert!(!serde_json::to_string(&snapshot).unwrap().contains("0000\""));
    }

    #[test]
    fn explains_accounts_without_plan_usage() {
        for (account, expected) in [
            (json!({"status":"missing_key","budget":null}), "Not signed in"),
            (json!({"status":"unauthorized","budget":null}), "Not signed in"),
            (json!({"status":"ready","budget":null}), "no Vibe plan allowance"),
            (json!({"status":"unavailable","budget":null}), "could not read"),
        ] {
            let snapshot = vibe_quota_snapshot(&account);
            assert_eq!(snapshot.status, "unavailable");
            assert!(snapshot.error.unwrap().contains(expected));
        }
    }

    /// `ALERA_TEST_VIBE_ACP` names a real `vibe-acp`; configure its `VIBE_HOME`
    /// before running so the test never reads a personal account by accident.
    #[tokio::test]
    #[ignore = "launches an installed Vibe with the caller's configuration"]
    async fn vibe_live_account_read() {
        let executable = PathBuf::from(std::env::var_os("ALERA_TEST_VIBE_ACP").unwrap());
        let account = read_vibe_account(&executable).await.unwrap();
        let snapshot = vibe_quota_snapshot(&account);
        println!("VIBE_QUOTA {}", serde_json::to_string(&snapshot).unwrap());
        assert_eq!(snapshot.status, "ok");
    }
}
