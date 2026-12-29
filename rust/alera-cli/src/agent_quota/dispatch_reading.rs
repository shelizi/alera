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
const INSUFFICIENT: &str = "Not enough data to estimate how long this lasts.";
/// A shorter gap turns a tiny change into a huge rate.
const MIN_PACE_GAP_MS: i64 = 60_000;

/// Agents whose quota the existing snapshot can read. The others can still be
/// given work, and the tool says why they have no figure.
const REPORTS_QUOTA: [&str; 8] = [
    "claude", "codex", "cursor", "agy", "grok", "devin", "opencode", "vibe",
];

/// One period from an earlier snapshot. The Host keeps only the previous
/// reading, which is enough to estimate a pace and is never sent to a client.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QuotaPaceSample {
    pub(crate) agent: String,
    pub(crate) account: Option<String>,
    pub(crate) label: String,
    pub(crate) fetched_at: i64,
    pub(crate) used_percent: f64,
    pub(crate) resets_at: Option<i64>,
}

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
    earlier: &[QuotaPaceSample],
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
    earlier: &[QuotaPaceSample],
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
    let periods = periods_of(snapshot);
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
        let account = row
            .get("account")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let fetched_at = row.get("fetchedAt").and_then(Value::as_i64);
        attach_pace(&mut row, agent, account.as_deref(), fetched_at, earlier);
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

fn row_verdict(row: &Value) -> QuotaVerdict {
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
    let mut counted = 0;
    let mut exhausted = 0;
    let mut resets_at = None;
    let mut lowest = None;
    for period in periods {
        let Some(full) = period_exhausted(period) else {
            continue;
        };
        counted += 1;
        if let Some(percent) = period.get("remainingPercent").and_then(Value::as_f64) {
            if percent.is_finite() {
                lowest = Some(lowest.map_or(percent, |kept: f64| kept.min(percent)));
            }
        }
        if full {
            exhausted += 1;
            resets_at = earliest(resets_at, period.get("resetsAt").and_then(Value::as_i64));
        }
    }
    if counted == 0 {
        return QuotaVerdict::Unknown {
            reason: NO_FIGURES.to_string(),
        };
    }
    if exhausted == counted {
        QuotaVerdict::Exhausted { resets_at }
    } else {
        QuotaVerdict::Available {
            lowest_remaining_percent: lowest,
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

fn periods_of(snapshot: &Value) -> Vec<Value> {
    let mut periods = Vec::new();
    for key in ["windows", "buckets"] {
        let Some(items) = snapshot.get(key).and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            if let Some(period) = percent_period(item) {
                periods.push(period);
            }
        }
    }
    if let Some(items) = snapshot.get("amounts").and_then(Value::as_array) {
        for item in items {
            if let Some(period) = amount_period(item) {
                periods.push(period);
            }
        }
    }
    periods
}

fn percent_period(item: &Value) -> Option<Value> {
    let used = finite(item.get("usedPercent"))?;
    let mut period = json!({
        "label": period_label(item),
        "usedPercent": used,
        "remainingPercent": (100.0 - used).clamp(0.0, 100.0),
    });
    copy_reset(&mut period, item);
    Some(period)
}

fn amount_period(item: &Value) -> Option<Value> {
    let remaining = finite(item.get("remainingAmount"))?;
    let mut period = json!({
        "label": period_label(item),
        "remainingAmount": remaining,
    });
    if let Some(limit) = finite(item.get("limitAmount")) {
        period["limitAmount"] = json!(limit);
        if limit > 0.0 {
            let spent = finite(item.get("spentAmount")).unwrap_or((limit - remaining).max(0.0));
            period["usedPercent"] = json!((spent / limit * 100.0).clamp(0.0, 100.0));
            period["remainingPercent"] = json!((100.0 - spent / limit * 100.0).clamp(0.0, 100.0));
        }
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

/// Samples an ok snapshot can contribute to the next pace estimate.
pub(crate) fn pace_samples(payload: &Value) -> Vec<QuotaPaceSample> {
    let mut samples = Vec::new();
    let Some(snapshots) = payload.get("snapshots").and_then(Value::as_array) else {
        return samples;
    };
    for snapshot in snapshots {
        if snapshot.get("status").and_then(Value::as_str) != Some("ok") {
            continue;
        }
        if snapshot.get("dataQuality").and_then(Value::as_str) == Some("estimated") {
            continue;
        }
        let Some(provider) = snapshot.get("provider").and_then(Value::as_str) else {
            continue;
        };
        let Some(agent) = quota_agent(provider) else {
            continue;
        };
        let Some(fetched_at) = snapshot.get("updatedAt").and_then(Value::as_i64) else {
            continue;
        };
        let account = snapshot
            .get("accountId")
            .and_then(Value::as_str)
            .and_then(public_account);
        for period in periods_of(snapshot) {
            let Some(used) = finite(period.get("usedPercent")) else {
                continue;
            };
            samples.push(QuotaPaceSample {
                agent: agent.to_string(),
                account: account.clone(),
                label: period
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("Quota")
                    .to_string(),
                fetched_at,
                used_percent: used,
                resets_at: period.get("resetsAt").and_then(Value::as_i64),
            });
        }
    }
    samples
}

fn quota_agent(provider: &str) -> Option<&str> {
    let agent = match provider {
        "opencode-go" => "opencode",
        other => canonical_agent_id(other).unwrap_or(other),
    };
    REPORTS_QUOTA.contains(&agent).then_some(agent)
}

fn attach_pace(
    row: &mut Value,
    agent: &str,
    account: Option<&str>,
    fetched_at: Option<i64>,
    earlier: &[QuotaPaceSample],
) {
    let Some(periods) = row.get_mut("periods").and_then(Value::as_array_mut) else {
        return;
    };
    let mut soonest: Option<i64> = None;
    let mut any = false;
    for period in periods.iter_mut() {
        let pace = pace_for(agent, account, fetched_at, period, earlier);
        if let Some(at) = pace.get("runsOutAt").and_then(Value::as_i64) {
            soonest = Some(soonest.map_or(at, |kept| kept.min(at)));
        }
        period["pace"] = pace;
        any = true;
    }
    if let Some(at) = soonest {
        row["soonestRunsOutAt"] = json!(at);
        row["paceIsEstimate"] = json!(true);
    } else if any {
        row["pace"] = json!("insufficient");
    }
}

fn pace_for(
    agent: &str,
    account: Option<&str>,
    fetched_at: Option<i64>,
    period: &Value,
    earlier: &[QuotaPaceSample],
) -> Value {
    let insufficient = || json!({ "status": "insufficient", "reason": INSUFFICIENT });
    let Some(used) = finite(period.get("usedPercent")) else {
        return insufficient();
    };
    let Some(fetched_at) = fetched_at else {
        return insufficient();
    };
    if used >= 100.0 {
        return json!({ "estimate": true, "runsOutAt": fetched_at, "limitedBy": "pace" });
    }
    let label = period
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Quota");
    let resets_at = period.get("resetsAt").and_then(Value::as_i64);
    let Some(previous) = earlier.iter().find(|sample| {
        sample.agent == agent
            && sample.account.as_deref() == account
            && sample.label == label
            && sample.resets_at == resets_at
            && sample.fetched_at.saturating_add(MIN_PACE_GAP_MS) <= fetched_at
    }) else {
        return insufficient();
    };
    let elapsed = (fetched_at - previous.fetched_at) as f64;
    let used_delta = used - previous.used_percent;
    if used_delta <= 0.0 {
        return match resets_at {
            Some(reset) if reset > fetched_at => {
                json!({ "estimate": true, "runsOutAt": reset, "limitedBy": "reset" })
            }
            _ => insufficient(),
        };
    }
    let remaining = (100.0 - used).max(0.0);
    let ms = remaining / used_delta * elapsed;
    if !ms.is_finite() || ms < 0.0 {
        return insufficient();
    }
    let ms = ms.round().min(366.0 * 24.0 * 60.0 * 60.0 * 1000.0) as i64;
    let pace_at = fetched_at.saturating_add(ms);
    let (runs_out, limited_by) = match resets_at {
        Some(reset) if reset <= fetched_at => (fetched_at, "pace"),
        Some(reset) if reset < pace_at => (reset, "reset"),
        _ => (pace_at, "pace"),
    };
    json!({ "estimate": true, "runsOutAt": runs_out, "limitedBy": limited_by })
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
            &[],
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
        let off = project_dispatch_quotas(&sample(), &[], QuotaReading::Unread, &[]);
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
            &[],
        );
        assert_eq!(
            agent_quota_verdict(&unread, "codex"),
            QuotaVerdict::Unknown {
                reason: NOT_READ.to_string()
            }
        );

        let stale =
            project_dispatch_quotas(&sample(), &["codex".to_string()], QuotaReading::Stale, &[]);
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
            &[],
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
    fn an_amount_without_a_percent_still_decides_exhaustion() {
        let view = project_dispatch_quotas(
            &json!({"snapshots": [{
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": 5,
                "amounts": [{"label": "Monthly", "remainingAmount": 0.0, "resetsAt": 90}]
            }]}),
            &["claude".to_string()],
            QuotaReading::Current { from_cache: false },
            &[],
        );
        assert_eq!(
            agent_quota_verdict(&view, "claude"),
            QuotaVerdict::Exhausted {
                resets_at: Some(90)
            }
        );
    }

    #[test]
    fn pace_names_the_soonest_period_and_a_missing_history() {
        let now = 1_000_000_000_000_i64;
        let hour = 3_600_000_i64;
        let earlier = pace_samples(&json!({ "snapshots": [{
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

        let flat = pace_samples(&json!({ "snapshots": [{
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
            &[],
        );
        let bare_row = bare["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "codex")
            .unwrap();
        assert_eq!(bare_row["pace"], "insufficient");
        assert_eq!(bare_row["periods"][0]["pace"]["reason"], INSUFFICIENT);
        assert!(bare_row.get("soonestRunsOutAt").is_none());

        let too_soon = pace_samples(&json!({ "snapshots": [{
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
