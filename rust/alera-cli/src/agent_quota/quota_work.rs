// What pieces of work usually cost, so that the lead can tell how many more an
// Agent can take. Figures come from token-weighted usage calibrated against
// quota readings, reported as median (p50) and p80 per work type and per model.

use alera_core::runtime::MeasuredWork;

/// Readings come every 15 minutes, and a failed one leaves a gap. A reading
/// further away says too little about the work.
const MAX_WORK_READING_GAP_MS: i64 = 45 * 60_000;
/// One piece of work can be of any size, so fewer say nothing.
const MIN_WORK_SAMPLES: usize = 3;
/// The answer stays short: only the kinds of work seen most often.
const MAX_WORK_KINDS: usize = 3;
/// More than this is no useful number, only a sign that work is cheap.
const MAX_MORE_WORK: f64 = 99.0;

/// Providers whose local transcripts expose token counts for per-work attribution.
pub(crate) fn agent_supports_token_usage(agent: &str) -> bool {
    matches!(agent, "claude" | "codex" | "grok")
}

fn two_decimals(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

/// Nearest-rank percentile over a non-empty slice of finite values.
fn percentile(values: &[f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted: Vec<f64> = values
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(f64::total_cmp);
    let rank = ((p.clamp(0.0, 1.0) * sorted.len() as f64).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    Some(sorted[rank])
}

fn normalized_work_type(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().to_ascii_lowercase();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[derive(Default)]
struct WorkKind {
    pieces: std::collections::BTreeMap<String, WorkPiece>,
}

/// All measured turns of one assignment.
#[derive(Clone, Default)]
struct WorkPiece {
    ended_at: i64,
    week: f64,
    session: Option<f64>,
    duration_ms: i64,
    work_type: Option<String>,
    estimated_week: Option<f64>,
    estimated_p80_week: Option<f64>,
    tokens: i64,
}

/// The mean of the values, recent ones counting more.
fn recent_mean(values: impl Iterator<Item = (i64, f64)>, now: i64) -> Option<f64> {
    let (mut sum, mut weights) = (0.0, 0.0);
    for (at, value) in values {
        let weight = 0.5_f64.powf((now - at).max(0) as f64 / EXCHANGE_HALF_LIFE_MS);
        sum += value * weight;
        weights += weight;
    }
    (weights > 0.0).then(|| sum / weights)
}

/// The name comes from the files of the Agent.
fn named(name: Option<&str>) -> String {
    name.and_then(public_text)
        .unwrap_or_else(|| "unknown".to_string())
}

/// Returns `(count, capped)` where `capped` is true when the raw count hit `MAX_MORE_WORK`.
fn more_work(left: f64, each: Option<f64>) -> Option<(i64, bool)> {
    let each = each.filter(|each| *each > 0.0)?;
    let raw = (left.max(0.0) / each).floor();
    let capped = raw >= MAX_MORE_WORK;
    Some((raw.min(MAX_MORE_WORK) as i64, capped))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum WorkEstimate {
    Estimated {
        median_week_percent: f64,
        p80_week_percent: f64,
        samples: usize,
        basis: &'static str,
        work_type: Option<String>,
    },
    InsufficientSamples,
    NoData,
}

impl WorkEstimate {
    pub(crate) fn to_json(&self) -> Value {
        match self {
            Self::Estimated {
                median_week_percent,
                p80_week_percent,
                samples,
                basis,
                work_type,
            } => {
                let mut value = json!({
                    "status": "estimated",
                    "medianWeekPercent": two_decimals(*median_week_percent),
                    "p80WeekPercent": two_decimals(*p80_week_percent),
                    "samples": samples,
                    "basis": basis,
                });
                if let Some(work_type) = work_type {
                    value["workType"] = json!(work_type);
                }
                value
            }
            Self::InsufficientSamples => json!({
                "status": "insufficientSamples",
                "samplesNeeded": MIN_WORK_SAMPLES,
            }),
            Self::NoData => json!({
                "status": "noData",
                "reason": "tokenUsageUnavailable",
            }),
        }
    }

    pub(crate) fn percents(&self) -> Option<(f64, f64)> {
        match self {
            Self::Estimated {
                median_week_percent,
                p80_week_percent,
                ..
            } => Some((*median_week_percent, *p80_week_percent)),
            _ => None,
        }
    }
}

fn collect_assignments<'a>(
    work_items: &'a [MeasuredWork],
    agent: &str,
    account: Option<&str>,
) -> std::collections::BTreeMap<(Option<&'a str>, Option<&'a str>), WorkKind> {
    let account = account.unwrap_or("default");
    #[derive(Default)]
    struct AssignmentTotals<'a> {
        matches_target: bool,
        has_older_version: bool,
        has_unmeasured_week: bool,
        piece: WorkPiece,
        weights: std::collections::BTreeMap<(Option<&'a str>, Option<&'a str>), (f64, i64)>,
    }
    let mut assignments: std::collections::BTreeMap<&str, AssignmentTotals<'_>> =
        Default::default();
    for work in work_items {
        if work
            .assignment_id
            .starts_with(alera_core::runtime::LEAD_USAGE_PREFIX)
        {
            continue;
        }
        let entry = assignments.entry(work.assignment_id.as_str()).or_default();
        if work.used.algorithm_version != alera_core::runtime::WorkUse::CURRENT_ALGORITHM_VERSION {
            entry.has_older_version = true;
            continue;
        }
        if work.agent != agent || work.used.account_key.as_deref() != Some(account) {
            continue;
        }
        entry.matches_target = true;
        let Some(week) = work.used.week_percent else {
            entry.has_unmeasured_week = true;
            continue;
        };
        entry.piece.ended_at = entry.piece.ended_at.max(work.ended_at);
        entry.piece.week += week;
        entry.piece.duration_ms = entry
            .piece
            .duration_ms
            .saturating_add(work.ended_at.saturating_sub(work.started_at).max(0));
        if let Some(session) = work.used.session_percent {
            *entry.piece.session.get_or_insert(0.0) += session;
        }
        if entry.piece.work_type.is_none() {
            entry.piece.work_type = normalized_work_type(work.work_type.as_deref());
        }
        if entry.piece.estimated_week.is_none() {
            entry.piece.estimated_week = work.estimated_week_percent;
            entry.piece.estimated_p80_week = work.estimated_p80_week_percent;
        }
        let token_count = work.used.tokens.as_ref().map_or(0, |t| {
            t.input
                .saturating_add(t.cached_input)
                .saturating_add(t.cache_creation)
                .saturating_add(t.output)
        });
        entry.piece.tokens = entry.piece.tokens.saturating_add(token_count);
        let weight = entry
            .weights
            .entry((work.used.model.as_deref(), work.used.effort.as_deref()))
            .or_default();
        weight.0 += week.max(0.0);
        weight.1 = weight.1.saturating_add(token_count);
    }
    let mut kinds: std::collections::BTreeMap<(Option<&str>, Option<&str>), WorkKind> =
        Default::default();
    for (assignment_id, totals) in assignments {
        if !totals.matches_target || totals.has_older_version || totals.has_unmeasured_week {
            continue;
        }
        let Some((dominant, _)) = totals
            .weights
            .into_iter()
            .max_by(|(_, left), (_, right)| left.0.total_cmp(&right.0).then(left.1.cmp(&right.1)))
        else {
            continue;
        };
        kinds
            .entry(dominant)
            .or_default()
            .pieces
            .insert(assignment_id.to_string(), totals.piece);
    }
    kinds
}

/// Overwrite-only snapshot of an open turn's usage recomputed statelessly from
/// `[turn_started_at..=now]`. Never accumulated across samples.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RunningWorkSnapshot {
    pub(crate) turn_id: i64,
    pub(crate) turn_started_at: i64,
    pub(crate) tokens: Option<i64>,
    pub(crate) week_percent: Option<f64>,
    pub(crate) no_data: bool,
    pub(crate) sampled_at: i64,
}

impl QuotaPaceHistory {
    pub(crate) fn add_measured_work(&mut self, work: impl IntoIterator<Item = MeasuredWork>) {
        self.work.extend(work);
        let surplus = self.work.len().saturating_sub(MAX_PACE_POINTS_PER_PERIOD);
        self.work.drain(..surplus);
    }

    pub(crate) fn try_begin_session_read(&mut self, native_session_id: &str) -> bool {
        self.in_flight_sessions
            .insert(native_session_id.to_string())
    }

    pub(crate) fn finish_session_read(&mut self, native_session_id: &str) {
        self.in_flight_sessions.remove(native_session_id);
    }

    pub(crate) fn take_lead_turn_start(&mut self, chat_id: &str) -> Option<i64> {
        self.lead_turn_starts.remove(chat_id)
    }

    pub(crate) fn set_lead_turn_start(&mut self, chat_id: String, started_at: i64) {
        self.lead_turn_starts.entry(chat_id).or_insert(started_at);
    }

    pub(crate) fn running_sample_due(
        &self,
        assignment_id: &str,
        turn_id: i64,
        now_ms: i64,
        min_interval_ms: i64,
    ) -> bool {
        self.running_work.get(assignment_id).is_none_or(|entry| {
            entry.turn_id != turn_id || now_ms.saturating_sub(entry.sampled_at) >= min_interval_ms
        })
    }

    /// Estimates weekly percentage per fallback-weighted token using historical
    /// calibrated `workUsage` rows of the same Agent/account.
    pub(crate) fn week_percent_per_token(&self, agent: &str, account: Option<&str>) -> Option<f64> {
        let account = account.unwrap_or("default");
        let (mut total_pct, mut total_weight) = (0.0, 0.0);
        for work in &self.work {
            if work.agent != agent
                || work.used.account_key.as_deref() != Some(account)
                || work.used.algorithm_version
                    != alera_core::runtime::WorkUse::CURRENT_ALGORITHM_VERSION
            {
                continue;
            }
            let (Some(pct), Some(t)) = (
                work.used.week_percent.filter(|v| v.is_finite() && *v > 0.0),
                work.used.tokens,
            ) else {
                continue;
            };
            let w = t.input.max(0) as f64
                + t.cache_creation.max(0) as f64
                + t.cached_input.max(0) as f64 * 0.1
                + t.output.max(0) as f64 * 5.0;
            if w > 0.0 {
                total_pct += pct;
                total_weight += w;
            }
        }
        (total_weight > 0.0 && total_pct > 0.0).then(|| total_pct / total_weight)
    }

    /// Overwrites the running display snapshot for `assignment_id` with a fresh
    /// full-turn recomputation. Never accumulates across samples.
    pub(crate) fn set_running_snapshot(
        &mut self,
        assignment_id: &str,
        turn_id: i64,
        turn_started_at: i64,
        agent: &str,
        result: &TurnReadResult,
        now_ms: i64,
    ) {
        let snapshot = match result {
            TurnReadResult::Tokens(delta) => {
                let tokens = (delta.input as i64)
                    .saturating_add(delta.cached_input as i64)
                    .saturating_add(delta.cache_creation as i64)
                    .saturating_add(delta.output as i64);
                let fallback_w = delta.input as f64
                    + delta.cache_creation as f64
                    + delta.cached_input as f64 * 0.1
                    + delta.output as f64 * 5.0;
                let week_percent = self
                    .week_percent_per_token(agent, Some(&delta.account_key))
                    .map(|rate| fallback_w * rate);
                RunningWorkSnapshot {
                    turn_id,
                    turn_started_at,
                    tokens: Some(tokens),
                    week_percent,
                    no_data: false,
                    sampled_at: now_ms,
                }
            }
            TurnReadResult::TooLarge => RunningWorkSnapshot {
                turn_id,
                turn_started_at,
                tokens: None,
                week_percent: None,
                no_data: true,
                sampled_at: now_ms,
            },
            TurnReadResult::NoData => RunningWorkSnapshot {
                turn_id,
                turn_started_at,
                tokens: None,
                week_percent: None,
                no_data: false,
                sampled_at: now_ms,
            },
        };
        self.running_work
            .insert(assignment_id.to_string(), snapshot);
    }

    /// Drops the live snapshot when an assignment settles.
    pub(crate) fn clear_running_work(&mut self, assignment_id: &str) {
        self.running_work.remove(assignment_id);
    }

    /// Whether some account of the Agent was read at or after a time.
    pub(crate) fn was_read_after(&self, agent: &str, at: i64) -> bool {
        self.series.iter().any(|(key, points)| {
            key.agent == agent && points.last().is_some_and(|last| last.last_seen_at >= at)
        })
    }

    /// Cumulative measured usage across completed turns of one assignment so
    /// running cards and overviews can report progress without rescanning files.
    pub(crate) fn assignment_cumulative_usage_json(
        &self,
        assignment_id: &str,
        agent: &str,
    ) -> Value {
        if !agent_supports_token_usage(agent) {
            return json!({
                "status": "noData",
                "reason": "tokenUsageUnavailable",
            });
        }
        let mut found = false;
        let mut tokens: i64 = 0;
        let mut week_sum: Option<f64> = None;
        for work in &self.work {
            if work.assignment_id != assignment_id {
                continue;
            }
            found = true;
            if let Some(t) = &work.used.tokens {
                tokens = tokens
                    .saturating_add(t.input)
                    .saturating_add(t.cached_input)
                    .saturating_add(t.cache_creation)
                    .saturating_add(t.output);
            }
            if let Some(pct) = work
                .used
                .week_percent
                .filter(|v| v.is_finite() && *v >= 0.0)
            {
                *week_sum.get_or_insert(0.0) += pct;
            }
        }
        if let Some(live) = self.running_work.get(assignment_id) {
            if live.no_data {
                return json!({
                    "status": "noData",
                    "reason": "transcriptTooLarge",
                });
            }
            if let Some(live_tokens) = live.tokens.filter(|t| *t > 0) {
                found = true;
                tokens = tokens.saturating_add(live_tokens);
            }
            if let Some(pct) = live.week_percent.filter(|v| v.is_finite() && *v >= 0.0) {
                found = true;
                *week_sum.get_or_insert(0.0) += pct;
            }
        }
        if !found {
            return json!({ "status": "pending" });
        }
        let mut out = json!({
            "status": "estimated",
            "estimated": true,
            "tokens": tokens,
        });
        if let Some(pct) = week_sum {
            out["weekPercent"] = json!(two_decimals(pct));
        }
        out
    }

    /// How much the quotas of the Agent rose around a time, by account. A
    /// period that was reset in between, or was not read close enough, has none.
    pub(crate) fn rises_around(&self, agent: &str, from: i64, until: i64) -> Vec<AccountRise> {
        let mut rises: Vec<AccountRise> = Vec::new();
        for (key, points) in self.series.iter().filter(|(key, _)| key.agent == agent) {
            let Some(length) = window_ms(&key.label) else {
                continue;
            };
            let account_key = key.account.clone().unwrap_or_else(|| "default".to_string());
            if account_key == UNNAMED_ACCOUNT {
                continue;
            }
            let rise = rise_around(points, from, until);
            let known = rises
                .iter()
                .position(|item| item.account_key == account_key);
            let at = known.unwrap_or_else(|| {
                rises.push(AccountRise {
                    account_key,
                    week: None,
                    session: None,
                    week_per_session: None,
                });
                rises.len() - 1
            });
            if length == WEEK_MS {
                rises[at].week = rise;
            } else {
                rises[at].session = rise;
            }
        }
        for item in &mut rises {
            let series_for = |length| {
                self.series
                    .iter()
                    .find(|(key, _)| {
                        key.agent == agent
                            && key.account.as_deref().unwrap_or("default") == item.account_key
                            && window_ms(&key.label) == Some(length)
                    })
                    .map(|(_, points)| points.as_slice())
                    .unwrap_or_default()
            };
            item.week_per_session =
                quota_exchange(series_for(SESSION_MS), series_for(WEEK_MS)).week_per_session;
        }
        rises
    }

    /// Splits the current weekly cycle's used percentage into lead, dispatched
    /// workers, and other (user's own chats) using already-recorded `workUsage`
    /// rows (never rescanning transcript folders). Providers do not split
    /// quota by caller natively, so the result is always marked `estimated`.
    fn usage_breakdown(
        &self,
        agent: &str,
        account: Option<&str>,
        cycle_start_ms: i64,
        week_used: f64,
    ) -> Option<Value> {
        if week_used <= 0.0 {
            return None;
        }
        let account = account.unwrap_or("default");
        let (mut lead_sum, mut has_lead) = (0.0, false);
        let (mut workers_sum, mut has_workers) = (0.0, false);
        for work in &self.work {
            if work.used.algorithm_version
                != alera_core::runtime::WorkUse::CURRENT_ALGORITHM_VERSION
                || work.agent != agent
                || work.used.account_key.as_deref() != Some(account)
                || work.ended_at < cycle_start_ms
            {
                continue;
            }
            let Some(percent) = work
                .used
                .week_percent
                .filter(|v| v.is_finite() && *v >= 0.0)
            else {
                continue;
            };
            if work
                .assignment_id
                .starts_with(alera_core::runtime::LEAD_USAGE_PREFIX)
            {
                lead_sum += percent;
                has_lead = true;
            } else {
                workers_sum += percent;
                has_workers = true;
            }
        }
        let attributed = lead_sum + workers_sum;
        let scale = if attributed > week_used && attributed > 0.0 {
            week_used / attributed
        } else {
            1.0
        };
        let lead = has_lead.then(|| one_decimal(lead_sum * scale));
        let workers = has_workers.then(|| one_decimal(workers_sum * scale));
        let other =
            one_decimal((week_used - (lead.unwrap_or(0.0) + workers.unwrap_or(0.0))).max(0.0));
        let mut breakdown = json!({
            "estimated": true,
            "otherPercent": other,
        });
        if let Some(lead) = lead {
            breakdown["leadPercent"] = json!(lead);
        }
        if let Some(workers) = workers {
            breakdown["workersPercent"] = json!(workers);
        }
        Some(breakdown)
    }

    /// Estimates cost of a proposed piece of work using median (p50) and p80
    /// of matching `(model, effort, workType)` history, falling back to
    /// `(model, effort)` and then `(model)` when sample count is below `MIN_WORK_SAMPLES`.
    pub(crate) fn estimate_work(
        &self,
        agent: &str,
        account: Option<&str>,
        model: Option<&str>,
        effort: Option<&str>,
        work_type: Option<&str>,
    ) -> WorkEstimate {
        if !agent_supports_token_usage(agent) {
            return WorkEstimate::NoData;
        }
        let kinds = collect_assignments(&self.work, agent, account);
        let target_type = normalized_work_type(work_type);
        let collect_weeks = |filter_effort: bool, filter_type: bool| -> Vec<f64> {
            let mut weeks = Vec::new();
            for ((m, e), kind) in &kinds {
                if let Some(model) = model {
                    if *m != Some(model) {
                        continue;
                    }
                }
                if filter_effort {
                    if let Some(effort) = effort {
                        if *e != Some(effort) {
                            continue;
                        }
                    }
                }
                for piece in kind.pieces.values() {
                    if filter_type && piece.work_type != target_type {
                        continue;
                    }
                    weeks.push(piece.week);
                }
            }
            weeks
        };
        if let Some(ref wt) = target_type {
            let typed = collect_weeks(true, true);
            if typed.len() >= MIN_WORK_SAMPLES {
                return WorkEstimate::Estimated {
                    median_week_percent: percentile(&typed, 0.5).unwrap_or(0.0),
                    p80_week_percent: percentile(&typed, 0.8).unwrap_or(0.0),
                    samples: typed.len(),
                    basis: "workType",
                    work_type: Some(wt.clone()),
                };
            }
        }
        let by_model_effort = collect_weeks(true, false);
        if by_model_effort.len() >= MIN_WORK_SAMPLES {
            return WorkEstimate::Estimated {
                median_week_percent: percentile(&by_model_effort, 0.5).unwrap_or(0.0),
                p80_week_percent: percentile(&by_model_effort, 0.8).unwrap_or(0.0),
                samples: by_model_effort.len(),
                basis: "model",
                work_type: None,
            };
        }
        let by_model = collect_weeks(false, false);
        if by_model.len() >= MIN_WORK_SAMPLES {
            return WorkEstimate::Estimated {
                median_week_percent: percentile(&by_model, 0.5).unwrap_or(0.0),
                p80_week_percent: percentile(&by_model, 0.8).unwrap_or(0.0),
                samples: by_model.len(),
                basis: "model",
                work_type: None,
            };
        }
        WorkEstimate::InsufficientSamples
    }

    /// Computes historical error across completed assignments by summing all
    /// measured turns per `assignment_id` and comparing once against the
    /// assignment's original dispatch estimate. `withinP80Percent` uses only
    /// samples that recorded an upper-bound estimate as its denominator.
    pub(crate) fn work_estimate_accuracy(&self, agent: &str) -> Option<Value> {
        #[derive(Default)]
        struct Totals {
            has_older_version: bool,
            has_unmeasured_week: bool,
            actual_week: f64,
            estimated_week: Option<f64>,
            estimated_p80_week: Option<f64>,
        }
        let mut by_assignment: std::collections::BTreeMap<&str, Totals> = Default::default();
        for work in &self.work {
            if work.agent != agent
                || work
                    .assignment_id
                    .starts_with(alera_core::runtime::LEAD_USAGE_PREFIX)
            {
                continue;
            }
            let entry = by_assignment
                .entry(work.assignment_id.as_str())
                .or_default();
            if work.used.algorithm_version
                != alera_core::runtime::WorkUse::CURRENT_ALGORITHM_VERSION
            {
                entry.has_older_version = true;
                continue;
            }
            let Some(week) = work.used.week_percent else {
                entry.has_unmeasured_week = true;
                continue;
            };
            entry.actual_week += week;
            if entry.estimated_week.is_none() {
                entry.estimated_week = work.estimated_week_percent;
            }
            if entry.estimated_p80_week.is_none() {
                entry.estimated_p80_week = work.estimated_p80_week_percent;
            }
        }
        let mut samples: i64 = 0;
        let mut abs_error_sum = 0.0;
        let mut p80_samples: i64 = 0;
        let mut within_p80: i64 = 0;
        for totals in by_assignment.into_values() {
            if totals.has_older_version || totals.has_unmeasured_week {
                continue;
            }
            let Some(est) = totals.estimated_week.filter(|v| v.is_finite()) else {
                continue;
            };
            samples += 1;
            abs_error_sum += (totals.actual_week - est).abs();
            if let Some(p80) = totals.estimated_p80_week.filter(|v| v.is_finite()) {
                p80_samples += 1;
                if totals.actual_week <= p80 {
                    within_p80 += 1;
                }
            }
        }
        if samples < MIN_WORK_SAMPLES as i64 {
            return None;
        }
        let mut out = json!({
            "samples": samples,
            "meanAbsErrorPercent": two_decimals(abs_error_sum / samples as f64),
        });
        if p80_samples > 0 {
            out["withinP80Percent"] =
                json!(((within_p80 as f64 / p80_samples as f64) * 100.0).round());
        }
        Some(out)
    }

    /// The usual cost per model and thinking level, and how much more of it
    /// fits. `week_left` is the net worker budget after deducting lead and
    /// other usage, `session_left` what the running five-hour period has left.
    fn work_kinds(
        &self,
        agent: &str,
        account: Option<&str>,
        now: i64,
        week_left: f64,
        session_left: Option<(f64, i64)>,
    ) -> Vec<Value> {
        let mut kinds: Vec<_> = collect_assignments(&self.work, agent, account)
            .into_iter()
            .filter(|(_, kind)| kind.pieces.len() >= MIN_WORK_SAMPLES)
            .collect();
        kinds.sort_by_key(|(_, kind)| std::cmp::Reverse(kind.pieces.len()));
        kinds.truncate(MAX_WORK_KINDS);
        kinds
            .into_iter()
            .map(|((model, effort), kind)| {
                let pieces = kind.pieces.values();
                // Keep all complete measured pieces (including tiny 0.0%/0.01%
                // jobs) and report median (p50) + p80 so skewed sizes are visible.
                let weeks: Vec<f64> = pieces.clone().map(|piece| piece.week).collect();
                let p50 = percentile(&weeks, 0.5);
                let p80 = percentile(&weeks, 0.8);
                let session = recent_mean(
                    pieces
                        .clone()
                        .filter_map(|piece| Some((piece.ended_at, piece.session?))),
                    now,
                );
                let mut row = json!({
                    "model": named(model),
                    "effort": named(effort),
                    "samples": kind.pieces.len(),
                    "weekPercent": p50.map(two_decimals),
                });
                if let Some(p50) = p50 {
                    row["p50WeekPercent"] = json!(two_decimals(p50));
                }
                if let Some(p80) = p80 {
                    row["p80WeekPercent"] = json!(two_decimals(p80));
                }
                if let Some(session) = session {
                    row["fiveHourPercent"] = json!(one_decimal(session));
                }
                if let Some((count, capped)) = more_work(week_left, p50) {
                    row["moreUntilReset"] = json!(count);
                    if capped {
                        row["moreUntilResetCapped"] = json!(true);
                    }
                }
                let mut by_type_map: std::collections::BTreeMap<&str, Vec<f64>> =
                    Default::default();
                for piece in pieces.clone() {
                    if let Some(wt) = piece.work_type.as_deref() {
                        by_type_map.entry(wt).or_default().push(piece.week);
                    }
                }
                let by_type: Vec<Value> = by_type_map
                    .into_iter()
                    .filter(|(_, vals)| vals.len() >= MIN_WORK_SAMPLES)
                    .map(|(wt, vals)| {
                        json!({
                            "workType": wt,
                            "samples": vals.len(),
                            "p50WeekPercent": percentile(&vals, 0.5).map(two_decimals),
                            "p80WeekPercent": percentile(&vals, 0.8).map(two_decimals),
                        })
                    })
                    .collect();
                if !by_type.is_empty() {
                    row["byWorkType"] = json!(by_type);
                }
                let timed = pieces.filter(|piece| piece.duration_ms > 0 && piece.session.is_some());
                if let Some((left, reset)) = session_left.filter(|(_, reset)| *reset > now) {
                    if timed.clone().count() >= MIN_WORK_SAMPLES {
                        let duration = recent_mean(
                            timed
                                .clone()
                                .map(|piece| (piece.ended_at, piece.duration_ms as f64)),
                            now,
                        );
                        let measured_session = recent_mean(
                            timed.filter_map(|piece| Some((piece.ended_at, piece.session?))),
                            now,
                        );
                        if let (
                            Some((time_count, time_capped)),
                            Some((quota_count, quota_capped)),
                            Some((week_count, week_capped)),
                        ) = (
                            more_work((reset - now) as f64, duration),
                            more_work(left, measured_session),
                            more_work(week_left, p50),
                        ) {
                            let (best_quota, best_quota_capped) = if week_count < quota_count {
                                (week_count, week_capped)
                            } else {
                                (quota_count, quota_capped)
                            };
                            let (more_now, more_now_capped) = if time_count < best_quota {
                                (time_count, time_capped)
                            } else {
                                (best_quota, best_quota_capped)
                            };
                            row["moreNow"] = json!(more_now);
                            if more_now_capped {
                                row["moreNowCapped"] = json!(true);
                            }
                            row["moreNowLimitedBy"] = json!(if time_count < best_quota {
                                "timeBeforeReset"
                            } else {
                                "quota"
                            });
                        }
                    }
                }
                row
            })
            .collect()
    }
}

fn rise_around(points: &[QuotaPacePoint], from: i64, until: i64) -> Option<QuotaRise> {
    let first = points.partition_point(|point| point.fetched_at <= from);
    let first = first.checked_sub(1)?;
    let last = first
        + points[first..]
            .iter()
            .position(|point| point.last_seen_at >= until)?;
    let begins = points[first].last_seen_at.min(from);
    let ends = points[last].fetched_at.max(until);
    let reset = points[first..=last]
        .windows(2)
        .any(|pair| did_reset_between(&pair[0], &pair[1]));
    if reset || from - begins > MAX_WORK_READING_GAP_MS || ends - until > MAX_WORK_READING_GAP_MS {
        return None;
    }
    Some(QuotaRise {
        from: begins,
        until: ends,
        percent: (points[last].used_percent? - points[first].used_percent?).max(0.0),
    })
}

#[cfg(test)]
mod quota_work_tests {
    use super::*;
    use alera_core::runtime::{WorkTokens, WorkUse};

    const NOW: i64 = 1_000_000_000_000;
    const MINUTE: i64 = 60_000;

    fn point(from: i64, until: i64, used: f64, resets_at: i64) -> QuotaPacePoint {
        QuotaPacePoint {
            fetched_at: NOW + from * MINUTE,
            last_seen_at: NOW + until * MINUTE,
            used_percent: Some(used),
            remaining_amount: None,
            resets_at: Some(resets_at),
            pace_scope: None,
        }
    }

    #[test]
    fn a_rise_is_taken_from_the_nearest_readings_around_the_work() {
        let reset = NOW + DAY_MS;
        let points = [
            point(0, 15, 10.0, reset),
            point(30, 30, 12.0, reset),
            point(45, 60, 15.0, reset),
        ];
        let rise =
            |from: i64, until: i64| rise_around(&points, NOW + from * MINUTE, NOW + until * MINUTE);
        assert_eq!(
            rise(20, 40),
            Some(QuotaRise {
                from: NOW + 15 * MINUTE,
                until: NOW + 45 * MINUTE,
                percent: 5.0,
            })
        );
        assert_eq!(rise(5, 10).unwrap().percent, 0.0);
        assert_eq!(rise(20, 61), None);
        assert_eq!(rise(-1, 10), None);

        let after_reset = [
            point(0, 0, 90.0, reset),
            point(30, 30, 95.0, reset + DAY_MS),
        ];
        assert_eq!(rise_around(&after_reset, NOW, NOW + MINUTE), None);
        let far = [point(0, 0, 10.0, reset), point(90, 90, 12.0, reset)];
        assert_eq!(rise_around(&far, NOW, NOW + MINUTE), None);
    }

    fn work(id: &str, model: &str, week: Option<f64>) -> MeasuredWork {
        MeasuredWork {
            assignment_id: id.into(),
            agent: "claude".into(),
            started_at: NOW - 10 * MINUTE,
            ended_at: NOW,
            work_type: None,
            estimated_week_percent: None,
            estimated_p80_week_percent: None,
            used: WorkUse {
                algorithm_version: WorkUse::CURRENT_ALGORITHM_VERSION,
                account_key: Some("default".into()),
                model: Some(model.into()),
                effort: Some("high".into()),
                tokens: Some(WorkTokens::default()),
                week_percent: week,
                session_percent: week.map(|week| week * 10.0),
                shared: false,
            },
        }
    }

    #[test]
    fn usual_work_tells_how_much_more_fits() {
        let mut history = QuotaPaceHistory::default();
        history.add_measured_work([
            work("a", "opus", Some(1.0)),
            work("a", "opus", Some(1.0)),
            work("b", "opus", Some(2.0)),
            work("c", "opus", Some(2.0)),
            work("d", "opus", None),
            work("e", "haiku", Some(0.1)),
        ]);
        let kinds = history.work_kinds("claude", None, NOW, 15.0, Some((50.0, NOW + 22 * MINUTE)));
        assert_eq!(
            kinds,
            [json!({
                "model": "opus",
                "effort": "high",
                "samples": 3,
                "weekPercent": 2.0,
                "p50WeekPercent": 2.0,
                "p80WeekPercent": 2.0,
                "fiveHourPercent": 20.0,
                "moreUntilReset": 7,
                "moreNow": 1,
                "moreNowLimitedBy": "timeBeforeReset",
            })]
        );
        assert!(history
            .work_kinds("claude", Some("work"), NOW, 15.0, None)
            .is_empty());
        assert!(history
            .work_kinds("codex", None, NOW, 15.0, None)
            .is_empty());
    }

    #[test]
    fn old_and_mixed_assignments_do_not_count_toward_the_new_mean() {
        let mut history = QuotaPaceHistory::default();
        let mut old = work("a", "opus", Some(99.0));
        old.used.algorithm_version = 0;
        history.add_measured_work([
            old,
            work("a", "opus", Some(1.0)),
            work("b", "opus", Some(1.0)),
            work("c", "opus", Some(1.0)),
        ]);
        assert!(history
            .work_kinds("claude", None, NOW, 100.0, Some((99.0, NOW + 22 * MINUTE)))
            .is_empty());
        history.add_measured_work([work("d", "opus", Some(1.0))]);
        let kinds = history.work_kinds("claude", None, NOW, 100.0, None);
        assert_eq!(kinds[0]["weekPercent"], 1.0);
        assert_eq!(kinds[0]["moreUntilReset"], 99);
        assert_eq!(kinds[0]["moreUntilResetCapped"], true);
        assert!(kinds[0].get("moreNow").is_none());
    }

    #[test]
    fn work_that_cost_nothing_measurable_promises_nothing() {
        let mut history = QuotaPaceHistory::default();
        history.add_measured_work(["a", "b", "c"].map(|id| work(id, "opus", Some(0.0))));
        let kinds = history.work_kinds("claude", None, NOW, 15.0, None);
        assert_eq!(kinds[0]["samples"], 3);
        assert!(kinds[0].get("moreUntilReset").is_none());
    }

    #[test]
    fn keeps_small_samples_reports_p50_p80_and_groups_by_work_type_with_fallback() {
        let mut history = QuotaPaceHistory::default();
        let typed = |id: &str, wt: &str, pct: f64| {
            let mut row = work(id, "opus", Some(pct));
            row.work_type = Some(wt.into());
            row
        };
        history.add_measured_work([
            typed("r1", "review", 0.01),
            typed("r2", "review", 0.12),
            typed("r3", "review", 0.15),
            typed("b1", "build", 0.60),
            typed("b2", "build", 0.75),
            typed("b3", "build", 0.79),
            typed("x1", "tiny", 0.0),
        ]);
        let kinds = history.work_kinds("claude", None, NOW, 10.0, None);
        assert_eq!(kinds[0]["samples"], 7);
        assert_eq!(kinds[0]["p50WeekPercent"], 0.15);
        assert_eq!(kinds[0]["p80WeekPercent"], 0.75);
        let by_type = kinds[0]["byWorkType"].as_array().unwrap();
        assert_eq!(by_type.len(), 2);
        assert_eq!(by_type[0]["workType"], "build");
        assert_eq!(by_type[0]["p50WeekPercent"], 0.75);
        assert_eq!(by_type[1]["workType"], "review");
        assert_eq!(by_type[1]["p50WeekPercent"], 0.12);

        // Matching workType uses typed distribution.
        let build_est =
            history.estimate_work("claude", None, Some("opus"), Some("high"), Some("build"));
        assert_eq!(
            build_est,
            WorkEstimate::Estimated {
                median_week_percent: 0.75,
                p80_week_percent: 0.79,
                samples: 3,
                basis: "workType",
                work_type: Some("build".into()),
            }
        );
        // Too few samples for "tiny" falls back to model overall.
        let tiny_est =
            history.estimate_work("claude", None, Some("opus"), Some("high"), Some("tiny"));
        assert_eq!(
            tiny_est,
            WorkEstimate::Estimated {
                median_week_percent: 0.15,
                p80_week_percent: 0.75,
                samples: 7,
                basis: "model",
                work_type: None,
            }
        );
        // Agent without readable token transcripts explicitly reports no data.
        assert_eq!(
            history.estimate_work("agy", None, None, None, None),
            WorkEstimate::NoData
        );
        assert_eq!(
            history.assignment_cumulative_usage_json("w1", "agy")["status"],
            "noData"
        );
    }

    #[test]
    fn multi_turn_assignments_group_under_dominant_kind_and_skip_partial_or_lead_rows() {
        let mut history = QuotaPaceHistory::default();
        let mut split_low = work("a", "sonnet", Some(0.1));
        split_low.used.effort = None;
        let mut split_high = work("a", "opus", Some(0.4));
        split_high.used.effort = Some("high".into());
        history.add_measured_work([
            split_low,
            split_high,
            work("b", "opus", Some(0.5)),
            work("c", "opus", Some(0.5)),
            work("partial", "opus", Some(0.1)),
            work("partial", "opus", None),
            work(
                &format!("{}main", alera_core::runtime::LEAD_USAGE_PREFIX),
                "opus",
                Some(9.0),
            ),
        ]);
        let kinds = history.work_kinds("claude", None, NOW, 5.0, None);
        assert_eq!(kinds.len(), 1);
        assert_eq!(kinds[0]["model"], "opus");
        assert_eq!(kinds[0]["effort"], "high");
        assert_eq!(kinds[0]["samples"], 3);
        assert_eq!(kinds[0]["weekPercent"], 0.5);
        assert_eq!(kinds[0]["moreUntilReset"], 10);
    }

    #[test]
    fn usage_breakdown_splits_lead_workers_and_other_and_scales_overflow() {
        let mut history = QuotaPaceHistory::default();
        let mut lead = work(
            &format!("{}main", alera_core::runtime::LEAD_USAGE_PREFIX),
            "opus",
            Some(4.0),
        );
        lead.ended_at = NOW;
        let mut worker = work("w1", "opus", Some(10.0));
        worker.ended_at = NOW;
        let mut old_cycle = work("old", "opus", Some(50.0));
        old_cycle.ended_at = NOW - WEEK_MS - MINUTE;
        history.add_measured_work([lead, worker, old_cycle]);

        let split = history
            .usage_breakdown("claude", None, NOW - WEEK_MS, 20.0)
            .unwrap();
        assert_eq!(split["estimated"], true);
        assert_eq!(split["leadPercent"], 4.0);
        assert_eq!(split["workersPercent"], 10.0);
        assert_eq!(split["otherPercent"], 6.0);

        let capped = history
            .usage_breakdown("claude", None, NOW - WEEK_MS, 7.0)
            .unwrap();
        assert_eq!(capped["leadPercent"], 2.0);
        assert_eq!(capped["workersPercent"], 5.0);
        assert_eq!(capped["otherPercent"], 0.0);

        let mut workers_only = QuotaPaceHistory::default();
        workers_only.add_measured_work([work("w2", "opus", Some(8.0))]);
        let only = workers_only
            .usage_breakdown("claude", None, NOW - WEEK_MS, 20.0)
            .unwrap();
        assert!(only.get("leadPercent").is_none());
        assert_eq!(only["workersPercent"], 8.0);
        assert_eq!(only["otherPercent"], 12.0);
    }

    #[test]
    fn work_estimate_accuracy_compares_estimated_against_actual() {
        let mut history = QuotaPaceHistory::default();
        let with_est = |id: &str, est: f64, p80: Option<f64>, actual: f64| {
            let mut row = work(id, "opus", Some(actual));
            row.estimated_week_percent = Some(est);
            row.estimated_p80_week_percent = p80;
            row
        };
        // Multi-turn assignment "e3": estimated 1.0 (p80 1.2), turns 0.2 + 0.9 = 1.1 (within p80,
        // error 0.1 - NOT comparing 0.2 alone!). "e2" has no p80 so it is excluded from p80 denominator.
        history.add_measured_work([
            with_est("e1", 0.2, Some(0.5), 0.1),
            with_est("e2", 0.2, None, 0.3),
            with_est("e3", 1.0, Some(1.2), 0.2),
            work("e3", "opus", Some(0.9)),
        ]);
        let acc = history.work_estimate_accuracy("claude").unwrap();
        assert_eq!(acc["samples"], 3);
        assert_eq!(acc["withinP80Percent"], 100.0);
        assert_eq!(acc["meanAbsErrorPercent"], 0.1);
    }

    #[test]
    fn running_work_snapshot_overwrites_instead_of_accumulating_and_handles_too_large() {
        let mut history = QuotaPaceHistory::default();
        let mut prior = work("live-1", "opus", Some(0.2));
        prior.used.tokens = Some(WorkTokens {
            input: 1000,
            cached_input: 0,
            cache_creation: 0,
            output: 200,
        });
        history.add_measured_work([prior]);
        assert!(history.running_sample_due("live-1", 10, NOW, 5 * MINUTE));

        let first = TurnReadResult::Tokens(TurnTokens {
            account_key: "default".into(),
            model: "opus".into(),
            input: 500,
            cached_input: 0,
            cache_creation: 0,
            output: 100,
            weight: 1000.0,
        });
        history.set_running_snapshot("live-1", 10, NOW - MINUTE, "claude", &first, NOW);
        assert!(!history.running_sample_due("live-1", 10, NOW + 4 * MINUTE, 5 * MINUTE));
        assert!(history.running_sample_due("live-1", 10, NOW + 5 * MINUTE, 5 * MINUTE));
        let refreshed = TurnReadResult::Tokens(TurnTokens {
            account_key: "default".into(),
            model: "opus".into(),
            input: 750,
            cached_input: 0,
            cache_creation: 0,
            output: 150,
            weight: 1500.0,
        });
        history.set_running_snapshot(
            "live-1",
            10,
            NOW - MINUTE,
            "claude",
            &refreshed,
            NOW + 5 * MINUTE,
        );
        let usage = history.assignment_cumulative_usage_json("live-1", "claude");
        assert_eq!(usage["status"], "estimated");
        assert_eq!(usage["tokens"], 2100);
        assert_eq!(usage["weekPercent"], 0.35);

        history.set_running_snapshot(
            "live-1",
            10,
            NOW - MINUTE,
            "claude",
            &TurnReadResult::TooLarge,
            NOW + 10 * MINUTE,
        );
        assert_eq!(
            history.assignment_cumulative_usage_json("live-1", "claude")["status"],
            "noData"
        );
        assert!(history.try_begin_session_read("sess-1"));
        assert!(!history.try_begin_session_read("sess-1"));
        history.finish_session_read("sess-1");
        assert!(history.try_begin_session_read("sess-1"));
        history.clear_running_work("live-1");
    }
}
