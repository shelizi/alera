// Bounded in-memory quota pace estimator for dispatch planning.
//
// Each `(agent, account, period label)` keeps a small sequence of observed
// readings so rapid refreshes do not erase an earlier baseline and each quota
// window is estimated independently. No emails, tokens, or display names are
// stored here, and results are always marked as estimates.

const INSUFFICIENT_PACE: &str = "Not enough data to estimate how long this lasts.";
/// A shorter gap turns a tiny change into a noisy rate.
const MIN_PACE_GAP_MS: i64 = 60_000;
const MAX_PACE_POINTS_PER_PERIOD: usize = 8;
const MAX_PACE_PERIODS: usize = 256;
const MAX_ESTIMATE_MS: i64 = 366 * 24 * 60 * 60 * 1000;
/// Tolerates small clock/rounding jitter on reset timestamps without merging
/// distinct quota cycles.
const RESET_WINDOW_TOLERANCE_MS: i64 = 5_000;
const RESET_DELTA_EPSILON: f64 = 0.0001;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct QuotaPaceKey {
    agent: String,
    account: Option<String>,
    label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QuotaPacePoint {
    pub(crate) fetched_at: i64,
    pub(crate) used_percent: Option<f64>,
    pub(crate) remaining_amount: Option<f64>,
    pub(crate) resets_at: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct QuotaPaceHistory {
    series: std::collections::BTreeMap<QuotaPaceKey, Vec<QuotaPacePoint>>,
}

impl QuotaPaceHistory {
    /// Records every non-estimated `ok` period from a quota snapshot payload.
    pub(crate) fn record_payload(&mut self, payload: &Value) {
        let Some(snapshots) = payload.get("snapshots").and_then(Value::as_array) else {
            return;
        };
        for snapshot in snapshots {
            if snapshot.get("status").and_then(Value::as_str) != Some("ok") {
                continue;
            }
            let quality = snapshot.get("dataQuality").and_then(Value::as_str);
            if matches!(quality, Some("estimated" | "identity-unverified")) {
                continue;
            }
            let Some(provider) = snapshot.get("provider").and_then(Value::as_str) else {
                continue;
            };
            let Some(agent) = quota_agent(provider) else {
                continue;
            };
            let Some(fetched_at) = snapshot.get("updatedAt").and_then(Value::as_i64) else {
                continue;
            };
            let account = snapshot
                .get("accountId")
                .and_then(Value::as_str)
                .and_then(public_account);
            for period in periods_of(agent, snapshot) {
                let used_percent = finite(period.get("usedPercent"));
                let remaining_amount = finite(period.get("remainingAmount"));
                if used_percent.is_none() && remaining_amount.is_none() {
                    continue;
                }
                let label = period
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("Quota")
                    .to_string();
                let key = QuotaPaceKey {
                    agent: agent.to_string(),
                    account: account.clone(),
                    label,
                };
                let point = QuotaPacePoint {
                    fetched_at,
                    used_percent,
                    remaining_amount,
                    resets_at: period.get("resetsAt").and_then(Value::as_i64),
                };
                self.record_point(key, point);
            }
        }
    }

    fn record_point(&mut self, key: QuotaPaceKey, point: QuotaPacePoint) {
        if !self.series.contains_key(&key) && self.series.len() >= MAX_PACE_PERIODS {
            let oldest = self
                .series
                .iter()
                .min_by_key(|(_, points)| points.last().map_or(i64::MIN, |item| item.fetched_at))
                .map(|(oldest_key, _)| oldest_key.clone());
            if let Some(oldest_key) = oldest {
                self.series.remove(&oldest_key);
            }
        }
        let points = self.series.entry(key).or_default();
        if let Some(last) = points.last() {
            if point.fetched_at <= last.fetched_at {
                return;
            }
            if did_reset_between(last, &point) {
                points.clear();
            } else if last.fetched_at.saturating_add(MIN_PACE_GAP_MS) > point.fetched_at {
                // Keep the older baseline so rapid refreshes do not wipe out
                // a usable interval.
                return;
            }
        }
        points.push(point);
        if points.len() > MAX_PACE_POINTS_PER_PERIOD {
            let drop_count = points.len() - MAX_PACE_POINTS_PER_PERIOD;
            points.drain(0..drop_count);
        }
    }

    fn baseline_for(
        &self,
        agent: &str,
        account: Option<&str>,
        label: &str,
        fetched_at: i64,
        resets_at: Option<i64>,
    ) -> Option<&QuotaPacePoint> {
        let key = QuotaPaceKey {
            agent: agent.to_string(),
            account: account.map(str::to_owned),
            label: label.to_string(),
        };
        let points = self.series.get(&key)?;
        points.iter().rev().find(|point| {
            same_reset_window(point.resets_at, resets_at)
                && point.fetched_at.saturating_add(MIN_PACE_GAP_MS) <= fetched_at
        })
    }
}

fn same_reset_window(left: Option<i64>, right: Option<i64>) -> bool {
    match (left, right) {
        (Some(a), Some(b)) => a.abs_diff(b) <= RESET_WINDOW_TOLERANCE_MS as u64,
        (None, None) => true,
        _ => false,
    }
}

fn did_reset_between(previous: &QuotaPacePoint, current: &QuotaPacePoint) -> bool {
    if !same_reset_window(previous.resets_at, current.resets_at) {
        return true;
    }
    if let (Some(prev_used), Some(curr_used)) = (previous.used_percent, current.used_percent) {
        if curr_used + RESET_DELTA_EPSILON < prev_used {
            return true;
        }
    }
    if let (Some(prev_left), Some(curr_left)) =
        (previous.remaining_amount, current.remaining_amount)
    {
        if curr_left > prev_left + RESET_DELTA_EPSILON {
            return true;
        }
    }
    false
}

fn attach_pace(
    row: &mut Value,
    agent: &str,
    account: Option<&str>,
    fetched_at: Option<i64>,
    history: &QuotaPaceHistory,
) {
    let Some(periods) = row.get_mut("periods").and_then(Value::as_array_mut) else {
        return;
    };
    let has_blocking = periods
        .iter()
        .any(|period| PeriodScope::from_value(period.get("scope")) == PeriodScope::Blocking);
    let mut soonest: Option<(i64, i64, String, String)> = None;
    let mut has_insufficient = false;
    let mut any_summary_period = false;
    for period in periods.iter_mut() {
        let label = period
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("Quota")
            .to_string();
        let scope = PeriodScope::from_value(period.get("scope"));
        let pace = pace_for_period(agent, account, &label, fetched_at, period, history);
        let include_in_summary = match scope {
            PeriodScope::Blocking => true,
            PeriodScope::Model => !has_blocking,
            PeriodScope::Extra => false,
        };
        if include_in_summary {
            any_summary_period = true;
            if let (Some(at), Some(remaining_ms), Some(limited_by)) = (
                pace.get("runsOutAt").and_then(Value::as_i64),
                pace.get("estimatedRemainingMs").and_then(Value::as_i64),
                pace.get("limitedBy").and_then(Value::as_str),
            ) {
                let replace = soonest
                    .as_ref()
                    .is_none_or(|(kept_at, _, _, _)| at < *kept_at);
                if replace {
                    soonest = Some((at, remaining_ms, label, limited_by.to_string()));
                }
            } else {
                has_insufficient = true;
            }
        }
        period["pace"] = pace;
    }
    if let Some((at, remaining_ms, label, limited_by)) = soonest {
        row["soonestRunsOutAt"] = json!(at);
        row["estimatedRemainingMs"] = json!(remaining_ms);
        row["soonestPeriod"] = json!(label);
        row["soonestLimitedBy"] = json!(limited_by);
        row["paceIsEstimate"] = json!(true);
        if has_insufficient {
            row["hasInsufficientPeriods"] = json!(true);
        }
    } else if any_summary_period {
        row["pace"] = json!("insufficient");
        row["paceReason"] = json!(INSUFFICIENT_PACE);
    }
}

fn pace_for_period(
    agent: &str,
    account: Option<&str>,
    label: &str,
    fetched_at: Option<i64>,
    period: &Value,
    history: &QuotaPaceHistory,
) -> Value {
    let insufficient = || json!({ "status": "insufficient", "reason": INSUFFICIENT_PACE });
    let Some(fetched_at) = fetched_at else {
        return insufficient();
    };
    let used = finite(period.get("usedPercent"));
    let remaining_amount = finite(period.get("remainingAmount"));
    let resets_at = period.get("resetsAt").and_then(Value::as_i64);

    if used.is_some_and(|percent| percent >= 100.0)
        || (used.is_none() && remaining_amount.is_some_and(|amount| amount <= 0.0))
    {
        return estimated_pace(
            "exhausted",
            fetched_at,
            fetched_at,
            resets_at,
            "pace",
            Some(fetched_at),
        );
    }

    let Some(previous) = history.baseline_for(agent, account, label, fetched_at, resets_at) else {
        return insufficient();
    };

    let (remaining, consumed) = match (used, previous.used_percent) {
        (Some(curr_used), Some(prev_used)) => {
            ((100.0 - curr_used).max(0.0), curr_used - prev_used)
        }
        _ => match (remaining_amount, previous.remaining_amount) {
            (Some(curr_left), Some(prev_left)) => (curr_left.max(0.0), prev_left - curr_left),
            _ => return insufficient(),
        },
    };
    if !consumed.is_finite() || consumed < -RESET_DELTA_EPSILON {
        return insufficient();
    }
    if consumed <= 0.0 {
        return match resets_at {
            Some(reset) if reset > fetched_at => {
                estimated_pace("estimated", fetched_at, reset, resets_at, "reset", None)
            }
            _ => insufficient(),
        };
    }

    let elapsed = (fetched_at - previous.fetched_at) as f64;
    let raw_ms = remaining / consumed * elapsed;
    if !raw_ms.is_finite() || raw_ms < 0.0 {
        return insufficient();
    }
    let pace_ms = raw_ms.round().min(MAX_ESTIMATE_MS as f64) as i64;
    let pace_at = fetched_at.saturating_add(pace_ms);
    match resets_at {
        Some(reset) if reset <= fetched_at => insufficient(),
        Some(reset) if reset < pace_at => {
            estimated_pace("estimated", fetched_at, reset, resets_at, "reset", Some(pace_at))
        }
        _ => estimated_pace(
            "estimated",
            fetched_at,
            pace_at,
            resets_at,
            "pace",
            Some(pace_at),
        ),
    }
}

fn estimated_pace(
    status: &str,
    fetched_at: i64,
    runs_out_at: i64,
    resets_at: Option<i64>,
    limited_by: &str,
    projected_exhaustion_at: Option<i64>,
) -> Value {
    let mut pace = json!({
        "estimate": true,
        "status": status,
        "runsOutAt": runs_out_at,
        "estimatedRemainingMs": runs_out_at.saturating_sub(fetched_at),
        "limitedBy": limited_by,
    });
    if let Some(reset) = resets_at {
        pace["resetsInMs"] = json!(reset.saturating_sub(fetched_at));
        let before_reset = projected_exhaustion_at.is_some_and(|at| at < reset);
        pace["runsOutBeforeReset"] = json!(before_reset);
    }
    pace
}

#[cfg(test)]
mod quota_pace_tests {
    use super::*;

    fn snapshot_with_windows(updated_at: i64, windows: Value) -> Value {
        json!({
            "snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": updated_at,
                "windows": windows,
            }]
        })
    }

    #[test]
    fn pace_tracks_each_window_and_picks_soonest_with_durations() {
        let now = 1_000_000_000_000_i64;
        let hour = 3_600_000_i64;
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&snapshot_with_windows(
            now - hour,
            json!([
                {"label": "Session", "usedPercent": 10.0, "resetsAt": now + 10 * hour},
                {"label": "Week", "usedPercent": 9.0, "resetsAt": now + 2 * hour}
            ]),
        ));
        let current = snapshot_with_windows(
            now,
            json!([
                {"label": "Session", "usedPercent": 50.0, "resetsAt": now + 10 * hour},
                {"label": "Week", "usedPercent": 10.0, "resetsAt": now + 2 * hour}
            ]),
        );
        let view = project_dispatch_quotas(
            &current,
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &history,
        );
        let row = view["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        let session = &row["periods"][0]["pace"];
        assert_eq!(session["status"], "estimated");
        assert_eq!(session["estimate"], true);
        assert_eq!(session["limitedBy"], "pace");
        assert_eq!(session["estimatedRemainingMs"], hour + hour / 4);
        assert_eq!(session["runsOutAt"], now + hour + hour / 4);
        assert_eq!(session["resetsInMs"], 10 * hour);
        assert_eq!(session["runsOutBeforeReset"], true);

        let week = &row["periods"][1]["pace"];
        assert_eq!(week["limitedBy"], "reset");
        assert_eq!(week["estimatedRemainingMs"], 2 * hour);
        assert_eq!(week["runsOutBeforeReset"], false);

        assert_eq!(row["soonestPeriod"], "Session");
        assert_eq!(row["soonestLimitedBy"], "pace");
        assert_eq!(row["estimatedRemainingMs"], hour + hour / 4);
        assert_eq!(row["soonestRunsOutAt"], now + hour + hour / 4);
        assert_eq!(row["paceIsEstimate"], true);
        assert!(row.get("hasInsufficientPeriods").is_none());
    }

    #[test]
    fn rapid_refresh_keeps_older_baseline_and_reset_clears_history() {
        let now = 1_000_000_000_000_i64;
        let hour = 3_600_000_i64;
        let reset = now + 10 * hour;
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&snapshot_with_windows(
            now - hour,
            json!([{"label": "Session", "usedPercent": 20.0, "resetsAt": reset}]),
        ));
        // Only 20 seconds after the baseline: must not replace the baseline.
        history.record_payload(&snapshot_with_windows(
            now - hour + 20_000,
            json!([{"label": "Session", "usedPercent": 22.0, "resetsAt": reset}]),
        ));
        let view = project_dispatch_quotas(
            &snapshot_with_windows(
                now,
                json!([{"label": "Session", "usedPercent": 40.0, "resetsAt": reset}]),
            ),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &history,
        );
        let row = view["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        // 20% consumed in 1 hour with 60% remaining -> 3 hours left.
        assert_eq!(row["estimatedRemainingMs"], 3 * hour);
        assert_eq!(row["soonestPeriod"], "Session");

        // Record a reset (usage drops back to 5% with a new reset window).
        let next_reset = reset + 5 * hour;
        let after_reset = snapshot_with_windows(
            now + hour,
            json!([{"label": "Session", "usedPercent": 5.0, "resetsAt": next_reset}]),
        );
        let reset_view = project_dispatch_quotas(
            &after_reset,
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &history,
        );
        let reset_row = reset_view["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(reset_row["pace"], "insufficient");
        assert_eq!(reset_row["paceReason"], INSUFFICIENT_PACE);

        history.record_payload(&after_reset);
        let key = QuotaPaceKey {
            agent: "codex".to_string(),
            account: None,
            label: "Session".to_string(),
        };
        assert_eq!(history.series[&key].len(), 1);
    }

    #[test]
    fn negative_delta_and_past_reset_report_insufficient_data() {
        let now = 1_000_000_000_000_i64;
        let hour = 3_600_000_i64;
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&snapshot_with_windows(
            now - hour,
            json!([{"label": "Session", "usedPercent": 80.0, "resetsAt": now + 2 * hour}]),
        ));
        let dropped = project_dispatch_quotas(
            &snapshot_with_windows(
                now,
                json!([{"label": "Session", "usedPercent": 20.0, "resetsAt": now + 2 * hour}]),
            ),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &history,
        );
        let dropped_row = dropped["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(dropped_row["pace"], "insufficient");
        assert!(dropped_row.get("soonestRunsOutAt").is_none());

        let mut past_history = QuotaPaceHistory::default();
        past_history.record_payload(&snapshot_with_windows(
            now - 2 * hour,
            json!([{"label": "Session", "usedPercent": 10.0, "resetsAt": now - 10_000}]),
        ));
        let past = project_dispatch_quotas(
            &snapshot_with_windows(
                now,
                json!([{"label": "Session", "usedPercent": 30.0, "resetsAt": now - 10_000}]),
            ),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &past_history,
        );
        let past_row = past["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(past_row["pace"], "insufficient");
    }

    #[test]
    fn amount_only_balances_and_exhausted_and_mixed_periods_work() {
        let now = 1_000_000_000_000_i64;
        let hour = 3_600_000_i64;
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&json!({
            "snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now - hour,
                "amounts": [{"label": "Credits", "remainingAmount": 10.0}]
            }]
        }));
        let current = json!({
            "snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now,
                "windows": [{"label": "Session", "usedPercent": 50.0, "resetsAt": now + hour}],
                "amounts": [{"label": "Credits", "remainingAmount": 8.0}]
            }]
        });
        let view = project_dispatch_quotas(
            &current,
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &history,
        );
        let row = view["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(row["pace"], "insufficient");
        assert!(row.get("soonestRunsOutAt").is_none());
        assert_eq!(row["periods"][0]["pace"]["status"], "insufficient");
        assert_eq!(row["periods"][1]["pace"]["status"], "estimated");
        assert_eq!(row["periods"][1]["pace"]["estimatedRemainingMs"], 4 * hour);

        let exhausted = project_dispatch_quotas(
            &snapshot_with_windows(
                now,
                json!([{"label": "Session", "usedPercent": 100.0, "resetsAt": now + hour}]),
            ),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        let exhausted_row = exhausted["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(exhausted_row["periods"][0]["pace"]["status"], "exhausted");
        assert_eq!(exhausted_row["estimatedRemainingMs"], 0);
        assert_eq!(exhausted_row["soonestRunsOutAt"], now);
        assert_eq!(exhausted_row["periods"][0]["pace"]["runsOutBeforeReset"], true);
    }

    #[test]
    fn history_is_bounded_and_recent_samples_reflect_current_burn_rate() {
        let base = 1_000_000_000_000_i64;
        let hour = 3_600_000_i64;
        let reset = base + 20 * hour;
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&snapshot_with_windows(
            base,
            json!([{"label": "Session", "usedPercent": 0.0, "resetsAt": reset}]),
        ));
        history.record_payload(&snapshot_with_windows(
            base + hour,
            json!([{"label": "Session", "usedPercent": 10.0, "resetsAt": reset}]),
        ));
        // Second hour burns 30% (10 -> 40), leaving 60% -> 2 hours left at latest pace.
        let view = project_dispatch_quotas(
            &snapshot_with_windows(
                base + 2 * hour,
                json!([{"label": "Session", "usedPercent": 40.0, "resetsAt": reset}]),
            ),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &history,
        );
        let row = view["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(row["estimatedRemainingMs"], 2 * hour);

        for i in 0..(MAX_PACE_PERIODS + 20) {
            history.record_payload(&json!({
                "snapshots": [{
                    "provider": "codex",
                    "accountId": format!("acct{i}"),
                    "status": "ok",
                    "updatedAt": base + i as i64 * 1000,
                    "windows": [{"label": "Session", "usedPercent": 10.0}]
                }]
            }));
        }
        assert!(history.series.len() <= MAX_PACE_PERIODS);
    }
}
