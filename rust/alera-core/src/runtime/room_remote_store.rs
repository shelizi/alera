//! Work of this user on another computer, as the group chat shows it. The other
//! computer owns the work: here is only what the user wrote, which computer got
//! it, and the events it told. The work has the ID of the message that asked
//! for it.
use super::room_delivery_states::RoomDeliveryEvent;
use super::{
    bot_assignment_models::BotAssignmentState,
    bot_assignment_store::{refuse_dispatch, title},
    bot_wake_store::from_column,
    peer_control_store::PeerOwner,
    peer_files_store::{insert_outgoing_files, NewRemoteOutgoingFile},
    remote_lead_store::{begin_lead, note_time, take_in, RemoteLead},
    room_attachment_store::RoomAttachment,
    room_notice_store::{note, RoomNoticeKind},
    room_store::{find, post, shorten, NewRoomMessage, RoomDelivery, RoomMessage},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};
use std::collections::HashMap;

/// The project is not one of this computer, so it is never in `roomMessages`.
pub(super) const ROOM_REMOTE_TABLES: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS roomRemoteWork (
        command TEXT PRIMARY KEY,
        target TEXT NOT NULL,
        runtimeId TEXT NOT NULL,
        project TEXT NOT NULL,
        hostName TEXT NOT NULL,
        projectName TEXT NOT NULL,
        workspaceName TEXT NOT NULL,
        profileName TEXT NOT NULL,
        agentType TEXT NOT NULL,
        title TEXT NOT NULL,
        createdAt TEXT NOT NULL,
        stopping INTEGER NOT NULL DEFAULT 0,
        stopProblem TEXT,
        contactProblem TEXT
    );",
    "CREATE INDEX IF NOT EXISTS roomRemoteWorkProjectIdx ON roomRemoteWork(project,createdAt DESC);",
];

const NOT_SENT: &str = "Alera closed before it was sent.";
const CLOSED: &str = "Alera closed while it was sent.";
const NOT_ARRIVED: &str = "It did not reach the other computer.";

/// How a project of another computer is named wherever one of this computer
/// has its ID. The IDs of projects here are never written like this.
pub fn remote_project_key(runtime_id: &str, project_id: &str) -> String {
    format!("peer:{runtime_id}:{project_id}")
}

/// What the user chose, with the names of that moment.
#[derive(Clone, Debug)]
pub struct NewRemoteRoomWork {
    pub message_id: String,
    /// The account, the computer and its key.
    pub target: String,
    pub runtime_id: String,
    pub project_id: String,
    pub host_name: String,
    pub project_name: String,
    pub workspace_name: String,
    pub profile_name: String,
    pub agent_type: String,
    pub text: String,
    /// What the other computer is asked, word for word, also in a retry.
    pub body: String,
    /// None when the user gives it out.
    pub lead: Option<RemoteLead>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRoomWork {
    pub command: String,
    pub target: String,
    pub runtime_id: String,
    /// See [`remote_project_key`].
    pub project: String,
    pub host_name: String,
    pub project_name: String,
    pub workspace_name: String,
    pub profile_name: String,
    pub agent_type: String,
    pub title: String,
    pub created_at: String,
    pub stopping: bool,
    pub stop_problem: Option<String>,
    /// Why the other computer could not be asked the last time.
    pub contact_problem: Option<String>,
    /// As the other computer said it, which may be newer than this one.
    pub state: String,
    /// Of the last event. None before the first one.
    pub changed_at: Option<String>,
    pub reported_at: Option<String>,
    pub report: Option<String>,
    pub report_message_id: Option<String>,
    /// The number of the last event, 0 before the first one.
    pub version: i64,
    /// Whether something may still change.
    pub open: bool,
    /// How often it was sent.
    pub attempt: i64,
    /// The other computer keeps it for an earlier key of this one.
    pub out_of_reach: bool,
    /// The Bot that gave it out, and its chat.
    pub bot_id: Option<String>,
    pub chat_id: Option<String>,
    pub background: Option<String>,
    /// None when the other computer does not know who is in charge.
    pub owner: Option<PeerOwner>,
    pub owner_since: Option<String>,
    pub accepted_by: Option<PeerOwner>,
    /// Chosen for its start. None is what the profile there says.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The other computer started it without having checked the model.
    pub model_note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRoomProject {
    pub project: String,
    pub runtime_id: String,
    pub host_name: String,
    pub name: String,
}

const WORK: &str = "SELECT w.*,
    m.delivery AS sent,
    COALESCE(a.pending,0) AS pending,
    COALESCE(a.attempt,0) AS attempt,
    COALESCE(a.outOfReach,0) AS outOfReach,
    json_extract(a.body,'$.model') AS model,
    json_extract(a.body,'$.effort') AS effort,
    (SELECT json_extract(event,'$.detail.note') FROM remoteReports r WHERE r.target=w.target AND r.command=w.command AND json_extract(event,'$.kind')='model' ORDER BY seq DESC LIMIT 1) AS modelNote,
    (SELECT event FROM remoteReports r WHERE r.target=w.target AND r.command=w.command ORDER BY seq DESC LIMIT 1) AS lastEvent,
    (SELECT event FROM remoteReports r WHERE r.target=w.target AND r.command=w.command AND json_extract(event,'$.state')='reported' AND json_extract(event,'$.kind') IS NULL ORDER BY seq DESC LIMIT 1) AS lastReport,
    (SELECT id FROM roomMessages e WHERE e.assignmentId=w.command AND e.event='reported' ORDER BY sequence DESC LIMIT 1) AS reportMessageId
    FROM roomRemoteWork w
    LEFT JOIN roomMessages m ON m.id=w.command
    LEFT JOIN remoteAssignments a ON a.target=w.target AND a.command=w.command";

fn text_of(event: &Value, field: &str) -> Option<String> {
    event[field].as_str().map(str::to_owned)
}

fn work(row: &SqliteRow) -> Result<RemoteRoomWork> {
    let event = |column: &str| -> Result<Value> {
        let text: Option<String> = row.try_get(column)?;
        Ok(match text {
            Some(text) => serde_json::from_str(&text)?,
            None => Value::Null,
        })
    };
    let some = |column: &str| -> Result<Option<String>> {
        let text: Option<String> = row.try_get(column)?;
        Ok(text.filter(|text| !text.is_empty()))
    };
    let last = event("lastEvent")?;
    let report = event("lastReport")?;
    let sent: Option<String> = row.try_get("sent")?;
    let pending: bool = row.try_get("pending")?;
    let state = text_of(&last, "state").unwrap_or_else(|| {
        match sent.as_deref() {
            Some("sending") => "preparing",
            Some("failed") => "failed",
            _ => "uncertain",
        }
        .to_owned()
    });
    Ok(RemoteRoomWork {
        command: row.try_get("command")?,
        target: row.try_get("target")?,
        runtime_id: row.try_get("runtimeId")?,
        project: row.try_get("project")?,
        host_name: row.try_get("hostName")?,
        project_name: row.try_get("projectName")?,
        workspace_name: row.try_get("workspaceName")?,
        profile_name: row.try_get("profileName")?,
        agent_type: row.try_get("agentType")?,
        model: some("model")?,
        effort: some("effort")?,
        model_note: some("modelNote")?,
        title: row.try_get("title")?,
        created_at: row.try_get("createdAt")?,
        stopping: row.try_get("stopping")?,
        stop_problem: row.try_get("stopProblem")?,
        contact_problem: row.try_get("contactProblem")?,
        open: pending || sent.as_deref() == Some("sending"),
        state,
        changed_at: text_of(&last, "at"),
        reported_at: text_of(&report, "at"),
        report: text_of(&report, "report"),
        report_message_id: row.try_get("reportMessageId")?,
        attempt: row.try_get("attempt")?,
        out_of_reach: row.try_get("outOfReach")?,
        version: last["seq"].as_i64().unwrap_or(0),
        bot_id: some("botId")?,
        chat_id: some("chatId")?,
        background: some("background")?,
        owner: some("owner")?.map(from_column).transpose()?,
        owner_since: some("ownerSince")?,
        accepted_by: some("acceptedBy")?.map(from_column).transpose()?,
    })
}

/// Runs in the transaction that stores a new event of the other computer, so
/// the group chat can neither miss a report nor tell one twice.
pub(super) async fn post_remote_event(
    connection: &mut SqliteConnection,
    target: &str,
    command: &str,
    event: &Value,
    now: DateTime<Utc>,
) -> Result<()> {
    use BotAssignmentState as State;
    let known: Option<(String, String)> =
        sqlx::query_as("SELECT title,profileName FROM roomRemoteWork WHERE target=? AND command=?")
            .bind(target)
            .bind(command)
            .fetch_optional(&mut *connection)
            .await?;
    let Some((name, profile)) = known else {
        return Ok(());
    };
    let raw = event["state"].as_str().unwrap_or_default();
    // Any event proves that it arrived.
    let delivery = if raw == "reported" {
        RoomDeliveryEvent::RemoteReported
    } else {
        RoomDeliveryEvent::RemoteProgress
    };
    let change = delivery.change().problem(None);
    change.apply(&mut *connection, command).await?;
    if take_in(connection, command, event, now).await? {
        return Ok(());
    }
    // A newer Alera may know more states. The work shows them as they are.
    let Ok(state) = from_column::<State>(raw.to_owned()) else {
        return Ok(());
    };
    if !state.is_active() {
        sqlx::query("UPDATE roomRemoteWork SET stopping=0,stopProblem=NULL WHERE command=?")
            .bind(command)
            .execute(&mut *connection)
            .await?;
    }
    let text = match state {
        State::Preparing => return Ok(()),
        State::Running => {
            let begun: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM roomMessages WHERE assignmentId=? AND event='running')",
            )
            .bind(command)
            .fetch_one(&mut *connection)
            .await?;
            if begun {
                return Ok(());
            }
            name
        }
        // A long one already says where something is missing.
        State::Reported => event["report"].as_str().unwrap_or_default().to_owned(),
        State::Failed if event["code"] == "prompt_not_deliverable" => {
            "The task text cannot be given to this Agent.".to_owned()
        }
        State::Failed if event["code"] == "attachments_expired" => {
            "The files did not finish arriving within 24 hours.".to_owned()
        }
        State::Failed => "The other computer could not start the Agent.".to_owned(),
        State::NeedsInput | State::Accepted | State::Stopped | State::Lost | State::Uncertain => {
            String::new()
        }
    };
    let id = uuid::Uuid::new_v4().to_string();
    let stored = sqlx::query("INSERT INTO roomMessages(id,author,authorId,authorName,text,replyTo,event,assignmentId,turnSequence,createdAt) SELECT ?1,'worker',?2,?3,?4,(SELECT id FROM roomMessages WHERE id=?2),?5,?2,?6,?7 WHERE true ON CONFLICT(assignmentId,event,turnSequence) DO NOTHING")
        .bind(&id)
        .bind(command)
        .bind(profile)
        .bind(shorten(&text))
        .bind(raw)
        .bind(event["seq"].as_i64())
        .bind(format_timestamp(now))
        .execute(&mut *connection)
        .await?;
    if stored.rows_affected() == 1 {
        note_time(connection, &id, event, now).await?;
        if let Some(kind) = RoomNoticeKind::of_event(state) {
            note(connection, &id, kind).await?;
        }
    }
    Ok(())
}

/// Before the other messages of a Host that ended: one that never left is no
/// message whose fate is unknown.
pub(super) async fn settle_unsent(connection: &mut SqliteConnection) -> Result<()> {
    // "Work for another computer never left", all of it at once.
    sqlx::query("UPDATE roomMessages SET delivery='failed',problem=? WHERE delivery='sending' AND id IN (SELECT w.command FROM roomRemoteWork w LEFT JOIN remoteAssignments a ON a.target=w.target AND a.command=w.command WHERE COALESCE(a.pending,0)=0)")
        .bind(NOT_SENT)
        .execute(&mut *connection)
        .await?;
    sqlx::query("UPDATE roomRemoteWork SET stopping=0 WHERE stopping=1")
        .execute(&mut *connection)
        .await?;
    Ok(())
}

impl RuntimeStore {
    pub(super) async fn migrate_remote_room_work(&self) -> Result<()> {
        for statement in ROOM_REMOTE_TABLES {
            sqlx::query(*statement).execute(self.pool()).await?;
        }
        super::remote_lead_store::migrate(self).await
    }

    /// Stores the message as on its way, before anything leaves this computer.
    /// False when the same message was stored before.
    pub async fn begin_remote_room_work(
        &self,
        new: &NewRemoteRoomWork,
        now: DateTime<Utc>,
    ) -> Result<(RoomMessage, bool)> {
        self.begin_remote_room_work_with_files(new, Vec::new(), &[], now)
            .await
    }

    /// The files are stored in the same step. Without them the other computer
    /// would wait for something this one does not know of.
    pub async fn begin_remote_room_work_with_files(
        &self,
        new: &NewRemoteRoomWork,
        attachments: Vec<RoomAttachment>,
        files: &[NewRemoteOutgoingFile],
        now: DateTime<Utc>,
    ) -> Result<(RoomMessage, bool)> {
        let mut tx = self.begin_write().await?;
        if let Some(known) = find(&mut tx, &new.message_id).await? {
            let saved: Option<String> = sqlx::query_scalar(
                "SELECT a.body FROM roomRemoteWork w JOIN remoteAssignments a ON a.target=w.target AND a.command=w.command WHERE w.command=?",
            )
            .bind(&new.message_id)
            .fetch_optional(&mut *tx)
            .await?;
            ensure!(
                saved.as_deref() == Some(new.body.as_str()),
                "The message ID is already used"
            );
            return Ok((known, false));
        }
        if let Some(lead) = &new.lead {
            // Work on another computer holds a place of the Bot like any other.
            refuse_dispatch(&mut tx, &lead.bot_id, "").await?;
        }
        let message = NewRoomMessage {
            id: new.message_id.clone(),
            text: new.text.clone(),
            attachments,
            ..Default::default()
        };
        let (message, _) = post(&mut tx, &message, Some(RoomDelivery::Sending), now).await?;
        sqlx::query("INSERT INTO remoteAssignments(target,command,body) VALUES(?,?,?)")
            .bind(&new.target)
            .bind(&new.message_id)
            .bind(&new.body)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO roomRemoteWork(command,target,runtimeId,project,hostName,projectName,workspaceName,profileName,agentType,title,createdAt) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&new.message_id)
            .bind(&new.target)
            .bind(&new.runtime_id)
            .bind(remote_project_key(&new.runtime_id, &new.project_id))
            .bind(&new.host_name)
            .bind(&new.project_name)
            .bind(&new.workspace_name)
            .bind(&new.profile_name)
            .bind(&new.agent_type)
            .bind(title(None, &new.text))
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?;
        begin_lead(&mut tx, &new.message_id, new.lead.as_ref(), &new.body, now).await?;
        insert_outgoing_files(&mut tx, files, now).await?;
        let message = find(&mut tx, &new.message_id).await?.unwrap_or(message);
        tx.commit().await?;
        Ok((message, true))
    }

    /// Takes a message that never arrived up again and returns what to ask the
    /// same computer. None when it is no longer in that state.
    pub async fn retry_remote_room_work(&self, command: &str) -> Result<Option<String>> {
        let mut tx = self.begin_write().await?;
        let body: Option<String> = sqlx::query_scalar(
            "SELECT a.body FROM roomRemoteWork w JOIN remoteAssignments a ON a.target=w.target AND a.command=w.command WHERE w.command=? AND a.pending=0 AND NOT EXISTS(SELECT 1 FROM remoteReports r WHERE r.command=w.command)",
        )
        .bind(command)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(body) = body else {
            return Ok(None);
        };
        let change = RoomDeliveryEvent::RemoteWorkRetried.change().problem(None);
        if !change.apply(&mut *tx, command).await? {
            return Ok(None);
        }
        // An answer that is still on its way was about the time before.
        sqlx::query("UPDATE remoteAssignments SET attempt=attempt+1 WHERE command=?1 AND target=(SELECT target FROM roomRemoteWork WHERE command=?1)")
            .bind(command)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE roomRemoteWork SET contactProblem=NULL,stopProblem=NULL WHERE command=?",
        )
        .bind(command)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(body))
    }

    /// For a task whose files had not all arrived when the other computer
    /// stopped accepting this one. It drops such a task there, so the message
    /// failed and may be sent again with all its files. False for any other.
    pub async fn refuse_remote_files(
        &self,
        command: &str,
        problem: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        let moved = sqlx::query(
            "UPDATE roomMessages SET delivery='failed',problem=?2
            WHERE id=?1 AND delivery IN ('sending','uncertain')
                AND EXISTS(SELECT 1 FROM roomRemoteWork WHERE command=?1)
                AND NOT EXISTS(SELECT 1 FROM remoteReports WHERE command=?1)
                AND EXISTS(SELECT 1 FROM remoteOutgoingFiles WHERE command=?1 AND state<>'sent')",
        )
        .bind(command)
        .bind(problem)
        .execute(&mut *tx)
        .await?;
        if moved.rows_affected() != 1 {
            return Ok(false);
        }
        // Also what had arrived is deleted there.
        sqlx::query("UPDATE remoteOutgoingFiles SET state='failed',sentBytes=0,problem=?,updatedAt=? WHERE command=?")
            .bind(problem)
            .bind(format_timestamp(now))
            .bind(command)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE remoteAssignments SET pending=0,attempt=attempt+1 WHERE command=?")
            .bind(command)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE roomRemoteWork SET contactProblem=NULL,stopping=0 WHERE command=?")
            .bind(command)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// What became of a message the other computer did not confirm: unknown as
    /// long as it may have arrived, and failed when it surely did not. True
    /// when something changed. An answer names the attempt it is about and
    /// changes no later one. The sender itself needs no `attempt`.
    pub async fn settle_remote_room_work(
        &self,
        command: &str,
        attempt: Option<i64>,
        problem: Option<&str>,
    ) -> Result<bool> {
        // "Contact was lost" and "it surely did not arrive". The new state and
        // the attempt depend on other tables, so the states are named here.
        let changed = sqlx::query("UPDATE roomMessages SET
                delivery=CASE WHEN (SELECT a.pending FROM roomRemoteWork w JOIN remoteAssignments a ON a.target=w.target AND a.command=w.command WHERE w.command=roomMessages.id) THEN 'uncertain' ELSE 'failed' END,
                problem=COALESCE(?2,NULLIF(problem,?3),?4)
            WHERE id=?1 AND delivery IN ('sending','uncertain')
                AND EXISTS(SELECT 1 FROM roomRemoteWork WHERE command=?1)
                AND NOT EXISTS(SELECT 1 FROM remoteReports WHERE command=?1)
                AND (delivery='sending' OR NOT EXISTS(SELECT 1 FROM roomRemoteWork w JOIN remoteAssignments a ON a.target=w.target AND a.command=w.command WHERE w.command=?1 AND a.pending=1))
                AND (?5 IS NULL OR EXISTS(SELECT 1 FROM roomRemoteWork w JOIN remoteAssignments a ON a.target=w.target AND a.command=w.command WHERE w.command=?1 AND a.attempt=?5))")
            .bind(command)
            .bind(problem)
            .bind(CLOSED)
            .bind(NOT_ARRIVED)
            .bind(attempt)
            .execute(self.pool())
            .await?;
        Ok(changed.rows_affected() == 1)
    }

    /// True when it is another problem than before. See
    /// [`Self::settle_remote_room_work`] for `attempt`.
    pub async fn set_remote_room_contact(
        &self,
        command: &str,
        attempt: Option<i64>,
        problem: Option<&str>,
    ) -> Result<bool> {
        let changed = sqlx::query(
            "UPDATE roomRemoteWork SET contactProblem=?1 WHERE command=?2 AND contactProblem IS NOT ?1
                AND (?3 IS NULL OR EXISTS(SELECT 1 FROM remoteAssignments a WHERE a.target=roomRemoteWork.target AND a.command=?2 AND a.attempt=?3))",
        )
        .bind(problem)
        .bind(command)
        .bind(attempt)
        .execute(self.pool())
        .await?;
        Ok(changed.rows_affected() == 1)
    }

    /// False when it is being stopped already, so nobody asks twice.
    pub async fn begin_remote_room_stop(&self, command: &str) -> Result<bool> {
        let changed = sqlx::query(
            "UPDATE roomRemoteWork SET stopping=1,stopProblem=NULL WHERE command=? AND stopping=0",
        )
        .bind(command)
        .execute(self.pool())
        .await?;
        Ok(changed.rows_affected() == 1)
    }

    pub async fn end_remote_room_stop(&self, command: &str, problem: Option<&str>) -> Result<()> {
        sqlx::query("UPDATE roomRemoteWork SET stopping=0,stopProblem=? WHERE command=?")
            .bind(problem)
            .bind(command)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn remote_room_work_named(&self, ids: &[&str]) -> Result<Vec<RemoteRoomWork>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql =
            format!("{WORK} WHERE w.command IN (SELECT value FROM json_each(?)) ORDER BY w.createdAt DESC,w.command");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(work)
            .collect()
    }

    pub async fn remote_room_work(&self, command: &str) -> Result<Option<RemoteRoomWork>> {
        Ok(self.remote_room_work_named(&[command]).await?.pop())
    }

    /// The newest first. `open` is for what may still change.
    pub async fn latest_remote_room_work(
        &self,
        project: Option<&str>,
        open: bool,
        limit: i64,
    ) -> Result<Vec<RemoteRoomWork>> {
        let sql = format!("{WORK} WHERE (?1 IS NULL OR w.project=?1) AND (?2=0 OR a.pending=1 OR m.delivery='sending') ORDER BY w.createdAt DESC,w.command LIMIT ?3");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(project)
            .bind(open)
            .bind(limit)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(work)
            .collect()
    }

    /// The projects of other computers this one has sent work to.
    pub async fn remote_room_projects(&self) -> Result<Vec<RemoteRoomProject>> {
        let rows = sqlx::query("SELECT project,runtimeId,hostName,projectName,MAX(createdAt) FROM roomRemoteWork GROUP BY project ORDER BY hostName,projectName,project")
            .fetch_all(self.pool())
            .await?;
        rows.iter()
            .map(|row| {
                Ok(RemoteRoomProject {
                    project: row.try_get("project")?,
                    runtime_id: row.try_get("runtimeId")?,
                    host_name: row.try_get("hostName")?,
                    name: row.try_get("projectName")?,
                })
            })
            .collect()
    }

    /// Which computer asked for this work, for work that came from another one.
    /// It stays marked after the user removed that computer.
    pub async fn peer_work_sources(&self, ids: &[&str]) -> Result<HashMap<String, String>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT c.assignment,coalesce(s.name,'Removed computer') FROM peerCommands c LEFT JOIN peerSources s ON s.accountId=json_extract(c.source,'$[0]') AND s.runtimeId=json_extract(c.source,'$[1]') WHERE c.assignment IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().collect())
    }

    /// The same for the messages that came from there, the first one and later
    /// ones. What the user of this computer told the Agent is not from there.
    pub async fn peer_message_sources(&self, ids: &[&str]) -> Result<HashMap<String, String>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT m.id,coalesce(s.name,'Removed computer') FROM roomMessages m
             JOIN botAssignments a ON a.id=m.targetId AND a.createdAt=m.createdAt
             JOIN peerCommands c ON c.assignment=a.id
             LEFT JOIN peerSources s ON s.accountId=json_extract(c.source,'$[0]') AND s.runtimeId=json_extract(c.source,'$[1]')
             WHERE m.author='user' AND m.id IN (SELECT value FROM json_each(?1))
             UNION ALL
             SELECT p.messageId,coalesce(s.name,'Removed computer') FROM peerPendingDispatches p
             LEFT JOIN peerSources s ON s.accountId=json_extract(p.source,'$[0]') AND s.runtimeId=json_extract(p.source,'$[1]')
             WHERE p.state IN ('waiting','starting','cancelled','failed')
             AND p.messageId IN (SELECT value FROM json_each(?1))
             UNION ALL
             SELECT p.room,coalesce(s.name,'Removed computer') FROM peerMessages p
             LEFT JOIN peerSources s ON s.accountId=json_extract(p.source,'$[0]') AND s.runtimeId=json_extract(p.source,'$[1]')
             WHERE p.room IN (SELECT value FROM json_each(?1))",
        )
        .bind(serde_json::to_string(ids)?)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.into_iter().collect())
    }
}

#[cfg(test)]
#[path = "room_remote_store_tests.rs"]
mod room_remote_store_tests;
