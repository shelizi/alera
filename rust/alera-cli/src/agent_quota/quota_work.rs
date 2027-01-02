// What pieces of work usually cost, so that the lead can tell how many more an
// Agent can take. The figures come from work that was measured, never from the
// kind of the task.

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

#[derive(Default)]
struct WorkKind {
    pieces: std::collections::BTreeMap<String, WorkPiece>,
}

/// All measured turns of one assignment.
#[derive(Clone, Copy, Default)]
struct WorkPiece {
    ended_at: i64,
    week: f64,
    session: Option<f64>,
    duration_ms: i64,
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

fn more_work(left: f64, each: Option<f64>) -> Option<i64> {
    let each = each.filter(|each| *each > 0.0)?;
    Some((left.max(0.0) / each).floor().min(MAX_MORE_WORK) as i64)
}

impl QuotaPaceHistory {
    pub(crate) fn add_measured_work(&mut self, work: impl IntoIterator<Item = MeasuredWork>) {
        self.work.extend(work);
        let surplus = self.work.len().saturating_sub(MAX_PACE_POINTS_PER_PERIOD);
        self.work.drain(..surplus);
    }

    /// Whether some account of the Agent was read at or after a time.
    pub(crate) fn was_read_after(&self, agent: &str, at: i64) -> bool {
        self.series.iter().any(|(key, points)| {
            key.agent == agent && points.last().is_some_and(|last| last.last_seen_at >= at)
        })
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

    /// The usual cost per model and thinking level, and how much more of it
    /// fits. `week_left` is what can still be used, `session_left` what the
    /// running five-hour period has left.
    fn work_kinds(
        &self,
        agent: &str,
        account: Option<&str>,
        now: i64,
        week_left: f64,
        session_left: Option<(f64, i64)>,
    ) -> Vec<Value> {
        let account = account.unwrap_or("default");
        let mut kinds: std::collections::BTreeMap<(Option<&str>, Option<&str>), WorkKind> =
            Default::default();
        let older_assignments: std::collections::HashSet<_> = self
            .work
            .iter()
            .filter(|work| {
                work.used.algorithm_version
                    != alera_core::runtime::WorkUse::CURRENT_ALGORITHM_VERSION
            })
            .map(|work| work.assignment_id.as_str())
            .collect();
        for work in &self.work {
            if older_assignments.contains(work.assignment_id.as_str()) {
                continue;
            }
            let Some(week) = work.used.week_percent else {
                continue;
            };
            if work.agent != agent || work.used.account_key.as_deref() != Some(account) {
                continue;
            }
            let kind = kinds
                .entry((work.used.model.as_deref(), work.used.effort.as_deref()))
                .or_default();
            let piece = kind.pieces.entry(work.assignment_id.clone()).or_default();
            piece.ended_at = piece.ended_at.max(work.ended_at);
            piece.week += week;
            piece.duration_ms = piece
                .duration_ms
                .saturating_add(work.ended_at.saturating_sub(work.started_at).max(0));
            if let Some(session) = work.used.session_percent {
                *piece.session.get_or_insert(0.0) += session;
            }
        }
        let mut kinds: Vec<_> = kinds
            .into_iter()
            .filter(|(_, kind)| kind.pieces.len() >= MIN_WORK_SAMPLES)
            .collect();
        kinds.sort_by_key(|(_, kind)| std::cmp::Reverse(kind.pieces.len()));
        kinds.truncate(MAX_WORK_KINDS);
        kinds
            .into_iter()
            .map(|((model, effort), kind)| {
                let pieces = kind.pieces.values();
                let week = recent_mean(
                    pieces.clone().map(|piece| (piece.ended_at, piece.week)),
                    now,
                );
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
                    "weekPercent": week.map(one_decimal),
                });
                if let Some(session) = session {
                    row["fiveHourPercent"] = json!(one_decimal(session));
                }
                if let Some(count) = more_work(week_left, week) {
                    row["moreUntilReset"] = json!(count);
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
                        if let (Some(time_count), Some(quota_count), Some(week_count)) = (
                            more_work((reset - now) as f64, duration),
                            more_work(left, measured_session),
                            more_work(week_left, week),
                        ) {
                            let quota_count = quota_count.min(week_count);
                            row["moreNow"] = json!(time_count.min(quota_count));
                            row["moreNowLimitedBy"] = json!(if time_count < quota_count {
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
        // The value before the work was still seen at minute 15.
        assert_eq!(
            rise(20, 40),
            Some(QuotaRise {
                from: NOW + 15 * MINUTE,
                until: NOW + 45 * MINUTE,
                percent: 5.0,
            })
        );
        assert_eq!(rise(5, 10).unwrap().percent, 0.0);
        // Not read again yet, or never before.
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
            // A second turn belongs to the same piece of work.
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

        // Overflow scales attributed shares down so total never exceeds week_used.
        let capped = history
            .usage_breakdown("claude", None, NOW - WEEK_MS, 7.0)
            .unwrap();
        assert_eq!(capped["leadPercent"], 2.0);
        assert_eq!(capped["workersPercent"], 5.0);
        assert_eq!(capped["otherPercent"], 0.0);

        // Without lead records, leadPercent is omitted instead of guessed as 0.
        let mut workers_only = QuotaPaceHistory::default();
        workers_only.add_measured_work([work("w2", "opus", Some(8.0))]);
        let only = workers_only
            .usage_breakdown("claude", None, NOW - WEEK_MS, 20.0)
            .unwrap();
        assert!(only.get("leadPercent").is_none());
        assert_eq!(only["workersPercent"], 8.0);
        assert_eq!(only["otherPercent"], 12.0);
    }
}
