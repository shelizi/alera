//! Tells a Bot about two things no state of its worker shows: that nothing was
//! heard from it for long, and that another Agent works in the same worktree.
//! A failure here is only logged, like in `bot_worker_tracking`.
use super::ServerActor;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::session::Session;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState, BotWake, BotWakeCause, USER_ASSIGNMENTS,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The default. Hooks fire when a tool starts and ends, so a long build is
/// silent too.
#[cfg(test)]
pub(super) const STALLED_AFTER: Duration = Duration::minutes(20);
const MAX_OTHERS: usize = 10;
const MAX_PROMPT_CHARS: usize = 120;

impl ServerActor {
    /// Every other Agent that is in the middle of a turn in this worktree.
    pub(super) fn agents_at_work_beside(
        &self,
        workspace: &str,
        handle: Option<&str>,
    ) -> Vec<Value> {
        let mut found: Vec<_> = self
            .sessions
            .iter()
            .filter(|(id, session)| {
                session.workspace_id == workspace
                    && session.running()
                    && Some(id.as_str()) != handle
            })
            .filter_map(|(id, session)| {
                let seen = self.agent_presence.get(id)?;
                (seen.state != AgentPresenceState::Done).then(|| {
                    let prompt = seen.prompt.split_whitespace().collect::<Vec<_>>().join(" ");
                    json!({"handle":id,"tabId":session.tab_id,"agent":seen.agent_type,
                        "state":seen.state.as_str(),
                        "prompt":prompt.chars().take(MAX_PROMPT_CHARS).collect::<String>()})
                })
            })
            .collect();
        found.sort_by_key(|other| other["handle"].as_str().map(str::to_owned));
        found.truncate(MAX_OTHERS);
        found
    }

    /// Adds who else works there, if anyone does.
    pub(super) fn show_agents_beside(
        &self,
        item: &mut Value,
        workspace: &str,
        handle: Option<&str>,
    ) {
        let others = self.agents_at_work_beside(workspace, handle);
        if !others.is_empty() {
            item["othersWorkingHere"] = json!(others);
            item["sharedWorktreeNote"] = json!(
                "Other Agents work in this worktree right now, so their changes can collide."
            );
        }
    }

    /// The last sign of life, or None when the worker is not silently at work.
    fn last_progress(&self, item: &BotAssignment) -> Option<DateTime<Utc>> {
        if item.state != BotAssignmentState::Running || item.waiting_since.is_some() {
            return None;
        }
        let handle = item.session_id.as_deref()?;
        let same = self.sessions.get(handle).is_some_and(|live| {
            live.running() && Some(live.instance_id()) == item.session_instance
        });
        let mut last = item.updated_at.max(super::host_status::host_started_at());
        match self.agent_presence.get(handle) {
            Some(seen) if seen.state == AgentPresenceState::Working => {
                last = last.max(seen.updated_at)
            }
            Some(_) => return None,
            // A new Host has not heard from it yet.
            None => {}
        }
        same.then_some(last)
    }

    /// When this turn started running (bounded by Host start time so a restart
    /// does not burst reminders), or None if not actively working in a live
    /// Terminal.
    pub(super) fn running_since(&self, item: &BotAssignment) -> Option<DateTime<Utc>> {
        if item.state != BotAssignmentState::Running
            || item.waiting_since.is_some()
            || item.bot_id == USER_ASSIGNMENTS
            || item.is_of_a_bot()
        {
            return None;
        }
        let handle = item.session_id.as_deref()?;
        let same = self.sessions.get(handle).is_some_and(|live| {
            live.running() && Some(live.instance_id()) == item.session_instance
        });
        if !same {
            return None;
        }
        if let Some(seen) = self.agent_presence.get(handle) {
            if seen.state != AgentPresenceState::Working {
                return None;
            }
        }
        Some(item.updated_at.max(super::host_status::host_started_at()))
    }

    /// Returns when to look again. Without work under way nothing is timed.
    pub(super) async fn notice_stalled_workers(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        match self.find_stalled_workers(now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("silent workers were not looked for: {error}");
                None
            }
        }
    }

    async fn find_stalled_workers(&self, now: DateTime<Utc>) -> Result<Option<DateTime<Utc>>> {
        let store = &self.runtime_store;
        let silent_for = Duration::minutes(store.keep_warm_settings().await?.silent_minutes);
        let mut next = self.look_after_external_work(silent_for, now).await?;
        for item in store.open_bot_assignments().await? {
            if item.is_external()
                || item.state != BotAssignmentState::Running
                || item.bot_id == USER_ASSIGNMENTS
                || !self.reports_automatically(&item.agent_type).await
            {
                continue;
            }
            let mut due = now + silent_for;
            if let Some(progress) = self.last_progress(&item) {
                if now - progress >= silent_for {
                    store.note_stalled_bot_worker(&item, progress, now).await?;
                } else {
                    due = progress + silent_for;
                }
            }
            next = Some(next.map_or(due, |known| known.min(due)));
        }
        Ok(next)
    }

    /// A worker that starts where another Agent already works.
    pub(super) async fn note_shared_start(&self, id: &str) {
        let result: Result<()> = async {
            let store = &self.runtime_store;
            let Some(item) = store.bot_assignment(id).await? else {
                return Ok(());
            };
            let others = self.agents_at_work_beside(&item.workspace_id, item.session_id.as_deref());
            if !others.is_empty() && item.bot_id != USER_ASSIGNMENTS {
                store.note_shared_worktree(&[&item], Utc::now()).await?;
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("a shared worktree was not noticed: {error}");
        }
    }

    /// Call when the Agent in this Terminal begins a turn.
    pub(super) async fn notice_shared_worktree(&self, handle: &str, now: DateTime<Utc>) {
        let Some(workspace) = self
            .sessions
            .get(handle)
            .map(|live| live.workspace_id.clone())
        else {
            return;
        };
        let others = self.agents_at_work_beside(&workspace, Some(handle));
        if others.is_empty() {
            return;
        }
        let result: Result<()> = async {
            let open = self.runtime_store.open_bot_assignments().await?;
            let mut by_bot: BTreeMap<&str, Vec<&BotAssignment>> = BTreeMap::new();
            for item in &open {
                let at_work = item.session_id.as_deref().is_some_and(|id| {
                    id == handle || others.iter().any(|other| other["handle"] == id)
                });
                if at_work
                    && item.workspace_id == workspace
                    && item.state == BotAssignmentState::Running
                    && item.bot_id != USER_ASSIGNMENTS
                {
                    by_bot.entry(&item.bot_id).or_default().push(item);
                }
            }
            for (bot, items) in by_bot {
                if self.runtime_store.note_shared_worktree(&items, now).await? {
                    self.notice_bot_work(bot);
                }
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("a shared worktree was not noticed: {error}");
        }
    }

    /// What the message to the Bot adds, or None when it has passed.
    pub(super) async fn wake_detail(
        &self,
        wake: &BotWake,
        item: &BotAssignment,
        now: DateTime<Utc>,
    ) -> Result<Option<String>> {
        let store = &self.runtime_store;
        if item.is_external() && wake.cause != BotWakeCause::Shared {
            let stalled = (wake.cause == BotWakeCause::Stalled).then_some(wake.created_at);
            let detail = self.external_wake_detail(item, stalled).await?;
            if detail.is_none() {
                store.consume_bot_wake(&wake.id).await?;
            }
            return Ok(detail);
        }
        match wake.cause {
            BotWakeCause::Stalled => {
                let silent = self
                    .last_progress(item)
                    .filter(|last| *last <= wake.created_at);
                if silent.is_none() {
                    store.consume_bot_wake(&wake.id).await?;
                }
                Ok(silent.map(|last| (now - last).num_minutes().to_string()))
            }
            BotWakeCause::Shared => {
                let others =
                    self.agents_at_work_beside(&item.workspace_id, item.session_id.as_deref());
                if others.is_empty() {
                    store.drop_bot_wake(&wake.id).await?;
                    return Ok(None);
                }
                let names: Vec<_> = others
                    .iter()
                    .map(|other| {
                        format!(
                            "{} in tab {}",
                            other["agent"].as_str().unwrap_or("Agent"),
                            other["tabId"].as_str().unwrap_or_default()
                        )
                    })
                    .collect();
                Ok(Some(names.join(", ")))
            }
            BotWakeCause::Unaccepted => {
                Ok(Some(super::bot_unaccepted_work::reported_ago(item, now)))
            }
            BotWakeCause::LongRunning => {
                let active = self
                    .running_since(item)
                    .filter(|since| *since <= wake.created_at);
                if active.is_none() {
                    store.consume_bot_wake(&wake.id).await?;
                    return Ok(None);
                }
                Ok(Some(super::bot_unaccepted_work::elapsed_text(
                    item.updated_at,
                    now,
                )))
            }
            BotWakeCause::Answered | BotWakeCause::Progress => {
                let answer = match &wake.message_id {
                    Some(id) => store.room_message(id).await?,
                    None => None,
                };
                if answer.is_none() {
                    store.consume_bot_wake(&wake.id).await?;
                }
                Ok(answer.map(|answer| answer.text))
            }
            BotWakeCause::Undelivered => {
                let message = match &wake.message_id {
                    Some(id) => store.room_message(id).await?,
                    None => None,
                };
                let Some(message) = message else {
                    store.consume_bot_wake(&wake.id).await?;
                    return Ok(None);
                };
                let state = match message.delivery {
                    Some(alera_core::runtime::RoomDelivery::Uncertain) => "unknown",
                    _ => "not sent",
                };
                let reason = message
                    .problem
                    .as_deref()
                    .unwrap_or("The worker became unavailable.");
                let preview: String = message.text.chars().take(300).collect();
                Ok(Some(format!(
                    "Message {} ({state}): {reason}\nText: {preview}",
                    message.id
                )))
            }
            BotWakeCause::QuotaPaused => {
                let Some(pause) = store.bot_quota_pause(&item.id).await? else {
                    store.consume_bot_wake(&wake.id).await?;
                    return Ok(None);
                };
                let handover = store.quota_handover_of(&item.id).await?;
                if pause.resumed_at.is_some() && handover.is_none() {
                    store.consume_bot_wake(&wake.id).await?;
                    return Ok(None);
                }
                if handover.is_none() {
                    let ended = store.quota_handover_failed(&item.id).await?;
                    let gone = pause.handover_notified_at.is_some()
                        && !item.session_id.as_deref().is_some_and(|id| {
                            self.sessions.get(id).is_some_and(Session::running)
                        });
                    if ended || gone {
                        return Ok(Some(super::bot_quota_recovery::quota_agent_gone_detail(
                            &pause, ended,
                        )));
                    }
                }
                let auto_resume = store.bot_quota_auto_resume().await.unwrap_or(true);
                Ok(Some(super::bot_quota_recovery::quota_wake_detail(
                    &pause,
                    false,
                    auto_resume,
                    handover.as_ref(),
                )))
            }
            BotWakeCause::QuotaMenuOpen => {
                let Some(pause) = store.bot_quota_pause(&item.id).await? else {
                    store.consume_bot_wake(&wake.id).await?;
                    return Ok(None);
                };
                if pause.resumed_at.is_some() || !pause.menu_open {
                    store.consume_bot_wake(&wake.id).await?;
                    return Ok(None);
                }
                Ok(Some(super::bot_quota_recovery::quota_wake_detail(
                    &pause, true, true, None,
                )))
            }
            _ => Ok(Some(String::new())),
        }
    }
}

#[cfg(test)]
#[path = "bot_worker_watch_tests.rs"]
mod bot_worker_watch_tests;
