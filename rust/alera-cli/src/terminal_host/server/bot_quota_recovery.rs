//! Detects quota exhaustion and rate limiting on dispatched or followed Agents,
//! keeps messages queued while a quota/upgrade menu is open, notifies the lead
//! with the reason and explicit reset time, and sends one automatic resume when
//! the reset time arrives and the Terminal is safe for input.
use super::agent_key_screen::{classify_screen, render_terminal_screen, ScreenDecision};
use super::agent_title_state::AgentTitleState;
use super::background_agent_opening::is_temporary_bring_back_error;
use super::bot_quota_recovered::{
    account_quota_state, resolve_worker_account_key, AccountQuotaState,
};
use super::bot_worker_dispatch::worker_prompt_with;
use crate::management_actions::{DispatchRequest, Outcome, WorkerChoice, WorkerTarget};
use super::quota_screen::{
    classify_quota_text, inspect_terminal_quota, menu_has_explicit_esc_dismiss,
    parse_osc_7501_latest, raw_has_quota_menu, screen_is_safe_to_resume, Osc7501Status,
    QuotaScreenReading,
};
use super::room_requests::parse;
use super::terminal_model_picker::open_picker;
use super::terminal_startup_commands::provider_resume_id;
use super::work_titles::TitleOrigin;
use super::ServerActor;
use crate::agent_quota::{agent_quota_verdict, quota_can_be_read, QuotaVerdict};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::{AgentPresence, AgentPresenceState};
use crate::terminal_host::protocol::event;
use crate::terminal_host::resources::sealed_process_is_running;
use crate::terminal_host::session::Session;
use alera_core::agent_descriptor::canonical_agent_id;
use alera_core::runtime::{
    BotAssignment, BotAssignmentEvent, BotAssignmentState, BotQuotaHandover, BotQuotaPause,
    BotQuotaPauseKind, BotWakeCause, NewBotQuotaPause, NewQuotaHandover, QuotaHandoverMode,
    MAX_CONSECUTIVE_AUTO_RESUMES, MAX_QUOTA_HANDOVERS, MAX_TASK_BYTES,
    UNKNOWN_RESET_HANDOVER_AFTER_MINUTES,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QuotaAutoResumeRequest {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QuotaHandoverRequest {
    mode: Option<QuotaHandoverMode>,
    after_minutes: Option<i64>,
}

pub(super) fn quota_handover_should_trigger(
    pause: &BotQuotaPause,
    mode: QuotaHandoverMode,
    after_minutes: i64,
    now: DateTime<Utc>,
) -> bool {
    if mode == QuotaHandoverMode::Off {
        return false;
    }
    if pause.limit_reached_at.is_some()
        || pause.consecutive_auto_resumes >= MAX_CONSECUTIVE_AUTO_RESUMES
    {
        return true;
    }
    if pause.kind == BotQuotaPauseKind::RateLimited {
        return false;
    }
    match pause.resets_at {
        Some(resets_at) => resets_at - now > Duration::minutes(after_minutes),
        None => now - pause.stopped_at >= Duration::minutes(UNKNOWN_RESET_HANDOVER_AFTER_MINUTES),
    }
}

pub(super) fn build_handover_prompt(
    item: &BotAssignment,
    followups: &[String],
    last_words: Option<&str>,
    git_summary: &str,
) -> String {
    let mut prompt = format!(
        "Handover notice: the previous Agent ({}) paused because its quota ran out. Continue the existing work in this same worktree without redoing completed steps and without reverting, committing, or discarding any uncommitted changes.\n\n## Original Task\n{}\n",
        item.profile_name, item.task
    );
    if !followups.is_empty() {
        prompt.push_str("\n## Follow-Up Messages\n");
        for msg in followups {
            prompt.push_str(&format!("- {}\n", msg.trim()));
        }
    }
    if let Some(words) = last_words.map(str::trim).filter(|s| !s.is_empty()) {
        prompt.push_str("\n## Previous Agent's Last Words (UNVERIFIED)\n");
        prompt.push_str(words);
        prompt.push('\n');
    }
    if !git_summary.trim().is_empty() {
        prompt.push_str("\n## Current Git State\n");
        prompt.push_str(git_summary.trim());
        prompt.push('\n');
    }
    let ending = "\nFirst inspect the current files and git state above, verify what is already done, and then continue from where it stopped.\n";
    // The replacement is stored like any task, so it keeps to the same limit.
    let room = MAX_TASK_BYTES - ending.len();
    if prompt.len() > room {
        const CUT: &str = "\n(Shortened.)\n";
        let mut keep = room - CUT.len();
        while !prompt.is_char_boundary(keep) {
            keep -= 1;
        }
        prompt.truncate(keep);
        prompt.push_str(CUT);
    }
    prompt.push_str(ending);
    prompt
}

pub(super) fn format_git_handover_summary(workspace_path: &str) -> String {
    match alera_core::git::recent_work(workspace_path, 0) {
        Ok(work) => {
            let mut out = format!("Branch: {}\n", work.branch);
            if let Some(last) = work.commits.first() {
                out.push_str(&format!("Last commit: {} {}\n", last.id, last.subject));
            } else {
                out.push_str("Last commit: (none)\n");
            }
            if work.uncommitted_files.is_empty() {
                out.push_str("Uncommitted files: (none)\n");
            } else {
                out.push_str("Uncommitted files:\n");
                for file in &work.uncommitted_files {
                    out.push_str(&format!("- [{}] {}\n", file.change, file.path));
                }
            }
            out
        }
        Err(_) => "Git state could not be read automatically. Run git status first.".to_owned(),
    }
}

pub(super) const QUOTA_MENU_WORKER: &str = "Not sent yet: the Agent is stopped at a quota menu. Close the menu in its Terminal; Alera never chooses upgrade or model options.";
pub(super) const QUOTA_WAIT_WORKER: &str = "Not sent yet: the Agent is paused because its quota or rate limit was reached. Waiting until it resets or you continue it in its Terminal.";
pub(super) const RESUME_PROMPT: &str =
    "Quota reset time has been reached. Continue your previous work from where it stopped.";
const RECHECK_AFTER: Duration = Duration::seconds(15);
/// Work that cannot be moved or continued for this long is the lead's.
const STUCK_AFTER: Duration = Duration::minutes(30);
const STAGGER_INTERVAL: Duration = Duration::seconds(30);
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

/// For the lead when the Agent of paused work is gone and nothing took over:
/// waiting for the reset alone would not continue it.
pub(super) fn quota_agent_gone_detail(pause: &BotQuotaPause, ended_by_alera: bool) -> String {
    let happened = if ended_by_alera {
        "Alera ended the original Agent to hand this work over, and the handover did not start."
    } else {
        "Alera did not hand this work over, and the original Agent is no longer running."
    };
    let reset = pause
        .resets_at
        .map_or_else(|| "unknown".to_owned(), |at| at.to_rfc3339());
    format!(
        "{}\nReset time: {reset}\nNext step: {happened} Nothing restarts it by itself. Its Terminal tab and conversation are kept: after the reset, send it a message with alera.message_worker to bring it back, or ask the user to open that tab and resume the conversation. If neither works, give the remaining work to another Agent; uncommitted files are still in the worktree.",
        quota_pause_summary(pause)
    )
}

pub(super) fn quota_wake_detail(
    pause: &BotQuotaPause,
    menu_reminder: bool,
    auto_resume_enabled: bool,
    handed_over: Option<&BotQuotaHandover>,
) -> String {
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
    let next = if let Some(handover) = handed_over {
        format!(
            "Quota wait exceeded the handover threshold; this work was handed over to {} as assignment {}. The original Agent was ended.",
            handover.to_profile_name, handover.new_assignment_id
        )
    } else if pause.limit_reached_at.is_some()
        || pause.consecutive_auto_resumes >= MAX_CONSECUTIVE_AUTO_RESUMES
    {
        if pause.handover_notified_at.is_some() {
            "Alera already auto-resumed this work 3 times in a row and it hit quota again. Auto-resume is stopped, and Alera did not auto-hand over; please inspect quota or decide how to proceed.".to_owned()
        } else {
            "Alera already auto-resumed this work 3 times in a row and it hit quota again. Auto-resume is stopped; please inspect quota or decide how to proceed.".to_owned()
        }
    } else if pause.handover_notified_at.is_some() {
        "Quota wait exceeded the handover threshold, but Alera did not auto-hand over (ask-lead mode, user-named/followed Agent, no available replacement in dispatchOrder, a dispatch check refused it, handover cap of 2 reached, the original Agent could not be ended, or the launch failed). Please decide whether to wait or reassign."
            .to_owned()
    } else if pause.unverified_notified_at.is_some() {
        "Alera could not safely send the resume prompt (the tab, Agent, or conversation could not be verified, or the Terminal stayed busy), so nothing was sent. Please inspect or continue it manually.".to_owned()
    } else if !auto_resume_enabled {
        "Auto-resume after quota reset is turned off in settings, so Alera will NOT auto-retry."
            .to_owned()
    } else {
        match (pause.resets_at, pause.menu_open) {
            (Some(_), true) => {
                "A quota menu is open. Alera will not send text or Enter or choose upgrade/model options. When quota recovers, Alera will only send Esc if the menu explicitly allows dismissing with Esc; otherwise it will ask you to have the user close it.".to_owned()
            }
            (Some(_), false) => {
                "Alera will send one automatic resume prompt when this account's quota recovers or reset time arrives and the Terminal is ready.".to_owned()
            }
            (None, _) => {
                "Reset time is unknown. Alera will auto-resume only if a newer quota reading shows this account has recovered; otherwise it will NOT auto-retry.".to_owned()
            }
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

    pub(super) async fn set_bot_quota_handover(&self, payload: &Value) -> HostResult<Value> {
        let request: QuotaHandoverRequest = parse(payload)?;
        if request.mode.is_none() && request.after_minutes.is_none() {
            return Err(HostError::format("Missing handover setting."));
        }
        if let Some(minutes) = request.after_minutes {
            if !(1..=1440).contains(&minutes) {
                return Err(HostError::format(
                    "afterMinutes must be between 1 and 1440.",
                ));
            }
            self.runtime_store
                .set_bot_quota_handover_after_minutes(minutes)
                .await
                .map_err(|error| HostError::state(error.to_string()))?;
        }
        if let Some(mode) = request.mode {
            self.runtime_store
                .set_bot_quota_handover_mode(mode)
                .await
                .map_err(|error| HostError::state(error.to_string()))?;
        }
        self.notice_room(None);
        Ok(json!({"saved": true}))
    }

    async fn notify_handover_once(
        &self,
        item: &BotAssignment,
        pause: &BotQuotaPause,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if pause.handover_notified_at.is_none()
            && self
                .runtime_store
                .mark_quota_handover_notified(&pause.assignment_id, pause.pause_epoch, now)
                .await?
        {
            self.runtime_store
                .enqueue_quota_pause_wake(item, BotWakeCause::QuotaPaused, now)
                .await?;
            self.notice_bot_work(&item.bot_id);
        }
        Ok(())
    }

    /// Hands `item` to another available Agent from `agents.dispatchOrder` when
    /// the quota reset takes too long. The old Agent is ended first, so two
    /// never work in one worktree. True once the work has moved.
    async fn try_quota_handover(
        &mut self,
        item: &BotAssignment,
        pause: &BotQuotaPause,
        mode: QuotaHandoverMode,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let store = self.runtime_store.clone();
        if pause.handover_notified_at.is_some() || item.state != BotAssignmentState::Stopped {
            return Ok(false);
        }
        let (user_named, work_type) = store.bot_assignment_dispatch_meta(&item.id).await?;
        if mode == QuotaHandoverMode::AskLead
            || item.is_followed()
            || user_named
            || store.quota_handover_count_for(&item.id).await? >= MAX_QUOTA_HANDOVERS
        {
            self.notify_handover_once(item, pause, now).await?;
            return Ok(false);
        }
        // What may pass by itself is waited for, but not for ever.
        if self.is_in_use(item).await {
            if now - pause.stopped_at >= STUCK_AFTER {
                self.notify_handover_once(item, pause, now).await?;
            }
            return Ok(false);
        }
        let reviews = !store
            .management_preferences()
            .await?
            .preferences
            .mcp_auto_approve;
        if reviews || !store.quota_handover_allowed(&item.id).await? {
            self.notify_handover_once(item, pause, now).await?;
            return Ok(false);
        }
        let dispatch_req = DispatchRequest {
            work_type: work_type.clone(),
            user_message_id: None,
        };
        let excluded = canonical_agent_id(&item.agent_type);
        let Ok((profile, effective_choice, _, _)) = self
            .select_dispatch_target_excluding(
                &item.workspace_id,
                &WorkerChoice::default(),
                &dispatch_req,
                excluded,
            )
            .await
        else {
            self.notify_handover_once(item, pause, now).await?;
            return Ok(false);
        };
        let Ok(workspace) = self.management_workspace_target(&item.workspace_id).await else {
            self.notify_handover_once(item, pause, now).await?;
            return Ok(false);
        };
        // Whatever can be known to stop the start is asked before the Agent is
        // ended, because ending it cannot be taken back.
        if let Err(error) = self
            .check_agent_profile_launch(&workspace.workspace_id, &profile.id, &effective_choice)
            .await
        {
            tracing::warn!("a quota handover cannot start its Agent: {error}");
            self.notify_handover_once(item, pause, now).await?;
            return Ok(false);
        }
        // Ending the Agent forgets what it last said.
        let last_words = item.report.clone().or_else(|| {
            item.session_id
                .as_deref()
                .and_then(|sid| self.agent_presence.get(sid))
                .and_then(|p| p.last_assistant_message.clone())
        });
        if !self.end_paused_agent(item).await {
            self.notify_handover_once(item, pause, now).await?;
            return Ok(false);
        }
        let mut followups: Vec<String> = Vec::new();
        if let Ok(bot_msgs) = store
            .bot_sent_messages(&item.bot_id, Some(&item.id), 20)
            .await
        {
            for msg in bot_msgs {
                if msg.text.trim() != RESUME_PROMPT && !msg.text.trim().is_empty() {
                    followups.push(msg.text);
                }
            }
        }
        if let Ok(user_msgs) = store.user_messages_since_told(&item.id).await {
            for msg in user_msgs {
                if !msg.text.trim().is_empty() {
                    followups.push(format!("[User] {}", msg.text));
                }
            }
        }
        let git_summary = format_git_handover_summary(&workspace.path);
        let new_task = build_handover_prompt(item, &followups, last_words.as_deref(), &git_summary);
        let new_id = uuid::Uuid::new_v4().to_string();
        let Some(handover) = store
            .begin_quota_handover(
                NewQuotaHandover {
                    old_assignment_id: item.id.clone(),
                    new_assignment_id: new_id.clone(),
                    new_task: new_task.clone(),
                    profile_id: profile.id.clone(),
                    profile_name: profile.name.clone(),
                    agent_type: profile.agent_type.clone(),
                    work_type,
                },
                now,
            )
            .await?
        else {
            self.notify_handover_once(item, pause, now).await?;
            return Ok(false);
        };
        let report_format = store.bot_report_format().await.unwrap_or_default();
        let report_language = self.current_report_language().await;
        let mut request = json!({
            "workspaceId": workspace.workspace_id,
            "profileId": profile.id,
            "prompt": worker_prompt_with(&new_task, report_format, &report_language),
            "clientMutationId": new_id,
        });
        effective_choice.add_to(&mut request);
        let target = WorkerTarget {
            workspace,
            provider: profile.agent_type,
            profile_id: profile.id,
            profile_revision: profile.revision,
            profile_name: profile.name,
            dispatch: None,
            choice: effective_choice,
        };
        let outcome = self
            .launch_recorded_worker(
                None,
                &item.bot_id,
                &new_id,
                TitleOrigin::Given,
                &target,
                &request,
            )
            .await;
        let moved = !matches!(outcome, Outcome::Failed(_));
        if moved {
            // An uncertain start is never repeated: the new work stays and
            // tells the lead itself that it is unknown.
            store
                .complete_quota_handover(
                    &handover.old_assignment_id,
                    &handover.new_assignment_id,
                    now,
                )
                .await?;
            let _ = store
                .record_bot_report_format_sent(&handover.new_assignment_id, report_format)
                .await;
        } else {
            store
                .rollback_quota_handover(
                    &handover.old_assignment_id,
                    &handover.new_assignment_id,
                    now,
                )
                .await?;
            store
                .enqueue_quota_pause_wake(item, BotWakeCause::QuotaPaused, now)
                .await?;
        }
        self.notice_bot_work(&item.bot_id);
        self.notice_room(Some(&item.project_id));
        Ok(moved)
    }

    /// Whether somebody or something still uses the Agent or its worktree.
    async fn is_in_use(&self, item: &BotAssignment) -> bool {
        if item.background_until.is_some() || !item.background.is_empty() {
            return true;
        }
        if let Some(session_id) = item.session_id.as_deref() {
            if self.sessions.get(session_id).is_some_and(Session::running) {
                let working = self
                    .agent_presence
                    .get(session_id)
                    .is_some_and(|p| p.state == AgentPresenceState::Working);
                // Any question but the quota menu is the user's to answer.
                let asks = self.agent_presence.asks_the_user(session_id)
                    && !self.session_has_quota_menu(session_id);
                if working
                    || asks
                    || self.phone_is_writing(session_id)
                    || self.is_being_typed_into(session_id)
                {
                    return true;
                }
            }
        }
        !self
            .mutation_queue
            .permits_workspace_execution(&self.runtime_store, &item.workspace_id, None)
            .await
    }

    /// Ends the process of a paused Agent and keeps its tab, history and
    /// conversation. False unless the process is known to be gone.
    pub(super) async fn end_paused_agent(&mut self, item: &BotAssignment) -> bool {
        let Some(session_id) = item.session_id.clone() else {
            return true;
        };
        let Some(session) = self.sessions.get(&session_id) else {
            return true;
        };
        if !session.running() {
            return true;
        }
        // Another process in this Terminal is not the one that was paused.
        if Some(session.instance_id()) != item.session_instance {
            return false;
        }
        let shell = session.shell_process();
        self.disarm_terminal_pulse(&session_id);
        self.cleanup_orchestration_for_closed_session(
            &session_id,
            "ended to hand its work to another Agent",
        )
        .await;
        self.flush_all_output(&session_id);
        if let Some(mut session) = self.sessions.remove(&session_id) {
            let clients: Vec<u64> = session.clients.iter().copied().collect();
            let exited = json!({ "sessionId": session_id, "exitCode": 1 });
            self.broadcast(&clients, event("exit", exited));
            // Not `handle_exit`: that forgets the shell the sweep needs.
            session
                .terminate(false, &self.history, self.config.scrollback_bytes as usize)
                .await;
        }
        self.agent_presence.remove(&session_id);
        self.broadcast_agent_presence_changed();
        let Some(shell) = shell else {
            return true;
        };
        for _ in 0..40 {
            if !sealed_process_is_running(shell) {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        false
    }

    /// Runs on Host restart. A handover that was interrupted is never started
    /// again: its new work is there and says itself if nobody knows whether its
    /// Agent started. One whose start had failed is taken back.
    pub(super) async fn settle_interrupted_quota_handovers(
        &self,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let store = &self.runtime_store;
        for handover in store.starting_quota_handovers().await? {
            let (old, new) = (&handover.old_assignment_id, &handover.new_assignment_id);
            let failed = store
                .bot_assignment(new)
                .await?
                .is_some_and(|item| item.state == BotAssignmentState::Failed);
            if !failed {
                store.complete_quota_handover(old, new, now).await?;
                continue;
            }
            store.rollback_quota_handover(old, new, now).await?;
            if let Some(item) = store.bot_assignment(old).await? {
                store
                    .enqueue_quota_pause_wake(&item, BotWakeCause::QuotaPaused, now)
                    .await?;
                self.notice_bot_work(&item.bot_id);
            }
        }
        Ok(())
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
                    account_key: account_key.clone(),
                },
                now,
            )
            .await?;
        if is_new {
            if let Some(agent) = canonical_agent_id(&item.agent_type) {
                let acct_key = account_key.as_deref().unwrap_or("default");
                store
                    .halt_quota_account_resumes(agent, acct_key, &item.id, now)
                    .await?;
            }
        }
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
                .enqueue_quota_pause_wake(&stopped, BotWakeCause::QuotaPaused, now)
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

    async fn verify_rebound_session(
        &self,
        item: &BotAssignment,
        pause: &BotQuotaPause,
        session_id: &str,
    ) -> Result<bool> {
        let Some(live) = self.sessions.get(session_id).filter(|s| s.running()) else {
            return Ok(false);
        };
        let expected_tab = pause.tab_id.as_deref().or(item.tab_id.as_deref());
        if let Some(tab_id) = expected_tab {
            if live.tab_id != tab_id {
                return Ok(false);
            }
        }
        let tab = self.runtime_store.find_workspace_tab(&live.tab_id).await?;
        if let Some(tab) = tab.as_ref() {
            if tab.workspace_id != item.workspace_id {
                return Ok(false);
            }
        }
        // The very process that was paused needs no proof of what runs in it.
        let same_process = Some(live.instance_id()) == pause.session_instance;
        let trusted = same_process || live.recovered;
        let expected_agent = canonical_agent_id(&item.agent_type);
        let live_agent = self.agent_in(session_id).or_else(|| {
            tab.as_ref()
                .and_then(|t| t.payload.get("agentType").and_then(Value::as_str))
                .map(str::to_owned)
        });
        match (expected_agent, live_agent.as_deref()) {
            (Some(exp), Some(found)) if canonical_agent_id(found) != Some(exp) => return Ok(false),
            (Some(_), None) if !trusted => return Ok(false),
            _ => {}
        }
        let expected_conv = pause
            .conversation_id
            .as_deref()
            .or(item.conversation_id.as_deref());
        let presence_conv = self
            .agent_presence
            .get(session_id)
            .and_then(|p| p.conversation_id.as_deref())
            .filter(|id| !id.is_empty());
        let title_conv = tab
            .as_ref()
            .and_then(AgentTitleState::read)
            .map(|s| s.conversation_id)
            .filter(|id| !id.is_empty());
        let resume_conv = tab
            .as_ref()
            .and_then(provider_resume_id)
            .map(|(_, id)| id)
            .filter(|id| !id.is_empty());
        let seen_convs: Vec<&str> = [presence_conv, title_conv.as_deref(), resume_conv.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        match expected_conv {
            Some(expected) => {
                if seen_convs.iter().any(|found| *found != expected) {
                    return Ok(false);
                }
                if !trusted && !seen_convs.contains(&expected) {
                    return Ok(false);
                }
            }
            None if !trusted => {
                return Ok(false);
            }
            None => {}
        }
        Ok(true)
    }

    async fn notify_unverified_once(
        &self,
        item: &BotAssignment,
        pause: &BotQuotaPause,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if pause.unverified_notified_at.is_none()
            && self
                .runtime_store
                .mark_quota_unverified_notified(&pause.assignment_id, pause.pause_epoch, now)
                .await?
        {
            self.runtime_store
                .enqueue_quota_pause_wake(item, BotWakeCause::QuotaPaused, now)
                .await?;
            self.notice_bot_work(&item.bot_id);
        }
        Ok(())
    }

    /// The resume has been due for long and the Terminal never took it.
    async fn give_up_if_stuck(
        &self,
        item: &BotAssignment,
        pause: &BotQuotaPause,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let due = pause
            .resets_at
            .map_or(pause.stopped_at, |at| at.max(pause.stopped_at));
        if now - due >= STUCK_AFTER {
            self.notify_unverified_once(item, pause, now).await?;
        }
        Ok(())
    }

    fn try_dismiss_quota_menu(&mut self, session_id: &str) -> bool {
        let Some(session) = self.sessions.get(session_id) else {
            return false;
        };
        let raw_bytes = session.exact_tail_bytes(TAIL_BYTES);
        let raw_text = String::from_utf8_lossy(&raw_bytes);
        let dims = session.current_dims;
        let instance_id = session.instance_id();
        if !menu_has_explicit_esc_dismiss(&raw_text, dims) {
            return false;
        }
        let Ok(rendered) = render_terminal_screen(instance_id, &raw_bytes, dims) else {
            return false;
        };
        // Never touch a Devin model picker or any prompt classified as Blocked.
        if open_picker(&rendered.raw_lines).is_some() {
            return false;
        }
        if !matches!(
            classify_screen(&rendered, &[]),
            ScreenDecision::DismissOnly { .. }
        ) {
            return false;
        }
        self.queue_orchestration_control(session_id, b"\x1b")
            .is_ok()
    }

    async fn drive_quota_pauses(&mut self, now: DateTime<Utc>) -> Result<Option<DateTime<Utc>>> {
        let store = self.runtime_store.clone();
        let auto_resume_enabled = store.bot_quota_auto_resume().await?;
        let handover_mode = store.bot_quota_handover_mode().await?;
        let handover_after_minutes = store.bot_quota_handover_after_minutes().await?;
        let quota_settings = store.agent_quota_settings().await.unwrap_or_default();
        let cached_view = self.cached_quota_view().await.ok();
        let quota_read_at = self.quotas_read_at(now);
        let mut next: Option<DateTime<Utc>> = None;
        let mut sooner = |at: DateTime<Utc>| {
            next = Some(next.map_or(at, |known| known.min(at)));
        };
        let mut resumed_accounts: HashSet<(String, String)> = HashSet::new();
        let mut busy_accounts: HashSet<(String, String)> = HashSet::new();
        let mut active_accounts: Vec<(String, String)> = Vec::new();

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
            let canonical = canonical_agent_id(&item.agent_type);
            let agent_key = canonical.unwrap_or(&item.agent_type).to_owned();
            let account_key = pause.account_key.as_deref().unwrap_or("default").to_owned();
            let acct_pair = (agent_key.clone(), account_key.clone());
            active_accounts.push(acct_pair.clone());
            if let Some(session_id) = item.session_id.as_deref() {
                let matches_live = self.sessions.get(session_id).is_some_and(|live| {
                    live.running() && Some(live.instance_id()) == pause.session_instance
                });
                if matches_live {
                    let menu_open = self.session_has_quota_menu(session_id);
                    if menu_open != pause.menu_open {
                        store
                            .set_quota_pause_menu_open(&pause.assignment_id, menu_open, now)
                            .await?;
                    }
                }
            }
            let acct_state = store
                .bot_quota_account_state(&agent_key, &account_key)
                .await?;
            let since = acct_state
                .as_ref()
                .and_then(|s| s.halted_at)
                .map_or(pause.stopped_at, |h| h.max(pause.stopped_at));
            let readable_provider = canonical
                .is_some_and(|agent| quota_can_be_read(agent, &quota_settings.enabled_providers));
            let quota_state = match (readable_provider, canonical, cached_view.as_ref()) {
                (true, Some(agent), Some(view)) => account_quota_state(
                    view,
                    agent,
                    pause.account_key.as_deref(),
                    since,
                    pause.resets_at,
                    now,
                    quota_read_at,
                ),
                _ => AccountQuotaState::Unreadable,
            };
            let cooling = pause.kind == BotQuotaPauseKind::RateLimited
                && pause.resets_at.is_some_and(|at| now < at);
            let given_up = pause.limit_reached_at.is_some()
                || pause.consecutive_auto_resumes >= MAX_CONSECUTIVE_AUTO_RESUMES;
            // Quota that is back lets the original Agent go on.
            let recovered = matches!(quota_state, AccountQuotaState::Recovered { .. }) && !cooling;
            if quota_handover_should_trigger(&pause, handover_mode, handover_after_minutes, now)
                && (given_up || !recovered)
            {
                if self
                    .try_quota_handover(&item, &pause, handover_mode, now)
                    .await?
                {
                    continue;
                }
                sooner(now + RECHECK_AFTER);
            }
            if !auto_resume_enabled {
                continue;
            }
            if given_up {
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
            if resumed_accounts.contains(&acct_pair) || busy_accounts.contains(&acct_pair) {
                sooner(now + STAGGER_INTERVAL);
                continue;
            }
            // A halt whose own pause is over no longer holds the others.
            if let Some(by) = acct_state
                .as_ref()
                .filter(|state| state.halted_at.is_some())
                .and_then(|state| state.halted_by_assignment_id.as_deref())
            {
                let open = store
                    .bot_quota_pause(by)
                    .await?
                    .is_some_and(|other| other.resumed_at.is_none());
                if !open && quota_state != AccountQuotaState::StillExhausted {
                    store
                        .clear_quota_account_halt(&agent_key, &account_key)
                        .await?;
                }
            }
            let acct_state = store
                .bot_quota_account_state(&agent_key, &account_key)
                .await?;
            if let Some(halted_at) = acct_state.as_ref().and_then(|s| s.halted_at) {
                let cleared = match quota_state {
                    AccountQuotaState::Recovered { read_at } if read_at > halted_at => !matches!(
                        (pause.kind, pause.resets_at),
                        (BotQuotaPauseKind::RateLimited, Some(at)) if now < at
                    ),
                    // Clear on Unreadable once resetsAt has passed even when the
                    // provider normally supports quota lookups (e.g. failed fetch,
                    // expired login, or missing account in cache).
                    AccountQuotaState::Unreadable => pause
                        .resets_at
                        .is_some_and(|at| now >= at && at > halted_at),
                    AccountQuotaState::StillExhausted | AccountQuotaState::Recovered { .. } => {
                        false
                    }
                };
                if !cleared {
                    sooner(now + RECHECK_AFTER);
                    continue;
                }
                store
                    .clear_quota_account_halt(&agent_key, &account_key)
                    .await?;
            }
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
            if let Some(state) = &acct_state {
                let earliest_next = state.last_resumed_at + STAGGER_INTERVAL;
                if now < earliest_next {
                    sooner(earliest_next);
                    busy_accounts.insert(acct_pair);
                    continue;
                }
            }
            // Skip past entries that already notified the lead as unverified or
            // stuck at a non-dismissable menu so they do not starve later workers.
            if pause.unverified_notified_at.is_some() {
                continue;
            }
            let Some(orig_session_id) = item.session_id.clone() else {
                self.notify_unverified_once(&item, &pause, now).await?;
                continue;
            };
            let is_live = self
                .sessions
                .get(&orig_session_id)
                .is_some_and(Session::running);
            let session_id = if is_live {
                let matches_instance = self
                    .sessions
                    .get(&orig_session_id)
                    .is_some_and(|live| Some(live.instance_id()) == pause.session_instance);
                if !self
                    .verify_rebound_session(&item, &pause, &orig_session_id)
                    .await?
                {
                    self.notify_unverified_once(&item, &pause, now).await?;
                    continue;
                }
                if !matches_instance {
                    let live = &self.sessions[&orig_session_id];
                    let instance = live.instance_id();
                    let tab_id = live.tab_id.clone();
                    store
                        .rebind_bot_quota_pause_session(
                            &pause.assignment_id,
                            &orig_session_id,
                            instance,
                            Some(&tab_id),
                            now,
                        )
                        .await?;
                    store
                        .rebind_bot_assignment(&pause.assignment_id, instance)
                        .await?;
                }
                orig_session_id
            } else {
                match self.bring_back_worker(item.clone()).await {
                    Ok(reopened) => {
                        let (Some(new_session), Some(new_instance)) =
                            (reopened.session_id.clone(), reopened.session_instance)
                        else {
                            self.notify_unverified_once(&item, &pause, now).await?;
                            continue;
                        };
                        store
                            .rebind_bot_quota_pause_session(
                                &pause.assignment_id,
                                &new_session,
                                new_instance,
                                reopened.tab_id.as_deref(),
                                now,
                            )
                            .await?;
                        busy_accounts.insert(acct_pair);
                        sooner(now + RECHECK_AFTER);
                        continue;
                    }
                    Err(error) if is_temporary_bring_back_error(&error) => {
                        self.give_up_if_stuck(&item, &pause, now).await?;
                        sooner(now + RECHECK_AFTER);
                        continue;
                    }
                    Err(_) => {
                        self.notify_unverified_once(&item, &pause, now).await?;
                        continue;
                    }
                }
            };
            if !self.is_ready_again(&session_id) {
                self.give_up_if_stuck(&item, &pause, now).await?;
                sooner(now + RECHECK_AFTER);
                continue;
            }
            let menu_open = self.session_has_quota_menu(&session_id);
            if menu_open != pause.menu_open {
                store
                    .set_quota_pause_menu_open(&pause.assignment_id, menu_open, now)
                    .await?;
            }
            if menu_open {
                let can_try_dismiss = pause.menu_dismiss_epoch != Some(pause.pause_epoch)
                    && !self.phone_is_writing(&session_id)
                    && !self.is_being_typed_into(&session_id);
                if can_try_dismiss {
                    let tail = self
                        .sessions
                        .get(&session_id)
                        .map(|s| (s.exact_tail_bytes(TAIL_BYTES), s.current_dims));
                    let can_esc = tail.as_ref().is_some_and(|(bytes, dims)| {
                        menu_has_explicit_esc_dismiss(&String::from_utf8_lossy(bytes), *dims)
                    });
                    if can_esc
                        && store
                            .mark_quota_menu_dismiss_attempted(
                                &pause.assignment_id,
                                pause.pause_epoch,
                                now,
                            )
                            .await?
                        && self.try_dismiss_quota_menu(&session_id)
                    {
                        sooner(now + RECHECK_AFTER);
                        continue;
                    }
                }
                if pause.menu_notified_at.is_none()
                    && store
                        .mark_quota_menu_notified(&pause.assignment_id, pause.pause_epoch, now)
                        .await?
                {
                    store
                        .enqueue_quota_pause_wake(&item, BotWakeCause::QuotaMenuOpen, now)
                        .await?;
                    self.notice_bot_work(&item.bot_id);
                }
                sooner(now + RECHECK_AFTER);
                continue;
            }
            let agent_busy = self
                .agent_presence
                .get(&session_id)
                .is_some_and(|p| p.state != AgentPresenceState::Done);
            // Messages held by this pause follow the resume; only one that is
            // being typed now is in the way.
            let typing = store.has_sending_room_message(&item.id).await?;
            let blocked = agent_busy
                || typing
                || self.agent_presence.asks_the_user(&session_id)
                || self.phone_is_writing(&session_id)
                || self.is_being_typed_into(&session_id)
                || self.may_be_a_plain_shell(&session_id)
                || !self.session_screen_safe_to_resume(&session_id)
                || !self
                    .mutation_queue
                    .permits_workspace_execution(&store, &item.workspace_id, None)
                    .await;
            if blocked {
                self.give_up_if_stuck(&item, &pause, now).await?;
                sooner(now + RECHECK_AFTER);
                continue;
            }
            let bots = self
                .bots()
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            let bot_name = bots
                .bot(&item.bot_id)
                .map_or_else(String::new, |bot| bot.name.clone());
            // Claimed and queued together, so a restart never sends it twice
            // and never loses it.
            let Some(message) = store
                .claim_and_post_quota_resume(
                    &item,
                    pause.pause_epoch,
                    &bot_name,
                    RESUME_PROMPT,
                    now,
                )
                .await?
            else {
                continue;
            };
            store
                .record_quota_account_resume(&agent_key, &account_key, &item.id, now)
                .await?;
            resumed_accounts.insert(acct_pair);
            sooner(now + STAGGER_INTERVAL);
            self.notice_room(message.project_id.as_deref());
            self.look_at_rooms();
        }
        store
            .clear_quota_account_halts_not_in(&active_accounts)
            .await?;
        Ok(next)
    }

    /// Rebinds open quota pauses when surviving/reopened Terminals come back
    /// after a Host restart and identity matches the same tab, Agent, and conversation.
    pub(super) async fn rebind_recovered_quota_pauses(&self, now: DateTime<Utc>) -> Result<()> {
        for pause in self.runtime_store.open_bot_quota_pauses().await? {
            let Some(session_id) = pause.session_id.as_deref() else {
                continue;
            };
            let Some(item) = self
                .runtime_store
                .bot_assignment(&pause.assignment_id)
                .await?
            else {
                continue;
            };
            let Some(session) = self.sessions.get(session_id).filter(|live| {
                live.running() && (live.recovered || live.agent_identity.resumed.is_some())
            }) else {
                continue;
            };
            if !self
                .verify_rebound_session(&item, &pause, session_id)
                .await?
            {
                continue;
            }
            let instance = session.instance_id();
            let tab_id = session.tab_id.clone();
            self.runtime_store
                .rebind_bot_quota_pause_session(
                    &pause.assignment_id,
                    session_id,
                    instance,
                    Some(&tab_id),
                    now,
                )
                .await?;
            self.runtime_store
                .rebind_bot_assignment(&pause.assignment_id, instance)
                .await?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "bot_quota_recovery_tests.rs"]
mod bot_quota_recovery_tests;

#[cfg(test)]
#[path = "bot_quota_handover_tests.rs"]
mod bot_quota_handover_tests;
