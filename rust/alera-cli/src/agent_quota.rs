use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use alera_core::agent_descriptor::canonical_agent_id;
use alera_core::process_shell::windowless_async_shell_command;
use alera_core::runtime::RuntimeStore;
use anyhow::{anyhow, Context, Result};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use regex::Regex;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader as AsyncBufReader};
use tokio::sync::Semaphore;

const FETCH_TIMEOUT: Duration = Duration::from_secs(12);
/// Budget for a credential probe that macOS may answer with a keychain access
/// dialog. Nothing here can dismiss that dialog, so a short timeout would kill
/// the probe before the user could allow it and report a signed-in account as
/// signed out.
const KEYCHAIN_TIMEOUT: Duration = Duration::from_secs(15);
const PTY_TIMEOUT: Duration = Duration::from_secs(18);
const PROVIDER_QUOTA_TIMEOUT: Duration = Duration::from_secs(20);
const SESSION_WINDOW_MINUTES: i64 = 300;
const WEEKLY_WINDOW_MINUTES: i64 = 10_080;
const AGENT_QUOTA_CLI_CONCURRENCY: usize = 2;

fn canonical_quota_provider_id(provider: &str) -> &str {
    canonical_agent_id(provider).unwrap_or(provider)
}

fn canonicalize_quota_provider_ids(providers: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    providers
        .into_iter()
        .map(|provider| canonical_quota_provider_id(&provider).to_string())
        .filter(|provider| seen.insert(provider.clone()))
        .collect()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProxyRequest {
    id: i64,
    #[serde(rename = "type")]
    request_type: String,
    #[serde(default)]
    payload: Value,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AgentQuotaFetchRequest {
    #[serde(default)]
    providers: Vec<String>,
    #[serde(default = "default_true")]
    claude_default_enabled: bool,
    #[serde(default)]
    claude_profiles: Vec<ClaudeProfileRequest>,
    #[serde(default)]
    codex_profiles: Vec<CodexProfileRequest>,
    /// Pending AGY registrations; an alias never selects an OS keyring.
    #[serde(default)]
    agy_profiles: Vec<AgyProfileRequest>,
    /// Limits Claude, Codex, and OpenCode to one account. Absent means every
    /// account of the selected providers, which is what a full snapshot sends.
    #[serde(default)]
    account_id: Option<String>,
    #[serde(default)]
    environment_names: EnvironmentNames,
    #[serde(default)]
    environment_values: BTreeMap<String, String>,
    /// Asked for by the user rather than by a timer.
    #[serde(default)]
    manual: bool,
    #[serde(default)]
    grok_executable_path: Option<String>,
    /// Retained for older clients; Claude snapshot never opens a TUI.
    #[serde(default)]
    #[allow(dead_code)]
    allow_cli_fallback: bool,
}

#[derive(Debug, Clone, Default)]
struct QuotaEnvironment {
    overrides: BTreeMap<String, String>,
}

impl QuotaEnvironment {
    fn from_request(request: &AgentQuotaFetchRequest) -> Self {
        let overrides = request
            .environment_values
            .iter()
            .filter(|(name, value)| {
                request.environment_names.contains(name)
                    && !name.trim().is_empty()
                    && !value.trim().is_empty()
            })
            .map(|(name, value)| (name.clone(), value.trim().to_string()))
            .collect();
        Self { overrides }
    }

    async fn value(&self, name: &str) -> Option<String> {
        match environment_secret(name).await {
            Some(value) => Some(value),
            None => self.overrides.get(name).cloned(),
        }
    }

    async fn present(&self, name: &str) -> bool {
        self.value(name).await.is_some()
    }
}

fn default_true() -> bool {
    true
}

fn quota_account_requested(selected: &Option<String>, account: &str) -> bool {
    selected.as_ref().is_none_or(|selected| selected == account)
}

/// AGY's current login is OS-keyring scoped. A different profile id must
/// never return the default login's quota as though it belonged to that id.
/// Per-account AGY fetches require an independently authenticated backend.
fn agy_default_account_requested(selected: &Option<String>) -> bool {
    quota_account_requested(selected, "default")
}

async fn fetch_quota_provider<F>(
    provider: &'static str,
    account_id: String,
    display_name: String,
    timeout: Duration,
    fetch: F,
) -> QuotaSnapshot
where
    F: Future<Output = QuotaSnapshot>,
{
    let started = Instant::now();
    let (snapshot, timed_out) = match tokio::time::timeout(timeout, fetch).await {
        Ok(snapshot) => (snapshot, false),
        Err(_) => (
            QuotaSnapshot::error(
                provider,
                &account_id,
                &display_name,
                "Quota provider request timed out",
            ),
            true,
        ),
    };
    tracing::info!(
        provider,
        elapsed_ms = started.elapsed().as_millis() as u64,
        timed_out,
        status = %snapshot.status,
        "agent quota provider lookup completed"
    );
    snapshot
}

fn spawn_quota_provider<F>(
    tasks: &mut tokio::task::JoinSet<QuotaSnapshot>,
    provider: &'static str,
    account_id: String,
    display_name: String,
    fetch: F,
) where
    F: Future<Output = QuotaSnapshot> + Send + 'static,
{
    tasks.spawn(fetch_quota_provider(
        provider,
        account_id,
        display_name,
        PROVIDER_QUOTA_TIMEOUT,
        fetch,
    ));
}

fn spawn_detached_quota_provider<F>(
    tasks: &mut tokio::task::JoinSet<QuotaSnapshot>,
    provider: &'static str,
    account_id: String,
    display_name: String,
    fetch: F,
) where
    F: Future<Output = QuotaSnapshot> + Send + 'static,
{
    tasks.spawn(fetch_quota_provider_detached(
        provider,
        account_id,
        display_name,
        PROVIDER_QUOTA_TIMEOUT,
        fetch,
    ));
}

async fn fetch_quota_provider_detached<F>(
    provider: &'static str,
    account_id: String,
    display_name: String,
    timeout: Duration,
    fetch: F,
) -> QuotaSnapshot
where
    F: Future<Output = QuotaSnapshot> + Send + 'static,
{
    let started = Instant::now();
    let task = tokio::spawn(fetch);
    let (snapshot, timed_out) = match tokio::time::timeout(timeout, task).await {
        Ok(Ok(snapshot)) => (snapshot, false),
        Ok(Err(_)) => (
            QuotaSnapshot::error(
                provider,
                &account_id,
                &display_name,
                "Quota provider lookup failed",
            ),
            false,
        ),
        // Dropping a JoinHandle detaches its task. Grok can rotate its refresh
        // token, so it must finish persisting even after this reply times out.
        Err(_) => (
            QuotaSnapshot::error(
                provider,
                &account_id,
                &display_name,
                "Quota provider request timed out",
            ),
            true,
        ),
    };
    tracing::info!(
        provider,
        elapsed_ms = started.elapsed().as_millis() as u64,
        timed_out,
        status = %snapshot.status,
        "agent quota provider lookup completed"
    );
    snapshot
}

fn spawn_permitted_quota_provider<F, Fut>(
    tasks: &mut tokio::task::JoinSet<QuotaSnapshot>,
    permits: Arc<Semaphore>,
    provider: &'static str,
    account_id: String,
    display_name: String,
    fetch: F,
) where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = QuotaSnapshot> + Send + 'static,
{
    tasks.spawn(async move {
        let _permit = permits.acquire_owned().await.ok();
        fetch_quota_provider(
            provider,
            account_id,
            display_name,
            PROVIDER_QUOTA_TIMEOUT,
            fetch(),
        )
        .await
    });
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeProfileRequest {
    alias: String,
    profile: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodexProfileRequest {
    alias: String,
    profile: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AgyProfileRequest {
    alias: String,
    account_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct EnvironmentNames {
    kimi_api_key: String,
    zai_api_key: String,
    zai_base_url: String,
    minimax_api_key: String,
    minimax_api_host: String,
}

impl Default for EnvironmentNames {
    fn default() -> Self {
        Self {
            kimi_api_key: KIMI_API_KEY_ENV.to_string(),
            zai_api_key: "ZAI_API_KEY".to_string(),
            zai_base_url: "ZAI_BASE_URL".to_string(),
            minimax_api_key: "MINIMAX_API_KEY".to_string(),
            minimax_api_host: "MINIMAX_API_HOST".to_string(),
        }
    }
}

impl EnvironmentNames {
    fn contains(&self, candidate: &str) -> bool {
        [
            &self.kimi_api_key,
            &self.zai_api_key,
            &self.zai_base_url,
            &self.minimax_api_key,
            &self.minimax_api_host,
        ]
        .iter()
        .any(|name| name.as_str() == candidate)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuotaWindow {
    label: String,
    used_percent: f64,
    window_minutes: Option<i64>,
    resets_at: Option<i64>,
    reset_description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuotaBucket {
    name: String,
    used_percent: f64,
    window_minutes: Option<i64>,
    resets_at: Option<i64>,
    reset_description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CodexResetCredits {
    available_count: i64,
    total_earned_count: Option<i64>,
    next_expires_at: Option<i64>,
    offer_revision: String,
    can_consume: bool,
}

pub(crate) async fn run_runtime_proxy() -> i32 {
    let store = RuntimeStore::open(&crate::runtime_dir(&crate::cli::RuntimeDirArgs {
        runtime_dir: None,
    }))
    .await;
    let stdin = tokio::io::stdin();
    let mut lines = AsyncBufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();
    while let Ok(Some(line)) = lines.next_line().await {
        let response = match serde_json::from_str::<ProxyRequest>(&line) {
            Ok(request) => handle_proxy_request(request, store.as_ref().ok()).await,
            Err(error) => json!({
                "id": Value::Null,
                "ok": false,
                "error": format!("Invalid runtime proxy request: {error}"),
            }),
        };
        let mut encoded = match serde_json::to_vec(&response) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("runtime proxy response serialization failed: {error}");
                return 1;
            }
        };
        encoded.push(b'\n');
        if stdout.write_all(&encoded).await.is_err() || stdout.flush().await.is_err() {
            return 1;
        }
    }
    0
}

async fn handle_proxy_request(request: ProxyRequest, store: Option<&RuntimeStore>) -> Value {
    let result = match request.request_type.as_str() {
        "agentQuota.fetch" => fetch_agent_quotas(request.payload).await,
        "agentUsage.fetch" => fetch_agent_usage(request.payload).await,
        "agentQuota.fetchClaudeTui" => fetch_claude_tui_proxy(request.payload).await,
        "agentQuota.consumeCodexResetCredit" => match store {
            Some(store) => consume_codex_reset_credit(store, request.payload).await,
            None => Err(anyhow!(
                "Codex reset attempt storage is unavailable in this runtime"
            )),
        },
        other => Err(anyhow!("Unsupported runtime proxy request: {other}")),
    };
    match result {
        Ok(payload) => json!({ "id": request.id, "ok": true, "payload": payload }),
        Err(error) => json!({
            "id": request.id,
            "ok": false,
            "error": redact_error(&error.to_string()),
        }),
    }
}

async fn fetch_claude_tui_proxy(payload: Value) -> Result<Value> {
    let account_id = payload
        .get("accountId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("accountId must be a non-empty string"))?;
    let display_name = payload
        .get("displayName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(account_id);
    let snapshot = fetch_claude_tui(account_id, display_name).await;
    Ok(json!({
        "snapshot": snapshot.clone(),
        "snapshots": [snapshot],
        "environment": {},
    }))
}

pub(crate) async fn fetch_agent_quotas(payload: Value) -> Result<Value> {
    let request: AgentQuotaFetchRequest =
        serde_json::from_value(payload).context("Invalid agent quota request")?;
    let environment = QuotaEnvironment::from_request(&request);
    let providers = if request.providers.is_empty() {
        vec![
            "claude".to_string(),
            "codex".to_string(),
            "kimi".to_string(),
            "grok".to_string(),
            "cursor".to_string(),
            "agy".to_string(),
            "minimax".to_string(),
            "zai".to_string(),
            "devin".to_string(),
            "opencode".to_string(),
            "vibe".to_string(),
        ]
    } else {
        canonicalize_quota_provider_ids(request.providers)
    };

    let selected_account = request
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let cli_permits = Arc::new(Semaphore::new(AGENT_QUOTA_CLI_CONCURRENCY));
    let mut tasks = tokio::task::JoinSet::new();
    let mut pending_agy = Vec::new();
    for provider in providers {
        match provider.as_str() {
            "claude" => {
                if request.claude_default_enabled
                    && quota_account_requested(&selected_account, "default")
                {
                    spawn_quota_provider(
                        &mut tasks,
                        "claude",
                        "default".to_string(),
                        "Claude".to_string(),
                        fetch_claude(None),
                    );
                }
                for profile in &request.claude_profiles {
                    if !quota_account_requested(&selected_account, &profile.profile) {
                        continue;
                    }
                    let profile = profile.clone();
                    let account_id = profile.profile.clone();
                    let display_name = profile.alias.clone();
                    spawn_quota_provider(
                        &mut tasks,
                        "claude",
                        account_id,
                        display_name,
                        async move { fetch_claude(Some(&profile)).await },
                    );
                }
            }
            "codex" => {
                if quota_account_requested(&selected_account, "default") {
                    spawn_permitted_quota_provider(
                        &mut tasks,
                        Arc::clone(&cli_permits),
                        "codex",
                        "default".to_string(),
                        "Codex".to_string(),
                        fetch_codex,
                    );
                }
                for profile in &request.codex_profiles {
                    if !quota_account_requested(&selected_account, &profile.profile) {
                        continue;
                    }
                    let profile = profile.clone();
                    let account_id = profile.profile.clone();
                    let display_name = profile.alias.clone();
                    spawn_permitted_quota_provider(
                        &mut tasks,
                        Arc::clone(&cli_permits),
                        "codex",
                        account_id,
                        display_name,
                        move || async move { fetch_codex_profile(&profile).await },
                    );
                }
            }
            "kimi" => {
                let names = request.environment_names.clone();
                let environment = environment.clone();
                spawn_quota_provider(
                    &mut tasks,
                    "kimi",
                    "default".to_string(),
                    "Kimi".to_string(),
                    async move { fetch_kimi(&names, &environment).await },
                );
            }
            "grok" => {
                let executable = request.grok_executable_path.clone();
                spawn_detached_quota_provider(
                    &mut tasks,
                    "grok",
                    "default".to_string(),
                    "Grok Build".to_string(),
                    async move { fetch_grok(executable.as_deref().map(std::path::Path::new)).await },
                );
            }
            "cursor" => {
                spawn_quota_provider(
                    &mut tasks,
                    "cursor",
                    "default".to_string(),
                    "Cursor".to_string(),
                    fetch_cursor(),
                );
            }
            "agy" => {
                if agy_default_account_requested(&selected_account) {
                    spawn_permitted_quota_provider(
                        &mut tasks,
                        Arc::clone(&cli_permits),
                        "agy",
                        "default".to_string(),
                        "Antigravity".to_string(),
                        {
                            let manual = request.manual;
                            move || fetch_agy_tui(manual)
                        },
                    );
                }
                for profile in &request.agy_profiles {
                    if !quota_account_requested(&selected_account, &profile.account_id)
                        || profile.account_id == "default"
                        || profile.account_id.is_empty()
                        || profile.account_id.len() > 64
                        || !profile
                            .account_id
                            .chars()
                            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
                    {
                        continue;
                    }
                    let mut unavailable = QuotaSnapshot::unavailable(
                        "agy",
                        &profile.account_id,
                        &profile.alias,
                        "Independent Google login is not yet verified; this account cannot be queried or launched",
                    );
                    // A permanent identity gate is not a transient upstream
                    // quota failure. Never revive a prior reading as stale.
                    unavailable.data_quality = Some("identity-unverified".into());
                    pending_agy.push(unavailable);
                }
            }
            "minimax" => {
                let names = request.environment_names.clone();
                let environment = environment.clone();
                spawn_quota_provider(
                    &mut tasks,
                    "minimax",
                    "default".to_string(),
                    "MiniMax".to_string(),
                    async move { fetch_minimax(&names, &environment).await },
                );
            }
            "zai" => {
                let names = request.environment_names.clone();
                let environment = environment.clone();
                spawn_quota_provider(
                    &mut tasks,
                    "zai",
                    "default".to_string(),
                    "Z.ai".to_string(),
                    async move { fetch_zai(&names, &environment).await },
                );
            }
            "devin" => {
                spawn_quota_provider(
                    &mut tasks,
                    "devin",
                    "default".to_string(),
                    "Devin".to_string(),
                    fetch_devin(),
                );
            }
            "vibe" => {
                spawn_permitted_quota_provider(
                    &mut tasks,
                    Arc::clone(&cli_permits),
                    "vibe",
                    "default".to_string(),
                    "Vibe".to_string(),
                    fetch_vibe,
                );
            }
            "opencode" => {
                for account in ["go", "zen"] {
                    if !quota_account_requested(&selected_account, account) {
                        continue;
                    }
                    let account = account.to_string();
                    let (provider, display_name) = if account == "go" {
                        ("opencode-go", "OpenCode Go")
                    } else {
                        ("opencode", "OpenCode Zen")
                    };
                    spawn_quota_provider(
                        &mut tasks,
                        provider,
                        account.clone(),
                        display_name.to_string(),
                        async move { fetch_opencode_snapshot(&account).await },
                    );
                }
            }
            _ => {}
        }
    }
    let mut snapshots = pending_agy;
    while let Some(result) = tasks.join_next().await {
        if let Ok(snapshot) = result {
            snapshots.push(snapshot);
        }
    }
    snapshots.sort_by(|left, right| {
        left.provider
            .cmp(&right.provider)
            .then(left.account_id.cmp(&right.account_id))
    });

    let mut environment_presence = BTreeMap::new();
    for name in [
        &request.environment_names.kimi_api_key,
        &request.environment_names.zai_api_key,
        &request.environment_names.zai_base_url,
        &request.environment_names.minimax_api_key,
        &request.environment_names.minimax_api_host,
    ] {
        let present = environment.present(name).await;
        environment_presence.insert(name.clone(), present);
    }
    let environment = environment_presence;
    Ok(json!({ "snapshots": snapshots, "environment": environment }))
}

include!("agent_quota/claude.rs");
include!("agent_quota/agy_local_auth.rs");
include!("agent_quota/quota_retry_delay.rs");
include!("agent_quota/tui.rs");
include!("agent_quota/codex.rs");
include!("agent_quota/codex_accounts.rs");
include!("agent_quota/codex_reset_store.rs");
include!("agent_quota/grok.rs");
include!("agent_quota/cursor.rs");
include!("agent_quota/kimi.rs");
include!("agent_quota/devin.rs");
include!("agent_quota/plans.rs");
include!("agent_quota/quota_snapshot.rs");
include!("agent_quota/opencode.rs");
include!("agent_quota/vibe.rs");
include!("agent_quota/dispatch_reading.rs");
include!("agent_quota/quota_pace.rs");
include!("agent_quota/quota_previous_periods.rs");
include!("agent_quota/quota_exchange.rs");
include!("agent_quota/quota_plan.rs");
include!("agent_quota/quota_work.rs");
include!("agent_quota/quota_forecast.rs");
include!("agent_quota/quota_short_forecast.rs");
include!("agent_quota/quota_calibration.rs");
include!("agent_quota/quota_backtest.rs");
include!("agent_quota/quota_backtest_tests.rs");
mod usage;
pub(crate) use usage::{
    fetch_agent_usage, fetch_native_usage_profiles, read_session_use, read_turn_tokens,
    AccountRise, QuotaRise, SessionUse, TurnReadResult, TurnTokens,
};

fn numeric(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|raw| raw.parse::<f64>().ok()))
}

fn parse_timestamp_millis(value: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|date| date.timestamp_millis())
}

fn normalize_timestamp_millis(value: i64) -> i64 {
    if value < 10_000_000_000 {
        value * 1000
    } else {
        value
    }
}

fn strip_terminal_sequences(value: &str) -> String {
    let ansi = Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*(?:\x07|\x1b\\))").unwrap();
    let controls = Regex::new(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]").unwrap();
    controls
        .replace_all(&ansi.replace_all(value, ""), "")
        .to_string()
}

async fn environment_secret(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return None;
    }
    let value = shell_environment_value(name).await?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// One variable as the user's shell sees it.
///
/// A quota lookup runs inside the sidecar, which a GUI launch starts with a
/// minimal environment, so reading the process environment alone would miss
/// every override the user exported from their shell rc files. A terminal tab
/// in the same app sees them because the shell sources those files itself.
async fn shell_environment_value(name: &str) -> Option<String> {
    crate::login_shell_environment::login_shell_variable(name).await
}

fn home_dir() -> Option<PathBuf> {
    crate::user_home::home_dir()
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn redact_error(value: &str) -> String {
    let bearer = Regex::new(r"(?i)bearer\s+[A-Za-z0-9._~+/=-]+").unwrap();
    let secret = Regex::new(r"(?i)(sk-[A-Za-z0-9_-]{8,}|[A-Za-z0-9_-]{32,})").unwrap();
    secret
        .replace_all(
            &bearer.replace_all(value, "Bearer [redacted]"),
            "[redacted]",
        )
        .to_string()
}

#[cfg(test)]
mod tests;
