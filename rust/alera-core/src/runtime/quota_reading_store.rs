//! Every quota reading the Host made, kept for good, so that estimates go on
//! after a restart and can be checked later. A value that did not change makes
//! no new row. Accounts are stored only by a name that shows no email.
use super::RuntimeStore;
use anyhow::Result;
use sqlx::{sqlite::SqliteRow, Row};

pub(super) const QUOTA_READING_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS quotaReadings (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        agent TEXT NOT NULL,
        accountKey TEXT NOT NULL,
        periodLabel TEXT NOT NULL,
        usedPercent REAL,
        remainingAmount REAL,
        resetsAt INTEGER,
        readAt INTEGER NOT NULL,
        lastReadAt INTEGER NOT NULL
    );",
    "CREATE INDEX IF NOT EXISTS quotaReadingPeriodIdx ON quotaReadings(agent,accountKey,periodLabel,id);",
    "CREATE INDEX IF NOT EXISTS quotaReadingTimeIdx ON quotaReadings(lastReadAt);",
];

/// One value of a period and how long it was seen. Times are milliseconds
/// since the epoch.
#[derive(Clone, Debug, PartialEq)]
pub struct QuotaPeriodReading {
    pub agent: String,
    pub account_key: String,
    pub period_label: String,
    pub pace_scope: Option<String>,
    pub used_percent: Option<f64>,
    pub remaining_amount: Option<f64>,
    pub resets_at: Option<i64>,
    pub read_at: i64,
    pub last_read_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum QuotaReadingChange {
    New(QuotaPeriodReading),
    /// The newest value of the period was read again.
    Again(QuotaPeriodReading),
}

fn reading(row: &SqliteRow) -> Result<QuotaPeriodReading> {
    Ok(QuotaPeriodReading {
        agent: row.try_get("agent")?,
        account_key: row.try_get("accountKey")?,
        period_label: row.try_get("periodLabel")?,
        // An older Host can extend a row, but cannot vouch for its scope.
        pace_scope: if row.try_get::<Option<i64>, _>("paceScopeObservedAt")?
            == Some(row.try_get("lastReadAt")?)
        {
            row.try_get("paceScope")?
        } else {
            None
        },
        used_percent: row.try_get("usedPercent")?,
        remaining_amount: row.try_get("remainingAmount")?,
        resets_at: row.try_get("resetsAt")?,
        read_at: row.try_get("readAt")?,
        last_read_at: row.try_get("lastReadAt")?,
    })
}

impl RuntimeStore {
    pub async fn save_quota_readings(&self, changes: &[QuotaReadingChange]) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut tx = self.begin_write().await?;
        for change in changes {
            let (QuotaReadingChange::New(item) | QuotaReadingChange::Again(item)) = change;
            if matches!(change, QuotaReadingChange::Again(_)) {
                let updated = sqlx::query(
                    "UPDATE quotaReadings SET resetsAt=?,readAt=?,lastReadAt=?,paceScope=?,paceScopeObservedAt=? WHERE id=(SELECT MAX(id) FROM quotaReadings WHERE agent=? AND accountKey=? AND periodLabel=?) AND (paceScope IS NULL OR paceScope IS ? OR paceScopeObservedAt IS NOT lastReadAt)",
                )
                .bind(item.resets_at)
                .bind(item.read_at)
                .bind(item.last_read_at)
                .bind(&item.pace_scope)
                .bind(item.pace_scope.as_ref().map(|_| item.last_read_at))
                .bind(&item.agent)
                .bind(&item.account_key)
                .bind(&item.period_label)
                .bind(&item.pace_scope)
                .execute(&mut *tx)
                .await?
                .rows_affected();
                if updated > 0 {
                    continue;
                }
            }
            sqlx::query(
                "INSERT INTO quotaReadings(agent,accountKey,periodLabel,usedPercent,remainingAmount,resetsAt,readAt,lastReadAt,paceScope,paceScopeObservedAt) VALUES(?,?,?,?,?,?,?,?,?,?)",
            )
            .bind(&item.agent)
            .bind(&item.account_key)
            .bind(&item.period_label)
            .bind(item.used_percent)
            .bind(item.remaining_amount)
            .bind(item.resets_at)
            .bind(item.read_at)
            .bind(item.last_read_at)
            .bind(&item.pace_scope)
            .bind(item.pace_scope.as_ref().map(|_| item.last_read_at))
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// At most `limit` of the newest rows since `since`, oldest first.
    pub async fn quota_readings_recent(
        &self,
        since: i64,
        limit: i64,
    ) -> Result<Vec<QuotaPeriodReading>> {
        let mut readings =
            sqlx::query("SELECT * FROM quotaReadings WHERE lastReadAt>=? ORDER BY id DESC LIMIT ?")
                .bind(since)
                .bind(limit)
                .fetch_all(self.pool())
                .await?
                .iter()
                .map(reading)
                .collect::<Result<Vec<_>>>()?;
        readings.reverse();
        Ok(readings)
    }

    /// Oldest first. Older rows stay stored, but weigh too little to load.
    pub async fn quota_readings_since(&self, since: i64) -> Result<Vec<QuotaPeriodReading>> {
        sqlx::query("SELECT * FROM quotaReadings WHERE lastReadAt>=? ORDER BY id")
            .bind(since)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(reading)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_value_read_again_makes_no_new_row_and_everything_stays() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let first = QuotaPeriodReading {
            agent: "claude".into(),
            account_key: "default".into(),
            period_label: "Weekly".into(),
            used_percent: Some(20.0),
            remaining_amount: None,
            resets_at: Some(900),
            pace_scope: Some("account-plan".to_string()),
            read_at: 100,
            last_read_at: 100,
        };
        let again = QuotaPeriodReading {
            last_read_at: 200,
            ..first.clone()
        };
        let next = QuotaPeriodReading {
            used_percent: Some(21.0),
            read_at: 300,
            last_read_at: 300,
            ..first.clone()
        };
        let other = QuotaPeriodReading {
            agent: "codex".into(),
            ..first.clone()
        };
        store
            .save_quota_readings(&[
                QuotaReadingChange::New(first),
                QuotaReadingChange::New(other.clone()),
                QuotaReadingChange::Again(again.clone()),
            ])
            .await
            .unwrap();
        store
            .save_quota_readings(&[QuotaReadingChange::New(next.clone())])
            .await
            .unwrap();
        assert_eq!(
            store.quota_readings_since(0).await.unwrap(),
            [again, other, next.clone()]
        );
        assert_eq!(store.quota_readings_since(250).await.unwrap(), [next]);
    }

    #[tokio::test]
    async fn learning_a_scope_for_an_unchanged_reading_updates_the_existing_row() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let old = QuotaPeriodReading {
            agent: "codex".into(),
            account_key: "default".into(),
            period_label: "Weekly".into(),
            pace_scope: None,
            used_percent: Some(25.0),
            remaining_amount: None,
            resets_at: Some(900),
            read_at: 100,
            last_read_at: 100,
        };
        let identified = QuotaPeriodReading {
            pace_scope: Some("verified-scope".into()),
            last_read_at: 150,
            ..old.clone()
        };
        store
            .save_quota_readings(&[
                QuotaReadingChange::New(old),
                QuotaReadingChange::Again(identified.clone()),
            ])
            .await
            .unwrap();
        assert_eq!(
            store.quota_readings_since(0).await.unwrap(),
            vec![identified]
        );
    }

    #[tokio::test]
    async fn an_older_host_refresh_does_not_confirm_the_prior_scope() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let item = QuotaPeriodReading {
            agent: "codex".into(),
            account_key: "default".into(),
            period_label: "Weekly".into(),
            pace_scope: Some("verified-scope".into()),
            used_percent: Some(25.0),
            remaining_amount: None,
            resets_at: Some(900),
            read_at: 100,
            last_read_at: 150,
        };
        store
            .save_quota_readings(&[QuotaReadingChange::New(item)])
            .await
            .unwrap();
        sqlx::query("UPDATE quotaReadings SET lastReadAt=200")
            .execute(store.pool())
            .await
            .unwrap();
        let readings = store.quota_readings_since(0).await.unwrap();
        assert_eq!(readings[0].used_percent, Some(25.0));
        assert_eq!(readings[0].pace_scope, None);
    }
}
