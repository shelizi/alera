//! The last finished turn of each Agent, and whether a person has seen it.
//! What an Agent does right now is never stored: only live presence knows it.
use super::RuntimeStore;
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{Row, SqliteConnection};

pub(super) const AGENT_ACTIVITY_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS agentActivity (
        tabId TEXT PRIMARY KEY,
        sessionId TEXT NOT NULL,
        agentType TEXT NOT NULL,
        finishedAt INTEGER NOT NULL,
        interrupted INTEGER NOT NULL DEFAULT 0,
        preview TEXT NOT NULL DEFAULT '',
        readAt INTEGER NOT NULL DEFAULT 0,
        clearedAt INTEGER NOT NULL DEFAULT 0
    );",
    // Tabs are deleted in many places, some of them for a whole Workspace.
    "CREATE TRIGGER IF NOT EXISTS agentActivityTabRemoved
     AFTER DELETE ON workspaceTabs
     BEGIN DELETE FROM agentActivity WHERE tabId = OLD.id; END;",
];

/// A finished turn. Times are microseconds since 1970, as exact as an app can
/// compare them.
#[derive(Debug, Clone)]
pub struct FinishedAgentTurn {
    pub tab_id: String,
    pub session_id: String,
    pub agent_type: String,
    pub finished_at: i64,
    pub interrupted: bool,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentActivity {
    pub tab_id: String,
    pub session_id: String,
    pub agent_type: String,
    pub finished_at: i64,
    pub interrupted: bool,
    pub preview: String,
    pub read_at: i64,
    pub cleared_at: i64,
    /// Given out by a Bot or from the group chat.
    pub assigned: bool,
    /// Whether another turn began since. None when a Host from before this was
    /// recorded saw it. Only a new Host asks, so apps do not get it.
    #[serde(skip)]
    pub turn_open: Option<bool>,
    /// Where it is, for an app that does not hold every tab.
    pub workspace_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentActivityMark {
    Read,
    Unread,
    Cleared,
}

pub(super) async fn turn_end(
    connection: &mut SqliteConnection,
    tab: &str,
) -> Result<Option<DateTime<Utc>>> {
    let at: Option<i64> = sqlx::query_scalar("SELECT finishedAt FROM agentActivity WHERE tabId=?")
        .bind(tab)
        .fetch_optional(connection)
        .await?;
    Ok(at.and_then(DateTime::from_timestamp_micros))
}

impl RuntimeStore {
    /// Returns whether anything changed. A turn the user interrupted and one a
    /// Bot gave out are no news, so they start as read.
    pub async fn record_finished_agent_turn(&self, turn: &FinishedAgentTurn) -> Result<bool> {
        let changed = sqlx::query(
            "INSERT INTO agentActivity(tabId,sessionId,agentType,finishedAt,interrupted,preview,readAt,turnOpen)
             SELECT ?1,?2,?3,?4,?5,?6,CASE WHEN ?5 OR COALESCE((SELECT botId<>'user' FROM botAssignments
                 WHERE tabId=?1 AND sessionId=?2 ORDER BY createdAt DESC LIMIT 1),0) THEN ?4 ELSE 0 END,0
             WHERE EXISTS(SELECT 1 FROM workspaceTabs WHERE id=?1)
             ON CONFLICT(tabId) DO UPDATE SET sessionId=excluded.sessionId,agentType=excluded.agentType,
                 finishedAt=excluded.finishedAt,interrupted=excluded.interrupted,preview=excluded.preview,
                 readAt=MAX(readAt,excluded.readAt),turnOpen=0
             WHERE excluded.finishedAt>finishedAt OR (excluded.finishedAt=finishedAt
                 AND (excluded.preview<>preview OR excluded.interrupted<>interrupted))",
        )
        .bind(&turn.tab_id)
        .bind(&turn.session_id)
        .bind(&turn.agent_type)
        .bind(turn.finished_at)
        .bind(turn.interrupted)
        .bind(&turn.preview)
        .execute(self.pool())
        .await?;
        Ok(changed.rows_affected() > 0)
    }

    /// When the Agent of a tab last finished a turn. It outlives the Host, the
    /// Terminal and any assignment.
    pub async fn last_turn_end(&self, tab: &str) -> Result<Option<DateTime<Utc>>> {
        let mut connection = self.pool().acquire().await?;
        turn_end(&mut connection, tab).await
    }

    /// Says that the finished turn is no longer the last one, or that it is.
    /// What the Agent does is not stored, because that would stay after it
    /// changed while no Host was there.
    pub async fn mark_agent_turn_open(&self, tab: &str, session: &str, open: bool) -> Result<()> {
        sqlx::query("UPDATE agentActivity SET turnOpen=?3 WHERE tabId=?1 AND sessionId=?2")
            .bind(tab)
            .bind(session)
            .bind(open)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn agent_activity(&self) -> Result<Vec<AgentActivity>> {
        sqlx::query(
            "SELECT a.*,t.workspaceId,t.title,EXISTS(SELECT 1 FROM botAssignments b WHERE b.tabId=a.tabId
                 AND b.sessionId=a.sessionId) AS assigned
             FROM agentActivity a JOIN workspaceTabs t ON t.id=a.tabId ORDER BY a.finishedAt DESC,a.tabId",
        )
        .fetch_all(self.pool())
        .await?
        .iter()
        .map(|row| {
            Ok(AgentActivity {
                tab_id: row.try_get("tabId")?,
                session_id: row.try_get("sessionId")?,
                agent_type: row.try_get("agentType")?,
                finished_at: row.try_get("finishedAt")?,
                interrupted: row.try_get("interrupted")?,
                preview: row.try_get("preview")?,
                read_at: row.try_get("readAt")?,
                cleared_at: row.try_get("clearedAt")?,
                assigned: row.try_get("assigned")?,
                turn_open: row.try_get("turnOpen")?,
                workspace_id: row.try_get("workspaceId")?,
                title: row.try_get("title")?,
            })
        })
        .collect()
    }

    /// Marks turns a person has seen up to the given time. Two apps may report
    /// in any order, so the times only move forward. Unread is taken back only
    /// from exactly the turn it was chosen for.
    pub async fn mark_agent_activity(
        &self,
        mark: AgentActivityMark,
        turns: &[(String, i64)],
    ) -> Result<Vec<String>> {
        let statement = match mark {
            AgentActivityMark::Read => {
                "UPDATE agentActivity SET readAt=MIN(finishedAt,?2) WHERE tabId=?1 AND readAt<MIN(finishedAt,?2)"
            }
            AgentActivityMark::Unread => {
                "UPDATE agentActivity SET readAt=finishedAt-1 WHERE tabId=?1 AND finishedAt=?2 AND readAt>=finishedAt"
            }
            // What was cleared was seen as well.
            AgentActivityMark::Cleared => {
                "UPDATE agentActivity SET clearedAt=MIN(finishedAt,?2),readAt=MAX(readAt,MIN(finishedAt,?2)) WHERE tabId=?1 AND clearedAt<MIN(finishedAt,?2)"
            }
        };
        let mut changed = Vec::new();
        let mut tx = self.begin_write().await?;
        for (tab, at) in turns {
            let result = sqlx::query(statement)
                .bind(tab)
                .bind(at)
                .execute(&mut *tx)
                .await?;
            if result.rows_affected() > 0 {
                changed.push(tab.clone());
            }
        }
        tx.commit().await?;
        Ok(changed)
    }
}

#[cfg(test)]
#[path = "agent_activity_store_tests.rs"]
mod agent_activity_store_tests;
