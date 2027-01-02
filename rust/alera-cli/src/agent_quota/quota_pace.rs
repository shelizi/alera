// Quota pace estimator for dispatch planning.
//
// Each `(agent, account, period label)` keeps the readings of the last weeks.
// They come from the stored record of the Host, so estimates go on after a
// restart. Nothing here shows an email, a token or a display name, and results
// are always marked as estimates.

use alera_core::runtime::{QuotaCalibrationRow, QuotaPeriodReading, QuotaReadingChange};

const INSUFFICIENT_PACE: &str = "Not enough data to estimate how long this lasts.";
/// A shorter gap turns a tiny change into a noisy rate.
const MIN_PACE_GAP_MS: i64 = 60_000;
/// Weeks of changes. More would weigh next to nothing.
const MAX_PACE_POINTS_PER_PERIOD: usize = 5_000;
const MAX_PACE_PERIODS: usize = 256;
/// What waits to be stored when the store cannot be written.
const MAX_UNSAVED_READINGS: usize = 2_048;
const MAX_ESTIMATE_MS: i64 = 366 * DAY_MS;
const HOUR_MS: i64 = 60 * 60 * 1000;
const DAY_MS: i64 = 24 * HOUR_MS;
const SESSION_MS: i64 = 5 * HOUR_MS;
const WEEK_MS: i64 = 7 * DAY_MS;
/// How far back stored readings are loaded. Everything older counts for less
/// than a tenth in every estimate.
pub(crate) const QUOTA_HISTORY_MS: i64 = 60 * DAY_MS;
/// Providers round reset times or count them from the moment of the request.
/// Real resets are hours apart.
const RESET_WINDOW_TOLERANCE_MS: i64 = 2 * 60_000;
/// No account can have this name.
const UNNAMED_ACCOUNT: &str = "#unnamed";
const RESET_DELTA_EPSILON: f64 = 0.0001;
const AGY_WEEKLY_LABEL: &str = "Claude And GPT Models - Weekly";
const AGY_JUMP: f64 = 25.0;
const AGY_CONFIRM_TOLERANCE: f64 = 5.0;
const AGY_CONFIRM_WITHIN_MS: i64 = 45 * 60_000;
const MIN_ROLLING_PACE_MS: i64 = 20 * 60_000;

fn rolling_agy_window(agent: &str, label: &str, resets_at: Option<i64>) -> Option<i64> {
    if agent != "agy" || resets_at.is_some() {
        return None;
    }
    let label = label.to_ascii_lowercase();
    if label.ends_with(" - weekly") {
        Some(WEEK_MS)
    } else if label.ends_with(" - 5 hour") {
        Some(SESSION_MS)
    } else {
        None
    }
}

#[derive(Clone, Debug)]
struct AgyWeeklyReading {
    accepted: f64,
    observed_at: i64,
    pending: Option<(i64, f64)>,
}

impl AgyWeeklyReading {
    /// Reprocessing a cached reply cannot confirm a jump.
    fn observe(&mut self, used: f64, at: i64) -> bool {
        if at <= self.observed_at {
            return self.pending.is_some() || used != self.accepted;
        }
        self.observed_at = at;
        let confirmed = self.pending.is_some_and(|(prior_at, value)| {
            at.saturating_sub(prior_at) <= AGY_CONFIRM_WITHIN_MS
                && (used - value).abs() <= AGY_CONFIRM_TOLERANCE
        });
        if (used - self.accepted).abs() < AGY_JUMP || confirmed {
            self.accepted = used;
            self.pending = None;
            false
        } else {
            self.pending = Some((at, used));
            true
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct QuotaPaceKey {
    agent: String,
    account: Option<String>,
    label: String,
}

/// A value and the time in which it was seen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QuotaPacePoint {
    pub(crate) fetched_at: i64,
    pub(crate) last_seen_at: i64,
    pub(crate) used_percent: Option<f64>,
    pub(crate) remaining_amount: Option<f64>,
    pub(crate) resets_at: Option<i64>,
    pub(crate) pace_scope: Option<String>,
}

impl QuotaPacePoint {
    /// Rises with use, whatever the provider reports.
    fn level(&self) -> Option<f64> {
        self.used_percent
            .or_else(|| self.remaining_amount.map(|left| -left))
    }

    fn is_unused(&self) -> bool {
        self.used_percent == Some(0.0)
    }
}

/// How fast a period was used, recent readings counting more.
#[derive(Clone, Copy, Debug)]
struct BurnRate {
    per_ms: f64,
    /// The time the readings cover.
    span_ms: i64,
    /// A calibrated shortest stretch, where the built-in one was replaced.
    min_span_ms: Option<i64>,
    previous_periods: usize,
    corroborated: bool,
    /// The earlier periods are known to be of this account and plan. Others
    /// are shown, but nothing is decided by them.
    identified: bool,
}

impl BurnRate {
    fn usable_at(self, default_span_ms: i64) -> bool {
        self.previous_periods > 0 || self.span_ms >= self.min_span_ms.unwrap_or(default_span_ms)
    }

    fn basis(self) -> &'static str {
        if self.previous_periods > 0 {
            "previousPeriods"
        } else {
            "recentPace"
        }
    }

    fn describe(self, value: &mut Value) {
        if self.previous_periods > 0 {
            value["basis"] = json!(self.basis());
            value["previousPeriodCount"] = json!(self.previous_periods);
            value["currentPeriodCorroborated"] = json!(self.corroborated);
            if !self.identified {
                value["accountVerified"] = json!(false);
            }
        }
    }
}

// Store an opaque scope rather than a provider account ID, and never use a
// profile alias alone as evidence that the account or quota plan is unchanged.
fn quota_pace_scope(
    account: Option<&str>,
    plan: Option<&str>,
    qualifier: Option<&str>,
) -> Option<String> {
    let account = account.filter(|text| !text.trim().is_empty())?;
    let plan = plan.filter(|text| !text.trim().is_empty())?;
    let key = serde_json::to_vec(&(account, plan, qualifier)).ok()?;
    Some(format!("{:x}", Sha256::digest(key)))
}

#[derive(Clone, Debug, Default)]
pub(crate) struct QuotaPaceHistory {
    series: std::collections::BTreeMap<QuotaPaceKey, Vec<QuotaPacePoint>>,
    unsaved: Vec<QuotaReadingChange>,
    /// Provider and account of every successful reading, also of those that
    /// have no periods to keep.
    read_accounts: std::collections::BTreeSet<(String, Option<String>)>,
    read_accounts_unsaved: bool,
    agy_weekly: std::collections::BTreeMap<String, AgyWeeklyReading>,
    /// Oldest first.
    work: Vec<MeasuredWork>,
    running_work: std::collections::HashMap<String, RunningWorkSnapshot>,
    in_flight_sessions: std::collections::HashSet<String>,
    lead_turn_starts: std::collections::HashMap<String, i64>,
    pub(crate) calibration: QuotaCalibrations,
}

/// The length of a period that the plan for the lead works with. Every
/// provider labels these two the same way.
fn window_ms(label: &str) -> Option<i64> {
    match label.to_ascii_lowercase().as_str() {
        "5 hour" | "session" => Some(SESSION_MS),
        "weekly" | "week" => Some(WEEK_MS),
        _ => None,
    }
}

/// The age at which a reading counts half: a seventh of the period, which is a
/// day for a week, so that nights without work are part of the rate.
fn half_life_ms(label: &str) -> f64 {
    window_ms(label).map_or(DAY_MS, |window| window / 7) as f64
}

/// None is the default account. One whose name may not be shown, such as an
/// email or a folder, must not be mixed with it.
fn history_account(raw: &str) -> Option<String> {
    let raw = raw.trim();
    (!raw.is_empty() && !raw.eq_ignore_ascii_case("default"))
        .then(|| public_account(raw).unwrap_or_else(|| UNNAMED_ACCOUNT.to_string()))
}

impl QuotaPaceHistory {
    /// Takes over what an earlier Host stored, oldest first.
    pub(crate) fn load(&mut self, readings: Vec<QuotaPeriodReading>) {
        for item in readings {
            let key = QuotaPaceKey {
                account: Some(item.account_key).filter(|name| name != "default"),
                agent: item.agent,
                label: item.period_label,
            };
            let points = self.series.entry(key).or_default();
            if points
                .last()
                .is_some_and(|last| item.read_at <= last.last_seen_at)
            {
                continue;
            }
            points.push(QuotaPacePoint {
                fetched_at: item.read_at,
                last_seen_at: item.last_read_at.max(item.read_at),
                used_percent: item.used_percent,
                remaining_amount: item.remaining_amount,
                resets_at: item.resets_at,
                pace_scope: item.pace_scope,
            });
        }
    }

    /// Whether this account was ever read, which means it was set up once.
    pub(crate) fn was_read(&self, agent: &str, account_id: &str) -> bool {
        let account = history_account(account_id);
        self.series
            .keys()
            .any(|key| key.agent == agent && key.account == account)
    }

    /// The same for any provider, by the name its snapshots carry.
    pub(crate) fn was_set_up(&self, provider: &str, account_id: &str) -> bool {
        let account = (provider.to_string(), history_account(account_id));
        self.read_accounts.contains(&account)
    }

    pub(crate) fn load_read_accounts(&mut self, stored: &str) {
        let stored: Vec<(String, Option<String>)> =
            serde_json::from_str(stored).unwrap_or_default();
        self.read_accounts.extend(stored);
    }

    /// The whole list when it grew since the last call.
    pub(crate) fn take_unsaved_read_accounts(&mut self) -> Option<String> {
        std::mem::take(&mut self.read_accounts_unsaved)
            .then(|| serde_json::to_string(&self.read_accounts).ok())
            .flatten()
    }

    pub(crate) fn keep_read_accounts_unsaved(&mut self) {
        self.read_accounts_unsaved = true;
    }

    /// What has to be stored since the last call.
    pub(crate) fn take_unsaved(&mut self) -> Vec<QuotaReadingChange> {
        std::mem::take(&mut self.unsaved)
    }

    /// Puts back what could not be stored.
    pub(crate) fn keep_unsaved(&mut self, mut changes: Vec<QuotaReadingChange>) {
        changes.append(&mut self.unsaved);
        let surplus = changes.len().saturating_sub(MAX_UNSAVED_READINGS);
        changes.drain(..surplus);
        self.unsaved = changes;
    }

    /// Keep a suspicious untimed Claude/GPT weekly reading out of dispatch,
    /// alerts and persisted pace until a distinct poll confirms it.
    pub(crate) fn stabilize_payload(&mut self, payload: &mut Value) {
        let Some(snapshots) = payload.get_mut("snapshots").and_then(Value::as_array_mut) else {
            return;
        };
        for snapshot in snapshots {
            if snapshot["provider"] != "agy" || snapshot["status"] != "ok" {
                continue;
            }
            if matches!(
                snapshot["dataQuality"].as_str(),
                Some("estimated" | "identity-unverified")
            ) {
                continue;
            }
            let Some(at) = snapshot["updatedAt"].as_i64() else {
                continue;
            };
            // Key by the raw identity in memory only. Different local accounts
            // whose names cannot be displayed must not confirm each other.
            let account = snapshot["accountId"]
                .as_str()
                .unwrap_or("default")
                .to_owned();
            if !self.agy_weekly.contains_key(&account) && self.agy_weekly.len() >= MAX_PACE_PERIODS
            {
                if let Some(oldest) = self
                    .agy_weekly
                    .iter()
                    .min_by_key(|(_, reading)| reading.observed_at)
                    .map(|(key, _)| key.clone())
                {
                    self.agy_weekly.remove(&oldest);
                }
            }
            let history_name = history_account(&account);
            let last = (history_name.as_deref() != Some(UNNAMED_ACCOUNT))
                .then(|| {
                    self.points("agy", history_name.as_deref(), AGY_WEEKLY_LABEL)
                        .last()
                })
                .flatten()
                .filter(|last| last.resets_at.is_none())
                .and_then(|last| Some((last.used_percent?, last.last_seen_at)));
            let Some(buckets) = snapshot.get_mut("buckets").and_then(Value::as_array_mut) else {
                continue;
            };
            let Some(bucket) = buckets
                .iter_mut()
                .find(|bucket| bucket["name"] == AGY_WEEKLY_LABEL)
            else {
                continue;
            };
            if bucket["resetsAt"].as_i64().is_some() {
                self.agy_weekly.remove(&account);
                continue;
            }
            let Some(used) =
                finite(bucket.get("usedPercent")).filter(|n| (0.0..=100.0).contains(n))
            else {
                continue;
            };
            let reading = self.agy_weekly.entry(account).or_insert_with(|| {
                let (accepted, observed_at) = last.unwrap_or((used, at));
                AgyWeeklyReading {
                    accepted,
                    observed_at,
                    pending: None,
                }
            });
            if reading.observe(used, at) {
                bucket["usedPercent"] = json!(reading.accepted);
                bucket["readingPending"] = json!(true);
            }
        }
    }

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
            let account_id = snapshot.get("accountId").and_then(Value::as_str);
            let read = (provider.to_string(), account_id.and_then(history_account));
            self.read_accounts_unsaved |= self.read_accounts.insert(read);
            let Some(agent) = quota_agent(provider) else {
                continue;
            };
            let Some(fetched_at) = snapshot.get("updatedAt").and_then(Value::as_i64) else {
                continue;
            };
            let account = snapshot
                .get("accountId")
                .and_then(Value::as_str)
                .and_then(history_account);
            for period in periods_of(agent, snapshot) {
                if period["readingPending"] == true {
                    continue;
                }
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
                    last_seen_at: fetched_at,
                    used_percent,
                    remaining_amount,
                    resets_at: period.get("resetsAt").and_then(Value::as_i64),
                    pace_scope: quota_snapshot_pace_scope(snapshot),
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
                .min_by_key(|(_, points)| points.last().map_or(i64::MIN, |item| item.last_seen_at))
                .map(|(oldest_key, _)| oldest_key.clone());
            if let Some(oldest_key) = oldest {
                self.series.remove(&oldest_key);
            }
        }
        let points = self.series.entry(key.clone()).or_default();
        let mut again = false;
        if let Some(last) = points.last_mut() {
            if point.fetched_at <= last.last_seen_at {
                return;
            }
            let same_scope =
                compatible_pace_scopes(last.pace_scope.as_deref(), point.pace_scope.as_deref());
            let same_value = same_scope
                && last.used_percent == point.used_percent
                && last.remaining_amount == point.remaining_amount;
            if same_value && same_reset_window(last.resets_at, point.resets_at) {
                last.last_seen_at = point.fetched_at;
                if last.pace_scope.is_none() {
                    last.pace_scope.clone_from(&point.pace_scope);
                }
                again = true;
            } else if same_scope && last.is_unused() && point.is_unused() {
                // A period that nobody began moves its reset along.
                let scope = point.pace_scope.clone().or_else(|| last.pace_scope.clone());
                *last = point.clone();
                last.pace_scope = scope;
                again = true;
            } else if !did_reset_between(last, &point)
                && last.fetched_at.saturating_add(MIN_PACE_GAP_MS) > point.fetched_at
            {
                // Rapid refreshes must not fill the record.
                return;
            }
        }
        if !again {
            points.push(point);
            let surplus = points.len().saturating_sub(MAX_PACE_POINTS_PER_PERIOD);
            points.drain(..surplus);
        }
        let Some(stored) = points.last() else {
            return;
        };
        let reading = QuotaPeriodReading {
            agent: key.agent,
            account_key: key.account.unwrap_or_else(|| "default".to_string()),
            period_label: key.label,
            used_percent: stored.used_percent,
            remaining_amount: stored.remaining_amount,
            resets_at: stored.resets_at,
            pace_scope: stored.pace_scope.clone(),
            read_at: stored.fetched_at,
            last_read_at: stored.last_seen_at,
        };
        self.unsaved.push(if again {
            QuotaReadingChange::Again(reading)
        } else {
            QuotaReadingChange::New(reading)
        });
        let surplus = self.unsaved.len().saturating_sub(MAX_UNSAVED_READINGS);
        self.unsaved.drain(..surplus);
    }

    fn points(&self, agent: &str, account: Option<&str>, label: &str) -> &[QuotaPacePoint] {
        let key = QuotaPaceKey {
            agent: agent.to_string(),
            account: account.map(str::to_owned),
            label: label.to_string(),
        };
        self.series.get(&key).map_or(&[], Vec::as_slice)
    }

    /// The rate up to the current reading, including calibrated prior periods.
    fn burn_rate(
        &self,
        agent: &str,
        account: Option<&str>,
        label: &str,
        current: &QuotaPacePoint,
    ) -> Option<BurnRate> {
        // A quota that comes back bit by bit has no finished periods to learn
        // from.
        let tuning = if rolling_agy_window(agent, label, current.resets_at).is_some() {
            EstimateTuning::default()
        } else {
            self.calibration.tuning(agent, label)
        };
        let points = self.points(agent, account, label);
        estimate_burn_rate(points, agent, label, current, tuning)
    }
}

fn burn_rate_of(
    points: &[QuotaPacePoint],
    agent: &str,
    label: &str,
    current: &QuotaPacePoint,
    tuning: EstimateTuning,
) -> Option<BurnRate> {
    let now = current.fetched_at;
    let rolling = rolling_agy_window(agent, label, current.resets_at);
    let half_life = rolling.map_or_else(
        || {
            tuning
                .half_life_divisor
                .zip(period_length(label))
                .map_or_else(|| half_life_ms(label), |(by, length)| length as f64 / by)
        },
        |window| (window / 7) as f64,
    );
    // The weight of all time from an age up to now.
    let weight_since = |at: i64| 1.0 - 0.5_f64.powf((now - at) as f64 / half_life);
    let mut later = current;
    let mut scope = current.pace_scope.as_deref();
    let (mut later_at, mut later_level) = (now, current.level()?);
    let (mut used, mut weight) = (0.0, 0.0);
    let (mut intervals, mut saw_recovery) = (0, false);
    for point in points.iter().rev() {
        if point.fetched_at >= now {
            continue;
        }
        let level = point.level()?;
        if rolling.is_some() {
            // Do not treat gradual replenishment as a new period. Avoid
            // extrapolating across old, unconfirmed weekly jumps.
            if point.resets_at.is_some()
                || (label == AGY_WEEKLY_LABEL && (later_level - level).abs() >= AGY_JUMP)
            {
                break;
            }
            intervals += 1;
            saw_recovery |= level > later_level;
        } else if did_reset_between(point, later) || !extend_pace_scope(&mut scope, point) {
            break;
        }
        for at in [point.last_seen_at.min(now), point.fetched_at] {
            let elapsed = later_at - at;
            if elapsed > 0 {
                let share = weight_since(at) - weight_since(later_at);
                used += (later_level - level) / elapsed as f64 * share;
                weight += share;
            }
            (later_at, later_level) = (at, level);
        }
        later = point;
    }
    let span_ms = now - later_at;
    if rolling.is_some() && (intervals < 2 || span_ms < MIN_ROLLING_PACE_MS || !saw_recovery) {
        return None;
    }
    (span_ms >= MIN_PACE_GAP_MS && weight > 0.0).then(|| BurnRate {
        per_ms: (used / weight).max(0.0),
        span_ms,
        min_span_ms: tuning.min_span_ms,
        previous_periods: 0,
        corroborated: true,
        identified: true,
    })
}

fn same_reset_window(left: Option<i64>, right: Option<i64>) -> bool {
    match (left, right) {
        (Some(a), Some(b)) => a.abs_diff(b) <= RESET_WINDOW_TOLERANCE_MS as u64,
        (None, None) => true,
        _ => false,
    }
}

fn compatible_pace_scopes(left: Option<&str>, right: Option<&str>) -> bool {
    !matches!((left, right), (Some(a), Some(b)) if a != b)
}

/// Keep the known identity while traversing otherwise compatible unknowns.
fn extend_pace_scope<'a>(scope: &mut Option<&'a str>, point: &'a QuotaPacePoint) -> bool {
    let observed = point.pace_scope.as_deref();
    if !compatible_pace_scopes(*scope, observed) {
        return false;
    }
    *scope = (*scope).or(observed);
    true
}

fn did_reset_between(previous: &QuotaPacePoint, current: &QuotaPacePoint) -> bool {
    if !compatible_pace_scopes(
        previous.pace_scope.as_deref(),
        current.pace_scope.as_deref(),
    ) || !same_reset_window(previous.resets_at, current.resets_at)
    {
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
    pace_scope: Option<&str>,
    history: &QuotaPaceHistory,
) {
    let Some(periods) = row.get_mut("periods").and_then(Value::as_array_mut) else {
        return;
    };
    let has_blocking = periods
        .iter()
        .any(|period| PeriodScope::from_value(period.get("scope")) == PeriodScope::Blocking);
    let mut soonest: Option<(i64, i64, String, String, Option<u64>)> = None;
    let mut has_insufficient = false;
    let mut any_summary_period = false;
    for period in periods.iter_mut() {
        let label = period
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("Quota")
            .to_string();
        let scope = PeriodScope::from_value(period.get("scope"));
        let pace = pace_for_period_scoped(
            agent, account, &label, fetched_at, period, pace_scope, history,
        );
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
                    .is_none_or(|(kept_at, _, _, _, _)| at < *kept_at);
                if replace {
                    soonest = Some((
                        at,
                        remaining_ms,
                        label,
                        limited_by.to_string(),
                        pace["previousPeriodCount"].as_u64(),
                    ));
                }
            } else {
                has_insufficient = true;
            }
        }
        period["pace"] = pace;
    }
    if let Some((at, remaining_ms, label, limited_by, previous_periods)) = soonest {
        row["soonestRunsOutAt"] = json!(at);
        row["estimatedRemainingMs"] = json!(remaining_ms);
        row["soonestPeriod"] = json!(label);
        row["soonestLimitedBy"] = json!(limited_by);
        row["paceIsEstimate"] = json!(true);
        if let Some(count) = previous_periods {
            row["paceBasis"] = json!("previousPeriods");
            row["previousPeriodCount"] = json!(count);
        }
        if has_insufficient {
            row["hasInsufficientPeriods"] = json!(true);
        }
    } else if any_summary_period {
        row["pace"] = json!("insufficient");
        row["paceReason"] = json!(INSUFFICIENT_PACE);
    }
}

fn quota_snapshot_pace_scope(snapshot: &Value) -> Option<String> {
    snapshot["paceScope"].as_str().map(str::to_owned)
}

#[cfg(test)]
fn pace_for_period(
    agent: &str,
    account: Option<&str>,
    label: &str,
    fetched_at: Option<i64>,
    period: &Value,
    history: &QuotaPaceHistory,
) -> Value {
    pace_for_period_scoped(agent, account, label, fetched_at, period, None, history)
}

fn pace_for_period_scoped(
    agent: &str,
    account: Option<&str>,
    label: &str,
    fetched_at: Option<i64>,
    period: &Value,
    pace_scope: Option<&str>,
    history: &QuotaPaceHistory,
) -> Value {
    let rolling = period["rolling"] == true;
    let insufficient = || {
        json!({ "status": "insufficient", "reason": if rolling {
        "Not enough readings to estimate use and replenishment of this rolling quota."
    } else {
        INSUFFICIENT_PACE
    } })
    };
    if period["readingPending"] == true {
        return json!({"status":"insufficient","reason":"Waiting for another reading to confirm this quota change."});
    }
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

    let current = QuotaPacePoint {
        fetched_at,
        last_seen_at: fetched_at,
        used_percent: used,
        remaining_amount,
        resets_at,
        pace_scope: pace_scope.map(str::to_owned),
    };
    let Some(rate) = history.burn_rate(agent, account, label, &current) else {
        return insufficient();
    };
    // Uncalibrated, the lead reads a pace from any two readings, as before.
    if !rate.usable_at(MIN_PACE_GAP_MS) {
        return insufficient();
    }
    let remaining = match (used, remaining_amount) {
        (Some(used), _) => (100.0 - used).max(0.0),
        (None, Some(left)) => left.max(0.0),
        (None, None) => return insufficient(),
    };
    if rate.per_ms <= 0.0 {
        return match resets_at {
            Some(reset) if reset > fetched_at => {
                estimated_pace("estimated", fetched_at, reset, resets_at, "reset", None)
            }
            _ => insufficient(),
        };
    }

    let raw_ms = remaining / rate.per_ms;
    if !raw_ms.is_finite() || raw_ms < 0.0 {
        return insufficient();
    }
    let pace_ms = raw_ms.round().min(MAX_ESTIMATE_MS as f64) as i64;
    let pace_at = fetched_at.saturating_add(pace_ms);
    let mut pace = match resets_at {
        Some(reset) if reset <= fetched_at => insufficient(),
        Some(reset) if reset < pace_at => estimated_pace(
            "estimated",
            fetched_at,
            reset,
            resets_at,
            "reset",
            Some(pace_at),
        ),
        _ => estimated_pace(
            "estimated",
            fetched_at,
            pace_at,
            resets_at,
            if rolling { "netRollingPace" } else { "pace" },
            Some(pace_at),
        ),
    };
    if pace["status"] == "estimated" {
        rate.describe(&mut pace);
    }
    pace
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
        // The reading from before the reset stays, but counts no longer.
        assert_eq!(history.series[&key].len(), 2);
    }

    #[test]
    fn stored_readings_go_on_after_a_restart_and_unchanged_ones_add_nothing() {
        let now = 1_000_000_000_000_i64;
        let reset = now + 100 * HOUR_MS;
        let at = |hours: i64, used: f64| {
            snapshot_with_windows(
                now + hours * HOUR_MS,
                json!([{"label": "Weekly", "usedPercent": used, "resetsAt": reset}]),
            )
        };
        let mut first = QuotaPaceHistory::default();
        first.record_payload(&at(0, 10.0));
        first.record_payload(&at(1, 10.0));
        first.record_payload(&at(2, 12.0));
        let saved = first.take_unsaved();
        assert!(first.take_unsaved().is_empty());
        let (new, again): (Vec<_>, Vec<_>) = saved
            .iter()
            .partition(|change| matches!(change, QuotaReadingChange::New(_)));
        assert_eq!((new.len(), again.len()), (2, 1));

        let point = |used: f64, read_at: i64, last_read_at: i64| QuotaPeriodReading {
            agent: "codex".into(),
            account_key: "default".into(),
            period_label: "Weekly".into(),
            used_percent: Some(used),
            remaining_amount: None,
            resets_at: Some(reset),
            pace_scope: None,
            read_at,
            last_read_at,
        };
        let mut second = QuotaPaceHistory::default();
        second.load(vec![
            point(10.0, now, now + HOUR_MS),
            point(12.0, now + 2 * HOUR_MS, now + 2 * HOUR_MS),
        ]);
        assert_eq!(second.series, first.series);
        assert!(second.take_unsaved().is_empty());
    }

    #[test]
    fn a_private_account_is_neither_shown_nor_mixed_with_the_default_one() {
        let mut history = QuotaPaceHistory::default();
        for (account, used) in [("default", 10.0), ("ada@example.com", 80.0)] {
            history.record_payload(&json!({"snapshots": [{
                "provider": "claude",
                "accountId": account,
                "status": "ok",
                "updatedAt": 1_000_000,
                "windows": [{"label": "Weekly", "usedPercent": used, "resetsAt": 9_000_000}],
            }]}));
        }
        let used = |account| history.points("claude", account, "Weekly")[0].used_percent;
        assert_eq!(used(None), Some(10.0));
        assert_eq!(used(Some(UNNAMED_ACCOUNT)), Some(80.0));
        assert!(!format!("{:?}", history.take_unsaved()).contains("ada"));
    }

    #[test]
    fn an_unused_period_that_moves_its_reset_stays_one_reading() {
        let now = 1_000_000_000_000_i64;
        let mut history = QuotaPaceHistory::default();
        for hour in 0..3 {
            let at = now + hour * HOUR_MS;
            history.record_payload(&snapshot_with_windows(
                at,
                json!([{"label": "5 Hour", "usedPercent": 0.0, "resetsAt": at + SESSION_MS}]),
            ));
        }
        let points = history.points("codex", None, "5 Hour");
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].fetched_at, now + 2 * HOUR_MS);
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
        assert_eq!(
            exhausted_row["periods"][0]["pace"]["runsOutBeforeReset"],
            true
        );
    }

    #[test]
    fn unknown_scope_refreshes_keep_the_current_pace_and_known_scope() {
        let start = 1_000_000_000_000_i64;
        let reset = start + SESSION_MS;
        let record = |history: &mut QuotaPaceHistory, minutes, used, scope: Option<&str>| {
            history.record_payload(&json!({"snapshots":[{"provider":"codex",
                "accountId":"default", "status":"ok", "updatedAt":start + minutes * MIN_PACE_GAP_MS,
                "paceScope":scope,
                "windows":[{"label":"Session", "usedPercent":used, "resetsAt":reset}]
            }]}));
        };
        let mut history = QuotaPaceHistory::default();
        record(&mut history, 0, 10.0, None);
        record(&mut history, 20, 10.0, Some("plan-a"));
        record(&mut history, 30, 10.0, None);
        record(&mut history, 40, 20.0, None);
        let points = history.points("codex", None, "Session");
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].last_seen_at, start + 30 * MIN_PACE_GAP_MS);
        assert_eq!(points[0].pace_scope.as_deref(), Some("plan-a"));
        let known = QuotaPacePoint {
            fetched_at: start + 50 * MIN_PACE_GAP_MS,
            used_percent: Some(30.0),
            pace_scope: Some("plan-a".to_owned()),
            ..points[1].clone()
        };
        assert!(!did_reset_between(&points[1], &known));
        let rate = burn_rate_of(
            points,
            "codex",
            "Session",
            &known,
            EstimateTuning::default(),
        )
        .unwrap();
        assert_eq!(rate.span_ms, 50 * MIN_PACE_GAP_MS);
        let changed = QuotaPacePoint {
            pace_scope: Some("plan-b".to_owned()),
            ..known
        };
        assert!(did_reset_between(&points[0], &changed));
        let changed_rate = burn_rate_of(
            points,
            "codex",
            "Session",
            &changed,
            EstimateTuning::default(),
        )
        .unwrap();
        assert_eq!(changed_rate.span_ms, 10 * MIN_PACE_GAP_MS);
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
        // 30% in the second hour after 10% in the first: 2 hours at the latest
        // rate, 3 hours at the plain average. Recent use counts more.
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
        let left = row["estimatedRemainingMs"].as_i64().unwrap();
        assert!((2 * hour + 1..5 * hour / 2).contains(&left), "{left}");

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

#[cfg(test)]
mod rolling_quota_tests {
    use super::*;

    const START: i64 = 1_000_000_000_000;

    fn agy(at: i64, weekly: f64, gemini: f64) -> Value {
        json!({"snapshots": [{
            "provider": "agy", "accountId": "default", "status": "ok", "updatedAt": at,
            "buckets": [
                {"name": AGY_WEEKLY_LABEL, "usedPercent": weekly},
                {"name": "Gemini Models - 5 Hour", "usedPercent": gemini},
            ]
        }]})
    }

    #[test]
    fn only_untimed_claude_gpt_weekly_jumps_need_distinct_confirmation() {
        let mut history = QuotaPaceHistory::default();
        let readings = [
            (0, 50.0, 50.0, false),
            (1, 9.0, 50.0, true),
            (1, 9.0, 50.0, true),
            (2, 97.0, 50.0, true),
            (3, 96.0, 96.0, false),
            (4, 90.0, 90.0, false),
            (5, 94.0, 94.0, false),
            (6, 50.0, 94.0, true),
        ];
        for (minute, used, accepted, held) in readings {
            let mut payload = agy(START + minute * MIN_PACE_GAP_MS, used, used);
            history.stabilize_payload(&mut payload);
            let buckets = &payload["snapshots"][0]["buckets"];
            assert_eq!(buckets[0]["usedPercent"], accepted);
            assert_eq!(buckets[0]["readingPending"] == true, held);
            assert_eq!(buckets[1]["usedPercent"], used);
            history.record_payload(&payload);
        }
        let retained: Vec<_> = history
            .points("agy", None, AGY_WEEKLY_LABEL)
            .iter()
            .filter_map(|p| p.used_percent)
            .collect();
        assert_eq!(retained, [50.0, 96.0, 90.0, 94.0]);
    }

    #[test]
    fn rolling_pace_uses_negative_intervals_and_marks_insufficient_history() {
        let label = "Gemini Models - 5 Hour";
        let mut history = QuotaPaceHistory::default();
        for (i, used) in [11.03, 10.3, 10.11, 9.42, 8.68, 8.37, 8.16]
            .into_iter()
            .enumerate()
        {
            history.record_payload(&agy(START + i as i64 * 15 * MIN_PACE_GAP_MS, 50.0, used));
        }
        let now = START + 7 * 15 * MIN_PACE_GAP_MS;
        let read = |used| json!({"rolling": true, "usedPercent": used});
        assert_eq!(
            pace_for_period("agy", None, label, Some(now), &read(0.0), &history)["status"],
            "insufficient"
        );
        let estimated = pace_for_period("agy", None, label, Some(now), &read(14.0), &history);
        assert_eq!(estimated["limitedBy"], "netRollingPace");
        assert!(estimated["estimatedRemainingMs"].as_i64().unwrap() > HOUR_MS);
        assert_eq!(
            pace_for_period(
                "agy",
                None,
                label,
                Some(now),
                &read(14.0),
                &QuotaPaceHistory::default()
            )["status"],
            "insufficient"
        );
    }
}
