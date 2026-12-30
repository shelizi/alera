use super::RuntimeStore;
use anyhow::{ensure, Result};
use serde_json::{json, Value};

impl RuntimeStore {
    pub(super) async fn migrate_peer_work(&self) -> Result<()> {
        // Capture changes in the originating transaction, including recovery and local stops.
        for sql in [
            "CREATE TABLE IF NOT EXISTS peerCommands(
                source TEXT NOT NULL, command TEXT NOT NULL, body TEXT NOT NULL,
                assignment TEXT NOT NULL UNIQUE, day TEXT NOT NULL, PRIMARY KEY(source,command))",
            "CREATE TABLE IF NOT EXISTS peerEvents(
                assignment TEXT NOT NULL, seq INTEGER NOT NULL, state TEXT NOT NULL,
                report TEXT, truncated INTEGER NOT NULL, at TEXT NOT NULL, PRIMARY KEY(assignment,seq))",
            "CREATE TABLE IF NOT EXISTS remoteAssignments(
                target TEXT NOT NULL, command TEXT NOT NULL, body TEXT NOT NULL,
                pending INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(target,command))",
            "CREATE TABLE IF NOT EXISTS remoteReports(
                target TEXT NOT NULL, command TEXT NOT NULL, seq INTEGER NOT NULL,
                event TEXT NOT NULL, PRIMARY KEY(target,command,seq))",
            "CREATE TRIGGER IF NOT EXISTS peerStart AFTER INSERT ON botAssignments
             WHEN EXISTS(SELECT 1 FROM peerCommands WHERE assignment=new.id)
             BEGIN
                INSERT INTO peerEvents VALUES(new.id,1,new.state,NULL,0,new.createdAt);
             END",
            "CREATE TRIGGER IF NOT EXISTS peerChange AFTER UPDATE OF state,report,reportedAt ON botAssignments
             WHEN (old.state IS NOT new.state OR old.report IS NOT new.report OR old.reportedAt IS NOT new.reportedAt)
             AND EXISTS(SELECT 1 FROM peerCommands WHERE assignment=new.id)
             BEGIN
                INSERT INTO peerEvents
                SELECT new.id,max(seq)+1,new.state,
                    CASE WHEN new.report IS NOT old.report OR new.reportedAt IS NOT old.reportedAt THEN new.report END,
                    new.reportTruncated,new.updatedAt
                FROM peerEvents WHERE assignment=new.id;
             END",
        ] {
            sqlx::query(sql)
            .execute(self.pool()).await?;
        }
        Ok(())
    }

    /// Same account and runtime already stored this command under another key.
    pub async fn peer_command_rekeyed(
        &self,
        account: &str,
        runtime: &str,
        key: &str,
        command: &str,
    ) -> Result<bool> {
        let rows: Vec<String> =
            sqlx::query_scalar("SELECT source FROM peerCommands WHERE command=?")
                .bind(command)
                .fetch_all(self.pool())
                .await?;
        Ok(rows.into_iter().any(|source| {
            serde_json::from_str::<(String, String, String)>(&source).is_ok_and(
                |(saved_account, saved_runtime, saved_key)| {
                    saved_account == account && saved_runtime == runtime && saved_key != key
                },
            )
        }))
    }

    /// Drops a peer launch that never started a terminal.
    pub async fn forget_unstarted_peer_work(&self, assignment: &str, message: &str) -> Result<()> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("DELETE FROM peerEvents WHERE assignment=?")
            .bind(assignment)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM peerCommands WHERE assignment=?")
            .bind(assignment)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM roomMessages WHERE id=?")
            .bind(message)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM botAssignments WHERE id=?")
            .bind(assignment)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn peer_command(&self, source: &str, id: &str) -> Result<Option<(String, String)>> {
        Ok(
            sqlx::query_as("SELECT assignment,body FROM peerCommands WHERE source=? AND command=?")
                .bind(source)
                .bind(id)
                .fetch_optional(self.pool())
                .await?,
        )
    }
    pub async fn peer_counts(&self, source: &str) -> Result<(i64, i64)> {
        Ok(sqlx::query_as("SELECT count(*) FILTER(WHERE state IN ('preparing','running','needsInput','uncertain')),count(*) FILTER(WHERE day=date('now')) FROM peerCommands LEFT JOIN botAssignments ON assignment=id WHERE source=?")
            .bind(source)
            .fetch_one(self.pool()).await?)
    }
    pub async fn peer_events(&self, assignment: &str, after: i64) -> Result<Value> {
        let rows: Vec<(i64, String, Option<String>, bool, String, bool)> = sqlx::query_as(
            "SELECT seq,state,report,truncated,at,
                EXISTS(SELECT 1 FROM botAssignments WHERE id=peerEvents.assignment
                       AND lastError='prompt_not_deliverable')
             FROM peerEvents WHERE assignment=? AND seq>? ORDER BY seq LIMIT 8",
        )
        .bind(assignment)
        .bind(after)
        .fetch_all(self.pool())
        .await?;
        let version: i64 = sqlx::query_scalar("SELECT max(seq) FROM peerEvents WHERE assignment=?")
            .bind(assignment)
            .fetch_one(self.pool())
            .await?;
        let events: Vec<_> = rows
            .into_iter()
            .map(|(seq, state, report, truncated, at, undelivered)| {
                let mut event =
                    json!({"seq":seq,"state":state,"report":report,"truncated":truncated,"at":at});
                if state == "failed" && undelivered {
                    event["code"] = json!("prompt_not_deliverable");
                }
                event
            })
            .collect();
        Ok(json!({"version":version,"events":events}))
    }
    pub async fn remember_remote(&self, target: &str, id: &str, body: &str) -> Result<()> {
        sqlx::query("INSERT OR IGNORE INTO remoteAssignments(target,command,body) VALUES(?,?,?)")
            .bind(target)
            .bind(id)
            .bind(body)
            .execute(self.pool())
            .await?;
        let saved: String =
            sqlx::query_scalar("SELECT body FROM remoteAssignments WHERE target=? AND command=?")
                .bind(target)
                .bind(id)
                .fetch_one(self.pool())
                .await?;
        ensure!(saved == body, "Dispatch ID already used");
        Ok(())
    }
    pub async fn remote_pending(&self, target: &str) -> Result<Vec<(String, i64)>> {
        Ok(sqlx::query_as("SELECT command,coalesce((SELECT max(seq) FROM remoteReports r WHERE r.target=a.target AND r.command=a.command),0) FROM remoteAssignments a WHERE target=? AND pending=1")
            .bind(target)
            .fetch_all(self.pool()).await?)
    }
    pub async fn remote_pending_state(&self, target: &str, id: &str, pending: bool) -> Result<()> {
        sqlx::query("UPDATE remoteAssignments SET pending=? WHERE target=? AND command=? AND NOT EXISTS(SELECT 1 FROM remoteReports WHERE target=? AND command=?)")
            .bind(pending)
            .bind(target)
            .bind(id)
            .bind(target)
            .bind(id)
            .execute(self.pool()).await?;
        Ok(())
    }
    pub async fn remote_work(&self, target: &str) -> Result<Vec<(String, String, i64, bool)>> {
        Ok(sqlx::query_as("SELECT command,body,coalesce((SELECT max(seq) FROM remoteReports r WHERE r.target=a.target AND r.command=a.command),0),pending FROM remoteAssignments a WHERE target=?")
            .bind(target)
            .fetch_all(self.pool()).await?)
    }
    pub async fn save_remote_events(
        &self,
        target: &str,
        id: &str,
        mut after: i64,
        events: &[Value],
    ) -> Result<()> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let current: i64 = sqlx::query_scalar(
            "SELECT coalesce(max(seq),0) FROM remoteReports WHERE target=? AND command=?",
        )
        .bind(target)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(after <= current, "Missing earlier events");
        for event in events {
            after = after
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("Invalid sequence"))?;
            ensure!(event["seq"].as_i64() == Some(after), "Missing event");
            sqlx::query("INSERT OR IGNORE INTO remoteReports VALUES(?,?,?,?)")
                .bind(target)
                .bind(id)
                .bind(after)
                .bind(event.to_string())
                .execute(&mut *tx)
                .await?;
        }
        if let Some(last) = events.last() {
            let pending = !matches!(
                last["state"].as_str(),
                Some("failed" | "accepted" | "stopped" | "lost")
            );
            sqlx::query("UPDATE remoteAssignments SET pending=? WHERE target=? AND command=? AND ?=(SELECT max(seq) FROM remoteReports WHERE target=? AND command=?)")
            .bind(pending)
            .bind(target)
            .bind(id)
            .bind(after)
            .bind(target)
            .bind(id)
            .execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn remote_reports(&self, target: &str, id: &str, after: i64) -> Result<Vec<Value>> {
        let rows:Vec<String>=sqlx::query_scalar("SELECT event FROM remoteReports WHERE target=? AND command=? AND seq>? ORDER BY seq LIMIT 64")
            .bind(target)
            .bind(id)
            .bind(after)
            .fetch_all(self.pool()).await?;
        rows.iter().map(|s| Ok(serde_json::from_str(s)?)).collect()
    }
}
