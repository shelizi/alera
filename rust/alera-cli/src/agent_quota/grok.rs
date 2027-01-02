#[cfg(not(test))]
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

// A row without an earlier reading shows these too, so none may promise one.
const GROK_RUNNING_REFRESH_REASON: &str =
    "The Grok login has expired. Alera does not renew it while Grok is running.";
const GROK_RUNNING_REJECTED_REASON: &str =
    "Grok refused the stored login. Alera does not renew it while Grok is running.";
const GROK_REJECTED_REASON: &str = "Grok refused the stored login. Sign in with Grok again.";
const GROK_LOCKED_REFRESH_REASON: &str =
    "Grok authentication is busy. Alera did not update the login.";
const GROK_REFRESH_FAILED_REASON: &str = "Grok authentication could not be refreshed safely.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GrokRefreshOutcome {
    Updated,
    AlreadyCurrent,
    SkippedWhileRunning,
    SkippedLocked,
}

struct GrokAuth {
    issuer_key: String,
    access_token: String,
    user_id: Option<String>,
    refresh_token: Option<String>,
    oidc_issuer: Option<String>,
    oidc_client_id: Option<String>,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl GrokAuth {
    fn expired(&self) -> bool {
        self.expires_at
            .is_some_and(|expiry| expiry <= chrono::Utc::now())
    }

    fn can_refresh(&self) -> bool {
        [&self.refresh_token, &self.oidc_issuer, &self.oidc_client_id]
            .iter()
            .all(|value| {
                value
                    .as_deref()
                    .is_some_and(|value| !value.trim().is_empty())
            })
    }
}

async fn fetch_grok(configured_executable: Option<&std::path::Path>) -> QuotaSnapshot {
    let Some(root) = crate::grok_home::resolve_grok_home_for_host(configured_executable).await
    else {
        return QuotaSnapshot::unavailable(
            "grok",
            "default",
            "Grok Build",
            "Home directory is unavailable",
        );
    };
    let auth_path = root.join("auth.json");
    let raw = match read_grok_auth_file(&auth_path).await {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return QuotaSnapshot::unavailable(
                "grok",
                "default",
                "Grok Build",
                "Not signed in to Grok",
            )
            .without_setup()
        }
        Err(_) => {
            return QuotaSnapshot::error(
                "grok",
                "default",
                "Grok Build",
                "Unable to read Grok auth file",
            )
        }
    };
    let parsed: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(_) => {
            return QuotaSnapshot::error(
                "grok",
                "default",
                "Grok Build",
                "Grok auth file is invalid",
            )
        }
    };
    let Some(mut auth) = select_grok_auth(&parsed) else {
        return QuotaSnapshot::unavailable(
            "grok",
            "default",
            "Grok Build",
            "Not signed in to Grok",
        );
    };
    let base = shell_environment_value("GROK_CLI_CHAT_PROXY_BASE_URL")
        .await
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "https://cli-chat-proxy.grok.com/v1".to_string());
    let base = base.trim_end_matches('/').to_string();
    let client = reqwest::Client::new();

    let mut refresh_attempted = false;
    if auth.expired() {
        let installation_root =
            crate::grok_home::resolve_grok_installation_root_for_host(configured_executable).await;
        if grok_installation_is_running(installation_root.as_deref(), &root) {
            return grok_refresh_paused(GROK_RUNNING_REFRESH_REASON);
        }
        if auth.can_refresh() {
            refresh_attempted = true;
            match refresh_grok_auth(&client, &auth_path, &mut auth, false, || {
                grok_installation_is_running(installation_root.as_deref(), &root)
            })
            .await
            {
                Ok(GrokRefreshOutcome::Updated | GrokRefreshOutcome::AlreadyCurrent) => {}
                Ok(GrokRefreshOutcome::SkippedWhileRunning) => {
                    return grok_refresh_paused(GROK_RUNNING_REFRESH_REASON)
                }
                Ok(GrokRefreshOutcome::SkippedLocked) => {
                    return grok_refresh_paused(GROK_LOCKED_REFRESH_REASON)
                }
                Err(_) => return grok_refresh_paused(GROK_REFRESH_FAILED_REASON),
            }
        }
    }

    let credits_url = format!("{base}/billing?format=credits");
    let mut credits = fetch_grok_billing(&client, &credits_url, &auth).await;
    if matches!(credits, Ok(None)) && !refresh_attempted {
        let installation_root =
            crate::grok_home::resolve_grok_installation_root_for_host(configured_executable).await;
        if auth.can_refresh() {
            if grok_installation_is_running(installation_root.as_deref(), &root) {
                return grok_refresh_paused(GROK_RUNNING_REJECTED_REASON);
            }
            refresh_attempted = true;
            match refresh_grok_auth(&client, &auth_path, &mut auth, true, || {
                grok_installation_is_running(installation_root.as_deref(), &root)
            })
            .await
            {
                Ok(GrokRefreshOutcome::Updated | GrokRefreshOutcome::AlreadyCurrent) => {
                    credits = fetch_grok_billing(&client, &credits_url, &auth).await;
                }
                Ok(GrokRefreshOutcome::SkippedWhileRunning) => {
                    return grok_refresh_paused(GROK_RUNNING_REFRESH_REASON)
                }
                Ok(GrokRefreshOutcome::SkippedLocked) => {
                    return grok_refresh_paused(GROK_LOCKED_REFRESH_REASON)
                }
                Err(_) => return grok_refresh_paused(GROK_REFRESH_FAILED_REASON),
            }
        }
    }
    if let Ok(Some(data)) = credits {
        let config = data.get("config").unwrap_or(&data);
        if let Some(used_percent) = config.get("creditUsagePercent").and_then(numeric) {
            let reset = config
                .get("currentPeriod")
                .and_then(|value| value.get("end"))
                .or_else(|| config.get("billingPeriodEnd"))
                .and_then(Value::as_str);
            return QuotaSnapshot::ok(
                "grok",
                "default",
                "Grok Build",
                vec![QuotaWindow {
                    label: "Weekly".to_string(),
                    used_percent: used_percent.clamp(0.0, 100.0),
                    window_minutes: Some(WEEKLY_WINDOW_MINUTES),
                    resets_at: reset.and_then(parse_timestamp_millis),
                    reset_description: reset.map(str::to_string),
                }],
                Vec::new(),
            );
        }
    }
    let billing_url = format!("{base}/billing");
    let mut usage = fetch_grok_billing(&client, &billing_url, &auth).await;
    if matches!(usage, Ok(None)) && !refresh_attempted {
        let installation_root =
            crate::grok_home::resolve_grok_installation_root_for_host(configured_executable).await;
        if auth.can_refresh() {
            if grok_installation_is_running(installation_root.as_deref(), &root) {
                return grok_refresh_paused(GROK_RUNNING_REJECTED_REASON);
            }
            match refresh_grok_auth(&client, &auth_path, &mut auth, true, || {
                grok_installation_is_running(installation_root.as_deref(), &root)
            })
            .await
            {
                Ok(GrokRefreshOutcome::Updated | GrokRefreshOutcome::AlreadyCurrent) => {
                    usage = fetch_grok_billing(&client, &billing_url, &auth).await;
                }
                Ok(GrokRefreshOutcome::SkippedWhileRunning) => {
                    return grok_refresh_paused(GROK_RUNNING_REFRESH_REASON)
                }
                Ok(GrokRefreshOutcome::SkippedLocked) => {
                    return grok_refresh_paused(GROK_LOCKED_REFRESH_REASON)
                }
                Err(_) => return grok_refresh_paused(GROK_REFRESH_FAILED_REASON),
            }
        }
    }
    let default_data = match usage {
        Ok(Some(value)) => value,
        Ok(None) => {
            return QuotaSnapshot::unavailable(
                "grok",
                "default",
                "Grok Build",
                GROK_REJECTED_REASON,
            )
        }
        Err(error) => return command_error_snapshot("grok", "default", "Grok Build", error),
    };
    let config = default_data.get("config").unwrap_or(&default_data);
    let limit = config
        .get("monthlyLimit")
        .and_then(|value| value.get("val"))
        .and_then(numeric);
    let used = config
        .get("used")
        .and_then(|value| value.get("val"))
        .and_then(numeric);
    match (limit, used) {
        (Some(limit), Some(used)) if limit > 0.0 => QuotaSnapshot::ok(
            "grok",
            "default",
            "Grok Build",
            vec![QuotaWindow {
                label: "Monthly".to_string(),
                used_percent: ((used / limit) * 100.0).clamp(0.0, 100.0),
                window_minutes: Some(43_200),
                resets_at: None,
                reset_description: None,
            }],
            Vec::new(),
        ),
        _ => QuotaSnapshot::unavailable(
            "grok",
            "default",
            "Grok Build",
            "Grok billing response did not include usage",
        ),
    }
}

async fn read_grok_auth_file(auth_path: &std::path::Path) -> std::io::Result<String> {
    tokio::fs::metadata(auth_path).await?;
    for attempt in 0..3 {
        if let Ok(_lock) = crate::grok_auth_lock::GrokAuthFileLock::acquire(auth_path) {
            return tokio::fs::read_to_string(auth_path).await;
        }
        let raw = tokio::fs::read_to_string(auth_path).await?;
        if serde_json::from_str::<Value>(&raw).is_ok() || attempt == 2 {
            return Ok(raw);
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    unreachable!("Grok auth read loop always returns on its final attempt")
}

fn grok_refresh_paused(reason: &str) -> QuotaSnapshot {
    QuotaSnapshot::unavailable("grok", "default", "Grok Build", reason)
}

#[cfg(not(test))]
fn grok_installation_is_running(
    installation_root: Option<&std::path::Path>,
    grok_home: &std::path::Path,
) -> bool {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .without_tasks()
            .with_exe(UpdateKind::Always)
            .with_cmd(UpdateKind::Always),
    );
    system.processes().values().any(|process| {
        let name = process.name().to_string_lossy();
        let arguments = process
            .cmd()
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        grok_process_matches_installation(&name, process.exe(), &arguments, installation_root)
            || process
                .exe()
                .is_some_and(|executable| grok_runs_from_home(executable, grok_home))
    })
}

#[cfg(test)]
fn grok_installation_is_running(
    _installation_root: Option<&std::path::Path>,
    _grok_home: &std::path::Path,
) -> bool {
    false
}

fn grok_process_matches_installation(
    name: &str,
    executable: Option<&std::path::Path>,
    arguments: &[String],
    installation_root: Option<&std::path::Path>,
) -> bool {
    let name = name.to_ascii_lowercase();
    let name_is_grok = std::path::Path::new(&name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem == "grok");
    let grok_arguments = arguments
        .iter()
        .filter(|argument| argument.to_ascii_lowercase().contains("grok"))
        .map(std::path::Path::new)
        .collect::<Vec<_>>();
    let references_grok = name_is_grok || !grok_arguments.is_empty();
    if !references_grok {
        return false;
    }
    let Some(root) = installation_root else {
        return true;
    };
    if executable.is_some_and(|path| path_is_within_installation(path, root))
        || grok_arguments
            .iter()
            .any(|path| path_is_within_installation(path, root))
    {
        return true;
    }
    if name_is_grok && executable.is_none() {
        return true;
    }
    grok_arguments.iter().any(|path| !path.is_absolute())
}

/// A portable Grok updates itself into its home, which may lie outside the
/// package it was installed as.
fn grok_runs_from_home(executable: &std::path::Path, grok_home: &std::path::Path) -> bool {
    executable
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.eq_ignore_ascii_case("grok"))
        && path_is_within_installation(executable, grok_home)
}

fn path_is_within_installation(path: &std::path::Path, root: &std::path::Path) -> bool {
    let path = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let root = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let path = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let root = root
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    path == root || path.starts_with(&format!("{root}/"))
}

fn select_grok_auth(parsed: &Value) -> Option<GrokAuth> {
    let entries = parsed.as_object()?;
    ordered_grok_auth_entries(entries)
        .into_iter()
        .find_map(|(issuer_key, value)| {
            let token = value.get("key").and_then(Value::as_str)?;
            if token.trim().is_empty() {
                return None;
            }
            Some(GrokAuth {
                issuer_key: issuer_key.clone(),
                access_token: token.to_string(),
                user_id: value
                    .get("user_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                refresh_token: value
                    .get("refresh_token")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                oidc_issuer: value
                    .get("oidc_issuer")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                oidc_client_id: value
                    .get("oidc_client_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                expires_at: value
                    .get("expires_at")
                    .and_then(Value::as_str)
                    .and_then(grok_timestamp),
            })
        })
}

fn ordered_grok_auth_entries(entries: &serde_json::Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut xai = entries
        .iter()
        .filter(|(issuer, _)| is_xai_issuer(issuer))
        .collect::<Vec<_>>();
    xai.sort_by_key(
        |(issuer, _)| match issuer.trim().to_ascii_lowercase().as_str() {
            "https://auth.x.ai::session" => 0,
            "https://auth.x.ai" => 1,
            _ => 2,
        },
    );
    xai.extend(entries.iter().filter(|(issuer, _)| !is_xai_issuer(issuer)));
    xai
}

fn is_xai_issuer(issuer: &str) -> bool {
    let issuer = issuer.trim().to_ascii_lowercase();
    issuer == "https://auth.x.ai"
        || issuer.starts_with("https://auth.x.ai/")
        || issuer.starts_with("https://auth.x.ai::")
}

/// `Ok(None)` when the token was rejected, so the caller can refresh and retry.
async fn fetch_grok_billing(
    client: &reqwest::Client,
    url: &str,
    auth: &GrokAuth,
) -> Result<Option<Value>> {
    let mut request = client
        .get(url)
        .header(AUTHORIZATION, format!("Bearer {}", auth.access_token))
        .header("X-XAI-Token-Auth", "xai-grok-cli")
        .header(ACCEPT, "application/json")
        .timeout(FETCH_TIMEOUT);
    if let Some(user_id) = auth.user_id.as_deref() {
        request = request.header("x-userid", user_id);
    }
    let response = request.send().await?;
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(anyhow!("Grok usage request failed (HTTP {status})"));
    }
    Ok(Some(response.json().await?))
}

async fn refresh_grok_auth(
    client: &reqwest::Client,
    auth_path: &std::path::Path,
    auth: &mut GrokAuth,
    rejected_access_token: bool,
    is_running: impl FnOnce() -> bool,
) -> Result<GrokRefreshOutcome> {
    let _lock = match crate::grok_auth_lock::GrokAuthFileLock::acquire(auth_path) {
        Ok(lock) => lock,
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
            return Ok(GrokRefreshOutcome::SkippedLocked)
        }
        Err(error) => return Err(error.into()),
    };
    let raw = tokio::fs::read_to_string(auth_path).await?;
    let latest: Value = serde_json::from_str(&raw)?;
    let latest_auth =
        select_grok_auth(&latest).ok_or_else(|| anyhow!("Grok auth file has no usable login"))?;
    if !latest_auth.expired()
        && (!rejected_access_token || latest_auth.access_token != auth.access_token)
    {
        *auth = latest_auth;
        return Ok(GrokRefreshOutcome::AlreadyCurrent);
    }
    if latest_auth.issuer_key != auth.issuer_key {
        return Err(anyhow!("Grok auth login changed during refresh"));
    }
    *auth = latest_auth;
    let issuer = auth
        .oidc_issuer
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("Grok auth entry has no OIDC issuer"))?;
    let client_id = auth
        .oidc_client_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("Grok auth entry has no OIDC client id"))?;
    let consumed_refresh = auth
        .refresh_token
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| anyhow!("Grok auth entry has no refresh token"))?;
    let request = client
        .post(format!("{}/oauth2/token", issuer.trim_end_matches('/')))
        .header(ACCEPT, "application/json")
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(serde_urlencoded::to_string([
            ("grant_type", "refresh_token"),
            ("refresh_token", consumed_refresh.as_str()),
            ("client_id", client_id),
        ])?)
        .timeout(FETCH_TIMEOUT);
    if is_running() {
        return Ok(GrokRefreshOutcome::SkippedWhileRunning);
    }
    let response = request.send().await?;
    if !response.status().is_success() {
        return Err(anyhow!(
            "Grok token refresh failed (HTTP {})",
            response.status().as_u16()
        ));
    }
    let body: Value = response.json().await?;
    let access_token = body
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("Grok token refresh response had no access token"))?
        .to_string();
    let rotated_refresh = body
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let expires_at = body
        .get("expires_in")
        .and_then(numeric)
        .map(|seconds| chrono::Utc::now() + chrono::Duration::seconds(seconds as i64));
    match persist_grok_auth(
        &_lock,
        auth_path,
        &auth.issuer_key,
        &consumed_refresh,
        &access_token,
        rotated_refresh.as_deref(),
        expires_at,
    )
    .await?
    {
        true => {
            auth.access_token = access_token;
            if let Some(rotated) = rotated_refresh {
                auth.refresh_token = Some(rotated);
            }
            if expires_at.is_some() {
                auth.expires_at = expires_at;
            }
            Ok(GrokRefreshOutcome::Updated)
        }
        false => {
            let raw = tokio::fs::read_to_string(auth_path).await?;
            let latest: Value = serde_json::from_str(&raw)?;
            let latest_auth = select_grok_auth(&latest)
                .ok_or_else(|| anyhow!("Grok auth file has no usable login"))?;
            if latest_auth.expired() {
                return Err(anyhow!("Grok auth login changed during refresh"));
            }
            *auth = latest_auth;
            Ok(GrokRefreshOutcome::AlreadyCurrent)
        }
    }
}

/// Replaces the stored tokens only while the consumed refresh token is still
/// the persisted one: when the CLI refreshed in parallel it already wrote the
/// newer set, and overwriting it would strand the rotated credentials.
async fn persist_grok_auth(
    _lock: &crate::grok_auth_lock::GrokAuthFileLock,
    auth_path: &std::path::Path,
    issuer_key: &str,
    consumed_refresh: &str,
    access_token: &str,
    refresh_token: Option<&str>,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<bool> {
    let raw = tokio::fs::read_to_string(auth_path).await?;
    let mut parsed: Value = serde_json::from_str(&raw)?;
    let entry = parsed
        .get_mut(issuer_key)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| anyhow!("Grok auth entry disappeared from auth.json"))?;
    if entry.get("refresh_token").and_then(Value::as_str) != Some(consumed_refresh) {
        return Ok(false);
    }
    entry.insert("key".to_string(), json!(access_token));
    if let Some(refresh_token) = refresh_token {
        entry.insert("refresh_token".to_string(), json!(refresh_token));
    }
    if let Some(expires_at) = expires_at {
        entry.insert(
            "expires_at".to_string(),
            json!(expires_at.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)),
        );
    }
    let serialized = serde_json::to_vec_pretty(&parsed)?;
    let parent = auth_path
        .parent()
        .ok_or_else(|| anyhow!("Grok auth file has no parent directory"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    use std::io::Write;
    temporary.write_all(&serialized)?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(auth_path)
        .map_err(|error| anyhow!("Could not safely replace Grok auth file: {}", error.error))?;
    Ok(true)
}

fn grok_timestamp(value: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|value| value.with_timezone(&chrono::Utc))
}

#[cfg(test)]
#[path = "grok_tests.rs"]
mod grok_tests;
