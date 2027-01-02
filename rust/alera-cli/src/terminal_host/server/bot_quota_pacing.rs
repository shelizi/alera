//! Quota-paced ranking for `DispatchOrderMode::Auto`, effective order previews
//! for settings, and compact one-line quota status summaries for receipts and
//! overview replies.
use super::ServerActor;
use crate::agent_quota::{agent_quota_verdict, is_weekly_period, QuotaVerdict};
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
    pub(super) over_note: Option<String>,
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

    pub(super) fn selection_reason(&self, mode: DispatchOrderMode) -> String {
        if mode == DispatchOrderMode::Manual {
            return "first available in manual list order".to_string();
        }
        match self.reason_kind {
            "behindSoonReset" => match (self.reason_percent, self.resets_in_hours) {
                (Some(pct), Some(hours)) => {
                    format!("{pct}% behind pace, resets in {hours}h")
                }
                (_, Some(hours)) => format!("behind daily target, resets in {hours}h"),
                _ => "behind pace and resetting soon".to_string(),
            },
            "overDailyTarget" => match self.over_today_percent {
                Some(over) => format!(
                    "only eligible Agent available ({} over today's target)",
                    fmt_pct(over)
                ),
                None => "only eligible Agent available (over today's target)".to_string(),
            },
            "ahead" => match self.reason_percent {
                Some(pct) => format!("only eligible Agent available ({pct}% ahead of pace)"),
                None => "only eligible Agent available (ahead of pace)".to_string(),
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

fn evaluate_row(canonical_agent: &str, row: &Value, now_ms: i64) -> Option<PaceCandidate> {
    let plan = row.get("plan")?.as_object()?;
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

    let over_note = match (tier, over_today_percent, today_used, daily_target, ahead) {
        (PaceTier::OverDailyTarget, Some(over), Some(used), Some(target), _) => Some(format!(
            "{canonical_agent} is {} over today's target ({}/{}); dispatched because no other eligible Agent was available.",
            fmt_pct(over),
            fmt_pct(used),
            fmt_pct(target)
        )),
        (PaceTier::OverDailyTarget, None, _, _, Some(a)) if a >= PACE_TOLERANCE_PERCENT => {
            Some(format!(
                "{canonical_agent} is {} ahead of weekly pace; dispatched because no other eligible Agent was available.",
                fmt_pct(a)
            ))
        }
        _ => None,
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
            let exhausted = canonical.is_some_and(|agent| {
                view.is_some_and(|v| {
                    matches!(
                        agent_quota_verdict(v, agent),
                        QuotaVerdict::Exhausted { .. }
                    )
                })
            });
            let candidate = canonical
                .map(|agent| quota_pacing_candidate(view, agent, now_ms))
                .unwrap_or_else(PaceCandidate::neutral);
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
            .selection_reason(DispatchOrderMode::Auto)
            .contains("18% ahead of pace"));
        assert_eq!(
            codex.selection_reason(DispatchOrderMode::Manual),
            "first available in manual list order"
        );
    }
}
