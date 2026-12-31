//! A branch merge that has not ended. The row lets the next Host say how the
//! merge of an ended one came out, and removing it queues the word to the lead
//! in the same transaction, so that word is sent once.
use super::{
    bot_reminder_store::{insert_reminder, BotReminderKind},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::Row;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeRunRecord {
    pub id: String,
    pub batch_id: String,
    pub branch: String,
    pub integration_branch: String,
    pub repository_path: String,
    /// The tip of the branch when the merge was asked for.
    pub source_commit: String,
    pub bot_id: String,
    pub chat_id: String,
    pub started_at: DateTime<Utc>,
}

impl RuntimeStore {
    pub async fn save_merge_run(&self, run: &MergeRunRecord) -> Result<()> {
        sqlx::query("INSERT OR REPLACE INTO mergeBatchRuns(id,batchId,branch,integrationBranch,repositoryPath,sourceCommit,botId,chatId,startedAt) VALUES(?,?,?,?,?,?,?,?,?)")
            .bind(&run.id).bind(&run.batch_id).bind(&run.branch).bind(&run.integration_branch)
            .bind(&run.repository_path).bind(&run.source_commit).bind(&run.bot_id)
            .bind(&run.chat_id).bind(format_timestamp(run.started_at))
            .execute(self.pool()).await?;
        Ok(())
    }

    pub async fn merge_runs(&self) -> Result<Vec<MergeRunRecord>> {
        sqlx::query("SELECT * FROM mergeBatchRuns ORDER BY startedAt,rowid")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(|row| {
                Ok(MergeRunRecord {
                    id: row.try_get("id")?,
                    batch_id: row.try_get("batchId")?,
                    branch: row.try_get("branch")?,
                    integration_branch: row.try_get("integrationBranch")?,
                    repository_path: row.try_get("repositoryPath")?,
                    source_commit: row.try_get("sourceCommit")?,
                    bot_id: row.try_get("botId")?,
                    chat_id: row.try_get("chatId")?,
                    started_at: parse_timestamp(&row.try_get::<String, _>("startedAt")?),
                })
            })
            .collect()
    }

    /// `notice` is the title and body of what the lead is told.
    pub async fn finish_merge_run(
        &self,
        run: &MergeRunRecord,
        notice: Option<(&str, &str)>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        let removed = sqlx::query("DELETE FROM mergeBatchRuns WHERE id=?")
            .bind(&run.id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if let (1, Some((title, body))) = (removed, notice) {
            insert_reminder(
                &mut tx,
                BotReminderKind::MergeBatch,
                &run.batch_id,
                &format!("merge:{}", run.id),
                &run.bot_id,
                &run.chat_id,
                title,
                body,
                now,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
