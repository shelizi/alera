//! How the quota estimates of each Agent are set and how far off they were.
//! Rows are only added, and the newest of a scope counts, so an earlier Host
//! opens the same database and leaves them alone.
use super::RuntimeStore;
use anyhow::Result;
use sqlx::{sqlite::SqliteRow, Row};

pub(super) const QUOTA_CALIBRATION_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS quotaCalibrations (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        agent TEXT NOT NULL,
        periodKind TEXT NOT NULL,
        ranAt INTEGER NOT NULL,
        tunedAt INTEGER NOT NULL,
        halfLifeDivisor REAL,
        minSpanMs INTEGER,
        samples INTEGER NOT NULL,
        errorPercent REAL,
        change TEXT,
        changedAt INTEGER
    );",
    "CREATE INDEX IF NOT EXISTS quotaCalibrationScopeIdx ON quotaCalibrations(agent,periodKind,id);",
];

/// The state of one Agent and one kind of period after a run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuotaCalibrationRow {
    pub agent: String,
    pub period_kind: String,
    pub ran_at: i64,
    /// When settings were last tried against each other.
    pub tuned_at: i64,
    /// Absent settings are the built-in ones.
    pub half_life_divisor: Option<f64>,
    pub min_span_ms: Option<i64>,
    pub previous_period_half_life: Option<f64>,
    pub previous_period_disabled: bool,
    /// Estimates the recent error is the mean of.
    pub samples: i64,
    pub error_percent: Option<f64>,
    /// `adjusted`, `reverted` or `restored`, the last time settings changed.
    pub change: Option<String>,
    pub changed_at: Option<i64>,
}

fn calibration(row: &SqliteRow) -> Result<QuotaCalibrationRow> {
    Ok(QuotaCalibrationRow {
        agent: row.try_get("agent")?,
        period_kind: row.try_get("periodKind")?,
        ran_at: row.try_get("ranAt")?,
        tuned_at: row.try_get("tunedAt")?,
        half_life_divisor: row.try_get("halfLifeDivisor")?,
        min_span_ms: row.try_get("minSpanMs")?,
        previous_period_half_life: row.try_get("previousPeriodHalfLife")?,
        previous_period_disabled: row.try_get("previousPeriodDisabled")?,
        samples: row.try_get("samples")?,
        error_percent: row.try_get("errorPercent")?,
        change: row.try_get("change")?,
        changed_at: row.try_get("changedAt")?,
    })
}

impl RuntimeStore {
    pub async fn save_quota_calibrations(&self, rows: &[QuotaCalibrationRow]) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let mut tx = self.begin_write().await?;
        for item in rows {
            sqlx::query(
                "INSERT INTO quotaCalibrations(agent,periodKind,ranAt,tunedAt,halfLifeDivisor,minSpanMs,samples,errorPercent,change,changedAt,previousPeriodHalfLife,previousPeriodDisabled) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
            )
            .bind(&item.agent)
            .bind(&item.period_kind)
            .bind(item.ran_at)
            .bind(item.tuned_at)
            .bind(item.half_life_divisor)
            .bind(item.min_span_ms)
            .bind(item.samples)
            .bind(item.error_percent)
            .bind(&item.change)
            .bind(item.changed_at)
            .bind(item.previous_period_half_life)
            .bind(item.previous_period_disabled)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The newest row of each scope.
    pub async fn latest_quota_calibrations(&self) -> Result<Vec<QuotaCalibrationRow>> {
        sqlx::query(
            "SELECT * FROM quotaCalibrations WHERE id IN (SELECT MAX(id) FROM quotaCalibrations GROUP BY agent,periodKind)",
        )
        .fetch_all(self.pool())
        .await?
        .iter()
        .map(calibration)
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rows_are_added_and_the_newest_of_a_scope_counts() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let first = QuotaCalibrationRow {
            agent: "codex".into(),
            period_kind: "fiveHour".into(),
            ran_at: 1,
            tuned_at: 1,
            half_life_divisor: Some(3.0),
            min_span_ms: Some(1_800_000),
            previous_period_half_life: Some(2.0),
            previous_period_disabled: false,
            samples: 12,
            error_percent: Some(6.0),
            change: Some("adjusted".into()),
            changed_at: Some(1),
        };
        let rejected = QuotaCalibrationRow {
            ran_at: 2,
            half_life_divisor: None,
            min_span_ms: None,
            previous_period_half_life: None,
            previous_period_disabled: true,
            change: Some("adjusted".into()),
            changed_at: Some(2),
            ..first.clone()
        };
        store
            .save_quota_calibrations(std::slice::from_ref(&first))
            .await
            .unwrap();
        store
            .save_quota_calibrations(std::slice::from_ref(&rejected))
            .await
            .unwrap();
        assert_eq!(
            store.latest_quota_calibrations().await.unwrap(),
            vec![rejected]
        );
    }
}
