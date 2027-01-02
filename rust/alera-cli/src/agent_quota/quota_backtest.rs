// Replays stored readings: at fixed points of each finished period the estimate
// is made again from only what was read by then, and compared with what came.

const CALIBRATION_HOUR_MS: i64 = HOUR_MS;
const COMPARE_EVERY_MS: i64 = DAY_MS;
const TUNE_EVERY_MS: i64 = 7 * DAY_MS;
/// Where in a period the estimate is made again.
const CHECKPOINTS: [f64; 3] = [0.25, 0.5, 0.75];
const EARLY_CHECKPOINTS: [f64; 3] = [0.02, 0.05, 0.10];
/// Estimates the recent error is the mean of.
const RECENT_ESTIMATES: usize = 12;
/// A setting must be this much better on newer periods, in points of percent
/// and as a share of the error it replaces.
const MIN_GAIN_PERCENT: f64 = 1.0;
const MIN_GAIN_SHARE: f64 = 0.1;
/// A setting that gives far fewer estimates is not better for leaving out the
/// hard ones.
const MIN_COVERAGE: f64 = 0.8;

/// Finished periods needed before a setting is changed.
fn min_cycles(kind: &str) -> usize {
    match kind {
        "fiveHour" => 20,
        "daily" => 14,
        _ => 4,
    }
}

/// The fixed settings that are tried. There is no free search.
fn candidates(kind: &str) -> Vec<EstimateTuning> {
    let spans: [Option<i64>; 3] = match kind {
        "fiveHour" => [None, Some(30 * 60_000), Some(HOUR_MS)],
        "daily" => [None, Some(HOUR_MS), Some(3 * HOUR_MS)],
        _ => [None, Some(12 * HOUR_MS), Some(DAY_MS)],
    };
    [None, Some(14.0), Some(7.0), Some(3.0), Some(1.0)]
        .into_iter()
        .flat_map(|half_life_divisor| {
            spans.map(|min_span_ms| EstimateTuning {
                half_life_divisor,
                min_span_ms,
                previous_period_half_life: None,
                previous_period_disabled: true,
            })
        })
        .collect()
}

/// A finished period whose end is known.
struct Cycle<'a> {
    agent: &'a str,
    account: Option<&'a str>,
    label: &'a str,
    kind: &'static str,
    length: i64,
    reset: i64,
    points: &'a [QuotaPacePoint],
    history: &'a [QuotaPacePoint],
}

/// The reset of a period that ended as planned and was read closely enough.
fn finished_reset(
    points: &[QuotaPacePoint],
    next: Option<&QuotaPacePoint>,
    length: i64,
    now: i64,
) -> Option<i64> {
    let last = points.last()?;
    let reset = last.resets_at?;
    if reset > now {
        return None;
    }
    // The provider began the next one early.
    if next.is_some_and(|next| next.fetched_at < reset - RESET_WINDOW_TOLERANCE_MS) {
        return None;
    }
    let used = last.used_percent?;
    // Nothing was used, so there was nothing to estimate.
    if used <= 0.0 {
        return None;
    }
    for pair in points.windows(2) {
        // Use that goes down is a reset the provider made in between.
        if pair[1].used_percent? + RESET_DELTA_EPSILON < pair[0].used_percent? {
            return None;
        }
        if pair[1].fetched_at - pair[0].last_seen_at > length / 4 {
            return None;
        }
    }
    (used >= 99.5 || reset - last.last_seen_at <= length / 10).then_some(reset)
}

fn finished_cycles(history: &QuotaPaceHistory, now: i64) -> Vec<Cycle<'_>> {
    let mut cycles = Vec::new();
    for (key, points) in &history.series {
        // Readings of several accounts without a name are mixed.
        if key.account.as_deref() == Some(UNNAMED_ACCOUNT) {
            continue;
        }
        let Some((kind, length)) = period_kind(&key.label) else {
            continue;
        };
        let mut remaining = points.as_slice();
        let mut preceding_reset = None;
        while let Some(first) = remaining.first() {
            let mut scope = first.pace_scope.as_deref();
            let mut end = 1;
            while let Some(next) = remaining.get(end) {
                if !same_reset_window(remaining[end - 1].resets_at, next.resets_at)
                    || !extend_pace_scope(&mut scope, next)
                {
                    break;
                }
                end += 1;
            }
            let (group, subsequent) = remaining.split_at(end);
            let next = subsequent.first();
            remaining = subsequent;
            let same_as_preceding =
                preceding_reset.is_some() && same_reset_window(preceding_reset, first.resets_at);
            preceding_reset = group.last().and_then(|point| point.resets_at);
            if same_as_preceding {
                continue;
            }
            if let Some(reset) = finished_reset(group, next, length, now) {
                cycles.push(Cycle {
                    agent: &key.agent,
                    account: key.account.as_deref(),
                    label: &key.label,
                    kind,
                    length,
                    reset,
                    points: group,
                    history: points,
                });
            }
        }
    }
    cycles.sort_by_key(|cycle| cycle.reset);
    cycles
}

/// The rate the screens would go by, where they would tell anything.
fn predicted_rate(kind: &str, now: i64, period: PeriodNow, rate: Option<BurnRate>) -> Option<f64> {
    if kind == "weekly" {
        projection_rate(now, period, true, rate).map(|(per_ms, _)| per_ms)
    } else {
        rate.filter(|rate| rate.usable_at(MIN_SCREEN_SPAN_MS))
            .map(|rate| rate.per_ms)
    }
}

#[derive(Clone, Copy)]
struct Estimate {
    at: i64,
    /// Points of percent left at the reset.
    error: f64,
    /// How far off the time was at which it ran out, if it did.
    time_error: Option<i64>,
}

fn estimate_at(
    cycle: &Cycle<'_>,
    fraction: f64,
    tuning: EstimateTuning,
    early: bool,
) -> Option<Estimate> {
    let moment = cycle.reset - cycle.length + (cycle.length as f64 * fraction) as i64;
    // Only what had been read by then.
    let known: Vec<QuotaPacePoint> = cycle
        .points
        .iter()
        .take_while(|point| point.fetched_at <= moment)
        .map(|point| QuotaPacePoint {
            last_seen_at: point.last_seen_at.min(moment),
            ..point.clone()
        })
        .collect();
    let last = known.last()?;
    let at = last.last_seen_at;
    let used = last.used_percent?;
    if moment - at > cycle.length / 10 || used >= 99.5 {
        return None;
    }
    let current = QuotaPacePoint {
        fetched_at: at,
        ..last.clone()
    };
    let points = &cycle.history[..cycle
        .history
        .partition_point(|point| point.fetched_at <= at)];
    let rate = estimate_burn_rate(points, cycle.agent, cycle.label, &current, tuning);
    if early
        && !tuning.previous_period_disabled
        && !rate.is_some_and(|rate| rate.previous_periods > 0)
    {
        return None;
    }
    let period = PeriodNow {
        used,
        resets_at: Some(cycle.reset),
    };
    // At checkpoints where the baseline abstains, use the last actual
    // balance as the no-change benchmark. An estimate still has to beat it.
    let per_ms = predicted_rate(cycle.kind, at, period, rate)
        .or_else(|| (early && tuning.previous_period_disabled).then_some(0.0))?;
    let predicted = (100.0 - used - per_ms * (cycle.reset - at) as f64).clamp(0.0, 100.0);
    let actual = (100.0 - cycle.points.last()?.used_percent?).clamp(0.0, 100.0);
    let ran_out = cycle
        .points
        .iter()
        .find(|point| point.used_percent.is_some_and(|used| used >= 99.5));
    let time_error = ran_out.filter(|_| per_ms > 0.0).and_then(|point| {
        let told = at + ((100.0 - used) / per_ms).min(MAX_ESTIMATE_MS as f64) as i64;
        (told < cycle.reset).then(|| (told - point.fetched_at).abs())
    });
    Some(Estimate {
        at,
        error: (predicted - actual).abs(),
        time_error,
    })
}

fn estimates(cycles: &[&Cycle<'_>], tuning: EstimateTuning) -> Vec<Estimate> {
    let mut all: Vec<Estimate> = cycles
        .iter()
        .flat_map(|cycle| CHECKPOINTS.map(|fraction| estimate_at(cycle, fraction, tuning, false)))
        .flatten()
        .collect();
    all.sort_by_key(|estimate| estimate.at);
    all
}

#[derive(Clone, Copy)]
struct Score {
    samples: usize,
    error: f64,
    time_samples: usize,
    time_error: f64,
}

fn score(cycles: &[&Cycle<'_>], tuning: EstimateTuning) -> Score {
    let all = estimates(cycles, tuning);
    let times: Vec<i64> = all.iter().filter_map(|item| item.time_error).collect();
    Score {
        samples: all.len(),
        error: all.iter().map(|item| item.error).sum::<f64>() / all.len().max(1) as f64,
        time_samples: times.len(),
        time_error: times.iter().sum::<i64>() as f64 / times.len().max(1) as f64,
    }
}

/// Whether `new` is clearly better than `old` on these periods.
fn better(cycles: &[&Cycle<'_>], new: EstimateTuning, old: EstimateTuning) -> bool {
    let (new, old) = (score(cycles, new), score(cycles, old));
    new.samples > 0
        && new.samples as f64 >= old.samples as f64 * MIN_COVERAGE
        && old.error - new.error >= MIN_GAIN_PERCENT
        && new.error <= old.error * (1.0 - MIN_GAIN_SHARE)
        // Running out is not to be told worse for the sake of what is left.
        && (new.time_samples < 3 || old.time_samples < 3 || new.time_error <= old.time_error)
}

/// Settings are picked on the older periods and have to hold on the newer ones.
/// Without enough of both the built-in ones are used.
fn decide_recent(kind: &str, cycles: &[&Cycle<'_>], current: EstimateTuning) -> EstimateTuning {
    let built_in = EstimateTuning {
        previous_period_disabled: true,
        ..EstimateTuning::default()
    };
    // Several limits of an account that reset together are one period.
    let mut rounds: Vec<(Option<&str>, i64)> = cycles
        .iter()
        .map(|cycle| (cycle.account, cycle.reset / CALIBRATION_HOUR_MS))
        .collect();
    rounds.sort_by_key(|(account, reset)| (*reset, *account));
    rounds.dedup();
    if rounds.len() < min_cycles(kind) {
        return built_in;
    }
    let held_back = (rounds.len() * 3 / 10).max(2);
    let first_newer = rounds[rounds.len() - held_back].1;
    let (older, newer): (Vec<&Cycle<'_>>, Vec<&Cycle<'_>>) = cycles
        .iter()
        .copied()
        .partition(|cycle| cycle.reset / CALIBRATION_HOUR_MS < first_newer);
    let usual = score(&older, built_in).samples as f64;
    let best = candidates(kind)
        .into_iter()
        .map(|tuning| (tuning, score(&older, tuning)))
        .filter(|(_, score)| score.samples > 0 && score.samples as f64 >= usual * MIN_COVERAGE)
        .min_by(|a, b| a.1.error.total_cmp(&b.1.error))
        .map_or(built_in, |(tuning, _)| tuning);
    let keeps = current != built_in && better(&newer, current, built_in);
    if better(&newer, best, built_in) && !(keeps && !better(&newer, best, current)) {
        best
    } else if keeps {
        current
    } else {
        built_in
    }
}

struct EarlyComparison {
    gain: f64,
    improves: bool,
}

/// Compare the same checkpoints in both modes on each side of the split.
/// The prior's weight is stored with the rest of the calibrated settings.
fn early_gain(
    cycles: &[&Cycle<'_>],
    candidate: EstimateTuning,
    base: EstimateTuning,
) -> Option<EarlyComparison> {
    let mut pairs = 0;
    let mut periods = 0;
    let (mut old, mut new) = (0.0, 0.0);
    let (mut old_time, mut new_time, mut timed_pairs) = (0_i64, 0_i64, 0);
    for cycle in cycles {
        let before = pairs;
        for fraction in EARLY_CHECKPOINTS {
            if let (Some(carried), Some(baseline)) = (
                estimate_at(cycle, fraction, candidate, true),
                estimate_at(cycle, fraction, base, true),
            ) {
                new += carried.error;
                old += baseline.error;
                pairs += 1;
                if let (Some(before), Some(after)) = (baseline.time_error, carried.time_error) {
                    old_time = old_time.saturating_add(before);
                    new_time = new_time.saturating_add(after);
                    timed_pairs += 1;
                }
            }
        }
        periods += usize::from(pairs > before);
    }
    let gain = (old - new) / pairs.max(1) as f64;
    (periods >= 2).then_some(EarlyComparison {
        gain,
        improves: gain >= MIN_GAIN_PERCENT
            && new <= old * (1.0 - MIN_GAIN_SHARE)
            && (timed_pairs < 3 || new_time <= old_time),
    })
}

fn decide(kind: &str, cycles: &[&Cycle<'_>], current: EstimateTuning) -> EstimateTuning {
    let baseline = decide_recent(
        kind,
        cycles,
        EstimateTuning {
            previous_period_half_life: None,
            previous_period_disabled: true,
            ..current
        },
    );
    let unchanged = EstimateTuning {
        previous_period_half_life: current.previous_period_half_life,
        previous_period_disabled: current.previous_period_disabled,
        ..baseline
    };
    if !matches!(kind, "fiveHour" | "weekly") {
        return unchanged;
    }
    let mut resets: Vec<i64> = cycles
        .iter()
        .map(|cycle| cycle.reset / CALIBRATION_HOUR_MS)
        .collect();
    resets.sort_unstable();
    resets.dedup();
    // Carry-over is already on by default. Require distinct training and
    // validation periods before changing that decision or its weight.
    if resets.len() < 5 {
        return unchanged;
    }
    let boundary = resets[resets.len() - (resets.len() * 3 / 10).max(2)];
    let (older, newer): (Vec<_>, Vec<_>) = cycles
        .iter()
        .copied()
        .partition(|cycle| cycle.reset / CALIBRATION_HOUR_MS < boundary);
    let mut best: Option<(EstimateTuning, f64)> = None;
    let mut evaluated_all = true;
    let mut any_held_out_improvement = false;
    for half_life in [None, Some(1.0), Some(4.0)] {
        let candidate = EstimateTuning {
            previous_period_half_life: half_life,
            previous_period_disabled: false,
            ..baseline
        };
        let (Some(training), Some(validation)) = (
            early_gain(&older, candidate, baseline),
            early_gain(&newer, candidate, baseline),
        ) else {
            evaluated_all = false;
            continue;
        };
        any_held_out_improvement |= validation.gain > 0.0;
        if training.improves
            && validation.improves
            && best.is_none_or(|(_, gain)| training.gain > gain + 1e-6)
        {
            best = Some((candidate, training.gain));
        }
    }
    if let Some((tuning, _)) = best {
        tuning
    } else if evaluated_all && !any_held_out_improvement {
        baseline
    } else {
        unchanged
    }
}

/// The rows of the scopes that are due: compared once a day, and settings tried
/// once a week. Both times are stored, so a restarted Host does not run again.
pub(crate) fn calibrate_quotas(
    readings: Vec<QuotaPeriodReading>,
    previous: &[QuotaCalibrationRow],
    now: i64,
) -> Vec<QuotaCalibrationRow> {
    let mut history = QuotaPaceHistory::default();
    history.load(readings);
    let mut scopes = std::collections::BTreeMap::<(&str, &str), Vec<Cycle<'_>>>::new();
    for cycle in finished_cycles(&history, now) {
        scopes
            .entry((cycle.agent, cycle.kind))
            .or_default()
            .push(cycle);
    }
    let mut rows = Vec::new();
    for ((agent, kind), cycles) in scopes {
        let before = previous
            .iter()
            .find(|row| row.agent == agent && row.period_kind == kind);
        let compare = before.is_none_or(|row| now - row.ran_at >= COMPARE_EVERY_MS);
        let tune = before.is_none_or(|row| now - row.tuned_at >= TUNE_EVERY_MS);
        if !compare && !tune {
            continue;
        }
        let cycles: Vec<&Cycle<'_>> = cycles.iter().collect();
        let current = before.map(EstimateTuning::of).unwrap_or_default();
        let tuning = if tune {
            decide(kind, &cycles, current)
        } else {
            current
        };
        let all = estimates(&cycles, tuning);
        let recent = &all[all.len().saturating_sub(RECENT_ESTIMATES)..];
        let mut row = QuotaCalibrationRow {
            agent: agent.to_string(),
            period_kind: kind.to_string(),
            ran_at: now,
            tuned_at: match before {
                Some(row) if !tune => row.tuned_at,
                _ => now,
            },
            half_life_divisor: tuning.half_life_divisor,
            min_span_ms: tuning.min_span_ms,
            previous_period_half_life: tuning.previous_period_half_life,
            previous_period_disabled: tuning.previous_period_disabled,
            samples: recent.len() as i64,
            error_percent: (!recent.is_empty()).then(|| {
                one_decimal(recent.iter().map(|item| item.error).sum::<f64>() / recent.len() as f64)
            }),
            change: before.and_then(|row| row.change.clone()),
            changed_at: before.and_then(|row| row.changed_at),
        };
        if tuning != current {
            let change = if tuning == EstimateTuning::default() {
                "reverted"
            } else {
                "adjusted"
            };
            row.change = Some(change.to_string());
            row.changed_at = Some(now);
        }
        rows.push(row);
    }
    rows
}
