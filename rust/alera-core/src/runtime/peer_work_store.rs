use super::{
    bot_assignment_models::BotAssignmentState,
    room_question_store::{keep, written_text, RoomOption, RoomQuestion},
    room_remote_store::post_remote_event,
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{ensure, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePeerWork {
    pub assignment_id: String,
    pub command_id: String,
    pub runtime_id: String,
    pub project_id: String,
    pub workspace_id: String,
    pub title: String,
    pub state: BotAssignmentState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerStopQuestion {
    pub assignment_ids: Vec<String>,
    pub runtime_id: String,
    pub source_name: String,
}

impl RuntimeStore {
    pub(super) async fn migrate_peer_work(&self) -> Result<()> {
        // The triggers of `peer_control_store.rs` write each event in the
        // transaction that caused it, including recovery and local stops.
        for sql in [
            "CREATE TABLE IF NOT EXISTS peerCommands(
                source TEXT NOT NULL, command TEXT NOT NULL, body TEXT NOT NULL,
                assignment TEXT NOT NULL UNIQUE, day TEXT NOT NULL, PRIMARY KEY(source,command))",
            // How often each computer had something started, also when it failed.
            "CREATE TABLE IF NOT EXISTS peerDailyStarts(
                account TEXT NOT NULL, runtime TEXT NOT NULL, day TEXT NOT NULL,
                starts INTEGER NOT NULL, PRIMARY KEY(account,runtime,day))",
            // Only for a day that began before this table was there.
            "INSERT OR IGNORE INTO peerDailyStarts
             SELECT json_extract(source,'$[0]'),json_extract(source,'$[1]'),day,count(*)
             FROM peerCommands WHERE day=date('now') AND json_valid(source)
             AND json_extract(source,'$[1]') IS NOT NULL GROUP BY 1,2,3",
            "CREATE TABLE IF NOT EXISTS peerEvents(
                assignment TEXT NOT NULL, seq INTEGER NOT NULL, state TEXT NOT NULL,
                report TEXT, truncated INTEGER NOT NULL, at TEXT NOT NULL, PRIMARY KEY(assignment,seq))",
            "CREATE TABLE IF NOT EXISTS remoteAssignments(
                target TEXT NOT NULL, command TEXT NOT NULL, body TEXT NOT NULL,
                pending INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(target,command))",
            "CREATE TABLE IF NOT EXISTS remoteReports(
                target TEXT NOT NULL, command TEXT NOT NULL, seq INTEGER NOT NULL,
                event TEXT NOT NULL, PRIMARY KEY(target,command,seq))",
            "CREATE TABLE IF NOT EXISTS roomPeerStopQuestions(
                messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
                assignmentIds TEXT NOT NULL,
                runtimeId TEXT NOT NULL,
                sourceName TEXT NOT NULL)",
        ] {
            sqlx::query(sql)
            .execute(self.pool()).await?;
        }
        // How often it was sent, so an answer about an earlier time is known.
        self.ensure_column("remoteAssignments", "attempt", "INTEGER NOT NULL DEFAULT 0")
            .await?;
        // The other computer keeps it for an earlier key of this one.
        self.ensure_column(
            "remoteAssignments",
            "outOfReach",
            "INTEGER NOT NULL DEFAULT 0",
        )
        .await?;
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
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT source FROM peerCommands WHERE command=?
             UNION ALL
             SELECT source FROM peerPendingDispatches WHERE command=?",
        )
        .bind(command)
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
        sqlx::query("DELETE FROM peerControl WHERE assignment=?")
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
    /// Who asked for this work, as `[account, runtime, key]`, and the request.
    pub async fn peer_command_of(&self, assignment: &str) -> Result<Option<(String, String)>> {
        Ok(
            sqlx::query_as("SELECT source,body FROM peerCommands WHERE assignment=?")
                .bind(assignment)
                .fetch_optional(self.pool())
                .await?,
        )
    }

    /// The open work of a computer, with what waits for its files, and its
    /// starts of today. Its key does not matter, so a new approval begins no
    /// new count.
    pub async fn peer_counts(&self, account: &str, runtime: &str) -> Result<(i64, i64)> {
        Ok(sqlx::query_as("SELECT (SELECT count(*) FROM peerCommands c JOIN botAssignments a ON a.id=c.assignment WHERE json_extract(c.source,'$[0]')=?1 AND json_extract(c.source,'$[1]')=?2 AND a.state IN ('preparing','running','needsInput','uncertain'))+(SELECT count(*) FROM peerPendingDispatches p WHERE json_extract(p.source,'$[0]')=?1 AND json_extract(p.source,'$[1]')=?2 AND p.state IN ('waiting','starting')),coalesce((SELECT starts FROM peerDailyStarts WHERE account=?1 AND runtime=?2 AND day=date('now')),0)")
            .bind(account)
            .bind(runtime)
            .fetch_one(self.pool()).await?)
    }

    /// Must be saved before each start. A failed one leaves no command behind,
    /// so the same command can come here again and counts again.
    pub async fn note_peer_start(&self, account: &str, runtime: &str) -> Result<()> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("DELETE FROM peerDailyStarts WHERE day<date('now')")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO peerDailyStarts VALUES(?,?,date('now'),1) ON CONFLICT(account,runtime,day) DO UPDATE SET starts=starts+1")
            .bind(account)
            .bind(runtime)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Active tasks dispatched by one source runtime, or all sources when None.
    /// Pass `account: None` when closing access while signed out.
    pub async fn active_peer_work(
        &self,
        account: Option<&str>,
        runtime_id: Option<&str>,
    ) -> Result<Vec<ActivePeerWork>> {
        let rows: Vec<(String, String, String, String, String, String, String)> = sqlx::query_as(
            "SELECT c.source, c.command, a.id, a.projectId, a.workspaceId, a.title, a.state
             FROM peerCommands c
             JOIN botAssignments a ON a.id = c.assignment
             WHERE a.state IN ('preparing','running','needsInput','uncertain')
             ORDER BY a.createdAt, a.id",
        )
        .fetch_all(self.pool())
        .await?;
        let mut items = Vec::new();
        for (source, command_id, assignment_id, project_id, workspace_id, title, raw_state) in rows
        {
            let Ok((saved_account, saved_runtime, _)) =
                serde_json::from_str::<(String, String, String)>(&source)
            else {
                continue;
            };
            if account.is_some_and(|expected| saved_account != expected)
                || runtime_id.is_some_and(|id| saved_runtime != id)
            {
                continue;
            }
            let state: BotAssignmentState = serde_json::from_value(json!(raw_state))?;
            items.push(ActivePeerWork {
                assignment_id,
                command_id,
                runtime_id: saved_runtime,
                project_id,
                workspace_id,
                title,
                state,
            });
        }
        Ok(items)
    }

    /// Posts one Host-owned Stop/Keep question in the group chat for revoked
    /// source work or turning off peer access. Works even without a lead Bot.
    pub async fn ask_to_stop_peer_work(
        &self,
        assignment_ids: &[String],
        runtime_id: &str,
        source_name: &str,
        now: chrono::DateTime<Utc>,
    ) -> Result<(String, bool)> {
        let mut ids = assignment_ids.to_vec();
        ids.sort();
        ids.dedup();
        let ids_json = serde_json::to_string(&ids)?;
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let open: Option<String> = sqlx::query_scalar(
            "SELECT p.messageId FROM roomPeerStopQuestions p
             JOIN roomQuestions q ON q.messageId = p.messageId
             WHERE q.closedAt IS NULL AND p.runtimeId=? AND p.assignmentIds=?
             LIMIT 1",
        )
        .bind(runtime_id)
        .bind(&ids_json)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(open) = open {
            return Ok((open, false));
        }
        let count = ids.len();
        let text = if runtime_id.is_empty() {
            if count == 1 {
                "Work from other computers was turned off while 1 dispatched task is still running. Stop it or keep it running?".to_owned()
            } else {
                format!("Work from other computers was turned off while {count} dispatched tasks are still running. Stop them or keep them running?")
            }
        } else if count == 1 {
            format!("{source_name} was revoked while 1 dispatched task is still running. Stop it or keep it running?")
        } else {
            format!("{source_name} was revoked while {count} dispatched tasks are still running. Stop them or keep them running?")
        };
        let item = RoomQuestion {
            question: text,
            multiple: false,
            options: vec![
                RoomOption {
                    label: "Stop".into(),
                    description: if runtime_id.is_empty() {
                        "Stops the active tasks dispatched by other computers.".into()
                    } else {
                        "Stops the active tasks dispatched by this computer.".into()
                    },
                },
                RoomOption {
                    label: "Keep".into(),
                    description: "Access stays off, and these tasks keep running.".into(),
                },
            ],
        };
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO roomMessages(id,author,authorId,authorName,text,createdAt) VALUES(?,'bot','','Alera',?,?)")
            .bind(&id)
            .bind(written_text(std::slice::from_ref(&item), None))
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?;
        keep(&mut tx, &id, None, std::slice::from_ref(&item), None).await?;
        sqlx::query("INSERT INTO roomPeerStopQuestions(messageId,assignmentIds,runtimeId,sourceName) VALUES(?,?,?,?)")
            .bind(&id)
            .bind(&ids_json)
            .bind(runtime_id)
            .bind(source_name)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok((id, true))
    }

    pub async fn peer_stop_question(&self, question: &str) -> Result<Option<PeerStopQuestion>> {
        let row: Option<(String, String, String)> = sqlx::query_as(
            "SELECT assignmentIds, runtimeId, sourceName FROM roomPeerStopQuestions WHERE messageId=?",
        )
        .bind(question)
        .fetch_optional(self.pool())
        .await?;
        row.map(|(assignment_ids, runtime_id, source_name)| {
            Ok(PeerStopQuestion {
                assignment_ids: serde_json::from_str(&assignment_ids)?,
                runtime_id,
                source_name,
            })
        })
        .transpose()
    }
    pub async fn peer_events(&self, assignment: &str, after: i64) -> Result<Value> {
        type Row = (
            i64,
            String,
            Option<String>,
            bool,
            String,
            bool,
            Option<String>,
            Option<String>,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT seq,state,report,truncated,at,
                EXISTS(SELECT 1 FROM botAssignments WHERE id=peerEvents.assignment
                       AND lastError='prompt_not_deliverable'),
                kind,detail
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
        // A computer that did not say who gave the work out gets the events it
        // always got.
        let controlled: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM peerControl WHERE assignment=?)")
                .bind(assignment)
                .fetch_one(self.pool())
                .await?;
        let now = Utc::now();
        let events: Vec<_> = rows
            .into_iter()
            .map(|(seq, state, report, truncated, at, undelivered, kind, detail)| {
                let mut event =
                    json!({"seq":seq,"state":state,"report":report,"truncated":truncated,"at":at});
                if state == "failed" && undelivered {
                    event["code"] = json!("prompt_not_deliverable");
                }
                if controlled {
                    // The clocks of two computers differ.
                    event["age"] = json!((now - parse_timestamp(&at)).num_seconds().max(0));
                    if let Some(kind) = kind {
                        event["kind"] = json!(kind);
                    }
                    let detail = detail.and_then(|text| serde_json::from_str::<Value>(&text).ok());
                    if let Some(detail) = detail {
                        event["detail"] = detail;
                    }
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
    /// Without what is being sent right now. The other computer may not have it
    /// yet, and its answer would read as if it never came. A message with files
    /// stays in that state until all arrived, so whoever asks has to leave out
    /// those whose files are on their way right now. With the last event and
    /// the attempt an answer is about.
    pub async fn remote_pending(&self, target: &str) -> Result<Vec<(String, i64, i64)>> {
        Ok(sqlx::query_as("SELECT command,coalesce((SELECT max(seq) FROM remoteReports r WHERE r.target=a.target AND r.command=a.command),0),attempt FROM remoteAssignments a WHERE target=? AND pending=1 AND outOfReach=0 AND (EXISTS(SELECT 1 FROM remoteOutgoingFiles f WHERE f.command=a.command) OR NOT EXISTS(SELECT 1 FROM roomRemoteWork w JOIN roomMessages m ON m.id=w.command WHERE w.command=a.command AND m.delivery='sending'))")
            .bind(target)
            .fetch_all(self.pool()).await?)
    }
    /// Counts one more time it is sent. From now on it may have arrived.
    pub async fn begin_remote_send(&self, target: &str, id: &str) -> Result<i64> {
        Ok(sqlx::query_scalar("UPDATE remoteAssignments SET attempt=attempt+1,pending=CASE WHEN EXISTS(SELECT 1 FROM remoteReports r WHERE r.target=remoteAssignments.target AND r.command=remoteAssignments.command) THEN pending ELSE 1 END WHERE target=? AND command=? RETURNING attempt")
            .bind(target)
            .bind(id)
            .fetch_one(self.pool()).await?)
    }
    /// The other computer does not have it. That says nothing of a later
    /// attempt than the one it was asked about.
    pub async fn remote_never_arrived(&self, target: &str, id: &str, attempt: i64) -> Result<()> {
        sqlx::query("UPDATE remoteAssignments SET pending=0 WHERE target=?1 AND command=?2 AND attempt=?3 AND NOT EXISTS(SELECT 1 FROM remoteReports WHERE target=?1 AND command=?2)")
            .bind(target)
            .bind(id)
            .bind(attempt)
            .execute(self.pool()).await?;
        Ok(())
    }
    /// It exists there, but no question about it can be answered any more.
    pub async fn remote_out_of_reach(&self, target: &str, id: &str) -> Result<()> {
        sqlx::query("UPDATE remoteAssignments SET outOfReach=1 WHERE target=? AND command=?")
            .bind(target)
            .bind(id)
            .execute(self.pool())
            .await?;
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
            let new = sqlx::query("INSERT OR IGNORE INTO remoteReports VALUES(?,?,?,?)")
                .bind(target)
                .bind(id)
                .bind(after)
                .bind(event.to_string())
                .execute(&mut *tx)
                .await?;
            if new.rows_affected() == 1 {
                post_remote_event(&mut tx, target, id, event, Utc::now()).await?;
            }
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
