// What the lead can plan with: how a weekly quota can be used up until its
// reset without running into the five-hour limit. Everything here is an
// estimate, and what cannot be estimated is left out or named as missing.

/// A projection over days needs more than one busy moment.
const MIN_PROJECTION_MS: i64 = 6 * HOUR_MS;

/// A quota period as the last reading showed it.
#[derive(Clone, Copy, Debug)]
struct PeriodNow {
    used: f64,
    resets_at: Option<i64>,
}

fn one_decimal(value: f64) -> f64 {
    let rounded = (value * 10.0).round() / 10.0;
    // JSON would show a negative zero.
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

/// Five-hour periods until the week is reset. The running one counts with what
/// is left of it, and one that the reset cuts off counts in part. Nights are
/// not left out: Agents work then too.
fn periods_until(now: i64, session: PeriodNow, week_reset: i64) -> f64 {
    let ends = session
        .resets_at
        .filter(|at| *at > now)
        .unwrap_or(now + SESSION_MS);
    let running = (100.0 - session.used).clamp(0.0, 100.0) / 100.0;
    running + (week_reset - ends).max(0) as f64 / SESSION_MS as f64
}

/// The rate a projection over days goes by and what it is based on.
fn projection_rate(
    now: i64,
    period: PeriodNow,
    weekly: bool,
    rate: Option<BurnRate>,
) -> Option<(f64, &'static str)> {
    if let Some(rate) = rate.filter(|rate| rate.usable_at(MIN_PROJECTION_MS)) {
        return Some((rate.per_ms, rate.basis()));
    }
    // Without readings of its own the week still tells its average.
    let since_begin = WEEK_MS - (period.resets_at? - now);
    (weekly && since_begin >= MIN_PROJECTION_MS)
        .then(|| (period.used / since_begin as f64, "weekAverage"))
}

/// What will be left at the reset and what that is based on.
fn left_at_reset(
    now: i64,
    week: PeriodNow,
    week_reset: i64,
    rate: Option<BurnRate>,
) -> Option<(f64, &'static str)> {
    let time_left = (week_reset - now) as f64;
    let (per_ms, basis) = projection_rate(now, week, true, rate)?;
    Some((
        (100.0 - week.used - per_ms * time_left).clamp(0.0, 100.0),
        basis,
    ))
}

fn week_plan(
    now: i64,
    week: PeriodNow,
    session: Option<PeriodNow>,
    exchange: QuotaExchange,
    rate: Option<BurnRate>,
) -> Option<Value> {
    let week_reset = week.resets_at.filter(|at| *at > now)?;
    let left = 100.0 - week.used;
    if left <= 0.0 {
        return None;
    }
    let passed = (WEEK_MS - (week_reset - now)).clamp(0, WEEK_MS) as f64 / WEEK_MS as f64;
    let mut plan = json!({
        "estimate": true,
        "aheadPercent": one_decimal(week.used - passed * 100.0),
    });
    if let Some((left, basis)) = left_at_reset(now, week, week_reset, rate) {
        plan["leftAtResetPercent"] = json!(one_decimal(left));
        plan["leftAtResetBasis"] = json!(basis);
        if basis == "previousPeriods" {
            if let Some(rate) = rate {
                rate.describe(&mut plan);
            }
        }
    }
    let Some(session) = session else {
        return Some(plan);
    };
    let periods = periods_until(now, session, week_reset);
    plan["fiveHourPeriodsLeft"] = json!(one_decimal(periods));
    plan["periodSamples"] = json!(exchange.samples);
    let Some(week_per_session) = exchange.week_per_session else {
        plan["periodSamplesNeeded"] = json!(MIN_EXCHANGE_SAMPLES);
        return Some(plan);
    };
    let usable = periods * week_per_session;
    plan["weekPerPeriodPercent"] = json!(one_decimal(week_per_session));
    plan["usePerPeriodPercent"] = json!(if usable <= left {
        100.0
    } else {
        (left / usable * 100.0).round()
    });
    plan["cannotUsePercent"] = json!(one_decimal((left - usable).max(0.0)));
    Some(plan)
}

/// Pre-midnight and post-midnight readings further apart than this leave
/// today's usage unknown instead of attributing yesterday's spend to today.
const MAX_MIDNIGHT_BASELINE_GAP_MS: i64 = HOUR_MS;

fn local_day_start_ms(now_ms: i64) -> Option<i64> {
    use chrono::TimeZone;
    let local = chrono::DateTime::from_timestamp_millis(now_ms)?.with_timezone(&chrono::Local);
    let date = local.date_naive();
    // If local 00:00 does not exist (DST spring-forward gap), pick the first
    // valid local minute of that calendar date.
    for minute in 0..=180 {
        let Some(naive) = date.and_hms_opt(minute / 60, minute % 60, 0) else {
            continue;
        };
        if let Some(start) = chrono::Local
            .from_local_datetime(&naive)
            .earliest()
            .or_else(|| chrono::Local.from_local_datetime(&naive).latest())
        {
            return Some(start.timestamp_millis());
        }
    }
    None
}

fn today_start_used(
    week_points: &[QuotaPacePoint],
    week_reset: i64,
    day_start_ms: i64,
) -> Option<f64> {
    if week_reset - WEEK_MS >= day_start_ms {
        return Some(0.0);
    }
    let before = week_points.iter().rev().find(|point| {
        same_reset_window(point.resets_at, Some(week_reset))
            && point.fetched_at <= day_start_ms
            && point.used_percent.is_some()
    })?;
    let before_gap = day_start_ms.saturating_sub(before.last_seen_at);
    if before_gap > MAX_MIDNIGHT_BASELINE_GAP_MS {
        let after = week_points.iter().find(|point| {
            same_reset_window(point.resets_at, Some(week_reset))
                && point.fetched_at >= day_start_ms
                && point.used_percent.is_some()
        })?;
        if after.fetched_at.saturating_sub(before.last_seen_at) > MAX_MIDNIGHT_BASELINE_GAP_MS {
            return None;
        }
    }
    before.used_percent
}

fn attach_daily_target(
    plan: &mut Value,
    now: i64,
    day_start_ms: i64,
    week: PeriodNow,
    week_points: &[QuotaPacePoint],
) {
    let Some(week_reset) = week.resets_at.filter(|at| *at > now) else {
        return;
    };
    let left = (100.0 - week.used).max(0.0);
    if let Some(start_used) = today_start_used(week_points, week_reset, day_start_ms) {
        let today_used = (week.used - start_used).max(0.0);
        let start_left = (100.0 - start_used).max(0.0);
        let days_from_start = ((week_reset - day_start_ms) as f64 / DAY_MS as f64).max(1.0);
        let daily_target = start_left / days_from_start;
        let today_left = (daily_target - today_used).max(0.0);
        plan["dailyTargetPercent"] = json!(one_decimal(daily_target));
        plan["todayUsedPercent"] = json!(one_decimal(today_used));
        plan["todayLeftPercent"] = json!(one_decimal(today_left));
    } else {
        let days_left = ((week_reset - now) as f64 / DAY_MS as f64).max(1.0);
        plan["dailyTargetPercent"] = json!(one_decimal(left / days_left));
    }
}

/// A weekly limit of the whole Agent, the only one that has to be used up.
pub(crate) fn is_weekly_period(period: &Value) -> bool {
    PeriodScope::from_value(period.get("scope")) == PeriodScope::Blocking
        && period["label"].as_str().and_then(window_ms) == Some(WEEK_MS)
}

/// The whole-Agent period of a length. Limits of single models and paid extra
/// usage are never planned with.
fn blocking_period(row: &Value, length: i64) -> Option<(String, PeriodNow)> {
    row["periods"].as_array()?.iter().find_map(|period| {
        let label = period["label"].as_str()?;
        let fits = PeriodScope::from_value(period.get("scope")) == PeriodScope::Blocking
            && window_ms(label) == Some(length);
        let now = PeriodNow {
            used: finite(period.get("usedPercent"))?,
            resets_at: period["resetsAt"].as_i64(),
        };
        fits.then(|| (label.to_string(), now))
    })
}

fn attach_plan(
    row: &mut Value,
    agent: &str,
    account: Option<&str>,
    fetched_at: Option<i64>,
    pace_scope: Option<&str>,
    history: &QuotaPaceHistory,
) {
    let Some(now) = fetched_at else {
        return;
    };
    let Some((week_label, week)) = blocking_period(row, WEEK_MS) else {
        return;
    };
    let session = blocking_period(row, SESSION_MS);
    let week_points = history.points(agent, account, &week_label);
    let exchange = session
        .as_ref()
        .map(|(label, _)| quota_exchange(history.points(agent, account, label), week_points))
        .unwrap_or_default();
    let current = QuotaPacePoint {
        fetched_at: now,
        last_seen_at: now,
        used_percent: Some(week.used),
        remaining_amount: None,
        resets_at: week.resets_at,
        pace_scope: pace_scope.map(str::to_owned),
    };
    let rate = history.burn_rate(agent, account, &week_label, &current);
    let session = session.map(|(_, period)| period);
    let Some(mut plan) = week_plan(now, week, session, exchange, rate) else {
        return;
    };
    if let Some(day_start_ms) = local_day_start_ms(now) {
        attach_daily_target(&mut plan, now, day_start_ms, week, week_points);
    }
    if let Some(week_reset) = week.resets_at {
        if let Some(breakdown) =
            history.usage_breakdown(agent, account, week_reset - WEEK_MS, week.used)
        {
            plan["usageBreakdown"] = breakdown;
        }
    }
    let cannot_use = plan["cannotUsePercent"].as_f64().unwrap_or_default();
    let gross_week_left = (100.0 - week.used - cannot_use).max(0.0);
    // Reserve the share of remaining quota consumed by Lead and Other chats so
    // "how many more fit" stays consistent with the overall run-out projection.
    let worker_share = plan
        .get("usageBreakdown")
        .and_then(|breakdown| {
            let workers = breakdown.get("workersPercent").and_then(Value::as_f64)?;
            (week.used > 0.0).then(|| (workers / week.used).clamp(0.0, 1.0))
        })
        .unwrap_or(1.0);
    if worker_share < 1.0 {
        plan["workerSharePercent"] = json!(one_decimal(worker_share * 100.0));
    }
    let net_worker_week_left = gross_week_left * worker_share;
    if !agent_supports_token_usage(agent) {
        plan["workUsageStatus"] = json!("noData");
    } else {
        let work = history.work_kinds(
            agent,
            account,
            chrono::Utc::now().timestamp_millis().max(now),
            net_worker_week_left,
            session.and_then(|session| {
                Some((
                    100.0 - session.used,
                    session.resets_at?.min(week.resets_at?),
                ))
            }),
        );
        if work.is_empty() {
            plan["workSamplesNeeded"] = json!(MIN_WORK_SAMPLES);
        } else {
            plan["usualWork"] = json!(work);
        }
    }
    let accuracy = history.calibration.accuracy(agent, &week_label);
    if let Some(error) = accuracy.get("errorPercent") {
        plan["recentError"] = json!({ "percent": error, "estimates": accuracy["samples"] });
    }
    if let Some(work_accuracy) = history
        .calibration
        .work_estimate_accuracy(agent)
        .or_else(|| history.work_estimate_accuracy(agent))
    {
        plan["workEstimateAccuracy"] = work_accuracy;
    }
    row["plan"] = plan;
}

#[cfg(test)]
mod quota_plan_tests {
    use super::*;

    const NOW: i64 = 1_000_000_000_000;

    fn period(used: f64, resets_in: i64) -> PeriodNow {
        PeriodNow {
            used,
            resets_at: Some(NOW + resets_in),
        }
    }

    fn exchange(week_per_session: Option<f64>) -> QuotaExchange {
        QuotaExchange {
            week_per_session,
            samples: 4,
        }
    }

    #[test]
    fn what_is_left_is_spread_over_the_periods_that_are_left() {
        // Half of the running period and four more of them.
        let session = period(50.0, HOUR_MS);
        let week = period(70.0, HOUR_MS + 4 * SESSION_MS);
        let plan = week_plan(NOW, week, Some(session), exchange(Some(10.0)), None).unwrap();
        assert_eq!(plan["fiveHourPeriodsLeft"], 4.5);
        assert_eq!(plan["usePerPeriodPercent"], 67.0);
        assert_eq!(plan["cannotUsePercent"], 0.0);
        assert_eq!(plan["weekPerPeriodPercent"], 10.0);
        assert_eq!(plan["periodSamples"], 4);
        // 87.5% of the week has passed.
        assert_eq!(plan["aheadPercent"], -17.5);
        assert_eq!(plan["leftAtResetBasis"], "weekAverage");
        assert_eq!(plan["leftAtResetPercent"], 20.0);
    }

    #[test]
    fn what_full_periods_cannot_use_is_named() {
        let week = period(40.0, SESSION_MS);
        let session = period(0.0, SESSION_MS);
        let plan = week_plan(NOW, week, Some(session), exchange(Some(12.0)), None).unwrap();
        assert_eq!(plan["usePerPeriodPercent"], 100.0);
        assert_eq!(plan["cannotUsePercent"], 48.0);
    }

    #[test]
    fn missing_data_gives_no_target() {
        let week = period(1.0, WEEK_MS - HOUR_MS);
        let session = period(5.0, HOUR_MS);
        let plan = week_plan(NOW, week, Some(session), exchange(None), None).unwrap();
        assert!(plan.get("usePerPeriodPercent").is_none());
        assert_eq!(plan["periodSamplesNeeded"], MIN_EXCHANGE_SAMPLES);
        // The week has just begun, and one short stretch proves nothing.
        assert!(plan.get("leftAtResetPercent").is_none());
        let short = BurnRate {
            per_ms: 1.0,
            span_ms: HOUR_MS,
            min_span_ms: None,
            previous_periods: 0,
            corroborated: true,
            identified: true,
        };
        let plan = week_plan(NOW, week, None, exchange(None), Some(short)).unwrap();
        assert!(plan.get("leftAtResetPercent").is_none());
        assert!(plan.get("fiveHourPeriodsLeft").is_none());

        let no_reset = PeriodNow {
            used: 10.0,
            resets_at: None,
        };
        assert!(week_plan(NOW, no_reset, None, exchange(None), None).is_none());
        let used_up = period(100.0, DAY_MS);
        assert!(week_plan(NOW, used_up, None, exchange(None), None).is_none());
    }

    #[test]
    fn the_recent_pace_comes_before_the_average() {
        let rate = BurnRate {
            per_ms: 40.0 / DAY_MS as f64,
            span_ms: DAY_MS,
            min_span_ms: None,
            previous_periods: 0,
            corroborated: true,
            identified: true,
        };
        let plan = week_plan(NOW, period(50.0, DAY_MS), None, exchange(None), Some(rate)).unwrap();
        assert_eq!(plan["leftAtResetBasis"], "recentPace");
        assert_eq!(plan["leftAtResetPercent"], 10.0);
    }

    #[test]
    fn only_a_weekly_limit_of_the_whole_agent_is_planned() {
        let payload = |provider: &str, key: &str| {
            json!({"snapshots": [{
                "provider": provider,
                "accountId": "default",
                "status": "ok",
                "updatedAt": NOW,
                key: [{"label": "Weekly", "name": "Weekly", "usedPercent": 40.0, "resetsAt": NOW + DAY_MS}],
            }]})
        };
        let plan = |provider: &str, key: &str| {
            let view = project_dispatch_quotas(
                &payload(provider, key),
                &[provider.to_string()],
                QuotaReading::Current { from_cache: false },
                &QuotaPaceHistory::default(),
            );
            let rows = view["agents"].as_array().unwrap();
            let row = rows.iter().find(|row| row["agent"] == provider).unwrap();
            row.get("plan").cloned()
        };
        assert!(plan("claude", "windows").is_some());
        assert!(plan("claude", "buckets").is_none());
    }

    #[test]
    fn daily_target_computes_today_used_and_left_from_local_day_start() {
        let day_start = NOW - 12 * HOUR_MS;
        let reset = day_start + 4 * DAY_MS;
        let week = PeriodNow {
            used: 28.0,
            resets_at: Some(reset),
        };
        let points = [QuotaPacePoint {
            fetched_at: day_start - 15 * 60_000,
            last_seen_at: day_start - 15 * 60_000,
            used_percent: Some(20.0),
            remaining_amount: None,
            resets_at: Some(reset),
            pace_scope: None,
        }];
        let mut plan = json!({});
        attach_daily_target(&mut plan, NOW, day_start, week, &points);
        assert_eq!(plan["dailyTargetPercent"], 20.0);
        assert_eq!(plan["todayUsedPercent"], 8.0);
        assert_eq!(plan["todayLeftPercent"], 12.0);

        // Overspent today clamps todayLeftPercent to 0.
        let mut over = json!({});
        attach_daily_target(
            &mut over,
            NOW,
            day_start,
            PeriodNow {
                used: 45.0,
                resets_at: Some(reset),
            },
            &points,
        );
        assert_eq!(over["dailyTargetPercent"], 20.0);
        assert_eq!(over["todayUsedPercent"], 25.0);
        assert_eq!(over["todayLeftPercent"], 0.0);

        // Cycle reset today treats start-of-day usage as 0%.
        let reset_today = day_start + WEEK_MS + HOUR_MS;
        let mut fresh = json!({});
        attach_daily_target(
            &mut fresh,
            NOW,
            day_start,
            PeriodNow {
                used: 7.0,
                resets_at: Some(reset_today),
            },
            &[],
        );
        assert_eq!(fresh["todayUsedPercent"], 7.0);
        assert!(fresh["dailyTargetPercent"].as_f64().unwrap() > 14.0);

        // Without a midnight reading, only dailyTargetPercent is reported.
        let mut no_baseline = json!({});
        attach_daily_target(&mut no_baseline, NOW, day_start, week, &[]);
        assert_eq!(no_baseline["dailyTargetPercent"], one_decimal(72.0 / 3.5));
        assert!(no_baseline.get("todayUsedPercent").is_none());
        assert!(no_baseline.get("todayLeftPercent").is_none());

        // Pre-midnight gap > 1 hour leaves today's usage unknown so stale
        // yesterday spend is never charged to today.
        let stale_before = [
            QuotaPacePoint {
                fetched_at: day_start - 2 * HOUR_MS,
                last_seen_at: day_start - 2 * HOUR_MS,
                used_percent: Some(20.0),
                remaining_amount: None,
                resets_at: Some(reset),
                pace_scope: None,
            },
            QuotaPacePoint {
                fetched_at: day_start + 15 * 60_000,
                last_seen_at: day_start + 15 * 60_000,
                used_percent: Some(40.0),
                remaining_amount: None,
                resets_at: Some(reset),
                pace_scope: None,
            },
        ];
        let mut gap_plan = json!({});
        attach_daily_target(&mut gap_plan, NOW, day_start, week, &stale_before);
        assert!(gap_plan.get("todayUsedPercent").is_none());
        assert!(gap_plan.get("todayLeftPercent").is_none());
        assert!(gap_plan.get("dailyTargetPercent").is_some());

        // Less than 1 day left clamps denominator to 1.0 (target = remaining).
        let mut last_day = json!({});
        attach_daily_target(
            &mut last_day,
            NOW,
            day_start,
            PeriodNow {
                used: 85.0,
                resets_at: Some(NOW + 6 * HOUR_MS),
            },
            &[],
        );
        assert_eq!(last_day["dailyTargetPercent"], 15.0);
    }
}
