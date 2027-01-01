//! What the Host remembers of a quota period until its reset, so that the lead
//! hears once that the Agent has quota again, also after a restart.
//! The reminder itself is a row of `quotaThresholdAlerts`.
use super::{
    bot_quota_pause_store::BotQuotaPauseKind,
    bot_wake_store::from_column,
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use uuid::Uuid;

pub(super) const QUOTA_RECOVERY_SCHEMA: &[&str] =
    &["CREATE TABLE IF NOT EXISTS quotaRecoveryWatches (
        agent TEXT NOT NULL,
        accountKey TEXT NOT NULL,
        periodLabel TEXT NOT NULL,
        resetsAt INTEGER NOT NULL,
        lowestRemaining REAL NOT NULL,
        lastRemaining REAL,
        PRIMARY KEY (agent, accountKey, periodLabel)
    );"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaPeriodKey {
    pub agent: String,
    pub account_key: String,
    pub period_label: String,
}

const RECOVERED: &str = "recovered:";

impl super::QuotaThresholdAlert {
    pub fn is_recovery(&self) -> bool {
        self.dedupe_key.starts_with(RECOVERED)
    }

    pub fn is_unconfirmed_recovery(&self) -> bool {
        self.is_recovery()
            && self.dedupe_key.rsplit(':').nth(1) == Some(QuotaPeriodKey::UNCONFIRMED_RESET)
    }
}

impl QuotaPeriodKey {
    /// Reserved period label for notices based on a worker's stated reset time.
    pub const UNCONFIRMED_RESET: &str = "@pause";

    /// Begins the dedupe key of every recovery reminder of this account.
    fn account_prefix(agent: &str, account_key: &str) -> String {
        format!("{RECOVERED}{agent}:{account_key}:")
    }

    fn prefix(&self) -> String {
        format!(
            "{}{}:",
            Self::account_prefix(&self.agent, &self.account_key),
            self.period_label
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuotaPeriodCycle {
    /// Milliseconds since the epoch. Zero is a watch for a rolling period.
    pub resets_at: i64,
    /// The least that was left in this cycle.
    pub lowest_remaining: f64,
    pub last_remaining: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuotaRecoveryWatch {
    pub key: QuotaPeriodKey,
    pub cycle: QuotaPeriodCycle,
}

pub struct NewQuotaRecoveryAlert<'a> {
    pub bot_id: &'a str,
    pub chat_id: &'a str,
    /// The reset that was reached. Each is told once.
    pub reset_at: i64,
    pub body: &'a str,
}

/// An Agent that stopped at its quota and named the time of its reset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaPauseReset {
    pub agent_type: String,
    pub kind: BotQuotaPauseKind,
    pub stopped_at: DateTime<Utc>,
    pub resets_at: DateTime<Utc>,
}

impl RuntimeStore {
    pub async fn quota_recovery_watches(&self) -> Result<Vec<QuotaRecoveryWatch>> {
        let rows: Vec<(String, String, String, i64, f64, Option<f64>)> = sqlx::query_as(
            "SELECT agent,accountKey,periodLabel,resetsAt,lowestRemaining,lastRemaining FROM quotaRecoveryWatches",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(
                    agent,
                    account_key,
                    period_label,
                    resets_at,
                    lowest_remaining,
                    last_remaining,
                )| {
                    QuotaRecoveryWatch {
                        key: QuotaPeriodKey {
                            agent,
                            account_key,
                            period_label,
                        },
                        cycle: QuotaPeriodCycle {
                            resets_at,
                            lowest_remaining,
                            last_remaining,
                        },
                    }
                },
            )
            .collect())
    }

    /// Stores where a period is now together with the reminder about the reset
    /// it went through. Without a cycle, nothing is left to wait for. Returns
    /// whether a reminder was queued.
    pub async fn save_quota_recovery(
        &self,
        key: &QuotaPeriodKey,
        cycle: Option<QuotaPeriodCycle>,
        alert: Option<NewQuotaRecoveryAlert<'_>>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        match cycle {
            Some(cycle) => {
                sqlx::query(
                    "INSERT INTO quotaRecoveryWatches(agent,accountKey,periodLabel,resetsAt,lowestRemaining,lastRemaining) VALUES(?,?,?,?,?,?) ON CONFLICT(agent,accountKey,periodLabel) DO UPDATE SET resetsAt=excluded.resetsAt,lowestRemaining=excluded.lowestRemaining,lastRemaining=excluded.lastRemaining",
                )
                .bind(&key.agent)
                .bind(&key.account_key)
                .bind(&key.period_label)
                .bind(cycle.resets_at)
                .bind(cycle.lowest_remaining)
                .bind(cycle.last_remaining)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query(
                    "DELETE FROM quotaRecoveryWatches WHERE agent=? AND accountKey=? AND periodLabel=?",
                )
                .bind(&key.agent)
                .bind(&key.account_key)
                .bind(&key.period_label)
                .execute(&mut *tx)
                .await?;
            }
        }
        let mut queued = false;
        if let Some(alert) = alert {
            let prefix = key.prefix();
            // An older reset that the lead has not heard of yet is outdated.
            sqlx::query(
                "DELETE FROM quotaThresholdAlerts WHERE state='queued' AND substr(dedupeKey,1,length(?1))=?1",
            )
            .bind(&prefix)
            .execute(&mut *tx)
            .await?;
            queued = sqlx::query(
                "INSERT OR IGNORE INTO quotaThresholdAlerts(id,botId,chatId,dedupeKey,body,state,createdAt) VALUES(?,?,?,?,?,'queued',?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(alert.bot_id)
            .bind(alert.chat_id)
            .bind(format!("{prefix}{}", alert.reset_at.div_euclid(60_000)))
            .bind(alert.body)
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?
            .rows_affected()
                == 1;
        }
        tx.commit().await?;
        Ok(queued)
    }

    /// Drops reminders that were not sent before the quota was used up again.
    pub async fn drop_queued_quota_recoveries(&self, agent: &str, account_key: &str) -> Result<()> {
        sqlx::query(
            "DELETE FROM quotaThresholdAlerts WHERE state='queued' AND substr(dedupeKey,1,length(?1))=?1",
        )
        .bind(QuotaPeriodKey::account_prefix(agent, account_key))
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn open_quota_pause_resets(&self) -> Result<Vec<QuotaPauseReset>> {
        let rows: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT a.agentType,p.kind,p.stoppedAt,p.resetsAt FROM botQuotaPauses p JOIN botAssignments a ON a.id=p.assignmentId WHERE p.resumedAt IS NULL AND p.resetsAt IS NOT NULL",
        )
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(agent_type, kind, stopped_at, resets_at)| {
                Ok(QuotaPauseReset {
                    agent_type,
                    kind: from_column(kind)?,
                    stopped_at: parse_timestamp(&stopped_at),
                    resets_at: parse_timestamp(&resets_at),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_reset_is_told_once_and_a_newer_one_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let now = Utc::now();
        let key = QuotaPeriodKey {
            agent: "claude".into(),
            account_key: "default".into(),
            period_label: "5 Hour".into(),
        };
        let cycle = QuotaPeriodCycle {
            resets_at: 600_000,
            lowest_remaining: 4.5,
            last_remaining: None,
        };
        let alert = |reset_at, body| {
            Some(NewQuotaRecoveryAlert {
                bot_id: "lead",
                chat_id: "chat",
                reset_at,
                body,
            })
        };
        assert!(!store
            .save_quota_recovery(&key, Some(cycle), None, now)
            .await
            .unwrap());
        assert_eq!(
            store.quota_recovery_watches().await.unwrap(),
            [QuotaRecoveryWatch {
                key: key.clone(),
                cycle
            }]
        );
        assert!(store
            .save_quota_recovery(&key, None, alert(600_000, "first"), now)
            .await
            .unwrap());
        assert!(store.quota_recovery_watches().await.unwrap().is_empty());

        // Not sent before the next reset: only the newer one is of use.
        assert!(store
            .save_quota_recovery(&key, None, alert(1_200_000, "second"), now)
            .await
            .unwrap());
        let queued = store.queued_quota_threshold_alerts().await.unwrap();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].body, "second");
        assert!(queued[0].is_recovery());
        let ids = [queued[0].id.clone()];
        store.claim_quota_threshold_alerts(&ids, now).await.unwrap();
        store
            .finish_quota_threshold_alerts(&ids, true)
            .await
            .unwrap();
        assert!(!store
            .save_quota_recovery(&key, None, alert(1_200_000, "again"), now)
            .await
            .unwrap());

        assert!(store
            .save_quota_recovery(&key, None, alert(1_800_000, "third"), now)
            .await
            .unwrap());
        store
            .drop_queued_quota_recoveries("claude", "other")
            .await
            .unwrap();
        assert_eq!(
            store.queued_quota_threshold_alerts().await.unwrap().len(),
            1
        );
        store
            .drop_queued_quota_recoveries("claude", "default")
            .await
            .unwrap();
        assert!(store
            .queued_quota_threshold_alerts()
            .await
            .unwrap()
            .is_empty());
    }
}
