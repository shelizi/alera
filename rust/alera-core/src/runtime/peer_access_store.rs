//! What other computers of the account may do on this one, and which of them
//! this computer gives work to. Nothing here is ever synchronized.
use super::{
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{ensure, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqliteRow, Row};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const PEER_ACCESS_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS peerSources (
        accountId TEXT NOT NULL,
        runtimeId TEXT NOT NULL,
        name TEXT NOT NULL,
        publicKey TEXT NOT NULL,
        state TEXT NOT NULL CHECK(state IN ('allowed','keyChanged','revoked')),
        projectIds TEXT,
        profileIds TEXT,
        approvedAt TEXT NOT NULL,
        lastSeenAt TEXT,
        PRIMARY KEY(accountId,runtimeId)
    )",
    "CREATE TABLE IF NOT EXISTS peerTargets (
        accountId TEXT NOT NULL,
        runtimeId TEXT NOT NULL,
        name TEXT NOT NULL,
        publicKey TEXT NOT NULL,
        catalog TEXT,
        catalogAt TEXT,
        confirmedAt TEXT NOT NULL,
        PRIMARY KEY(accountId,runtimeId)
    )",
    "CREATE TABLE IF NOT EXISTS peerAudit (
        sequence INTEGER PRIMARY KEY AUTOINCREMENT,
        at TEXT NOT NULL,
        runtimeId TEXT NOT NULL,
        name TEXT NOT NULL,
        action TEXT NOT NULL,
        workId TEXT,
        outcome TEXT NOT NULL,
        reason TEXT
    )",
    "CREATE INDEX IF NOT EXISTS peerAuditByHost ON peerAudit(runtimeId,sequence)",
];

const SETTINGS_KEY: &str = "peerAccess.settings";
/// `allProjects` and `allAgents`, apart from the settings so that a Host up to
/// 1.39, which refuses unknown fields, can still read those.
const OPEN_KEY: &str = "peerAccess.open";
const AUDIT_DAYS: i64 = 90;
/// Per computer, so that one cannot push the traces of another out.
const AUDIT_PER_KIND: i64 = 2000;
/// The same refusal again within this time is one entry.
const AUDIT_REPEAT_SECONDS: i64 = 60;
pub const MAX_PEER_CONCURRENT: u32 = 8;
pub const MAX_PEER_DAILY: u32 = 1000;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenScope {
    /// The stored settings these belong to.
    settings: String,
    /// When that row was written.
    #[serde(default)]
    written_at: Option<String>,
    all_projects: bool,
    all_agents: bool,
}

/// Off, and without a project, until the user of this computer changes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PeerAccessSettings {
    pub enabled: bool,
    pub project_ids: BTreeSet<String>,
    /// Every project, also those added later. On for a computer where nothing
    /// was saved. Settings stored before have only the chosen ones. Left out
    /// when off, so that older apps still read the settings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_projects: bool,
    /// Every Agent, also those added later, as for `all_projects`. One that
    /// can act without asking still needs its risks in `profiles`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_agents: bool,
    /// Each allowed profile with the risks the user agreed to. A profile that
    /// has another risk later is not allowed any more.
    pub profiles: BTreeMap<String, BTreeSet<String>>,
    pub max_concurrent: u32,
    pub daily_limit: u32,
}

impl Default for PeerAccessSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            project_ids: BTreeSet::new(),
            all_projects: true,
            all_agents: true,
            profiles: BTreeMap::new(),
            max_concurrent: 2,
            daily_limit: 100,
        }
    }
}

impl PeerAccessSettings {
    /// Computers may be paired before anything is offered to them.
    pub fn is_open(&self) -> bool {
        self.enabled
    }

    pub fn offers_project(&self, id: &str) -> bool {
        self.all_projects || self.project_ids.contains(id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PeerSourceState {
    Allowed,
    /// The computer has another key than the one the user approved.
    KeyChanged,
    Revoked,
}

impl PeerSourceState {
    /// Anything unknown grants nothing.
    fn from_db(value: &str) -> Self {
        match value {
            "allowed" => Self::Allowed,
            "keyChanged" => Self::KeyChanged,
            _ => Self::Revoked,
        }
    }
}

/// A computer that may give work to this one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerSource {
    pub runtime_id: String,
    pub name: String,
    pub public_key: String,
    pub state: PeerSourceState,
    /// Fewer projects than the settings allow. None is all of those. It can
    /// only take away, never add.
    pub project_ids: Option<BTreeSet<String>>,
    pub profile_ids: Option<BTreeSet<String>>,
    pub approved_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
}

/// A computer the user confirmed on this side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerTarget {
    pub runtime_id: String,
    pub name: String,
    pub public_key: String,
    pub catalog: Option<serde_json::Value>,
    pub catalog_at: Option<DateTime<Utc>>,
    pub confirmed_at: DateTime<Utc>,
    /// Until when the other computer keeps the request of that confirmation.
    pub pairing_expires_at: Option<DateTime<Utc>>,
    pub features: Vec<String>,
}

/// Never holds contents or paths.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerAuditEntry {
    /// Empty for a change of the user on this computer.
    pub runtime_id: String,
    pub name: String,
    pub action: String,
    pub work_id: Option<String>,
    pub outcome: String,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerAuditRecord {
    pub at: DateTime<Utc>,
    #[serde(flatten)]
    pub entry: PeerAuditEntry,
}

fn ids(row: &SqliteRow, column: &str) -> Result<Option<BTreeSet<String>>> {
    let stored: Option<String> = row.try_get(column)?;
    Ok(stored.map(|text| serde_json::from_str(&text)).transpose()?)
}
fn time(row: &SqliteRow, column: &str) -> Result<Option<DateTime<Utc>>> {
    let stored: Option<String> = row.try_get(column)?;
    Ok(stored.as_deref().map(parse_timestamp))
}

fn source(row: &SqliteRow) -> Result<PeerSource> {
    Ok(PeerSource {
        runtime_id: row.try_get("runtimeId")?,
        name: row.try_get("name")?,
        public_key: row.try_get("publicKey")?,
        state: PeerSourceState::from_db(row.try_get("state")?),
        project_ids: ids(row, "projectIds")?,
        profile_ids: ids(row, "profileIds")?,
        approved_at: time(row, "approvedAt")?.unwrap_or_default(),
        last_seen_at: time(row, "lastSeenAt")?,
    })
}

fn target(row: &SqliteRow) -> Result<PeerTarget> {
    let catalog: Option<String> = row.try_get("catalog")?;
    let features: Option<String> = row.try_get("features")?;
    Ok(PeerTarget {
        runtime_id: row.try_get("runtimeId")?,
        name: row.try_get("name")?,
        public_key: row.try_get("publicKey")?,
        catalog: catalog.and_then(|text| serde_json::from_str(&text).ok()),
        catalog_at: time(row, "catalogAt")?,
        confirmed_at: time(row, "confirmedAt")?.unwrap_or_default(),
        // An expiry counts only for the confirmation it was saved with. A Host
        // that does not know it leaves it behind when it pairs again.
        pairing_expires_at: match row.try_get::<Option<String>, _>("pairingExpiresFor")? {
            Some(of) if of == row.try_get::<String, _>("confirmedAt")? => {
                time(row, "pairingExpiresAt")?
            }
            _ => None,
        },
        features: features
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default(),
    })
}

impl RuntimeStore {
    pub(super) async fn migrate_peer_access(&self) -> Result<()> {
        for statement in PEER_ACCESS_SCHEMA {
            sqlx::query(*statement).execute(self.pool()).await?;
        }
        self.ensure_column("peerTargets", "features", "TEXT")
            .await?;
        self.ensure_column("peerTargets", "pairingExpiresAt", "TEXT")
            .await?;
        self.ensure_column("peerTargets", "pairingExpiresFor", "TEXT")
            .await?;
        Ok(())
    }

    /// An error when they cannot be read. The caller then allows nothing.
    pub async fn peer_access_settings(&self) -> Result<PeerAccessSettings> {
        // One statement, so that both rows are of the same moment.
        let rows: Vec<(String, String, String)> =
            sqlx::query_as("SELECT key, value, updatedAt FROM runtimeMetadata WHERE key IN (?, ?)")
                .bind(SETTINGS_KEY)
                .bind(OPEN_KEY)
                .fetch_all(self.pool())
                .await?;
        let row = |key: &str| rows.iter().find(|row| row.0 == key);
        let Some((_, text, written)) = row(SETTINGS_KEY) else {
            return Ok(PeerAccessSettings::default());
        };
        let mut settings: PeerAccessSettings = serde_json::from_str(text)?;
        if let Some((_, open, _)) = row(OPEN_KEY) {
            let open: OpenScope = serde_json::from_str(open)?;
            // Settings that an older Host saved since are only what it wrote,
            // also when the text is the same. In doubt the chosen ones count.
            if open.settings == *text && open.written_at.as_ref() == Some(written) {
                settings.all_projects = open.all_projects;
                settings.all_agents = open.all_agents;
            }
        }
        Ok(settings)
    }

    pub async fn set_peer_access_settings(&self, settings: &PeerAccessSettings) -> Result<()> {
        ensure!(
            (1..=MAX_PEER_CONCURRENT).contains(&settings.max_concurrent)
                && (1..=MAX_PEER_DAILY).contains(&settings.daily_limit),
            "The limit for other computers is out of range"
        );
        let mut chosen = settings.clone();
        chosen.all_projects = false;
        chosen.all_agents = false;
        let text = serde_json::to_string(&chosen)?;
        let now = format_timestamp(Utc::now());
        let open = serde_json::to_string(&OpenScope {
            settings: text.clone(),
            written_at: Some(now.clone()),
            all_projects: settings.all_projects,
            all_agents: settings.all_agents,
        })?;
        // One statement, so that nobody reads one without the other.
        sqlx::query(
            "INSERT INTO runtimeMetadata (key, value, updatedAt) VALUES (?, ?, ?), (?, ?, ?) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updatedAt = excluded.updatedAt",
        )
        .bind(SETTINGS_KEY)
        .bind(&text)
        .bind(&now)
        .bind(OPEN_KEY)
        .bind(&open)
        .bind(&now)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn peer_sources(&self, account: &str) -> Result<Vec<PeerSource>> {
        let rows =
            sqlx::query("SELECT * FROM peerSources WHERE accountId=? ORDER BY name,runtimeId")
                .bind(account)
                .fetch_all(self.pool())
                .await?;
        rows.iter().map(source).collect()
    }

    /// What the user decided about the computer with this ID and key. Another
    /// key than the approved one turns the approval off until the user gives
    /// it again, even when the old key comes back.
    pub async fn peer_source_with_key(
        &self,
        account: &str,
        runtime: &str,
        key: &str,
    ) -> Result<Option<PeerSource>> {
        sqlx::query("UPDATE peerSources SET state='keyChanged' WHERE accountId=? AND runtimeId=? AND publicKey<>? AND state='allowed'")
            .bind(account).bind(runtime).bind(key)
            .execute(self.pool()).await?;
        let row = sqlx::query("SELECT * FROM peerSources WHERE accountId=? AND runtimeId=?")
            .bind(account)
            .bind(runtime)
            .fetch_optional(self.pool())
            .await?;
        row.as_ref().map(source).transpose()
    }

    pub async fn peer_source_seen(&self, account: &str, runtime: &str) -> Result<()> {
        sqlx::query("UPDATE peerSources SET lastSeenAt=? WHERE accountId=? AND runtimeId=?")
            .bind(format_timestamp(Utc::now()))
            .bind(account)
            .bind(runtime)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Fewer projects or profiles of an earlier approval stay in force.
    pub async fn approve_peer_source(
        &self,
        account: &str,
        runtime: &str,
        name: &str,
        key: &str,
    ) -> Result<()> {
        sqlx::query("INSERT INTO peerSources(accountId,runtimeId,name,publicKey,state,approvedAt) VALUES(?,?,?,?,'allowed',?)
             ON CONFLICT(accountId,runtimeId) DO UPDATE SET name=excluded.name,publicKey=excluded.publicKey,state='allowed',approvedAt=excluded.approvedAt")
            .bind(account).bind(runtime).bind(name).bind(key)
            .bind(format_timestamp(Utc::now()))
            .execute(self.pool()).await?;
        Ok(())
    }

    pub async fn limit_peer_source(
        &self,
        account: &str,
        runtime: &str,
        projects: Option<&BTreeSet<String>>,
        profiles: Option<&BTreeSet<String>>,
    ) -> Result<bool> {
        let text = |ids: Option<&BTreeSet<String>>| ids.map(serde_json::to_string).transpose();
        let done = sqlx::query(
            "UPDATE peerSources SET projectIds=?,profileIds=? WHERE accountId=? AND runtimeId=?",
        )
        .bind(text(projects)?)
        .bind(text(profiles)?)
        .bind(account)
        .bind(runtime)
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Stays in the list, so the computer cannot simply ask again.
    pub async fn revoke_peer_source(&self, account: &str, runtime: &str) -> Result<bool> {
        let done =
            sqlx::query("UPDATE peerSources SET state='revoked' WHERE accountId=? AND runtimeId=?")
                .bind(account)
                .bind(runtime)
                .execute(self.pool())
                .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Grants nothing: the computer is unknown again and may ask.
    pub async fn forget_peer_source(&self, account: &str, runtime: &str) -> Result<bool> {
        let done = sqlx::query("DELETE FROM peerSources WHERE accountId=? AND runtimeId=?")
            .bind(account)
            .bind(runtime)
            .execute(self.pool())
            .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn record_peer_audit(
        &self,
        entry: &PeerAuditEntry,
        now: DateTime<Utc>,
    ) -> Result<()> {
        // A computer that follows its work greets every few seconds, and the
        // same dispatch asked for again starts nothing.
        let once_within = match (entry.outcome.as_str(), entry.action.as_str()) {
            ("refused", _) => Duration::seconds(AUDIT_REPEAT_SECONDS),
            ("ok", "peer.hello") => Duration::days(1),
            ("ok", "peer.dispatch") if entry.work_id.is_some() => Duration::days(AUDIT_DAYS),
            _ => Duration::zero(),
        };
        let mut tx = self.begin_write().await?;
        let repeated: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM peerAudit WHERE runtimeId=? AND action=? AND outcome=? AND reason IS ? AND workId IS ? AND at>?)")
            .bind(&entry.runtime_id).bind(&entry.action).bind(&entry.outcome)
            .bind(&entry.reason).bind(&entry.work_id)
            .bind(format_timestamp(now - once_within))
            .fetch_one(&mut *tx).await?;
        if repeated && !once_within.is_zero() {
            return Ok(());
        }
        sqlx::query("INSERT INTO peerAudit(at,runtimeId,name,action,workId,outcome,reason) VALUES(?,?,?,?,?,?,?)")
            .bind(format_timestamp(now)).bind(&entry.runtime_id).bind(&entry.name)
            .bind(&entry.action).bind(&entry.work_id).bind(&entry.outcome).bind(&entry.reason)
            .execute(&mut *tx).await?;
        sqlx::query("DELETE FROM peerAudit WHERE at<?")
            .bind(format_timestamp(now - Duration::days(AUDIT_DAYS)))
            .execute(&mut *tx)
            .await?;
        // Each kind has its own limit, or many requests of one kind would push
        // out what the same computer started.
        sqlx::query("DELETE FROM peerAudit WHERE runtimeId=?1 AND action=?3 AND outcome=?4 AND sequence<=(SELECT sequence FROM peerAudit WHERE runtimeId=?1 AND action=?3 AND outcome=?4 ORDER BY sequence DESC LIMIT 1 OFFSET ?2)")
            .bind(&entry.runtime_id).bind(AUDIT_PER_KIND)
            .bind(&entry.action).bind(&entry.outcome)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn peer_audit(&self, limit: u32) -> Result<Vec<PeerAuditRecord>> {
        let rows = sqlx::query("SELECT * FROM peerAudit ORDER BY sequence DESC LIMIT ?")
            .bind(limit)
            .fetch_all(self.pool())
            .await?;
        let record = |row: &SqliteRow| {
            Ok(PeerAuditRecord {
                at: time(row, "at")?.unwrap_or_default(),
                entry: PeerAuditEntry {
                    runtime_id: row.try_get("runtimeId")?,
                    name: row.try_get("name")?,
                    action: row.try_get("action")?,
                    work_id: row.try_get("workId")?,
                    outcome: row.try_get("outcome")?,
                    reason: row.try_get("reason")?,
                },
            })
        };
        rows.iter().map(record).collect()
    }

    pub async fn peer_targets(&self, account: &str) -> Result<Vec<PeerTarget>> {
        let rows =
            sqlx::query("SELECT * FROM peerTargets WHERE accountId=? ORDER BY name,runtimeId")
                .bind(account)
                .fetch_all(self.pool())
                .await?;
        rows.iter().map(target).collect()
    }

    pub async fn confirm_peer_target(
        &self,
        account: &str,
        runtime: &str,
        name: &str,
        key: &str,
    ) -> Result<()> {
        self.confirm_peer_pairing(account, runtime, name, key, None)
            .await
    }

    /// Another key is another computer, so what it offered is forgotten.
    /// `expires_at` is saved with the confirmation it belongs to, in one step.
    pub async fn confirm_peer_pairing(
        &self,
        account: &str,
        runtime: &str,
        name: &str,
        key: &str,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<()> {
        let now = format_timestamp(Utc::now());
        sqlx::query("INSERT INTO peerTargets(accountId,runtimeId,name,publicKey,confirmedAt,pairingExpiresAt,pairingExpiresFor) VALUES(?,?,?,?,?,?,?)
             ON CONFLICT(accountId,runtimeId) DO UPDATE SET name=excluded.name,confirmedAt=excluded.confirmedAt,
                 pairingExpiresAt=excluded.pairingExpiresAt,pairingExpiresFor=excluded.pairingExpiresFor,
                 catalog=CASE WHEN publicKey=excluded.publicKey THEN catalog END,
                 catalogAt=CASE WHEN publicKey=excluded.publicKey THEN catalogAt END,
                 features=CASE WHEN publicKey=excluded.publicKey THEN features END,
                 publicKey=excluded.publicKey")
            .bind(account).bind(runtime).bind(name).bind(key)
            .bind(&now)
            .bind(expires_at.map(format_timestamp))
            .bind(&now)
            .execute(self.pool()).await?;
        Ok(())
    }

    pub async fn save_peer_target_features(
        &self,
        account: &str,
        runtime: &str,
        key: &str,
        features: &[String],
    ) -> Result<()> {
        sqlx::query(
            "UPDATE peerTargets SET features=? WHERE accountId=? AND runtimeId=? AND publicKey=?",
        )
        .bind(serde_json::to_string(features)?)
        .bind(account)
        .bind(runtime)
        .bind(key)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn save_peer_catalog(
        &self,
        account: &str,
        runtime: &str,
        key: &str,
        catalog: Option<&serde_json::Value>,
    ) -> Result<()> {
        let at = catalog.map(|_| format_timestamp(Utc::now()));
        sqlx::query("UPDATE peerTargets SET catalog=?,catalogAt=? WHERE accountId=? AND runtimeId=? AND publicKey=?")
            .bind(catalog.map(ToString::to_string)).bind(at).bind(account).bind(runtime).bind(key)
            .execute(self.pool()).await?;
        Ok(())
    }

    /// A computer the user approved may be renamed on that computer. False
    /// when it is not the approved key any more, so nothing was changed.
    pub async fn rename_peer_source(
        &self,
        account: &str,
        runtime: &str,
        key: &str,
        name: &str,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE peerSources SET name=? \
             WHERE accountId=? AND runtimeId=? AND publicKey=? AND state='allowed'",
        )
        .bind(name)
        .bind(account)
        .bind(runtime)
        .bind(key)
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn rename_peer_target(
        &self,
        account: &str,
        runtime: &str,
        key: &str,
        name: &str,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE peerTargets SET name=? WHERE accountId=? AND runtimeId=? AND publicKey=?",
        )
        .bind(name)
        .bind(account)
        .bind(runtime)
        .bind(key)
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn forget_peer_target(&self, account: &str, runtime: &str) -> Result<bool> {
        let done = sqlx::query("DELETE FROM peerTargets WHERE accountId=? AND runtimeId=?")
            .bind(account)
            .bind(runtime)
            .execute(self.pool())
            .await?;
        Ok(done.rows_affected() == 1)
    }
}

#[cfg(test)]
#[path = "peer_access_store_tests.rs"]
mod peer_access_store_tests;
