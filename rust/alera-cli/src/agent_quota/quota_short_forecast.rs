// The limits of five hours and of a day. Their conclusion is the `pace` the
// lead reads, which goes by recent use and not by an average of hours.

/// A few minutes of readings swing too much to tell a person a time.
const MIN_SCREEN_SPAN_MS: i64 = 15 * 60_000;

/// How long one round of a limit is, from its label.
fn period_length(label: &str) -> Option<i64> {
    let lower = label.to_ascii_lowercase();
    if week_long(label) {
        Some(WEEK_MS)
    } else if window_ms(label) == Some(SESSION_MS) || lower.ends_with(" 5 hour") {
        Some(SESSION_MS)
    } else if lower.contains("daily") {
        Some(DAY_MS)
    } else {
        None
    }
}

fn short_length(period: &Value) -> Option<i64> {
    if PeriodScope::from_value(period.get("scope")) == PeriodScope::Extra {
        return None;
    }
    finite(period.get("usedPercent"))?;
    period_length(period["label"].as_str()?).filter(|length| *length < WEEK_MS)
}

fn short_conclusion(
    read_at: i64,
    used: f64,
    resets_at: Option<i64>,
    length: i64,
    pace: &Value,
    rate: Option<BurnRate>,
) -> Value {
    if used >= 100.0 {
        return json!({ "conclusion": "usedUp" });
    }
    let unknown = json!({ "conclusion": "unknown" });
    let Some(rate) = rate.filter(|rate| rate.span_ms >= MIN_SCREEN_SPAN_MS) else {
        return unknown;
    };
    let Some(runs_out_at) = pace["runsOutAt"]
        .as_i64()
        .filter(|_| pace["status"] == "estimated")
    else {
        return unknown;
    };
    match resets_at {
        Some(reset) if pace["runsOutBeforeReset"] == true => json!({
            "conclusion": "runsOut",
            "runsOutAt": runs_out_at,
            "earlyByMs": reset - runs_out_at,
        }),
        Some(reset) => {
            let left = 100.0 - used - rate.per_ms * (reset - read_at) as f64;
            json!({
                "conclusion": "enough",
                "leftAtResetPercent": one_decimal(left.clamp(0.0, 100.0)),
            })
        }
        // A quota that comes back bit by bit: only an end within one round of
        // it is worth telling.
        None if runs_out_at - read_at <= length => json!({
            "conclusion": "runsOut",
            "runsOutAt": runs_out_at,
        }),
        None => json!({ "conclusion": "enough" }),
    }
}

/// Marks the limit of an account that ends first, where there are several.
fn mark_soonest(week: &mut Option<Value>, short: &mut [Value]) {
    if short.len() + usize::from(week.is_some()) < 2 {
        return;
    }
    let ends = |forecast: &Value| match forecast["conclusion"].as_str() {
        Some("usedUp") => Some(0),
        Some("runsOut") => forecast["runsOutAt"].as_i64(),
        _ => None,
    };
    if let Some(soonest) = short
        .iter_mut()
        .chain(week.iter_mut())
        .filter_map(|forecast| ends(forecast).map(|at| (at, forecast)))
        .min_by_key(|(at, _)| *at)
        .map(|(_, forecast)| forecast)
    {
        soonest["soonest"] = json!(true);
    }
}

#[cfg(test)]
mod quota_short_forecast_tests {
    use super::*;

    const NOW: i64 = 1_000_000_000_000;

    fn payload(provider: &str, at: i64, items: Value) -> Value {
        let key = if provider == "agy" {
            "buckets"
        } else {
            "windows"
        };
        let mut snapshot = json!({
            "provider": provider,
            "accountId": "default",
            "status": "ok",
            "updatedAt": at,
        });
        snapshot[key] = items;
        json!({ "snapshots": [snapshot] })
    }

    fn session(used: f64) -> Value {
        json!([{"label": "5 Hour", "usedPercent": used, "resetsAt": NOW + 2 * HOUR_MS}])
    }

    fn after(earlier: f64, now: f64) -> Value {
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&payload("codex", NOW - HOUR_MS, session(earlier)));
        let mut reply = payload("codex", NOW, session(now));
        attach_quota_forecasts(&mut reply, &history, NOW);
        reply["snapshots"][0]["shortForecasts"][0].clone()
    }

    #[test]
    fn a_five_hour_limit_goes_by_recent_use() {
        let early = after(20.0, 60.0);
        assert_eq!(early["conclusion"], "runsOut");
        assert_eq!(early["runsOutAt"], NOW + HOUR_MS);
        assert_eq!(early["earlyByMs"], HOUR_MS);
        assert_eq!(early["short"], true);
        let enough = after(20.0, 30.0);
        assert_eq!(enough["conclusion"], "enough");
        assert_eq!(enough["leftAtResetPercent"], 50.0);
        let mut alone = payload("codex", NOW, session(30.0));
        attach_quota_forecasts(&mut alone, &QuotaPaceHistory::default(), NOW);
        assert_eq!(
            alone["snapshots"][0]["shortForecasts"][0]["conclusion"],
            "unknown"
        );
        assert!(alone["snapshots"][0].get("forecast").is_none());
    }

    #[test]
    fn ten_minutes_of_readings_tell_no_time() {
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&payload("codex", NOW - 10 * 60_000, session(20.0)));
        let mut reply = payload("codex", NOW, session(40.0));
        attach_quota_forecasts(&mut reply, &history, NOW);
        let forecast = &reply["snapshots"][0]["shortForecasts"][0];
        assert_eq!(forecast["conclusion"], "unknown");
        // The lead still reads its pace.
        let view = project_dispatch_quotas(
            &payload("codex", NOW, session(40.0)),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &history,
        );
        assert_eq!(
            view["agents"][0]["periods"][0]["pace"]["status"],
            "estimated"
        );
    }

    #[test]
    fn a_daily_limit_counts_and_the_first_to_end_is_marked() {
        let items = |daily: f64| {
            json!([
                {"label": "Daily", "usedPercent": daily, "resetsAt": NOW + 10 * HOUR_MS},
                {"label": "Weekly", "usedPercent": 10.0, "resetsAt": NOW + WEEK_MS / 2},
            ])
        };
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&payload("devin", NOW - HOUR_MS, items(40.0)));
        let mut reply = payload("devin", NOW, items(60.0));
        attach_quota_forecasts(&mut reply, &history, NOW);
        let row = &reply["snapshots"][0];
        assert_eq!(row["shortForecasts"][0]["conclusion"], "runsOut");
        assert_eq!(row["shortForecasts"][0]["soonest"], true);
        assert!(row["forecast"].get("soonest").is_none());
    }

    #[test]
    fn a_rolling_limit_has_no_reset_and_needs_to_be_sure() {
        let label = "Gemini Models - 5 Hour";
        let mut history = QuotaPaceHistory::default();
        let mut reply = Value::Null;
        // It comes back once, and is used much faster than that.
        for (minutes, used) in [(45, 30.0), (30, 50.0), (15, 45.0), (0, 70.0)] {
            reply = payload(
                "agy",
                NOW - minutes * 60_000,
                json!([{"name": label, "usedPercent": used}]),
            );
            history.record_payload(&reply);
        }
        attach_quota_forecasts(&mut reply, &history, NOW);
        let forecast = &reply["snapshots"][0]["shortForecasts"][0];
        assert_eq!(forecast["conclusion"], "runsOut");
        assert!(forecast.get("resetsAt").is_none());
        assert!(forecast.get("earlyByMs").is_none());

        let view = quota_history_view(&history, "agy", "default", label, NOW);
        assert_eq!(view["from"], NOW - SESSION_MS);
        assert_eq!(view["evenUse"], false);
    }

    #[test]
    fn the_history_of_a_five_hour_limit_is_of_its_window() {
        let mut history = QuotaPaceHistory::default();
        history.record_payload(&payload("codex", NOW, session(30.0)));
        let view = quota_history_view(&history, "codex", "default", "5 Hour", NOW);
        assert_eq!(view["from"], NOW - 3 * HOUR_MS);
        assert_eq!(view["to"], NOW + 2 * HOUR_MS);
        assert_eq!(view["evenUse"], true);
    }
}
