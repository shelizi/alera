//! Agents a Bot follows although it did not start them. They are assignments
//! too, so the Bot is told about them and can write to them the same way. They
//! take no slot and keep no worktree busy, because the user runs them.
use super::{
    bot_assignment_models::{BotAssignment, BotAssignmentState, NewBotAssignment},
    bot_assignment_store::{excerpt, find, insert},
    bot_requirement_store::add_requirement,
    bot_wake_store::to_column,
    management_bot_store::bots_in,
    room_store::{find as find_message, prune, RoomDelivery, RoomMessage},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};

/// The profile of an Agent that no profile of the Bot started.
pub const FOLLOWED_AGENT: &str = "followed";
const MAX_FOLLOWED: i64 = 20;

/// The exact Terminal process that is followed, and what it did last.
#[derive(Clone, Debug)]
pub struct FollowedTerminal {
    pub tab_id: String,
    pub session_id: String,
    pub session_instance: u64,
    /// The last answer of an Agent that is idle now.
    pub finished: Option<Option<String>>,
}

impl BotAssignment {
    pub fn is_followed(&self) -> bool {
        self.profile_id == FOLLOWED_AGENT
    }
}

impl RuntimeStore {
    /// Nothing is posted and nobody is told, because the Bot asked for it in
    /// its own turn. Following the same Agent again changes nothing.
    pub async fn follow_agent(
        &self,
        new: NewBotAssignment,
        terminal: FollowedTerminal,
        now: DateTime<Utc>,
    ) -> Result<BotAssignment> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let bots = bots_in(&mut tx).await?;
        if !bots
            .bot(&new.bot_id)
            .is_some_and(|bot| !bot.archived && bot.session_ids.contains(&new.chat_id))
        {
            bail!("Bot not found");
        }
        let known: Option<String> = sqlx::query_scalar("SELECT id FROM botAssignments WHERE sessionId=? AND sessionInstance=? AND state IN ('preparing','running','needsInput','reported','stopped','uncertain') ORDER BY createdAt DESC LIMIT 1")
            .bind(&terminal.session_id).bind(terminal.session_instance as i64)
            .fetch_optional(&mut *tx).await?;
        if let Some(known) = known {
            let known = find(&mut tx, &known)
                .await?
                .context("Assignment not found")?;
            if known.bot_id == new.bot_id {
                return Ok(known);
            }
            bail!("Another Bot or the user already gave this Agent its work");
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM botAssignments WHERE botId=? AND profileId=? AND state IN ('running','needsInput','reported')")
            .bind(&new.bot_id).bind(FOLLOWED_AGENT).fetch_one(&mut *tx).await?;
        if count >= MAX_FOLLOWED {
            bail!("A Bot can follow {MAX_FOLLOWED} Agents. Stop following one of them first");
        }
        let new = NewBotAssignment {
            profile_id: FOLLOWED_AGENT.into(),
            ..new
        };
        let id = insert(&mut tx, &new, now).await?.id;
        let (state, report) = match &terminal.finished {
            None => (BotAssignmentState::Running, None),
            Some(report) => (BotAssignmentState::Reported, report.as_deref()),
        };
        let (report, truncated) = excerpt(report.unwrap_or_default());
        sqlx::query("UPDATE botAssignments SET tabId=?,sessionId=?,sessionInstance=?,state=?,report=?,reportTruncated=? WHERE id=?")
            .bind(&terminal.tab_id).bind(&terminal.session_id)
            .bind(terminal.session_instance as i64).bind(to_column(state)?)
            .bind(Some(report).filter(|text| !text.is_empty())).bind(truncated).bind(&id)
            .execute(&mut *tx).await?;
        let stored = find(&mut tx, &id).await?.context("Assignment not found")?;
        tx.commit().await?;
        Ok(stored)
    }

    /// The Agent itself goes on. What was posted about it stays.
    pub async fn unfollow_agent(&self, bot: &str, id: &str) -> Result<bool> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let removed =
            sqlx::query("DELETE FROM botAssignments WHERE id=? AND botId=? AND profileId=?")
                .bind(id)
                .bind(bot)
                .bind(FOLLOWED_AGENT)
                .execute(&mut *tx)
                .await?
                .rows_affected()
                == 1;
        if removed {
            sqlx::query(
                "UPDATE roomQuestions SET closedAt=? WHERE assignmentId=? AND closedAt IS NULL",
            )
            .bind(format_timestamp(Utc::now()))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(removed)
    }

    /// Everyone sees in the group chat what a Bot tells its worker.
    pub async fn post_bot_instruction(
        &self,
        bot_name: &str,
        item: &BotAssignment,
        text: &str,
        about: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<RoomMessage> {
        let id = uuid::Uuid::new_v4().to_string();
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorId,authorName,text,replyTo,targetKind,targetId,targetName,delivery,createdAt) VALUES(?,?,?,'bot',?,?,?,?,'assignment',?,?,?,?)")
            .bind(&id).bind(&item.project_id).bind(&item.workspace_id).bind(&item.bot_id)
            .bind(bot_name).bind(text).bind(about).bind(&item.id).bind(&item.profile_name)
            .bind(to_column(RoomDelivery::Queued)?).bind(format_timestamp(now))
            .execute(&mut *tx).await?;
        add_requirement(&mut tx, &item.id, text, Some(&id), now).await?;
        prune(&mut tx, Some(&item.project_id)).await?;
        let stored = find_message(&mut tx, &id)
            .await?
            .context("Room message was not stored")?;
        tx.commit().await?;
        Ok(stored)
    }
}
