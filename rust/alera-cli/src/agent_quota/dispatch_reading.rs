// Quota figures a lead can use when assigning work.
//
// The numbers come from the snapshot `fetch_agent_quotas` already returns.
// This file only drops secrets and decides whether an Agent is out of
// quota. `QuotaVerdict::Exhausted` is the only result that means the quota
// is used up. `Unknown` is not exhaustion: a later automatic switch must
// leave the lead on the current Agent.
use alera_core::agent_descriptor::AGENT_DESCRIPTORS;

const CACHE_TTL_MS: u64 = 15 * 60 * 1000;
const NO_QUOTA: &str = "This agent does not report a quota.";
const TURNED_OFF: &str = "Quota lookup is turned off for this agent.";
const NOT_READ: &str = "Quota has not been read yet.";
const MISSING: &str = "This agent was not in the quota reading.";
const NO_FIGURES: &str = "The reading had no quota figures.";
const STALE: &str = "The latest lookup failed. These figures are the previous reading.";
const UNREADABLE: &str = "Quota could not be read.";
const EXTRA_REMAINS: &str =
    "Plan quota is exhausted, but paid extra usage or credit balance remains.";
const EXTRA_UNKNOWN: &str = "Plan quota is exhausted, and extra usage balance is unknown.";
const EXTRA_ONLY: &str = "Only paid extra usage or credit balance was reported.";
const MODEL_ONLY_EXHAUSTED: &str =
    "All reported model-specific quotas are exhausted; no whole-agent quota was reported.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PeriodSource {
    Window,
    Bucket,
    Amount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PeriodScope {
    /// Whole-Agent limit; exhausting any blocking period exhausts the row.
    Blocking,
    /// Model, model-group, or routing-pool limit.
    Model,
    /// Paid overage or credit balance. Remaining 0 does not block plan quota;
    /// remaining balance after plan exhaustion is reported as unknown.
    Extra,
}

impl PeriodScope {
    fn as_str(self) -> &'static str {
        match self {
            Self::Blocking => "blocking",
            Self::Model => "model",
            Self::Extra => "extra",
        }
    }

    fn from_value(value: Option<&Value>) -> Self {
        match value.and_then(Value::as_str) {
            Some("model") => Self::Model,
            Some("extra") => Self::Extra,
            _ => Self::Blocking,
        }
    }
}

fn classify_period(agent: &str, source: PeriodSource, label: &str) -> PeriodScope {
    match source {
        PeriodSource::Amount => PeriodScope::Extra,
        PeriodSource::Bucket => PeriodScope::Model,
        PeriodSource::Window => {
            if agent == "cursor" && matches!(label, "Auto" | "API") {
                PeriodScope::Model
            } else {
                PeriodScope::Blocking
            }
        }
    }
}
/// Agents whose quota the existing snapshot can read. The others can still be
/// given work, and the tool says why they have no figure.
const REPORTS_QUOTA: [&str; 8] = [
    "claude", "codex", "cursor", "agy", "grok", "devin", "opencode", "vibe",
];

/// Earlier readings live in `QuotaPaceHistory` and never leave the Host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuotaReading {
    /// No snapshot has been fetched in this Host process.
    Unread,
    Current {
        from_cache: bool,
    },
    /// The last successful snapshot, after a newer lookup failed.
    Stale,
}

/// Whether one dispatchable Agent is out of quota.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum QuotaVerdict {
    /// Every reported period is fully used.
    Exhausted { resets_at: Option<i64> },
    /// At least one reported period still has room.
    Available {
        lowest_remaining_percent: Option<f64>,
    },
    /// Not enough to decide. This is not exhaustion.
    Unknown { reason: String },
}

impl QuotaVerdict {
    #[cfg(test)]
    pub(crate) fn is_exhausted(&self) -> bool {
        matches!(self, Self::Exhausted { .. })
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Exhausted { .. } => "exhausted",
            Self::Available { .. } => "available",
            Self::Unknown { .. } => "unknown",
        }
    }
}

/// One Agent, across every account row in a projected reading.
///
/// Exhausted only when every row is exhausted. One available account means
/// the Agent can still take work. Any unknown row blocks exhaustion.
pub(crate) fn agent_quota_verdict(view: &Value, agent: &str) -> QuotaVerdict {
    let Some(rows) = view.get("agents").and_then(Value::as_array) else {
        return QuotaVerdict::Unknown {
            reason: NOT_READ.to_string(),
        };
    };
    let rows: Vec<&Value> = rows
        .iter()
        .filter(|row| row.get("agent").and_then(Value::as_str) == Some(agent))
        .collect();
    if rows.is_empty() {
        return QuotaVerdict::Unknown {
            reason: NO_QUOTA.to_string(),
        };
    }
    let mut resets_at: Option<i64> = None;
    let mut lowest: Option<f64> = None;
    let mut saw_available = false;
    for row in rows {
        match row_verdict(row) {
            QuotaVerdict::Unknown { reason } => return QuotaVerdict::Unknown { reason },
            QuotaVerdict::Available {
                lowest_remaining_percent,
            } => {
                saw_available = true;
                if let Some(percent) = lowest_remaining_percent {
                    lowest = Some(lowest.map_or(percent, |kept| kept.min(percent)));
                }
            }
            QuotaVerdict::Exhausted { resets_at: reset } => {
                resets_at = earliest(resets_at, reset);
            }
        }
    }
    if saw_available {
        QuotaVerdict::Available {
            lowest_remaining_percent: lowest,
        }
    } else {
        QuotaVerdict::Exhausted { resets_at }
    }
}

pub(crate) fn project_dispatch_quotas(
    payload: &Value,
    enabled_providers: &[String],
    reading: QuotaReading,
    earlier: &QuotaPaceHistory,
) -> Value {
    let enabled = enabled_ids(enabled_providers);
    let grouped = group_snapshots(payload);
    let mut agents = Vec::new();
    for descriptor in AGENT_DESCRIPTORS {
        let agent = descriptor.id;
        if !REPORTS_QUOTA.contains(&agent) {
            agents.push(unavailable(agent, NO_QUOTA, None));
            continue;
        }
        if !enabled.contains(agent) {
            agents.push(unavailable(agent, TURNED_OFF, None));
            continue;
        }
        let Some(snapshots) = grouped.get(agent) else {
            let reason = if reading == QuotaReading::Unread {
                NOT_READ
            } else {
                MISSING
            };
            agents.push(unavailable(agent, reason, None));
            continue;
        };
        let several = snapshots.len() > 1;
        for (index, snapshot) in snapshots.iter().enumerate() {
            agents.push(project_snapshot(
                agent,
                snapshot,
                reading,
                several,
                index + 1,
                earlier,
            ));
        }
    }
    json!({
        "readOnly": true,
        "fromCache": matches!(reading, QuotaReading::Current { from_cache: true } | QuotaReading::Stale),
        "stale": reading == QuotaReading::Stale,
        "cacheTtlMs": CACHE_TTL_MS,
        "agents": agents,
    })
}

fn project_snapshot(
    agent: &str,
    snapshot: &Value,
    reading: QuotaReading,
    several: bool,
    index: usize,
    earlier: &QuotaPaceHistory,
) -> Value {
    let mut row = json!({ "agent": agent });
    if several {
        row["accountIndex"] = json!(index);
    }
    if let Some(label) = snapshot
        .get("accountId")
        .and_then(Value::as_str)
        .and_then(public_account)
    {
        row["account"] = json!(label);
    }
    if let Some(fetched_at) = snapshot.get("updatedAt").and_then(Value::as_i64) {
        row["fetchedAt"] = json!(fetched_at);
    }
    let status = snapshot
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("unavailable");
    let quality = snapshot.get("dataQuality").and_then(Value::as_str);
    if status != "ok" || quality == Some("identity-unverified") {
        row["status"] = json!("unavailable");
        row["reason"] = json!(reason_from(snapshot));
        row["verdict"] = json!("unknown");
        return row;
    }
    let periods = periods_of(agent, snapshot);
    let estimated = quality == Some("estimated");
    let stale = reading == QuotaReading::Stale;
    if stale {
        row["status"] = json!("stale");
        row["reason"] = json!(STALE);
    } else {
        row["status"] = json!("ok");
    }
    if estimated {
        row["estimated"] = json!(true);
        if !stale {
            row["reason"] = json!("The reading is an estimate.");
        }
    }
    if periods.is_empty() {
        row["reason"] = json!(NO_FIGURES);
        row["verdict"] = json!("unknown");
        return row;
    }
    row["periods"] = json!(periods);
    if let Some(credits) = reset_credits(snapshot) {
        row["resetCredits"] = credits;
    }
    let verdict = if stale || estimated {
        QuotaVerdict::Unknown {
            reason: row["reason"].as_str().unwrap_or(UNREADABLE).to_string(),
        }
    } else {
        row_verdict(&row)
    };
    write_verdict(&mut row, &verdict);
    if matches!(reading, QuotaReading::Current { .. }) && !estimated {
        let account = snapshot
            .get("accountId")
            .and_then(Value::as_str)
            .and_then(history_account);
        let fetched_at = row.get("fetchedAt").and_then(Value::as_i64);
        let pace_scope = quota_snapshot_pace_scope(snapshot);
        attach_pace(
            &mut row,
            agent,
            account.as_deref(),
            fetched_at,
            pace_scope.as_deref(),
            earlier,
        );
        // The readings of several accounts without a name cannot be told apart.
        if !several || account.as_deref() != Some(UNNAMED_ACCOUNT) {
            attach_plan(
                &mut row,
                agent,
                account.as_deref(),
                fetched_at,
                pace_scope.as_deref(),
                earlier,
            );
        }
    }
    row
}

fn write_verdict(row: &mut Value, verdict: &QuotaVerdict) {
    row["verdict"] = json!(verdict.label());
    match verdict {
        QuotaVerdict::Exhausted { resets_at } => {
            if let Some(resets_at) = resets_at {
                row["resetsAt"] = json!(resets_at);
            }
        }
        QuotaVerdict::Available {
            lowest_remaining_percent,
        } => {
            if let Some(percent) = lowest_remaining_percent {
                row["remainingPercent"] = json!(percent);
            }
        }
        QuotaVerdict::Unknown { reason } => {
            if row.get("reason").and_then(Value::as_str).is_none() {
                row["reason"] = json!(reason);
            }
        }
    }
}

pub(crate) fn row_verdict(row: &Value) -> QuotaVerdict {
    if row.get("estimated") == Some(&json!(true))
        || row.get("status").and_then(Value::as_str) != Some("ok")
    {
        return QuotaVerdict::Unknown {
            reason: row
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or(UNREADABLE)
                .to_string(),
        };
    }
    let Some(periods) = row.get("periods").and_then(Value::as_array) else {
        return QuotaVerdict::Unknown {
            reason: NO_FIGURES.to_string(),
        };
    };
    let mut blocking_counted = 0;
    let mut blocking_exhausted = 0;
    let mut blocking_resets_at = None;
    let mut blocking_lowest = None;
    let mut model_counted = 0;
    let mut model_exhausted = 0;
    let mut model_lowest_available = None;
    let mut extra_count = 0;
    let mut extra_has_remaining = false;
    let mut extra_has_unknown_balance = false;

    for period in periods {
        match PeriodScope::from_value(period.get("scope")) {
            PeriodScope::Blocking => {
                let Some(full) = period_exhausted(period) else {
                    continue;
                };
                blocking_counted += 1;
                if let Some(percent) = finite(period.get("remainingPercent")) {
                    blocking_lowest =
                        Some(blocking_lowest.map_or(percent, |kept: f64| kept.min(percent)));
                }
                if full {
                    blocking_exhausted += 1;
                    // All exhausted blocking windows must reset before the row is usable again.
                    blocking_resets_at = latest(
                        blocking_resets_at,
                        period.get("resetsAt").and_then(Value::as_i64),
                    );
                }
            }
            PeriodScope::Model => {
                let Some(full) = period_exhausted(period) else {
                    continue;
                };
                model_counted += 1;
                if full {
                    model_exhausted += 1;
                } else if let Some(percent) = finite(period.get("remainingPercent")) {
                    model_lowest_available =
                        Some(model_lowest_available.map_or(percent, |kept: f64| kept.min(percent)));
                }
            }
            PeriodScope::Extra => {
                extra_count += 1;
                if period.get("balanceUnknown") == Some(&json!(true)) {
                    extra_has_unknown_balance = true;
                } else if let Some(full) = period_exhausted(period) {
                    if !full {
                        extra_has_remaining = true;
                    }
                } else {
                    extra_has_unknown_balance = true;
                }
            }
        }
    }

    if blocking_counted > 0 {
        if blocking_exhausted > 0 {
            if extra_has_remaining {
                QuotaVerdict::Unknown {
                    reason: EXTRA_REMAINS.to_string(),
                }
            } else if extra_has_unknown_balance {
                QuotaVerdict::Unknown {
                    reason: EXTRA_UNKNOWN.to_string(),
                }
            } else {
                QuotaVerdict::Exhausted {
                    resets_at: blocking_resets_at,
                }
            }
        } else {
            QuotaVerdict::Available {
                lowest_remaining_percent: blocking_lowest,
            }
        }
    } else if model_counted > 0 {
        if model_exhausted < model_counted {
            QuotaVerdict::Available {
                lowest_remaining_percent: model_lowest_available,
            }
        } else {
            QuotaVerdict::Unknown {
                reason: MODEL_ONLY_EXHAUSTED.to_string(),
            }
        }
    } else if extra_count > 0 {
        QuotaVerdict::Unknown {
            reason: EXTRA_ONLY.to_string(),
        }
    } else {
        QuotaVerdict::Unknown {
            reason: NO_FIGURES.to_string(),
        }
    }
}

/// `None` when the period has no usable number.
fn period_exhausted(period: &Value) -> Option<bool> {
    let remaining_percent = finite(period.get("remainingPercent"));
    let remaining_amount = finite(period.get("remainingAmount"));
    let used = finite(period.get("usedPercent"));
    if remaining_percent.is_none() && remaining_amount.is_none() && used.is_none() {
        return None;
    }
    let room = remaining_percent.is_some_and(|percent| percent > 0.0)
        || remaining_amount.is_some_and(|amount| amount > 0.0);
    let full = remaining_percent.is_some_and(|percent| percent <= 0.0)
        || used.is_some_and(|percent| percent >= 100.0)
        || (remaining_percent.is_none() && remaining_amount.is_some_and(|amount| amount <= 0.0));
    Some(!room && full)
}

fn periods_of(agent: &str, snapshot: &Value) -> Vec<Value> {
    let mut periods = Vec::new();
    for (key, source) in [
        ("windows", PeriodSource::Window),
        ("buckets", PeriodSource::Bucket),
    ] {
        let Some(items) = snapshot.get(key).and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            if let Some(period) = percent_period(agent, source, item) {
                periods.push(period);
            }
        }
    }
    if let Some(items) = snapshot.get("amounts").and_then(Value::as_array) {
        for item in items {
            if let Some(period) = amount_period(agent, item) {
                periods.push(period);
            }
        }
    }
    periods
}

fn percent_period(agent: &str, source: PeriodSource, item: &Value) -> Option<Value> {
    let used = finite(item.get("usedPercent"))?;
    let label = period_label(item);
    let scope = classify_period(agent, source, &label);
    let mut period = json!({
        "label": label,
        "scope": scope.as_str(),
        "usedPercent": used,
        "remainingPercent": (100.0 - used).clamp(0.0, 100.0),
    });
    if let Some(full) = period_exhausted(&period) {
        period["exhausted"] = json!(full);
    }
    copy_reset(&mut period, item);
    if rolling_agy_window(agent, &label, period["resetsAt"].as_i64()).is_some() {
        period["rolling"] = json!(true);
    }
    if item["readingPending"] == true {
        period["readingPending"] = json!(true);
    }
    Some(period)
}

fn amount_period(agent: &str, item: &Value) -> Option<Value> {
    let label = period_label(item);
    let scope = classify_period(agent, PeriodSource::Amount, &label);
    let remaining = finite(item.get("remainingAmount"));
    let spent = finite(item.get("spentAmount"));
    let limit = finite(item.get("limitAmount"));
    if remaining.is_none() && spent.is_none() && limit.is_none() {
        return None;
    }
    let mut period = json!({
        "label": label,
        "scope": scope.as_str(),
    });
    if let Some(remaining) = remaining {
        period["remainingAmount"] = json!(remaining);
    } else {
        period["balanceUnknown"] = json!(true);
    }
    if let Some(spent) = spent {
        period["spentAmount"] = json!(spent);
    }
    if let Some(limit) = limit {
        period["limitAmount"] = json!(limit);
        if let Some(remaining) = remaining {
            if limit > 0.0 {
                let used_amount = spent.unwrap_or((limit - remaining).max(0.0));
                period["usedPercent"] = json!((used_amount / limit * 100.0).clamp(0.0, 100.0));
                period["remainingPercent"] =
                    json!((100.0 - used_amount / limit * 100.0).clamp(0.0, 100.0));
            }
        }
    }
    if let Some(full) = period_exhausted(&period) {
        period["exhausted"] = json!(full);
    }
    copy_reset(&mut period, item);
    Some(period)
}

fn copy_reset(period: &mut Value, item: &Value) {
    if let Some(resets_at) = item.get("resetsAt").and_then(Value::as_i64) {
        period["resetsAt"] = json!(resets_at);
    }
    if let Some(text) = item
        .get("resetDescription")
        .and_then(Value::as_str)
        .and_then(public_text)
    {
        period["resetDescription"] = json!(text);
    }
}

fn reset_credits(snapshot: &Value) -> Option<Value> {
    let credits = snapshot.get("rateLimitResetCredits")?;
    let available = credits.get("availableCount").and_then(Value::as_i64)?;
    let mut row = json!({ "available": available });
    if let Some(expires) = credits.get("nextExpiresAt").and_then(Value::as_i64) {
        row["nextExpiresAt"] = json!(expires);
    }
    Some(row)
}

fn period_label(item: &Value) -> String {
    item.get("label")
        .or_else(|| item.get("name"))
        .and_then(Value::as_str)
        .and_then(public_text)
        .unwrap_or_else(|| "Quota".to_string())
}

fn unavailable(agent: &str, reason: &str, fetched_at: Option<i64>) -> Value {
    let mut row = json!({
        "agent": agent,
        "status": "unavailable",
        "reason": reason,
        "verdict": "unknown",
    });
    if let Some(fetched_at) = fetched_at {
        row["fetchedAt"] = json!(fetched_at);
    }
    row
}

fn reason_from(snapshot: &Value) -> String {
    snapshot
        .get("error")
        .and_then(Value::as_str)
        .and_then(public_text)
        .unwrap_or_else(|| UNREADABLE.to_string())
}

fn group_snapshots(payload: &Value) -> std::collections::BTreeMap<String, Vec<&Value>> {
    let mut grouped = std::collections::BTreeMap::<String, Vec<&Value>>::new();
    let Some(snapshots) = payload.get("snapshots").and_then(Value::as_array) else {
        return grouped;
    };
    for snapshot in snapshots {
        let Some(provider) = snapshot.get("provider").and_then(Value::as_str) else {
            continue;
        };
        let Some(agent) = quota_agent(provider) else {
            continue;
        };
        grouped.entry(agent.to_string()).or_default().push(snapshot);
    }
    grouped
}

fn enabled_ids(providers: &[String]) -> std::collections::BTreeSet<String> {
    providers
        .iter()
        .filter_map(|provider| {
            let canonical = canonical_agent_id(provider).unwrap_or(provider.as_str());
            REPORTS_QUOTA
                .contains(&canonical)
                .then(|| canonical.to_string())
        })
        .collect()
}

/// Whether a figure can be expected for this Agent at all.
pub(crate) fn quota_can_be_read(agent: &str, enabled_providers: &[String]) -> bool {
    enabled_ids(enabled_providers).contains(agent)
}

fn public_account(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("default") {
        return None;
    }
    if raw.len() > 64
        || !raw
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return None;
    }
    Some(raw.to_string())
}

fn public_text(raw: &str) -> Option<String> {
    let text = redact_quota_text(raw.trim());
    if text.is_empty() || text.contains('\\') || text.contains('/') || text.contains('@') {
        None
    } else {
        Some(text)
    }
}

fn redact_quota_text(value: &str) -> String {
    let email = Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap();
    let bearer = Regex::new(r"(?i)bearer\s+\S+").unwrap();
    let secret = Regex::new(r"(?i)\b(?:sk-[A-Za-z0-9_-]{8,}|[A-Za-z0-9_-]{32,})\b").unwrap();
    let home = Regex::new(r"(?i)[A-Za-z]:\\Users\\[^\\\s]+|/(?:home|Users)/[^/\s]+").unwrap();
    let text = home
        .replace_all(
            &secret.replace_all(
                &bearer.replace_all(&email.replace_all(value, "[redacted]"), "Bearer [redacted]"),
                "[redacted]",
            ),
            "[redacted]",
        )
        .chars()
        .take(240)
        .collect();
    text
}

fn quota_agent(provider: &str) -> Option<&str> {
    let agent = match provider {
        "opencode-go" => "opencode",
        other => canonical_agent_id(other).unwrap_or(other),
    };
    REPORTS_QUOTA.contains(&agent).then_some(agent)
}

fn finite(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite())
}

fn earliest(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

fn latest(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

#[cfg(test)]
mod dispatch_reading_tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "environment": {"MINIMAX_API_KEY": true},
            "snapshots": [
                {
                    "provider": "codex",
                    "accountId": "default",
                    "displayName": "ada@example.com",
                    "status": "ok",
                    "updatedAt": 1_700_000_000_000_i64,
                    "windows": [{
                        "label": "5 Hour",
                        "usedPercent": 20.0,
                        "resetsAt": 1_700_000_100_000_i64
                    }],
                    "rateLimitResetCredits": {
                        "availableCount": 2,
                        "offerRevision": "secret-offer",
                        "nextExpiresAt": 1_700_000_200_000_i64
                    }
                },
                {
                    "provider": "claude",
                    "accountId": "C:\\Users\\ada\\claude",
                    "displayName": "Ada Example",
                    "status": "error",
                    "updatedAt": 1_700_000_000_100_i64,
                    "error": "Bearer sk-live-secret for ada@example.com",
                    "windows": [{"label": "Week", "usedPercent": 100.0}]
                },
                {
                    "provider": "opencode-go",
                    "accountId": "go",
                    "displayName": "go",
                    "status": "ok",
                    "updatedAt": 1_700_000_000_200_i64,
                    "windows": [{
                        "label": "Weekly",
                        "usedPercent": 100.0,
                        "resetsAt": 1_800_000_000_000_i64
                    }]
                },
                {
                    "provider": "cursor",
                    "accountId": "default",
                    "displayName": "cursor",
                    "status": "ok",
                    "updatedAt": 1_700_000_000_300_i64,
                    "dataQuality": "estimated",
                    "windows": [{"label": "Month", "usedPercent": 100.0}]
                }
            ]
        })
    }

    #[test]
    fn projection_hides_secrets_and_names_agents_without_a_quota() {
        let enabled = ["codex", "claude", "opencode", "cursor", "grok"]
            .map(str::to_string)
            .to_vec();
        let view = project_dispatch_quotas(
            &sample(),
            &enabled,
            QuotaReading::Current { from_cache: true },
            &QuotaPaceHistory::default(),
        );
        let encoded = view.to_string();
        assert!(!encoded.contains("ada@example.com"));
        assert!(!encoded.contains("sk-live-secret"));
        assert!(!encoded.contains("secret-offer"));
        assert!(!encoded.contains("Users"));
        assert!(!encoded.contains("MINIMAX_API_KEY"));
        assert!(!encoded.contains("displayName"));
        let agents = view["agents"].as_array().unwrap();
        let codex = agents.iter().find(|row| row["agent"] == "codex").unwrap();
        assert_eq!(codex["status"], "ok");
        assert_eq!(codex["periods"][0]["remainingPercent"], 80.0);
        assert_eq!(codex["periods"][0]["resetsAt"], 1_700_000_100_000_i64);
        assert_eq!(codex["fetchedAt"], 1_700_000_000_000_i64);
        assert_eq!(codex["verdict"], "available");
        assert_eq!(codex["resetCredits"]["available"], 2);
        assert!(codex.get("account").is_none());
        let claude = agents.iter().find(|row| row["agent"] == "claude").unwrap();
        assert_eq!(claude["status"], "unavailable");
        assert!(claude.get("periods").is_none());
        assert_eq!(claude["reason"], "Bearer [redacted] for [redacted]");
        let opencode = agents
            .iter()
            .find(|row| row["agent"] == "opencode")
            .unwrap();
        assert_eq!(opencode["account"], "go");
        assert_eq!(opencode["verdict"], "exhausted");
        assert_eq!(opencode["resetsAt"], 1_800_000_000_000_i64);
        let cursor = agents.iter().find(|row| row["agent"] == "cursor").unwrap();
        assert_eq!(cursor["estimated"], true);
        assert_eq!(cursor["verdict"], "unknown");
        let copilot = agents.iter().find(|row| row["agent"] == "copilot").unwrap();
        assert_eq!(copilot["reason"], NO_QUOTA);
        let grok = agents.iter().find(|row| row["agent"] == "grok").unwrap();
        assert_eq!(grok["reason"], MISSING);
        assert!(view["fromCache"].as_bool().unwrap());
    }

    #[test]
    fn turned_off_unread_and_stale_readings_do_not_invent_exhaustion() {
        let off = project_dispatch_quotas(
            &sample(),
            &[],
            QuotaReading::Unread,
            &QuotaPaceHistory::default(),
        );
        let codex = off["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(codex["reason"], TURNED_OFF);
        assert!(!agent_quota_verdict(&off, "codex").is_exhausted());

        let unread = project_dispatch_quotas(
            &json!({"snapshots": []}),
            &["codex".to_string()],
            QuotaReading::Unread,
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&unread, "codex"),
            QuotaVerdict::Unknown {
                reason: NOT_READ.to_string()
            }
        );

        let stale = project_dispatch_quotas(
            &sample(),
            &["codex".to_string()],
            QuotaReading::Stale,
            &QuotaPaceHistory::default(),
        );
        let row = stale["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(row["status"], "stale");
        assert_eq!(row["periods"][0]["remainingPercent"], 80.0);
        assert_eq!(
            agent_quota_verdict(&stale, "codex"),
            QuotaVerdict::Unknown {
                reason: STALE.to_string()
            }
        );
    }

    #[test]
    fn one_open_account_keeps_the_agent_available() {
        let view = project_dispatch_quotas(
            &json!({"snapshots": [
                {"provider": "codex", "accountId": "work", "status": "ok", "updatedAt": 10,
                    "windows": [{"label": "Week", "usedPercent": 100.0, "resetsAt": 50}]},
                {"provider": "codex", "accountId": "home", "status": "ok", "updatedAt": 11,
                    "windows": [{"label": "Week", "usedPercent": 10.0, "resetsAt": 80}]}
            ]}),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        let verdict = agent_quota_verdict(&view, "codex");
        assert_eq!(
            verdict,
            QuotaVerdict::Available {
                lowest_remaining_percent: Some(90.0)
            }
        );
        assert!(!verdict.is_exhausted());
        let rows = view["agents"].as_array().unwrap();
        assert_eq!(rows.iter().filter(|row| row["agent"] == "codex").count(), 2);
        assert!(rows
            .iter()
            .any(|row| row["account"] == "work" && row["verdict"] == "exhausted"));
    }

    #[test]
    fn any_exhausted_blocking_period_exhausts_row_with_latest_reset() {
        let view = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 10,
                "windows": [
                    {"label": "5 Hour", "usedPercent": 100.0, "resetsAt": 120},
                    {"label": "Weekly", "usedPercent": 40.0, "resetsAt": 900}
                ]
            }]}),
            &["claude".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&view, "claude"),
            QuotaVerdict::Exhausted {
                resets_at: Some(120)
            }
        );

        let both = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 10,
                "windows": [
                    {"label": "5 Hour", "usedPercent": 100.0, "resetsAt": 120},
                    {"label": "Weekly", "usedPercent": 100.0, "resetsAt": 900}
                ]
            }]}),
            &["claude".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&both, "claude"),
            QuotaVerdict::Exhausted {
                resets_at: Some(900)
            }
        );

        let multi = project_dispatch_quotas(
            &json!({"snapshots": [
                {"provider": "codex", "accountId": "work", "status": "ok", "updatedAt": 10,
                    "windows": [
                        {"label": "5 Hour", "usedPercent": 100.0, "resetsAt": 100},
                        {"label": "Weekly", "usedPercent": 100.0, "resetsAt": 500}
                    ]},
                {"provider": "codex", "accountId": "home", "status": "ok", "updatedAt": 11,
                    "windows": [{"label": "5 Hour", "usedPercent": 100.0, "resetsAt": 250}]}
            ]}),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        let rows = multi["agents"].as_array().unwrap();
        let work = rows.iter().find(|r| r["account"] == "work").unwrap();
        assert_eq!(work["resetsAt"], 500);
        // Across accounts, the earliest recovery wins.
        assert_eq!(
            agent_quota_verdict(&multi, "codex"),
            QuotaVerdict::Exhausted {
                resets_at: Some(250)
            }
        );
    }

    #[test]
    fn model_specific_exhaustion_is_visible_without_exhausting_agent() {
        let claude = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 10,
                "windows": [
                    {"label": "5 Hour", "usedPercent": 20.0, "resetsAt": 120},
                    {"label": "Weekly", "usedPercent": 30.0, "resetsAt": 900}
                ],
                "buckets": [
                    {"name": "Fable Weekly", "usedPercent": 100.0, "resetsAt": 900}
                ]
            }]}),
            &["claude".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&claude, "claude"),
            QuotaVerdict::Available {
                lowest_remaining_percent: Some(70.0)
            }
        );
        let claude_row = claude["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["agent"] == "claude")
            .unwrap();
        assert_eq!(claude_row["periods"][2]["label"], "Fable Weekly");
        assert_eq!(claude_row["periods"][2]["scope"], "model");
        assert_eq!(claude_row["periods"][2]["exhausted"], true);

        let agy_partial = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "agy",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 10,
                "buckets": [
                    {"name": "Gemini Models - 5 Hour", "usedPercent": 100.0},
                    {"name": "Claude And GPT Models - 5 Hour", "usedPercent": 20.0}
                ]
            }]}),
            &["agy".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&agy_partial, "agy"),
            QuotaVerdict::Available {
                lowest_remaining_percent: Some(80.0)
            }
        );
        let agy_row = agy_partial["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["agent"] == "agy")
            .unwrap();
        assert_eq!(agy_row["periods"][0]["scope"], "model");
        assert_eq!(agy_row["periods"][0]["exhausted"], true);

        let agy_all_model_full = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "agy",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 10,
                "buckets": [
                    {"name": "Gemini Models - 5 Hour", "usedPercent": 100.0},
                    {"name": "Claude And GPT Models - 5 Hour", "usedPercent": 100.0}
                ]
            }]}),
            &["agy".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&agy_all_model_full, "agy"),
            QuotaVerdict::Unknown {
                reason: MODEL_ONLY_EXHAUSTED.to_string()
            }
        );

        let cursor = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "cursor",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 10,
                "windows": [
                    {"label": "Included", "usedPercent": 50.0, "resetsAt": 900},
                    {"label": "Auto", "usedPercent": 100.0, "resetsAt": 900},
                    {"label": "API", "usedPercent": 20.0, "resetsAt": 900}
                ]
            }]}),
            &["cursor".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&cursor, "cursor"),
            QuotaVerdict::Available {
                lowest_remaining_percent: Some(50.0)
            }
        );
        let cursor_row = cursor["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["agent"] == "cursor")
            .unwrap();
        assert_eq!(cursor_row["periods"][1]["scope"], "model");
        assert_eq!(cursor_row["periods"][1]["exhausted"], true);
    }

    #[test]
    fn extra_usage_zero_does_not_exhaust_and_balance_after_exhaustion_is_unknown() {
        let extra_zero_plan_ok = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 5,
                "windows": [{"label": "5 Hour", "usedPercent": 20.0, "resetsAt": 90}],
                "amounts": [{"label": "Extra Usage", "remainingAmount": 0.0, "limitAmount": 20.0, "resetsAt": 90}]
            }]}),
            &["claude".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&extra_zero_plan_ok, "claude"),
            QuotaVerdict::Available {
                lowest_remaining_percent: Some(80.0)
            }
        );

        let extra_zero_plan_full = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 5,
                "windows": [{"label": "5 Hour", "usedPercent": 100.0, "resetsAt": 90}],
                "amounts": [{"label": "Extra Usage", "remainingAmount": 0.0, "limitAmount": 20.0, "resetsAt": 90}]
            }]}),
            &["claude".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&extra_zero_plan_full, "claude"),
            QuotaVerdict::Exhausted {
                resets_at: Some(90)
            }
        );

        let extra_remains_plan_full = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 5,
                "windows": [{"label": "5 Hour", "usedPercent": 100.0, "resetsAt": 90}],
                "amounts": [{"label": "Extra Usage", "remainingAmount": 5.0, "limitAmount": 20.0, "resetsAt": 90}]
            }]}),
            &["claude".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&extra_remains_plan_full, "claude"),
            QuotaVerdict::Unknown {
                reason: EXTRA_REMAINS.to_string()
            }
        );

        let extra_unknown_plan_full = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 5,
                "windows": [{"label": "5 Hour", "usedPercent": 100.0, "resetsAt": 90}],
                "amounts": [{"label": "Extra Usage", "spentAmount": 5.0, "resetsAt": 90}]
            }]}),
            &["claude".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&extra_unknown_plan_full, "claude"),
            QuotaVerdict::Unknown {
                reason: EXTRA_UNKNOWN.to_string()
            }
        );

        let extra_only = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 5,
                "amounts": [{"label": "Extra Usage", "remainingAmount": 0.0, "resetsAt": 90}]
            }]}),
            &["claude".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&extra_only, "claude"),
            QuotaVerdict::Unknown {
                reason: EXTRA_ONLY.to_string()
            }
        );

        let codex_credits = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 5,
                "windows": [{"label": "5 Hour", "usedPercent": 100.0, "resetsAt": 90}],
                "amounts": [{"label": "Credits balance", "remainingAmount": 12.5}]
            }]}),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        assert_eq!(
            agent_quota_verdict(&codex_credits, "codex"),
            QuotaVerdict::Unknown {
                reason: EXTRA_REMAINS.to_string()
            }
        );
    }

    #[test]
    fn pace_names_the_soonest_period_and_a_missing_history() {
        let now = 1_000_000_000_000_i64;
        let hour = 3_600_000_i64;
        let mut earlier = QuotaPaceHistory::default();
        earlier.record_payload(&json!({ "snapshots": [{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": now - hour,
            "windows": [
                {"label": "Session", "usedPercent": 10.0, "resetsAt": now + 10 * hour},
                {"label": "Week", "usedPercent": 9.0, "resetsAt": now + 2 * hour}
            ]
        }]}));
        let view = project_dispatch_quotas(
            &json!({ "snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now,
                "windows": [
                    {"label": "Session", "usedPercent": 50.0, "resetsAt": now + 10 * hour},
                    {"label": "Week", "usedPercent": 10.0, "resetsAt": now + 2 * hour}
                ]
            }]}),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &earlier,
        );
        let row = view["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(row["periods"][0]["pace"]["limitedBy"], "pace");
        assert_eq!(row["periods"][0]["pace"]["estimate"], true);
        assert_eq!(
            row["periods"][0]["pace"]["runsOutAt"],
            now + hour + hour / 4
        );
        assert_eq!(row["periods"][1]["pace"]["limitedBy"], "reset");
        assert_eq!(row["periods"][1]["pace"]["runsOutAt"], now + 2 * hour);
        assert_eq!(row["soonestRunsOutAt"], now + hour + hour / 4);
        assert_eq!(row["paceIsEstimate"], true);
        assert!(!agent_quota_verdict(&view, "codex").is_exhausted());

        let mut flat = QuotaPaceHistory::default();
        flat.record_payload(&json!({ "snapshots": [{
            "provider": "codex", "accountId": "default", "status": "ok",
            "updatedAt": now - hour,
            "windows": [{"label": "Week", "usedPercent": 10.0, "resetsAt": now + 2 * hour}]
        }]}));
        let held = project_dispatch_quotas(
            &json!({ "snapshots": [{
                "provider": "codex", "accountId": "default", "status": "ok", "updatedAt": now,
                "windows": [{"label": "Week", "usedPercent": 10.0, "resetsAt": now + 2 * hour}]
            }]}),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &flat,
        );
        let held_row = held["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(held_row["periods"][0]["pace"]["limitedBy"], "reset");
        assert_eq!(held_row["soonestRunsOutAt"], now + 2 * hour);

        let bare = project_dispatch_quotas(
            &json!({ "snapshots": [{
                "provider": "codex", "accountId": "default", "status": "ok", "updatedAt": now,
                "windows": [{"label": "Session", "usedPercent": 50.0, "resetsAt": now + hour}]
            }]}),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &QuotaPaceHistory::default(),
        );
        let bare_row = bare["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(bare_row["pace"], "insufficient");
        assert_eq!(bare_row["periods"][0]["pace"]["reason"], INSUFFICIENT_PACE);
        assert!(bare_row.get("soonestRunsOutAt").is_none());

        let mut too_soon = QuotaPaceHistory::default();
        too_soon.record_payload(&json!({ "snapshots": [{
            "provider": "codex", "accountId": "default", "status": "ok",
            "updatedAt": now - 10_000,
            "windows": [{"label": "Session", "usedPercent": 10.0, "resetsAt": now + hour}]
        }]}));
        let rushed = project_dispatch_quotas(
            &json!({ "snapshots": [{
                "provider": "codex", "accountId": "default", "status": "ok", "updatedAt": now,
                "windows": [{"label": "Session", "usedPercent": 50.0, "resetsAt": now + hour}]
            }]}),
            &["codex".to_string()],
            QuotaReading::Current { from_cache: false },
            &too_soon,
        );
        let rushed_row = rushed["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(rushed_row["pace"], "insufficient");

        let stale = project_dispatch_quotas(
            &json!({ "snapshots": [{
                "provider": "codex", "accountId": "default", "status": "ok", "updatedAt": now,
                "windows": [{"label": "Session", "usedPercent": 50.0, "resetsAt": now + 10 * hour}]
            }]}),
            &["codex".to_string()],
            QuotaReading::Stale,
            &earlier,
        );
        let stale_row = stale["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert!(stale_row.get("soonestRunsOutAt").is_none());
        assert!(stale_row["periods"][0].get("pace").is_none());
    }
}
