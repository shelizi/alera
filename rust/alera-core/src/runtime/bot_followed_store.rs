//! Agents a Bot follows although it did not start them. They are assignments
//! too, so the Bot is told about them and can write to them the same way. They
//! take no slot and keep no worktree busy, because the user runs them.
use super::{
    bot_assignment_models::{
        BotAssignment, BotAssignmentState, NewBotAssignment, USER_ASSIGNMENTS,
    },
    bot_assignment_report_store::{delete_reports_for_assignment, save_report},
    bot_assignment_store::{excerpt, find, insert},
    bot_requirement_store::add_requirement,
    bot_wake_store::to_column,
    management_bot_store::bots_in,
    room_store::{find as find_message, RoomDelivery, RoomMessage},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use sqlx::SqliteConnection;

/// The profile of an Agent that no profile of the Bot started.
pub const FOLLOWED_AGENT: &str = "followed";
const MAX_FOLLOWED: i64 = 20;

/// The exact Terminal process that is followed, and what it did last.
#[derive(Clone, Debug)]
pub struct FollowedTerminal {
    pub tab_id: String,
    pub session_id: String,
    pub session_instance: u64,
    /// The conversation in this Terminal, and the ID the Agent itself gave it.
    /// With both it is still followed after it was closed and opened again.
    pub conversation_id: Option<String>,
    pub native_id: Option<String>,
    pub activity: FollowedActivity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FollowedActivity {
    Working,
    /// Idle, with its last answer.
    Finished(Option<String>),
    /// It has not said anything in this Terminal yet.
    Silent,
}

impl BotAssignment {
    pub fn is_followed(&self) -> bool {
        self.profile_id == FOLLOWED_AGENT
    }

    /// None when it is about no project, which only work of a Bot can be.
    pub fn project(&self) -> Option<&str> {
        Some(self.project_id.as_str()).filter(|id| !id.is_empty())
    }
}

impl RuntimeStore {
    /// Nothing is posted and nobody is told, because the Bot asked for it in
    /// its own turn, or the user did. Following the same Agent again changes
    /// nothing, except that a Bot may take over what the user follows.
    pub async fn follow_agent(
        &self,
        new: NewBotAssignment,
        terminal: FollowedTerminal,
        now: DateTime<Utc>,
    ) -> Result<BotAssignment> {
        let mut tx = self.begin_write().await?;
        let by_user = new.bot_id == USER_ASSIGNMENTS;
        let bots = bots_in(&mut tx).await?;
        if !by_user
            && !bots
                .bot(&new.bot_id)
                .is_some_and(|bot| !bot.archived && bot.session_ids.contains(&new.chat_id))
        {
            bail!("Bot not found");
        }
        // Another conversation in the same Terminal is other work.
        let known: Option<String> = sqlx::query_scalar("SELECT id FROM botAssignments WHERE sessionId=?1 AND sessionInstance=?2 AND state IN ('preparing','running','needsInput','reported','stopped','uncertain','accepted') AND (conversationId IS NULL OR ?3 IS NULL OR conversationId=?3) ORDER BY createdAt DESC,rowid DESC LIMIT 1")
            .bind(&terminal.session_id).bind(terminal.session_instance as i64)
            .bind(&terminal.conversation_id)
            .fetch_optional(&mut *tx).await?;
        if let Some(known) = known {
            let known = find(&mut tx, &known)
                .await?
                .context("Assignment not found")?;
            // The user only asks to hear of it, which is so already.
            if by_user || known.bot_id == new.bot_id {
                return Ok(known);
            }
            if known.bot_id == USER_ASSIGNMENTS && known.is_followed() {
                sqlx::query("UPDATE botAssignments SET botId=?,chatId=? WHERE id=?")
                    .bind(&new.bot_id)
                    .bind(&new.chat_id)
                    .bind(&known.id)
                    .execute(&mut *tx)
                    .await?;
                let taken = find(&mut tx, &known.id)
                    .await?
                    .context("Assignment not found")?;
                tx.commit().await?;
                return Ok(taken);
            }
            bail!("Another Bot or the user already gave this Agent its work");
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM botAssignments WHERE botId=? AND profileId=? AND state IN ('running','needsInput','reported')")
            .bind(&new.bot_id).bind(FOLLOWED_AGENT).fetch_one(&mut *tx).await?;
        if count >= MAX_FOLLOWED {
            bail!("{MAX_FOLLOWED} Agents can be followed at the same time. Stop following one of them first");
        }
        let new = NewBotAssignment {
            profile_id: FOLLOWED_AGENT.into(),
            ..new
        };
        let id = insert(&mut tx, &new, now).await?.id;
        let (state, report) = match &terminal.activity {
            FollowedActivity::Working => (BotAssignmentState::Running, None),
            FollowedActivity::Finished(report) => (BotAssignmentState::Reported, report.as_deref()),
            FollowedActivity::Silent => (BotAssignmentState::Stopped, None),
        };
        let raw_report = report.unwrap_or_default();
        let (report, truncated) = excerpt(raw_report);
        save_report(&mut tx, &id, 0, raw_report, now).await?;
        sqlx::query("UPDATE botAssignments SET tabId=?,sessionId=?,sessionInstance=?,conversationId=?,state=?,report=?,reportTruncated=? WHERE id=?")
            .bind(&terminal.tab_id).bind(&terminal.session_id)
            .bind(terminal.session_instance as i64).bind(&terminal.conversation_id)
            .bind(to_column(state)?)
            .bind(Some(report).filter(|text| !text.is_empty())).bind(truncated).bind(&id)
            .execute(&mut *tx).await?;
        if let Some(native) = &terminal.native_id {
            sqlx::query("INSERT INTO assignmentConversations(assignmentId,nativeId) VALUES(?,?)")
                .bind(&id)
                .bind(native)
                .execute(&mut *tx)
                .await?;
        }
        let stored = find(&mut tx, &id).await?.context("Assignment not found")?;
        tx.commit().await?;
        Ok(stored)
    }

    /// The Agent itself goes on. What was posted about it stays.
    /// `bot` is None for the user, who may end what any Bot follows.
    pub async fn unfollow_agent(&self, bot: Option<&str>, id: &str) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        // What was accepted before goes too, or the next turn would be told.
        let gone: Vec<String> = sqlx::query_scalar("WITH RECURSIVE earlier(id) AS (SELECT id FROM botAssignments WHERE id=?1 AND profileId=?3 AND (?2 IS NULL OR botId=?2) UNION SELECT previousId FROM assignmentContinuations JOIN earlier ON assignmentId=earlier.id) SELECT id FROM earlier")
            .bind(id)
            .bind(bot)
            .bind(FOLLOWED_AGENT)
            .fetch_all(&mut *tx)
            .await?;
        let removed = !gone.is_empty();
        for id in &gone {
            delete_reports_for_assignment(&mut tx, id).await?;
            sqlx::query("DELETE FROM botAssignments WHERE id=? AND profileId=?")
                .bind(id)
                .bind(FOLLOWED_AGENT)
                .execute(&mut *tx)
                .await?;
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
        self.post_bot_instruction_with_dispatch_note(bot_name, item, text, about, None, now)
            .await
    }

    pub async fn post_bot_instruction_with_dispatch_note(
        &self,
        bot_name: &str,
        item: &BotAssignment,
        text: &str,
        about: Option<&str>,
        dispatch_note: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<RoomMessage> {
        let mut tx = self.begin_write().await?;
        let stored =
            insert_instruction(&mut tx, bot_name, item, text, about, dispatch_note, now).await?;
        tx.commit().await?;
        Ok(stored)
    }
}

/// One instruction of a Bot to its worker, inside the caller's transaction.
pub(super) async fn insert_instruction(
    connection: &mut SqliteConnection,
    bot_name: &str,
    item: &BotAssignment,
    text: &str,
    about: Option<&str>,
    dispatch_note: Option<&str>,
    now: DateTime<Utc>,
) -> Result<RoomMessage> {
    let id = uuid::Uuid::new_v4().to_string();
    let mut text = std::borrow::Cow::Borrowed(text);
    if let Some(note) = dispatch_note {
        // Continuations keep the same conversation. A queued or uncertain
        // delivery owns the note until it is known to have failed.
        let root: String = sqlx::query_scalar(
            "WITH RECURSIVE chain(id,depth) AS (
                SELECT ?,0 UNION ALL SELECT c.previousId,depth+1
                FROM assignmentContinuations c JOIN chain ON c.assignmentId=chain.id
             ) SELECT id FROM chain ORDER BY depth DESC LIMIT 1",
        )
        .bind(&item.id)
        .fetch_one(&mut *connection)
        .await?;
        let claimed = sqlx::query(
            "INSERT INTO assignmentDispatchNotes(assignmentId,messageId) VALUES (?,?)
             ON CONFLICT(assignmentId) DO UPDATE SET messageId=excluded.messageId
             WHERE EXISTS (SELECT 1 FROM roomMessages WHERE id=assignmentDispatchNotes.messageId
                           AND delivery IN ('failed','cancelled'))",
        )
        .bind(root)
        .bind(&id)
        .execute(&mut *connection)
        .await?
        .rows_affected()
            > 0;
        if claimed {
            text = format!("{text}\n\nProject dispatch instructions:\n{note}").into();
        }
    }
    sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorId,authorName,text,replyTo,targetKind,targetId,targetName,delivery,createdAt) VALUES(?,NULLIF(?,''),NULLIF(?,''),'bot',?,?,?,?,'assignment',?,?,?,?)")
        .bind(&id).bind(&item.project_id).bind(&item.workspace_id).bind(&item.bot_id)
        .bind(bot_name).bind(text.as_ref()).bind(about).bind(&item.id).bind(&item.profile_name)
        .bind(to_column(RoomDelivery::Queued)?).bind(format_timestamp(now))
        .execute(&mut *connection).await?;
    add_requirement(&mut *connection, &item.id, text.as_ref(), Some(&id), now).await?;
    let stored = find_message(&mut *connection, &id)
        .await?
        .context("Room message was not stored")?;
    Ok(stored)
}
