#[cfg(test)]
mod quota_backtest_tests {
    use super::*;

    const START: i64 = 1_000_000_000_000;
    const MINUTE: i64 = 60_000;

    /// One window after another, read every quarter hour. `used` is told the
    /// minute within the window.
    fn windows(count: i64, used: impl Fn(i64, i64) -> Option<f64>) -> Vec<QuotaPeriodReading> {
        let mut readings = Vec::new();
        for window in 0..count {
            let begin = START + window * SESSION_MS;
            for minute in (0..300).step_by(15) {
                let Some(used) = used(window, minute) else {
                    continue;
                };
                let at = begin + minute * MINUTE;
                readings.push(QuotaPeriodReading {
                    agent: "codex".to_string(),
                    account_key: "default".to_string(),
                    period_label: "5 Hour".to_string(),
                    used_percent: Some(used),
                    remaining_amount: None,
                    resets_at: Some(begin + SESSION_MS),
                    pace_scope: None,
                    read_at: at,
                    last_read_at: at,
                });
            }
        }
        readings
    }

    fn after(count: i64) -> i64 {
        START + count * SESSION_MS + HOUR_MS
    }

    /// A short burst just before each point at which estimates are replayed.
    fn bursts(_: i64, minute: i64) -> Option<f64> {
        Some([75, 150, 225].iter().filter(|at| minute >= **at).count() as f64 * 8.0)
    }

    fn adjusted_row(divisor: f64) -> QuotaCalibrationRow {
        QuotaCalibrationRow {
            agent: "codex".to_string(),
            period_kind: "fiveHour".to_string(),
            half_life_divisor: Some(divisor),
            change: Some("adjusted".to_string()),
            changed_at: Some(START),
            ..Default::default()
        }
    }

    #[test]
    fn steady_use_keeps_the_built_in_settings() {
        let readings = windows(30, |_, minute| Some(minute as f64 / 6.0));
        let rows = calibrate_quotas(readings, &[], after(30));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].half_life_divisor, None);
        assert_eq!(rows[0].min_span_ms, None);
        assert_eq!(rows[0].change, None);
        assert_eq!(rows[0].samples, RECENT_ESTIMATES as i64);
        assert!(rows[0].error_percent.unwrap() < 5.0);
    }

    #[test]
    fn use_in_bursts_takes_a_longer_memory() {
        let now = after(30);
        let rows = calibrate_quotas(windows(30, bursts), &[], now);
        assert!(rows[0].half_life_divisor.is_some());
        assert_eq!(rows[0].change.as_deref(), Some("adjusted"));
        assert_eq!(rows[0].changed_at, Some(now));
        // Nothing is due again on the same day.
        assert!(calibrate_quotas(windows(30, bursts), &rows, now + HOUR_MS).is_empty());
    }

    #[test]
    fn settings_that_turned_out_worse_are_left() {
        // Nothing for a while, then steady use: a long memory lags behind.
        let readings = windows(30, |_, minute| Some((minute - 135).max(0) as f64 / 3.0));
        let rows = calibrate_quotas(readings, &[adjusted_row(1.0)], after(30));
        assert_ne!(rows[0].half_life_divisor, Some(1.0));
        assert_ne!(rows[0].changed_at, Some(START));
    }

    #[test]
    fn too_few_periods_change_nothing() {
        let rows = calibrate_quotas(windows(5, bursts), &[], after(5));
        assert_eq!(rows[0].half_life_divisor, None);
        assert_eq!(rows[0].change, None);
        assert!(rows[0].error_percent.is_some());
        assert!(calibrate_quotas(windows(1, bursts), &[], START).is_empty());
    }

    #[test]
    fn early_resets_and_gaps_are_not_counted() {
        let count = |readings: Vec<QuotaPeriodReading>, now| {
            let mut history = QuotaPaceHistory::default();
            history.load(readings);
            finished_cycles(&history, now).len()
        };
        let steady = |_: i64, minute: i64| Some(minute as f64 / 6.0 + 1.0);
        assert_eq!(count(windows(3, steady), after(3)), 3);
        // The last one has not ended.
        assert_eq!(count(windows(3, steady), after(2)), 2);
        // The provider gave the quota back in the middle of the second.
        let dropped = windows(3, |window, minute| {
            (window != 1 || minute < 150)
                .then_some(minute as f64 / 6.0 + 1.0)
                .or(Some(1.0))
        });
        assert_eq!(count(dropped, after(3)), 2);
        // Nothing was read for two hours.
        let gap = windows(3, |window, minute| {
            (window != 1 || !(60..180).contains(&minute)).then_some(minute as f64 / 6.0 + 1.0)
        });
        assert_eq!(count(gap, after(3)), 2);
        // The end was not seen.
        let unseen = windows(3, |window, minute| {
            (window != 2 || minute < 200).then_some(minute as f64 / 6.0 + 1.0)
        });
        assert_eq!(count(unseen, after(3)), 2);
    }

    #[test]
    fn early_carry_over_requires_improvement_on_held_out_periods() {
        let legacy = |change_in_holdout| {
            windows(8, |window, minute| {
                let divisor = if change_in_holdout && window >= 6 {
                    120.0
                } else {
                    3.0
                };
                Some((minute - 45).max(0) as f64 / divisor)
            })
        };
        let steady = calibrate_quotas(legacy(false), &[], after(8));
        assert!(!steady[0].previous_period_disabled);
        let changed = calibrate_quotas(legacy(true), &[], after(8));
        assert!(changed[0].previous_period_disabled);
        assert!(EstimateTuning::of(&changed[0]).previous_period_disabled);
        let insufficient = calibrate_quotas(windows(2, bursts), &changed, after(8) + TUNE_EVERY_MS);
        assert!(insufficient[0].previous_period_disabled);
    }

    #[test]
    fn compatible_unknowns_stay_in_one_cycle() {
        let mut readings = windows(1, |_, minute| Some(minute as f64 / 6.0));
        for item in readings.iter_mut().skip(5).take(5) {
            item.pace_scope = Some("same-plan".to_string());
        }
        let mut history = QuotaPaceHistory::default();
        history.load(readings);
        let cycles = finished_cycles(&history, after(1));
        assert_eq!(cycles.len(), 1);
        assert_eq!(cycles[0].points.len(), 20);
    }

    #[test]
    fn a_replay_reads_nothing_from_later() {
        let mut history = QuotaPaceHistory::default();
        history.load(windows(1, bursts));
        let cycles = finished_cycles(&history, after(1));
        let full = estimate_at(&cycles[0], 0.25, EstimateTuning::default(), false).unwrap();
        let mut changed = windows(1, bursts);
        for reading in changed.iter_mut().filter(|item| item.read_at > full.at) {
            reading.used_percent = Some(90.0);
        }
        let mut history = QuotaPaceHistory::default();
        history.load(changed);
        let cycles = finished_cycles(&history, after(1));
        let later = estimate_at(&cycles[0], 0.25, EstimateTuning::default(), false).unwrap();
        // Both guessed the same share at the reset, whatever came after: before
        // it was 76 percent, afterwards 10, and the guess lies below both.
        let before = 76.0 - full.error;
        let afterwards = 10.0 + later.error;
        assert!((before - afterwards).abs() < 0.001);
    }
}
