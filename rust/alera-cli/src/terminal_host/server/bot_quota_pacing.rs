//! Quota-paced ranking for `DispatchOrderMode::Auto`, effective order previews
//! for settings, and compact one-line quota status summaries for receipts and
//! overview replies.
use super::ServerActor;
use crate::agent_quota::{is_weekly_period, row_verdict, QuotaVerdict};
use crate::terminal_host::host_error::HostResult;
use alera_core::agent_descriptor::canonical_agent_id;
use alera_core::agent_order::AgentOrderEntry;
use alera_core::runtime::DispatchOrderMode;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Agents behind pace and resetting within this window move ahead of normal ones.
const SOON_RESET_MS: i64 = 72 * 3_600_000;
const HOUR_MS: i64 = 3_600_000;
/// Within +/- this percentage of an even weekly curve, list order is preserved.
const PACE_TOLERANCE_PERCENT: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PaceTier {
    BehindAndSoonReset,
    Normal,
    OverDailyTarget,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum ResolvedProfileAccount<'a> {
    /// Exactly one quota row exists for this Agent, so the reading and account
    /// key are unambiguous for a profile without an explicit account binding.
    Bound {
        row: &'a Value,
        account_key: Option<&'a str>,
    },
    /// Multiple account rows exist and `AgentProfile` does not pin one.
    Ambiguous,
    Missing,
}

fn period_is_unconfirmed(period: &Value, now_ms: i64) -> bool {
    period["readingPending"] == true || period["resetsAt"].as_i64().is_some_and(|at| at <= now_ms)
}

fn row_is_unconfirmed(view: Option<&Value>, row: &Value, now_ms: i64) -> bool {
    view.is_some_and(|v| v["stale"] == true)
        || row["stale"] == true
        || row["estimated"] == true
        || row["status"].as_str().is_some_and(|s| s != "ok")
        || row["periods"].as_array().is_some_and(|periods| {
            periods.iter().any(|p| {
                p.get("scope").and_then(Value::as_str).unwrap_or("blocking") == "blocking"
                    && period_is_unconfirmed(p, now_ms)
            })
        })
}

/// Evaluates one account row's verdict while treating stale, estimated,
/// pending, and past-reset readings as unknown.
pub(super) fn row_verdict_at(view: Option<&Value>, row: &Value, now_ms: i64) -> QuotaVerdict {
    if row_is_unconfirmed(view, row, now_ms) {
        return QuotaVerdict::Unknown {
            reason: "quota reading is stale, pending, or past reset".to_string(),
        };
    }
    row_verdict(row)
}

/// Resolves the single matching quota row for a candidate profile.
/// Multi-account Agents without a pinned profile account stay `Ambiguous`.
pub(super) fn resolve_profile_quota_row<'a>(
    view: Option<&'a Value>,
    canonical_agent: &str,
) -> ResolvedProfileAccount<'a> {
    let Some(rows) = view.and_then(|v| v["agents"].as_array()) else {
        return ResolvedProfileAccount::Missing;
    };
    let mut matched = rows
        .iter()
        .filter(|row| row["agent"].as_str() == Some(canonical_agent));
    let Some(first) = matched.next() else {
        return ResolvedProfileAccount::Missing;
    };
    if matched.next().is_some() {
        return ResolvedProfileAccount::Ambiguous;
    }
    ResolvedProfileAccount::Bound {
        row: first,
        account_key: first.get("account").and_then(Value::as_str),
    }
}

fn earliest_i64(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    match (left, right) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

fn agent_verdict_at(view: &Value, agent: &str, now_ms: i64) -> QuotaVerdict {
    let Some(rows) = view.get("agents").and_then(Value::as_array) else {
        return QuotaVerdict::Unknown {
            reason: "Quota has not been read yet.".to_string(),
        };
    };
    let rows: Vec<&Value> = rows
        .iter()
        .filter(|row| row.get("agent").and_then(Value::as_str) == Some(agent))
        .collect();
    if rows.is_empty() {
        return QuotaVerdict::Unknown {
            reason: "This agent does not report a quota.".to_string(),
        };
    }
    let mut resets_at: Option<i64> = None;
    let mut lowest: Option<f64> = None;
    let mut saw_available = false;
    for row in rows {
        match row_verdict_at(Some(view), row, now_ms) {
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
                resets_at = earliest_i64(resets_at, reset);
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

#[derive(Clone, Debug, PartialEq)]
pub(super) struct PaceCandidate {
    pub(super) tier: PaceTier,
    pub(super) resets_at: i64,
    pub(super) over_today_percent: Option<f64>,
    pub(super) ahead_percent: Option<f64>,
    pub(super) resets_in_hours: Option<i64>,
    pub(super) reason_kind: &'static str,
    pub(super) reason_percent: Option<i64>,
    pub(super) status_line: Option<String>,
    historical_runout_risk: bool,
    over_note_sole: Option<String>,
    over_note_all_ahead: Option<String>,
}

impl PaceCandidate {
    pub(super) fn neutral() -> Self {
        Self {
            tier: PaceTier::Normal,
            resets_at: i64::MAX,
            over_today_percent: None,
            ahead_percent: None,
            resets_in_hours: None,
            reason_kind: "unknown",
            reason_percent: None,
            status_line: None,
            historical_runout_risk: false,
            over_note_sole: None,
            over_note_all_ahead: None,
        }
    }

    pub(super) fn sort_key(&self, original_index: usize) -> (PaceTier, i64, usize) {
        // Forecasts influence preference within a tier, never eligibility.
        let reset_key = if self.historical_runout_risk {
            i64::MAX
        } else if self.tier == PaceTier::BehindAndSoonReset {
            self.resets_at
        } else {
            i64::MAX - 1
        };
        (self.tier, reset_key, original_index)
    }

    pub(super) fn over_note_for(&self, eligible_count: usize) -> Option<&str> {
        if eligible_count <= 1 {
            self.over_note_sole.as_deref()
        } else {
            self.over_note_all_ahead.as_deref()
        }
    }

    pub(super) fn selection_reason(
        &self,
        mode: DispatchOrderMode,
        eligible_count: usize,
    ) -> String {
        if mode == DispatchOrderMode::Manual {
            return "first available in manual list order".to_string();
        }
        let sole = eligible_count <= 1;
        match self.reason_kind {
            "behindSoonReset" => match (self.reason_percent, self.resets_in_hours) {
                (Some(pct), Some(hours)) => {
                    format!("{pct}% behind pace, resets in {hours}h")
                }
                (_, Some(hours)) => format!("behind daily target, resets in {hours}h"),
                _ => "behind pace and resetting soon".to_string(),
            },
            "overDailyTarget" => match (sole, self.over_today_percent) {
                (true, Some(over)) => format!(
                    "only eligible Agent available ({} over today's target)",
                    fmt_pct(over)
                ),
                (true, None) => "only eligible Agent available (over today's target)".to_string(),
                (false, Some(over)) => format!(
                    "first available in list order (all eligible Agents over today's target; {} over)",
                    fmt_pct(over)
                ),
                (false, None) => {
                    "first available in list order (all eligible Agents over today's target)"
                        .to_string()
                }
            },
            "ahead" => match (sole, self.reason_percent) {
                (true, Some(pct)) => format!("only eligible Agent available ({pct}% ahead of pace)"),
                (true, None) => "only eligible Agent available (ahead of pace)".to_string(),
                (false, Some(pct)) => format!(
                    "first available in list order (all eligible Agents ahead of pace; {pct}% ahead)"
                ),
                (false, None) => {
                    "first available in list order (all eligible Agents ahead of pace)".to_string()
                }
            },
            "onPace" => "first available in list order (on pace)".to_string(),
            "behind" => match self.reason_percent {
                Some(pct) => format!("first available in list order ({pct}% behind pace)"),
                None => "first available in list order (behind pace)".to_string(),
            },
            _ => "first available in list order (quota unknown)".to_string(),
        }
    }
}

fn round_one(value: f64) -> f64 {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

fn fmt_pct(value: f64) -> String {
    let rounded = round_one(value);
    if rounded.fract().abs() < f64::EPSILON {
        format!("{}%", rounded as i64)
    } else {
        format!("{rounded:.1}%")
    }
}

fn weekly_reset_at(row: &Value) -> Option<i64> {
    row["periods"]
        .as_array()?
        .iter()
        .find(|period| is_weekly_period(period))
        .and_then(|period| period["resetsAt"].as_i64())
}

fn evaluate_row(
    view: Option<&Value>,
    canonical_agent: &str,
    row: &Value,
    now_ms: i64,
) -> Option<PaceCandidate> {
    if row_is_unconfirmed(view, row, now_ms) {
        return None;
    }
    let weekly_period = row["periods"]
        .as_array()
        .and_then(|periods| periods.iter().find(|period| is_weekly_period(period)));
    if weekly_period.is_some_and(|period| period_is_unconfirmed(period, now_ms)) {
        return None;
    }
    let historical_runout_risk = row["periods"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|period| !period_is_unconfirmed(period, now_ms))
        .any(|period| {
            let pace = &period["pace"];
            period
                .get("scope")
                .and_then(Value::as_str)
                .unwrap_or("blocking")
                == "blocking"
                && pace["basis"] == "previousPeriods"
                && pace["accountVerified"] != false
                && pace["runsOutBeforeReset"] == true
                && pace["runsOutAt"]
                    .as_i64()
                    .is_some_and(|end| end > now_ms && end.saturating_sub(now_ms) <= HOUR_MS)
        });
    let plan = &row["plan"];
    if !plan.is_object() && !historical_runout_risk {
        return None;
    }
    let daily_target = plan.get("dailyTargetPercent").and_then(Value::as_f64);
    let today_used = plan.get("todayUsedPercent").and_then(Value::as_f64);
    let today_left = plan.get("todayLeftPercent").and_then(Value::as_f64);
    let ahead = plan.get("aheadPercent").and_then(Value::as_f64);
    let resets_at = weekly_reset_at(row);
    let resets_in_hours = resets_at
        .filter(|at| *at > now_ms)
        .map(|at| ((at - now_ms) / HOUR_MS).max(1));

    let over_today_percent = match (today_used, daily_target) {
        (Some(used), Some(target)) if used > target => Some(round_one(used - target)),
        _ => None,
    };
    let significantly_ahead = ahead.is_some_and(|a| a >= PACE_TOLERANCE_PERCENT);
    let significantly_behind = ahead.is_some_and(|a| a <= -PACE_TOLERANCE_PERCENT);
    let behind_today = matches!((today_used, daily_target), (Some(u), Some(t)) if u < t);
    let resets_soon = resets_at.is_some_and(|at| at > now_ms && at - now_ms <= SOON_RESET_MS);

    let (tier, reason_kind, reason_percent) = if let Some(over) = over_today_percent {
        // Show weekly ahead percentage when it is also significant; otherwise
        // report how far over today's target the Agent is.
        if let Some(a) = ahead.filter(|a| *a >= PACE_TOLERANCE_PERCENT) {
            (PaceTier::OverDailyTarget, "ahead", Some(a.round() as i64))
        } else {
            (
                PaceTier::OverDailyTarget,
                "overDailyTarget",
                Some(over.round().max(1.0) as i64),
            )
        }
    } else if significantly_ahead {
        (
            PaceTier::OverDailyTarget,
            "ahead",
            ahead.map(|a| a.round() as i64),
        )
    } else if (significantly_behind || behind_today) && resets_soon {
        (
            PaceTier::BehindAndSoonReset,
            "behindSoonReset",
            ahead
                .filter(|a| *a < 0.0)
                .map(|a| a.abs().round().max(1.0) as i64),
        )
    } else if significantly_behind {
        (
            PaceTier::Normal,
            "behind",
            ahead.map(|a| a.abs().round() as i64),
        )
    } else if ahead.is_some() || (today_used.is_some() && daily_target.is_some()) {
        (PaceTier::Normal, "onPace", None)
    } else {
        (PaceTier::Normal, "unknown", None)
    };

    let status_line = match (today_used, daily_target) {
        (Some(used), Some(target)) => {
            if let Some(over) = over_today_percent {
                Some(format!(
                    "{canonical_agent}: {}/{} today (+{} over)",
                    fmt_pct(used),
                    fmt_pct(target),
                    fmt_pct(over)
                ))
            } else if tier == PaceTier::BehindAndSoonReset {
                let hours = resets_in_hours.unwrap_or(0);
                Some(format!(
                    "{canonical_agent}: {}/{} today (behind, resets in {hours}h)",
                    fmt_pct(used),
                    fmt_pct(target)
                ))
            } else if let Some(left) = today_left {
                Some(format!(
                    "{canonical_agent}: {}/{} today ({} left)",
                    fmt_pct(used),
                    fmt_pct(target),
                    fmt_pct(left)
                ))
            } else {
                Some(format!(
                    "{canonical_agent}: {}/{} today",
                    fmt_pct(used),
                    fmt_pct(target)
                ))
            }
        }
        (None, Some(target)) => {
            if let Some(a) = ahead.filter(|a| *a >= PACE_TOLERANCE_PERCENT) {
                Some(format!(
                    "{canonical_agent}: target {}/day ({} ahead)",
                    fmt_pct(target),
                    fmt_pct(a)
                ))
            } else {
                Some(format!("{canonical_agent}: target {}/day", fmt_pct(target)))
            }
        }
        _ => None,
    };

    let (over_note_sole, over_note_all_ahead) =
        match (tier, over_today_percent, today_used, daily_target, ahead) {
            (PaceTier::OverDailyTarget, Some(over), Some(used), Some(target), _) => (
                Some(format!(
                    "{canonical_agent} is {} over today's target ({}/{}); dispatched because no other eligible Agent was available.",
                    fmt_pct(over),
                    fmt_pct(used),
                    fmt_pct(target)
                )),
                Some(format!(
                    "{canonical_agent} is {} over today's target ({}/{}); all eligible Agents are over today's target, so selected in list order.",
                    fmt_pct(over),
                    fmt_pct(used),
                    fmt_pct(target)
                )),
            ),
            (PaceTier::OverDailyTarget, None, _, _, Some(a)) if a >= PACE_TOLERANCE_PERCENT => (
                Some(format!(
                    "{canonical_agent} is {} ahead of weekly pace; dispatched because no other eligible Agent was available.",
                    fmt_pct(a)
                )),
                Some(format!(
                    "{canonical_agent} is {} ahead of weekly pace; all eligible Agents are ahead of pace, so selected in list order.",
                    fmt_pct(a)
                )),
            ),
            _ => (None, None),
        };

    Some(PaceCandidate {
        tier,
        resets_at: resets_at.unwrap_or(i64::MAX),
        over_today_percent,
        ahead_percent: ahead,
        resets_in_hours,
        reason_kind,
        reason_percent,
        status_line,
        historical_runout_risk,
        over_note_sole,
        over_note_all_ahead,
    })
}

/// Evaluates one bound account row's quota pace.
pub(super) fn quota_pacing_candidate_for_row(
    view: Option<&Value>,
    canonical_agent: &str,
    row: &Value,
    now_ms: i64,
) -> PaceCandidate {
    evaluate_row(view, canonical_agent, row, now_ms).unwrap_or_else(PaceCandidate::neutral)
}

/// Evaluates an Agent's quota pace only when a single unambiguous account row
/// exists in the projected dispatch view. Multi-account Agents without an
/// explicit profile account stay neutral (`unknown`).
pub(super) fn quota_pacing_candidate(
    view: Option<&Value>,
    canonical_agent: &str,
    now_ms: i64,
) -> PaceCandidate {
    match resolve_profile_quota_row(view, canonical_agent) {
        ResolvedProfileAccount::Bound { row, .. } => {
            quota_pacing_candidate_for_row(view, canonical_agent, row, now_ms)
        }
        ResolvedProfileAccount::Ambiguous | ResolvedProfileAccount::Missing => {
            PaceCandidate::neutral()
        }
    }
}

/// Builds the effective dispatch order preview with structured reason codes so
/// every client can display the active ranking and explain each row in 4 languages.
pub(super) fn build_dispatch_order_preview(
    order: &[AgentOrderEntry],
    mode: DispatchOrderMode,
    view: Option<&Value>,
    now_ms: i64,
) -> Vec<Value> {
    let mut ranked: Vec<(usize, &AgentOrderEntry, PaceCandidate, bool)> = order
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let canonical = canonical_agent_id(&entry.agent);
            let (candidate, exhausted) = match canonical {
                Some(agent) => match resolve_profile_quota_row(view, agent) {
                    ResolvedProfileAccount::Bound { row, .. } => (
                        quota_pacing_candidate_for_row(view, agent, row, now_ms),
                        matches!(
                            row_verdict_at(view, row, now_ms),
                            QuotaVerdict::Exhausted { .. }
                        ),
                    ),
                    ResolvedProfileAccount::Ambiguous | ResolvedProfileAccount::Missing => {
                        (PaceCandidate::neutral(), false)
                    }
                },
                None => (PaceCandidate::neutral(), false),
            };
            (index, entry, candidate, exhausted)
        })
        .collect();
    if mode == DispatchOrderMode::Auto {
        ranked.sort_by_key(|(index, _, candidate, exhausted)| {
            let exhausted_rank = u8::from(*exhausted);
            (exhausted_rank, candidate.sort_key(*index))
        });
    }
    ranked
        .into_iter()
        .enumerate()
        .map(|(rank, (list_index, entry, candidate, exhausted))| {
            let mut row = json!({
                "agent": entry.agent,
                "rank": rank + 1,
                "listIndex": list_index + 1,
                "reasonKind": if exhausted { "exhausted" } else { candidate.reason_kind },
            });
            if let Some(model) = &entry.model {
                row["model"] = json!(model);
            }
            if let Some(effort) = &entry.effort {
                row["effort"] = json!(effort);
            }
            if !exhausted {
                if let Some(pct) = candidate.reason_percent {
                    row["percent"] = json!(pct);
                }
                if let Some(hours) = candidate.resets_in_hours {
                    row["resetsInHours"] = json!(hours);
                }
            }
            row
        })
        .collect()
}

/// Compact one-line summary across Agents with daily quota targets.
pub(super) fn overview_quota_pacing_line(view: &Value, now_ms: i64) -> Option<String> {
    let rows = view["agents"].as_array()?;
    let mut best: BTreeMap<String, PaceCandidate> = BTreeMap::new();
    for row in rows {
        let Some(agent) = row["agent"].as_str() else {
            continue;
        };
        let Some(candidate) = evaluate_row(Some(view), agent, row, now_ms) else {
            continue;
        };
        if candidate.status_line.is_none() {
            continue;
        }
        best.entry(agent.to_string())
            .and_modify(|existing| {
                if (candidate.tier, candidate.resets_at) < (existing.tier, existing.resets_at) {
                    *existing = candidate.clone();
                }
            })
            .or_insert(candidate);
    }
    let parts: Vec<String> = best
        .into_values()
        .filter_map(|candidate| candidate.status_line)
        .collect();
    (!parts.is_empty()).then(|| parts.join(" | "))
}

fn fmt_span_ms(ms: i64) -> String {
    let total_minutes = (ms.max(0) + 30_000) / 60_000;
    if total_minutes <= 0 {
        return "0m".to_string();
    }
    let days = total_minutes / 1440;
    let hours = (total_minutes % 1440) / 60;
    let mins = total_minutes % 60;
    if days > 0 {
        if hours > 0 {
            format!("{days}d {hours}h")
        } else {
            format!("{days}d")
        }
    } else if hours > 0 {
        format!("{hours}h")
    } else {
        format!("{mins}m")
    }
}

fn compact_reason_text(candidate: &PaceCandidate, exhausted: bool, in_list: bool) -> String {
    if exhausted {
        return "quota exhausted".to_string();
    }
    if !in_list {
        return "not in dispatch order".to_string();
    }
    match candidate.reason_kind {
        "behindSoonReset" => match (candidate.reason_percent, candidate.resets_in_hours) {
            (Some(pct), Some(hours)) => format!("{pct}% behind, resets in {hours}h"),
            (_, Some(hours)) => format!("behind daily target, resets in {hours}h"),
            _ => "behind pace".to_string(),
        },
        "overDailyTarget" => match candidate.over_today_percent {
            Some(over) => format!("{} over today target", fmt_pct(over)),
            None => "over today target".to_string(),
        },
        "ahead" => match candidate.reason_percent {
            Some(pct) => format!("{pct}% ahead"),
            None => "ahead of pace".to_string(),
        },
        "behind" => match candidate.reason_percent {
            Some(pct) => format!("{pct}% behind"),
            None => "behind pace".to_string(),
        },
        "onPace" => "on pace".to_string(),
        _ => "following list order".to_string(),
    }
}

fn latest_blocking_reset(row: &Value, now_ms: i64) -> Option<i64> {
    row["periods"].as_array().and_then(|periods| {
        periods
            .iter()
            .filter(|p| {
                p.get("scope").and_then(Value::as_str).unwrap_or("blocking") == "blocking"
                    && p["exhausted"] == true
            })
            .filter_map(|p| p["resetsAt"].as_i64())
            .filter(|at| *at > now_ms)
            .max()
    })
}

fn earliest_blocking_runout(row: &Value) -> Option<(i64, Option<u64>)> {
    row["periods"].as_array().and_then(|periods| {
        periods
            .iter()
            .filter(|p| {
                p.get("scope").and_then(Value::as_str).unwrap_or("blocking") == "blocking"
                    && p["pace"]["runsOutBeforeReset"] == true
            })
            .filter_map(|period| {
                let pace = &period["pace"];
                Some((
                    pace["estimatedRemainingMs"].as_i64()?,
                    pace["previousPeriodCount"].as_u64(),
                ))
            })
            .min_by_key(|(ms, _)| *ms)
    })
}

/// Projects the full dispatch quota view into a compact one-line-per-Agent
/// summary for Bot/Agent callers. Unavailable or not-installed Agents are
/// merged into a single line. Every field on a line comes from one consistent
/// account row.
pub(super) fn compact_quota_view(
    view: &Value,
    mode: DispatchOrderMode,
    order: &[AgentOrderEntry],
    now_ms: i64,
) -> Value {
    let list_pos: BTreeMap<&str, usize> = order
        .iter()
        .enumerate()
        .filter_map(|(i, entry)| canonical_agent_id(&entry.agent).map(|id| (id, i)))
        .fold(BTreeMap::new(), |mut acc, (id, i)| {
            acc.entry(id).or_insert(i);
            acc
        });

    let mut grouped: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    if let Some(rows) = view["agents"].as_array() {
        for row in rows {
            if let Some(agent) = row["agent"].as_str() {
                grouped.entry(agent).or_default().push(row);
            }
        }
    }

    let mut unavailable = std::collections::BTreeSet::new();
    let mut readable: Vec<(String, bool, usize, PaceCandidate, String, String, String)> =
        Vec::new();

    for (agent, rows) in grouped {
        let verdict = agent_verdict_at(view, agent, now_ms);
        let row_is_readable = |row: &&Value| {
            row["status"].as_str() == Some("ok")
                && row["periods"]
                    .as_array()
                    .is_some_and(|periods| !periods.is_empty())
        };
        let row_is_exhausted = |row: &&Value| {
            matches!(
                row_verdict_at(Some(view), row, now_ms),
                QuotaVerdict::Exhausted { .. }
            ) || row["verdict"].as_str() == Some("exhausted")
        };

        // Pick one consistent representative row matching the overall verdict.
        let chosen: Option<(&Value, bool, PaceCandidate)> = match &verdict {
            QuotaVerdict::Available { .. } => rows
                .iter()
                .filter(|r| {
                    matches!(
                        row_verdict_at(Some(view), r, now_ms),
                        QuotaVerdict::Available { .. }
                    )
                })
                .map(|r| {
                    let candidate = quota_pacing_candidate_for_row(Some(view), agent, r, now_ms);
                    (*r, false, candidate)
                })
                .min_by_key(|(_, _, candidate)| (candidate.tier, candidate.resets_at)),
            QuotaVerdict::Exhausted { resets_at } => rows
                .iter()
                .filter(|r| row_is_exhausted(r))
                .find(|r| r["resetsAt"].as_i64() == *resets_at)
                .or_else(|| rows.iter().find(|r| row_is_exhausted(r)))
                .map(|r| (*r, true, PaceCandidate::neutral())),
            QuotaVerdict::Unknown { .. } => {
                // Keep exhausted Agents with a reading (e.g. Devin, Grok) on
                // their own line instead of folding into unavailable/not installed.
                if let Some(r) = rows.iter().find(|r| row_is_exhausted(r)) {
                    let has_available = rows.iter().any(|other| {
                        matches!(
                            row_verdict_at(Some(view), other, now_ms),
                            QuotaVerdict::Available { .. }
                        )
                    });
                    if has_available {
                        rows.iter()
                            .filter(|other| row_is_readable(other))
                            .map(|other| {
                                let candidate = quota_pacing_candidate_for_row(
                                    Some(view),
                                    agent,
                                    other,
                                    now_ms,
                                );
                                (*other, false, candidate)
                            })
                            .min_by_key(|(_, _, candidate)| (candidate.tier, candidate.resets_at))
                    } else {
                        Some((*r, true, PaceCandidate::neutral()))
                    }
                } else {
                    rows.iter()
                        .filter(|r| row_is_readable(r))
                        .map(|r| {
                            let candidate =
                                quota_pacing_candidate_for_row(Some(view), agent, r, now_ms);
                            (*r, false, candidate)
                        })
                        .min_by_key(|(_, _, candidate)| (candidate.tier, candidate.resets_at))
                }
            }
        };

        let Some((row, exhausted, candidate)) = chosen else {
            unavailable.insert(agent.to_string());
            continue;
        };

        let verdict_label = match verdict {
            QuotaVerdict::Available { .. } => "ok",
            QuotaVerdict::Exhausted { .. } => "blocked",
            QuotaVerdict::Unknown { .. } if exhausted => "blocked",
            QuotaVerdict::Unknown { .. } => "unknown",
        };
        let plan = if row_is_unconfirmed(Some(view), row, now_ms) {
            None
        } else {
            row.get("plan").and_then(Value::as_object)
        };
        let today = match (
            plan.and_then(|p| p.get("todayUsedPercent"))
                .and_then(Value::as_f64),
            plan.and_then(|p| p.get("todayLeftPercent"))
                .and_then(Value::as_f64),
            plan.and_then(|p| p.get("dailyTargetPercent"))
                .and_then(Value::as_f64),
        ) {
            (Some(_), Some(_), Some(_)) if candidate.over_today_percent.is_some() => {
                format!(
                    "today 0% left (+{} over)",
                    fmt_pct(candidate.over_today_percent.unwrap_or_default())
                )
            }
            (Some(_), Some(left), _) => format!("today {} left", fmt_pct(left)),
            (_, _, Some(target)) => format!("target {}/day", fmt_pct(target)),
            _ => "today unknown".to_string(),
        };
        let primary_period = row["periods"].as_array().and_then(|periods| {
            periods
                .iter()
                .find(|p| is_weekly_period(p))
                .or_else(|| periods.first())
        });
        let horizon = if exhausted {
            let reset_at = match verdict {
                QuotaVerdict::Exhausted { resets_at } => resets_at,
                _ => None,
            }
            .or_else(|| latest_blocking_reset(row, now_ms))
            .or_else(|| row["resetsAt"].as_i64())
            .filter(|at| *at > now_ms);
            match reset_at {
                Some(at) => format!("resets in {}", fmt_span_ms(at - now_ms)),
                None => "reset unknown".to_string(),
            }
        } else if let Some((ms, periods)) = earliest_blocking_runout(row) {
            match periods {
                Some(count) => format!(
                    "estimated run-out in {} (from {count} previous periods)",
                    fmt_span_ms(ms)
                ),
                None => format!("runs out in {}", fmt_span_ms(ms)),
            }
        } else if primary_period.is_some_and(|p| p["rolling"] == true) {
            "rolling quota".to_string()
        } else if let Some(at) = primary_period
            .and_then(|p| p["resetsAt"].as_i64())
            .filter(|at| *at > now_ms)
        {
            format!("resets in {}", fmt_span_ms(at - now_ms))
        } else {
            "reset unknown".to_string()
        };
        let pos = list_pos.get(agent).copied().unwrap_or(usize::MAX);
        readable.push((
            agent.to_string(),
            exhausted,
            pos,
            candidate,
            verdict_label.to_string(),
            today,
            horizon,
        ));
    }

    readable.sort_by(|a, b| {
        let key_a = if mode == DispatchOrderMode::Auto {
            (u8::from(a.1), a.3.sort_key(a.2), a.0.as_str())
        } else {
            (
                u8::from(a.1),
                (PaceTier::Normal, i64::MAX, a.2),
                a.0.as_str(),
            )
        };
        let key_b = if mode == DispatchOrderMode::Auto {
            (u8::from(b.1), b.3.sort_key(b.2), b.0.as_str())
        } else {
            (
                u8::from(b.1),
                (PaceTier::Normal, i64::MAX, b.2),
                b.0.as_str(),
            )
        };
        key_a.cmp(&key_b)
    });

    let lines: Vec<String> = readable
        .into_iter()
        .enumerate()
        .map(
            |(index, (agent, exhausted, pos, candidate, verdict, today, horizon))| {
                let reason = compact_reason_text(&candidate, exhausted, pos != usize::MAX);
                format!(
                    "#{} {agent}: {verdict} | {today} | {horizon} | {reason}",
                    index + 1
                )
            },
        )
        .collect();

    let mut out = json!({
        "fromCache": view["fromCache"].as_bool().unwrap_or(false),
        "stale": view["stale"].as_bool().unwrap_or(false),
        "mode": mode.as_str(),
        "agents": lines,
        "detailsHint": "Pass details=true for full period readings, samples, and calibration error.",
    });
    if !unavailable.is_empty() {
        let names: Vec<String> = unavailable.into_iter().collect();
        out["unavailable"] = json!(format!("unavailable/not installed: {}", names.join(", ")));
    }
    out
}

impl ServerActor {
    pub(super) async fn dispatch_order_preview(&self) -> HostResult<Vec<Value>> {
        let order = self
            .runtime_store
            .bot_dispatch_order()
            .await
            .map_err(super::room_requests::stored)?;
        if order.is_empty() {
            return Ok(Vec::new());
        }
        let mode = self
            .runtime_store
            .bot_dispatch_order_mode()
            .await
            .map_err(super::room_requests::stored)?;
        let view = self.cached_quota_view().await.ok();
        Ok(build_dispatch_order_preview(
            &order,
            mode,
            view.as_ref(),
            chrono::Utc::now().timestamp_millis(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000_000_000;

    fn agent_row(
        agent: &str,
        resets_in_hours: i64,
        daily_target: f64,
        today_used: Option<f64>,
        ahead: f64,
    ) -> Value {
        let mut plan = json!({
            "dailyTargetPercent": daily_target,
            "aheadPercent": ahead,
        });
        if let Some(used) = today_used {
            plan["todayUsedPercent"] = json!(used);
            plan["todayLeftPercent"] = json!((daily_target - used).max(0.0));
        }
        json!({
            "agent": agent,
            "periods": [{
                "label": "Weekly",
                "scope": "blocking",
                "remainingPercent": 50.0,
                "resetsAt": NOW + resets_in_hours * HOUR_MS
            }],
            "plan": plan
        })
    }

    #[test]
    fn ranks_behind_and_soon_reset_before_normal_and_ahead_last() {
        let view = json!({
            "agents": [
                agent_row("codex", 100, 20.0, Some(24.0), 26.0),
                agent_row("claude", 48, 20.0, Some(8.0), -12.0),
                agent_row("grok", 12, 15.0, Some(5.0), -10.0),
                agent_row("cursor", 120, 15.0, Some(10.0), 2.0),
            ]
        });
        let order = ["codex", "cursor", "claude", "grok"];
        let entries: Vec<AgentOrderEntry> = order
            .iter()
            .map(|agent| AgentOrderEntry {
                agent: (*agent).to_string(),
                model: None,
                effort: None,
                excluded_work_types: Vec::new(),
            })
            .collect();

        let auto =
            build_dispatch_order_preview(&entries, DispatchOrderMode::Auto, Some(&view), NOW);
        let names: Vec<_> = auto.iter().map(|r| r["agent"].as_str().unwrap()).collect();
        assert_eq!(names, ["grok", "claude", "cursor", "codex"]);
        assert_eq!(auto[0]["reasonKind"], "behindSoonReset");
        assert_eq!(auto[0]["percent"], 10);
        assert_eq!(auto[0]["resetsInHours"], 12);
        assert_eq!(auto[2]["reasonKind"], "onPace");
        assert_eq!(auto[3]["reasonKind"], "ahead");
        assert_eq!(auto[3]["percent"], 26);

        let manual =
            build_dispatch_order_preview(&entries, DispatchOrderMode::Manual, Some(&view), NOW);
        let manual_names: Vec<_> = manual
            .iter()
            .map(|r| r["agent"].as_str().unwrap())
            .collect();
        assert_eq!(manual_names, ["codex", "cursor", "claude", "grok"]);
        assert_eq!(manual[0]["reasonKind"], "ahead");
        assert_eq!(manual[0]["percent"], 26);

        let codex = quota_pacing_candidate(Some(&view), "codex", NOW);
        assert_eq!(
            codex.status_line.as_deref(),
            Some("codex: 24%/20% today (+4% over)")
        );
        assert!(codex
            .over_note_for(1)
            .unwrap()
            .contains("4% over today's target"));
        assert!(codex
            .over_note_for(2)
            .unwrap()
            .contains("all eligible Agents are over today's target"));
    }

    #[test]
    fn missing_or_rolling_quota_stays_neutral_and_overview_line_is_compact() {
        let view = json!({
            "agents": [
                {"agent": "agy", "periods": [{"label": "5h", "scope": "blocking"}]},
                agent_row("claude", 96, 20.0, Some(10.0), 0.0),
                agent_row("codex", 96, 15.0, None, 0.0),
            ]
        });
        let agy = quota_pacing_candidate(Some(&view), "agy", NOW);
        assert_eq!(agy, PaceCandidate::neutral());
        assert_eq!(
            overview_quota_pacing_line(&view, NOW).as_deref(),
            Some("claude: 10%/20% today (10% left) | codex: target 15%/day")
        );
    }

    #[test]
    fn ahead_without_midnight_baseline_moves_behind_normal_order() {
        let view = json!({
            "agents": [
                agent_row("codex", 100, 15.0, None, 18.0),
                agent_row("claude", 100, 15.0, None, 1.0),
            ]
        });
        let codex = quota_pacing_candidate(Some(&view), "codex", NOW);
        assert_eq!(codex.tier, PaceTier::OverDailyTarget);
        assert_eq!(codex.reason_kind, "ahead");
        assert_eq!(codex.reason_percent, Some(18));
        assert!(codex
            .selection_reason(DispatchOrderMode::Auto, 1)
            .contains("only eligible Agent available (18% ahead of pace)"));
        assert!(codex
            .selection_reason(DispatchOrderMode::Auto, 2)
            .contains("all eligible Agents ahead of pace; 18% ahead"));
        assert_eq!(
            codex.selection_reason(DispatchOrderMode::Manual, 2),
            "first available in manual list order"
        );
    }

    #[test]
    fn compact_quota_view_returns_one_line_per_agent_and_merges_unavailable() {
        let view = json!({
            "fromCache": true,
            "stale": false,
            "agents": [
                agent_row("codex", 100, 20.0, Some(24.0), 26.0)
                    .as_object()
                    .cloned()
                    .map(|mut o| { o.insert("status".into(), json!("ok")); Value::Object(o) })
                    .unwrap(),
                agent_row("claude", 36, 20.0, Some(8.0), -12.0)
                    .as_object()
                    .cloned()
                    .map(|mut o| { o.insert("status".into(), json!("ok")); Value::Object(o) })
                    .unwrap(),
                {"agent": "devin", "status": "unavailable", "periods": []},
                {"agent": "grok", "status": "error", "periods": []},
                {"agent": "fx", "status": "notConfigured", "periods": []},
            ]
        });
        let entries: Vec<AgentOrderEntry> = ["codex", "claude"]
            .iter()
            .map(|agent| AgentOrderEntry {
                agent: (*agent).to_string(),
                model: None,
                effort: None,
                excluded_work_types: Vec::new(),
            })
            .collect();
        let compact = compact_quota_view(&view, DispatchOrderMode::Auto, &entries, NOW);
        let lines = compact["agents"].as_array().unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0],
            "#1 claude: ok | today 12% left | resets in 1d 12h | 12% behind, resets in 36h"
        );
        assert_eq!(
            lines[1],
            "#2 codex: ok | today 0% left (+4% over) | resets in 4d 4h | 26% ahead"
        );
        assert_eq!(
            compact["unavailable"],
            "unavailable/not installed: devin, fx, grok"
        );
    }

    #[test]
    fn exhausted_agents_stay_on_their_own_line_with_reset_time() {
        let view = json!({
            "fromCache": true,
            "stale": false,
            "agents": [
                {
                    "agent": "devin",
                    "status": "ok",
                    "verdict": "exhausted",
                    "resetsAt": NOW + 5 * HOUR_MS,
                    "periods": [{"label": "Monthly", "scope": "blocking", "usedPercent": 100.0, "remainingPercent": 0.0, "resetsAt": NOW + 5 * HOUR_MS}]
                },
                {
                    "agent": "grok",
                    "status": "error",
                    "verdict": "exhausted",
                    "resetsAt": NOW + 12 * HOUR_MS,
                    "periods": []
                },
                {"agent": "fx", "status": "unavailable", "periods": []}
            ]
        });
        let compact = compact_quota_view(&view, DispatchOrderMode::Auto, &[], NOW);
        let lines = compact["agents"].as_array().unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines[0]
            .as_str()
            .unwrap()
            .starts_with("#1 devin: blocked | "));
        assert!(lines[0].as_str().unwrap().contains("resets in 5h"));
        assert!(lines[1]
            .as_str()
            .unwrap()
            .starts_with("#2 grok: blocked | "));
        assert!(lines[1].as_str().unwrap().contains("resets in 12h"));
        assert_eq!(compact["unavailable"], "unavailable/not installed: fx");
    }

    #[test]
    fn ambiguous_accounts_and_unconfirmed_readings_stay_unknown() {
        let multi = json!({
            "agents": [
                agent_row("codex", 10, 20.0, Some(2.0), -18.0),
                agent_row("codex", 100, 20.0, Some(30.0), 30.0),
            ]
        });
        assert!(matches!(
            resolve_profile_quota_row(Some(&multi), "codex"),
            ResolvedProfileAccount::Ambiguous
        ));
        assert_eq!(
            quota_pacing_candidate(Some(&multi), "codex", NOW),
            PaceCandidate::neutral()
        );

        let stale = json!({
            "stale": true,
            "agents": [agent_row("codex", 24, 20.0, Some(2.0), -18.0)]
        });
        assert_eq!(
            quota_pacing_candidate(Some(&stale), "codex", NOW),
            PaceCandidate::neutral()
        );

        let pending = json!({
            "agents": [{
                "agent": "codex",
                "status": "ok",
                "periods": [{
                    "label": "Weekly",
                    "scope": "blocking",
                    "remainingPercent": 0.0,
                    "usedPercent": 100.0,
                    "resetsAt": NOW + 24 * HOUR_MS,
                    "readingPending": true
                }],
                "plan": {"dailyTargetPercent": 20.0, "todayUsedPercent": 2.0, "aheadPercent": -18.0}
            }]
        });
        assert!(matches!(
            row_verdict_at(Some(&pending), &pending["agents"][0], NOW),
            QuotaVerdict::Unknown { .. }
        ));
        assert_eq!(
            quota_pacing_candidate(Some(&pending), "codex", NOW),
            PaceCandidate::neutral()
        );

        let past_reset = json!({
            "agents": [{
                "agent": "codex",
                "status": "ok",
                "periods": [{
                    "label": "Weekly",
                    "scope": "blocking",
                    "remainingPercent": 0.0,
                    "usedPercent": 100.0,
                    "resetsAt": NOW - 1000
                }],
                "plan": {"dailyTargetPercent": 20.0, "todayUsedPercent": 25.0, "aheadPercent": 20.0}
            }]
        });
        assert!(matches!(
            row_verdict_at(Some(&past_reset), &past_reset["agents"][0], NOW),
            QuotaVerdict::Unknown { .. }
        ));
        assert_eq!(
            quota_pacing_candidate(Some(&past_reset), "codex", NOW),
            PaceCandidate::neutral()
        );
    }

    #[test]
    fn compact_view_uses_one_consistent_row_and_earliest_runout() {
        let view = json!({
            "fromCache": true,
            "stale": false,
            "agents": [
                {
                    "agent": "claude",
                    "account": "one",
                    "status": "ok",
                    "verdict": "exhausted",
                    "resetsAt": NOW + 3 * HOUR_MS,
                    "periods": [{
                        "label": "Weekly",
                        "scope": "blocking",
                        "usedPercent": 100.0,
                        "remainingPercent": 0.0,
                        "exhausted": true,
                        "resetsAt": NOW + 3 * HOUR_MS
                    }]
                },
                {
                    "agent": "claude",
                    "account": "two",
                    "status": "ok",
                    "verdict": "available",
                    "periods": [
                        {
                            "label": "Weekly",
                            "scope": "blocking",
                            "usedPercent": 40.0,
                            "remainingPercent": 60.0,
                            "resetsAt": NOW + 96 * HOUR_MS,
                            "pace": {"runsOutBeforeReset": true, "estimatedRemainingMs": 20 * HOUR_MS}
                        },
                        {
                            "label": "5h",
                            "scope": "blocking",
                            "usedPercent": 80.0,
                            "remainingPercent": 20.0,
                            "resetsAt": NOW + 4 * HOUR_MS,
                            "pace": {"runsOutBeforeReset": true, "estimatedRemainingMs": 2 * HOUR_MS}
                        }
                    ],
                    "plan": {"dailyTargetPercent": 15.0, "todayUsedPercent": 5.0, "todayLeftPercent": 10.0, "aheadPercent": -10.0}
                }
            ]
        });
        let compact = compact_quota_view(&view, DispatchOrderMode::Auto, &[], NOW);
        let line = compact["agents"][0].as_str().unwrap();
        assert!(line.contains("claude: ok"), "{line}");
        assert!(line.contains("today 10% left"), "{line}");
        assert!(line.contains("runs out in 2h"), "{line}");
        assert!(!line.contains("resets in 3h"), "{line}");
    }
}

#[cfg(test)]
mod previous_period_dispatch_tests {
    use super::*;

    #[test]
    fn history_changes_preference_but_preserves_eligibility() {
        let now = 1_800_000_000_000_i64;
        let row = json!({
            "status": "ok",
            "periods": [{
                "label": "Session", "scope": "blocking", "remainingPercent": 90.0,
                "exhausted": false,
                "resetsAt": now + 2 * HOUR_MS,
                "pace": {
                    "basis": "previousPeriods",
                    "runsOutBeforeReset": true,
                    "runsOutAt": now + HOUR_MS / 2,
                    "currentPeriodCorroborated": false,
                }
            }]
        });
        let candidate = quota_pacing_candidate_for_row(None, "codex", &row, now);
        assert!(candidate.historical_runout_risk);
        assert!(PaceCandidate::neutral().sort_key(1) < candidate.sort_key(0));
        assert!(matches!(
            row_verdict_at(None, &row, now),
            QuotaVerdict::Available { .. }
        ));
        // Earlier periods of an unknown account change no order.
        let mut unknown = row;
        unknown["periods"][0]["pace"]["accountVerified"] = json!(false);
        let candidate = quota_pacing_candidate_for_row(None, "codex", &unknown, now);
        assert!(!candidate.historical_runout_risk);
    }
}
