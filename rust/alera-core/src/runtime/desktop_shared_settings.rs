//! One small, reviewed desktop Settings projection shared by Classic and GPUI.
//! Local-only fields live in RuntimeStore metadata; portable fields remain in
//! the existing configuration document. The Host/CLI are the only UI writers.
//! Every edit is a single SQLite BEGIN IMMEDIATE compare-and-set transaction.
use super::RuntimeStore;
use crate::desktop_settings_contract::SHARED_DESKTOP_PATHS;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::{json, Map, Value};

const LOCAL_KEY: &str = "settings.desktop.local.v1";
const PORTABLE_KEY: &str = "configuration.portable.v1";
const RUNTIME_REVISION_KEY: &str = "settings.runtimeSettingsRevision";
const NATIVE_PROFILE_MIGRATION_KEY: &str = "settings.desktop.nativeProfileMigration.v1";
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesktopSettingChange {
    pub path: String,
    #[serde(rename = "expectedValue")]
    pub expected_value: Value,
    pub value: Value,
}

fn local_path(path: &str) -> bool {
    crate::desktop_settings_contract::terminal_runtime_preference(path) || matches!(
        path,
        "general.language"
            | "general.autoGitFetchEnabled"
            | "general.autoGitFetchIntervalMinutes"
            | "editor.twoRowTabs"
            | "editor.externalEditor"
            | "explorer.showHiddenFiles"
            | "explorer.showIgnoredFiles"
            | "agents.quotaUnpinnedKeys"
            | crate::agent_order::DISPATCH_ORDER_PATH
            | "agents.builtinMcpEnabled"
            | "terminal.loginShell"
            | crate::whisper_models::LOCAL_MODEL_PATH
    ) || crate::desktop_settings_contract::lead_wake_preference(path)
}

fn runtime_path(path: &str) -> Option<&'static str> {
    match path {
        "general.confirmProjectRemoval" => Some("settings.general.confirmProjectRemoval"),
        "general.confirmWorkspaceRemoval" => Some("settings.general.confirmWorkspaceRemoval"),
        "general.autoArchiveWorkspacesAfterDays" => {
            Some("settings.general.autoArchiveWorkspacesAfterDays")
        }
        "agents.defaultAgentProfileId" => Some("settings.agents.defaultAgentProfileId"),
        _ => None,
    }
}

fn default_value(path: &str) -> Result<Value> {
    Ok(match path {
        "general.language" => json!("system"),
        "general.autoGitFetchEnabled" => json!(true),
        "general.autoGitFetchIntervalMinutes" => json!(5),
        "terminal.fontSize" => json!(13.0),
        "editor.autosaveEnabled" => json!(false),
        "editor.tabSize" => json!(4),
        "editor.twoRowTabs" => json!(false),
        "editor.externalEditor" => json!("zed"),
        "general.confirmProjectRemoval" => json!(true),
        "general.confirmWorkspaceRemoval" => json!(true),
        "general.autoArchiveWorkspacesAfterDays" => json!(30),
        "agents.defaultAgentProfileId" => Value::Null,
        // Legacy environment opt-in applies only until a user setting is saved.
        "agents.builtinMcpEnabled" => {
            json!(std::env::var("ALERA_MCP_PROFILE_INJECTION").as_deref() == Ok("1"))
        }
        "agents.quotaUnpinnedKeys" => json!([]),
        crate::agent_order::DISPATCH_ORDER_PATH => json!([]),
        "explorer.showHiddenFiles" => json!(false),
        "explorer.showIgnoredFiles" => json!(false),
        crate::desktop_settings_contract::COMBINE_REPORTS_PATH
        | crate::desktop_settings_contract::TODO_REPORTS_NOW_PATH => json!(true),
        crate::desktop_settings_contract::MERGE_MINUTES_PATH => json!(5),
        crate::desktop_settings_contract::REPORT_COUNT_PATH => json!(3),
        "general.showTrayIcon" => json!(true),
        "general.showDockBadge" => json!(true),
        "general.showTrayBadge" => json!(true),
        "terminal.fontFamily" => json!("JetBrains Mono"),
        "terminal.lineHeight" => json!(1.3),
        "terminal.cursorShape" => json!("block"),
        "terminal.cursorBlink" => json!(false),
        "terminal.themeName" => json!("Alera Dark"),
        "terminal.backgroundOpacity" => json!(1.0),
        "terminal.fontWeight" => json!(400),
        "terminal.cursorOpacity" => json!(1.0),
        "terminal.paddingX" | "terminal.paddingY" => json!(12.0),
        "terminal.showComposerByDefault" => json!(false),
        "terminal.toolbarCorner" => json!("topRight"),
        "terminal.wordSeparators" | "terminal.loginShell" => Value::Null,
        "terminal.hostScrollbackBytes" => json!(crate::desktop_settings_contract::DEFAULT_HOST_SCROLLBACK_BYTES),
        "terminal.outputRefreshFps" => json!(crate::desktop_settings_contract::DEFAULT_OUTPUT_REFRESH_FPS),
        "terminal.bufferBudgetMegabytes" => json!(crate::desktop_settings_contract::DEFAULT_TERMINAL_MEMORY_BUDGET_MB),
        "terminal.hostEmptyShutdownDelaySeconds" => json!(crate::desktop_settings_contract::DEFAULT_HOST_EMPTY_SHUTDOWN_SECONDS),
        "terminal.hostDetachedSessionShutdownDelaySeconds" => json!(crate::desktop_settings_contract::DEFAULT_HOST_DETACHED_SHUTDOWN_SECONDS),
        "terminal.colorOverrides" => json!({"foreground":null,"background":null,"cursor":null,"selection":null}),
        "terminal.tuiScrollSensitivity" => json!(1),
        "terminal.clipboardOnSelect" => json!(false),
        "editor.themeName" => json!("Alera"),
        "editor.autosaveDelaySeconds" => json!(1),
        "keyboard.overrides" => json!({}),
        "keyboard.terminalPolicy" => json!("appFirst"),
        "aiDictation.enabled" => json!(false),
        "aiDictation.transcriptionEngine" => json!("localWhisper"),
        "aiDictation.language" => Value::Null,
        "aiDictation.rewriteMode" => json!("off"),
        "aiDictation.timeoutSeconds" => json!(60),
        crate::whisper_models::LOCAL_MODEL_PATH => json!(crate::whisper_models::DEFAULT_MODEL),
        "editor.quickOpenExcludedDirectories" => {
            crate::desktop_settings_contract::quick_open_default_excluded_directories_json()
        }
        "agents.agentStatusNotificationsEnabled" => json!(false),
        "agents.agentStatusFinishedNotificationsEnabled" => json!(false),
        "agents.showTabTitlesInSidebar" => json!(false),
        "agents.showTaskSummariesInSidebar" => json!(false),
        _ => bail!("Unsupported shared desktop setting path"),
    })
}

fn validate(path: &str, value: &Value) -> Result<()> {
    if path == crate::whisper_models::LOCAL_MODEL_PATH {
        if crate::whisper_models::valid_model_selection(value){return Ok(());}
        bail!("Invalid local Whisper model selection");
    }
    if path == "agents.quotaUnpinnedKeys" {
        if crate::desktop_settings_contract::valid_quota_unpinned_keys(value) {
            return Ok(());
        }
        bail!("Invalid quota pin keys");
    }
    if path == crate::agent_order::DISPATCH_ORDER_PATH {
        return crate::agent_order::parse_agent_order(value)
            .map(|_| ())
            .map_err(anyhow::Error::msg);
    }
    if crate::desktop_settings_contract::extended_portable(path) {
        if crate::desktop_settings_contract::valid_extended_portable(path, value) {
            return Ok(());
        }
        bail!("Unsupported or invalid extended portable setting");
    }
    let valid = match path {
        path if crate::desktop_settings_contract::lead_wake_preference(path) => {
            crate::desktop_settings_contract::valid_lead_wake_preference(path, value)
        }
        path if crate::desktop_settings_contract::terminal_runtime_preference(path) => crate::desktop_settings_contract::valid_terminal_runtime_preference(path, value),
        "terminal.loginShell" => value.is_null() || value.is_boolean(),
        "general.language" => value.as_str().is_some_and(|s| {
            matches!(
                s,
                "system" | "english" | "traditionalChinese" | "simplifiedChinese" | "japanese"
            )
        }),
        "general.autoGitFetchEnabled"
        | "editor.autosaveEnabled"
        | "editor.twoRowTabs"
        | "explorer.showHiddenFiles"
        | "explorer.showIgnoredFiles"
        | "agents.builtinMcpEnabled"
        | "general.confirmProjectRemoval"
        | "general.confirmWorkspaceRemoval" => value.is_boolean(),
        "general.autoArchiveWorkspacesAfterDays" => value.as_u64().is_some_and(|n| n <= 36_500),
        "agents.defaultAgentProfileId" => {
            value.is_null()
                || value.as_str().is_some_and(|id| {
                    !id.is_empty()
                        && id.len() <= 128
                        && id.bytes().all(|ch| {
                            ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.' | b':')
                        })
                })
        }
        "general.autoGitFetchIntervalMinutes" => {
            value.as_u64().is_some_and(|n| (1..=60).contains(&n))
        }
        "editor.externalEditor" => value
            .as_str()
            .is_some_and(|s| matches!(s, "zed" | "vscode")),
        "terminal.fontSize" => value
            .as_f64()
            .is_some_and(|n| n.is_finite() && (8.0..=48.0).contains(&n)),
        "editor.tabSize" => value.as_u64().is_some_and(|n| (1..=16).contains(&n)),
        _ => false,
    };
    if !valid {
        bail!("Unsupported or invalid shared desktop setting");
    }
    Ok(())
}

fn value_at(data: &Value, path: &str) -> Result<(Value, bool)> {
    let mut parts = path.split('.');
    let section = parts.next().unwrap_or_default();
    let field = parts.next().unwrap_or_default();
    if parts.next().is_some() {
        bail!("Invalid shared settings path");
    }
    let current = data.get(section).and_then(|s| s.get(field));
    let value = current.cloned().unwrap_or(default_value(path)?);
    validate(path, &value)?;
    let value=if path=="terminal.colorOverrides"{crate::desktop_settings_contract::normalize_terminal_color_overrides(&value).context("Invalid terminal colors")?}else{value};
    Ok((value, current.is_some()))
}

fn put_at(data: &mut Value, path: &str, value: Value) -> Result<()> {
    validate(path, &value)?;
    let (section, field) = path
        .split_once('.')
        .context("Invalid shared settings path")?;
    if !data.get(section).is_some_and(Value::is_object) {
        data[section] = json!({});
    }
    data[section][field] = if path=="terminal.colorOverrides"{crate::desktop_settings_contract::normalize_terminal_color_overrides(&value).context("Invalid terminal colors")?}else{value};
    Ok(())
}

fn parse_document(raw: Option<String>, portable: bool) -> Result<Value> {
    let document = match raw {
        Some(raw) => serde_json::from_str::<Value>(&raw)
            .context("Stored desktop settings JSON is invalid")?,
        None if portable => {
            json!({"schemaVersion":1,"shared":{},"desktop":{"settings":{}},"mobile":{}})
        }
        None => json!({}),
    };
    if !document.is_object()
        || (portable
            && !document
                .pointer("/desktop/settings")
                .is_some_and(Value::is_object))
    {
        bail!("Stored desktop settings document is not an object");
    }
    Ok(document)
}

fn settings_data<'a>(document: &'a Value, portable: bool) -> &'a Value {
    if portable {
        &document["desktop"]["settings"]
    } else {
        document
    }
}

fn settings_data_mut<'a>(document: &'a mut Value, portable: bool) -> &'a mut Value {
    if portable {
        &mut document["desktop"]["settings"]
    } else {
        document
    }
}

fn equal_value(path: &str, a: &Value, b: &Value) -> bool {
    if path == "terminal.colorOverrides" {
        crate::desktop_settings_contract::normalize_terminal_color_overrides(a)==crate::desktop_settings_contract::normalize_terminal_color_overrides(b)
    } else if path == "terminal.fontSize" {
        a.as_f64() == b.as_f64()
    } else {
        a == b
    }
}

async fn read_raw(tx: &mut sqlx::SqliteConnection, key: &str) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT value FROM runtimeMetadata WHERE key = ?")
            .bind(key)
            .fetch_optional(&mut *tx)
            .await?,
    )
}

async fn write_raw(tx: &mut sqlx::SqliteConnection, key: &str, value: Option<&str>) -> Result<()> {
    match value {
        Some(value) => {
            sqlx::query("INSERT INTO runtimeMetadata (key,value,updatedAt) VALUES (?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt")
                .bind(key).bind(value).execute(&mut *tx).await?;
        }
        None => {
            sqlx::query("DELETE FROM runtimeMetadata WHERE key = ?")
                .bind(key)
                .execute(&mut *tx)
                .await?;
        }
    }
    Ok(())
}

fn runtime_value(path: &str, raw: Option<String>) -> Result<(Value, bool)> {
    let exists = raw.is_some();
    let value = match raw {
        None => default_value(path)?,
        Some(value) if path == "agents.defaultAgentProfileId" => json!(value),
        Some(value) => {
            serde_json::from_str(&value).context("Invalid existing Rust runtime setting")?
        }
    };
    validate(path, &value)?;
    Ok((value, exists))
}

async fn read_setting_in(tx: &mut sqlx::SqliteConnection, path: &str) -> Result<(Value, bool)> {
    if let Some(key) = runtime_path(path) {
        return runtime_value(path, read_raw(tx, key).await?);
    }
    let portable = !local_path(path);
    let key = if portable { PORTABLE_KEY } else { LOCAL_KEY };
    let document = parse_document(read_raw(tx, key).await?, portable)?;
    value_at(settings_data(&document, portable), path)
}

// Bound private documents before moving them out of SQLite. Invalid data
// does not fall back to a fabricated empty backup or receive a zero count.
async fn reviewed_backup_metadata(
    tx: &mut sqlx::SqliteConnection,
    key: &str,
    max_bytes: i64,
) -> Result<Option<String>> {
    let row: Option<Option<String>> = sqlx::query_scalar(
        "SELECT CASE WHEN length(CAST(value AS BLOB)) <= ? THEN value END FROM runtimeMetadata WHERE key = ?",
    )
    .bind(max_bytes)
    .bind(key)
    .fetch_optional(&mut *tx)
    .await?;
    row.map(|value| value.context("Saved preferences exceed the local review limit")).transpose()
}
async fn reviewed_backup_document(tx: &mut sqlx::SqliteConnection, key: &str) -> Result<Option<Value>> {
    let Some(raw) = reviewed_backup_metadata(tx, key, 1_048_576).await? else {
        return Ok(None);
    };
    let doc = parse_document(Some(raw), true)?;
    if doc["schemaVersion"].as_u64() != Some(1) {
        bail!("Saved preference schema is unavailable");
    }
    let settings = doc.pointer("/desktop/settings").and_then(Value::as_object)
        .context("Saved preferences are unavailable")?;
    if ["general", "terminal", "editor"].iter().any(|section| settings.get(*section).is_some_and(|v| !v.is_object())) {
        bail!("Saved preferences are unavailable");
    }
    Ok(Some(doc))
}

async fn snapshot_in(tx: &mut sqlx::SqliteConnection) -> Result<Value> {
    let mut values = Map::new();
    let mut present = Map::new();
    // Read the optional dictation projection from the existing portable
    // document. Invalid legacy preferences remain intact and are omitted,
    // rather than disabling unrelated shared settings or coercing consent.
    let portable = parse_document(read_raw(tx, PORTABLE_KEY).await?, true)?;
    for path in SHARED_DESKTOP_PATHS {
        let (value, exists) = if crate::desktop_settings_contract::shared_dictation_preference(path) || path=="terminal.colorOverrides" {
            match value_at(settings_data(&portable, true),path) {
                Ok(value)=>value,
                Err(_)=>continue,
            }
        } else {
            read_setting_in(tx, path).await?
        };
        values.insert(path.to_owned(), value);
        present.insert(path.to_owned(), json!(exists));
    }
    Ok(json!({"values": values, "present": present}))
}

impl RuntimeStore {
    /// A dedicated local UI route. Do not expand the ordinary settings
    /// projection or agent-writable allowlist to include remote destinations.
    pub async fn native_remote_dictation_config(&self) -> Result<crate::native_remote_dictation_contract::RemoteDictationConfig> {
        let mut tx=self.pool().begin().await?;
        let doc=parse_document(read_raw(&mut tx,PORTABLE_KEY).await?,true)?;
        let config=crate::native_remote_dictation_contract::RemoteDictationConfig::from_classic(
            &doc["desktop"]["settings"]["aiDictation"]).map_err(anyhow::Error::msg)?;
        config.validate_native().map_err(anyhow::Error::msg)?;
        tx.commit().await?;
        Ok(config)
    }

    /// Exact three-field CAS against Classic's existing portable owner.
    /// Consent, provider policies and credentials are never migrated or edited.
    pub async fn native_remote_dictation_cas(&self,edit:&crate::native_remote_dictation_contract::RemoteDictationEdit)
        ->Result<crate::native_remote_dictation_contract::RemoteDictationConfig>{
        use crate::native_remote_dictation_contract::RemoteDictationConfig;
        edit.expected.validate_native().map_err(anyhow::Error::msg)?;
        edit.next.validate_native().map_err(anyhow::Error::msg)?;
        let mut tx=self.begin_write().await?;
        let mut doc=parse_document(read_raw(&mut tx,PORTABLE_KEY).await?,true)?;
        let current=RemoteDictationConfig::from_classic(&doc["desktop"]["settings"]["aiDictation"])
            .map_err(anyhow::Error::msg)?;
        if current!=edit.expected{bail!("remote_dictation_settings_conflict");}
        if edit.next!=current{
            let settings=settings_data_mut(&mut doc,true);
            if !settings["aiDictation"].is_object(){settings["aiDictation"]=json!({});}
            let dictation=&mut settings["aiDictation"];
            if current.base_url!=edit.next.base_url{dictation["remoteBaseUrl"]=json!(edit.next.base_url);}
            if current.model!=edit.next.model{dictation["remoteModel"]=json!(edit.next.model);}
            if current.codex_model!=edit.next.codex_model{dictation["codexRealtimeModel"]=json!(edit.next.codex_model);}
            super::configuration_validation::validate_settings(&doc["desktop"]["settings"])?;
            write_raw(&mut tx,PORTABLE_KEY,Some(&doc.to_string())).await?;
        }
        tx.commit().await?;
        Ok(edit.next.clone())
    }

    pub async fn desktop_shared_setting(&self, path: &str) -> Result<Value> {
        validate(path, &default_value(path)?)?;
        let mut tx = self.pool().begin().await?;
        let value = read_setting_in(&mut tx, path).await?.0;
        tx.commit().await?;
        Ok(value)
    }

    /// Distinguish a saved local preference from its compatibility default.
    pub async fn desktop_shared_setting_if_present(&self, path: &str) -> Result<Option<Value>> {
        validate(path, &default_value(path)?)?;
        let mut tx = self.pool().begin().await?;
        let (value,present) = read_setting_in(&mut tx,path).await?;
        tx.commit().await?;
        Ok(present.then_some(value))
    }

    /// Read or migrate only the three Host operational limits. A late legacy
    /// configure cannot overwrite an already saved desktop choice. Startup
    /// flags outside the desktop UI bounds remain usable for legacy clients
    /// until an explicit reviewed desktop preference exists.
    pub async fn resolve_desktop_terminal_host_value(&self, path: &str, configured: u64) -> Result<u64> {
        use crate::desktop_settings_contract::{
            HOST_SCROLLBACK_PATH, HOST_EMPTY_SHUTDOWN_PATH, HOST_DETACHED_SHUTDOWN_PATH,
            valid_terminal_runtime_preference,
        };
        if !matches!(path, HOST_SCROLLBACK_PATH | HOST_EMPTY_SHUTDOWN_PATH | HOST_DETACHED_SHUTDOWN_PATH) {
            bail!("Unsupported terminal Host limit");
        }
        if let Some(value) = self.desktop_shared_setting_if_present(path).await? {
            return value.as_u64().context("Invalid saved terminal Host limit");
        }
        let legacy = json!(configured);
        if legacy != default_value(path)? && valid_terminal_runtime_preference(path, &legacy) {
            let mut fields = Map::new();
            fields.insert(path.to_owned(), legacy);
            let snapshot = self.desktop_shared_seed_local(&Value::Object(fields)).await?;
            return snapshot["values"][path].as_u64().context("Missing migrated terminal Host limit");
        }
        Ok(configured)
    }

    pub async fn resolve_desktop_terminal_retention(&self, configured: u64) -> Result<u64> {
        self.resolve_desktop_terminal_host_value(
            crate::desktop_settings_contract::HOST_SCROLLBACK_PATH, configured,
        ).await
    }

    /// A narrow, secret-free view. Never returns executable paths, tokens or
    /// unrelated portable/cloud configuration settings.
    pub async fn desktop_shared_settings_snapshot(&self) -> Result<Value> {
        let mut tx = self.pool().begin().await?;
        let snapshot = snapshot_in(&mut tx).await?;
        tx.commit().await?;
        Ok(snapshot)
    }

    /// On-demand comparison with the one pre-apply backup already retained
    /// for the current local account. Not server history or a restore source.
    pub async fn native_local_configuration_backup_counts(&self) -> Result<Value> {
        let mut tx = self.pool().begin().await?;
        let account: Option<String> =
            sqlx::query_scalar("SELECT accountId FROM aleraAccount WHERE id = 1")
                .fetch_optional(&mut *tx)
                .await?;
        let backup = match account.filter(|id| !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)) {
            Some(account) => reviewed_backup_document(&mut tx, &format!("configuration.backup.{account}")).await?,
            None => None,
        };
        let Some(backup) = backup else {
            return Ok(json!({"version":1,"changed":null}));
        };
        let current = reviewed_backup_document(&mut tx, PORTABLE_KEY).await?;
        let empty = json!({});
        let current = current.as_ref().map(|doc| settings_data(doc, true)).unwrap_or(&empty);
        let backup = settings_data(&backup, true);
        let paths: [&[&str]; 3] = [
            &["general.confirmProjectRemoval", "general.confirmWorkspaceRemoval",
              "general.showTrayIcon", "general.showDockBadge", "general.showTrayBadge",
              "general.autoArchiveWorkspacesAfterDays"],
            &["terminal.fontSize", "terminal.lineHeight", "terminal.paddingX", "terminal.paddingY",
              "terminal.cursorOpacity", "terminal.backgroundOpacity", "terminal.fontWeight",
              "terminal.tuiScrollSensitivity", "terminal.cursorBlink", "terminal.showComposerByDefault",
              "terminal.cursorShape", "terminal.toolbarCorner"],
            &["editor.tabSize", "editor.autosaveEnabled", "editor.autosaveDelaySeconds"],
        ];
        let mut changed = [0usize; 3];
        for (count, paths) in changed.iter_mut().zip(paths) {
            for &path in paths {
                let (prior, prior_saved) = value_at(backup, path)?;
                let (value, saved) = if let Some(key) = runtime_path(path) {
                    // This is the same preference precedence used by the
                    // desktop settings reader, not the raw portable overlay.
                    runtime_value(path, reviewed_backup_metadata(&mut tx, key, 256).await?)?
                } else {
                    value_at(current, path)?
                };
                *count += usize::from(prior_saved != saved || !equal_value(path, &prior, &value));
            }
        }
        tx.commit().await?;
        Ok(json!({"version":1,"changed":changed}))
    }

    /// Import only reviewed Classic/Native local-only values on first contact.
    /// If GPUI already saved a value, late Classic migration never replaces it.
    pub async fn desktop_shared_seed_local(&self, fields: &Value) -> Result<Value> {
        let fields = fields.as_object().context("Local seed must be an object")?;
        if fields.len() > 8 {
            bail!("Too many local desktop settings");
        }
        for (path, value) in fields {
            if !local_path(path) {
                bail!("Local seed does not allow this field");
            }
            validate(path, value)?;
        }
        let mut tx = self.begin_write().await?;
        let raw: Option<String> =
            sqlx::query_scalar("SELECT value FROM runtimeMetadata WHERE key = ?")
                .bind(LOCAL_KEY)
                .fetch_optional(&mut *tx)
                .await?;
        let mut doc = parse_document(raw, false)?;
        let mut modified = false;
        for (path, value) in fields {
            if !value_at(&doc, path)?.1 {
                put_at(&mut doc, path, value.clone())?;
                modified = true;
            }
        }
        if modified {
            sqlx::query("INSERT INTO runtimeMetadata (key,value,updatedAt) VALUES (?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt")
                .bind(LOCAL_KEY).bind(doc.to_string()).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        self.desktop_shared_settings_snapshot().await
    }

    /// A one-field convenience API. The batch implementation below is also
    /// used by Classic so a multi-field edit is all-or-nothing.
    pub async fn desktop_shared_compare_and_set(
        &self,
        path: &str,
        expected: &Value,
        next: &Value,
    ) -> Result<Value> {
        self.desktop_shared_compare_and_set_batch(&[DesktopSettingChange {
            path: path.to_owned(),
            expected_value: expected.clone(),
            value: next.clone(),
        }])
        .await
    }

    /// Mutate reviewed Classic/GPUI settings in one SQLite transaction.
    /// Validate and compare *all* values before applying any change, and
    /// preserve every unrelated local, portable, or Host runtime field.
    pub async fn desktop_shared_compare_and_set_batch(
        &self,
        changes: &[DesktopSettingChange],
    ) -> Result<Value> {
        if changes.is_empty() || changes.len() > SHARED_DESKTOP_PATHS.len() {
            bail!("Invalid shared settings batch size");
        }
        let mut paths = std::collections::HashSet::new();
        for change in changes {
            if !paths.insert(change.path.as_str()) {
                bail!("Duplicate shared desktop setting path");
            }
            validate(&change.path, &change.expected_value)?;
            validate(&change.path, &change.value)?;
        }
        let mut tx = self.begin_write().await?;
        let mut local = parse_document(read_raw(&mut tx, LOCAL_KEY).await?, false)?;
        let mut portable = parse_document(read_raw(&mut tx, PORTABLE_KEY).await?, true)?;
        let mut local_changed = false;
        let mut portable_changed = false;
        let mut runtime_changes: Vec<(&str, Option<String>)> = Vec::new();
        // First pass compares every field before a single mutation is made.
        for change in changes {
            let path = change.path.as_str();
            let current = if let Some(key) = runtime_path(path) {
                runtime_value(path, read_raw(&mut tx, key).await?)?.0
            } else if local_path(path) {
                value_at(&local, path)?.0
            } else {
                value_at(settings_data(&portable, true), path)?.0
            };
            if !equal_value(path, &current, &change.expected_value) {
                bail!("desktop_settings_revision_conflict");
            }
        }
        for change in changes {
            let path = change.path.as_str();
            if equal_value(path, &change.expected_value, &change.value) {
                continue;
            }
            if let Some(key) = runtime_path(path) {
                let encoded = if change.value.is_null() {
                    None
                } else if let Some(id) = change.value.as_str() {
                    Some(id.to_owned())
                } else {
                    Some(change.value.to_string())
                };
                runtime_changes.push((key, encoded));
            } else if local_path(path) {
                put_at(&mut local, path, change.value.clone())?;
                local_changed = true;
            } else {
                put_at(
                    settings_data_mut(&mut portable, true),
                    path,
                    change.value.clone(),
                )?;
                portable_changed = true;
            }
        }
        if portable_changed {
            super::configuration_validation::validate_settings(&portable["desktop"]["settings"])?;
            write_raw(&mut tx, PORTABLE_KEY, Some(&portable.to_string())).await?;
        }
        if local_changed {
            write_raw(&mut tx, LOCAL_KEY, Some(&local.to_string())).await?;
        }
        let update_runtime_revision = !runtime_changes.is_empty();
        for (key, encoded) in runtime_changes {
            write_raw(&mut tx, key, encoded.as_deref()).await?;
        }
        if update_runtime_revision {
            // Keep Host's normal runtimeSettings revision conflict guard
            // coherent with this alternate, field-scoped mutation path.
            let old = read_raw(&mut tx, RUNTIME_REVISION_KEY).await?;
            let revision = match old {
                Some(raw) => raw
                    .parse::<i64>()
                    .ok()
                    .filter(|v| *v >= 0)
                    .context("Invalid stored Runtime settings revision")?,
                None => 0,
            };
            write_raw(
                &mut tx,
                RUNTIME_REVISION_KEY,
                Some(&(revision.saturating_add(1)).to_string()),
            )
            .await?;
        }
        tx.commit().await?;
        self.desktop_shared_settings_snapshot().await
    }

    /// Import the pre-Rust GPUI default Agent Profile once, and only when it
    /// names an existing Host profile and the Host has no explicit selection.
    /// A tombstone prevents a later GPUI restart from reviving a cleared
    /// Classic default. The old Native JSON remains as rollback evidence.
    pub async fn desktop_shared_seed_native_default_profile(
        &self,
        profile_id: Option<&str>,
    ) -> Result<Value> {
        if let Some(id) = profile_id {
            validate("agents.defaultAgentProfileId", &json!(id))?;
        }
        let mut tx = self.begin_write().await?;
        let completed = read_raw(&mut tx, NATIVE_PROFILE_MIGRATION_KEY).await?;
        if completed.is_none() {
            let host_selected = read_raw(&mut tx, "settings.agents.defaultAgentProfileId").await?;
            if host_selected.is_none() {
                if let Some(id) = profile_id {
                    let exists: Option<i32> =
                        sqlx::query_scalar("SELECT 1 FROM agentProfiles WHERE id = ? LIMIT 1")
                            .bind(id)
                            .fetch_optional(&mut *tx)
                            .await?;
                    if exists.is_some() {
                        write_raw(&mut tx, "settings.agents.defaultAgentProfileId", Some(id))
                            .await?;
                    }
                }
            }
            write_raw(&mut tx, NATIVE_PROFILE_MIGRATION_KEY, Some("true")).await?;
        }
        tx.commit().await?;
        self.desktop_shared_settings_snapshot().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, expected: Value, value: Value) -> DesktopSettingChange {
        DesktopSettingChange {
            path: path.into(),
            expected_value: expected,
            value,
        }
    }

    #[tokio::test]
    async fn classic_and_native_share_local_external_editor_without_executable_paths() {
        let temp = tempfile::tempdir().unwrap();
        let classic = RuntimeStore::open_for_test(temp.path()).await.unwrap();
        let native = RuntimeStore::open(temp.path()).await.unwrap();
        let initial = classic.desktop_shared_settings_snapshot().await.unwrap();
        assert_eq!(
            initial["values"].as_object().unwrap().len(),
            SHARED_DESKTOP_PATHS.len()
        );
        assert_eq!(initial["values"]["editor.externalEditor"], "zed");
        assert_eq!(initial["present"]["editor.externalEditor"], false);

        classic
            .desktop_shared_seed_local(&json!({"editor.externalEditor":"vscode"}))
            .await
            .unwrap();
        // A later first-run seed must never replace an existing Classic choice.
        native
            .desktop_shared_seed_local(&json!({"editor.externalEditor":"zed"}))
            .await
            .unwrap();
        let updated = native
            .desktop_shared_compare_and_set(
                "editor.externalEditor",
                &json!("vscode"),
                &json!("zed"),
            )
            .await
            .unwrap();
        assert_eq!(updated["values"]["editor.externalEditor"], "zed");
        assert!(classic
            .desktop_shared_compare_and_set(
                "editor.externalEditor",
                &json!("vscode"),
                &json!("zed"),
            )
            .await
            .is_err());
        for unsafe_value in [
            json!("cmd.exe"),
            json!({"path":"C:/unsafe.exe"}),
            json!(true),
        ] {
            assert!(classic
                .desktop_shared_compare_and_set(
                    "editor.externalEditor",
                    &json!("zed"),
                    &unsafe_value,
                )
                .await
                .is_err());
        }
        let persisted = RuntimeStore::open(temp.path()).await.unwrap();
        assert_eq!(
            persisted
                .desktop_shared_setting("editor.externalEditor")
                .await
                .unwrap(),
            json!("zed")
        );
        assert!(
            persisted.configuration_settings().await.unwrap()["editor"]
                .get("externalEditor")
                .is_none(),
            "Local editor choice must never enter portable/cloud settings"
        );
    }

    #[tokio::test]
    async fn terminal_color_overrides_share_classic_portable_map_and_reject_stale_drafts(){
        let dir=tempfile::tempdir().unwrap();
        let classic=RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let native=RuntimeStore::open(dir.path()).await.unwrap();
        let path="terminal.colorOverrides";
        let empty=json!({"foreground":null,"background":null,"cursor":null,"selection":null});
        assert_eq!(classic.desktop_shared_setting(path).await.unwrap(),empty);
        let first=json!({"foreground":"ABCDEF","cursor":"#ff0022"});
        let next=json!({"foreground":"#abcdef","background":"#010203","cursor":"#ff0022"});
        native.desktop_shared_compare_and_set(path,&json!({}),&first).await.unwrap();
        classic.desktop_shared_compare_and_set(path,&first,&next).await.unwrap();
        assert!(native.desktop_shared_compare_and_set(path,&first,&empty).await.is_err());
        let saved=classic.desktop_shared_setting(path).await.unwrap();
        assert_eq!(saved,json!({"foreground":"#abcdef","background":"#010203","cursor":"#ff0022","selection":null}));
        assert_eq!(classic.configuration_settings().await.unwrap()["terminal"]["colorOverrides"],saved);
        assert!(native.desktop_shared_compare_and_set(path,&saved,&json!({"cursor":"oops"})).await.is_err());
        native.desktop_shared_compare_and_set(path,&saved,&empty).await.unwrap();
        assert_eq!(classic.desktop_shared_setting(path).await.unwrap(),empty);
    }

    #[tokio::test]
    async fn terminal_runtime_preferences_are_local_and_migrate_without_overwriting() {
        let dir=tempfile::tempdir().unwrap();
        let classic=RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let native=RuntimeStore::open(dir.path()).await.unwrap();
        let retention="terminal.hostScrollbackBytes";
        let fps="terminal.outputRefreshFps";
        let budget="terminal.bufferBudgetMegabytes";
        assert_eq!(classic.desktop_shared_setting(budget).await.unwrap(),256);
        classic.desktop_shared_seed_local(&json!({"terminal.bufferBudgetMegabytes":512})).await.unwrap();
        native.desktop_shared_compare_and_set(budget,&json!(512),&json!(0)).await.unwrap();
        classic.desktop_shared_seed_local(&json!({"terminal.bufferBudgetMegabytes":512})).await.unwrap();
        assert_eq!(classic.desktop_shared_setting(budget).await.unwrap(),0);
        assert!(classic.desktop_shared_setting_if_present(retention).await.unwrap().is_none());
        assert_eq!(classic.desktop_shared_setting(retention).await.unwrap(),10_000_000);
        assert_eq!(classic.resolve_desktop_terminal_retention(30_000_000).await.unwrap(),30_000_000);
        classic.desktop_shared_seed_local(&json!({"terminal.hostScrollbackBytes":10_000_000,"terminal.outputRefreshFps":25})).await.unwrap();
        native.desktop_shared_compare_and_set(retention,&json!(30_000_000),&json!(40_000_000)).await.unwrap();
        native.desktop_shared_compare_and_set(fps,&json!(25),&json!(60)).await.unwrap();
        classic.desktop_shared_seed_local(&json!({"terminal.hostScrollbackBytes":30_000_000,"terminal.outputRefreshFps":25})).await.unwrap();
        assert_eq!(classic.desktop_shared_setting(retention).await.unwrap(),40_000_000);
        assert_eq!(classic.resolve_desktop_terminal_retention(25_000_000).await.unwrap(),40_000_000);
        assert_eq!(classic.desktop_shared_setting(fps).await.unwrap(),60);
        assert!(classic.desktop_shared_compare_and_set(retention,&json!(30_000_000),&json!(20_000_000)).await.is_err());
        assert!(native.desktop_shared_compare_and_set(fps,&json!(60),&json!(121)).await.is_err());
        let portable=classic.configuration_settings().await.unwrap();
        assert!(portable["terminal"].get("hostScrollbackBytes").is_none());
        assert!(portable["terminal"].get("outputRefreshFps").is_none());
        assert!(portable["terminal"].get("bufferBudgetMegabytes").is_none());
        let reopened=RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(reopened.desktop_shared_setting_if_present(retention).await.unwrap(),Some(json!(40_000_000)));
    }

    #[tokio::test]
    async fn terminal_host_lifecycle_values_are_local_and_survive_stale_configure() {
        use crate::desktop_settings_contract::{HOST_EMPTY_SHUTDOWN_PATH, HOST_DETACHED_SHUTDOWN_PATH};
        let dir = tempfile::tempdir().unwrap();
        let classic = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let native = RuntimeStore::open(dir.path()).await.unwrap();
        for (path, default, legacy, next, stale) in [
            (HOST_EMPTY_SHUTDOWN_PATH, 30, 120, 300, 60),
            (HOST_DETACHED_SHUTDOWN_PATH, 3600, 7200, 14400, 1800),
        ] {
            assert_eq!(classic.desktop_shared_setting(path).await.unwrap(), default);
            assert!(classic.desktop_shared_setting_if_present(path).await.unwrap().is_none());
            assert_eq!(classic.resolve_desktop_terminal_host_value(path, legacy).await.unwrap(), legacy);
            native.desktop_shared_compare_and_set(path, &json!(legacy), &json!(next)).await.unwrap();
            assert_eq!(classic.resolve_desktop_terminal_host_value(path, stale).await.unwrap(), next);
            let mut seed = Map::new();
            seed.insert(path.to_owned(), json!(legacy));
            classic.desktop_shared_seed_local(&Value::Object(seed)).await.unwrap();
            assert_eq!(classic.desktop_shared_setting(path).await.unwrap(), next);
            assert!(native.desktop_shared_compare_and_set(path, &json!(next), &json!(4)).await.is_err());
            let field = path.split_once('.').unwrap().1;
            assert!(classic.configuration_settings().await.unwrap()["terminal"].get(field).is_none());
        }
        let reopened = RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(reopened.resolve_desktop_terminal_host_value(HOST_EMPTY_SHUTDOWN_PATH, 30).await.unwrap(), 300);
        assert_eq!(reopened.resolve_desktop_terminal_host_value(HOST_DETACHED_SHUTDOWN_PATH, 3600).await.unwrap(), 14400);
        assert!(reopened.resolve_desktop_terminal_host_value("terminal.outputRefreshFps", 60).await.is_err());
    }

    #[tokio::test]
    async fn login_shell_choice_is_shared_local_and_migrates_only_once(){
        let dir=tempfile::tempdir().unwrap();
        let classic=RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let gpui=RuntimeStore::open(dir.path()).await.unwrap();
        let path="terminal.loginShell";
        assert!(classic.desktop_shared_setting(path).await.unwrap().is_null());
        classic.desktop_shared_seed_local(&json!({"terminal.loginShell":true})).await.unwrap();
        gpui.desktop_shared_compare_and_set(path,&json!(true),&json!(false)).await.unwrap();
        classic.desktop_shared_seed_local(&json!({"terminal.loginShell":true})).await.unwrap();
        assert_eq!(classic.desktop_shared_setting(path).await.unwrap(),false);
        assert!(classic.desktop_shared_compare_and_set(path,&json!(true),&Value::Null).await.is_err());
        assert!(gpui.desktop_shared_compare_and_set(path,&json!(false),&json!("bash")).await.is_err());
        assert!(classic.configuration_settings().await.unwrap()["terminal"].get("loginShell").is_none());
        gpui.desktop_shared_compare_and_set(path,&json!(false),&Value::Null).await.unwrap();
        assert!(classic.desktop_shared_setting(path).await.unwrap().is_null());
    }

    #[tokio::test]
    async fn dictation_shared_preferences_use_portable_cas_without_private_fields() {
        let dir=tempfile::tempdir().unwrap();
        let classic=RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let native=RuntimeStore::open(dir.path()).await.unwrap();
        let initial=classic.desktop_shared_settings_snapshot().await.unwrap();
        assert_eq!(initial["values"]["aiDictation.enabled"],false);
        assert_eq!(initial["values"]["aiDictation.transcriptionEngine"],"localWhisper");
        assert!(initial["values"]["aiDictation.language"].is_null());
        assert_eq!(initial["values"]["aiDictation.rewriteMode"],"off");
        assert_eq!(initial["values"]["aiDictation.timeoutSeconds"],60);
        assert_eq!(initial["present"]["aiDictation.language"],false);
        let changes=[
            DesktopSettingChange{path:"aiDictation.transcriptionEngine".into(),expected_value:json!("localWhisper"),value:json!("systemOnDevice")},
            DesktopSettingChange{path:"aiDictation.language".into(),expected_value:Value::Null,value:json!("zh-TW")},
            DesktopSettingChange{path:"aiDictation.rewriteMode".into(),expected_value:json!("off"),value:json!("cleanUp")},
            DesktopSettingChange{path:"aiDictation.timeoutSeconds".into(),expected_value:json!(60),value:json!(90)},
        ];
        let saved=native.desktop_shared_compare_and_set_batch(&changes).await.unwrap();
        assert_eq!(saved["values"]["aiDictation.language"],"zh-TW");
        assert_eq!(classic.desktop_shared_setting("aiDictation.rewriteMode").await.unwrap(),"cleanUp");
        assert!(classic.desktop_shared_compare_and_set_batch(&changes).await.is_err());
        assert!(native.desktop_shared_compare_and_set("aiDictation.remoteConsentVersion",&Value::Null,&json!(1)).await.is_err());
        assert!(native.desktop_shared_compare_and_set("aiDictation.remoteBaseUrl",&Value::Null,&json!("https://example.invalid")).await.is_err());
        assert!(native.desktop_shared_compare_and_set("aiDictation.language",&json!("zh-TW"),&json!("../private")).await.is_err());
        let portable=classic.configuration_settings().await.unwrap();
        assert_eq!(portable["aiDictation"]["language"],"zh-TW");
        assert_eq!(portable["aiDictation"]["timeoutSeconds"],90);
        for key in ["remoteConsentVersion","systemRecognitionConsentVersion","localModelId","apiToken"] {
            assert!(portable["aiDictation"].get(key).is_none());
            if key!="localModelId" {assert!(saved["values"].get(format!("aiDictation.{key}")).is_none());}
        }
        native.desktop_shared_compare_and_set("aiDictation.language",&json!("zh-TW"),&Value::Null).await.unwrap();
        assert!(classic.desktop_shared_setting("aiDictation.language").await.unwrap().is_null());
        drop(classic);drop(native);
        let restarted=RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(restarted.desktop_shared_setting("aiDictation.transcriptionEngine").await.unwrap(),"systemOnDevice");
        assert!(restarted.desktop_shared_setting("aiDictation.language").await.unwrap().is_null());
    }

    #[tokio::test]
    async fn whisper_model_selection_migrates_locally_and_rejects_stale_cas() {
        let dir=tempfile::tempdir().unwrap();
        let classic=RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let native=RuntimeStore::open(dir.path()).await.unwrap();
        let path=crate::whisper_models::LOCAL_MODEL_PATH;
        let initial=classic.desktop_shared_settings_snapshot().await.unwrap();
        assert_eq!(initial["values"][path],"whisper-base");
        assert_eq!(initial["present"][path],false);
        classic.desktop_shared_seed_local(&json!({(path):"whisper-small"})).await.unwrap();
        native.desktop_shared_compare_and_set(path,&json!("whisper-small"),&json!("whisper-tiny")).await.unwrap();
        classic.desktop_shared_seed_local(&json!({(path):"whisper-small"})).await.unwrap();
        assert_eq!(classic.desktop_shared_setting(path).await.unwrap(),"whisper-tiny");
        assert!(classic.desktop_shared_compare_and_set(path,&json!("whisper-small"),&json!("whisper-base")).await.is_err());
        assert!(native.desktop_shared_compare_and_set(path,&json!("whisper-tiny"),&json!("../private")).await.is_err());
        assert!(classic.configuration_settings().await.unwrap()["aiDictation"].get("localModelId").is_none());
        drop(classic);drop(native);
        assert_eq!(RuntimeStore::open(dir.path()).await.unwrap().desktop_shared_setting(path).await.unwrap(),"whisper-tiny");
    }

    #[tokio::test]
    async fn builtin_mcp_setting_is_local_boolean_and_shared() {
        let dir = tempfile::tempdir().unwrap();
        let classic = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let native = RuntimeStore::open(dir.path()).await.unwrap();
        let path = "agents.builtinMcpEnabled";
        let initial = classic.desktop_shared_setting(path).await.unwrap();
        assert!(initial.is_boolean());
        classic
            .desktop_shared_compare_and_set(path, &initial, &json!(!initial.as_bool().unwrap()))
            .await
            .unwrap();
        let changed = native.desktop_shared_setting(path).await.unwrap();
        assert_ne!(changed, initial);
        assert!(native
            .desktop_shared_compare_and_set(path, &initial, &json!(true))
            .await
            .is_err());
        assert!(native
            .desktop_shared_compare_and_set(path, &changed, &json!("true"))
            .await
            .is_err());
        assert!(native.configuration_settings().await.unwrap()["agents"]
            .get("builtinMcpEnabled")
            .is_none());
        drop(classic);
        drop(native);
        let restarted = RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(
            restarted.desktop_shared_setting(path).await.unwrap(),
            changed
        );
    }

    #[tokio::test]
    async fn classic_and_native_share_two_row_tabs_with_stale_writer_rejection() {
        let dir = tempfile::tempdir().unwrap();
        let classic = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let native = RuntimeStore::open(dir.path()).await.unwrap();
        let initial = classic.desktop_shared_settings_snapshot().await.unwrap();
        assert_eq!(initial["values"]["editor.twoRowTabs"], false);
        assert_eq!(initial["present"]["editor.twoRowTabs"], false);

        let migrated = classic
            .desktop_shared_seed_local(&json!({"editor.twoRowTabs": true}))
            .await
            .unwrap();
        assert_eq!(migrated["values"]["editor.twoRowTabs"], true);
        assert_eq!(migrated["present"]["editor.twoRowTabs"], true);
        // A later Native-only migration cannot overwrite Classic's choice.
        native
            .desktop_shared_seed_local(&json!({"editor.twoRowTabs": false}))
            .await
            .unwrap();
        assert_eq!(
            native
                .desktop_shared_setting("editor.twoRowTabs")
                .await
                .unwrap(),
            true
        );

        native
            .desktop_shared_compare_and_set("editor.twoRowTabs", &json!(true), &json!(false))
            .await
            .unwrap();
        assert_eq!(
            classic
                .desktop_shared_setting("editor.twoRowTabs")
                .await
                .unwrap(),
            false
        );
        assert!(classic
            .desktop_shared_compare_and_set("editor.twoRowTabs", &json!(true), &json!(false))
            .await
            .is_err());
        assert!(classic
            .desktop_shared_compare_and_set("editor.twoRowTabs", &json!(false), &json!("false"))
            .await
            .is_err());
        drop(classic);
        drop(native);
        let restarted = RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(
            restarted
                .desktop_shared_setting("editor.twoRowTabs")
                .await
                .unwrap(),
            false
        );
    }

    #[tokio::test]
    async fn classic_and_gpui_share_quota_pin_keys_without_losing_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let classic = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let gpui = RuntimeStore::open(dir.path()).await.unwrap();
        let initial = classic.desktop_shared_settings_snapshot().await.unwrap();
        assert_eq!(initial["values"]["agents.quotaUnpinnedKeys"], json!([]));
        assert_eq!(initial["present"]["agents.quotaUnpinnedKeys"], false);

        let classic_pins = json!(["claude:default", "agy", "codex:work"]);
        let migrated = classic
            .desktop_shared_seed_local(&json!({"agents.quotaUnpinnedKeys": classic_pins}))
            .await
            .unwrap();
        assert_eq!(migrated["values"]["agents.quotaUnpinnedKeys"], classic_pins);
        assert_eq!(migrated["present"]["agents.quotaUnpinnedKeys"], true);
        // A late Classic startup with stale local preferences cannot overwrite GPUI.
        gpui.desktop_shared_seed_local(&json!({"agents.quotaUnpinnedKeys": ["grok"]}))
            .await
            .unwrap();
        assert_eq!(
            gpui.desktop_shared_setting("agents.quotaUnpinnedKeys")
                .await
                .unwrap(),
            classic_pins,
        );
        let updated = json!(["claude:default", "codex:work"]);
        gpui.desktop_shared_compare_and_set("agents.quotaUnpinnedKeys", &classic_pins, &updated)
            .await
            .unwrap();
        assert_eq!(
            classic
                .desktop_shared_setting("agents.quotaUnpinnedKeys")
                .await
                .unwrap(),
            updated,
        );
        assert!(classic
            .desktop_shared_compare_and_set("agents.quotaUnpinnedKeys", &classic_pins, &json!([]))
            .await
            .is_err());
        assert!(gpui
            .desktop_shared_compare_and_set(
                "agents.quotaUnpinnedKeys",
                &updated,
                &json!(["unsupported"])
            )
            .await
            .is_err());
        assert_eq!(
            classic
                .desktop_shared_setting("editor.twoRowTabs")
                .await
                .unwrap(),
            json!(false),
        );
        drop(classic);
        drop(gpui);
        let restarted = RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(
            restarted
                .desktop_shared_setting("agents.quotaUnpinnedKeys")
                .await
                .unwrap(),
            updated,
        );
    }

    async fn create_profile(store: &RuntimeStore, id: &str) {
        let now = chrono::Utc::now();
        store
            .upsert_agent_profile(
                super::super::AgentProfile {
                    id: id.into(),
                    name: format!("Shared test {id}"),
                    sort_order: 0,
                    agent_type: "codex".into(),
                    command: "codex".into(),
                    launch_mode: super::super::AgentProfileLaunchMode::Command,
                    managed_config: None,
                    custom_prompt: String::new(),
                    description: String::new(),
                    quota_group: None,
                    revision: 0,
                    created_at: now,
                    updated_at: now,
                },
                None,
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn independent_classic_and_gpui_stores_share_explorer_preferences_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let classic = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let native = RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(
            classic
                .desktop_shared_setting("explorer.showHiddenFiles")
                .await
                .unwrap(),
            false
        );
        let classic_seed = classic
            .desktop_shared_seed_local(&json!({
                "explorer.showHiddenFiles": true,
                "explorer.showIgnoredFiles": false,
            }))
            .await
            .unwrap();
        assert_eq!(classic_seed["values"]["explorer.showHiddenFiles"], true);
        // Legacy GPUI startup arrives late; Classic's explicit choice wins.
        native
            .desktop_shared_seed_local(&json!({
                "explorer.showHiddenFiles": false,
                "explorer.showIgnoredFiles": true,
            }))
            .await
            .unwrap();
        assert_eq!(
            native
                .desktop_shared_setting("explorer.showHiddenFiles")
                .await
                .unwrap(),
            true
        );
        assert_eq!(
            native
                .desktop_shared_setting("explorer.showIgnoredFiles")
                .await
                .unwrap(),
            false
        );
        native
            .desktop_shared_compare_and_set(
                "explorer.showIgnoredFiles",
                &json!(false),
                &json!(true),
            )
            .await
            .unwrap();
        assert_eq!(
            classic
                .desktop_shared_setting("explorer.showIgnoredFiles")
                .await
                .unwrap(),
            true
        );
        assert!(classic
            .desktop_shared_compare_and_set(
                "explorer.showIgnoredFiles",
                &json!(false),
                &json!(false)
            )
            .await
            .is_err());
        let restart = RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(
            restart
                .desktop_shared_setting("explorer.showHiddenFiles")
                .await
                .unwrap(),
            true
        );
        assert_eq!(
            restart
                .desktop_shared_setting("explorer.showIgnoredFiles")
                .await
                .unwrap(),
            true
        );
    }

    #[tokio::test]
    async fn existing_native_default_profile_is_migrated_once_and_cannot_reappear_after_clear() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        create_profile(&store, "native_one").await;
        create_profile(&store, "native_two").await;
        store
            .desktop_shared_seed_native_default_profile(Some("native_one"))
            .await
            .unwrap();
        assert_eq!(
            store
                .desktop_shared_setting("agents.defaultAgentProfileId")
                .await
                .unwrap(),
            "native_one"
        );
        store
            .desktop_shared_compare_and_set(
                "agents.defaultAgentProfileId",
                &json!("native_one"),
                &Value::Null,
            )
            .await
            .unwrap();
        store
            .desktop_shared_seed_native_default_profile(Some("native_two"))
            .await
            .unwrap();
        assert_eq!(
            store
                .desktop_shared_setting("agents.defaultAgentProfileId")
                .await
                .unwrap(),
            Value::Null
        );
        assert_eq!(
            RuntimeStore::open(dir.path())
                .await
                .unwrap()
                .desktop_shared_setting("agents.defaultAgentProfileId")
                .await
                .unwrap(),
            Value::Null
        );
    }

    #[tokio::test]
    async fn shared_runtime_safety_and_profile_are_authoritative_and_survive_restart() {
        let temp = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(temp.path()).await.unwrap();
        create_profile(&store, "prof_alpha").await;
        let initial = store.desktop_shared_settings_snapshot().await.unwrap();
        assert_eq!(initial["values"]["general.confirmProjectRemoval"], true);
        assert_eq!(initial["values"]["general.confirmWorkspaceRemoval"], true);
        assert_eq!(
            initial["values"]["general.autoArchiveWorkspacesAfterDays"],
            30
        );
        assert!(initial["values"]["agents.defaultAgentProfileId"].is_null());
        store
            .desktop_shared_compare_and_set_batch(&[
                change("general.confirmProjectRemoval", json!(true), json!(false)),
                change("general.confirmWorkspaceRemoval", json!(true), json!(false)),
                change(
                    "general.autoArchiveWorkspacesAfterDays",
                    json!(30),
                    json!(7),
                ),
                change(
                    "agents.defaultAgentProfileId",
                    Value::Null,
                    json!("prof_alpha"),
                ),
            ])
            .await
            .unwrap();
        let runtime = store.runtime_settings().await.unwrap();
        assert!(!runtime.confirm_project_removal);
        assert!(!runtime.confirm_workspace_removal);
        assert_eq!(runtime.auto_archive_workspaces_after_days, 7);
        assert_eq!(
            runtime.default_agent_profile_id.as_deref(),
            Some("prof_alpha")
        );
        assert_eq!(
            store.configuration_settings().await.unwrap()["general"]["confirmProjectRemoval"],
            false
        );
        assert_eq!(
            store
                .desktop_shared_setting("agents.defaultAgentProfileId")
                .await
                .unwrap(),
            "prof_alpha"
        );
        assert_eq!(
            store
                .get_metadata(RUNTIME_REVISION_KEY)
                .await
                .unwrap()
                .as_deref(),
            Some("1")
        );
        let reopened = RuntimeStore::open(temp.path()).await.unwrap();
        assert_eq!(
            reopened
                .desktop_shared_setting("general.autoArchiveWorkspacesAfterDays")
                .await
                .unwrap(),
            7
        );
        assert_eq!(
            reopened
                .desktop_shared_setting("agents.defaultAgentProfileId")
                .await
                .unwrap(),
            "prof_alpha"
        );
        reopened
            .desktop_shared_compare_and_set(
                "agents.defaultAgentProfileId",
                &json!("prof_alpha"),
                &Value::Null,
            )
            .await
            .unwrap();
        assert_eq!(
            reopened
                .runtime_settings()
                .await
                .unwrap()
                .default_agent_profile_id,
            None
        );
    }

    #[tokio::test]
    async fn expanded_native_portable_controls_roundtrip_into_classic_configuration() {
        let temp = tempfile::tempdir().unwrap();
        let classic = RuntimeStore::open_for_test(temp.path()).await.unwrap();
        let native = RuntimeStore::open(temp.path()).await.unwrap();
        let defaults = native.desktop_shared_settings_snapshot().await.unwrap();
        // Keep the snapshot coverage aligned with the shared settings registry.
        assert_eq!(
            defaults["values"].as_object().unwrap().len(),
            SHARED_DESKTOP_PATHS.len()
        );
        assert_eq!(
            defaults["values"]["agents.showTaskSummariesInSidebar"],
            false
        );
        assert_eq!(defaults["values"]["editor.twoRowTabs"], false);
        assert_eq!(defaults["values"]["terminal.fontFamily"], "JetBrains Mono");
        assert_eq!(defaults["values"]["editor.autosaveDelaySeconds"], 1);
        assert_eq!(
            defaults["values"]["editor.quickOpenExcludedDirectories"][0],
            "node_modules"
        );
        native
            .desktop_shared_compare_and_set_batch(&[
                change(
                    "terminal.fontFamily",
                    json!("Consolas"),
                    json!("Cascadia Code"),
                ),
                change("terminal.cursorShape", json!("block"), json!("underline")),
                change("terminal.lineHeight", json!(1.3), json!(1.6)),
                change("terminal.backgroundOpacity", json!(1.0), json!(0.8)),
                change("editor.autosaveDelaySeconds", json!(1), json!(7)),
                change(
                    "editor.themeName",
                    json!("Alera"),
                    json!("Tokyo Night Dark"),
                ),
                change("agents.showTabTitlesInSidebar", json!(false), json!(true)),
                change(
                    "agents.showTaskSummariesInSidebar",
                    json!(false),
                    json!(true),
                ),
                change("general.showTrayIcon", json!(true), json!(false)),
            ])
            .await
            .unwrap_err(); // Incorrect expected value blocks *all* writes.
        assert_eq!(
            classic
                .desktop_shared_setting("terminal.cursorShape")
                .await
                .unwrap(),
            "block"
        );
        assert_eq!(
            classic
                .desktop_shared_setting("general.showTrayIcon")
                .await
                .unwrap(),
            true
        );
        let updated = native
            .desktop_shared_compare_and_set_batch(&[
                change(
                    "terminal.fontFamily",
                    json!("JetBrains Mono"),
                    json!("Cascadia Code"),
                ),
                change("terminal.cursorShape", json!("block"), json!("underline")),
                change("terminal.lineHeight", json!(1.3), json!(1.6)),
                change("terminal.backgroundOpacity", json!(1.0), json!(0.8)),
                change("editor.autosaveDelaySeconds", json!(1), json!(7)),
                change(
                    "editor.themeName",
                    json!("Alera"),
                    json!("Tokyo Night Dark"),
                ),
                change("agents.showTabTitlesInSidebar", json!(false), json!(true)),
                change(
                    "agents.showTaskSummariesInSidebar",
                    json!(false),
                    json!(true),
                ),
                change("general.showTrayIcon", json!(true), json!(false)),
            ])
            .await
            .unwrap();
        assert_eq!(updated["values"]["terminal.lineHeight"], json!(1.6));
        let classic_config = classic.configuration_settings().await.unwrap();
        assert_eq!(classic_config["terminal"]["fontFamily"], "Cascadia Code");
        assert_eq!(classic_config["terminal"]["cursorShape"], "underline");
        assert_eq!(classic_config["editor"]["autosaveDelaySeconds"], 7);
        let old_excluded = defaults["values"]["editor.quickOpenExcludedDirectories"].clone();
        let new_excluded = json!(["node_modules", "generated"]);
        native
            .desktop_shared_compare_and_set(
                "editor.quickOpenExcludedDirectories",
                &old_excluded,
                &new_excluded,
            )
            .await
            .unwrap();
        assert_eq!(
            classic.configuration_settings().await.unwrap()["editor"]
                ["quickOpenExcludedDirectories"],
            new_excluded
        );
        assert!(classic
            .desktop_shared_compare_and_set(
                "editor.quickOpenExcludedDirectories",
                &old_excluded,
                &json!(["vendor"]),
            )
            .await
            .is_err());
        assert!(classic
            .desktop_shared_compare_and_set(
                "editor.quickOpenExcludedDirectories",
                &new_excluded,
                &json!(["vendor", "VENDOR"]),
            )
            .await
            .is_err());
        assert_eq!(classic_config["agents"]["showTabTitlesInSidebar"], true);
        assert_eq!(classic_config["agents"]["showTaskSummariesInSidebar"], true);
        assert_eq!(classic_config["general"]["showTrayIcon"], false);
        assert!(classic
            .desktop_shared_compare_and_set("terminal.cursorShape", &json!("block"), &json!("bar"),)
            .await
            .is_err());
        assert!(native
            .desktop_shared_compare_and_set("editor.autosaveDelaySeconds", &json!(7), &json!(0),)
            .await
            .is_err());
        let restart = RuntimeStore::open(temp.path()).await.unwrap();
        assert_eq!(
            restart
                .desktop_shared_setting("terminal.fontFamily")
                .await
                .unwrap(),
            "Cascadia Code"
        );
        assert_eq!(
            restart
                .desktop_shared_setting("editor.themeName")
                .await
                .unwrap(),
            "Tokyo Night Dark"
        );
        assert_eq!(
            restart
                .desktop_shared_setting("editor.quickOpenExcludedDirectories")
                .await
                .unwrap(),
            new_excluded
        );
    }

    #[tokio::test]
    async fn mixed_local_portable_and_runtime_batch_is_atomic_on_stale_or_invalid_input() {
        let temp = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(temp.path()).await.unwrap();
        store
            .desktop_shared_compare_and_set_batch(&[
                change(
                    "general.language",
                    json!("system"),
                    json!("traditionalChinese"),
                ),
                change("editor.tabSize", json!(4), json!(8)),
                change("general.confirmWorkspaceRemoval", json!(true), json!(false)),
            ])
            .await
            .unwrap();
        let stale = store
            .desktop_shared_compare_and_set_batch(&[
                change(
                    "general.language",
                    json!("traditionalChinese"),
                    json!("english"),
                ),
                change("editor.tabSize", json!(4), json!(2)),
            ])
            .await;
        assert!(stale.is_err());
        assert_eq!(
            store
                .desktop_shared_setting("general.language")
                .await
                .unwrap(),
            "traditionalChinese"
        );
        assert_eq!(
            store
                .desktop_shared_setting("editor.tabSize")
                .await
                .unwrap(),
            8
        );
        assert_eq!(
            store
                .desktop_shared_setting("general.confirmWorkspaceRemoval")
                .await
                .unwrap(),
            false
        );
        assert!(store
            .desktop_shared_compare_and_set_batch(&[
                change("editor.tabSize", json!(8), json!(6)),
                change(
                    "agents.defaultAgentProfileId",
                    Value::Null,
                    json!("../unsafe")
                ),
            ])
            .await
            .is_err());
        assert_eq!(
            store
                .desktop_shared_setting("editor.tabSize")
                .await
                .unwrap(),
            8
        );
        assert!(store
            .desktop_shared_compare_and_set_batch(&[
                change("editor.tabSize", json!(8), json!(6)),
                change("editor.tabSize", json!(8), json!(7)),
            ])
            .await
            .is_err());
        assert!(store
            .desktop_shared_compare_and_set("agents.apiKey", &Value::Null, &json!("key"))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn native_profile_seed_is_one_time_and_does_not_resurrect_cleared_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(temp.path()).await.unwrap();
        create_profile(&store, "good_profile").await;
        assert!(store
            .desktop_shared_seed_native_default_profile(Some("../escape"))
            .await
            .is_err());
        assert!(store
            .desktop_shared_seed_native_default_profile(Some("missing_profile"))
            .await
            .is_ok());
        assert!(store
            .desktop_shared_setting("agents.defaultAgentProfileId")
            .await
            .unwrap()
            .is_null());
        store
            .desktop_shared_compare_and_set(
                "agents.defaultAgentProfileId",
                &Value::Null,
                &json!("good_profile"),
            )
            .await
            .unwrap();
        store
            .desktop_shared_compare_and_set(
                "agents.defaultAgentProfileId",
                &json!("good_profile"),
                &Value::Null,
            )
            .await
            .unwrap();
        store
            .desktop_shared_seed_native_default_profile(Some("good_profile"))
            .await
            .unwrap();
        assert!(store
            .desktop_shared_setting("agents.defaultAgentProfileId")
            .await
            .unwrap()
            .is_null());
    }

    #[tokio::test]
    async fn shared_settings_seed_and_cas_preserve_classic_and_native_values() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let start = store.desktop_shared_settings_snapshot().await.unwrap();
        assert_eq!(start["values"]["general.language"], "system");
        assert_eq!(start["present"]["general.language"], false);
        assert_eq!(start["values"]["terminal.fontSize"], json!(13.0));
        store
            .desktop_shared_seed_local(&json!({
                "general.language":"traditionalChinese",
                "general.autoGitFetchEnabled":false,
                "general.autoGitFetchIntervalMinutes":7,
            }))
            .await
            .unwrap();
        assert_eq!(
            store
                .desktop_shared_setting("general.language")
                .await
                .unwrap(),
            "traditionalChinese"
        );
        store
            .desktop_shared_compare_and_set(
                "general.language",
                &json!("traditionalChinese"),
                &json!("japanese"),
            )
            .await
            .unwrap();
        // A delayed Classic first-run import must never undo GPUI's edit.
        store
            .desktop_shared_seed_local(&json!({"general.language":"english"}))
            .await
            .unwrap();
        assert_eq!(
            store
                .desktop_shared_setting("general.language")
                .await
                .unwrap(),
            "japanese"
        );
        assert!(store
            .desktop_shared_compare_and_set("general.language", &json!("english"), &json!("system"))
            .await
            .is_err());
        assert_eq!(
            store
                .desktop_shared_setting("general.autoGitFetchIntervalMinutes")
                .await
                .unwrap(),
            7
        );
        let reopen = RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(
            reopen
                .desktop_shared_setting("general.language")
                .await
                .unwrap(),
            "japanese"
        );
    }

    #[tokio::test]
    async fn keyboard_cas_reads_classic_and_preserves_unrelated_and_future_values() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let defaults = store.desktop_shared_settings_snapshot().await.unwrap();
        assert_eq!(defaults["values"]["keyboard.overrides"], json!({}));
        assert_eq!(defaults["values"]["keyboard.terminalPolicy"], json!("appFirst"));
        let classic = json!({"newTerminalTab": ["Mod+F8"], "closeTab": [], "futureAction": ["Mod+F10"]});
        store.configuration_update_settings(json!({"keyboard": {"overrides": classic, "terminalPolicy":"terminalFirst"}, "editor":{"tabSize":8}})).await.unwrap();
        let snapshot = store.desktop_shared_settings_snapshot().await.unwrap();
        assert_eq!(snapshot["values"]["keyboard.overrides"], classic);
        assert_eq!(snapshot["values"]["keyboard.terminalPolicy"], "terminalFirst");
        let mut changed = classic.clone();
        changed.as_object_mut().unwrap().remove("closeTab");
        store.desktop_shared_compare_and_set("keyboard.overrides", &classic, &changed).await.unwrap();
        assert!(store.desktop_shared_compare_and_set("keyboard.overrides", &classic, &json!({})).await.is_err());
        assert!(store.desktop_shared_compare_and_set("keyboard.overrides", &changed, &json!({"newTerminalTab": null})).await.is_err());
        store.desktop_shared_compare_and_set("keyboard.terminalPolicy", &json!("terminalFirst"), &json!("appFirst")).await.unwrap();
        let saved = store.configuration_settings().await.unwrap();
        assert_eq!(saved["keyboard"]["overrides"], changed);
        assert_eq!(saved["keyboard"]["overrides"]["futureAction"], json!(["Mod+F10"]));
        assert_eq!(saved["keyboard"]["terminalPolicy"], "appFirst");
        assert_eq!(saved["editor"]["tabSize"], 8);
    }

    #[tokio::test]
    async fn portable_fields_update_existing_configuration_without_erasing_others() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        store.configuration_update_settings(json!({"terminal":{"fontFamily":"TestMono","fontSize":17.0},"editor":{"tabSize":8,"themeName":"Alera"}})).await.unwrap();
        store
            .desktop_shared_compare_and_set("terminal.fontSize", &json!(17), &json!(20.0))
            .await
            .unwrap();
        assert_eq!(
            store.configuration_settings().await.unwrap()["terminal"]["fontFamily"],
            "TestMono"
        );
        assert_eq!(
            store.configuration_settings().await.unwrap()["editor"]["themeName"],
            "Alera"
        );
        assert_eq!(
            store
                .desktop_shared_setting("editor.tabSize")
                .await
                .unwrap(),
            8
        );
        assert!(store
            .desktop_shared_compare_and_set("editor.tabSize", &json!(4), &json!(2))
            .await
            .is_err());
        assert!(store
            .desktop_shared_compare_and_set("terminal.fontSize", &json!(20), &json!(10000))
            .await
            .is_err());
        assert!(store
            .desktop_shared_seed_local(&json!({"ai.provider.apiKey":"xxx"}))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn independent_writers_do_not_lose_updates() {
        let dir = tempfile::tempdir().unwrap();
        let first = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let second = RuntimeStore::open(dir.path()).await.unwrap();
        first
            .desktop_shared_compare_and_set("editor.tabSize", &json!(4), &json!(5))
            .await
            .unwrap();
        second
            .desktop_shared_compare_and_set("editor.autosaveEnabled", &json!(false), &json!(true))
            .await
            .unwrap();
        assert_eq!(
            first
                .desktop_shared_setting("editor.tabSize")
                .await
                .unwrap(),
            5
        );
        assert_eq!(
            first
                .desktop_shared_setting("editor.autosaveEnabled")
                .await
                .unwrap(),
            true
        );
        assert!(second
            .desktop_shared_compare_and_set("editor.tabSize", &json!(4), &json!(6))
            .await
            .is_err());
    }
}
