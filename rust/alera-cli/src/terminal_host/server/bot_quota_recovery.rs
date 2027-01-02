//! Detects quota exhaustion and rate limiting on dispatched or followed Agents,
//! keeps messages queued while a quota/upgrade menu is open, notifies the lead
//! with the reason and explicit reset time, and sends one automatic resume when
//! the reset time arrives and the Terminal is safe for input.
use super::bot_quota_recovered::{
    account_quota_state, resolve_worker_account_key, AccountQuotaState,
};
use super::quota_screen::{
    classify_quota_text, inspect_terminal_quota, parse_osc_7501_latest, raw_has_quota_menu,
    screen_is_safe_to_resume, Osc7501Status, QuotaScreenReading,
};
use super::room_requests::parse;
use super::ServerActor;
use crate::agent_quota::{agent_quota_verdict, quota_can_be_read, QuotaVerdict};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::{AgentPresence, AgentPresenceState};
use crate::terminal_host::session::Session;
use alera_core::agent_descriptor::canonical_agent_id;
use alera_core::runtime::{
    BotAssignment, BotAssignmentEvent, BotAssignmentState, BotQuotaPause, BotQuotaPauseKind,
    BotWakeCause, NewBotQuotaPause,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QuotaAutoResumeRequest {
    enabled: bool,
}

pub(super) const QUOTA_MENU_WORKER: &str = "Not sent yet: the Agent is stopped at a quota menu. Close the menu in its Terminal; Alera never chooses upgrade or model options.";
pub(super) const QUOTA_WAIT_WORKER: &str = "Not sent yet: the Agent is paused because its quota or rate limit was reached. Waiting until it resets or you continue it in its Terminal.";
pub(super) const RESUME_PROMPT: &str =
    "Quota reset time has been reached. Continue your previous work from where it stopped.";
const RECHECK_AFTER: Duration = Duration::seconds(15);
const TAIL_BYTES: usize = 65536;

fn session_tail(session: &Session) -> String {
    // Do not use line-aligned tail snapshots here: skipping to the next
    // newline can drop row 1 of a redraw containing a quota limit banner.
    let output = session.exact_tail_bytes(TAIL_BYTES);
    String::from_utf8_lossy(&output).into_owned()
}

pub(super) fn quota_pause_summary(pause: &BotQuotaPause) -> String {
    let label = match pause.kind {
        BotQuotaPauseKind::QuotaExhausted => "Quota exhausted",
        BotQuotaPauseKind::RateLimited => "Rate limited",
    };
    let reset = match pause.resets_at {
        Some(at) => format!("resets at {}", at.to_rfc3339()),
        None => "reset time unknown".to_owned(),
    };
    let menu = if pause.menu_open {
        "; quota menu is open"
    } else {
        ""
    };
    format!("{label} ({reset}{menu}): {}", pause.reason)
}

pub(super) fn quota_wake_detail(pause: &BotQuotaPause, menu_reminder: bool) -> String {
    let label = match pause.kind {
        BotQuotaPauseKind::QuotaExhausted => "quota exhausted",
        BotQuotaPauseKind::RateLimited => "rate limited",
    };
    let reset = match pause.resets_at {
        Some(at) => format!(
            "{} ({})",
            at.to_rfc3339(),
            pause.reset_text.as_deref().unwrap_or("explicit")
        ),
        None => "unknown".to_owned(),
    };
    if menu_reminder {
        return format!(
            "Kind: {label}\nReason: {}\nReset time: {reset}\nMenu open: yes (nothing was sent; please ask the user to close the quota menu in the Terminal).",
            pause.reason
        );
    }
    let next = match (pause.resets_at, pause.menu_open) {
        (Some(_), true) => {
            "A quota menu is open. Alera will not send text or Enter or choose upgrade/model options. At reset time, if the menu is still open, Alera will ask you to have the user close it."
        }
        (Some(_), false) => {
            "Alera will send one automatic resume prompt when reset time arrives and the Terminal is ready."
        }
        (None, _) => {
            "Reset time is unknown, so Alera will NOT auto-retry. Wait for the user or inspect quota before continuing."
        }
    };
    format!(
        "Kind: {label}\nReason: {}\nReset time: {reset}\nMenu open: {}\nNext step: {next}",
        pause.reason,
        if pause.menu_open { "yes" } else { "no" }
    )
}

impl ServerActor {
    pub(super) async fn set_bot_quota_auto_resume(&self, payload: &Value) -> HostResult<Value> {
        let request: QuotaAutoResumeRequest = parse(payload)?;
        self.runtime_store
            .set_bot_quota_auto_resume(request.enabled)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.notice_room(None);
        Ok(json!({"saved": true}))
    }

    pub(super) fn session_has_quota_menu(&self, session_id: &str) -> bool {
        self.sessions.get(session_id).is_some_and(|session| {
            let raw = session_tail(session);
            raw_has_quota_menu(&raw, session.current_dims)
        })
    }

    pub(super) fn session_screen_safe_to_resume(&self, session_id: &str) -> bool {
        self.sessions.get(session_id).is_some_and(|session| {
            let raw = session_tail(session);
            screen_is_safe_to_resume(&raw, session.current_dims)
        })
    }

    /// Detects an OSC 7501 `state=error` sequence that terminated inside the
    /// latest PTY chunk of length `chunk_len`.
    pub(super) fn recent_osc_7501_error(
        &self,
        session_id: &str,
        chunk_len: usize,
    ) -> Option<Osc7501Status> {
        let session = self.sessions.get(session_id)?;
        let tail = session.exact_tail_bytes(chunk_len.saturating_add(4096));
        let raw = String::from_utf8_lossy(&tail);
        parse_osc_7501_latest(&raw)
            .filter(|status| status.state == "error" && status.after.len() < chunk_len)
    }

    /// Stops displaying an Agent as "working" when OSC 7501 reports `state=error`
    /// (for example, Devin rate limiting) and records a quota pause when applicable.
    pub(super) async fn handle_osc_7501_error(
        &mut self,
        session_id: &str,
        status: Osc7501Status,
        now: DateTime<Utc>,
    ) {
        let Some(previous) = self.agent_presence.get(session_id).cloned() else {
            return;
        };
        let reason = status.reason.clone().filter(|text| !text.trim().is_empty());
        let was_busy = previous.state != AgentPresenceState::Done;
        if was_busy || previous.interrupted != Some(true) {
            let updated = AgentPresence {
                state: AgentPresenceState::Done,
                state_started_at: now,
                updated_at: now,
                interrupted: Some(true),
                last_assistant_message: reason
                    .clone()
                    .or_else(|| previous.last_assistant_message.clone()),
                ..previous
            };
            self.agent_presence.update_full(session_id, updated);
            self.agent_presence.mark_self_stopped(session_id);
            self.broadcast_agent_presence_changed();
        }
        let Ok(Some(item)) = self.bot_worker(session_id).await else {
            return;
        };
        if !matches!(
            item.state,
            BotAssignmentState::Running
                | BotAssignmentState::NeedsInput
                | BotAssignmentState::Reported
        ) {
            return;
        }
        let extra = reason.as_deref().or(status.kind.as_deref());
        let paused = match self.detect_and_record_quota_pause(&item, extra, now).await {
            Ok(paused) => paused,
            Err(error) => {
                tracing::warn!("quota error from OSC 7501 was not recorded: {error}");
                false
            }
        };
        if !paused
            && matches!(
                item.state,
                BotAssignmentState::Running | BotAssignmentState::NeedsInput
            )
        {
            if let Err(error) = self.runtime_store.note_failed_turn(&item.id, extra).await {
                tracing::warn!("OSC 7501 error note was not saved: {error}");
            }
            if self
                .runtime_store
                .advance_bot_assignment(&item.id, BotAssignmentEvent::Stopped, now)
                .await
                .is_ok()
            {
                self.notice_bot_work(&item.bot_id);
            }
        }
        if !paused {
            self.look_at_rooms();
        }
    }

    async fn quota_reading_for_worker(
        &self,
        item: &BotAssignment,
        extra_text: Option<&str>,
        now: DateTime<Utc>,
    ) -> Option<QuotaScreenReading> {
        let mut reading = item.session_id.as_deref().and_then(|session_id| {
            let session = self.sessions.get(session_id)?;
            let raw = session_tail(session);
            inspect_terminal_quota(&raw, session.current_dims, now, extra_text)
        });
        if reading.is_none() {
            if let Some(text) = extra_text {
                if let Some(kind) = classify_quota_text(text) {
                    let reset = super::quota_screen::parse_reset_time(text, now);
                    reading = Some(QuotaScreenReading {
                        kind,
                        reason: text.chars().filter(|c| !c.is_control()).take(320).collect(),
                        resets_at: reset.as_ref().map(|(dt, _)| *dt),
                        reset_text: reset.map(|(_, raw)| raw),
                        menu_open: false,
                    });
                }
            }
        }
        // Reuse the existing cached agent quota verdict only to fill in an
        // explicit provider reset timestamp when the screen did not include one.
        if let Some(ref mut found) = reading {
            if found.resets_at.is_none() {
                if let Some(canonical) = canonical_agent_id(&item.agent_type) {
                    if let Ok(view) = self.cached_quota_view().await {
                        if let QuotaVerdict::Exhausted {
                            resets_at: Some(ms),
                        } = agent_quota_verdict(&view, canonical)
                        {
                            if let Some(dt) = DateTime::from_timestamp_millis(ms) {
                                if dt > now {
                                    found.resets_at = Some(dt);
                                    found.reset_text = Some("from agent quota".to_owned());
                                }
                            }
                        }
                    }
                }
            }
        }
        reading
    }

    /// Inspects a stopping/reporting worker for quota exhaustion or rate limit.
    /// Returns `true` if the worker was paused for quota and the caller should
    /// skip the normal `Reported` / empty-report transition.
    pub(super) async fn detect_and_record_quota_pause(
        &self,
        item: &BotAssignment,
        extra_text: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let Some(reading) = self.quota_reading_for_worker(item, extra_text, now).await else {
            return Ok(false);
        };
        let store = &self.runtime_store;
        let tab = match item.tab_id.as_deref() {
            Some(tab_id) => store.find_workspace_tab(tab_id).await.ok().flatten(),
            None => None,
        };
        let cached_view = self.cached_quota_view().await.ok();
        let account_key = match (canonical_agent_id(&item.agent_type), cached_view.as_ref()) {
            (Some(agent), Some(view)) => resolve_worker_account_key(tab.as_ref(), agent, view),
            _ => None,
        };
        let (pause, is_new) = store
            .record_bot_quota_pause(
                NewBotQuotaPause {
                    assignment_id: item.id.clone(),
                    bot_id: item.bot_id.clone(),
                    chat_id: item.chat_id.clone(),
                    kind: reading.kind,
                    reason: reading.reason,
                    resets_at: reading.resets_at,
                    reset_text: reading.reset_text,
                    menu_open: reading.menu_open,
                    session_id: item.session_id.clone(),
                    session_instance: item.session_instance,
                    tab_id: item.tab_id.clone(),
                    conversation_id: item.conversation_id.clone(),
                    account_key,
                },
                now,
            )
            .await?;
        let summary = quota_pause_summary(&pause);
        let (stopped, _) = if item.state != BotAssignmentState::Stopped {
            store
                .advance_bot_assignment(&item.id, BotAssignmentEvent::Stopped, now)
                .await?
        } else {
            (item.clone(), false)
        };
        store
            .set_bot_assignment_last_error(&item.id, Some(&summary))
            .await?;
        if is_new {
            store
                .enqueue_quota_pause_wake(
                    &stopped,
                    BotWakeCause::QuotaPaused,
                    pause.pause_epoch,
                    now,
                )
                .await?;
        }
        self.notice_bot_work(&item.bot_id);
        Ok(true)
    }

    /// Returns a wait reason when a queued message must stay queued because the
    /// worker sits at a quota menu or awaits its quota reset time.
    pub(super) async fn quota_block_reason(
        &self,
        session_id: &str,
        item: &BotAssignment,
        message_id: Option<&str>,
    ) -> Option<&'static str> {
        if self.session_has_quota_menu(session_id) {
            return Some(QUOTA_MENU_WORKER);
        }
        let pause = self
            .runtime_store
            .bot_quota_pause(&item.id)
            .await
            .ok()
            .flatten()?;
        if pause.resumed_at.is_some() {
            if message_id.is_some() && pause.resume_message_id.as_deref() == message_id {
                return None;
            }
            return None;
        }
        if pause.menu_open {
            return Some(QUOTA_MENU_WORKER);
        }
        Some(QUOTA_WAIT_WORKER)
    }

    /// True if `message_id` is the claimed one-shot quota resume instruction
    /// for `assignment_id`.
    pub(super) async fn is_claimed_quota_resume(
        &self,
        assignment_id: &str,
        message_id: &str,
    ) -> bool {
        self.runtime_store
            .bot_quota_pause(assignment_id)
            .await
            .ok()
            .flatten()
            .is_some_and(|pause| {
                pause.resumed_at.is_some() && pause.resume_message_id.as_deref() == Some(message_id)
            })
    }

    /// Called from `BotWakeQueue::handle_bot_wake_tick`. Returns when to look next.
    pub(super) async fn process_quota_pauses(
        &mut self,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        match self.drive_quota_pauses(now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("quota pauses could not be processed: {error}");
                Some(now + Duration::minutes(1))
            }
        }
    }

    async fn drive_quota_pauses(&mut self, now: DateTime<Utc>) -> Result<Option<DateTime<Utc>>> {
        let store = self.runtime_store.clone();
        let auto_resume_enabled = store.bot_quota_auto_resume().await?;
        let quota_settings = store.agent_quota_settings().await.unwrap_or_default();
        let cached_view = self.cached_quota_view().await.ok();
        let quota_read_at = self.quotas_read_at(now);
        let mut next: Option<DateTime<Utc>> = None;
        let mut sooner = |at: DateTime<Utc>| {
            next = Some(next.map_or(at, |known| known.min(at)));
        };
        for pause in store.open_bot_quota_pauses().await? {
            let Some(item) = store.bot_assignment(&pause.assignment_id).await? else {
                store.clear_bot_quota_pause(&pause.assignment_id).await?;
                continue;
            };
            // Cancel if accepted, failed, lost, running again, continued, or
            // handed off to another worker in the same worktree.
            if item.state != BotAssignmentState::Stopped {
                store.clear_bot_quota_pause(&pause.assignment_id).await?;
                continue;
            }
            if store.newest_continuation(&item.id).await? != item.id {
                store.clear_bot_quota_pause(&pause.assignment_id).await?;
                continue;
            }
            if store
                .has_newer_bot_assignment_in_workspace(
                    &item.bot_id,
                    &item.workspace_id,
                    &item.id,
                    pause.stopped_at,
                )
                .await?
            {
                store.clear_bot_quota_pause(&pause.assignment_id).await?;
                continue;
            }
            let Some(session_id) = item.session_id.as_deref() else {
                continue;
            };
            let matches_live = self.sessions.get(session_id).is_some_and(|live| {
                live.running() && Some(live.instance_id()) == pause.session_instance
            });
            if !matches_live {
                continue;
            }
            let menu_open = self.session_has_quota_menu(session_id);
            if menu_open != pause.menu_open {
                store
                    .set_quota_pause_menu_open(&pause.assignment_id, menu_open, now)
                    .await?;
            }
            if !auto_resume_enabled {
                continue;
            }
            let canonical = canonical_agent_id(&item.agent_type);
            let readable_provider =
                canonical.is_some_and(|agent| quota_can_be_read(agent, &quota_settings.enabled_providers));
            let quota_state = match (readable_provider, canonical, cached_view.as_ref()) {
                (true, Some(agent), Some(view)) => account_quota_state(
                    view,
                    agent,
                    pause.account_key.as_deref(),
                    pause.stopped_at,
                    quota_read_at,
                ),
                _ => AccountQuotaState::Unreadable,
            };
            let ready = match quota_state {
                AccountQuotaState::StillExhausted => {
                    sooner(now + RECHECK_AFTER);
                    false
                }
                AccountQuotaState::Recovered { .. } => match (pause.kind, pause.resets_at) {
                    // For a rate limit with an explicit future cooldown, keep waiting
                    // so an unrelated full weekly/5h bar cannot bypass the cooldown.
                    (BotQuotaPauseKind::RateLimited, Some(resets_at)) if now < resets_at => {
                        sooner(resets_at);
                        false
                    }
                    _ => true,
                },
                AccountQuotaState::Unreadable => match pause.resets_at {
                    Some(resets_at) if now < resets_at => {
                        sooner(resets_at);
                        false
                    }
                    Some(_) => true,
                    None => false,
                },
            };
            if !ready {
                continue;
            }
            if store
                .bot_dispatch_state(&item.bot_id)
                .await?
                .paused_reason
                .is_some()
            {
                continue;
            }
            if menu_open {
                if pause.menu_notified_at.is_none()
                    && store
                        .mark_quota_menu_notified(&pause.assignment_id, pause.pause_epoch, now)
                        .await?
                {
                    store
                        .enqueue_quota_pause_wake(
                            &item,
                            BotWakeCause::QuotaMenuOpen,
                            pause.pause_epoch,
                            now,
                        )
                        .await?;
                    self.notice_bot_work(&item.bot_id);
                }
                sooner(now + RECHECK_AFTER);
                continue;
            }
            let blocked = self.agent_presence.asks_the_user(session_id)
                || self.phone_is_writing(session_id)
                || self.is_being_typed_into(session_id)
                || self.may_be_a_plain_shell(session_id)
                || !self.session_screen_safe_to_resume(session_id)
                || !self
                    .mutation_queue
                    .permits_workspace_execution(&store, &item.workspace_id, None)
                    .await;
            if blocked {
                sooner(now + RECHECK_AFTER);
                continue;
            }
            // Claim atomically before posting so restarts or concurrent ticks
            // never send the resume prompt twice for the same stop.
            if !store
                .claim_quota_resume(&pause.assignment_id, pause.pause_epoch, now)
                .await?
            {
                continue;
            }
            let bots = self
                .bots()
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            let bot_name = bots
                .bot(&item.bot_id)
                .map_or_else(String::new, |bot| bot.name.clone());
            let message = store
                .post_bot_instruction(&bot_name, &item, RESUME_PROMPT, None, now)
                .await?;
            store
                .set_quota_resume_message_id(
                    &pause.assignment_id,
                    pause.pause_epoch,
                    &message.id,
                    now,
                )
                .await?;
            self.notice_room(message.project_id.as_deref());
            self.look_at_rooms();
        }
        Ok(next)
    }

    /// Rebinds open quota pauses when surviving/reopened Terminals come back
    /// after a Host restart.
    pub(super) async fn rebind_recovered_quota_pauses(&self, now: DateTime<Utc>) -> Result<()> {
        for pause in self.runtime_store.open_bot_quota_pauses().await? {
            let Some(session_id) = pause.session_id.as_deref() else {
                continue;
            };
            let Some(session) = self.sessions.get(session_id).filter(|live| {
                live.running() && (live.recovered || live.agent_identity.resumed.is_some())
            }) else {
                continue;
            };
            self.runtime_store
                .rebind_bot_quota_pause(&pause.assignment_id, session.instance_id(), now)
                .await?;
            self.runtime_store
                .rebind_bot_assignment(&pause.assignment_id, session.instance_id())
                .await?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "bot_quota_recovery_tests.rs"]
mod bot_quota_recovery_tests;
