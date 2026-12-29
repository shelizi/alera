//! Work whose conversation was opened again, maybe in another tab.
use super::{
    bot_assignment_models::BotAssignment, bot_assignment_store::assignment,
    bot_followed_store::FOLLOWED_AGENT, store::format_timestamp, RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};

/// The ID an Agent itself gave its conversation. The one of the assignment
/// belongs to a tab, so it does not survive a resume in another one.
pub(super) const ASSIGNMENT_CONVERSATION_TABLE: &str =
    "CREATE TABLE IF NOT EXISTS assignmentConversations (
    assignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
    nativeId TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_assignment_conversations_native ON assignmentConversations(nativeId);";

impl RuntimeStore {
    /// Nothing is stored when it is known already.
    pub async fn keep_native_conversation(&self, id: &str, native: &str) -> Result<()> {
        sqlx::query("INSERT INTO assignmentConversations(assignmentId,nativeId) VALUES(?,?) ON CONFLICT(assignmentId) DO UPDATE SET nativeId=excluded.nativeId WHERE nativeId<>excluded.nativeId")
            .bind(id)
            .bind(native)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Returns the stored native provider session UUID for an assignment, if recorded.
    pub async fn assignment_native_conversation(&self, id: &str) -> Result<Option<String>> {
        Ok(
            sqlx::query_scalar("SELECT nativeId FROM assignmentConversations WHERE assignmentId=?")
                .bind(id)
                .fetch_optional(self.pool())
                .await?,
        )
    }

    /// The newest work of one conversation, whatever its state. Work from before
    /// the native ID was kept is only found in the tab it had.
    pub async fn bot_assignment_of_conversation(
        &self,
        agent: &str,
        conversation: &str,
        native: &str,
    ) -> Result<Option<BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE agentType=? AND (conversationId=? OR id IN (SELECT assignmentId FROM assignmentConversations WHERE nativeId=?)) ORDER BY createdAt DESC,rowid DESC LIMIT 1")
            .bind(agent)
            .bind(conversation)
            .bind(native)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(assignment)
            .transpose()
    }

    /// Work of this Agent in a worktree from before the native ID was kept.
    pub async fn work_without_conversation(
        &self,
        agent: &str,
        workspace: &str,
    ) -> Result<Vec<BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE agentType=? AND workspaceId=? AND profileId<>? AND state IN ('reported','stopped','lost','accepted') AND id NOT IN (SELECT assignmentId FROM assignmentConversations)")
            .bind(agent)
            .bind(workspace)
            .bind(FOLLOWED_AGENT)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(assignment)
            .collect()
    }

    /// Moves work to the Terminal its conversation goes on in. A report stays
    /// as it is and is not told again; only a further turn is news. What was
    /// accepted only learns where it goes on. The state
    /// is checked once more, because the user may have decided meanwhile.
    pub async fn move_bot_assignment(
        &self,
        id: &str,
        tab: &str,
        session: &str,
        instance: u64,
        conversation: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let moved = sqlx::query("UPDATE botAssignments SET tabId=?,sessionId=?,sessionInstance=?,conversationId=?,waitingSince=NULL,updatedAt=CASE state WHEN 'accepted' THEN updatedAt ELSE ? END,state=CASE state WHEN 'lost' THEN 'stopped' ELSE state END,lastError=CASE state WHEN 'lost' THEN NULL ELSE lastError END WHERE id=? AND state IN ('reported','stopped','lost','accepted')")
            .bind(tab)
            .bind(session)
            .bind(instance as i64)
            .bind(conversation)
            .bind(format_timestamp(now))
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
        if moved {
            // It is open again, so there is nothing left to reopen.
            sqlx::query("DELETE FROM closedAssignmentTabs WHERE assignmentId=?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(moved)
    }
}
