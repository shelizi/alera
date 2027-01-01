//! Which weekly quotas the lead was already asked to use up. A quota is
//! mentioned at most twice until its reset, also when the Host was restarted.
//! The reminder itself is a row of `quotaThresholdAlerts`.
use super::{store::format_timestamp, QuotaPeriodKey, RuntimeStore};
use anyhow::Result;
use chrono::{DateTime, Utc};
use uuid::Uuid;

pub(super) const QUOTA_USE_UP_SCHEMA: &[&str] =
    &["CREATE TABLE IF NOT EXISTS quotaUseUpReminders (
        agent TEXT NOT NULL,
        accountKey TEXT NOT NULL,
        periodLabel TEXT NOT NULL,
        resetsAt INTEGER NOT NULL,
        told INTEGER NOT NULL,
        PRIMARY KEY (agent, accountKey, periodLabel)
    );"];

const USE_UP: &str = "useUp:";
/// A provider may correct the time of a reset. A week has only one, so times
/// this close are the same one.
const SAME_RESET_MS: i64 = 12 * 60 * 60 * 1000;

impl super::QuotaThresholdAlert {
    pub fn is_use_up(&self) -> bool {
        self.dedupe_key.starts_with(USE_UP)
    }
}

fn prefix(key: &QuotaPeriodKey) -> String {
    format!(
        "{USE_UP}{}:{}:{}:",
        key.agent, key.account_key, key.period_label
    )
}

pub struct NewQuotaUseUp<'a> {
    pub bot_id: &'a str,
    pub chat_id: &'a str,
    /// Milliseconds since the epoch.
    pub resets_at: i64,
    /// 1 for the first reminder and 2 for the last one.
    pub stage: i64,
    pub body: &'a str,
}

impl RuntimeStore {
    /// How many reminders this reset has had, and the time under which it is
    /// known.
    async fn quota_use_up_told(
        &self,
        key: &QuotaPeriodKey,
        resets_at: i64,
    ) -> Result<Option<(i64, i64)>> {
        let known: Option<(i64, i64)> = sqlx::query_as(
            "SELECT resetsAt,told FROM quotaUseUpReminders WHERE agent=? AND accountKey=? AND periodLabel=?",
        )
        .bind(&key.agent)
        .bind(&key.account_key)
        .bind(&key.period_label)
        .fetch_optional(self.pool())
        .await?;
        Ok(known.filter(|(known, _)| (known - resets_at).abs() <= SAME_RESET_MS))
    }

    /// Returns whether a reminder was queued. One that still waits is replaced,
    /// so the lead reads only the newest figures.
    pub async fn queue_quota_use_up(
        &self,
        key: &QuotaPeriodKey,
        new: NewQuotaUseUp<'_>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let known = self.quota_use_up_told(key, new.resets_at).await?;
        if known.is_some_and(|(_, told)| told >= new.stage) {
            return Ok(false);
        }
        let resets_at = known.map_or(new.resets_at, |(at, _)| at);
        let prefix = prefix(key);
        let mut tx = self.begin_write().await?;
        sqlx::query(
            "DELETE FROM quotaThresholdAlerts WHERE state='queued' AND substr(dedupeKey,1,length(?1))=?1",
        )
        .bind(&prefix)
        .execute(&mut *tx)
        .await?;
        let queued = sqlx::query(
            "INSERT OR IGNORE INTO quotaThresholdAlerts(id,botId,chatId,dedupeKey,body,state,createdAt) VALUES(?,?,?,?,?,'queued',?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(new.bot_id)
        .bind(new.chat_id)
        .bind(format!("{prefix}{resets_at}:{}", new.stage))
        .bind(new.body)
        .bind(format_timestamp(now))
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        sqlx::query(
            "INSERT INTO quotaUseUpReminders(agent,accountKey,periodLabel,resetsAt,told) VALUES(?,?,?,?,?) ON CONFLICT(agent,accountKey,periodLabel) DO UPDATE SET resetsAt=excluded.resetsAt,told=excluded.told",
        )
        .bind(&key.agent)
        .bind(&key.account_key)
        .bind(&key.period_label)
        .bind(resets_at)
        .bind(new.stage)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(queued)
    }

    /// Drops a reminder that was not sent before it stopped being true. It was
    /// never told, so it does not count.
    pub async fn drop_queued_quota_use_up(&self, key: &QuotaPeriodKey) -> Result<()> {
        let waits: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM quotaThresholdAlerts WHERE state='queued' AND substr(dedupeKey,1,length(?1))=?1)",
        )
        .bind(prefix(key))
        .fetch_one(self.pool())
        .await?;
        if !waits {
            return Ok(());
        }
        let mut tx = self.begin_write().await?;
        let dropped = sqlx::query(
            "DELETE FROM quotaThresholdAlerts WHERE state='queued' AND substr(dedupeKey,1,length(?1))=?1",
        )
        .bind(prefix(key))
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if dropped > 0 {
            sqlx::query(
                "UPDATE quotaUseUpReminders SET told=told-1 WHERE agent=? AND accountKey=? AND periodLabel=?",
            )
            .bind(&key.agent)
            .bind(&key.account_key)
            .bind(&key.period_label)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * 60 * 1000;

    #[tokio::test]
    async fn a_reset_is_mentioned_twice_at_most() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let now = Utc::now();
        let key = QuotaPeriodKey {
            agent: "claude".into(),
            account_key: "default".into(),
            period_label: "Weekly".into(),
        };
        let queue = async |resets_at: i64, stage: i64| {
            let new = NewQuotaUseUp {
                bot_id: "lead",
                chat_id: "chat",
                resets_at,
                stage,
                body: "Use it",
            };
            store.queue_quota_use_up(&key, new, now).await.unwrap()
        };
        let send = async || {
            let waiting = store.queued_quota_threshold_alerts().await.unwrap();
            assert_eq!(waiting.len(), 1);
            assert!(waiting[0].is_use_up() && !waiting[0].is_recovery());
            let ids = [waiting[0].id.clone()];
            store.claim_quota_threshold_alerts(&ids, now).await.unwrap();
            let done = store.finish_quota_threshold_alerts(&ids, true);
            done.await.unwrap();
        };
        let reset = 1000 * HOUR;
        assert!(queue(reset, 1).await);
        // Not true any more before it was sent, and then true again.
        store.drop_queued_quota_use_up(&key).await.unwrap();
        assert!(queue(reset, 1).await);
        send().await;
        // Nothing waits, so nothing is taken back.
        store.drop_queued_quota_use_up(&key).await.unwrap();
        assert!(!queue(reset, 1).await);
        // The provider corrected the time a little.
        assert!(!queue(reset + HOUR, 1).await);
        assert!(queue(reset + HOUR, 2).await);
        send().await;
        assert!(!queue(reset, 2).await);
        assert!(!queue(reset, 1).await);

        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let new = |resets_at| NewQuotaUseUp {
            bot_id: "lead",
            chat_id: "chat",
            resets_at,
            stage: 2,
            body: "Use it",
        };
        assert!(!store
            .queue_quota_use_up(&key, new(reset), now)
            .await
            .unwrap());
        // The next week.
        assert!(store
            .queue_quota_use_up(&key, new(reset + 168 * HOUR), now)
            .await
            .unwrap());
    }
}
