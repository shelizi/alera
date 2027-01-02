// What the apps show a person about how long a quota lasts. It is counted here
// only, from the same readings the lead plans with, so that no app counts again.

const MAX_HISTORY_POINTS: usize = 120;

/// A limit of seven days, also one that only some models have.
fn week_long(label: &str) -> bool {
    window_ms(label) == Some(WEEK_MS) || label.to_ascii_lowercase().ends_with(" weekly")
}

/// The one long limit a person is told about: the week of the whole Agent, else
/// the fullest week of a model group, else a longer limit of the whole Agent.
/// Five-hour and daily limits are told apart from it.
fn forecast_period(periods: &[Value]) -> Option<&Value> {
    let measured = || {
        periods.iter().filter(|period| {
            PeriodScope::from_value(period.get("scope")) != PeriodScope::Extra
                && finite(period.get("usedPercent")).is_some()
        })
    };
    let label = |period: &&Value| period["label"].as_str().unwrap_or_default().to_string();
    measured()
        .find(|period| is_weekly_period(period))
        .or_else(|| {
            measured()
                .filter(|period| week_long(&label(period)))
                .max_by(|a, b| {
                    let used = |period: &Value| finite(period.get("usedPercent")).unwrap_or(0.0);
                    used(a).total_cmp(&used(b))
                })
        })
        .or_else(|| {
            measured().find(|period| {
                let label = label(period);
                PeriodScope::from_value(period.get("scope")) == PeriodScope::Blocking
                    && window_ms(&label) != Some(SESSION_MS)
                    && !label.to_ascii_lowercase().contains("daily")
            })
        })
}

/// `unknown` where the readings do not carry a guess.
fn conclusion(
    now: i64,
    used: f64,
    resets_at: Option<i64>,
    weekly: bool,
    rate: Option<BurnRate>,
) -> Value {
    if used >= 100.0 {
        return json!({ "conclusion": "usedUp" });
    }
    let unknown = json!({ "conclusion": "unknown" });
    if resets_at.is_some_and(|reset| reset <= now) {
        return unknown;
    }
    let period = PeriodNow { used, resets_at };
    let Some((per_ms, _)) = projection_rate(now, period, weekly, rate) else {
        return unknown;
    };
    let left = 100.0 - used;
    let lasts = (per_ms > 0.0).then(|| (left / per_ms).min(MAX_ESTIMATE_MS as f64).round() as i64);
    match (resets_at, lasts) {
        (Some(reset), Some(lasts)) if lasts < reset - now => json!({
            "conclusion": "runsOut",
            "runsOutAt": now + lasts,
            "earlyByMs": reset - now - lasts,
        }),
        (Some(reset), _) => json!({
            "conclusion": "enough",
            "leftAtResetPercent": one_decimal(
                (left - per_ms * (reset - now) as f64).clamp(0.0, 100.0)
            ),
        }),
        // A quota that comes back bit by bit lasts when a whole week does not
        // empty it.
        (None, Some(lasts)) if lasts <= WEEK_MS => json!({
            "conclusion": "runsOut",
            "runsOutAt": now + lasts,
        }),
        (None, _) => json!({ "conclusion": "enough" }),
    }
}

/// The long limit of a row and its shorter ones.
fn snapshot_forecasts(
    snapshot: &Value,
    several: bool,
    history: &QuotaPaceHistory,
    now: i64,
) -> Option<(Option<Value>, Vec<Value>)> {
    let agent = quota_agent(snapshot.get("provider")?.as_str()?)?;
    let row = project_snapshot(
        agent,
        snapshot,
        QuotaReading::Current { from_cache: true },
        several,
        1,
        history,
    );
    if row["status"] != "ok" {
        return None;
    }
    let periods = row["periods"].as_array()?;
    let read_at = row["fetchedAt"].as_i64()?;
    let account = snapshot["accountId"].as_str().and_then(history_account);
    let pace_scope = quota_snapshot_pace_scope(snapshot);
    let mixed = several && account.as_deref() == Some(UNNAMED_ACCOUNT);
    let forecast_of = |period: &Value, short: Option<i64>| {
        let label = period["label"].as_str()?;
        let resets_at = period["resetsAt"].as_i64();
        // The cached reading is older than the reset.
        if resets_at.is_some_and(|reset| reset <= now) {
            return None;
        }
        let used = finite(period.get("usedPercent"))?;
        let unsure = mixed || row["estimated"] == true || period["readingPending"] == true;
        let mut forecast = if unsure {
            json!({ "conclusion": "unknown" })
        } else {
            let current = QuotaPacePoint {
                fetched_at: read_at,
                last_seen_at: read_at,
                used_percent: Some(used),
                remaining_amount: None,
                resets_at,
                pace_scope: pace_scope.clone(),
            };
            let rate = history.burn_rate(agent, account.as_deref(), label, &current);
            match short {
                Some(length) => {
                    short_conclusion(read_at, used, resets_at, length, &period["pace"], rate)
                }
                None => conclusion(read_at, used, resets_at, week_long(label), rate),
            }
        };
        if forecast["conclusion"] != "unknown" && period["pace"]["basis"] == "previousPeriods" {
            for key in [
                "basis",
                "previousPeriodCount",
                "currentPeriodCorroborated",
                "accountVerified",
            ] {
                if let Some(value) = period["pace"].get(key) {
                    forecast[key] = value.clone();
                }
            }
        }
        forecast["estimate"] = json!(true);
        forecast["periodLabel"] = json!(label);
        if short.is_some() {
            forecast["short"] = json!(true);
        }
        if let Some(reset) = resets_at {
            forecast["resetsAt"] = json!(reset);
        }
        // Only a limit with fixed periods can be compared with what came.
        if resets_at.is_some() && period_kind(label).is_some() {
            forecast["accuracy"] = history.calibration.accuracy(agent, label);
        }
        // The plan is about the week of the whole Agent.
        if !unsure && is_weekly_period(period) {
            for key in [
                "aheadPercent",
                "dailyTargetPercent",
                "todayUsedPercent",
                "todayLeftPercent",
                "usageBreakdown",
                "workerSharePercent",
                "fiveHourPeriodsLeft",
                "usePerPeriodPercent",
                "usualWork",
                "workUsageStatus",
                "workEstimateAccuracy",
                "workSamplesNeeded",
            ] {
                if let Some(value) = row["plan"].get(key) {
                    forecast[key] = value.clone();
                }
            }
        }
        Some(forecast)
    };
    let mut week = forecast_period(periods).and_then(|period| forecast_of(period, None));
    let mut short: Vec<Value> = periods
        .iter()
        .filter_map(|period| forecast_of(period, Some(short_length(period)?)))
        .collect();
    mark_soonest(&mut week, &mut short);
    Some((week, short))
}

/// Adds `forecast` and `shortForecasts` to the rows of a reply. A row that
/// cannot have them stays as it was, which is also what an earlier Host sends.
pub(crate) fn attach_quota_forecasts(reply: &mut Value, history: &QuotaPaceHistory, now: i64) {
    let mut accounts = std::collections::BTreeMap::<String, usize>::new();
    for snapshot in reply["snapshots"].as_array().into_iter().flatten() {
        if let Some(agent) = snapshot["provider"].as_str().and_then(quota_agent) {
            *accounts.entry(agent.to_string()).or_default() += 1;
        }
    }
    let attach = |snapshot: &mut Value| {
        keep_once_read_accounts_in_sight(snapshot, history);
        let several = snapshot["provider"]
            .as_str()
            .and_then(quota_agent)
            .and_then(|agent| accounts.get(agent))
            .is_some_and(|count| *count > 1);
        let forecasts = snapshot_forecasts(snapshot, several, history, now);
        if let Some(object) = snapshot.as_object_mut() {
            object.remove("paceScope");
        }
        let Some((week, short)) = forecasts else {
            return;
        };
        if let Some(week) = week {
            snapshot["forecast"] = week;
        }
        if !short.is_empty() {
            snapshot["shortForecasts"] = json!(short);
        }
    };
    let Some(reply) = reply.as_object_mut() else {
        return;
    };
    if let Some(snapshot) = reply.get_mut("snapshot") {
        attach(snapshot);
    }
    if let Some(snapshots) = reply.get_mut("snapshots").and_then(Value::as_array_mut) {
        snapshots.iter_mut().for_each(attach);
    }
}

/// A login that is gone now but worked before still needs the user's attention.
fn keep_once_read_accounts_in_sight(snapshot: &mut Value, history: &QuotaPaceHistory) {
    let was_read = snapshot["notSetUp"] == true
        && snapshot["provider"]
            .as_str()
            .zip(snapshot["accountId"].as_str())
            .is_some_and(|(provider, account)| {
                history.was_set_up(provider, account)
                    || quota_agent(provider).is_some_and(|agent| history.was_read(agent, account))
            });
    if was_read {
        if let Some(object) = snapshot.as_object_mut() {
            object.remove("notSetUp");
        }
    }
}

/// Keeps the first point and the last one of each stretch of time.
fn thinned(points: Vec<(i64, f64)>) -> Vec<(i64, f64)> {
    let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) else {
        return points;
    };
    if points.len() <= MAX_HISTORY_POINTS {
        return points;
    }
    let step = (last.0 - first.0) / (MAX_HISTORY_POINTS as i64 - 2) + 1;
    let mut kept = vec![first];
    for point in points.into_iter().skip(1) {
        let stretch = |at: i64| (at - first.0) / step;
        match kept.last_mut() {
            Some(previous) if previous.0 != first.0 && stretch(previous.0) == stretch(point.0) => {
                *previous = point;
            }
            _ => kept.push(point),
        }
    }
    kept
}

/// What was left of one limit over its present round, from the stored readings.
/// Nothing is asked of a provider. `evenUse` says whether a line from full at
/// `from` to empty at `to` means anything.
pub(crate) fn quota_history_view(
    history: &QuotaPaceHistory,
    provider: &str,
    account_id: &str,
    label: &str,
    now: i64,
) -> Value {
    let empty = json!({ "points": [] });
    let Some(agent) = quota_agent(provider) else {
        return empty;
    };
    let account = history_account(account_id);
    // Accounts without a name to show cannot be told apart.
    if account.as_deref() == Some(UNNAMED_ACCOUNT) {
        return empty;
    }
    let all = history.points(agent, account.as_deref(), label);
    let Some(latest) = all.last() else {
        return empty;
    };
    let resets_at = latest.resets_at;
    let cycle: Vec<&QuotaPacePoint> = all
        .iter()
        .filter(|point| same_reset_window(point.resets_at, resets_at))
        .collect();
    let length = period_length(label);
    let even_use = resets_at.is_some() && length.is_some();
    let (from, to) = match (resets_at, length) {
        (Some(reset), Some(length)) => (reset - length, reset),
        (Some(reset), None) => (cycle.first().map_or(reset, |point| point.fetched_at), reset),
        (None, length) => (now - length.unwrap_or(WEEK_MS), now),
    };
    let mut points = Vec::new();
    for point in cycle {
        let Some(used) = point.used_percent else {
            continue;
        };
        if point.last_seen_at < from || point.fetched_at > to {
            continue;
        }
        let left = one_decimal((100.0 - used).clamp(0.0, 100.0));
        let seen = point.fetched_at.max(from);
        points.push((seen, left));
        if point.last_seen_at.min(to) > seen {
            points.push((point.last_seen_at.min(to), left));
        }
    }
    let points: Vec<Value> = thinned(points)
        .into_iter()
        .map(|(at, left)| json!({ "at": at, "remainingPercent": left }))
        .collect();
    let mut view = json!({
        "from": from,
        "to": to,
        "evenUse": even_use,
        "points": points,
    });
    if let Some(reset) = resets_at {
        view["resetsAt"] = json!(reset);
    }
    view
}

#[cfg(test)]
mod quota_forecast_tests {
    use super::*;

    const NOW: i64 = 1_000_000_000_000;

    fn payload(used: f64, resets_at: Option<i64>) -> Value {
        json!({"snapshots": [{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": NOW,
            "windows": [
                {"label": "5 Hour", "usedPercent": 10.0, "resetsAt": NOW + HOUR_MS},
                {"label": "Weekly", "usedPercent": used, "resetsAt": resets_at},
            ],
        }]})
    }

    fn forecast(mut payload: Value) -> Value {
        attach_quota_forecasts(&mut payload, &QuotaPaceHistory::default(), NOW);
        payload["snapshots"][0]["forecast"].clone()
    }

    #[test]
    fn the_week_tells_one_of_the_conclusions() {
        // Half of the week has passed, so the average decides.
        let reset = NOW + WEEK_MS / 2;
        let early = forecast(payload(80.0, Some(reset)));
        assert_eq!(early["conclusion"], "runsOut");
        assert_eq!(early["periodLabel"], "Weekly");
        assert_eq!(early["estimate"], true);
        assert_eq!(
            early["runsOutAt"].as_i64().unwrap() + early["earlyByMs"].as_i64().unwrap(),
            reset
        );
        let enough = forecast(payload(40.0, Some(reset)));
        assert_eq!(enough["conclusion"], "enough");
        assert_eq!(enough["leftAtResetPercent"], 20.0);
        assert_eq!(enough["aheadPercent"], -10.0);
        assert_eq!(
            forecast(payload(100.0, Some(reset)))["conclusion"],
            "usedUp"
        );
        // The week has just begun.
        let young = forecast(payload(3.0, Some(NOW + WEEK_MS - HOUR_MS)));
        assert_eq!(young["conclusion"], "unknown");
        // Without a reset there is no average to go by.
        let open = forecast(payload(40.0, None));
        assert_eq!(open["conclusion"], "unknown");
        assert!(open.get("resetsAt").is_none());
    }

    #[test]
    fn only_a_never_read_account_stays_not_set_up() {
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&payload(40.0, Some(NOW + DAY_MS)));
        let mut reply = json!({"snapshots": [
            {"provider": "codex", "accountId": "default", "notSetUp": true},
            {"provider": "devin", "accountId": "default", "notSetUp": true},
        ]});
        attach_quota_forecasts(&mut reply, &history, NOW);
        assert!(reply["snapshots"][0].get("notSetUp").is_none());
        assert_eq!(reply["snapshots"][1]["notSetUp"], true);
    }

    #[test]
    fn providers_without_periods_stay_in_sight_after_one_reading() {
        for provider in ["kimi", "minimax", "zai"] {
            let mut history = QuotaPaceHistory::default();
            history.record_payload(&json!({"snapshots": [{
                "provider": provider, "accountId": "default", "status": "ok",
                "updatedAt": NOW, "windows": [], "buckets": []
            }]}));
            let stored = history.take_unsaved_read_accounts().unwrap();
            assert!(history.take_unsaved_read_accounts().is_none());
            let mut next = QuotaPaceHistory::default();
            next.load_read_accounts(&stored);
            let mut reply = json!({"snapshots": [
                {"provider": provider, "accountId": "default", "notSetUp": true},
                {"provider": provider, "accountId": "work", "notSetUp": true},
            ]});
            attach_quota_forecasts(&mut reply, &next, NOW);
            assert!(
                reply["snapshots"][0].get("notSetUp").is_none(),
                "{provider}"
            );
            assert_eq!(reply["snapshots"][1]["notSetUp"], true);
        }
    }

    #[test]
    fn a_failed_or_short_reading_gets_no_forecast() {
        let mut failed = payload(40.0, Some(NOW + DAY_MS));
        failed["snapshots"][0]["status"] = json!("stale");
        assert!(forecast(failed).is_null());
        let mut short = payload(40.0, Some(NOW + DAY_MS));
        short["snapshots"][0]["windows"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        assert!(forecast(short).is_null());
        // The reset of the cached reading is past.
        assert!(forecast(payload(40.0, Some(NOW - 1))).is_null());
    }

    #[test]
    fn the_history_is_of_one_week_and_bounded() {
        let mut history = QuotaPaceHistory::default();
        let reset = NOW + DAY_MS;
        for step in 0..500 {
            let mut read = payload(f64::from(step) / 10.0, Some(reset));
            read["snapshots"][0]["updatedAt"] = json!(NOW - (500 - i64::from(step)) * 10 * 60_000);
            history.record_payload(&read);
        }
        let view = quota_history_view(&history, "codex", "default", "Weekly", NOW);
        let points = view["points"].as_array().unwrap();
        assert!(points.len() > 1 && points.len() <= MAX_HISTORY_POINTS);
        assert_eq!(view["from"], reset - WEEK_MS);
        assert_eq!(view["to"], reset);
        assert_eq!(view["evenUse"], true);
        assert_eq!(points.last().unwrap()["remainingPercent"], 50.1);
        let none = quota_history_view(&history, "codex", "work", "Weekly", NOW);
        assert_eq!(none["points"], json!([]));
    }
}
