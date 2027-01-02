//! Asks the lead to use up a weekly quota that would otherwise be lost at its
//! reset. The figures are the plan that `alera.list_agent_quotas` shows, and
//! the reminder goes out with the others about quotas.
use super::bot_quota_recovered::account_of;
use super::bot_quota_thresholds::{
    format_remaining_percent, format_reset_time, QuotaReminderInput,
};
use super::bot_wake_message::line;
use super::ServerActor;
use crate::agent_quota::is_weekly_period;
use alera_core::runtime::{NewQuotaUseUp, QuotaPeriodKey};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;

/// About one five-hour period. Less than that is within the error of the
/// estimate and is not worth a message.
const WORTH_USING: f64 = 10.0;
/// Work that starts later would hardly use anything before the reset.
const TOO_LATE: Duration = Duration::hours(1);
/// The last reminder leaves two or three five-hour periods.
const LAST_REMINDER: Duration = Duration::hours(12);
/// The first one comes early enough for what is left: one and a half times the
/// periods it takes, because not every one will be filled. A day is the least
/// that can be planned with, and more than three days ahead the pace says
/// little about the end of the week.
const SPARE_TIME: f64 = 1.5;
const EARLIEST: Duration = Duration::hours(72);
const LATEST: Duration = Duration::hours(24);
/// Without knowing what a five-hour period uses of the week.
const USUAL: Duration = Duration::hours(48);
/// The running five-hour period has nothing to give any more.
const PERIOD_NEARLY_USED: f64 = 10.0;

/// Which reminder is due: 1, 2 or none.
fn stage_due(plan: &Value, week_left: f64, time_left: Duration) -> Option<i64> {
    if plan["leftAtResetBasis"] == "previousPeriods"
        || plan["leftAtResetPercent"].as_f64()? < WORTH_USING
        || time_left < TOO_LATE
    {
        return None;
    }
    if time_left <= LAST_REMINDER {
        return Some(2);
    }
    let begins = plan["weekPerPeriodPercent"]
        .as_f64()
        .filter(|each| *each > 0.0)
        .map_or(USUAL, |each| {
            let minutes = week_left / each * 5.0 * 60.0 * SPARE_TIME;
            Duration::minutes(minutes.min(1e6) as i64).clamp(LATEST, EARLIEST)
        });
    (time_left <= begins).then_some(1)
}

fn body(agent: &str, account: Option<&str>, row: &Value, week: &Value, plan: &Value) -> String {
    let percent = |name: &str| plan[name].as_f64();
    let owner = account.map_or_else(|| agent.to_owned(), |name| format!("{agent} ({name})"));
    let left = week["remainingPercent"].as_f64().unwrap_or_default();
    let mut text = format!(
        "- Agent: {owner} will probably lose weekly quota at its reset\n  Remaining: {}\n  Resets at: {}",
        format_remaining_percent(left),
        format_reset_time(week),
    );
    if let Some(lost) = percent("leftAtResetPercent") {
        let basis = if plan["leftAtResetBasis"] == "weekAverage" {
            "from the average of this week, because there are few readings"
        } else {
            "at the recent pace"
        };
        text.push_str(&format!(
            "\n  Left at the reset: about {} (estimate, {basis})",
            format_remaining_percent(lost)
        ));
    }
    if let (Some(use_of), Some(periods)) = (
        percent("usePerPeriodPercent"),
        percent("fiveHourPeriodsLeft"),
    ) {
        text.push_str(&format!(
            "\n  Target: use about {} of each five-hour period, {periods} are left (estimate)",
            format_remaining_percent(use_of)
        ));
    }
    if let Some(lost) = percent("cannotUsePercent").filter(|lost| *lost > 0.0) {
        text.push_str(&format!(
            "\n  Lost even then: about {}",
            format_remaining_percent(lost)
        ));
    }
    let usual = &plan["usualWork"][0];
    if let Some(more) = usual["moreUntilReset"].as_i64() {
        text.push_str(&format!(
            "\n  Usual work that still fits: about {more} ({}, thinking {})",
            line(usual["model"].as_str().unwrap_or("unknown")),
            line(usual["effort"].as_str().unwrap_or("unknown")),
        ));
    }
    let used_up = row["periods"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|period| {
            period["scope"] == "blocking"
                && !is_weekly_period(period)
                && period["remainingPercent"]
                    .as_f64()
                    .is_some_and(|left| left <= PERIOD_NEARLY_USED)
        });
    text.push_str(&match used_up {
        Some(period) => format!(
            "\n  Its {} period is nearly used up. Give new work to another Agent until {}, then hand out suitable work here in parallel.",
            line(period["label"].as_str().unwrap_or("current")),
            format_reset_time(period)
        ),
        None => "\n  Hand out more suitable work in parallel.".to_owned(),
    });
    text.push_str(" Without suitable work leave it. Never pay for more quota.");
    text
}

impl ServerActor {
    #[cfg(test)]
    pub(super) async fn evaluate_quota_use_up(&self, now: DateTime<Utc>) -> Result<usize> {
        match self.quota_reminder_input().await? {
            Some(input) => self.evaluate_quota_use_up_from(&input, now).await,
            None => Ok(0),
        }
    }

    /// Queues what the lead should hear about weekly quotas. It only looks at
    /// the readings that are there.
    pub(super) async fn evaluate_quota_use_up_from(
        &self,
        input: &QuotaReminderInput,
        now: DateTime<Utc>,
    ) -> Result<usize> {
        let QuotaReminderInput { lead, chat, view } = input;
        let store = &self.runtime_store;
        let waiting = store.queued_quota_threshold_alerts().await?;
        let waiting = waiting.iter().any(|alert| alert.is_use_up());
        let mut queued = 0;
        for row in view["agents"].as_array().into_iter().flatten() {
            // Only a current reading has a plan.
            let plan = &row["plan"];
            let Some(agent) = row["agent"].as_str().filter(|_| plan.is_object()) else {
                continue;
            };
            let periods = row["periods"].as_array().into_iter().flatten();
            let Some((week, resets_at)) = periods
                .filter(|period| is_weekly_period(period))
                .find_map(|period| Some((period, period["resetsAt"].as_i64()?)))
            else {
                continue;
            };
            let (account_key, account) = account_of(row);
            let key = QuotaPeriodKey {
                agent: agent.to_owned(),
                account_key,
                period_label: week["label"].as_str().unwrap_or("Weekly").to_owned(),
            };
            let time_left = Duration::milliseconds(resets_at - now.timestamp_millis());
            let left = week["remainingPercent"].as_f64().unwrap_or_default();
            let Some(stage) = stage_due(plan, left, time_left) else {
                if waiting {
                    store.drop_queued_quota_use_up(&key).await?;
                }
                continue;
            };
            // The reset of the period that blocks it will be news of its own.
            if row["verdict"] != "available" {
                continue;
            }
            let body = body(agent, account.as_deref(), row, week, plan);
            let new = NewQuotaUseUp {
                bot_id: lead,
                chat_id: chat,
                resets_at,
                stage,
                body: &body,
            };
            if store.queue_quota_use_up(&key, new, now).await? {
                queued += 1;
            }
        }
        if queued > 0 {
            self.notice_bot_work(lead);
        }
        Ok(queued)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_first_reminder_comes_early_enough_for_what_is_left() {
        let due =
            |plan: &Value, left: f64, hours: i64| stage_due(plan, left, Duration::hours(hours));
        let unknown = json!({"leftAtResetPercent": 30.0});
        assert_eq!(due(&unknown, 50.0, 60), None);
        assert_eq!(due(&unknown, 50.0, 48), Some(1));
        assert_eq!(due(&unknown, 50.0, 12), Some(2));
        assert_eq!(due(&unknown, 50.0, 0), None);
        // Six periods of five hours and half as much again are 45 hours.
        let known = json!({"leftAtResetPercent": 30.0, "weekPerPeriodPercent": 10.0});
        assert_eq!(due(&known, 60.0, 46), None);
        assert_eq!(due(&known, 60.0, 45), Some(1));
        assert_eq!(due(&known, 20.0, 24), Some(1));
        assert_eq!(due(&known, 100.0, 73), None);
        assert_eq!(due(&known, 100.0, 72), Some(1));
        let little = json!({"leftAtResetPercent": 9.9});
        assert_eq!(due(&little, 50.0, 10), None);
        assert_eq!(due(&json!({}), 50.0, 10), None);
    }

    #[test]
    fn a_blocked_period_sends_new_work_elsewhere_first() {
        let week = json!({"label": "Weekly", "scope": "blocking", "remainingPercent": 60.0});
        let five = json!({"label": "5 Hour", "scope": "blocking", "remainingPercent": 5.0});
        let plan = json!({
            "leftAtResetPercent": 40.0,
            "leftAtResetBasis": "weekAverage",
            "fiveHourPeriodsLeft": 4.5,
            "usePerPeriodPercent": 100.0,
            "cannotUsePercent": 15.0,
            "usualWork": [{"model": "opus", "effort": "high", "moreUntilReset": 7}],
        });
        let row = json!({"periods": [five, week.clone()]});
        let text = body("claude", None, &row, &week, &plan);
        assert!(text.contains("another Agent until"), "{text}");
        assert!(text.contains("average of this week"), "{text}");
        assert!(
            text.contains("about 100% of each five-hour period, 4.5 are left"),
            "{text}"
        );
        assert!(text.contains("Lost even then: about 15%"), "{text}");
        assert!(text.contains("about 7 (opus, thinking high)"), "{text}");
        let row = json!({"periods": [week.clone()]});
        let text = body("claude", Some("work"), &row, &week, &json!({}));
        assert!(
            text.contains("claude (work)") && text.contains("in parallel"),
            "{text}"
        );
    }
}

#[cfg(test)]
#[path = "bot_quota_use_up_tests.rs"]
mod bot_quota_use_up_tests;
