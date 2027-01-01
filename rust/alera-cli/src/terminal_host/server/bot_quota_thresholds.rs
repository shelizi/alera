//! Evaluates cached agent quota readings against remaining-quota thresholds
//! (75%, 50%, 25%, 10%) and delivers reminders to the lead Bot using the
//! existing `BotWakeQueue` chat delivery path.
use super::bot_chat_delivery::{waits_for_user, ChatDelivery, DeliveryProgress};
#[cfg(not(test))]
use super::bot_quota_recovered::{is_used, next_quota_read};
use super::bot_wake_message::line;
#[cfg(not(test))]
use super::host_service_agent_quota::quota_environment_signature;
use super::host_service_agent_quota::AGENT_QUOTA_CACHE_TTL;
use super::wake_summary::{self, quota_items};
use super::ServerActor;
use crate::terminal_host::protocol::event;
use alera_core::runtime::{QuotaThresholdAlert, QuotaThresholdCheck};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

const HEAD: &str = "[Alera] Quota alert. This message was sent by Alera, not by the user.\n";
const TAIL: &str = "\nAdjust upcoming dispatch plans accordingly. If no action is needed right now, answer only with: ALERA_OK";
const WATCH_EVERY: Duration = Duration::seconds(1);
const RETRY_AFTER: Duration = Duration::minutes(5);
const SETTLE_FOR: Duration = Duration::seconds(2);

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
                format!("~{}{by}", format_duration_ms(ms))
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
    // A period used too fast stops the work before its reset.
    let advice = if period["pace"]["runsOutBeforeReset"] == true {
        "\n  At this pace it runs out before its reset. Give new work to another Agent first."
    } else {
        ""
    };
    format!(
        "- Agent: {owner}\n  Period: {}\n  Remaining: {remaining} (crossed {threshold}% threshold)\n  Resets at: {reset}\n  Estimated usable time: {pace}{advice}",
        line(period_label),
    )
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

    /// Checks the current cached quota reading (never stale or unread) against
    /// remaining-quota thresholds and queues alerts for the lead Bot.
    pub(super) async fn evaluate_quota_thresholds(&self, now: DateTime<Utc>) -> Result<usize> {
        let Some((fetched_at, _, _)) = &self.agent_quota_cache else {
            return Ok(0);
        };
        if fetched_at.elapsed() >= AGENT_QUOTA_CACHE_TTL {
            return Ok(0);
        }
        let view = match self.cached_quota_view().await {
            Ok(view) => view,
            Err(_) => return Ok(0),
        };
        if view["stale"] == true {
            return Ok(0);
        }
        let Some((lead_id, chat_id)) = self.quota_reminder_target().await? else {
            return Ok(0);
        };
        let Some(rows) = view.get("agents").and_then(Value::as_array) else {
            return Ok(0);
        };
        let mut queued = 0;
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
                let check = QuotaThresholdCheck {
                    agent: agent.to_owned(),
                    account_key: account_key.to_owned(),
                    period_label: label.to_owned(),
                    reset_key: reset_key_for_period(period),
                    remaining_percent: remaining,
                };
                let alert = self
                    .runtime_store
                    .record_quota_threshold_crossing(
                        &check,
                        &lead_id,
                        &chat_id,
                        |threshold| {
                            format_alert_body(
                                agent,
                                account_opt,
                                label,
                                threshold,
                                remaining,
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
        }
        if queued > 0 {
            self.notice_bot_work(&lead_id);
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
        if let Err(error) = self.evaluate_quota_thresholds(now).await {
            tracing::warn!("quota thresholds could not be checked: {error}");
        }
        let reset_at = match self.evaluate_quota_recoveries(now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("quota resets could not be checked: {error}");
                None
            }
        };
        if let Err(error) = self.evaluate_quota_use_up(now).await {
            tracing::warn!("weekly quotas could not be planned: {error}");
        }
        let refresh_at = self.maybe_refresh_quota_for_thresholds(now).await;
        let send_at = match self.send_quota_threshold_alerts(now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("quota threshold alerts could not be sent: {error}");
                Some(now + Duration::minutes(1))
            }
        };
        send_at.into_iter().chain(refresh_at).chain(reset_at).min()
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
                        generation: String::new(),
                        token: String::new(),
                        result,
                    });
                },
            );
            Some(next_quota_read(now, read_at, Some(now), &resets))
        }
    }

    async fn send_quota_threshold_alerts(
        &mut self,
        now: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        let mut by_chat: HashMap<String, Vec<QuotaThresholdAlert>> = HashMap::new();
        for alert in self.runtime_store.queued_quota_threshold_alerts().await? {
            by_chat
                .entry(alert.chat_id.clone())
                .or_default()
                .push(alert);
        }
        if by_chat.is_empty() {
            self.bot_wakes.threshold_opening.clear();
            return Ok(None);
        }
        let all = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let mut next: Option<DateTime<Utc>> = None;
        let mut wanted = Vec::new();
        let mut sooner = |at: DateTime<Utc>| {
            next = Some(next.map_or(at, |known| known.min(at)));
        };
        for (source, alerts) in by_chat {
            let Some(bot) = all.bot(&alerts[0].bot_id).cloned() else {
                continue;
            };
            let state = self.runtime_store.bot_dispatch_state(&bot.id).await?;
            if state.paused_reason.is_some() {
                continue;
            }
            let Some(target) = self.wake_target(&all, &bot, &source).await? else {
                let ids: Vec<_> = alerts.iter().map(|a| a.id.clone()).collect();
                self.runtime_store
                    .block_quota_threshold_alerts(&ids, "This Bot has no chat that can continue.")
                    .await?;
                sooner(now + RETRY_AFTER);
                continue;
            };
            if self.bot_schedules.uses(&target) || wanted.contains(&target) {
                sooner(now + WATCH_EVERY);
                continue;
            }
            // News about workers is on its way to this chat and takes them along.
            if self.bot_wakes.is_telling(&target) {
                sooner(now + WATCH_EVERY);
                continue;
            }
            wanted.push(target.clone());
            let mut opening = match self.bot_wakes.threshold_opening.remove(&target) {
                Some(entry) => entry,
                None => {
                    if !self.management_agent.named_is_active(&target) {
                        if let Err(error) = self.instruct(&bot, &target).await {
                            let ids: Vec<_> = alerts.iter().map(|a| a.id.clone()).collect();
                            self.runtime_store
                                .block_quota_threshold_alerts(&ids, &error.to_string())
                                .await?;
                            sooner(now + RETRY_AFTER);
                            continue;
                        }
                    }
                    (ChatDelivery::opening(bot.id.clone(), target.clone()), None)
                }
            };
            let progress = self.continue_chat_delivery(&mut opening.0, now).await;
            match progress {
                DeliveryProgress::Ready { generation } => {
                    let live = self.management_agent.named_status(&target);
                    if live.as_ref().is_some_and(waits_for_user) {
                        opening.1 = None;
                    } else if now - *opening.1.get_or_insert(now) >= SETTLE_FOR {
                        let ids: Vec<_> = alerts.iter().map(|a| a.id.clone()).collect();
                        let bodies: Vec<&str> = alerts.iter().map(|a| a.body.as_str()).collect();
                        let mut text = format!("{HEAD}\n{}\n{TAIL}", bodies.join("\n\n"));
                        let agent_changes =
                            match self.prepare_lead_agent_changes(&bot.id, &target).await {
                                Ok(prepared) => prepared,
                                Err(error) => {
                                    tracing::warn!(
                                        "Agent changes were not added to the quota alert: {error}"
                                    );
                                    None
                                }
                            };
                        if let Some(prepared) = &agent_changes {
                            super::agent_changes_note::append(&mut text, prepared);
                        }
                        self.runtime_store
                            .claim_quota_threshold_alerts(&ids, now)
                            .await?;
                        let about = bodies.iter().flat_map(|body| quota_items(body));
                        let sent = self.management_agent.prompt_wake(
                            &generation,
                            text,
                            wake_summary::wake(about.collect()),
                        );
                        self.runtime_store
                            .finish_quota_threshold_alerts(&ids, sent.is_ok())
                            .await?;
                        if sent.is_ok() {
                            if let Some(prepared) = agent_changes {
                                if let Err(error) = self.commit_lead_agent_changes(prepared).await {
                                    tracing::warn!(
                                    "Agent changes were sent but their snapshot was not saved: {error}"
                                );
                                }
                            }
                            self.notice_management_session(&target).await;
                            self.broadcast_authenticated_local(event(
                                "botWorkChanged",
                                json!({"botId": bot.id}),
                            ));
                            continue;
                        }
                        opening.1 = None;
                    }
                }
                DeliveryProgress::NotSent(error) => {
                    let ids: Vec<_> = alerts.iter().map(|a| a.id.clone()).collect();
                    self.runtime_store
                        .block_quota_threshold_alerts(&ids, &error)
                        .await?;
                    sooner(now + RETRY_AFTER);
                    continue;
                }
                _ => opening.1 = None,
            }
            sooner(now + WATCH_EVERY);
            self.bot_wakes.threshold_opening.insert(target, opening);
        }
        self.bot_wakes
            .threshold_opening
            .retain(|chat, _| wanted.contains(chat));
        Ok(next)
    }
}
