const MAX_PREVIOUS_PERIODS: usize = 6;

/// A calendar week includes its quiet hours. For a session, average only
/// intervals where quota actually fell, including the time between polls.
fn completed_period_rate(points: &[QuotaPacePoint], length: i64) -> Option<f64> {
    if length == WEEK_MS {
        return Some(points.last()?.used_percent? / length as f64);
    }
    let mut consumed = 0.0;
    let mut active_ms = 0;
    for pair in points.windows(2) {
        let used = pair[1].used_percent? - pair[0].used_percent?;
        let elapsed = pair[1].fetched_at - pair[0].last_seen_at;
        if used > RESET_DELTA_EPSILON && elapsed >= MIN_PACE_GAP_MS {
            consumed += used;
            active_ms += elapsed;
        }
    }
    (active_ms > 0).then(|| consumed / active_ms as f64)
}

/// Only traverse a chain of observed, regular boundaries in one scope.
/// Sessions that never started can leave a gap between consecutive resets.
fn regular_boundary(last: &QuotaPacePoint, next: &QuotaPacePoint, length: i64) -> bool {
    let (Some(before), Some(after)) = (last.resets_at, next.resets_at) else {
        return false;
    };
    last.pace_scope == next.pace_scope
        && next.fetched_at >= before.saturating_sub(RESET_WINDOW_TOLERANCE_MS)
        && next.fetched_at >= after.saturating_sub(length + RESET_WINDOW_TOLERANCE_MS)
        && next.fetched_at < after
        && if length == WEEK_MS {
            before.saturating_add(length).abs_diff(after) <= RESET_WINDOW_TOLERANCE_MS as u64
        } else {
            after.saturating_sub(before) >= length - RESET_WINDOW_TOLERANCE_MS
        }
}

fn previous_period_rate(
    points: &[QuotaPacePoint],
    current: &QuotaPacePoint,
    length: i64,
    half_life: f64,
) -> Option<(f64, usize)> {
    let scope = current.pace_scope.as_deref()?;
    if scope.is_empty() {
        return None;
    }
    let reset = current.resets_at?;
    if !(current.fetched_at < reset
        && reset.saturating_sub(current.fetched_at) <= length + RESET_WINDOW_TOLERANCE_MS)
    {
        return None;
    }
    let points = &points[..points.partition_point(|point| point.fetched_at < current.fetched_at)];
    let mut groups = points
        .chunk_by(|older, newer| !did_reset_between(older, newer))
        .rev()
        .peekable();
    let mut next = current;
    if groups
        .peek()
        .and_then(|group| group.last())
        .is_some_and(|last| !did_reset_between(last, current))
    {
        next = groups.next()?.first()?;
    }
    let (mut total, mut weights, mut count) = (0.0, 0.0, 0);
    for (age, group) in groups.enumerate() {
        let last = group.last()?;
        if !regular_boundary(last, next, length)
            || current.fetched_at - last.fetched_at > QUOTA_HISTORY_MS
        {
            break;
        }
        if finished_reset(group, Some(next), length, current.fetched_at).is_some()
            && group.first()?.fetched_at
                >= last
                    .resets_at?
                    .saturating_sub(length + RESET_WINDOW_TOLERANCE_MS)
        {
            if let Some(rate) = completed_period_rate(group, length).filter(|rate| *rate > 0.0) {
                let weight = 0.5_f64.powf(age as f64 / half_life);
                total += rate * weight;
                weights += weight;
                count += 1;
                if count == MAX_PREVIOUS_PERIODS {
                    break;
                }
            }
        }
        next = group.first()?;
    }
    (count > 0).then(|| (total / weights, count))
}

fn estimate_burn_rate(
    points: &[QuotaPacePoint],
    agent: &str,
    label: &str,
    current: &QuotaPacePoint,
    tuning: EstimateTuning,
) -> Option<BurnRate> {
    let observed = burn_rate_of(points, agent, label, current, tuning);
    let Some((length, half_life)) = period_length(label)
        .filter(|length| agent != "agy" && matches!(*length, SESSION_MS | WEEK_MS))
        .zip(
            tuning
                .previous_period_half_life
                .filter(|value| value.is_finite() && *value > 0.0),
        )
        .filter(|_| current.used_percent.is_some())
    else {
        return observed;
    };
    let Some((prior, count)) = previous_period_rate(points, current, length, half_life) else {
        return observed;
    };
    let evidence_span = tuning.min_span_ms.unwrap_or(if length == WEEK_MS {
        MIN_PROJECTION_MS
    } else {
        MIN_SCREEN_SPAN_MS
    });
    let blend_span = (length / 5).max(evidence_span.saturating_mul(2));
    let span_ms = observed.map_or(0, |rate| rate.span_ms);
    // Start with zero influence at the minimum interval where a recent rate
    // can first be measured, then fade the prior out smoothly.
    let progress = ((span_ms - MIN_PACE_GAP_MS) as f64 / blend_span as f64).clamp(0.0, 1.0);
    if progress >= 1.0 {
        return observed;
    }
    let blend = progress * progress * (3.0 - 2.0 * progress);
    let corroborated = observed.is_some_and(|rate| {
        let left = (100.0 - current.used_percent.unwrap_or(100.0)).max(0.0);
        let time = current.resets_at.unwrap_or(current.fetched_at) - current.fetched_at;
        rate.span_ms >= evidence_span && rate.per_ms * time as f64 > left
    });
    Some(BurnRate {
        per_ms: prior * (1.0 - blend) + observed.map_or(0.0, |rate| rate.per_ms) * blend,
        span_ms,
        min_span_ms: tuning.min_span_ms,
        previous_periods: count,
        corroborated,
    })
}

#[cfg(test)]
mod previous_period_quota_tests {
    use super::*;

    const BASE: i64 = 1_800_000_000_000;

    fn reading(at: i64, reset: i64, used: f64) -> QuotaPacePoint {
        QuotaPacePoint {
            fetched_at: at,
            last_seen_at: at,
            used_percent: Some(used),
            remaining_amount: None,
            resets_at: Some(reset),
            pace_scope: Some("account-plan".to_string()),
        }
    }

    fn tuning() -> EstimateTuning {
        EstimateTuning {
            previous_period_half_life: Some(1.0),
            ..EstimateTuning::default()
        }
    }

    fn session(start: i64, fast: f64) -> [QuotaPacePoint; 5] {
        let reset = start + SESSION_MS;
        let mut initial = reading(start, reset, 0.0);
        initial.last_seen_at = start + HOUR_MS;
        [
            initial,
            reading(start + 2 * HOUR_MS, reset, fast),
            reading(start + 3 * HOUR_MS, reset, fast),
            reading(start + 4 * HOUR_MS, reset, fast),
            reading(reset - 10 * MIN_PACE_GAP_MS, reset, fast),
        ]
    }

    #[test]
    fn active_session_rates_favor_newer_periods_and_fade_into_current_use() {
        let start = BASE + 2 * SESSION_MS;
        let reset = start + SESSION_MS;
        let mut points = session(BASE, 20.0).to_vec();
        points.extend(session(BASE + SESSION_MS, 40.0));
        let initial = reading(start, reset, 5.0);
        let prior = estimate_burn_rate(&points, "codex", "Session", &initial, tuning()).unwrap();
        assert_eq!(prior.previous_periods, 2);
        assert!((prior.per_ms * HOUR_MS as f64 - 100.0 / 3.0).abs() < 0.001);
        assert!(!prior.corroborated);

        points.push(initial);
        let mid = reading(start + HOUR_MS / 2, reset, 10.0);
        let mixed = estimate_burn_rate(&points, "codex", "Session", &mid, tuning()).unwrap();
        assert!((10.0 / HOUR_MS as f64..prior.per_ms).contains(&mixed.per_ms));
        assert_eq!(mixed.previous_periods, 2);
        assert!(!mixed.corroborated);
        let later = reading(start + 2 * HOUR_MS, reset, 30.0);
        let recent = estimate_burn_rate(&points, "codex", "Session", &later, tuning()).unwrap();
        assert_eq!(recent.previous_periods, 0);
    }

    #[test]
    fn an_opening_forecast_is_shared_by_the_lead_and_apps() {
        let start = BASE + SESSION_MS;
        let reset = start + SESSION_MS;
        let mut history = QuotaPaceHistory::default();
        history.calibration.apply(vec![QuotaCalibrationRow {
            agent: "codex".to_string(),
            period_kind: "fiveHour".to_string(),
            previous_period_half_life: Some(1.0),
            ..QuotaCalibrationRow::default()
        }]);
        history.load(
            session(BASE, 80.0)
                .into_iter()
                .map(|point| QuotaPeriodReading {
                    agent: "codex".to_string(),
                    account_key: "default".to_string(),
                    period_label: "Session".to_string(),
                    pace_scope: point.pace_scope,
                    used_percent: point.used_percent,
                    remaining_amount: None,
                    resets_at: point.resets_at,
                    read_at: point.fetched_at,
                    last_read_at: point.last_seen_at,
                })
                .collect(),
        );
        let mut payload = json!({"snapshots":[{ "provider":"codex", "accountId":"default",
            "status":"ok", "updatedAt":start, "paceScope":"account-plan",
            "windows":[{ "label":"Session", "usedPercent":0.0, "resetsAt":reset }]
        }]});
        let view = project_dispatch_quotas(
            &payload,
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &history,
        );
        let codex = view["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        let pace = &codex["periods"][0]["pace"];
        assert_eq!(pace["basis"], "previousPeriods");
        assert_eq!(pace["previousPeriodCount"], 1);
        assert_eq!(pace["currentPeriodCorroborated"], false);
        assert_eq!(pace["estimatedRemainingMs"], 5 * HOUR_MS / 4);
        attach_quota_forecasts(&mut payload, &history, start);
        let forecast = &payload["snapshots"][0]["shortForecasts"][0];
        assert_eq!(forecast["basis"], pace["basis"]);
        assert_eq!(forecast["runsOutAt"], pace["runsOutAt"]);
        assert!(payload["snapshots"][0].get("paceScope").is_none());
    }

    #[test]
    fn early_irregular_and_unverified_boundaries_do_not_borrow() {
        let points = session(BASE, 50.0);
        let start = BASE + SESSION_MS;
        let normal = reading(start, start + SESSION_MS, 0.0);
        assert!(previous_period_rate(&points, &normal, SESSION_MS, 1.0).is_some());
        for current in [
            reading(start - HOUR_MS, start + SESSION_MS - HOUR_MS, 0.0),
            reading(start, start + 2 * SESSION_MS, 0.0),
            QuotaPacePoint {
                pace_scope: Some("different-plan".to_string()),
                ..normal.clone()
            },
            QuotaPacePoint {
                pace_scope: None,
                ..normal.clone()
            },
        ] {
            assert!(previous_period_rate(&points, &current, SESSION_MS, 1.0).is_none());
        }
        assert!(estimate_burn_rate(&points, "agy", "5 Hour", &normal, tuning()).is_none());
    }

    #[test]
    fn a_week_counts_quiet_time_and_projects_from_the_new_balance() {
        let reset = BASE + WEEK_MS;
        let points: Vec<_> = (0..7)
            .map(|day| reading(BASE + day * DAY_MS, reset, if day < 2 { 0.0 } else { 50.0 }))
            .chain([reading(reset - HOUR_MS, reset, 50.0)])
            .collect();
        let current = reading(reset, reset + WEEK_MS, 10.0);
        let rate = estimate_burn_rate(&points, "codex", "Weekly", &current, tuning()).unwrap();
        assert_eq!(rate.previous_periods, 1);
        let week = PeriodNow {
            used: 10.0,
            resets_at: current.resets_at,
        };
        let (left, basis) = left_at_reset(reset, week, reset + WEEK_MS, Some(rate)).unwrap();
        assert!((left - 40.0).abs() < 0.001);
        assert_eq!(basis, "previousPeriods");
    }
}
