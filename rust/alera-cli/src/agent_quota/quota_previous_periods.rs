const MAX_PREVIOUS_PERIODS: usize = 6;

const DEFAULT_PREVIOUS_PERIOD_HALF_LIFE: f64 = 2.0;

/// Estimate from the whole window. A session observed reaching its cap
/// earlier uses the elapsed time at that reading.
fn completed_period_rate(points: &[QuotaPacePoint], length: i64) -> Option<f64> {
    let last = points.last()?;
    let used = last.used_percent?.clamp(0.0, 100.0);
    if used <= 0.0 {
        return None;
    }
    let mut elapsed = length;
    if length == SESSION_MS && used == 100.0 {
        let start = last.resets_at?.saturating_sub(length);
        if let Some(cap) = points
            .iter()
            .find(|p| p.used_percent.is_some_and(|used| used >= 100.0))
        {
            let to_cap = cap.fetched_at.saturating_sub(start);
            if to_cap > 0 {
                elapsed = to_cap.clamp(MIN_PACE_GAP_MS, length);
            }
        }
    }
    Some(used / elapsed as f64)
}

fn take_recent_period<'a>(
    points: &mut &'a [QuotaPacePoint],
    scope: &mut Option<&'a str>,
) -> Option<&'a [QuotaPacePoint]> {
    let source = *points;
    let mut later = source.last()?;
    if !extend_pace_scope(scope, later) {
        return None;
    }
    let mut start = source.len() - 1;
    while start > 0 {
        let older = &source[start - 1];
        if did_reset_between(older, later) || !extend_pace_scope(scope, older) {
            break;
        }
        start -= 1;
        later = older;
    }
    let (rest, group) = source.split_at(start);
    *points = rest;
    Some(group)
}

/// Only traverse a chain of observed, regular boundaries in one scope.
/// Sessions that never started can leave a gap between consecutive resets.
fn regular_boundary(last: &QuotaPacePoint, next: &QuotaPacePoint, length: i64) -> bool {
    let (Some(before), Some(after)) = (last.resets_at, next.resets_at) else {
        return false;
    };
    compatible_pace_scopes(last.pace_scope.as_deref(), next.pace_scope.as_deref())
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
) -> Option<(f64, usize, bool)> {
    let mut identified = current.pace_scope.is_some();
    let mut scope = current.pace_scope.as_deref();
    let reset = current.resets_at?;
    if !(current.fetched_at < reset
        && reset.saturating_sub(current.fetched_at) <= length + RESET_WINDOW_TOLERANCE_MS)
    {
        return None;
    }
    let mut points =
        &points[..points.partition_point(|point| point.fetched_at < current.fetched_at)];
    let mut next = current;
    if points
        .last()
        .is_some_and(|last| !did_reset_between(last, current))
    {
        next = take_recent_period(&mut points, &mut scope)?.first()?;
    }
    let (mut total, mut weights, mut count) = (0.0, 0.0, 0);
    while let Some(group) = take_recent_period(&mut points, &mut scope) {
        let last = group.last()?;
        if !regular_boundary(last, next, length)
            || current.fetched_at - last.fetched_at > QUOTA_HISTORY_MS
        {
            break;
        }
        let started_mid_period = points
            .last()
            .is_some_and(|before| same_reset_window(before.resets_at, last.resets_at));
        if !started_mid_period
            && finished_reset(group, Some(next), length, current.fetched_at).is_some()
            && group.first()?.fetched_at
                >= last
                    .resets_at?
                    .saturating_sub(length + RESET_WINDOW_TOLERANCE_MS)
        {
            if let Some(rate) = completed_period_rate(group, length).filter(|rate| *rate > 0.0) {
                let weight = 0.5_f64.powf(count as f64 / half_life);
                identified &= group
                    .iter()
                    .all(|point| point.pace_scope == current.pace_scope);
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
    (count > 0).then(|| (total / weights, count, identified))
}

fn estimate_burn_rate(
    points: &[QuotaPacePoint],
    agent: &str,
    label: &str,
    current: &QuotaPacePoint,
    tuning: EstimateTuning,
) -> Option<BurnRate> {
    let observed = burn_rate_of(points, agent, label, current, tuning);
    let Some(length) = period_length(label).filter(|length| {
        !tuning.previous_period_disabled
            && agent != "agy"
            && matches!(*length, SESSION_MS | WEEK_MS)
            && current.used_percent.is_some()
    }) else {
        return observed;
    };
    let half_life = tuning
        .previous_period_half_life
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(DEFAULT_PREVIOUS_PERIOD_HALF_LIFE);
    let Some((prior, count, identified)) = previous_period_rate(points, current, length, half_life)
    else {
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
        identified,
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
    fn whole_session_rates_favor_newer_periods_and_fade_into_current_use() {
        let start = BASE + 2 * SESSION_MS;
        let reset = start + SESSION_MS;
        let mut points = session(BASE, 20.0).to_vec();
        points.extend(session(BASE + SESSION_MS, 40.0));
        let initial = reading(start, reset, 5.0);
        let prior = estimate_burn_rate(&points, "codex", "Session", &initial, tuning()).unwrap();
        assert_eq!(prior.previous_periods, 2);
        assert!((prior.per_ms * HOUR_MS as f64 - 20.0 / 3.0).abs() < 0.001);
        assert!(!prior.corroborated);

        points.push(initial);
        let mid = reading(start + HOUR_MS / 2, reset, 10.0);
        let mixed = estimate_burn_rate(&points, "codex", "Session", &mid, tuning()).unwrap();
        assert!((prior.per_ms..10.0 / HOUR_MS as f64).contains(&mixed.per_ms));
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
        history.load(
            session(BASE, 80.0)
                .into_iter()
                .map(|point| QuotaPeriodReading {
                    agent: "codex".to_string(),
                    account_key: "default".to_string(),
                    period_label: "Session".to_string(),
                    pace_scope: None,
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
            "windows":[{ "label":"Session", "usedPercent":50.0, "resetsAt":reset }]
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
        assert_eq!(pace["estimatedRemainingMs"], 25 * HOUR_MS / 8);
        attach_quota_forecasts(&mut payload, &history, start);
        let forecast = &payload["snapshots"][0]["shortForecasts"][0];
        assert_eq!(forecast["basis"], pace["basis"]);
        assert_eq!(forecast["runsOutAt"], pace["runsOutAt"]);
        assert!(payload["snapshots"][0].get("paceScope").is_none());
    }

    #[test]
    fn early_irregular_and_conflicting_boundaries_do_not_borrow() {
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
        ] {
            assert!(previous_period_rate(&points, &current, SESSION_MS, 1.0).is_none());
        }
        let unknown = QuotaPacePoint {
            pace_scope: None,
            ..normal.clone()
        };
        assert!(previous_period_rate(&points, &unknown, SESSION_MS, 1.0).is_some());
        assert!(estimate_burn_rate(&points, "agy", "5 Hour", &normal, tuning()).is_none());
        assert!(estimate_burn_rate(
            &points,
            "codex",
            "Session",
            &normal,
            EstimateTuning {
                previous_period_disabled: true,
                ..EstimateTuning::default()
            }
        )
        .is_none());
    }

    #[test]
    fn claude_without_account_uuid_can_borrow_stored_usage() {
        let metadata = json!({"subscriptionType":"max", "rateLimitTier":"default"});
        let scope = claude_quota_pace_scope(&metadata, &json!({}));
        assert!(scope.is_none());
        let mut points = session(BASE, 50.0);
        for point in &mut points {
            point.pace_scope.clone_from(&scope);
        }
        let mut current = reading(BASE + SESSION_MS, BASE + 2 * SESSION_MS, 0.0);
        current.pace_scope = scope;
        let rate = estimate_burn_rate(
            &points,
            "claude",
            "5 Hour",
            &current,
            EstimateTuning::default(),
        )
        .unwrap();
        assert_eq!(rate.previous_periods, 1);
        // Shown, and marked so that nothing is decided by it.
        assert!(!rate.identified);
        let mut described = json!({});
        rate.describe(&mut described);
        assert_eq!(described["accountVerified"], false);
    }

    #[test]
    fn an_unknown_period_cannot_bridge_two_different_known_scopes() {
        let start = BASE + 2 * SESSION_MS;
        let mut points = session(BASE, 50.0).to_vec();
        let mut unknown = session(BASE + SESSION_MS, 40.0);
        for point in &mut unknown {
            point.pace_scope = None;
        }
        points.extend(unknown);
        let current = QuotaPacePoint {
            pace_scope: Some("different-plan".to_string()),
            ..reading(start, start + SESSION_MS, 0.0)
        };
        let (_, count, _) = previous_period_rate(&points, &current, SESSION_MS, 1.0).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn a_full_session_uses_time_to_cap_and_an_unused_session_has_no_rate() {
        let mut used = session(BASE, 100.0);
        assert_eq!(
            completed_period_rate(&used, SESSION_MS),
            Some(100.0 / (2 * HOUR_MS) as f64)
        );
        used = session(BASE, 0.0);
        assert_eq!(completed_period_rate(&used, SESSION_MS), None);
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
