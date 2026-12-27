use alera_core::runtime::{
    RuntimeAgentStatusHookSettings, RuntimeStore, RUNTIME_DATABASE_FILE_NAME,
};
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::path::Path;
use std::time::Duration;

use crate::agent_status::reconcile_agent_integrations;
use crate::cli::{
    RuntimeAction, RuntimeAgentsAction, RuntimeAgentsChangeArgs, RuntimeCommand, RuntimeDirArgs,
};
use crate::runtime_host_client::{HostConnectFailure, RuntimeHostRpcClient, REQUEST_TIMEOUT};

use super::{open_store, print_error, print_value, runtime_dir};

/// Read agent hook flags strictly read-only without running `RuntimeStore::open`
/// or `migrate()`, so `runtime status` never contends for SQLite writes.
async fn read_agent_hooks_readonly(runtime_dir: &Path) -> RuntimeAgentStatusHookSettings {
    let db_path = runtime_dir.join(RUNTIME_DATABASE_FILE_NAME);
    if !db_path.is_file() {
        return RuntimeAgentStatusHookSettings::default();
    }
    let options = SqliteConnectOptions::new()
        .filename(&db_path)
        .read_only(true)
        .create_if_missing(false)
        .busy_timeout(Duration::from_millis(500));
    let Ok(pool) = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
    else {
        return RuntimeAgentStatusHookSettings::default();
    };
    let raw: Option<(String,)> = sqlx::query_as(
        "SELECT value FROM runtimeMetadata WHERE key = 'settings.agents.agentStatusHooks' LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .ok()
    .flatten();
    pool.close().await;
    raw.and_then(|(json,)| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

pub(crate) async fn run_runtime_command(command: RuntimeCommand) -> i32 {
    match command.action {
        RuntimeAction::Status => {
            let runtime_dir = runtime_dir(&command.runtime);
            let deadline_ms = REQUEST_TIMEOUT.as_millis() as u64;
            let (host, hooks) = match RuntimeHostRpcClient::connect_classified(
                &runtime_dir,
                None,
                false,
            )
            .await
            {
                Ok(mut client) => {
                    let status = match client
                        .request_value_with_deadline("status.get", &json!({}), deadline_ms)
                        .await
                    {
                        Ok(status) => status,
                        Err(error) => return print_error(error),
                    };
                    let hooks = client
                        .request_value_with_deadline(
                            "runtimeSettings.get",
                            &json!({}),
                            deadline_ms,
                        )
                        .await
                        .ok()
                        .and_then(|settings| {
                            serde_json::from_value::<RuntimeAgentStatusHookSettings>(
                                settings["agentStatusHooks"].clone(),
                            )
                            .ok()
                        })
                        .unwrap_or_default();
                    (Some(status), hooks)
                }
                Err(HostConnectFailure::NotRunning) => {
                    (None, read_agent_hooks_readonly(&runtime_dir).await)
                }
                Err(error) => return print_error(error),
            };
            let message = match &host {
                Some(status) => {
                    let sessions = status
                        .get("activeSessions")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    format!("runtime host running ({sessions} active session(s))")
                }
                None => "runtime host not running".to_string(),
            };
            let payload = json!({
                "runtimeDir": runtime_dir.display().to_string(),
                "database": runtime_dir.join(RUNTIME_DATABASE_FILE_NAME).display().to_string(),
                "status": "ok",
                "running": host.is_some(),
                "host": host,
                "agentStatusHooks": hooks,
            });
            print_value(&payload, command.output.json, &message);
            0
        }
        RuntimeAction::Start => {
            let runtime_dir = runtime_dir(&command.runtime);
            let mut client =
                match RuntimeHostRpcClient::connect_or_start_persistent(&runtime_dir).await {
                    Ok(client) => client,
                    Err(error) => return print_error(error),
                };
            match client.request_value("status.get", &json!({})).await {
                Ok(status) => print_value(&status, command.output.json, "runtime host started"),
                Err(error) => return print_error(error),
            }
            0
        }
        RuntimeAction::Stop(args) => {
            let runtime_dir = runtime_dir(&command.runtime);
            let Some(mut client) = (match RuntimeHostRpcClient::connect(&runtime_dir).await {
                Ok(client) => client,
                Err(error) => return print_error(error),
            }) else {
                print_value(
                    &json!({ "running": false, "stopped": false }),
                    command.output.json,
                    "no runtime host is running",
                );
                return 0;
            };
            match client
                .request_value("host.shutdown", &json!({ "force": args.force }))
                .await
            {
                Ok(value) => print_value(&value, command.output.json, "runtime host stopped"),
                Err(error) => return print_error(error),
            }
            0
        }
        RuntimeAction::Clear(args) => {
            let runtime_dir = runtime_dir(&command.runtime);
            match crate::runtime_clear::clear_runtime_profile(&runtime_dir, args.force).await {
                Ok(value) => {
                    print_value(&value, command.output.json, "runtime profile cleared");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        RuntimeAction::Agents(agents) => {
            run_runtime_agents_command(&command.runtime, command.output.json, agents.action).await
        }
        RuntimeAction::HistorySync(request) => {
            crate::runtime_history_sync_cli::run(
                &command.runtime,
                command.output.json,
                request.action,
            )
            .await
        }
        RuntimeAction::AgyAccounts(request) => {
            crate::runtime_agy_accounts_cli::run(
                &command.runtime,
                command.output.json,
                request.action,
            )
            .await
        }
        RuntimeAction::OsIdentity => match crate::runtime_os_identity::current_host_os_identity() {
            Ok(identity) => {
                print_value(
                    &serde_json::json!(identity),
                    command.output.json,
                    "Current OS-user identity",
                );
                0
            }
            Err(error) => print_error(format!("Could not read OS identity: {error}")),
        },
        RuntimeAction::CloudServer { action } => {
            match configure_cloud_server(&command.runtime, action).await {
                Ok(value) => {
                    print_value(&value, command.output.json, &value.to_string());
                    0
                }
                Err(error) => print_error(error),
            }
        }
    }
}

async fn configure_cloud_server(
    runtime: &RuntimeDirArgs,
    action: crate::cli::CloudServerAction,
) -> anyhow::Result<Value> {
    use crate::cli::CloudServerAction;
    use crate::terminal_host::alera_account::cloud_base_url::{
        configured_cloud_origin, normalize_cloud_origin, PRIVATE_CLOUD_CONSENT_KEY,
        SERVER_ORIGIN_KEY,
    };
    // A running Host owns the live gate. Never change its endpoint behind
    // its back using the offline metadata path.
    let next = match &action {
        CloudServerAction::Show => None,
        CloudServerAction::Set { origin } => Some(normalize_cloud_origin(origin)?),
        CloudServerAction::Reset => Some(String::new()),
        CloudServerAction::Enable { .. } | CloudServerAction::Disable { .. } => None,
    };
    if let Some(mut client) = RuntimeHostRpcClient::connect(&runtime_dir(runtime)).await? {
        let (request, payload) = match &action {
            CloudServerAction::Show => ("privateCloud.status", json!({})),
            CloudServerAction::Set { .. } => ("privateCloud.setOrigin", json!({"origin":next})),
            CloudServerAction::Reset => ("privateCloud.setOrigin", json!({"origin":null})),
            CloudServerAction::Enable { expected_origin } => (
                "privateCloud.setEnabled",
                json!({"expectedOrigin":expected_origin,"enabled":true}),
            ),
            CloudServerAction::Disable { expected_origin } => (
                "privateCloud.setEnabled",
                json!({"expectedOrigin":expected_origin,"enabled":false}),
            ),
        };
        return client.request_value(request, &payload).await;
    }
    anyhow::ensure!(
        !matches!(
            action,
            CloudServerAction::Enable { .. } | CloudServerAction::Disable { .. }
        ),
        "A running Runtime Host is required for private cloud enable/disable."
    );
    let store = open_store(runtime).await?;
    let saved = match &next {
        Some(value) => {
            store.set_metadata(PRIVATE_CLOUD_CONSENT_KEY, "").await?;
            store.set_metadata(SERVER_ORIGIN_KEY, value).await?;
            Some(value.clone())
        }
        None => store.get_metadata(SERVER_ORIGIN_KEY).await?,
    }
    .filter(|value| !value.is_empty());
    let environment = std::env::var("ALERA_CLOUD_URL").ok();
    let effective = configured_cloud_origin(saved.as_deref(), environment.as_deref())?;
    Ok(
        json!({"configuredOrigin":saved,"nextStartOrigin":effective,"environmentOverride":environment.is_some(),"restartRequired":next.is_some(),"cloudEnabled":false}),
    )
}

async fn run_runtime_agents_command(
    runtime: &RuntimeDirArgs,
    json_output: bool,
    action: RuntimeAgentsAction,
) -> i32 {
    let store = match open_store(runtime).await {
        Ok(store) => store,
        Err(error) => return print_error(error),
    };
    let mut settings = match store.agent_status_hook_settings().await {
        Ok(settings) => settings,
        Err(error) => return print_error(error),
    };
    match action {
        RuntimeAgentsAction::Status => {
            print_value(&settings, json_output, "runtime agent integrations ready");
            0
        }
        RuntimeAgentsAction::Enable(args) => {
            update_runtime_agents(runtime, json_output, &store, &mut settings, args, true).await
        }
        RuntimeAgentsAction::Disable(args) => {
            update_runtime_agents(runtime, json_output, &store, &mut settings, args, false).await
        }
    }
}

async fn update_runtime_agents(
    runtime: &RuntimeDirArgs,
    json_output: bool,
    store: &RuntimeStore,
    settings: &mut RuntimeAgentStatusHookSettings,
    args: RuntimeAgentsChangeArgs,
    enabled: bool,
) -> i32 {
    const SUPPORTED_AGENTS: [&str; 13] = [
        "codex",
        "claude",
        "copilot",
        "cursor",
        "agy",
        "opencode",
        "opencode2",
        "pi",
        "amp",
        "grok",
        "devin",
        "fx",
        "vibe",
    ];
    let agents = if args.all {
        SUPPORTED_AGENTS
            .iter()
            .map(|agent| (*agent).to_string())
            .collect()
    } else {
        args.agents
    };
    for agent in &agents {
        if !settings.set_enabled(agent, enabled) {
            return print_error(format!(
                "Unsupported agent: {agent}. Expected one of: {}.",
                SUPPORTED_AGENTS.join(", ")
            ));
        }
    }
    let runtime_dir = runtime_dir(runtime);
    let integration_warnings = reconcile_agent_integrations(&runtime_dir, settings);
    let value = match RuntimeHostRpcClient::connect(&runtime_dir).await {
        Ok(Some(mut client)) => {
            client
                .request_value(
                    "runtimeSettings.update",
                    &json!({ "agentStatusHooks": settings }),
                )
                .await
        }
        Ok(None) => store
            .set_agent_status_hook_settings(settings)
            .await
            .map(|settings| serde_json::to_value(settings).unwrap_or(Value::Null)),
        Err(error) => Err(error),
    };
    match value {
        Ok(value) => {
            print_value(&value, json_output, "runtime agent integrations updated");
            if integration_warnings.is_empty() {
                0
            } else {
                for warning in integration_warnings {
                    eprintln!("{warning}");
                }
                1
            }
        }
        Err(error) => print_error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn read_agent_hooks_readonly_reads_metadata_without_creating_db() {
        let missing = tempfile::tempdir().unwrap();
        let default_hooks = read_agent_hooks_readonly(missing.path()).await;
        assert!(!missing.path().join(RUNTIME_DATABASE_FILE_NAME).exists());
        assert_eq!(
            serde_json::to_value(&default_hooks).unwrap(),
            serde_json::to_value(RuntimeAgentStatusHookSettings::default()).unwrap()
        );

        let present = tempfile::tempdir().unwrap();
        let db_path = present.path().join(RUNTIME_DATABASE_FILE_NAME);
        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE runtimeMetadata (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
            .execute(&pool)
            .await
            .unwrap();
        let mut expected = RuntimeAgentStatusHookSettings::default();
        expected.set_enabled("claude", false);
        expected.set_enabled("codex", true);
        let encoded = serde_json::to_string(&expected).unwrap();
        sqlx::query(
            "INSERT INTO runtimeMetadata (key, value) VALUES ('settings.agents.agentStatusHooks', ?)",
        )
        .bind(encoded)
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;

        let loaded = read_agent_hooks_readonly(present.path()).await;
        assert_eq!(
            serde_json::to_value(&loaded).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
    }
}
