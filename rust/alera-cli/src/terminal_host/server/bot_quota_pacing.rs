//! Paces auto-dispatch order against daily quota targets and formats compact
//! one-line quota status summaries for dispatch receipts and overview replies.
use super::room_requests::parse;
use super::ServerActor;
use crate::agent_quota::is_weekly_period;
use crate::terminal_host::host_error::{HostError, HostResult};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Agents behind pace and resetting within this window move ahead of normal ones.
const SOON_RESET_MS: i64 = 72 * 3_600_000;
const HOUR_MS: i64 = 3_600_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QuotaPacingRequest {
    enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PaceTier {
    BehindAndSoonReset,
    Normal,
    OverDailyTarget,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct PaceCandidate {
    pub(super) tier: PaceTier,
    pub(super) resets_at: i64,
    pub(super) over_today_percent: Option<f64>,
    pub(super) status_line: Option<String>,
    pub(super) over_note: Option<String>,
}

impl PaceCandidate {
    pub(super) fn neutral() -> Self {
        Self {
            tier: PaceTier::Normal,
            resets_at: i64::MAX,
            over_today_percent: None,
            status_line: None,
            over_note: None,
        }
    }

    pub(super) fn sort_key(&self, original_index: usize) -> (PaceTier, i64, usize) {
        let reset_key = if self.tier == PaceTier::BehindAndSoonReset {
            self.resets_at
        } else {
            i64::MAX
        };
        (self.tier, reset_key, original_index)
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
    if (rounded.fract()).abs() < f64::EPSILON {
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

fn evaluate_row(canonical_agent: &str, row: &Value, now_ms: i64) -> Option<PaceCandidate> {
    let plan = row.get("plan")?.as_object()?;
    let daily_target = plan.get("dailyTargetPercent").and_then(Value::as_f64);
    let today_used = plan.get("todayUsedPercent").and_then(Value::as_f64);
    let today_left = plan.get("todayLeftPercent").and_then(Value::as_f64);
    let ahead = plan.get("aheadPercent").and_then(Value::as_f64);
    let resets_at = weekly_reset_at(row);

    let over_today_percent = match (today_used, daily_target) {
        (Some(used), Some(target)) if used > target => Some(round_one(used - target)),
        _ => None,
    };
    let behind = ahead.is_some_and(|a| a < 0.0)
        || matches!((today_used, daily_target), (Some(u), Some(t)) if u < t);
    let resets_soon = resets_at.is_some_and(|at| at > now_ms && at - now_ms <= SOON_RESET_MS);

    let tier = if over_today_percent.is_some() {
        PaceTier::OverDailyTarget
    } else if behind && resets_soon {
        PaceTier::BehindAndSoonReset
    } else {
        PaceTier::Normal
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
                let hours = resets_at
                    .map(|at| ((at - now_ms).max(0) / HOUR_MS).max(1))
                    .unwrap_or(0);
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
        (None, Some(target)) => Some(format!("{canonical_agent}: target {}/day", fmt_pct(target))),
        _ => None,
    };

    let over_note = match (over_today_percent, today_used, daily_target) {
        (Some(over), Some(used), Some(target)) => Some(format!(
            "{canonical_agent} is {} over today's target ({}/{}); dispatched because no other eligible Agent was available.",
            fmt_pct(over),
            fmt_pct(used),
            fmt_pct(target)
        )),
        _ => None,
    };

    Some(PaceCandidate {
        tier,
        resets_at: resets_at.unwrap_or(i64::MAX),
        over_today_percent,
        status_line,
        over_note,
    })
}

/// Evaluates an Agent's best quota-paced account from a projected dispatch view.
pub(super) fn quota_pacing_candidate(
    view: Option<&Value>,
    canonical_agent: &str,
    now_ms: i64,
) -> PaceCandidate {
    let Some(rows) = view.and_then(|v| v["agents"].as_array()) else {
        return PaceCandidate::neutral();
    };
    rows.iter()
        .filter(|row| row["agent"].as_str() == Some(canonical_agent))
        .filter_map(|row| evaluate_row(canonical_agent, row, now_ms))
        .min_by_key(|candidate| (candidate.tier, candidate.resets_at))
        .unwrap_or_else(PaceCandidate::neutral)
}

/// Compact one-line summary across Agents with daily quota targets.
pub(super) fn overview_quota_pacing_line(view: &Value, now_ms: i64) -> Option<String> {
    let rows = view["agents"].as_array()?;
    let mut best: BTreeMap<String, PaceCandidate> = BTreeMap::new();
    for row in rows {
        let Some(agent) = row["agent"].as_str() else {
            continue;
        };
        let Some(candidate) = evaluate_row(agent, row, now_ms) else {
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

impl ServerActor {
    pub(super) async fn set_bot_quota_pacing(&self, payload: &Value) -> HostResult<Value> {
        let request: QuotaPacingRequest = parse(payload)?;
        self.runtime_store
            .set_bot_quota_pacing_enabled(request.enabled)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.notice_room(None);
        Ok(json!({"saved": true}))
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
                "resetsAt": NOW + resets_in_hours * HOUR_MS
            }],
            "plan": plan
        })
    }

    #[test]
    fn ranks_behind_and_soon_reset_before_normal_and_over_target_last() {
        let view = json!({
            "agents": [
                agent_row("codex", 100, 20.0, Some(24.0), 8.0),
                agent_row("claude", 48, 20.0, Some(8.0), -12.0),
                agent_row("grok", 12, 15.0, Some(5.0), -10.0),
                agent_row("cursor", 120, 15.0, Some(10.0), 2.0),
            ]
        });
        let order = ["codex", "cursor", "claude", "grok"];
        let mut ranked: Vec<_> = order
            .iter()
            .enumerate()
            .map(|(i, agent)| (*agent, quota_pacing_candidate(Some(&view), agent, NOW), i))
            .collect();
        ranked.sort_by_key(|(_, candidate, i)| candidate.sort_key(*i));
        let names: Vec<_> = ranked.iter().map(|(name, _, _)| *name).collect();
        assert_eq!(names, ["grok", "claude", "cursor", "codex"]);

        assert_eq!(
            ranked[0].1.status_line.as_deref(),
            Some("grok: 5%/15% today (behind, resets in 12h)")
        );
        assert_eq!(
            ranked[3].1.status_line.as_deref(),
            Some("codex: 24%/20% today (+4% over)")
        );
        assert!(ranked[3]
            .1
            .over_note
            .as_deref()
            .unwrap()
            .contains("4% over today's target"));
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
}
