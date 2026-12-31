//! Durable, local management session identity. Live process ownership remains
//! in the Host; persisted generation is a fence, never proof of liveness.
use super::RuntimeStore;
use crate::management_acp::{ManagementConnection, ManagementProvider};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{Row, Sqlite};
use uuid::Uuid;

const MAX_SESSIONS: i64 = 256;
const MAX_TITLE_BYTES: usize = 256;
const MAX_NATIVE_ID_BYTES: usize = 1024;
const MAX_EVENTS: i64 = 4096;
const MAX_EVENT_BYTES: usize = 128 * 1024;
const MAX_HISTORY_BYTES: i64 = 8 * 1024 * 1024;
const MAX_BATCH: usize = 128;
const MAX_BATCH_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementSessionRecord {
    pub id: String,
    pub provider: ManagementProvider,
    pub title: String,
    pub revision: i64,
    pub pinned: bool,
    pub archived: bool,
    pub mcp_enabled: bool,
    pub native_session_id: Option<String>,
    pub load_session: bool,
    pub launch_attempted: bool,
    pub last_generation: Option<String>,
    /// Grows whenever saved messages were taken back.
    #[serde(default)]
    pub history_epoch: i64,
    /// Decided when the conversation begins with its Agent, then kept.
    #[serde(default)]
    pub connection: ManagementConnection,
    /// The editor assistant of this workspace. Such a conversation may only
    /// read, gets no tools of Alera and keeps both for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_workspace_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManagementStoredEvent {
    pub cursor: i64,
    pub event: Value,
}

fn valid_uuid(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}

fn title(value: &str) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.len() > MAX_TITLE_BYTES || value.chars().any(char::is_control) {
        bail!("Invalid management session title");
    }
    Ok(value)
}

fn provider_text(provider: ManagementProvider) -> String {
    serde_json::to_value(provider)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

fn decode(row: sqlx::sqlite::SqliteRow) -> Result<ManagementSessionRecord> {
    let provider: String = row.try_get("provider")?;
    Ok(ManagementSessionRecord {
        id: row.try_get("id")?,
        provider: serde_json::from_value(json!(provider))?,
        title: row.try_get("title")?,
        revision: row.try_get("revision")?,
        pinned: row.try_get("pinned")?,
        archived: row.try_get("archived")?,
        mcp_enabled: row.try_get("mcpEnabled")?,
        native_session_id: row.try_get("nativeSessionId")?,
        load_session: row.try_get("loadSession")?,
        launch_attempted: row.try_get("launchAttempted")?,
        last_generation: row.try_get("lastGeneration")?,
        history_epoch: row.try_get("historyEpoch")?,
        connection: serde_json::from_value(json!(row.try_get::<String, _>("connection")?))?,
        editor_workspace_id: row.try_get("editorWorkspaceId")?,
        created_at: row.try_get("createdAt")?,
        updated_at: row.try_get("updatedAt")?,
    })
}

pub(super) async fn find(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    id: &str,
) -> Result<ManagementSessionRecord> {
    decode(
        sqlx::query("SELECT * FROM managementSessions WHERE id=?")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .context("Management session not found")?,
    )
}

impl RuntimeStore {
    pub async fn list_management_sessions(
        &self,
        include_archived: bool,
    ) -> Result<Vec<ManagementSessionRecord>> {
        sqlx::query("SELECT * FROM managementSessions WHERE archived=0 OR ?=1 ORDER BY pinned DESC, updatedAt DESC, id")
            .bind(include_archived).fetch_all(self.pool()).await?.into_iter().map(decode).collect()
    }

    pub async fn management_session(&self, id: &str) -> Result<Option<ManagementSessionRecord>> {
        if !valid_uuid(id) {
            bail!("Invalid management session identity");
        }
        sqlx::query("SELECT * FROM managementSessions WHERE id=?")
            .bind(id)
            .fetch_optional(self.pool())
            .await?
            .map(decode)
            .transpose()
    }

    /// Caller-provided canonical ID makes retries from disconnected clients
    /// idempotent. A reused identity cannot be repurposed into another session.
    pub async fn create_management_session(
        &self,
        id: &str,
        provider: ManagementProvider,
        name: &str,
        mcp_enabled: bool,
    ) -> Result<ManagementSessionRecord> {
        if !valid_uuid(id) {
            bail!("Invalid management session identity");
        }
        let name = title(name)?;
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        if let Some(row) = sqlx::query("SELECT * FROM managementSessions WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
        {
            let existing = decode(row)?;
            if existing.provider != provider
                || existing.mcp_enabled != mcp_enabled
                || existing.editor_workspace_id.is_some()
            {
                bail!("Management session identity conflict");
            }
            tx.commit().await?;
            return Ok(existing);
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM managementSessions")
            .fetch_one(&mut *tx)
            .await?;
        if count >= MAX_SESSIONS {
            bail!("Management session limit reached");
        }
        sqlx::query("INSERT INTO managementSessions(id,provider,title,mcpEnabled,createdAt,updatedAt) VALUES(?,?,?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))")
            .bind(id).bind(provider_text(provider)).bind(name).bind(mcp_enabled).execute(&mut *tx).await?;
        let record = find(&mut tx, id).await?;
        tx.commit().await?;
        Ok(record)
    }

    /// The editor assistant of a workspace, made on first use. While one is
    /// not archived it is returned instead of a second one.
    pub async fn create_editor_session(
        &self,
        id: &str,
        provider: ManagementProvider,
        name: &str,
        workspace_id: &str,
    ) -> Result<ManagementSessionRecord> {
        if !valid_uuid(id) || workspace_id.is_empty() {
            bail!("Invalid management session identity");
        }
        if !matches!(provider, ManagementProvider::Claude | ManagementProvider::Codex) {
            bail!("This Agent cannot be limited to reading");
        }
        let name = title(name)?;
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        if let Some(row) = sqlx::query(
            "SELECT * FROM managementSessions WHERE editorWorkspaceId=? AND archived=0 ORDER BY updatedAt DESC LIMIT 1",
        )
        .bind(workspace_id)
        .fetch_optional(&mut *tx)
        .await?
        {
            let existing = decode(row)?;
            tx.commit().await?;
            return Ok(existing);
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM managementSessions")
            .fetch_one(&mut *tx)
            .await?;
        if count >= MAX_SESSIONS {
            bail!("Management session limit reached");
        }
        sqlx::query("INSERT INTO managementSessions(id,provider,title,mcpEnabled,editorWorkspaceId,createdAt,updatedAt) VALUES(?,?,?,0,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))")
            .bind(id).bind(provider_text(provider)).bind(name).bind(workspace_id).execute(&mut *tx).await?;
        let record = find(&mut tx, id).await?;
        tx.commit().await?;
        Ok(record)
    }

    pub async fn update_management_session(
        &self,
        id: &str,
        revision: i64,
        name: &str,
        pinned: bool,
        archived: bool,
    ) -> Result<ManagementSessionRecord> {
        let name = title(name)?;
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let result = sqlx::query("UPDATE managementSessions SET title=?,pinned=?,archived=?,revision=revision+1,updatedAt=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND revision=?")
            .bind(name).bind(pinned).bind(archived).bind(id).bind(revision).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            bail!("management_session_revision_conflict");
        }
        let record = find(&mut tx, id).await?;
        tx.commit().await?;
        Ok(record)
    }

    /// Continues a conversation with another Agent. Its history stays, but the
    /// provider session is new, so an uncertain earlier launch is settled too.
    pub async fn switch_management_provider(
        &self,
        id: &str,
        revision: i64,
        provider: ManagementProvider,
    ) -> Result<ManagementSessionRecord> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let result = sqlx::query("UPDATE managementSessions SET provider=?,nativeSessionId=NULL,loadSession=0,launchAttempted=0,revision=revision+1,updatedAt=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND revision=? AND archived=0 AND editorWorkspaceId IS NULL")
            .bind(provider_text(provider)).bind(id).bind(revision).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            bail!("management_session_revision_conflict");
        }
        let record = find(&mut tx, id).await?;
        tx.commit().await?;
        Ok(record)
    }

    /// Accept a provider-generated title once, only for an untouched default
    /// session and its currently bound native generation. Any manual metadata
    /// edit wins, including a rename back to the placeholder.
    pub async fn apply_management_agent_title(
        &self,
        id: &str,
        generation: &str,
        name: &str,
    ) -> Result<bool> {
        let name = title(name)?;
        if name == "New session" {
            return Ok(false);
        }
        let result = sqlx::query("UPDATE managementSessions SET title=?,revision=revision+1,updatedAt=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND lastGeneration=? AND nativeSessionId IS NOT NULL AND archived=0 AND revision=0 AND title='New session'")
            .bind(name).bind(id).bind(generation).execute(self.pool()).await?;
        Ok(result.rows_affected() == 1)
    }

    /// Fence the native open before sending session/new or session/load.
    /// If session/new has an uncertain outcome, never silently create another.
    pub async fn begin_management_native_open(
        &self,
        id: &str,
        generation: &str,
        resume: Option<&str>,
    ) -> Result<()> {
        self.begin_management_open_through(id, generation, resume, ManagementConnection::Acp)
            .await
    }

    /// The connection is stored with the fence, so a conversation can never be
    /// continued through another one than it began with.
    pub async fn begin_management_open_through(
        &self,
        id: &str,
        generation: &str,
        resume: Option<&str>,
        connection: ManagementConnection,
    ) -> Result<()> {
        if !valid_uuid(generation) {
            bail!("Invalid management generation");
        }
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let record = find(&mut tx, id).await?;
        if record.archived
            || record.last_generation.as_deref() == Some(generation)
            || record.native_session_id.as_deref() != resume
            || (resume.is_none() && record.launch_attempted)
            || (resume.is_some() && (!record.load_session || record.connection != connection))
        {
            bail!("Management native conversation cannot be reopened safely");
        }
        sqlx::query("UPDATE managementSessions SET launchAttempted=1,lastGeneration=?,connection=?,nativeUnused=CASE WHEN ? THEN 1 ELSE nativeUnused END,historyCursor=0,updatedAt=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
            .bind(generation).bind(connection.wire()).bind(resume.is_none()).bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn bind_management_native_session(
        &self,
        id: &str,
        generation: &str,
        native: &str,
        load_session: bool,
    ) -> Result<()> {
        if native.is_empty()
            || native.len() > MAX_NATIVE_ID_BYTES
            || native.chars().any(char::is_control)
        {
            bail!("Invalid native session");
        }
        let result=sqlx::query("UPDATE managementSessions SET nativeSessionId=?,loadSession=?,updatedAt=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND lastGeneration=? AND archived=0 AND (nativeSessionId IS NULL OR nativeSessionId=?)")
            .bind(native).bind(load_session).bind(id).bind(generation).bind(native).execute(self.pool()).await?;
        if result.rows_affected() != 1 {
            bail!("Stale management native binding");
        }
        Ok(())
    }

    /// Gives up a provider session in which nothing was ever said. The provider
    /// saves it only with the first message, so it could not be opened again,
    /// and nothing is lost by starting a new one.
    pub async fn forget_unused_native_session(&self, id: &str) -> Result<bool> {
        let result = sqlx::query("UPDATE managementSessions SET nativeSessionId=NULL,loadSession=0,launchAttempted=0 WHERE id=? AND archived=0 AND nativeSessionId IS NOT NULL AND (nativeUnused=1 OR (nativeUnused IS NULL AND historyPruned=0 AND NOT EXISTS(SELECT 1 FROM managementSessionHistory WHERE sessionId=managementSessions.id)))")
            .bind(id).execute(self.pool()).await?;
        Ok(result.rows_affected() > 0)
    }

    /// Append a bounded, generation-fenced batch. No capability, pending
    /// permission payload or raw executable configuration is persisted here.
    /// Repeated batches are idempotent; a differing event is rejected.
    pub async fn append_management_history(
        &self,
        id: &str,
        generation: &str,
        events: &[ManagementStoredEvent],
    ) -> Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        if events.len() > MAX_BATCH || !valid_uuid(generation) {
            bail!("Invalid history batch");
        }
        let mut encoded = Vec::with_capacity(events.len());
        let mut size = 0usize;
        let mut previous = 0i64;
        for event in events {
            if event.cursor <= previous || event.cursor <= 0 {
                bail!("Invalid management event cursor");
            }
            previous = event.cursor;
            let raw = serde_json::to_string(&event.event)?;
            if raw.len() > MAX_EVENT_BYTES {
                bail!("Oversized history event");
            }
            size += raw.len();
            if size > MAX_BATCH_BYTES {
                bail!("Oversized history batch");
            }
            encoded.push((event.cursor, raw));
        }
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let record = find(&mut tx, id).await?;
        if record.last_generation.as_deref() != Some(generation) {
            bail!("Stale management history generation");
        }
        let mut high: i64 =
            sqlx::query_scalar("SELECT historyCursor FROM managementSessions WHERE id=?")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        for (cursor, raw) in encoded {
            let prior:Option<String>=sqlx::query_scalar("SELECT eventJson FROM managementSessionHistory WHERE sessionId=? AND generation=? AND cursor=?")
                .bind(id).bind(generation).bind(cursor).fetch_optional(&mut *tx).await?;
            if let Some(prior) = prior {
                if prior != raw {
                    bail!("Management history cursor conflict");
                }
                continue;
            }
            if cursor <= high {
                continue;
            } // already committed and subsequently pruned
            sqlx::query("INSERT INTO managementSessionHistory(sessionId,generation,cursor,eventJson,bytes) VALUES(?,?,?,?,?)")
                .bind(id).bind(generation).bind(cursor).bind(&raw).bind(raw.len() as i64).execute(&mut *tx).await?;
            high = cursor;
        }
        // Retain only a bounded suffix across generations for this session.
        let mut pruned=sqlx::query("DELETE FROM managementSessionHistory WHERE sessionId=? AND sequence IN (SELECT sequence FROM managementSessionHistory WHERE sessionId=? ORDER BY sequence DESC LIMIT -1 OFFSET ?)")
            .bind(id).bind(id).bind(MAX_EVENTS).execute(&mut *tx).await?.rows_affected()>0;
        let total: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(bytes),0) FROM managementSessionHistory WHERE sessionId=?",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if total > MAX_HISTORY_BYTES {
            pruned|=sqlx::query("DELETE FROM managementSessionHistory WHERE sessionId=? AND sequence IN (SELECT sequence FROM (SELECT sequence,SUM(bytes) OVER(ORDER BY sequence DESC) AS retained FROM managementSessionHistory WHERE sessionId=?) WHERE retained>?)")
                .bind(id).bind(id).bind(MAX_HISTORY_BYTES).execute(&mut *tx).await?.rows_affected()>0;
        }
        sqlx::query("UPDATE managementSessions SET updatedAt=CASE WHEN historyCursor<? THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') ELSE updatedAt END,historyCursor=?,historyPruned=MAX(historyPruned,?),nativeUnused=0 WHERE id=?")
            .bind(high).bind(high).bind(pruned).bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn management_history_page(&self, id: &str, after: i64, limit: i64) -> Result<Value> {
        if !valid_uuid(id) || after < 0 || !(1..=128).contains(&limit) {
            bail!("Invalid management history page");
        }
        if self.management_session(id).await?.is_none() {
            bail!("Management session not found");
        }
        let pruned: bool =
            sqlx::query_scalar("SELECT historyPruned FROM managementSessions WHERE id=?")
                .bind(id)
                .fetch_one(self.pool())
                .await?;
        let rows=sqlx::query("SELECT sequence,generation,cursor,eventJson,bytes FROM managementSessionHistory WHERE sessionId=? AND sequence>? ORDER BY sequence LIMIT ?")
            .bind(id).bind(after).bind(limit+1).fetch_all(self.pool()).await?;
        let mut items = Vec::new();
        let mut next = after;
        let mut bytes = 0usize;
        let total = rows.len();
        for row in rows.into_iter().take(limit as usize) {
            let size: i64 = row.try_get("bytes")?;
            if bytes + size as usize > MAX_BATCH_BYTES {
                break;
            }
            bytes += size as usize;
            next = row.try_get("sequence")?;
            let generation: String = row.try_get("generation")?;
            let cursor: i64 = row.try_get("cursor")?;
            let raw: String = row.try_get("eventJson")?;
            let event: Value = serde_json::from_str(&raw)?;
            items.push(
                json!({"sequence":next,"generation":generation,"cursor":cursor,"event":event}),
            );
        }
        Ok(
            json!({"managementSessionId":id,"items":items,"nextSequence":next,"hasMore":total>items.len(),"historyPruned":pruned}),
        )
    }
    /// Load the newest retained events first; prepend older pages by exact
    /// sequence. Per-session filtering keeps other sessions out of the cache.
    pub async fn management_history_tail(
        &self,
        id: &str,
        before: Option<i64>,
        limit: i64,
    ) -> Result<Value> {
        if !valid_uuid(id) || before.is_some_and(|n| n <= 0) || !(1..=128).contains(&limit) {
            bail!("Invalid management history tail");
        }
        if self.management_session(id).await?.is_none() {
            bail!("Management session not found");
        }
        let pruned: bool =
            sqlx::query_scalar("SELECT historyPruned FROM managementSessions WHERE id=?")
                .bind(id)
                .fetch_one(self.pool())
                .await?;
        let rows=sqlx::query("SELECT sequence,generation,cursor,eventJson,bytes FROM managementSessionHistory WHERE sessionId=? AND sequence<? ORDER BY sequence DESC LIMIT ?")
            .bind(id).bind(before.unwrap_or(i64::MAX)).bind(limit+1).fetch_all(self.pool()).await?;
        let total = rows.len();
        let mut bytes = 0usize;
        let mut items = Vec::new();
        for row in rows.into_iter().take(limit as usize) {
            let size: i64 = row.try_get("bytes")?;
            if bytes + size as usize > MAX_BATCH_BYTES {
                break;
            }
            bytes += size as usize;
            let seq: i64 = row.try_get("sequence")?;
            let generation: String = row.try_get("generation")?;
            let cursor: i64 = row.try_get("cursor")?;
            let raw: String = row.try_get("eventJson")?;
            let event: Value = serde_json::from_str(&raw)?;
            items.push(
                json!({"sequence":seq,"generation":generation,"cursor":cursor,"event":event}),
            );
        }
        let more = total > items.len();
        items.reverse();
        let oldest = items.first().and_then(|v| v["sequence"].as_i64());
        let latest = items.last().and_then(|v| v["sequence"].as_i64());
        Ok(
            json!({"managementSessionId":id,"items":items,"nextBeforeSequence":oldest,
            "latestSequence":latest,"hasOlder":more,"historyPruned":pruned}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id() -> String {
        Uuid::new_v4().to_string()
    }

    #[tokio::test]
    async fn an_editor_assistant_is_one_per_worktree_and_stays_limited() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let id = Uuid::new_v4().to_string();
        let claude = ManagementProvider::Claude;
        let first = store
            .create_editor_session(&id, claude, "Editor Assistant", "w1")
            .await
            .unwrap();
        assert_eq!(first.editor_workspace_id.as_deref(), Some("w1"));
        assert!(!first.mcp_enabled);
        let other = Uuid::new_v4().to_string();
        let again = store
            .create_editor_session(&other, claude, "Editor Assistant", "w1")
            .await
            .unwrap();
        assert_eq!(again.id, id);
        assert!(store
            .create_management_session(&id, claude, "Editor Assistant", false)
            .await
            .is_err());
        assert!(store
            .switch_management_provider(&id, first.revision, ManagementProvider::Codex)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn management_sessions_persist_provider_identity_and_revision() {
        let dir = tempfile::tempdir().unwrap();
        let a = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let session = id();
        let first = a
            .create_management_session(&session, ManagementProvider::Claude, "Daily", true)
            .await
            .unwrap();
        assert_eq!(
            a.create_management_session(&session, ManagementProvider::Claude, "Retry", true)
                .await
                .unwrap(),
            first
        );
        assert!(a
            .create_management_session(&session, ManagementProvider::Codex, "Other", true)
            .await
            .is_err());
        let next = a
            .update_management_session(&session, 0, "Settings", true, false)
            .await
            .unwrap();
        assert_eq!(next.revision, 1);
        assert!(a
            .update_management_session(&session, 0, "Stale", false, false)
            .await
            .is_err());
        let b = RuntimeStore::open(dir.path()).await.unwrap();
        assert_eq!(b.management_session(&session).await.unwrap(), Some(next));
        let archived = b
            .update_management_session(&session, 1, "Settings", true, true)
            .await
            .unwrap();
        assert!(archived.archived);
        assert!(b.list_management_sessions(false).await.unwrap().is_empty());
        assert_eq!(b.list_management_sessions(true).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn management_native_session_without_a_word_can_be_given_up() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let session = id();
        store
            .create_management_session(&session, ManagementProvider::Claude, "Lead", true)
            .await
            .unwrap();
        let open = |generation: String, native: &'static str| {
            let (store, session) = (store.clone(), session.clone());
            async move {
                store
                    .begin_management_native_open(&session, &generation, None)
                    .await
                    .unwrap();
                store
                    .bind_management_native_session(&session, &generation, native, true)
                    .await
                    .unwrap();
                generation
            }
        };
        open(id(), "first").await;
        assert!(store.forget_unused_native_session(&session).await.unwrap());
        let second = open(id(), "second").await;
        // One from before this was recorded, in which nothing was said.
        sqlx::query("UPDATE managementSessions SET nativeUnused=NULL")
            .execute(store.pool())
            .await
            .unwrap();
        assert!(store.forget_unused_native_session(&session).await.unwrap());
        assert!(!store.forget_unused_native_session(&session).await.unwrap());

        let third = open(id(), "third").await;
        assert_ne!(second, third);
        let said = ManagementStoredEvent {
            cursor: 1,
            event: json!({"kind":"userPrompt","text":"Hi"}),
        };
        store
            .append_management_history(&session, &third, &[said])
            .await
            .unwrap();
        assert!(!store.forget_unused_native_session(&session).await.unwrap());
        // Another Agent knows the history, but nothing was said to it yet.
        store
            .switch_management_provider(&session, 0, ManagementProvider::Codex)
            .await
            .unwrap();
        open(id(), "fourth").await;
        assert!(store.forget_unused_native_session(&session).await.unwrap());
    }

    #[tokio::test]
    async fn management_auto_title_respects_generation_and_manual_edits() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let session = id();
        let generation = id();
        store
            .create_management_session(&session, ManagementProvider::Claude, "New session", true)
            .await
            .unwrap();
        assert!(!store
            .apply_management_agent_title(&session, &generation, "Agent title")
            .await
            .unwrap());
        store
            .begin_management_native_open(&session, &generation, None)
            .await
            .unwrap();
        store
            .bind_management_native_session(&session, &generation, "native-title", true)
            .await
            .unwrap();
        assert!(!store
            .apply_management_agent_title(&session, &id(), "Wrong generation")
            .await
            .unwrap());
        assert!(store
            .apply_management_agent_title(&session, &generation, "Agent title")
            .await
            .unwrap());
        assert!(!store
            .apply_management_agent_title(&session, &generation, "Another title")
            .await
            .unwrap());
        let record = store.management_session(&session).await.unwrap().unwrap();
        assert_eq!(record.title, "Agent title");
        let manual = store
            .update_management_session(&session, record.revision, "New session", false, false)
            .await
            .unwrap();
        assert!(!store
            .apply_management_agent_title(&session, &generation, "Overwrite")
            .await
            .unwrap());
        assert_eq!(
            store.management_session(&session).await.unwrap().unwrap(),
            manual
        );
    }

    #[tokio::test]
    async fn management_native_binding_is_exact_and_unknown_new_never_replays() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let session = id();
        let gen = id();
        let next = id();
        store
            .create_management_session(&session, ManagementProvider::Claude, "Daily", true)
            .await
            .unwrap();
        store
            .begin_management_native_open(&session, &gen, None)
            .await
            .unwrap();
        assert!(store
            .begin_management_native_open(&session, &next, None)
            .await
            .is_err());
        assert!(store
            .bind_management_native_session(&session, &next, "native", true)
            .await
            .is_err());
        store
            .bind_management_native_session(&session, &gen, "native", true)
            .await
            .unwrap();
        assert!(store
            .begin_management_native_open(&session, &next, Some("other"))
            .await
            .is_err());
        store
            .begin_management_native_open(&session, &next, Some("native"))
            .await
            .unwrap();
        assert!(store
            .bind_management_native_session(&session, &gen, "native", true)
            .await
            .is_err());
        assert!(store
            .bind_management_native_session(&session, &next, "other", true)
            .await
            .is_err());
        assert_eq!(
            store
                .management_session(&session)
                .await
                .unwrap()
                .unwrap()
                .native_session_id
                .as_deref(),
            Some("native")
        );
    }

    #[tokio::test]
    async fn management_history_is_generation_fenced_idempotent_and_paged() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let session = id();
        let gen = id();
        let next = id();
        store
            .create_management_session(&session, ManagementProvider::Codex, "Work", true)
            .await
            .unwrap();
        store
            .begin_management_native_open(&session, &gen, None)
            .await
            .unwrap();
        store
            .bind_management_native_session(&session, &gen, "native", true)
            .await
            .unwrap();
        let event = ManagementStoredEvent {
            cursor: 1,
            event: json!({"kind":"userPrompt","text":"hello"}),
        };
        store
            .append_management_history(&session, &gen, &[event.clone()])
            .await
            .unwrap();
        store
            .append_management_history(&session, &gen, &[event.clone()])
            .await
            .unwrap();
        assert!(store
            .append_management_history(
                &session,
                &gen,
                &[ManagementStoredEvent {
                    cursor: 1,
                    event: json!({"kind":"other"})
                }]
            )
            .await
            .is_err());
        store
            .begin_management_native_open(&session, &next, Some("native"))
            .await
            .unwrap();
        assert!(store
            .append_management_history(&session, &gen, &[event.clone()])
            .await
            .is_err());
        store
            .append_management_history(&session, &next, &[event])
            .await
            .unwrap();
        let page = store.management_history_page(&session, 0, 1).await.unwrap();
        assert_eq!(page["items"][0]["generation"], gen);
        assert_eq!(page["hasMore"], true);
        let second = store
            .management_history_page(&session, page["nextSequence"].as_i64().unwrap(), 1)
            .await
            .unwrap();
        assert_eq!(second["items"][0]["generation"], next);
        assert_eq!(second["hasMore"], false);
        let tail = store
            .management_history_tail(&session, None, 1)
            .await
            .unwrap();
        assert_eq!(tail["items"][0]["generation"], next);
        assert_eq!(tail["hasOlder"], true);
        let older = store
            .management_history_tail(&session, tail["nextBeforeSequence"].as_i64(), 1)
            .await
            .unwrap();
        assert_eq!(older["items"][0]["generation"], gen);
        assert_eq!(older["hasOlder"], false);
    }

    #[tokio::test]
    async fn a_conversation_keeps_the_connection_it_began_with() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(&dir.path().join("db"))
            .await
            .unwrap();
        let id = Uuid::new_v4().to_string();
        let open = |resume: Option<&'static str>, connection| {
            let (store, id) = (store.clone(), id.clone());
            async move {
                let generation = Uuid::new_v4().to_string();
                store
                    .begin_management_open_through(&id, &generation, resume, connection)
                    .await
                    .map(|()| generation)
            }
        };
        let made = store
            .create_management_session(&id, ManagementProvider::Codex, "Test", false)
            .await
            .unwrap();
        assert_eq!(made.connection, ManagementConnection::Acp);
        let generation = open(None, ManagementConnection::Native).await.unwrap();
        store
            .bind_management_native_session(&id, &generation, "thread", true)
            .await
            .unwrap();
        let record = store.management_session(&id).await.unwrap().unwrap();
        assert_eq!(record.connection, ManagementConnection::Native);
        assert!(open(Some("thread"), ManagementConnection::Acp)
            .await
            .is_err());
        open(Some("thread"), ManagementConnection::Native)
            .await
            .unwrap();
        // Another Agent begins a new conversation, which may connect otherwise.
        store
            .switch_management_provider(&id, record.revision, ManagementProvider::Grok)
            .await
            .unwrap();
        open(None, ManagementConnection::Acp).await.unwrap();
        let record = store.management_session(&id).await.unwrap().unwrap();
        assert_eq!(record.connection, ManagementConnection::Acp);
    }
}
