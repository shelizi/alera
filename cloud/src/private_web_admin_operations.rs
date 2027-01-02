//! Operator-only mutation services: no arbitrary filesystem paths, DSNs or commands.
use super::super::{
    admin, backup_schedule, live_diagnostics, settings, sqlite_backup, storage::PrivateStore,
};
use super::{account_id, result, role, valid, ApiResult, WebState};
use crate::{database::DatabaseDriver, local_credentials};
use anyhow::{ensure, Context};
use axum::{
    extract::{MatchedPath, Path, Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path as FsPath, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::sync::Semaphore;
use uuid::Uuid;

const AUDIT_LIMIT: u64 = 16 * 1024 * 1024;
const AUDIT_RECENT: usize = 500;
const MANUAL_LIMIT: usize = 64;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Event {
    id: Uuid,
    at: i64,
    action: String,
    phase: String,
    account: Option<Uuid>,
    status: Option<u16>,
}
struct Audit {
    file: Option<File>,
    entries: VecDeque<Event>,
}
impl Audit {
    fn append(&mut self, event: Event) -> anyhow::Result<()> {
        if let Some(file) = self.file.as_mut() {
            let mut bytes = serde_json::to_vec(&event)?;
            bytes.push(b'\n');
            ensure!(
                file.metadata()?.len().saturating_add(bytes.len() as u64) <= AUDIT_LIMIT,
                "audit file full; archive offline"
            );
            file.write_all(&bytes)?;
            file.sync_data()?;
        }
        self.entries.push_back(event);
        while self.entries.len() > AUDIT_RECENT {
            self.entries.pop_front();
        }
        Ok(())
    }
}

pub(super) struct Operations {
    root: Option<PathBuf>,
    source: Option<PathBuf>,
    _lock: Option<File>,
    audit: Mutex<Audit>,
    config: Mutex<()>,
    backup_slot: Semaphore,
}

fn private_file(path: &FsPath, append: bool) -> anyhow::Result<File> {
    match fs::symlink_metadata(path) {
        Ok(_) => live_diagnostics::regular_file(path)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .append(append);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}
fn directory(path: &FsPath) -> anyhow::Result<()> {
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder.create(path).or_else(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                Ok(())
            } else {
                Err(e)
            }
        })?;
    }
    #[cfg(not(unix))]
    match builder.create(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    live_diagnostics::private_directory(path)
}
impl Operations {
    pub(super) fn new(root: Option<PathBuf>, source: Option<PathBuf>) -> anyhow::Result<Self> {
        let mut entries = VecDeque::new();
        let (lock, file) = if let Some(dir) = &root {
            live_diagnostics::private_directory(dir)?;
            let lock = private_file(&dir.join("admin.lock"), false)?;
            lock.try_lock()
                .map_err(|_| anyhow::anyhow!("Web Admin state directory already in use"))?;
            let mut file = private_file(&dir.join("audit.jsonl"), true)?;
            let mut bytes = Vec::new();
            (&mut file).take(AUDIT_LIMIT + 1).read_to_end(&mut bytes)?;
            ensure!(bytes.len() as u64 <= AUDIT_LIMIT, "audit file too large");
            // A truncated final record indicates interrupted append. Refuse to
            // discard or rewrite an audit trail automatically.
            ensure!(
                bytes.is_empty() || bytes.ends_with(b"\n"),
                "audit file incomplete"
            );
            for line in bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
                let event: Event = serde_json::from_slice(line)?;
                entries.push_back(event);
                while entries.len() > AUDIT_RECENT {
                    entries.pop_front();
                }
            }
            directory(&dir.join("manual-backups"))?;
            directory(&dir.join("restore-candidates"))?;
            (Some(lock), Some(file))
        } else {
            (None, None)
        };
        Ok(Self {
            root,
            source,
            _lock: lock,
            audit: Mutex::new(Audit { file, entries }),
            config: Mutex::new(()),
            backup_slot: Semaphore::new(1),
        })
    }
    pub(super) fn from_env(driver: DatabaseDriver) -> anyhow::Result<Self> {
        let root = settings::root()?;
        let source = if driver == DatabaseDriver::Sqlite {
            Some(super::super::database_path()?)
        } else {
            None
        };
        Self::new(root, source)
    }
    fn record(&self, event: Event) -> anyhow::Result<()> {
        self.audit
            .lock()
            .map_err(|_| anyhow::anyhow!("audit unavailable"))?
            .append(event)
    }
    fn audit_report(&self) -> anyhow::Result<Value> {
        let audit = self
            .audit
            .lock()
            .map_err(|_| anyhow::anyhow!("audit unavailable"))?;
        Ok(
            json!({"persistent":audit.file.is_some(),"entries":audit.entries,"recentLimit":AUDIT_RECENT,"actor":"operator","retentionBytes":AUDIT_LIMIT}),
        )
    }
    pub(super) fn settings_report(&self) -> anyhow::Result<Value> {
        let _lock = self
            .config
            .lock()
            .map_err(|_| anyhow::anyhow!("settings unavailable"))?;
        let configured = self
            .root
            .as_ref()
            .map(|dir| settings::read(dir))
            .transpose()?
            .unwrap_or_default();
        let desired = settings::effective(&configured)?;
        let active = settings::active()?;
        let specs:Vec<_>=settings::SPECS.iter().map(|(name,default,min,max)|json!({"key":name,"default":default,"min":min,"max":max})).collect();
        Ok(
            json!({"editable":self.root.is_some(),"revision":configured.revision,"values":desired,"activeValues":active,"specs":specs,"restartRequired":true,"pendingRestart":desired!=active,"scope":"webAdminProcess"}),
        )
    }
    fn save_settings(&self, body: SettingsUpdate) -> anyhow::Result<()> {
        let _lock = self
            .config
            .lock()
            .map_err(|_| anyhow::anyhow!("settings unavailable"))?;
        let dir = self
            .root
            .as_ref()
            .context("state directory not configured")?;
        settings::save(dir, body.expected_revision, body.values)?;
        Ok(())
    }
    fn backup_dir(&self) -> anyhow::Result<PathBuf> {
        let dir = self
            .root
            .as_ref()
            .context("state directory required")?
            .join("manual-backups");
        live_diagnostics::private_directory(&dir)?;
        Ok(dir)
    }
    fn manual_files(&self) -> anyhow::Result<Vec<Value>> {
        if self.root.is_none() || self.source.is_none() {
            return Ok(vec![]);
        }
        let mut rows = Vec::new();
        for entry in fs::read_dir(self.backup_dir()?)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|s| s.strip_prefix("backup-"))
                .and_then(|s| s.strip_suffix(".sqlite"))
                .and_then(|s| Uuid::parse_str(s).ok())
            else {
                continue;
            };
            if name.to_str() != Some(format!("backup-{id}.sqlite").as_str()) {
                continue;
            }
            let path = entry.path();
            live_diagnostics::regular_file(&path)?;
            let metadata = fs::metadata(&path)?;
            let at = metadata
                .modified()?
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs();
            rows.push(json!({"id":format!("manual:{id}"),"createdAt":at,"bytes":metadata.len()}));
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row["createdAt"].as_u64().unwrap_or_default()));
        Ok(rows)
    }
    pub(super) fn backup_inventory(&self, driver: DatabaseDriver) -> anyhow::Result<Value> {
        let mut value = match driver {
            DatabaseDriver::Sqlite => backup_schedule::inventory_from_env(
                self.source.as_ref().context("SQLite source unavailable")?,
            )?,
            DatabaseDriver::Postgres => {
                let scheduled = super::super::postgres_backup::inventory_from_env()?;
                let ready = scheduled["configured"] == true && scheduled["clientReady"] == true;
                return Ok(
                    json!({"driver":"postgres","scheduled":scheduled,"manual":[],"manualEnabled":self.root.is_some()&&ready,"restoreToNewFileOnly":false,"restoreSupported":false}),
                );
            }
        };
        if let Some(object) = value.as_object_mut() {
            object.remove("managedDirectory");
        }
        if let Some(rows) = value["snapshots"].as_array_mut() {
            for row in rows {
                if let Some(obj) = row.as_object_mut() {
                    obj.remove("file");
                    if let Some(id) = obj.get("id").and_then(Value::as_str) {
                        let id = format!("scheduled:{id}");
                        obj.insert("id".into(), json!(id));
                    }
                }
            }
        }
        Ok(
            json!({"driver":"sqlite","scheduled":value,"manual":self.manual_files()?,"manualEnabled":self.root.is_some()&&self.source.is_some(),"manualLimit":MANUAL_LIMIT,"restoreToNewFileOnly":true,"restoreSupported":true}),
        )
    }
    fn resolve_backup(&self, id: &str) -> anyhow::Result<PathBuf> {
        let source = self.source.as_ref().context("SQLite required")?;
        if let Some(raw) = id.strip_prefix("manual:") {
            let uuid = Uuid::parse_str(raw)?;
            ensure!(
                !uuid.is_nil() && raw == uuid.to_string(),
                "invalid backup id"
            );
            let path = self.backup_dir()?.join(format!("backup-{uuid}.sqlite"));
            live_diagnostics::regular_file(&path)?;
            Ok(path)
        } else if let Some(raw) = id.strip_prefix("scheduled:") {
            backup_schedule::resolve_snapshot(source, raw)
        } else {
            anyhow::bail!("invalid backup id")
        }
    }
    async fn backup_action(&self, body: BackupAction) -> anyhow::Result<Value> {
        let _slot = self
            .backup_slot
            .try_acquire()
            .map_err(|_| anyhow::anyhow!("backup busy"))?;
        let source = self.source.as_ref().context("SQLite required")?;
        let root = self.root.as_ref().context("state directory required")?;
        match body.action.as_str() {
            "create" if body.confirmation == "BACKUP" && body.id.is_none() => {
                ensure!(
                    self.manual_files()?.len() < MANUAL_LIMIT,
                    "manual snapshot limit reached"
                );
                let id = Uuid::new_v4();
                let dest = self.backup_dir()?.join(format!("backup-{id}.sqlite"));
                let report = sqlite_backup::backup(source, &dest).await?;
                Ok(json!({"id":format!("manual:{id}"),"report":report}))
            }
            "verify" if body.confirmation == "VERIFY" => {
                let path =
                    self.resolve_backup(body.id.as_deref().context("snapshot id required")?)?;
                Ok(json!({"report":sqlite_backup::verify(&path).await?}))
            }
            "restore" if body.confirmation == "RESTORE NEW" => {
                let path =
                    self.resolve_backup(body.id.as_deref().context("snapshot id required")?)?;
                let dir = root.join("restore-candidates");
                live_diagnostics::private_directory(&dir)?;
                ensure!(
                    fs::read_dir(&dir)?.count() < MANUAL_LIMIT,
                    "restore candidate limit reached"
                );
                let id = Uuid::new_v4();
                let dest = dir.join(format!("restore-{id}.sqlite"));
                let report = sqlite_backup::restore(&path, &dest).await?;
                Ok(
                    json!({"candidateId":id,"report":report,"requiresOfflineCutover":true,"activeDatabaseUnchanged":true}),
                )
            }
            _ => anyhow::bail!("invalid backup action or confirmation"),
        }
    }
}

// Only fixed route names and a validated account UUID are recorded. Never log
// request bodies, cookies, login credentials, device keys, database URLs or errors.
pub(super) async fn audit_request(
    State(ops): State<Arc<Operations>>,
    request: Request,
    next: Next,
) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str());
    let action = match route {
        Some("/api/login") => "login",
        Some("/api/logout") => "logout",
        Some("/api/accounts") => "account_create",
        Some("/api/accounts/{account}/password") => "password_reset",
        Some("/api/accounts/{account}/revoke") => "account_revoke",
        Some("/api/accounts/{account}/admin") => "account_admin",
        Some("/api/accounts/{account}/policy") => "device_policy",
        Some("/api/accounts/{account}/device-revoke") => "device_revoke",
        Some("/api/accounts/{account}/devices") => "device_reset",
        Some("/api/oauth-clients") => "oauth_client_create",
        Some("/api/oauth-clients/{client}/revoke") => "oauth_client_revoke",
        Some("/api/oauth-grants/{grant}/revoke") => "oauth_grant_revoke",
        Some("/api/settings") => "settings_save",
        Some("/api/backups/action") => "backup_action",
        Some("/api/database/preflight") => "database_preflight",
        Some("/api/maintenance") => "maintenance_queue",
        Some("/api/maintenance/cancel") => "maintenance_cancel",
        Some("/api/maintenance/restart") => "supervisor_restart",
        _ => "",
    };
    if request.method() != Method::POST || action.is_empty() {
        return next.run(request).await;
    }
    let account = request
        .uri()
        .path()
        .split('/')
        .nth(3)
        .and_then(|part| Uuid::parse_str(part).ok());
    let id = Uuid::new_v4();
    let event = |phase: &str, status: Option<u16>| Event {
        id,
        at: chrono::Utc::now().timestamp(),
        action: action.into(),
        phase: phase.into(),
        account,
        status,
    };
    // Login has its own admission budget; recording every rejected 429 could
    // fill an audit file without authentication. Logout must always succeed.
    let authentication = matches!(action, "login" | "logout");
    if !authentication {
        let before = event("attempt", None);
        let audit = ops.clone();
        if !matches!(
            tokio::task::spawn_blocking(move || audit.record(before)).await,
            Ok(Ok(()))
        ) {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    }
    let response = next.run(request).await;
    if action == "login" && !matches!(response.status(), StatusCode::OK | StatusCode::UNAUTHORIZED)
    {
        return response;
    }
    let after = event("result", Some(response.status().as_u16()));
    if !matches!(
        tokio::task::spawn_blocking(move || ops.record(after)).await,
        Ok(Ok(()))
    ) {
        tracing::error!(%id,"Web Admin audit result could not be persisted; check operation state");
    }
    response
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateAccount {
    email: String,
    password: String,
}
pub(super) async fn create_account<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Json(body): Json<CreateAccount>,
) -> ApiResult {
    if local_credentials::normalize_login(&body.email).is_none()
        || !local_credentials::valid_password(&body.password)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let id = local_credentials::add(&state.store, &body.email, body.password)
        .await
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(json!({"accountId":id})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PasswordReset {
    password: String,
    confirmation: String,
}
pub(super) async fn reset_password<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(account): Path<String>,
    Json(body): Json<PasswordReset>,
) -> ApiResult {
    let id = account_id(&account).map_err(|_| StatusCode::BAD_REQUEST)?;
    if body.confirmation != "RESET" || !local_credentials::valid_password(&body.password) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let (salt, hash) = local_credentials::derive_new(body.password)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    state
        .store
        .reset_local_password(id, &salt, &hash)
        .await
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(json!({"updated":true,"requiresSignIn":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RevokeAccount {
    confirmation: String,
}
pub(super) async fn revoke_account<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(account): Path<String>,
    Json(body): Json<RevokeAccount>,
) -> ApiResult {
    let id = account_id(&account).map_err(|_| StatusCode::BAD_REQUEST)?;
    if body.confirmation != "REVOKE ACCOUNT" {
        return Err(StatusCode::BAD_REQUEST);
    }
    result(admin(&state.store, &["account-revoke".into(), id.to_string()]).await)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AccountAdmin {
    admin: bool,
    confirmation: String,
}
/// The first administrator is named here or on the command line.
pub(super) async fn set_account_admin<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(account): Path<String>,
    Json(body): Json<AccountAdmin>,
) -> ApiResult {
    let id = account_id(&account).map_err(|_| StatusCode::BAD_REQUEST)?;
    if body.confirmation != "CHANGE ADMIN" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let value = if body.admin { "on" } else { "off" };
    result(
        admin(
            &state.store,
            &["account-admin".into(), id.to_string(), value.into()],
        )
        .await,
    )
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RevokeDevice {
    kind: String,
    device_id: String,
    confirmation: String,
}
pub(super) async fn revoke_device<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(account): Path<String>,
    Json(body): Json<RevokeDevice>,
) -> ApiResult {
    let id = account_id(&account).map_err(|_| StatusCode::BAD_REQUEST)?;
    let role = role(&body.kind).map_err(|_| StatusCode::BAD_REQUEST)?;
    if !valid(&body.device_id, 128) || body.confirmation != "REVOKE DEVICE" {
        return Err(StatusCode::BAD_REQUEST);
    }
    state
        .store
        .revoke_device_checked(id, role, &body.device_id)
        .await
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(json!({"revoked":true})))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SettingsUpdate {
    expected_revision: Option<Uuid>,
    values: BTreeMap<String, u64>,
    confirmation: String,
}
pub(super) async fn save_settings<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Json(body): Json<SettingsUpdate>,
) -> ApiResult {
    if body.confirmation != "SAVE" || settings::validate(&body.values).is_err() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if state.ops.root.is_none() {
        return Err(StatusCode::FORBIDDEN);
    }
    let ops = state.ops.clone();
    tokio::task::spawn_blocking(move || ops.save_settings(body))
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(json!({"saved":true,"restartRequired":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BackupAction {
    action: String,
    id: Option<String>,
    confirmation: String,
}
pub(super) async fn backup_action<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Json(body): Json<BackupAction>,
) -> ApiResult {
    if state.ops.root.is_none() {
        return Err(StatusCode::FORBIDDEN);
    }
    if state.store.driver() == DatabaseDriver::Postgres {
        if body.action == "restore" {
            return Err(StatusCode::FORBIDDEN);
        }
        return result(
            super::super::postgres_backup::action(body.action, body.id, body.confirmation).await,
        );
    }
    result(state.ops.backup_action(body).await)
}
pub(super) async fn audit<S: PrivateStore>(State(state): State<WebState<S>>) -> ApiResult {
    result(state.ops.audit_report())
}
