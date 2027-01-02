//! Evaluates cached agent quota readings against remaining-quota thresholds
//! (75%, 50%, 25%, 10%) and delivers reminders to the lead Bot using the
//! existing `BotWakeQueue` chat delivery path.
#[cfg(not(test))]
use super::bot_quota_recovered::{is_used, next_quota_read};
use super::bot_wake_message::line;
#[cfg(not(test))]
use super::host_service_agent_quota::quota_environment_signature;
use super::host_service_agent_quota::AGENT_QUOTA_CACHE_TTL;
use super::ServerActor;
use alera_core::runtime::QuotaThresholdCheck;
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

pub(super) fn format_remaining_percent(value: f64) -> String {
    let rounded = value.round();
    if (value - rounded).abs() < 0.05 {
        format!("{}%", rounded as i64)
    } else {
        format!("{value:.1}%")
    }
}

fn format_duration_ms(ms: i64) -> String {
    let total_minutes = (ms.max(0) + 30_000) / 60_000;
    if total_minutes <= 0 {
        return "0m".to_owned();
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
        if mins > 0 {
            format!("{hours}h {mins}m")
        } else {
            format!("{hours}h")
        }
    } else {
        format!("{mins}m")
    }
}

fn format_pace(period: &Value) -> String {
    let Some(pace) = period.get("pace") else {
        return "unavailable".to_owned();
    };
    match pace.get("status").and_then(Value::as_str) {
        Some("exhausted") => "0m (exhausted)".to_owned(),
        Some("estimated") => match pace.get("estimatedRemainingMs").and_then(Value::as_i64) {
            Some(ms) => {
                let by = pace
                    .get("limitedBy")
                    .and_then(Value::as_str)
                    .map(|kind| format!(" (limited by {kind})"))
                    .unwrap_or_default();
                let basis = pace["previousPeriodCount"]
                    .as_u64()
                    .map_or_else(String::new, |count| {
                        format!(" (estimated from {count} previous periods)")
                    });
                format!("~{}{by}{basis}", format_duration_ms(ms))
            }
            None => "unavailable".to_owned(),
        },
        _ => "insufficient reading".to_owned(),
    }
}

fn reset_key_for_period(period: &Value) -> String {
    match period.get("resetsAt").and_then(Value::as_i64) {
        // Minute buckets ignore minor server clock jitter without masking real resets.
        Some(ms) => format!("reset:{}", ms.div_euclid(60_000)),
        None => "noreset".to_owned(),
    }
}

pub(super) fn format_reset_time(period: &Value) -> String {
    if period["rolling"] == true {
        return "rolling quota (recovers gradually)".to_owned();
    }
    if let Some(ms) = period.get("resetsAt").and_then(Value::as_i64) {
        if let Some(dt) = DateTime::from_timestamp_millis(ms) {
            return dt.to_rfc3339();
        }
    }
    if let Some(text) = period.get("resetDescription").and_then(Value::as_str) {
        return line(text);
    }
    "unknown".to_owned()
}

fn crossed_threshold(remaining_percent: f64) -> Option<i64> {
    if remaining_percent <= 0.0 {
        Some(0)
    } else if remaining_percent <= 10.0 {
        Some(10)
    } else if remaining_percent <= 25.0 {
        Some(25)
    } else if remaining_percent <= 50.0 {
        Some(50)
    } else if remaining_percent <= 75.0 {
        Some(75)
    } else {
        None
    }
}

pub(super) fn corroborated_runout(period: &Value) -> bool {
    let pace = &period["pace"];
    pace["runsOutBeforeReset"] == true
        && (pace["basis"] != "previousPeriods"
            || pace["currentPeriodCorroborated"] == true && pace["accountVerified"] != false)
}

/// Only notify threshold crossings that affect dispatch decisions. Non-blocking
/// paid credit periods never trigger alerts, model-only limits only alert when
/// exhausted, and 75%/50% crossings stay silent unless the period will run out
/// before its reset.
fn should_notify_threshold(period: &Value, remaining_percent: f64) -> bool {
    let Some(threshold) = crossed_threshold(remaining_percent) else {
        return false;
    };
    let scope = period
        .get("scope")
        .and_then(Value::as_str)
        .unwrap_or("blocking");
    match scope {
        "extra" => false,
        "model" => threshold == 0,
        _ => threshold <= 25 || corroborated_runout(period),
    }
}

fn format_alert_body(
    agent: &str,
    account: Option<&str>,
    period_label: &str,
    threshold: i64,
    remaining_percent: f64,
    period: &Value,
) -> String {
    let owner = match account {
        Some(name) if name != "default" => format!("{agent} ({})", line(name)),
        _ => agent.to_owned(),
    };
    let remaining = format_remaining_percent(remaining_percent);
    let reset = format_reset_time(period);
    let pace = format_pace(period);
    let label = line(period_label);
    if threshold == 0 {
        return format!("{owner} {label}: blocked, {remaining} (quota exhausted) | resets {reset}");
    }
    if corroborated_runout(period) {
        return format!(
            "{owner} {label}: {remaining} (crossed {threshold}% threshold) | runs out before reset ({pace}) | resets {reset} | prefer another Agent"
        );
    }
    format!("{owner} {label}: {remaining} (crossed {threshold}% threshold) | resets {reset}")
}

/// What the quota checks of one tick work from. None of them changes it, so it
/// is read once: every read keeps the Host from its other work.
pub(super) struct QuotaReminderInput {
    pub(super) lead: String,
    pub(super) chat: String,
    pub(super) view: Value,
}

impl ServerActor {
    /// Schedules an immediate wake tick after the quota cache changes so newly
    /// crossed thresholds do not wait for the next background timer.
    pub(super) fn schedule_quota_threshold_check(&self) {
        if self.bot_wakes.enabled {
            self.ask_for_bot_wake_tick();
        }
    }

    /// The lead and the chat in which it is told about quotas.
    pub(super) async fn quota_reminder_target(&self) -> Result<Option<(String, String)>> {
        let Some(lead_id) = self.runtime_store.room_state().await?.lead_bot_id else {
            return Ok(None);
        };
        let all = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let Some(lead) = all.bot(&lead_id).filter(|bot| !bot.archived) else {
            return Ok(None);
        };
        let Some(home) = lead.home() else {
            return Ok(None);
        };
        let chat = self.wake_target(&all, lead, home).await?;
        Ok(chat.map(|chat| (lead_id, chat)))
    }

    /// None without a lead to tell.
    pub(super) async fn quota_reminder_input(&self) -> Result<Option<QuotaReminderInput>> {
        let Some((lead, chat)) = self.quota_reminder_target().await? else {
            return Ok(None);
        };
        let view = self
            .cached_quota_view()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        Ok(Some(QuotaReminderInput { lead, chat, view }))
    }

    #[cfg(test)]
    pub(super) async fn evaluate_quota_thresholds(&self, now: DateTime<Utc>) -> Result<usize> {
        match self.quota_reminder_input().await? {
            Some(input) => self.evaluate_quota_thresholds_from(&input, now).await,
            None => Ok(0),
        }
    }

    /// Checks the current cached quota reading (never stale or unread) against
    /// remaining-quota thresholds and queues alerts for the lead Bot.
    async fn evaluate_quota_thresholds_from(
        &self,
        input: &QuotaReminderInput,
        now: DateTime<Utc>,
    ) -> Result<usize> {
        let Some((fetched_at, _, _)) = &self.agent_quota_cache else {
            return Ok(0);
        };
        if fetched_at.elapsed() >= AGENT_QUOTA_CACHE_TTL || input.view["stale"] == true {
            return Ok(0);
        }
        let Some(rows) = input.view.get("agents").and_then(Value::as_array) else {
            return Ok(0);
        };
        let mut checks = Vec::new();
        let mut readings = Vec::new();
        let mut run_outs = Vec::new();
        for row in rows {
            if row.get("status").and_then(Value::as_str) != Some("ok")
                || row.get("estimated") == Some(&json!(true))
            {
                continue;
            }
            let Some(agent) = row.get("agent").and_then(Value::as_str) else {
                continue;
            };
            let account_opt = row.get("account").and_then(Value::as_str);
            let account_key = account_opt.unwrap_or("default");
            let Some(periods) = row.get("periods").and_then(Value::as_array) else {
                continue;
            };
            for period in periods {
                if period["readingPending"] == true {
                    continue;
                }
                // Skip unlimited or non-percentage periods.
                let Some(remaining) = period
                    .get("remainingPercent")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
                else {
                    continue;
                };
                let label = period
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("Quota");
                let scope = period
                    .get("scope")
                    .and_then(Value::as_str)
                    .unwrap_or("blocking");
                if scope == "blocking" && remaining > 75.0 && corroborated_runout(period) {
                    run_outs.push((
                        QuotaThresholdCheck {
                            agent: agent.to_owned(),
                            account_key: account_key.to_owned(),
                            period_label: label.to_owned(),
                            reset_key: reset_key_for_period(period),
                            remaining_percent: remaining,
                        },
                        account_opt,
                        period,
                    ));
                    continue;
                }
                // Still let >75% blocking readings through so no-reset cycles
                // re-arm after recovery without emitting an alert.
                if !should_notify_threshold(period, remaining)
                    && !(scope == "blocking" && remaining > 75.0)
                {
                    continue;
                }
                checks.push(QuotaThresholdCheck {
                    agent: agent.to_owned(),
                    account_key: account_key.to_owned(),
                    period_label: label.to_owned(),
                    reset_key: reset_key_for_period(period),
                    remaining_percent: remaining,
                });
                readings.push((account_opt, period));
            }
        }
        // One read for all periods: most ticks change nothing.
        let changing = self
            .runtime_store
            .changing_quota_thresholds(&checks)
            .await?;
        let mut queued = 0;
        for ((check, (account_opt, period)), changes) in checks.iter().zip(readings).zip(changing) {
            if !changes {
                continue;
            }
            let alert = self
                .runtime_store
                .record_quota_threshold_crossing(
                    check,
                    &input.lead,
                    &input.chat,
                    |threshold| {
                        format_alert_body(
                            &check.agent,
                            account_opt,
                            &check.period_label,
                            threshold,
                            check.remaining_percent,
                            period,
                        )
                    },
                    now,
                )
                .await?;
            if alert.is_some() {
                queued += 1;
            }
        }
        // Independent run-out warning when remaining is still above 75%.
        for (check, account_opt, period) in run_outs {
            let alert = self
                .runtime_store
                .record_quota_run_out_alert(
                    &check,
                    &input.lead,
                    &input.chat,
                    || {
                        let owner = match account_opt {
                            Some(name) if name != "default" => {
                                format!("{} ({})", check.agent, line(name))
                            }
                            _ => check.agent.clone(),
                        };
                        format!(
                            "{owner} {}: {} | runs out before reset ({}) | resets {} | prefer another Agent",
                            line(&check.period_label),
                            format_remaining_percent(check.remaining_percent),
                            format_pace(period),
                            format_reset_time(period),
                        )
                    },
                    now,
                )
                .await?;
            if alert.is_some() {
                queued += 1;
            }
        }
        if queued > 0 {
            self.notice_bot_work(&input.lead);
        }
        Ok(queued)
    }

    /// Evaluates cached thresholds and delivers any queued alerts through the
    /// same `ChatDelivery` path as worker wakes.
    pub(super) async fn process_quota_thresholds(
        &mut self,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        self.save_quota_history().await;
        let input = match self.quota_reminder_input().await {
            Ok(input) => input,
            Err(error) => {
                tracing::warn!("quota reminders could not be prepared: {error}");
                None
            }
        };
        let mut reset_at = None;
        if let Some(input) = &input {
            if let Err(error) = self.evaluate_quota_thresholds_from(input, now).await {
                tracing::warn!("quota thresholds could not be checked: {error}");
            }
            match self.evaluate_quota_recoveries_from(input, now).await {
                Ok(next) => reset_at = next,
                Err(error) => tracing::warn!("quota resets could not be checked: {error}"),
            }
            if let Err(error) = self.evaluate_quota_use_up_from(input, now).await {
                tracing::warn!("weekly quotas could not be planned: {error}");
            }
        }
        let refresh_at = self.maybe_refresh_quota_for_thresholds(now).await;
        refresh_at.into_iter().chain(reset_at).min()
    }

    async fn maybe_refresh_quota_for_thresholds(
        &mut self,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        #[cfg(test)]
        {
            let _ = now;
            None
        }
        #[cfg(not(test))]
        {
            let read_at = self.quotas_read_at(now);
            let attempted_at = self.bot_wakes.quota_refresh_attempted_at;
            let resets: Vec<i64> = match self.runtime_store.quota_recovery_watches().await {
                Ok(watches) => watches
                    .iter()
                    .filter(|watch| is_used(&watch.cycle))
                    .map(|watch| watch.cycle.resets_at)
                    .collect(),
                Err(_) => Vec::new(),
            };
            let due = next_quota_read(now, read_at, attempted_at, &resets);
            if due > now {
                return Some(due);
            }
            let has_lead = self
                .runtime_store
                .room_state()
                .await
                .ok()
                .and_then(|state| state.lead_bot_id)
                .is_some();
            if !has_lead {
                return None;
            }
            let Ok(settings) = self.runtime_store.agent_quota_settings().await else {
                return None;
            };
            if settings.enabled_providers.is_empty() {
                return None;
            }
            self.bot_wakes.quota_refresh_attempted_at = Some(now);
            let signature = quota_environment_signature(&json!({}));
            let enabled = settings.enabled_providers.clone();
            let store = self.runtime_store.clone();
            let coalescer = self.agent_quota_fetch_coalescer.clone();
            let inbox = self.inbox.clone();
            let _ = self.deferred_admission.schedule(
                super::deferred_admission::DeferredRequestClass::Bulk,
                "botQuotaThresholds.refresh",
                None,
                async move {
                    let result = async {
                        let payload = super::host_service_agent_quota_partial::quota_fetch_payload(
                            &settings,
                            &json!({}),
                            None,
                            None,
                        );
                        let reply = super::host_service_agent_quota::fetch_coalesced_agent_quotas(
                            coalescer, store, settings, payload, None, None,
                        )
                        .await
                        .map_err(|_| {
                            crate::terminal_host::host_error::HostError::state(
                                "Quota could not be read.",
                            )
                        });
                        reply
                    }
                    .await;
                    let _ = inbox.send(super::ServerCommand::ManagementQuotasFinished {
                        client_id: 0,
                        request_id: 0,
                        environment_signature: signature,
                        enabled_providers: enabled,
                        details: false,
                        dispatch_order_mode: alera_core::runtime::DispatchOrderMode::Auto,
                        dispatch_order: Vec::new(),
                        generation: String::new(),
                        token: String::new(),
                        result,
                    });
                },
            );
            Some(next_quota_read(now, read_at, Some(now), &resets))
        }
    }
}

#[cfg(test)]
mod previous_period_threshold_tests {
    use super::*;

    #[test]
    fn historical_runout_needs_current_evidence_but_actual_low_quota_does_not() {
        let mut period = json!({
            "pace": {
                "runsOutBeforeReset": true,
                "basis": "previousPeriods",
                "currentPeriodCorroborated": false,
            }
        });
        assert!(!corroborated_runout(&period));
        assert!(!should_notify_threshold(&period, 50.0));
        assert!(should_notify_threshold(&period, 10.0));
        period["pace"]["currentPeriodCorroborated"] = json!(true);
        assert!(corroborated_runout(&period));
        assert!(should_notify_threshold(&period, 50.0));
    }
}
