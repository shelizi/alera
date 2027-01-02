//! Tells the lead when an Agent has quota again. A period counts as reset only
//! after a new reading shows it, which may be before the stated time. `bot_quota_recovery.rs` is about something
//! else: it lets a worker that stopped at its quota go on.
use super::bot_quota_thresholds::{
    format_remaining_percent, format_reset_time, QuotaReminderInput,
};
use super::bot_wake_message::line;
use super::host_service_agent_quota::AGENT_QUOTA_CACHE_TTL;
use super::ServerActor;
use crate::agent_quota::quota_can_be_read;
use alera_core::agent_descriptor::canonical_agent_id;
use alera_core::runtime::{
    BotQuotaPauseKind, NewQuotaRecoveryAlert, QuotaPauseReset, QuotaPeriodCycle, QuotaPeriodKey,
    QuotaRecoveryWatch, WorkspaceTabRecord,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

/// A period with more left than this was hardly used, so its reset is no news.
const HARDLY_USED_ABOVE: f64 = 75.0;
/// Less than this is rounding of the provider and no reset.
const RISE: f64 = 2.0;
/// A different reset time and an almost full limit distinguish reset credits
/// from a gradual recovery.
const EARLY_FULL: f64 = 95.0;
/// The minimum rise in one reading for an early reset.
const EARLY_RISE: f64 = 25.0;
/// A nearly empty quota can show a reset before the provider updates its time.
const USED_UP_BELOW: f64 = 1.0;
/// Two reset times this close are the same reset.
const SAME_RESET_MS: i64 = 2 * 60_000;
const ROLLING_WATCH: i64 = 0;
const ROLLING_LOW: f64 = 10.0;
pub(super) const ROLLING_USABLE: f64 = 25.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AccountQuotaState {
    /// A readable reading taken strictly after `since` shows the account can work.
    Recovered { read_at: DateTime<Utc> },
    /// A readable reading shows the account is still exhausted or below rolling usable threshold.
    StillExhausted,
    /// No unambiguous readable reading for this account (disabled, unknown, stale, estimated,
    /// multi-account without identity, or a pre-stop available reading).
    Unreadable,
}

/// Resolves the account key used by `botQuotaAccountResumes` and quota cache matching.
/// Returns `None` when multiple accounts exist and the tab does not identify one.
pub(super) fn resolve_worker_account_key(
    tab: Option<&WorkspaceTabRecord>,
    agent: &str,
    view: &Value,
) -> Option<String> {
    if agent == "agy" {
        let pinned = tab
            .and_then(|t| t.payload.get("agyAccountId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty());
        return Some(pinned.unwrap_or("default").to_owned());
    }
    let rows: Vec<&Value> = view["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["agent"].as_str() == Some(agent))
        .collect();
    if rows.len() == 1 {
        return Some(account_of(rows[0]).0);
    }
    if rows.is_empty() {
        return Some("default".to_owned());
    }
    // Multiple accounts exist: only match if the tab carries an explicit accountId.
    let explicit = tab
        .and_then(|t| {
            t.payload
                .get("accountId")
                .or_else(|| t.payload.get("codexAccountId"))
                .or_else(|| t.payload.get("claudeAccountId"))
        })
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())?;
    rows.iter()
        .map(|row| account_of(row).0)
        .find(|key| key == explicit)
}

/// Evaluates whether the worker's account quota has recovered strictly after `since`,
/// reusing `is_readable`, `account_of`, `deciding_periods`, and `ROLLING_USABLE`.
/// An exhausted reading taken before `resets_at` (or without a timestamp) is treated
/// as `Unreadable` once `resets_at` has passed so stale data cannot block forever.
pub(super) fn account_quota_state(
    view: &Value,
    agent: &str,
    account_key: Option<&str>,
    since: DateTime<Utc>,
    resets_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    fallback_read_at: Option<DateTime<Utc>>,
) -> AccountQuotaState {
    let rows: Vec<&Value> = view["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["agent"].as_str() == Some(agent))
        .collect();
    let matched = match account_key {
        Some(key) => rows.into_iter().find(|row| account_of(row).0 == key),
        None if rows.len() == 1 => Some(rows[0]),
        None => None,
    };
    let Some(row) = matched.filter(|row| is_readable(row)) else {
        return AccountQuotaState::Unreadable;
    };
    let (periods, can_work) = deciding_periods(row);
    let rolling_ok = periods
        .iter()
        .all(|(period, left)| period["rolling"] != true || *left >= ROLLING_USABLE);
    let read_at = row["fetchedAt"]
        .as_i64()
        .and_then(DateTime::from_timestamp_millis)
        .or(fallback_read_at);
    if !can_work || !rolling_ok {
        let expired_for_reset = resets_at.is_some_and(|reset| now >= reset)
            && read_at.is_none_or(|at| at < resets_at.unwrap_or(now));
        return if expired_for_reset {
            AccountQuotaState::Unreadable
        } else {
            AccountQuotaState::StillExhausted
        };
    }
    match read_at {
        Some(at) if at > since => AccountQuotaState::Recovered { read_at: at },
        _ => AccountQuotaState::Unreadable,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Recovery {
    None,
    Reset,
    EarlyReset,
    EarlyResetWithoutTime,
    Rolling,
}
/// Providers need a moment after the reset until they report it.
const READ_AFTER_RESET: Duration = Duration::minutes(1);
/// Resets close together share a reading.
const READ_APART: Duration = Duration::minutes(5);
/// A reading that has not come by then has failed.
const READ_TAKES: Duration = Duration::minutes(5);
/// A rate limit shorter than this is no quota that the lead plans with.
const LONG_RATE_LIMIT: Duration = Duration::minutes(30);

pub(super) fn is_used(cycle: &QuotaPeriodCycle) -> bool {
    cycle.lowest_remaining <= HARDLY_USED_ABOVE
}

fn time(ms: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(ms).unwrap_or(DateTime::<Utc>::MAX_UTC)
}

/// When to read the quotas next. A reset that lies after the last reading is
/// read soon after it, and only once: later attempts keep the usual distance.
pub(super) fn next_quota_read(
    now: DateTime<Utc>,
    read_at: Option<DateTime<Utc>>,
    attempted_at: Option<DateTime<Utc>>,
    resets: &[i64],
) -> DateTime<Utc> {
    // A clock that was set back must not stop the readings.
    let attempted_at = attempted_at.filter(|at| *at <= now);
    let Some(last) = read_at.max(attempted_at) else {
        return now;
    };
    let usual = last + Duration::from_std(AGENT_QUOTA_CACHE_TTL).unwrap_or(Duration::minutes(15));
    resets
        .iter()
        .filter_map(|ms| DateTime::from_timestamp_millis(*ms))
        .map(|at| at + READ_AFTER_RESET)
        .filter(|due| *due > last)
        .min()
        .map_or(usual, |due| usual.min(due.max(last + READ_APART)))
}

/// Where a period is after a reading, and whether the reading shows that a
/// period that was used has been reset.
fn after_reading(
    known: Option<QuotaPeriodCycle>,
    resets_at: Option<i64>,
    remaining: f64,
    read_at: DateTime<Utc>,
) -> (Option<QuotaPeriodCycle>, Recovery) {
    let begins = resets_at.map(|resets_at| QuotaPeriodCycle {
        resets_at,
        lowest_remaining: remaining,
        last_remaining: Some(remaining),
    });
    let Some(known) = known.filter(|known| known.resets_at != ROLLING_WATCH) else {
        return (begins, Recovery::None);
    };
    let reached = read_at >= time(known.resets_at);
    let rose = remaining > known.lowest_remaining + RISE;
    let another = resets_at.is_some_and(|at| at.abs_diff(known.resets_at) > SAME_RESET_MS as u64);
    let previous = known.last_remaining.unwrap_or(known.lowest_remaining);
    if !reached && remaining >= previous + EARLY_RISE {
        if another && is_used(&known) && remaining >= EARLY_FULL {
            return (begins, Recovery::EarlyReset);
        }
        if !another {
            if previous < USED_UP_BELOW {
                // Start the new cycle now so updating its timestamp cannot
                // report the same recovery a second time.
                return (
                    Some(QuotaPeriodCycle {
                        lowest_remaining: remaining,
                        last_remaining: Some(remaining),
                        ..known
                    }),
                    Recovery::EarlyResetWithoutTime,
                );
            }
            if is_used(&known) && remaining >= EARLY_FULL {
                // Keep the comparison reading until the timestamp confirms
                // the rollover. A full reading can arrive before that time.
                return (Some(known), Recovery::None);
            }
        }
    }
    if reached && rose {
        let recovery = if is_used(&known) {
            Recovery::Reset
        } else {
            Recovery::None
        };
        return (begins, recovery);
    }
    // Track a fixed cycle's lowest point even while the provider moves its
    // timestamp a little. A genuinely different window starts a fresh cycle.
    if another {
        return (begins, Recovery::None);
    }
    (
        Some(QuotaPeriodCycle {
            lowest_remaining: known.lowest_remaining.min(remaining),
            last_remaining: Some(remaining),
            ..known
        }),
        Recovery::None,
    )
}

fn rolling_recovery(
    known: Option<QuotaPeriodCycle>,
    remaining: f64,
) -> (Option<QuotaPeriodCycle>, Recovery) {
    let armed = remaining < ROLLING_LOW
        || known.is_some_and(|known| {
            known.resets_at == ROLLING_WATCH && known.lowest_remaining < ROLLING_LOW
        });
    let keep = |left| {
        Some(QuotaPeriodCycle {
            resets_at: ROLLING_WATCH,
            lowest_remaining: left,
            last_remaining: Some(remaining),
        })
    };
    if armed && remaining >= ROLLING_USABLE {
        (keep(remaining), Recovery::Rolling)
    } else if armed {
        (keep(0.0), Recovery::None)
    } else {
        (None, Recovery::None)
    }
}

pub(super) fn is_readable(row: &Value) -> bool {
    row["status"] == "ok" && row["estimated"] != true
}

/// The account as the store knows it and as the lead reads it. Accounts whose
/// name is not shown are told apart by their place.
pub(super) fn account_of(row: &Value) -> (String, Option<String>) {
    if let Some(name) = row["account"].as_str() {
        return (name.to_owned(), Some(line(name)));
    }
    match row["accountIndex"].as_i64() {
        Some(index) => (format!("#{index}"), Some(format!("account {index}"))),
        None => ("default".to_owned(), None),
    }
}

fn percent_left(period: &Value) -> Option<f64> {
    period["remainingPercent"]
        .as_f64()
        .filter(|left| left.is_finite() && (0.0..=100.0).contains(left))
}

fn with_scope<'a>(periods: &'a [Value], scope: &str) -> Vec<(&'a Value, f64)> {
    periods
        .iter()
        .filter(|period| period["scope"] == scope)
        .filter_map(|period| Some((period, percent_left(period)?)))
        .collect()
}

/// The periods that decide whether the Agent can work. Limits of single models
/// count only where the provider reports nothing else, and then a used up one
/// hides the others, because it may be the one that matters.
pub(super) fn deciding_periods(row: &Value) -> (Vec<(&Value, f64)>, bool) {
    let all = row["periods"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let available = row["verdict"] == "available";
    let blocking = with_scope(all, "blocking");
    if !blocking.is_empty() {
        return (blocking, available);
    }
    let models = with_scope(all, "model");
    let free = models.iter().all(|(period, _)| period["exhausted"] != true);
    (models, available && free)
}

fn recovered_body(
    agent: &str,
    account: Option<&str>,
    period: &Value,
    remaining: f64,
    recovery: Recovery,
    can_work: bool,
) -> String {
    let owner = account.map_or_else(|| agent.to_owned(), |name| format!("{agent} ({name})"));
    let message = match (recovery, can_work) {
        (Recovery::EarlyReset | Recovery::EarlyResetWithoutTime, true) => {
            "has quota again and can take work (reset early)"
        }
        (Recovery::EarlyReset | Recovery::EarlyResetWithoutTime, false) => {
            "has quota again (reset early); another period still limits work"
        }
        (Recovery::Rolling, _) => "has recovered part of its rolling quota",
        (_, true) => "has quota again and can take work (scheduled reset)",
        (_, false) => "has quota again (scheduled reset); another period still limits work",
    };
    let reset_time = if recovery == Recovery::EarlyResetWithoutTime {
        "unknown".to_owned()
    } else {
        format_reset_time(period)
    };
    format!(
        "- Agent: {owner} {message}\n  Period: {}\n  Remaining: {}\n  Next reset: {}",
        line(period["label"].as_str().unwrap_or("Quota")),
        format_remaining_percent(remaining),
        reset_time,
    )
}

fn unconfirmed_body(agent: &str, resets_at: i64) -> String {
    format!(
        "- Agent: {agent} may have quota again, but this is not confirmed\n  Its stated reset time has passed: {}\n  Alera could not read its quota. Check it before you rely on it.",
        time(resets_at).to_rfc3339(),
    )
}

fn worth_waiting_for(pause: &QuotaPauseReset, now: DateTime<Utc>) -> bool {
    pause.resets_at > now
        && (pause.kind == BotQuotaPauseKind::QuotaExhausted
            || pause.resets_at - pause.stopped_at >= LONG_RATE_LIMIT)
}

impl ServerActor {
    pub(super) fn quotas_read_at(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let (at, _, _) = self.agent_quota_cache.as_ref()?;
        Some(now - Duration::from_std(at.elapsed()).ok()?)
    }

    #[cfg(test)]
    pub(super) async fn evaluate_quota_recoveries(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        match self.quota_reminder_input().await? {
            Some(input) => self.evaluate_quota_recoveries_from(&input, now).await,
            None => Ok(None),
        }
    }

    /// Follows the periods through their resets and queues what the lead has
    /// to hear. It only looks at the readings that are there. Returns when to
    /// look again if a reset is waited for that no reading will show.
    pub(super) async fn evaluate_quota_recoveries_from(
        &self,
        input: &QuotaReminderInput,
        now: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        let QuotaReminderInput { lead, chat, view } = input;
        let rows = view["agents"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut watches = self.runtime_store.quota_recovery_watches().await?;
        self.watch_quota_pauses(&mut watches, now).await?;
        let read_at = self.quotas_read_at(now);
        let waiting = self.runtime_store.queued_quota_threshold_alerts().await?;
        let waiting = waiting.iter().any(|alert| alert.is_recovery());
        let mut queued = 0;
        for row in rows.iter().filter(|row| is_readable(row)) {
            let Some(agent) = row["agent"].as_str() else {
                continue;
            };
            let row_read_at = row["fetchedAt"]
                .as_i64()
                .and_then(DateTime::from_timestamp_millis)
                .or(read_at);
            let Some(row_read_at) = row_read_at else {
                continue;
            };
            if waiting && !matches!(agent, "codex" | "agy") && !deciding_periods(row).1 {
                self.runtime_store
                    .drop_queued_quota_recoveries(agent, &account_of(row).0)
                    .await?;
            }
            queued += self
                .follow_quota_row(agent, row, row_read_at, &watches, (lead, chat), now)
                .await?;
        }
        let (told, next) = self
            .tell_unread_quota_resets(rows, &watches, read_at, (lead, chat), now)
            .await?;
        if queued + told > 0 {
            self.notice_bot_work(lead);
        }
        Ok(next)
    }

    async fn follow_quota_row(
        &self,
        agent: &str,
        row: &Value,
        read_at: DateTime<Utc>,
        watches: &[QuotaRecoveryWatch],
        (lead, chat): (&str, &str),
        now: DateTime<Utc>,
    ) -> Result<usize> {
        let store = &self.runtime_store;
        let (account_key, account) = account_of(row);
        let (periods, can_work) = deciding_periods(row);
        let mut queued = 0;
        for (period, remaining) in periods {
            let key = QuotaPeriodKey {
                agent: agent.to_owned(),
                account_key: account_key.clone(),
                period_label: period["label"].as_str().unwrap_or("Quota").to_owned(),
            };
            let known = watches
                .iter()
                .find(|watch| watch.key == key)
                .map(|watch| watch.cycle);
            let resets_at = period["resetsAt"].as_i64();
            if period["readingPending"] == true {
                continue;
            }
            let (cycle, recovered) = if period["rolling"] == true {
                rolling_recovery(known, remaining)
            } else {
                after_reading(known, resets_at, remaining, read_at)
            };
            if cycle == known {
                continue;
            }
            let body = recovered_body(
                agent,
                account.as_deref(),
                period,
                remaining,
                recovered,
                can_work,
            );
            // Codex resets and rolling replenishment are worth reporting even
            // when another period still limits the Agent.
            let alert = known
                .filter(|_| {
                    recovered != Recovery::None
                        && (can_work || agent == "codex" || recovered == Recovery::Rolling)
                })
                .map(|known| NewQuotaRecoveryAlert {
                    bot_id: lead,
                    chat_id: chat,
                    // An early reset must not take the place of the one at
                    // the stated time, which is told as well.
                    reset_at: if recovered == Recovery::Rolling {
                        read_at.timestamp_millis()
                    } else {
                        known.resets_at.min(read_at.timestamp_millis())
                    },
                    body: &body,
                });
            if store.save_quota_recovery(&key, cycle, alert, now).await? {
                queued += 1;
            }
        }
        Ok(queued)
    }

    /// Keeps the reset times that stopped Agents showed, because the pause is
    /// gone as soon as the work goes on or is accepted.
    async fn watch_quota_pauses(
        &self,
        watches: &mut Vec<QuotaRecoveryWatch>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        for pause in self.runtime_store.open_quota_pause_resets().await? {
            let Some(agent) = canonical_agent_id(&pause.agent_type) else {
                continue;
            };
            if !worth_waiting_for(&pause, now) {
                continue;
            }
            let key = QuotaPeriodKey {
                agent: agent.to_owned(),
                account_key: String::new(),
                period_label: QuotaPeriodKey::UNCONFIRMED_RESET.to_owned(),
            };
            let resets_at = pause.resets_at.timestamp_millis();
            let known = watches.iter().position(|watch| watch.key == key);
            if known.is_some_and(|at| watches[at].cycle.resets_at >= resets_at) {
                continue;
            }
            let cycle = QuotaPeriodCycle {
                resets_at,
                lowest_remaining: 0.0,
                last_remaining: None,
            };
            self.runtime_store
                .save_quota_recovery(&key, Some(cycle), None, now)
                .await?;
            match known {
                Some(at) => watches[at].cycle = cycle,
                None => watches.push(QuotaRecoveryWatch { key, cycle }),
            }
        }
        Ok(())
    }

    /// For Agents whose quota cannot be read, the time is all there is.
    async fn tell_unread_quota_resets(
        &self,
        rows: &[Value],
        watches: &[QuotaRecoveryWatch],
        read_at: Option<DateTime<Utc>>,
        (lead, chat): (&str, &str),
        now: DateTime<Utc>,
    ) -> Result<(usize, Option<DateTime<Utc>>)> {
        let mut queued = 0;
        let mut next: Option<DateTime<Utc>> = None;
        let mut look_at = |at: DateTime<Utc>| next = Some(next.map_or(at, |known| known.min(at)));
        for watch in watches
            .iter()
            .filter(|w| w.key.period_label == QuotaPeriodKey::UNCONFIRMED_RESET)
        {
            let due = time(watch.cycle.resets_at) + READ_AFTER_RESET;
            if due > now {
                look_at(due);
                continue;
            }
            let agent = watch.key.agent.as_str();
            let settings = self.runtime_store.agent_quota_settings().await?;
            if quota_can_be_read(agent, &settings.enabled_providers) {
                let failed = self
                    .bot_wakes
                    .quota_refresh_attempted_at
                    .is_some_and(|at| at >= due && now - at >= READ_TAKES);
                if !failed && read_at.is_none_or(|at| at < due) {
                    look_at(now + READ_TAKES);
                    continue;
                }
            }
            let mut own = rows
                .iter()
                .filter(|row| row["agent"] == json!(agent))
                .peekable();
            // What could be read has been told by its periods already.
            let known = own.peek().is_some() && own.all(is_readable);
            let body = unconfirmed_body(agent, watch.cycle.resets_at);
            let alert = (!known).then_some(NewQuotaRecoveryAlert {
                bot_id: lead,
                chat_id: chat,
                reset_at: watch.cycle.resets_at,
                body: &body,
            });
            if self
                .runtime_store
                .save_quota_recovery(&watch.key, None, alert, now)
                .await?
            {
                queued += 1;
            }
        }
        Ok((queued, next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minutes: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap() + Duration::minutes(minutes)
    }

    fn ms(minutes: i64) -> i64 {
        at(minutes).timestamp_millis()
    }

    fn cycle(resets_in: i64, lowest_remaining: f64) -> Option<QuotaPeriodCycle> {
        Some(QuotaPeriodCycle {
            resets_at: ms(resets_in),
            lowest_remaining,
            last_remaining: Some(lowest_remaining),
        })
    }

    #[test]
    fn fixed_quota_recovery_requires_a_reading() {
        let known = cycle(60, 5.0);
        assert_eq!(
            after_reading(known, Some(ms(60)), 5.0, at(61)),
            (known, Recovery::None)
        );
        assert_eq!(
            after_reading(known, Some(ms(360)), 100.0, at(61)),
            (cycle(360, 100.0), Recovery::Reset)
        );
        assert_eq!(
            after_reading(known, None, 100.0, at(61)),
            (None, Recovery::Reset)
        );
        assert_eq!(
            after_reading(cycle(60, 90.0), Some(ms(360)), 100.0, at(61)),
            (cycle(360, 100.0), Recovery::None)
        );
    }

    #[test]
    fn codex_reset_credit_is_reported_before_the_former_reset_only_once() {
        let before = DateTime::parse_from_rfc3339("2027-01-06T09:52:00+08:00")
            .unwrap()
            .timestamp_millis();
        let renewed = DateTime::parse_from_rfc3339("2027-01-08T09:20:00+08:00")
            .unwrap()
            .timestamp_millis();
        let observed = DateTime::parse_from_rfc3339("2027-01-01T09:27:00+08:00")
            .unwrap()
            .with_timezone(&Utc);
        let known = Some(QuotaPeriodCycle {
            resets_at: before,
            lowest_remaining: 19.0,
            last_remaining: Some(19.0),
        });
        let (next, event) = after_reading(known, Some(renewed), 100.0, observed);
        assert_eq!(event, Recovery::EarlyReset);
        assert_eq!(
            after_reading(next, Some(renewed), 100.0, observed),
            (next, Recovery::None)
        );
        assert_eq!(
            after_reading(known, Some(renewed), 93.0, observed).1,
            Recovery::None
        );
        let gradually = known.map(|cycle| QuotaPeriodCycle {
            last_remaining: Some(90.0),
            ..cycle
        });
        assert_eq!(
            after_reading(gradually, Some(renewed), 97.0, observed).1,
            Recovery::None
        );
    }

    #[test]
    fn a_used_up_quota_can_reset_before_the_provider_updates_its_time() {
        for reported_time in [None, Some(ms(60))] {
            let (next, recovery) = after_reading(cycle(60, 0.5), reported_time, 100.0, at(20));
            assert_eq!(recovery, Recovery::EarlyResetWithoutTime);
            assert_eq!(next, cycle(60, 100.0));
            let (next, recovery) = after_reading(next, reported_time, 100.0, at(21));
            assert_eq!(recovery, Recovery::None);
            assert_eq!(
                after_reading(next, Some(ms(360)), 100.0, at(22)),
                (cycle(360, 100.0), Recovery::None)
            );
        }
    }

    #[test]
    fn a_partly_used_quota_keeps_its_reset_evidence_until_the_new_time_arrives() {
        for reported_time in [None, Some(ms(60))] {
            let known = cycle(60, 19.0);
            let (pending, recovery) = after_reading(known, reported_time, 100.0, at(20));
            assert_eq!((pending, recovery), (known, Recovery::None));
            let (next, recovery) = after_reading(pending, Some(ms(360)), 100.0, at(21));
            assert_eq!((next, recovery), (cycle(360, 100.0), Recovery::EarlyReset));
            assert_eq!(
                after_reading(next, Some(ms(360)), 100.0, at(22)),
                (next, Recovery::None)
            );
        }
    }

    #[test]
    fn rolling_recovery_rearms_only_after_dropping_below_ten() {
        let (armed, event) = rolling_recovery(None, 9.0);
        assert_eq!(event, Recovery::None);
        let (armed, event) = rolling_recovery(armed, 24.0);
        assert_eq!(event, Recovery::None);
        let (free, event) = rolling_recovery(armed, 25.0);
        assert_eq!(event, Recovery::Rolling);
        let (free, event) = rolling_recovery(free, 35.0);
        assert_eq!(event, Recovery::None);
        let (armed, event) = rolling_recovery(free, 4.0);
        assert_eq!(event, Recovery::None);
        assert_eq!(rolling_recovery(armed, 30.0).1, Recovery::Rolling);
    }

    #[test]
    fn a_reset_is_read_once_and_failures_wait_the_usual_time() {
        assert_eq!(next_quota_read(at(0), None, None, &[]), at(0));
        assert_eq!(next_quota_read(at(1), Some(at(0)), None, &[]), at(15));
        assert_eq!(next_quota_read(at(1), Some(at(0)), None, &[ms(7)]), at(8));
        // Shortly after a reading it waits a little.
        assert_eq!(next_quota_read(at(1), Some(at(0)), None, &[ms(1)]), at(5));
        // Tried after the reset, with or without success.
        assert_eq!(
            next_quota_read(at(9), Some(at(0)), Some(at(8)), &[ms(7)]),
            at(23)
        );
        assert_eq!(next_quota_read(at(9), Some(at(8)), None, &[ms(7)]), at(23));
        assert_eq!(next_quota_read(at(9), None, Some(at(99)), &[]), at(9));
    }

    #[test]
    fn a_used_up_model_group_hides_the_others() {
        let period = |scope: &str, left: f64| json!({"label": "x", "scope": scope, "remainingPercent": left, "exhausted": left <= 0.0});
        let row = |periods: Value| json!({"verdict": "available", "periods": periods});
        let both = row(json!([period("blocking", 50.0), period("model", 0.0)]));
        let (periods, can_work) = deciding_periods(&both);
        assert_eq!((periods.len(), can_work), (1, true));
        let models = row(json!([period("model", 50.0), period("model", 0.0)]));
        assert!(!deciding_periods(&models).1);
    }

    #[test]
    fn account_quota_state_distinguishes_recovered_exhausted_stale_and_ambiguous_accounts() {
        let stop = at(10);
        let recovered_view = json!({
            "agents": [{
                "agent": "codex",
                "status": "ok",
                "verdict": "available",
                "fetchedAt": ms(15),
                "periods": [{"label": "5h", "scope": "blocking", "remainingPercent": 80.0, "exhausted": false}]
            }]
        });
        assert_eq!(
            account_quota_state(
                &recovered_view,
                "codex",
                Some("default"),
                stop,
                Some(at(60)),
                at(20),
                None,
            ),
            AccountQuotaState::Recovered { read_at: at(15) }
        );
        // Pre-stop reading does not count as recovery.
        let pre_stop_view = json!({
            "agents": [{
                "agent": "codex",
                "status": "ok",
                "verdict": "available",
                "fetchedAt": ms(5),
                "periods": [{"label": "5h", "scope": "blocking", "remainingPercent": 80.0, "exhausted": false}]
            }]
        });
        assert_eq!(
            account_quota_state(
                &pre_stop_view,
                "codex",
                Some("default"),
                stop,
                Some(at(60)),
                at(20),
                None,
            ),
            AccountQuotaState::Unreadable
        );
        // Still exhausted with a post-reset reading even after reset time.
        let exhausted_view = json!({
            "agents": [{
                "agent": "codex",
                "status": "ok",
                "verdict": "exhausted",
                "fetchedAt": ms(70),
                "periods": [{"label": "5h", "scope": "blocking", "remainingPercent": 0.0, "exhausted": true}]
            }]
        });
        assert_eq!(
            account_quota_state(
                &exhausted_view,
                "codex",
                Some("default"),
                stop,
                Some(at(60)),
                at(75),
                None,
            ),
            AccountQuotaState::StillExhausted
        );
        // Exhausted reading taken BEFORE resetsAt becomes Unreadable once resetsAt has passed.
        let pre_reset_exhausted = json!({
            "agents": [{
                "agent": "codex",
                "status": "ok",
                "verdict": "exhausted",
                "fetchedAt": ms(50),
                "periods": [{"label": "5h", "scope": "blocking", "remainingPercent": 0.0, "exhausted": true}]
            }]
        });
        assert_eq!(
            account_quota_state(
                &pre_reset_exhausted,
                "codex",
                Some("default"),
                stop,
                Some(at(60)),
                at(65),
                None,
            ),
            AccountQuotaState::Unreadable
        );
        // Before resetsAt passes, the pre-reset exhausted reading still reports StillExhausted.
        assert_eq!(
            account_quota_state(
                &pre_reset_exhausted,
                "codex",
                Some("default"),
                stop,
                Some(at(60)),
                at(55),
                None,
            ),
            AccountQuotaState::StillExhausted
        );
        // Multiple accounts with unknown key must stay Unreadable.
        let multi = json!({
            "agents": [
                {"agent": "codex", "account": "a", "status": "ok", "verdict": "available", "fetchedAt": ms(15),
                 "periods": [{"label": "5h", "scope": "blocking", "remainingPercent": 80.0, "exhausted": false}]},
                {"agent": "codex", "account": "b", "status": "ok", "verdict": "exhausted", "fetchedAt": ms(15),
                 "periods": [{"label": "5h", "scope": "blocking", "remainingPercent": 0.0, "exhausted": true}]}
            ]
        });
        assert_eq!(
            account_quota_state(&multi, "codex", None, stop, None, at(20), None),
            AccountQuotaState::Unreadable
        );
        assert_eq!(
            account_quota_state(&multi, "codex", Some("a"), stop, None, at(20), None),
            AccountQuotaState::Recovered { read_at: at(15) }
        );
        assert_eq!(
            account_quota_state(&multi, "codex", Some("b"), stop, None, at(20), None),
            AccountQuotaState::StillExhausted
        );
    }
}

#[cfg(test)]
#[path = "bot_quota_recovered_tests.rs"]
mod bot_quota_recovered_tests;
