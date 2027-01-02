//! Private server and operator CLI, independent of the database driver.
//! No Cloudflare, FCM or KMS configuration is needed for this mode.
use crate::account_admin::AdminAction;
use crate::{
    api_models::ProviderKind,
    auth::TokenService,
    config::{github_config_with_credentials, google_config_with_credentials},
    database::{DatabaseDriver, StartupSelection},
    external_oauth::ExternalSettings,
    mcp_relay::McpAccess,
    mobile_relay::Role,
    oauth::{HttpOAuthProvider, OAuthProvider, OAuthProviderRegistry},
    private_postgres_store::PrivatePostgresStore,
    signing::LocalEd25519Signer,
    sqlite_store::SqliteStore,
};
use anyhow::{bail, ensure, Context};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{sqlite::SqliteConnectOptions, Connection, SqliteConnection};
use std::{
    env,
    io::Read,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use url::{Host, Url};
use uuid::Uuid;

#[path = "private_backup_schedule.rs"]
mod backup_schedule;
#[path = "private_migration.rs"]
mod migration;
#[path = "private_postgres_backup.rs"]
mod postgres_backup;
#[path = "private_postgres_backup_tool.rs"]
mod postgres_backup_tool;
#[path = "private_postgres_restore.rs"]
mod postgres_restore;
#[path = "private_sqlite_backup.rs"]
mod sqlite_backup;
enum BackupSchedule {
    Sqlite(backup_schedule::Schedule),
    Postgres(postgres_backup::Schedule),
}
impl BackupSchedule {
    fn health(&self) -> backup_health::Tracker {
        match self {
            Self::Sqlite(s) => s.health(),
            Self::Postgres(s) => s.health(),
        }
    }
    fn spawn(
        self,
    ) -> (
        tokio::sync::oneshot::Sender<()>,
        tokio::task::JoinHandle<()>,
    ) {
        match self {
            Self::Sqlite(s) => s.spawn(),
            Self::Postgres(s) => s.spawn(),
        }
    }
}
#[path = "private_admin_console.rs"]
mod admin_console;
#[path = "private_backup_health.rs"]
mod backup_health;
#[path = "private_diagnostics_dashboard.rs"]
mod diagnostics_dashboard;
#[path = "private_diagnostics_overview.rs"]
mod diagnostics_overview;
#[path = "private_live_diagnostics.rs"]
mod live_diagnostics;
#[path = "private_maintenance_history.rs"]
mod maintenance_history;
#[path = "private_maintenance_jobs.rs"]
mod maintenance_jobs;
#[path = "private_offline_fence.rs"]
mod offline_fence;
#[path = "private_resource_health.rs"]
mod resource_health;
#[path = "private_settings.rs"]
mod settings;
#[path = "private_store.rs"]
mod storage;
#[path = "private_supervisor.rs"]
mod supervisor;
#[path = "private_supervisor_profile.rs"]
mod supervisor_profile;
#[path = "private_supervisor_recovery.rs"]
mod supervisor_recovery;
#[cfg(test)]
#[path = "private_test_directory.rs"]
mod test_directory;
#[path = "private_web_admin.rs"]
mod web_admin;
use storage::PrivateStore;

const HELP: &str = "alera-cloud private init
alera-cloud private serve
alera-cloud private status
alera-cloud private history
alera-cloud private dashboard <new-html-path>
alera-cloud private watch (local live terminal)
alera-cloud private backups
alera-cloud private manage (local interactive terminal)
alera-cloud private web-admin (separate operator HTTP listener)
alera-cloud private maintenance-init (initialize opt-in offline fence)
alera-cloud private maintenance-status (observational fence status)
alera-cloud private maintenance-job-status (durable job state, including offline)
alera-cloud private maintenance-run <job-uuid> confirm-offline-backed-up
alera-cloud private maintenance-review <job-uuid> confirm-reviewed
alera-cloud private supervise (opt-in native two-service supervisor)
alera-cloud private supervisor-status
alera-cloud private supervisor-restart <generation-uuid> confirm-restart
alera-cloud private supervisor-maintain <generation-uuid> <job-uuid> confirm-offline-backed-up
alera-cloud private supervisor-switch <generation-uuid> <job-uuid> confirm-cutover-backed-up
alera-cloud private supervisor-recover-active <generation-uuid> <active-job-uuid> confirm-reviewed-target
alera-cloud private supervisor-rollback <generation-uuid> <active-job-uuid> confirm-unopened-isolated
alera-cloud private supervisor-acknowledge <generation-uuid> confirm-reviewed
alera-cloud private account-add <email> <google|github> <provider-subject>
alera-cloud private local-account-add <email> (password from stdin)
alera-cloud private account-link <account-uuid> <google|github> <provider-subject>
alera-cloud private accounts
alera-cloud private devices <account-uuid>
alera-cloud private device-policy <account-uuid> <runtime|mobile> <device-id> <off|relay|read|full>
alera-cloud private device-revoke <account-uuid> <runtime|mobile> <device-id>
alera-cloud private account-revoke <account-uuid>
alera-cloud private account-admin <account-uuid> <on|off> (who may manage accounts in the apps)
alera-cloud private oauth-client-add <name> <redirect-uri> [<redirect-uri>...] (the secret is shown once)
alera-cloud private oauth-client-list
alera-cloud private oauth-client-revoke <client-id>
alera-cloud private oauth-grant-list <account-uuid>
alera-cloud private oauth-grant-revoke <grant-uuid>
alera-cloud private backup-sqlite <new-backup-path>
alera-cloud private verify-sqlite-backup <backup-path>
alera-cloud private backup-postgres (configured archive repository)
alera-cloud private verify-postgres-backup <postgres:snapshot-uuid>
alera-cloud private restore-sqlite <backup-path> confirm-offline
alera-cloud private migrate-from-sqlite <source-path> <dry-run|confirm-offline>
alera-cloud private migrate-from-postgres <dry-run|confirm-offline> (source URL via ALERA_MIGRATION_SOURCE_POSTGRES_URL_FILE)

Select DATABASE_DRIVER=sqlite (default) or postgres in private mode.\nSQLite requires ALERA_SQLITE_PATH or a SQLite DATABASE_URL; PostgreSQL requires a dedicated PostgreSQL DATABASE_URL.
serve also requires ALERA_PUBLIC_BASE_URL, ALERA_SIGNING_KEY_ID,
ALERA_SIGNING_SEED_B64URL (or ALERA_SIGNING_SEED_B64URL_FILE) and
at least one configured OAuth provider or an existing local account. OAuth secrets also accept a _FILE variable.
ALERA_BIND defaults to 127.0.0.1:6769 (loopback only).";

fn required(name: &str) -> anyhow::Result<String> {
    let value = env::var(name).with_context(|| format!("{name} is required"))?;
    ensure!(!value.trim().is_empty(), "{name} must not be empty");
    Ok(value)
}
fn database_path() -> anyhow::Result<PathBuf> {
    crate::database::sqlite_path_from_env()
}
// Keep secret values out of Compose interpolation, process arguments and
// configuration errors. A file is read only if explicitly configured.
fn secret_from_sources(
    name: &str,
    value: Option<String>,
    path: Option<&Path>,
) -> anyhow::Result<Option<String>> {
    let value = value.filter(|value| !value.is_empty());
    let path = path.filter(|path| !path.as_os_str().is_empty());
    ensure!(
        value.is_none() || path.is_none(),
        "set either {name} or {name}_FILE, not both"
    );
    let secret = match (value, path) {
        (Some(value), None) => value,
        (None, Some(path)) => {
            let file = std::fs::File::open(path).with_context(|| format!("read {name}_FILE"))?;
            ensure!(
                file.metadata()?.is_file(),
                "{name}_FILE must be a regular file"
            );
            let mut bytes = Vec::new();
            file.take(8193).read_to_end(&mut bytes)?;
            ensure!(bytes.len() <= 8192, "{name}_FILE is too large");
            let value =
                String::from_utf8(bytes).with_context(|| format!("{name}_FILE must be UTF-8"))?;
            value.trim_end_matches(['\r', '\n']).to_owned()
        }
        (None, None) => return Ok(None),
        _ => unreachable!(),
    };
    ensure!(
        !secret.trim().is_empty() && secret.len() <= 8192 && !secret.chars().any(char::is_control),
        "{name} must be a nonempty single-line secret"
    );
    Ok(Some(secret))
}

fn optional_value(name: &str) -> anyhow::Result<Option<String>> {
    if let Some(value) = settings::startup_value(name) {
        return Ok(Some(value));
    }
    match env::var(name) {
        Ok(value) => Ok(Some(value).filter(|value| !value.is_empty())),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(_) => bail!("{name} must be valid UTF-8"),
    }
}

fn configured_secret(name: &str) -> anyhow::Result<Option<String>> {
    let file = env::var_os(format!("{name}_FILE")).map(PathBuf::from);
    secret_from_sources(name, optional_value(name)?, file.as_deref())
}

fn valid(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.trim() == value
        && !value.chars().any(char::is_control)
}
fn account_id(value: &str) -> anyhow::Result<Uuid> {
    let id = Uuid::parse_str(value).context("invalid account UUID")?;
    ensure!(!id.is_nil(), "invalid account UUID");
    Ok(id)
}
fn role(value: &str) -> anyhow::Result<Role> {
    match value {
        "runtime" => Ok(Role::Runtime),
        "mobile" => Ok(Role::Mobile),
        _ => bail!("expected runtime or mobile"),
    }
}
fn policy(value: &str) -> anyhow::Result<(bool, McpAccess)> {
    match value {
        "off" => Ok((false, McpAccess::Off)),
        "relay" => Ok((true, McpAccess::Off)),
        "read" => Ok((true, McpAccess::Read)),
        "full" => Ok((true, McpAccess::Full)),
        _ => bail!("expected off, relay, read or full"),
    }
}
fn public_urls(value: &str) -> anyhow::Result<(String, Url)> {
    let url = Url::parse(value).context("invalid ALERA_PUBLIC_BASE_URL")?;
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(host)) => host == "localhost",
        None => false,
    };
    ensure!(
        url.host().is_some()
            && (url.scheme() == "https" || (url.scheme() == "http" && loopback))
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path() == "/",
        "ALERA_PUBLIC_BASE_URL must be an HTTPS origin (HTTP only on loopback)"
    );
    let issuer = url.as_str().trim_end_matches('/').to_owned();
    let mut relay = url.clone();
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    relay
        .set_scheme(scheme)
        .map_err(|_| anyhow::anyhow!("invalid relay scheme"))?;
    relay.set_path("/v1/relay");
    Ok((issuer, relay))
}
async fn existing_store(path: &Path) -> anyhow::Result<SqliteStore> {
    ensure!(
        path.is_file(),
        "SQLite database does not exist; run private init first"
    );
    // Check the first migration in read-only mode before running migrations.
    // This prevents accidentally treating a desktop or unrelated DB as ours.
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .create_if_missing(false)
        .busy_timeout(Duration::from_secs(5));
    let mut conn = SqliteConnection::connect_with(&options)
        .await
        .context("inspect private database")?;
    let private:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM _sqlx_migrations WHERE version=1 AND description='relay storage' AND success=1)")
        .fetch_one(&mut conn).await.context("not an initialized private cloud database")?;
    conn.close().await?;
    ensure!(private, "not an initialized private cloud database");
    Ok(SqliteStore::open(path).await?)
}
async fn init(path: &Path) -> anyhow::Result<()> {
    // Never truncate or overwrite an existing file.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(path)
        .context("create new private database (parent directory must exist)")?;
    drop(file);
    let store = SqliteStore::open(path).await.context(
        "initialize private database; inspect the newly created file if initialization fails",
    )?;
    store.close().await;
    println!("Private SQLite database initialized.");
    Ok(())
}
type Provider = Arc<dyn OAuthProvider>;

/// The providers whose client ID and secret are set under these names.
fn identity_providers(names: [&str; 4]) -> anyhow::Result<Vec<Provider>> {
    let [google_id, google_secret, github_id, github_secret] = names;
    let mut providers: Vec<Arc<dyn OAuthProvider>> = Vec::new();
    for (kind, id, secret) in [
        (ProviderKind::Google, google_id, google_secret),
        (ProviderKind::Github, github_id, github_secret),
    ] {
        let client_id = optional_value(id)?;
        let client_secret = configured_secret(secret)?;
        if client_id.is_some() || client_secret.is_some() {
            let client_id = client_id.context(format!("{id} is required for this provider"))?;
            ensure!(valid(&client_id, 2048), "invalid {id}");
            let client_secret =
                client_secret.context(format!("{secret} or its _FILE is required"))?;
            let cfg = match kind {
                ProviderKind::Google => google_config_with_credentials(client_id, client_secret)?,
                ProviderKind::Github => github_config_with_credentials(client_id, client_secret)?,
            };
            providers.push(Arc::new(HttpOAuthProvider::new(
                kind,
                cfg,
                Duration::from_secs(15),
            )?));
        }
    }
    Ok(providers)
}

/// `None`, the default, mounts no OAuth route at all.
fn external_settings() -> anyhow::Result<Option<ExternalSettings>> {
    match optional_value("ALERA_EXTERNAL_OAUTH")?.as_deref() {
        None | Some("disabled") => return Ok(None),
        Some("enabled") => {}
        Some(_) => bail!("ALERA_EXTERNAL_OAUTH must be enabled or disabled"),
    }
    let providers = identity_providers([
        "ALERA_EXTERNAL_OAUTH_GOOGLE_CLIENT_ID",
        "ALERA_EXTERNAL_OAUTH_GOOGLE_CLIENT_SECRET",
        "ALERA_EXTERNAL_OAUTH_GITHUB_CLIENT_ID",
        "ALERA_EXTERNAL_OAUTH_GITHUB_CLIENT_SECRET",
    ])?;
    let registry = OAuthProviderRegistry::new(providers);
    Ok(Some(ExternalSettings {
        google: registry.get(ProviderKind::Google).is_ok(),
        github: registry.get(ProviderKind::Github).is_ok(),
        providers: registry,
    }))
}

async fn serve<S: PrivateStore>(
    store: S,
    backup_schedule: Option<BackupSchedule>,
) -> anyhow::Result<()> {
    let bind: SocketAddr = env::var("ALERA_BIND")
        .unwrap_or_else(|_| "127.0.0.1:6769".into())
        .parse()
        .context("invalid ALERA_BIND")?;
    ensure!(
        bind.ip().is_loopback(),
        "private server binds only to loopback; use a trusted TLS reverse proxy"
    );
    let (issuer, relay) = public_urls(&required("ALERA_PUBLIC_BASE_URL")?)?;
    if let Ok(configured) = env::var("ALERA_ISSUER") {
        ensure!(
            configured == issuer,
            "ALERA_ISSUER must equal the configured public origin"
        );
    }
    let kid = required("ALERA_SIGNING_KEY_ID")?;
    ensure!(valid(&kid, 128), "invalid signing key ID");
    let signer = Arc::new(LocalEd25519Signer::from_seed_b64url(
        kid,
        &configured_secret("ALERA_SIGNING_SEED_B64URL")?
            .context("ALERA_SIGNING_SEED_B64URL or its _FILE is required")?,
    )?);
    let tokens = TokenService::new(signer, issuer, "alera-cloud".into())
        .with_private_access_lifetime(
            settings::number("ALERA_PRIVATE_ACCESS_TOKEN_SECONDS")? as i64
        )?;
    let providers = identity_providers([
        "ALERA_GOOGLE_CLIENT_ID",
        "ALERA_GOOGLE_CLIENT_SECRET",
        "ALERA_GITHUB_CLIENT_ID",
        "ALERA_GITHUB_CLIENT_SECRET",
    ])?;
    ensure!(
        !providers.is_empty() || crate::local_credentials::has_live_accounts(&store).await?,
        "configure an OAuth provider or create a local account"
    );
    let trust_local_proxy = match optional_value("ALERA_PRIVATE_PROXY_SOURCE")?.as_deref() {
        None | Some("direct") => false,
        Some("local") => true,
        Some(_) => bail!("ALERA_PRIVATE_PROXY_SOURCE must be direct or local"),
    };
    let monitor = crate::mcp_websocket::RelayMonitor::new(settings::number(
        "ALERA_PRIVATE_SOCKET_LIMIT",
    )? as usize)
    .with_idle_limit(Duration::from_secs(settings::number(
        "ALERA_PRIVATE_IDLE_SECONDS",
    )?));
    let app = store.router(
        tokens,
        OAuthProviderRegistry::new(providers),
        relay,
        trust_local_proxy,
        monitor.clone(),
        external_settings()?,
    )?;
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .with_context(|| format!("bind {bind}"))?;
    store.cleanup().await?;
    let diagnostics_task = live_diagnostics::Writer::from_env(store.driver(), bind)?
        .map(|writer| {
            writer.with_backup_health(backup_schedule.as_ref().map(BackupSchedule::health))
        })
        .map(|writer| writer.spawn(monitor));
    let maintenance = store.spawn_cleanup();
    let backup_task = backup_schedule.map(BackupSchedule::spawn);
    tracing::info!(address=%listener.local_addr()?, storage=store.driver().as_str(), "Alera private server listening");
    let listener = crate::private_listener::BoundedListener::new(
        listener,
        settings::number("ALERA_PRIVATE_TCP_LIMIT")? as usize,
    );
    let result = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<crate::private_listener::PrivatePeer>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await;
    maintenance.abort();
    let _ = maintenance.await;
    if let Some((stop, task)) = diagnostics_task {
        let _ = stop.send(());
        let _ = task.await;
    }
    if let Some((stop, task)) = backup_task {
        let _ = stop.send(());
        // Do not cancel an in-progress SQLite snapshot on graceful shutdown.
        let _ = task.await;
    }
    result?;
    Ok(())
}

async fn shutdown_signal() {
    tokio::select! {
        _ = os_shutdown_signal() => {}
        _ = supervisor::child_shutdown() => {}
    }
}

async fn os_shutdown_signal() {
    #[cfg(unix)]
    {
        if let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

async fn add_account<S: PrivateStore>(
    store: &S,
    email: &str,
    provider: &str,
    subject: &str,
) -> anyhow::Result<Uuid> {
    ensure!(
        valid(email, 320)
            && email.contains('@')
            && matches!(provider, "google" | "github")
            && valid(subject, 512),
        "invalid account identity"
    );
    let id = Uuid::new_v4();
    store
        .add_identity_account(id, email, provider, subject)
        .await?;
    Ok(id)
}
async fn admin<S: PrivateStore>(store: &S, args: &[String]) -> anyhow::Result<serde_json::Value> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["status"] => admin_console::status(store).await,
        ["backups"] => admin_console::backups(store.driver()),
        ["account-add", email, provider, subject] => {
            Ok(json!({"accountId":add_account(store,email,provider,subject).await?}))
        }
        ["local-account-add", email] => {
            // The password is never a command-line argument or environment variable.
            let mut password = String::new();
            std::io::stdin().take(1027).read_to_string(&mut password)?;
            ensure!(password.len() < 1027, "password input exceeds the limit");
            if password.ends_with('\n') {
                password.pop();
                if password.ends_with('\r') {
                    password.pop();
                }
            }
            Ok(json!({"accountId":crate::local_credentials::add(store, email, password).await?}))
        }
        ["account-link", account, provider, subject] => {
            store.link(account_id(account)?, provider, subject).await?;
            Ok(json!({"linked":true}))
        }
        ["accounts"] => {
            let rows = store.accounts().await?;
            let admins = store.admin_ids().await?;
            Ok(json!(rows
                .into_iter()
                .map(|(id, email, revoked)| json!({"id":id,"email":email,"revokedAt":revoked,
                    "admin":admins.contains(&id)}))
                .collect::<Vec<_>>()))
        }
        ["devices", account] => {
            let id = account_id(account)?;
            let rows = store.devices(id).await?;
            Ok(json!(rows.into_iter().map(|(kind,id,name,key,version,enabled,mcp,revoked)|json!({
                "platform":crate::relay::devices::device_platform(&kind,&id,&name),
                "kind":kind,"id":id,"name":name,"keyFingerprintSha256":key.map(|key|hex::encode(Sha256::digest(key))),
                "keyVersion":version,"relayEnabled":enabled,"mcpAccess":mcp,"revokedAt":revoked
            })).collect::<Vec<_>>()))
        }
        ["device-policy", account, device_kind, id, value] => {
            let account = account_id(account)?;
            let role = role(device_kind)?;
            ensure!(valid(id, 128), "invalid device ID");
            let (enabled, mcp) = policy(value)?;
            store
                .set_device_policy(account, role, id, enabled, mcp)
                .await?;
            Ok(json!({"updated":true}))
        }
        ["device-revoke", account, device_kind, id] => {
            let account = account_id(account)?;
            let role = role(device_kind)?;
            ensure!(valid(id, 128), "invalid device ID");
            store.revoke_device_checked(account, role, id).await?;
            Ok(json!({"revoked":true}))
        }
        ["account-revoke", account] => {
            let account = account_id(account)?;
            store
                .change_account(None, account, AdminAction::Remove)
                .await?;
            Ok(json!({"revoked":true}))
        }
        ["account-admin", account, value] => {
            let account = account_id(account)?;
            let action = match *value {
                "on" => AdminAction::GrantAdmin,
                "off" => AdminAction::RevokeAdmin,
                _ => anyhow::bail!("use on or off"),
            };
            store.change_account(None, account, action).await?;
            Ok(json!({"admin":action == AdminAction::GrantAdmin}))
        }
        ["oauth-client-add", name, redirects @ ..] => {
            let redirects: Vec<String> = redirects.iter().map(|uri| (*uri).to_owned()).collect();
            // The secret is printed this once and cannot be read back.
            let (id, secret) = crate::external_oauth::add_client(store, name, &redirects).await?;
            Ok(json!({"clientId":id,"clientSecret":secret}))
        }
        ["oauth-client-list"] => Ok(json!(store
            .clients()
            .await?
            .into_iter()
            .map(|client| json!({
                "clientId":client.id,"name":client.name,"redirectUris":client.redirects(),
                "createdAt":client.created_at,"revokedAt":client.revoked_at
            }))
            .collect::<Vec<_>>())),
        ["oauth-client-revoke", client] => {
            let now = chrono::Utc::now().timestamp();
            ensure!(store.revoke_client(client, now).await?, "active client not found");
            Ok(json!({"revoked":true}))
        }
        ["oauth-grant-list", account] => Ok(json!(store
            .account_grants(&account_id(account)?.to_string())
            .await?
            .into_iter()
            .map(|grant| json!({
                "grantId":grant.id,"clientName":grant.client_name,"runtimeId":grant.runtime_id,
                "write":grant.can_write != 0,"createdAt":grant.created_at,"lastUsedAt":grant.last_used_at
            }))
            .collect::<Vec<_>>())),
        ["oauth-grant-revoke", grant] => {
            let now = chrono::Utc::now().timestamp();
            ensure!(
                store.revoke_external_grant(grant, None, None, "operator", now).await?,
                "active grant not found"
            );
            Ok(json!({"revoked":true}))
        }
        _ => bail!("invalid private command; use alera-cloud private help"),
    }
}

pub async fn run(args: Vec<String>) -> anyhow::Result<()> {
    if args.is_empty()
        || matches!(args.as_slice(),[help] if matches!(help.as_str(),"help"|"--help"|"-h"))
    {
        println!("{HELP}");
        return Ok(());
    }
    let selection = StartupSelection::from_env(true)?;
    selection.require_supported()?;
    settings::startup()?;
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["supervise"] => return supervisor::supervise(selection.driver).await,
        ["supervisor-status"] => {
            println!("{}", serde_json::to_string_pretty(&supervisor::status()?)?);
            return Ok(());
        }
        ["supervisor-restart", generation, "confirm-restart"] => {
            println!(
                "{}",
                serde_json::to_string_pretty(&supervisor::request(
                    account_id(generation)?,
                    supervisor::Action::Restart
                )?)?
            );
            return Ok(());
        }
        ["supervisor-maintain", generation, job, "confirm-offline-backed-up"] => {
            println!(
                "{}",
                serde_json::to_string_pretty(&supervisor::request(
                    account_id(generation)?,
                    supervisor::Action::Maintenance {
                        job_id: account_id(job)?
                    }
                )?)?
            );
            return Ok(());
        }
        ["supervisor-switch", generation, job, "confirm-cutover-backed-up"] => {
            println!(
                "{}",
                serde_json::to_string_pretty(&supervisor::request(
                    account_id(generation)?,
                    supervisor::Action::Switch {
                        job_id: account_id(job)?
                    }
                )?)?
            );
            return Ok(());
        }
        ["supervisor-acknowledge", generation, "confirm-reviewed"] => {
            println!(
                "{}",
                serde_json::to_string_pretty(&supervisor::acknowledge(account_id(generation)?)?)?
            );
            return Ok(());
        }
        ["supervisor-recover-active", generation, target, "confirm-reviewed-target"] => {
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &supervisor::recover(account_id(generation)?, account_id(target)?, false)
                        .await?
                )?
            );
            return Ok(());
        }
        ["supervisor-rollback", generation, target, "confirm-unopened-isolated"] => {
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &supervisor::recover(account_id(generation)?, account_id(target)?, true)
                        .await?
                )?
            );
            return Ok(());
        }
        [command, ..]
            if matches!(
                *command,
                "supervise"
                    | "supervisor-status"
                    | "supervisor-restart"
                    | "supervisor-maintain"
                    | "supervisor-switch"
                    | "supervisor-acknowledge"
                    | "supervisor-recover-active"
                    | "supervisor-rollback"
            ) =>
        {
            bail!("invalid supervisor command or confirmation; see private help");
        }
        _ => {}
    }
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["maintenance-job-status"] => {
            let report = match maintenance_jobs::Queue::from_env()? {
                Some(queue) => queue.status()?,
                None => json!({"enabled":false,"job":null}),
            };
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(());
        }
        ["maintenance-run", id, "confirm-offline-backed-up"] => {
            let queue =
                maintenance_jobs::Queue::from_env()?.context("maintenance fence required")?;
            let report = queue.run(selection.driver, account_id(id)?).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(());
        }
        ["maintenance-run-activate", id, generation, "confirm-cutover-backed-up"] => {
            let id = account_id(id)?;
            supervisor::authorize_activation(account_id(generation)?, id)?;
            let queue =
                maintenance_jobs::Queue::from_env()?.context("maintenance fence required")?;
            let report = queue.run_activate(selection.driver, id).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(());
        }
        ["maintenance-review", id, "confirm-reviewed"] => {
            let queue =
                maintenance_jobs::Queue::from_env()?.context("maintenance fence required")?;
            let report = queue.review(account_id(id)?)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(());
        }
        [command, ..]
            if matches!(
                *command,
                "maintenance-run"
                    | "maintenance-run-activate"
                    | "maintenance-review"
                    | "maintenance-job-status"
            ) =>
        {
            bail!("invalid maintenance command or confirmation; see private help");
        }
        _ => {}
    }
    if matches!(args.as_slice(), [command] if command == "maintenance-init" || command == "maintenance-status")
    {
        let report = if args[0] == "maintenance-init" {
            offline_fence::initialize()?
        } else {
            offline_fence::status()?
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["history"] => {
            let report = live_diagnostics::history_from_env(
                selection.driver,
                chrono::Utc::now().timestamp(),
            );
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(());
        }
        ["dashboard", destination] => {
            diagnostics_dashboard::export(
                selection.driver,
                Path::new(destination),
                chrono::Utc::now().timestamp(),
            )?;
            println!("Private Relay dashboard exported (offline snapshot).");
            return Ok(());
        }
        ["watch"] => return diagnostics_overview::watch(selection.driver).await,
        _ => {}
    }
    // Hold this guard until the command finishes and its store closes.
    let exclusive = matches!(
        args.first().map(String::as_str),
        Some("migrate-from-sqlite" | "migrate-from-postgres" | "restore-sqlite")
    );
    let _maintenance_guard = offline_fence::acquire(exclusive)?;
    let is_service = matches!(args.as_slice(),[command] if command=="serve"||command=="web-admin");
    supervisor_profile::require_active_environment(selection.driver, is_service)?;
    if is_service {
        supervisor::require_service_start()?;
    }
    if matches!(
        args.first().map(String::as_str),
        Some("backup-postgres" | "verify-postgres-backup")
    ) {
        ensure!(
            selection.driver == DatabaseDriver::Postgres,
            "PostgreSQL backup requires DATABASE_DRIVER=postgres"
        );
        let report = match args
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["backup-postgres"] => {
                postgres_backup::action("create".into(), None, "BACKUP".into()).await?
            }
            ["verify-postgres-backup", id] => {
                postgres_backup::action("verify".into(), Some((*id).into()), "VERIFY".into())
                    .await?
            }
            _ => bail!("invalid PostgreSQL backup command"),
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if matches!(args.as_slice(), [command] if command == "status" || command == "backups") {
        let report = read_only_report(selection.driver, &args[0]).await?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if matches!(args.as_slice(), [command] if command == "manage") {
        admin_console::require_terminal()?;
    }
    // Migration is deliberately an explicit operator command; never a side
    // effect of changing DATABASE_DRIVER. Both servers must be stopped.
    if matches!(
        args.first().map(String::as_str),
        Some("migrate-from-sqlite" | "migrate-from-postgres")
    ) {
        return migrate_storage(selection.driver, &args).await;
    }
    if matches!(
        args.first().map(String::as_str),
        Some("backup-sqlite" | "verify-sqlite-backup" | "restore-sqlite")
    ) {
        ensure!(
            selection.driver == DatabaseDriver::Sqlite,
            "SQLite backup commands require DATABASE_DRIVER=sqlite"
        );
        let report = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["backup-sqlite", destination] => {
                sqlite_backup::backup(&database_path()?, Path::new(destination)).await?
            }
            ["verify-sqlite-backup", source] => {
                sqlite_backup::verify(Path::new(source)).await?
            }
            ["restore-sqlite", source, "confirm-offline"] => {
                sqlite_backup::restore(Path::new(source), &database_path()?).await?
            }
            _ => bail!("invalid SQLite backup command; restore requires confirm-offline and a new database path"),
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    let initialize = matches!(args.as_slice(),[command] if command=="init");
    match selection.driver {
        DatabaseDriver::Sqlite => {
            let path = database_path()?;
            if initialize {
                return init(&path).await;
            }
            let schedule = if matches!(args.as_slice(), [command] if command == "serve") {
                backup_schedule::Schedule::from_env(&path)?.map(BackupSchedule::Sqlite)
            } else {
                None
            };
            run_with_store(existing_store(&path).await?, &args, schedule).await
        }
        DatabaseDriver::Postgres => {
            ensure!(
                optional_value("ALERA_SQLITE_PATH")?.is_none(),
                "unset ALERA_SQLITE_PATH when using PostgreSQL"
            );
            let url = configured_secret("DATABASE_URL")?
                .context("DATABASE_URL or DATABASE_URL_FILE is required")?;
            if initialize {
                let store = PrivatePostgresStore::init(&url).await?;
                store.close().await;
                println!("Private PostgreSQL database initialized.");
                return Ok(());
            }
            if matches!(args.as_slice(), [command] if command == "serve") {
                ensure!(
                    optional_value("ALERA_SQLITE_BACKUP_DIR")?.is_none(),
                    "SQLite scheduled backups cannot be used with PostgreSQL"
                );
            }
            let schedule = if matches!(args.as_slice(),[command] if command=="serve") {
                postgres_backup::Schedule::from_env()?.map(BackupSchedule::Postgres)
            } else {
                None
            };
            run_with_store(PrivatePostgresStore::open(&url).await?, &args, schedule).await
        }
    }
}

async fn read_only_report(
    driver: DatabaseDriver,
    command: &str,
) -> anyhow::Result<serde_json::Value> {
    let now = chrono::Utc::now().timestamp();
    if command == "backups" {
        return admin_console::backups(driver);
    }
    ensure!(command == "status", "invalid report command");
    let overview = match driver {
        DatabaseDriver::Sqlite => {
            let mut connection = sqlite_backup::open(&database_path()?, true).await?;
            sqlite_backup::migration_version(&mut connection).await?;
            let report = storage::sqlite_overview(&mut connection, now).await;
            connection.close().await?;
            report?
        }
        DatabaseDriver::Postgres => {
            ensure!(
                optional_value("ALERA_SQLITE_PATH")?.is_none(),
                "unset ALERA_SQLITE_PATH when using PostgreSQL"
            );
            let url = configured_secret("DATABASE_URL")?
                .context("DATABASE_URL or DATABASE_URL_FILE is required")?;
            let store = PrivatePostgresStore::open_existing(&url).await?;
            let report = store.overview(now).await;
            store.close().await;
            report?
        }
    };
    admin_console::status_report(driver, overview, now).await
}

async fn migrate_storage(driver: DatabaseDriver, args: &[String]) -> anyhow::Result<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let dry_run=match args.last().copied(){
        Some("dry-run")=>true,
        Some("confirm-offline")=>false,
        _=>bail!("migration requires dry-run or confirm-offline; stop both services and back up databases"),
    };
    let report = match (driver, args.as_slice()) {
        (DatabaseDriver::Postgres, ["migrate-from-sqlite", source, _]) => {
            ensure!(
                optional_value("ALERA_SQLITE_PATH")?.is_none(),
                "unset ALERA_SQLITE_PATH when using PostgreSQL"
            );
            let url = configured_secret("DATABASE_URL")?
                .context("DATABASE_URL or DATABASE_URL_FILE is required")?;
            let destination = PrivatePostgresStore::open_existing(&url).await?;
            let result =
                migration::sqlite_to_postgres(Path::new(source), &destination, dry_run).await;
            destination.close().await;
            result?
        }
        (DatabaseDriver::Sqlite, ["migrate-from-postgres", _]) => {
            let url = configured_secret("ALERA_MIGRATION_SOURCE_POSTGRES_URL")?
                .context("ALERA_MIGRATION_SOURCE_POSTGRES_URL or its _FILE is required")?;
            let source = PrivatePostgresStore::open_existing(&url).await?;
            let destination = database_path()?;
            let result = migration::postgres_to_sqlite(&source, &destination, dry_run).await;
            source.close().await;
            result?
        }
        _ => bail!("migration direction must match destination DATABASE_DRIVER; see private help"),
    };
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

async fn run_with_store<S: PrivateStore>(
    store: S,
    args: &[String],
    schedule: Option<BackupSchedule>,
) -> anyhow::Result<()> {
    let result = if matches!(args,[command] if command=="serve") {
        serve(store.clone(), schedule).await
    } else if matches!(args,[command] if command=="manage") {
        admin_console::run(&store).await
    } else if matches!(args,[command] if command=="web-admin") {
        web_admin::serve(store.clone()).await
    } else {
        admin(&store, args).await.and_then(|value| {
            println!("{}", serde_json::to_string_pretty(&value)?);
            Ok(())
        })
    };
    store.close_store().await;
    result
}

/// A password reset ends the grants of external applications, which their tests show.
#[cfg(test)]
pub(crate) async fn reset_password_for_test(
    store: &crate::sqlite_store::SqliteStore,
    account: Uuid,
    salt: &[u8],
    hash: &[u8],
) -> anyhow::Result<()> {
    store.reset_local_password(account, salt, hash).await
}
#[cfg(test)]
#[path = "private_tests.rs"]
mod tests;
