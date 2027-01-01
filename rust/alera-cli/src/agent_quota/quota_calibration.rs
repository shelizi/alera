// The settings of the estimates and what is said about how far off they were.
// The screens and the lead estimate with the same settings.

/// The built-in shortest stretch of readings a screen tells a time from.
const MIN_SCREEN_SPAN_MS: i64 = 15 * 60_000;
/// Fewer estimates than this say nothing about an error.
const MIN_ERROR_SAMPLES: i64 = 3;

/// What a run may change. Absent values are the built-in ones.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct EstimateTuning {
    /// A reading counts half at the length of the period divided by this.
    half_life_divisor: Option<f64>,
    min_span_ms: Option<i64>,
}

impl EstimateTuning {
    fn of(row: &QuotaCalibrationRow) -> Self {
        Self {
            half_life_divisor: row.half_life_divisor,
            min_span_ms: row.min_span_ms,
        }
    }
}

/// The kind of period a setting belongs to, and how long one round is.
fn period_kind(label: &str) -> Option<(&'static str, i64)> {
    let length = period_length(label)?;
    let kind = match length {
        SESSION_MS => "fiveHour",
        DAY_MS => "daily",
        _ => "weekly",
    };
    Some((kind, length))
}

#[derive(Clone, Debug, Default)]
pub(crate) struct QuotaCalibrations {
    rows: std::collections::BTreeMap<(String, String), QuotaCalibrationRow>,
    /// When the store was last asked whether a run is due.
    pub(crate) checked_at: i64,
    pub(crate) running: bool,
    /// Rises with every restore, so that a run begun before it is dropped.
    pub(crate) generation: u64,
}

impl QuotaCalibrations {
    pub(crate) fn apply(&mut self, rows: Vec<QuotaCalibrationRow>) {
        for row in rows {
            self.rows
                .insert((row.agent.clone(), row.period_kind.clone()), row);
        }
    }

    pub(crate) fn rows(&self) -> Vec<QuotaCalibrationRow> {
        self.rows.values().cloned().collect()
    }

    fn row(&self, agent: &str, label: &str) -> Option<&QuotaCalibrationRow> {
        let (kind, _) = period_kind(label)?;
        self.rows.get(&(agent.to_string(), kind.to_string()))
    }

    fn tuning(&self, agent: &str, label: &str) -> EstimateTuning {
        self.row(agent, label)
            .map(EstimateTuning::of)
            .unwrap_or_default()
    }

    /// What the quota details say about this limit.
    fn accuracy(&self, agent: &str, label: &str) -> Value {
        let Some(row) = self.row(agent, label) else {
            return json!({ "samples": 0, "adjusted": false });
        };
        let mut accuracy = json!({
            "samples": row.samples,
            "adjusted": EstimateTuning::of(row) != EstimateTuning::default(),
        });
        if let Some(error) = row
            .error_percent
            .filter(|_| row.samples >= MIN_ERROR_SAMPLES)
        {
            accuracy["errorPercent"] = json!(error);
        }
        if let (Some(change), Some(at)) = (&row.change, row.changed_at) {
            accuracy["change"] = json!(change);
            accuracy["changedAt"] = json!(at);
        }
        accuracy
    }

    /// Puts the built-in settings back and gives the row to store. A later run
    /// may adjust them again.
    pub(crate) fn restore(
        &mut self,
        provider: &str,
        label: &str,
        now: i64,
    ) -> Option<QuotaCalibrationRow> {
        let agent = quota_agent(provider)?;
        let row = self.row(agent, label)?;
        if EstimateTuning::of(row) == EstimateTuning::default() {
            return None;
        }
        let restored = QuotaCalibrationRow {
            // The error was of the settings that are gone, so it is measured
            // again with the next readings.
            ran_at: 0,
            half_life_divisor: None,
            min_span_ms: None,
            samples: 0,
            error_percent: None,
            change: Some("restored".to_string()),
            changed_at: Some(now),
            ..row.clone()
        };
        self.generation += 1;
        self.checked_at = 0;
        self.apply(vec![restored.clone()]);
        Some(restored)
    }
}
