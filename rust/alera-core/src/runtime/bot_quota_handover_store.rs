//! Moves work that waits too long for quota to another Agent, and answers what
//! became of it. The old work stays stopped; its pause is closed like a resumed
//! one, and this table alone says that it was handed over.
use super::{
    bot_assignment_store::{find, forget_one_failure, refuse_dispatch},
    bot_followed_store::insert_instruction,
    bot_quota_pause_store::{handover_from_row, pause_from_row},
    store::format_timestamp,
    BotAssignment, BotAssignmentState, BotQuotaHandover, NewQuotaHandover, RoomMessage,
    RuntimeStore, MAX_CONSECUTIVE_AUTO_RESUMES, MAX_QUOTA_HANDOVERS,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use sqlx::{Row, SqliteConnection};

/// The first assignment of the chain and how often the chain was handed over.
async fn chain(connection: &mut SqliteConnection, id: &str) -> Result<(String, i64)> {
    let root: Option<String> = sqlx::query_scalar(
        "SELECT rootAssignmentId FROM botQuotaHandovers WHERE newAssignmentId=? AND state<>'rolledBack'",
    )
    .bind(id)
    .fetch_optional(&mut *connection)
    .await?;
    let root = root.unwrap_or_else(|| id.to_owned());
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM botQuotaHandovers WHERE rootAssignmentId=? AND state<>'rolledBack'",
    )
    .bind(&root)
    .fetch_one(&mut *connection)
    .await?;
    Ok((root, count))
}

/// The work, when it may move now. The replacement is a new dispatch, so it
/// passes the same checks as one.
async fn movable(connection: &mut SqliteConnection, id: &str) -> Result<Option<BotAssignment>> {
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM botQuotaPauses WHERE assignmentId=? AND resumedAt IS NULL)",
    )
    .bind(id)
    .fetch_one(&mut *connection)
    .await?;
    // A message that is being typed right now still goes to the old Agent.
    let typing: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM roomMessages WHERE targetKind='assignment' AND targetId=? AND delivery='sending')",
    )
    .bind(id)
    .fetch_one(&mut *connection)
    .await?;
    let Some(old) = find(connection, id).await? else {
        return Ok(None);
    };
    if !open
        || typing
        || old.state != BotAssignmentState::Stopped
        || chain(connection, id).await?.1 >= MAX_QUOTA_HANDOVERS
        || refuse_dispatch(connection, &old.bot_id, &old.workspace_id)
            .await
            .is_err()
    {
        return Ok(None);
    }
    Ok(Some(old))
}

/// Everything that names the old work names the other one instead.
async fn relink(
    connection: &mut SqliteConnection,
    from: &str,
    to: &str,
    to_name: &str,
    at: &str,
) -> Result<()> {
    for statement in [
        "UPDATE leadTodos SET assignmentId=?1,updatedAt=?3 WHERE assignmentId=?2",
        "UPDATE leadTodos SET waitForAssignmentId=?1,updatedAt=?3 WHERE waitForAssignmentId=?2",
        "UPDATE mergeBatchBranches SET assignmentId=?1,updatedAt=?3 WHERE assignmentId=?2",
    ] {
        sqlx::query(statement)
            .bind(to)
            .bind(from)
            .bind(at)
            .execute(&mut *connection)
            .await?;
    }
    sqlx::query("UPDATE roomMessages SET targetId=?,targetName=? WHERE targetKind='assignment' AND targetId=? AND delivery='queued'")
        .bind(to)
        .bind(to_name)
        .bind(from)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

impl RuntimeStore {
    /// Asked before the old Agent is ended, and again when the work moves.
    pub async fn quota_handover_allowed(&self, assignment_id: &str) -> Result<bool> {
        let mut connection = self.pool().acquire().await?;
        Ok(movable(&mut connection, assignment_id).await?.is_some())
    }

    pub async fn quota_handover_count_for(&self, assignment_id: &str) -> Result<i64> {
        let mut connection = self.pool().acquire().await?;
        Ok(chain(&mut connection, assignment_id).await?.1)
    }

    /// Where this work went, unless that was taken back.
    pub async fn quota_handover_of(&self, old_id: &str) -> Result<Option<BotQuotaHandover>> {
        sqlx::query(
            "SELECT * FROM botQuotaHandovers WHERE oldAssignmentId=? AND state<>'rolledBack'",
        )
        .bind(old_id)
        .fetch_optional(self.pool())
        .await?
        .as_ref()
        .map(handover_from_row)
        .transpose()
    }

    /// True when Alera ended the Agent of this work and nothing took it over.
    pub async fn quota_handover_failed(&self, old_id: &str) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM botQuotaHandovers WHERE oldAssignmentId=? AND state='rolledBack')",
        )
        .bind(old_id)
        .fetch_one(self.pool())
        .await?)
    }

    /// The work that goes on for `id`, across handovers and continuations.
    pub async fn latest_successor(&self, id: &str) -> Result<String> {
        let mut id = id.to_owned();
        // A chain has at most two handovers between its continuations.
        for _ in 0..16 {
            let next = match self.quota_handover_of(&id).await? {
                Some(handover) => handover.new_assignment_id,
                None => self.newest_continuation(&id).await?,
            };
            if next == id {
                break;
            }
            id = next;
        }
        Ok(id)
    }

    /// A message written to work that has moved goes where the work went.
    /// False when the work has not moved.
    pub async fn retarget_handed_over_message(
        &self,
        message_id: &str,
        old_id: &str,
    ) -> Result<bool> {
        if self.quota_handover_of(old_id).await?.is_none() {
            return Ok(false);
        }
        let next = self.latest_successor(old_id).await?;
        let mut tx = self.begin_write().await?;
        let to = find(&mut tx, &next)
            .await?
            .context("Assignment not found")?;
        sqlx::query("UPDATE roomMessages SET targetId=?,targetName=? WHERE id=? AND targetKind='assignment' AND delivery='queued'")
            .bind(&next)
            .bind(&to.profile_name)
            .bind(message_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn quota_handovers_for_assignments(
        &self,
        ids: &[&str],
    ) -> Result<(
        std::collections::HashMap<String, BotQuotaHandover>,
        std::collections::HashMap<String, String>,
    )> {
        let mut by_old = std::collections::HashMap::new();
        let mut from_by_new = std::collections::HashMap::new();
        for id in ids {
            if let Some(handover) = self.quota_handover_of(id).await? {
                by_old.insert(handover.old_assignment_id.clone(), handover);
            }
            if let Some(old_id) = sqlx::query_scalar::<_, String>(
                "SELECT oldAssignmentId FROM botQuotaHandovers WHERE newAssignmentId=? AND state<>'rolledBack'",
            )
            .bind(id)
            .fetch_optional(self.pool())
            .await?
            {
                from_by_new.insert((*id).to_owned(), old_id);
            }
        }
        Ok((by_old, from_by_new))
    }

    pub async fn starting_quota_handovers(&self) -> Result<Vec<BotQuotaHandover>> {
        sqlx::query("SELECT * FROM botQuotaHandovers WHERE state='starting'")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(handover_from_row)
            .collect()
    }

    /// Atomically closes the old pause, creates the replacement assignment in
    /// the same workspace, copies requirements, and relinks todos, merge batch
    /// branches and queued messages. Returns `None` when the work may not move.
    pub async fn begin_quota_handover(
        &self,
        input: NewQuotaHandover,
        now: DateTime<Utc>,
    ) -> Result<Option<BotQuotaHandover>> {
        let mut tx = self.begin_write().await?;
        let Some(old) = movable(&mut tx, &input.old_assignment_id).await? else {
            return Ok(None);
        };
        let pause = sqlx::query("SELECT * FROM botQuotaPauses WHERE assignmentId=?")
            .bind(&old.id)
            .fetch_one(&mut *tx)
            .await?;
        let pause = pause_from_row(&pause)?;
        let row = sqlx::query("SELECT originBotId,rootId,userNamed FROM botAssignments WHERE id=?")
            .bind(&old.id)
            .fetch_one(&mut *tx)
            .await?;
        let origin_bot_id: Option<String> = row.try_get("originBotId")?;
        let chain_root_id: Option<String> = row.try_get("rootId")?;
        let user_named: i64 = row.try_get::<Option<i64>, _>("userNamed")?.unwrap_or(0);
        let (root_id, done_count) = chain(&mut tx, &old.id).await?;
        let at = format_timestamp(now);

        sqlx::query("UPDATE botQuotaPauses SET resumedAt=?,updatedAt=? WHERE assignmentId=? AND pauseEpoch=?")
            .bind(&at)
            .bind(&at)
            .bind(&old.id)
            .bind(pause.pause_epoch)
            .execute(&mut *tx)
            .await?;
        let reason = format!(
            "Quota exhausted; handed over to {}.",
            input.profile_name.chars().take(80).collect::<String>()
        );
        sqlx::query("UPDATE botAssignments SET lastError=?,updatedAt=? WHERE id=?")
            .bind(&reason)
            .bind(&at)
            .bind(&old.id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO botAssignments(id,botId,chatId,title,task,projectId,workspaceId,workspaceInstanceId,workspaceName,profileId,profileName,agentType,state,createdAt,updatedAt,originBotId,rootId,userNamed,workType) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'preparing',?,?,?,?,?,?)",
        )
        .bind(&input.new_assignment_id)
        .bind(&old.bot_id)
        .bind(&old.chat_id)
        .bind(&old.title)
        .bind(&input.new_task)
        .bind(&old.project_id)
        .bind(&old.workspace_id)
        .bind(&old.workspace_instance_id)
        .bind(&old.workspace_name)
        .bind(&input.profile_id)
        .bind(&input.profile_name)
        .bind(&input.agent_type)
        .bind(&at)
        .bind(&at)
        .bind(origin_bot_id.as_deref().unwrap_or(&old.bot_id))
        .bind(chain_root_id.as_deref().unwrap_or(&old.id))
        .bind(user_named)
        .bind(input.work_type.as_deref())
        .execute(&mut *tx)
        .await?;

        // Copy requirements and their statuses onto the new assignment.
        let requirements = sqlx::query(
            "SELECT position,text,messageId,state,note FROM botRequirements WHERE assignmentId=? ORDER BY position",
        )
        .bind(&old.id)
        .fetch_all(&mut *tx)
        .await?;
        for requirement in requirements {
            sqlx::query(
                "INSERT INTO botRequirements(id,assignmentId,position,text,messageId,state,note,createdAt,updatedAt) VALUES(?,?,?,?,?,?,?,?,?)",
            )
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(&input.new_assignment_id)
            .bind(requirement.try_get::<i64, _>("position")?)
            .bind(requirement.try_get::<String, _>("text")?)
            .bind(requirement.try_get::<Option<String>, _>("messageId")?)
            .bind(requirement.try_get::<String, _>("state")?)
            .bind(requirement.try_get::<Option<String>, _>("note")?)
            .bind(&at)
            .bind(&at)
            .execute(&mut *tx)
            .await?;
        }
        relink(
            &mut tx,
            &old.id,
            &input.new_assignment_id,
            &input.profile_name,
            &at,
        )
        .await?;

        sqlx::query(
            "INSERT OR REPLACE INTO botQuotaHandovers(oldAssignmentId,newAssignmentId,rootAssignmentId,handoverNumber,toProfileName,toAgentType,state,createdAt,updatedAt) VALUES(?,?,?,?,?,?,'starting',?,?)",
        )
        .bind(&old.id)
        .bind(&input.new_assignment_id)
        .bind(&root_id)
        .bind(done_count + 1)
        .bind(&input.profile_name)
        .bind(&input.agent_type)
        .bind(&at)
        .bind(&at)
        .execute(&mut *tx)
        .await?;
        let saved = sqlx::query("SELECT * FROM botQuotaHandovers WHERE oldAssignmentId=?")
            .bind(&old.id)
            .fetch_one(&mut *tx)
            .await?;
        let saved = handover_from_row(&saved)?;
        tx.commit().await?;
        Ok(Some(saved))
    }

    pub async fn complete_quota_handover(
        &self,
        old_assignment_id: &str,
        new_assignment_id: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE botQuotaHandovers SET state='done',updatedAt=? WHERE oldAssignmentId=? AND newAssignmentId=?",
        )
        .bind(format_timestamp(now))
        .bind(old_assignment_id)
        .bind(new_assignment_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Reverts a handover when launching the replacement definitely failed. The
    /// failed start was Alera's own attempt, so it neither counts against the
    /// Bot nor is told on its own.
    pub async fn rollback_quota_handover(
        &self,
        old_assignment_id: &str,
        new_assignment_id: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        let at = format_timestamp(now);
        let old = find(&mut tx, old_assignment_id)
            .await?
            .context("Assignment not found")?;
        let new = find(&mut tx, new_assignment_id).await?;
        sqlx::query(
            "UPDATE botQuotaHandovers SET state='rolledBack',updatedAt=? WHERE oldAssignmentId=? AND newAssignmentId=?",
        )
        .bind(&at)
        .bind(old_assignment_id)
        .bind(new_assignment_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE botQuotaPauses SET resumedAt=NULL,handoverNotifiedAt=?,updatedAt=? WHERE assignmentId=?",
        )
        .bind(&at)
        .bind(&at)
        .bind(old_assignment_id)
        .execute(&mut *tx)
        .await?;
        // The old work no longer reads as handed over: nothing took it.
        let name = new.as_ref().map_or("another Agent", |new| &new.profile_name);
        let reason = format!(
            "Quota exhausted. The handover to {} did not start, and the original Agent had already been ended.",
            name.chars().take(80).collect::<String>()
        );
        sqlx::query("UPDATE botAssignments SET lastError=?,updatedAt=? WHERE id=?")
            .bind(&reason)
            .bind(&at)
            .bind(old_assignment_id)
            .execute(&mut *tx)
            .await?;
        relink(
            &mut tx,
            new_assignment_id,
            old_assignment_id,
            &old.profile_name,
            &at,
        )
        .await?;
        match new.map(|new| new.state) {
            Some(BotAssignmentState::Failed) => forget_one_failure(&mut tx, &old.bot_id).await?,
            Some(BotAssignmentState::Preparing) => {
                sqlx::query("UPDATE botAssignments SET state='failed',updatedAt=? WHERE id=?")
                    .bind(&at)
                    .bind(new_assignment_id)
                    .execute(&mut *tx)
                    .await?;
            }
            _ => {}
        }
        sqlx::query("UPDATE botWakes SET state='consumed' WHERE assignmentId=? AND state='queued'")
            .bind(new_assignment_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Claims the one automatic resume of this pause and queues its message in
    /// one transaction, so a crash cannot close the pause without the message.
    pub async fn claim_and_post_quota_resume(
        &self,
        item: &BotAssignment,
        pause_epoch: i64,
        bot_name: &str,
        text: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<RoomMessage>> {
        let mut tx = self.begin_write().await?;
        let at = format_timestamp(now);
        let claimed = sqlx::query(
            "UPDATE botQuotaPauses SET resumedAt=?,consecutiveAutoResumes=consecutiveAutoResumes+1,updatedAt=? WHERE assignmentId=? AND pauseEpoch=? AND resumedAt IS NULL AND limitReachedAt IS NULL AND consecutiveAutoResumes<?",
        )
        .bind(&at)
        .bind(&at)
        .bind(&item.id)
        .bind(pause_epoch)
        .bind(MAX_CONSECUTIVE_AUTO_RESUMES)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if claimed != 1 {
            return Ok(None);
        }
        let message = insert_instruction(&mut tx, bot_name, item, text, None, None, now).await?;
        sqlx::query("UPDATE botQuotaPauses SET resumeMessageId=? WHERE assignmentId=?")
            .bind(&message.id)
            .bind(&item.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Some(message))
    }
}
