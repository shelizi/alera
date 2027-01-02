//! Durable deduplication and delivery state for remaining-quota threshold
//! reminders (75%, 50%, 25%, 10%) sent to the lead Bot.
use super::{
    bot_wake_store::{from_column, to_column, BotWakeState},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub const QUOTA_THRESHOLDS: [i64; 4] = [75, 50, 25, 10];
/// Minimum upward jump (percentage points) when a period reports no explicit
/// reset timestamp before treating it as reset.
const NO_RESET_RECOVERY_MARGIN: f64 = 2.0;

pub(super) const QUOTA_THRESHOLD_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS quotaThresholdState (
        agent TEXT NOT NULL,
        accountKey TEXT NOT NULL,
        periodLabel TEXT NOT NULL,
        resetKey TEXT NOT NULL,
        lowestAlertedThreshold INTEGER,
        cycle INTEGER NOT NULL DEFAULT 0,
        updatedAt TEXT NOT NULL,
        PRIMARY KEY (agent, accountKey, periodLabel)
    );",
    "CREATE TABLE IF NOT EXISTS quotaThresholdAlerts (
        id TEXT PRIMARY KEY,
        botId TEXT NOT NULL,
        chatId TEXT NOT NULL,
        dedupeKey TEXT NOT NULL UNIQUE,
        body TEXT NOT NULL,
        state TEXT NOT NULL,
        blockedReason TEXT,
        createdAt TEXT NOT NULL,
        sentAt TEXT
    );",
    "CREATE INDEX IF NOT EXISTS quotaThresholdAlertStateIdx ON quotaThresholdAlerts(state, createdAt);",
];

#[derive(Clone, Debug)]
pub struct QuotaThresholdCheck {
    pub agent: String,
    pub account_key: String,
    pub period_label: String,
    pub reset_key: String,
    pub remaining_percent: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaThresholdAlert {
    pub id: String,
    pub bot_id: String,
    pub chat_id: String,
    pub dedupe_key: String,
    pub body: String,
    pub state: BotWakeState,
    pub blocked_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
}

impl QuotaThresholdAlert {
    /// Early run-out warning emitted independently of percentage threshold crossings.
    pub fn is_run_out(&self) -> bool {
        self.dedupe_key.ends_with(":runOut")
    }
}

fn alert_from_row(row: &SqliteRow) -> Result<QuotaThresholdAlert> {
    Ok(QuotaThresholdAlert {
        id: row.try_get("id")?,
        bot_id: row.try_get("botId")?,
        chat_id: row.try_get("chatId")?,
        dedupe_key: row.try_get("dedupeKey")?,
        body: row.try_get("body")?,
        state: from_column(row.try_get("state")?)?,
        blocked_reason: row.try_get("blockedReason")?,
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
        sent_at: row
            .try_get::<Option<String>, _>("sentAt")?
            .map(|value| parse_timestamp(&value)),
    })
}

/// Returns the lowest threshold crossed by `remaining_percent`, or `None` if
/// above every threshold.
pub fn lowest_crossed_threshold(remaining_percent: f64) -> Option<i64> {
    if !remaining_percent.is_finite() || !(0.0..=100.0).contains(&remaining_percent) {
        return None;
    }
    if remaining_percent == 0.0 {
        return Some(0);
    }
    QUOTA_THRESHOLDS
        .into_iter()
        .filter(|&threshold| remaining_percent <= threshold as f64)
        .min()
}

/// The reset key, the lowest threshold told and the cycle of a period.
type SavedThreshold = (String, Option<i64>, i64);

async fn saved_threshold(
    connection: &mut SqliteConnection,
    check: &QuotaThresholdCheck,
) -> Result<Option<SavedThreshold>> {
    Ok(sqlx::query_as(
        "SELECT resetKey, lowestAlertedThreshold, cycle FROM quotaThresholdState WHERE agent=? AND accountKey=? AND periodLabel=?",
    )
    .bind(&check.agent)
    .bind(&check.account_key)
    .bind(&check.period_label)
    .fetch_optional(connection)
    .await?)
}

/// What a reading does to what is saved about its period.
struct ThresholdStep {
    prior: Option<i64>,
    cycle: i64,
    crossed: Option<i64>,
    /// Whether anything saved is different afterwards.
    changes: bool,
}

impl ThresholdStep {
    fn after(saved: Option<&SavedThreshold>, check: &QuotaThresholdCheck) -> Self {
        let (mut prior, mut cycle) = match saved {
            Some((reset, threshold, cycle)) if *reset == check.reset_key => (*threshold, *cycle),
            // Different reset key starts a fresh quota cycle.
            Some((_, _, cycle)) => (None, cycle + 1),
            None => (None, 0),
        };
        if check.reset_key == "noreset"
            && prior.is_some_and(|prev| {
                check.remaining_percent > prev as f64 + NO_RESET_RECOVERY_MARGIN
            })
        {
            prior = None;
            cycle += 1;
        }
        let crossed = lowest_crossed_threshold(check.remaining_percent);
        let next = match crossed {
            Some(threshold) if prior.is_none_or(|prev| threshold < prev) => Some(threshold),
            Some(_) => prior,
            None => None,
        };
        let changes = saved.is_none_or(|(reset, threshold, saved_cycle)| {
            *reset != check.reset_key || *threshold != next || *saved_cycle != cycle
        });
        Self {
            prior,
            cycle,
            crossed,
            changes,
        }
    }
}

impl RuntimeStore {
    /// Which of the readings would change what is saved, with one query for
    /// all of them. A period that appears again after a change counts as a
    /// change, because it is compared with what the earlier one leaves.
    pub async fn changing_quota_thresholds(
        &self,
        checks: &[QuotaThresholdCheck],
    ) -> Result<Vec<bool>> {
        if checks.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<(String, String, String, String, Option<i64>, i64)> = sqlx::query_as(
            "SELECT agent, accountKey, periodLabel, resetKey, lowestAlertedThreshold, cycle FROM quotaThresholdState",
        )
        .fetch_all(self.pool())
        .await?;
        let saved: HashMap<(String, String, String), SavedThreshold> = rows
            .into_iter()
            .map(|(agent, account, label, reset, threshold, cycle)| {
                ((agent, account, label), (reset, threshold, cycle))
            })
            .collect();
        let mut changed = HashSet::new();
        Ok(checks
            .iter()
            .map(|check| {
                let key = (
                    check.agent.clone(),
                    check.account_key.clone(),
                    check.period_label.clone(),
                );
                let changes =
                    changed.contains(&key) || ThresholdStep::after(saved.get(&key), check).changes;
                if changes {
                    changed.insert(key);
                }
                changes
            })
            .collect())
    }

    /// Updates threshold tracking for one period and queues an alert only when
    /// a lower threshold than previously alerted for this cycle is crossed.
    /// Records an independent once-per-reset-cycle alert when a blocking period
    /// is newly predicted to run out before its reset, even above 75% remaining.
    pub async fn record_quota_run_out_alert(
        &self,
        check: &QuotaThresholdCheck,
        bot_id: &str,
        chat_id: &str,
        body: impl FnOnce() -> String,
        now: DateTime<Utc>,
    ) -> Result<Option<QuotaThresholdAlert>> {
        let dedupe_key = format!(
            "{}:{}:{}:{}:runOut",
            check.agent, check.account_key, check.period_label, check.reset_key
        );
        let id = Uuid::new_v4().to_string();
        let text = body();
        let at = format_timestamp(now);
        let inserted = sqlx::query(
            "INSERT OR IGNORE INTO quotaThresholdAlerts(id,botId,chatId,dedupeKey,body,state,createdAt) VALUES(?,?,?,?,?,'queued',?)",
        )
        .bind(&id)
        .bind(bot_id)
        .bind(chat_id)
        .bind(&dedupe_key)
        .bind(&text)
        .bind(&at)
        .execute(self.pool())
        .await?
        .rows_affected();
        if inserted != 1 {
            return Ok(None);
        }
        let row = sqlx::query("SELECT * FROM quotaThresholdAlerts WHERE id=?")
            .bind(&id)
            .fetch_one(self.pool())
            .await?;
        Ok(Some(alert_from_row(&row)?))
    }

    /// Jumping across multiple thresholds queues only the lowest one.
    pub async fn record_quota_threshold_crossing(
        &self,
        check: &QuotaThresholdCheck,
        bot_id: &str,
        chat_id: &str,
        body: impl FnOnce(i64) -> String,
        now: DateTime<Utc>,
    ) -> Result<Option<QuotaThresholdAlert>> {
        if !check.remaining_percent.is_finite() || !(0.0..=100.0).contains(&check.remaining_percent)
        {
            return Ok(None);
        }
        // A reading that changes nothing must not wait for the writer.
        {
            let mut connection = self.pool().acquire().await?;
            let saved = saved_threshold(&mut connection, check).await?;
            if !ThresholdStep::after(saved.as_ref(), check).changes {
                return Ok(None);
            }
        }
        let mut tx = self.begin_write().await?;
        let saved = saved_threshold(&mut tx, check).await?;
        let ThresholdStep {
            prior,
            cycle,
            crossed,
            changes,
        } = ThresholdStep::after(saved.as_ref(), check);
        if !changes {
            return Ok(None);
        }

        let at = format_timestamp(now);
        let (next_threshold, queued) = match crossed {
            Some(threshold) if prior.is_none_or(|prev| threshold < prev) => {
                let cycle_key = if check.reset_key == "noreset" {
                    format!("noreset#{cycle}")
                } else {
                    check.reset_key.clone()
                };
                let dedupe_key = format!(
                    "{}:{}:{}:{cycle_key}:{threshold}",
                    check.agent, check.account_key, check.period_label
                );
                let id = Uuid::new_v4().to_string();
                let text = body(threshold);
                let inserted = sqlx::query(
                    "INSERT OR IGNORE INTO quotaThresholdAlerts(id,botId,chatId,dedupeKey,body,state,createdAt) VALUES(?,?,?,?,?,'queued',?)",
                )
                .bind(&id)
                .bind(bot_id)
                .bind(chat_id)
                .bind(&dedupe_key)
                .bind(&text)
                .bind(&at)
                .execute(&mut *tx)
                .await?
                .rows_affected();
                let alert = if inserted == 1 {
                    let row = sqlx::query("SELECT * FROM quotaThresholdAlerts WHERE id=?")
                        .bind(&id)
                        .fetch_one(&mut *tx)
                        .await?;
                    Some(alert_from_row(&row)?)
                } else {
                    None
                };
                (Some(threshold), alert)
            }
            Some(_) => (prior, None),
            None => (None, None),
        };

        sqlx::query(
            "INSERT INTO quotaThresholdState(agent,accountKey,periodLabel,resetKey,lowestAlertedThreshold,cycle,updatedAt) VALUES(?,?,?,?,?,?,?) ON CONFLICT(agent,accountKey,periodLabel) DO UPDATE SET resetKey=excluded.resetKey,lowestAlertedThreshold=excluded.lowestAlertedThreshold,cycle=excluded.cycle,updatedAt=excluded.updatedAt",
        )
        .bind(&check.agent)
        .bind(&check.account_key)
        .bind(&check.period_label)
        .bind(&check.reset_key)
        .bind(next_threshold)
        .bind(cycle)
        .bind(&at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(queued)
    }

    pub async fn queued_quota_threshold_alerts(&self) -> Result<Vec<QuotaThresholdAlert>> {
        sqlx::query(
            "SELECT * FROM quotaThresholdAlerts WHERE state='queued' ORDER BY createdAt,rowid",
        )
        .fetch_all(self.pool())
        .await?
        .iter()
        .map(alert_from_row)
        .collect()
    }

    pub async fn claim_quota_threshold_alerts(
        &self,
        ids: &[String],
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        let at = format_timestamp(now);
        for id in ids {
            let changed = sqlx::query(
                "UPDATE quotaThresholdAlerts SET state='sending',sentAt=?,blockedReason=NULL WHERE id=? AND state='queued'",
            )
            .bind(&at)
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if changed != 1 {
                bail!("A quota threshold alert was already handled");
            }
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn finish_quota_threshold_alerts(
        &self,
        ids: &[String],
        delivered: bool,
    ) -> Result<()> {
        let state = to_column(if delivered {
            BotWakeState::Delivered
        } else {
            BotWakeState::Queued
        })?;
        let mut tx = self.begin_write().await?;
        for id in ids {
            if delivered {
                sqlx::query(
                    "UPDATE quotaThresholdAlerts SET state=? WHERE id=? AND state='sending'",
                )
                .bind(&state)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            } else {
                sqlx::query(
                    "UPDATE quotaThresholdAlerts SET state=?,sentAt=NULL WHERE id=? AND state='sending'",
                )
                .bind(&state)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn settle_interrupted_quota_threshold_alerts(&self) -> Result<()> {
        sqlx::query("UPDATE quotaThresholdAlerts SET state='uncertain' WHERE state='sending'")
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn block_quota_threshold_alerts(&self, ids: &[String], reason: &str) -> Result<()> {
        let news: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM quotaThresholdAlerts WHERE state='queued' AND blockedReason IS NOT ? AND id IN (SELECT value FROM json_each(?)))",
        )
        .bind(reason)
        .bind(serde_json::to_string(ids)?)
        .fetch_one(self.pool())
        .await?;
        if !news {
            return Ok(());
        }
        let mut tx = self.begin_write().await?;
        for id in ids {
            sqlx::query(
                "UPDATE quotaThresholdAlerts SET blockedReason=?1 WHERE id=?2 AND state='queued' AND blockedReason IS NOT ?1",
            )
            .bind(reason)
            .bind(id)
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

    fn check(reset_key: &str, remaining_percent: f64) -> QuotaThresholdCheck {
        QuotaThresholdCheck {
            agent: "codex".into(),
            account_key: "default".into(),
            period_label: "Week".into(),
            reset_key: reset_key.into(),
            remaining_percent,
        }
    }

    #[test]
    fn lowest_crossed_threshold_handles_boundaries_and_invalid_values() {
        assert_eq!(lowest_crossed_threshold(100.0), None);
        assert_eq!(lowest_crossed_threshold(75.1), None);
        assert_eq!(lowest_crossed_threshold(75.0), Some(75));
        assert_eq!(lowest_crossed_threshold(50.0), Some(50));
        assert_eq!(lowest_crossed_threshold(25.0), Some(25));
        assert_eq!(lowest_crossed_threshold(10.0), Some(10));
        assert_eq!(lowest_crossed_threshold(0.0), Some(0));
        assert_eq!(lowest_crossed_threshold(-1.0), None);
        assert_eq!(lowest_crossed_threshold(f64::NAN), None);
    }

    #[tokio::test]
    async fn threshold_store_deduplicates_jumps_and_rearms_noreset_cycles() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let now = Utc::now();

        let first = store
            .record_quota_threshold_crossing(
                &check("noreset", 22.0),
                "bot",
                "chat",
                |t| format!("crossed {t}"),
                now,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.body, "crossed 25");
        assert!(first.dedupe_key.ends_with(":noreset#0:25"));

        // Small bounce within 2.0 points must not re-arm.
        assert!(store
            .record_quota_threshold_crossing(
                &check("noreset", 26.9),
                "bot",
                "chat",
                |t| format!("crossed {t}"),
                now,
            )
            .await
            .unwrap()
            .is_none());

        // Real recovery above 25 + 2.0 starts a fresh cycle on the next drop.
        assert!(store
            .record_quota_threshold_crossing(
                &check("noreset", 95.0),
                "bot",
                "chat",
                |t| format!("crossed {t}"),
                now,
            )
            .await
            .unwrap()
            .is_none());
        let second = store
            .record_quota_threshold_crossing(
                &check("noreset", 70.0),
                "bot",
                "chat",
                |t| format!("crossed {t}"),
                now,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(second.body, "crossed 75");
        assert!(second.dedupe_key.ends_with(":noreset#1:75"));

        // Interrupted sending alerts settle to uncertain and leave the queue.
        store
            .claim_quota_threshold_alerts(std::slice::from_ref(&first.id), now)
            .await
            .unwrap();
        store
            .settle_interrupted_quota_threshold_alerts()
            .await
            .unwrap();
        let queued = store.queued_quota_threshold_alerts().await.unwrap();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].id, second.id);
    }
}
