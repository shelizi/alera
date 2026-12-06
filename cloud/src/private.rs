//! Explicit local-only SQLite server and operator CLI. No PostgreSQL,
//! Cloudflare, FCM or KMS configuration is needed for this mode.
use crate::{
    api_models::ProviderKind,
    auth::TokenService,
    config::{github_config_with_credentials, google_config_with_credentials},
    mcp_relay::McpAccess,
    mobile_relay::Role,
    oauth::{HttpOAuthProvider, OAuthProvider, OAuthProviderRegistry},
    signing::LocalEd25519Signer,
    sqlite_api,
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

const HELP: &str = "alera-cloud private init
alera-cloud private serve
alera-cloud private account-add <email> <google|github> <provider-subject>
alera-cloud private account-link <account-uuid> <google|github> <provider-subject>
alera-cloud private accounts
alera-cloud private devices <account-uuid>
alera-cloud private device-policy <account-uuid> <runtime|mobile> <device-id> <off|relay|read|full>
alera-cloud private device-revoke <account-uuid> <runtime|mobile> <device-id>
alera-cloud private account-revoke <account-uuid>

All commands except help require ALERA_SQLITE_PATH.
serve also requires ALERA_PUBLIC_BASE_URL, ALERA_SIGNING_KEY_ID,
ALERA_SIGNING_SEED_B64URL (or ALERA_SIGNING_SEED_B64URL_FILE) and
one configured OAuth provider. OAuth secrets also accept a _FILE variable.
ALERA_BIND defaults to 127.0.0.1:6769 (loopback only).";

fn required(name: &str) -> anyhow::Result<String> {
    let value = env::var(name).with_context(|| format!("{name} is required"))?;
    ensure!(!value.trim().is_empty(), "{name} must not be empty");
    Ok(value)
}
fn database_path() -> anyhow::Result<PathBuf> {
    let path = env::var_os("ALERA_SQLITE_PATH").context("ALERA_SQLITE_PATH is required")?;
    ensure!(!path.is_empty(), "ALERA_SQLITE_PATH must not be empty");
    Ok(PathBuf::from(path))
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
fn kind(role: Role) -> &'static str {
    match role {
        Role::Runtime => "runtime",
        Role::Mobile => "mobile",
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
async fn serve(store: SqliteStore) -> anyhow::Result<()> {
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
    let tokens = TokenService::new(signer, issuer, "alera-cloud".into());
    let mut providers: Vec<Arc<dyn OAuthProvider>> = Vec::new();
    for (kind, id, secret) in [
        (
            ProviderKind::Google,
            "ALERA_GOOGLE_CLIENT_ID",
            "ALERA_GOOGLE_CLIENT_SECRET",
        ),
        (
            ProviderKind::Github,
            "ALERA_GITHUB_CLIENT_ID",
            "ALERA_GITHUB_CLIENT_SECRET",
        ),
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
    ensure!(
        !providers.is_empty(),
        "configure at least one Google or GitHub OAuth provider"
    );
    let trust_local_proxy = match optional_value("ALERA_PRIVATE_PROXY_SOURCE")?.as_deref() {
        None | Some("direct") => false,
        Some("local") => true,
        Some(_) => bail!("ALERA_PRIVATE_PROXY_SOURCE must be direct or local"),
    };
    let app = sqlite_api::router(
        store.clone(),
        tokens,
        OAuthProviderRegistry::new(providers),
        relay,
        trust_local_proxy,
    )?;
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .with_context(|| format!("bind {bind}"))?;
    crate::private_maintenance::run_once(&store, chrono::Utc::now().timestamp()).await?;
    let maintenance = crate::private_maintenance::spawn(store.clone());
    tracing::info!(address=%listener.local_addr()?, "Alera private SQLite server listening");
    let listener =
        crate::private_listener::BoundedListener::new(listener, crate::private_listener::TCP_LIMIT);
    let result = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<crate::private_listener::PrivatePeer>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await;
    maintenance.abort();
    let _ = maintenance.await;
    result?;
    Ok(())
}

async fn shutdown_signal() {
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

async fn add_account(
    store: &SqliteStore,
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
    let mut tx = store.pool().begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("INSERT INTO accounts(id,primary_email,created_at) VALUES(?,?,?)")
        .bind(id.to_string())
        .bind(email)
        .bind(chrono::Utc::now().timestamp())
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO account_identities(provider,provider_user_id,account_id) VALUES(?,?,?)",
    )
    .bind(provider)
    .bind(subject)
    .bind(id.to_string())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}
async fn admin(store: &SqliteStore, args: &[String]) -> anyhow::Result<serde_json::Value> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["account-add", email, provider, subject] => {
            Ok(json!({"accountId":add_account(store,email,provider,subject).await?}))
        }
        ["account-link", account, provider, subject] => {
            store
                .link_identity(account_id(account)?, provider, subject)
                .await?;
            Ok(json!({"linked":true}))
        }
        ["accounts"] => {
            let rows: Vec<(String, String, Option<i64>)> = sqlx::query_as(
                "SELECT id,primary_email,revoked_at FROM accounts ORDER BY created_at,id",
            )
            .fetch_all(store.pool())
            .await?;
            Ok(json!(rows
                .into_iter()
                .map(|(id, email, revoked)| json!({"id":id,"email":email,"revokedAt":revoked}))
                .collect::<Vec<_>>()))
        }
        ["devices", account] => {
            let id = account_id(account)?;
            let rows:Vec<(String,String,String,Option<Vec<u8>>,Option<i32>,bool,String,Option<i64>)>=sqlx::query_as("SELECT kind,id,name,public_key,key_version,relay_enabled,mcp_access,revoked_at FROM relay_devices WHERE account_id=? ORDER BY kind,id")
                .bind(id.to_string()).fetch_all(store.pool()).await?;
            Ok(json!(rows.into_iter().map(|(kind,id,name,key,version,enabled,mcp,revoked)|json!({
                "kind":kind,"id":id,"name":name,"keyFingerprintSha256":key.map(|key|hex::encode(Sha256::digest(key))),
                "keyVersion":version,"relayEnabled":enabled,"mcpAccess":mcp,"revokedAt":revoked
            })).collect::<Vec<_>>()))
        }
        ["device-policy", account, device_kind, id, value] => {
            let account = account_id(account)?;
            let role = role(device_kind)?;
            ensure!(valid(id, 128), "invalid device ID");
            let (enabled, mcp) = policy(value)?;
            store.set_policy(account, role, id, enabled, mcp).await?;
            Ok(json!({"updated":true}))
        }
        ["device-revoke", account, device_kind, id] => {
            let account = account_id(account)?;
            let role = role(device_kind)?;
            ensure!(valid(id, 128), "invalid device ID");
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=? AND kind=? AND id=?)",
            )
            .bind(account.to_string())
            .bind(kind(role))
            .bind(id)
            .fetch_one(store.pool())
            .await?;
            ensure!(exists, "device not found");
            store.revoke_device(account, role, id).await?;
            Ok(json!({"revoked":true}))
        }
        ["account-revoke", account] => {
            let account = account_id(account)?;
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM accounts WHERE id=?)")
                    .bind(account.to_string())
                    .fetch_one(store.pool())
                    .await?;
            ensure!(exists, "account not found");
            store.revoke_account(account).await?;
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
    let path = database_path()?;
    if matches!(args.as_slice(),[command] if command=="init") {
        return init(&path).await;
    }
    let store = existing_store(&path).await?;
    let result = if matches!(args.as_slice(),[command] if command=="serve") {
        serve(store.clone()).await
    } else {
        admin(&store, &args).await.and_then(|value| {
            println!("{}", serde_json::to_string_pretty(&value)?);
            Ok(())
        })
    };
    store.close().await;
    result
}

#[cfg(test)]
#[path = "private_tests.rs"]
mod tests;
