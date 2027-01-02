use super::work_titles::TitleMoment;
use serde_json::json;

use crate::agent_status::{
    asked_questions, hook_event_awaits_input, hook_event_background_work,
    hook_event_closes_session, hook_event_resets_session, normalize_hook_event, resolve_agent_status_identity, AgentHookEvent, NormalizedAgentStatus,
    AGENT_STATUS_IDENTITY_STALE_THRESHOLD,
};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;

use super::agent_title_events::HookContextBinding;
use super::bot_worker_tracking::WorkerStatus;
use super::{agent_hook_settings::AgentHookSettingsQuery, ServerActor};

impl ServerActor {
    pub(super) async fn follow_agent_hook_event(&mut self, mut event: AgentHookEvent) {
        let Some(session) = self.sessions.get(&event.terminal_session_id) else {
            tracing::debug!(provider = %event.agent_type, reason = "unknown_session", "Agent Hook ignored");
            return;
        };
        self.begin_hook_watch(&event.agent_type);
        let display_workspace_id = session.workspace_id.clone();
        let tab_id = session.tab_id.clone();
        if event.agent_type == "fx" && event.workspace_id.is_empty() && event.tab_id.is_empty() {
            event.workspace_id = display_workspace_id.clone();
            event.tab_id = tab_id.clone();
        }
        if tab_id != event.tab_id {
            tracing::debug!(provider = %event.agent_type, reason = "tab_mismatch", "Agent Hook ignored");
            return;
        }
        if display_workspace_id != event.workspace_id {
            // A shell started in an earlier workspace retains the original
            // ALERA_WORKSPACE_ID even when its live PTY is reparented. Accept
            // this *exact* recorded origin, never arbitrary hook identities.
            let recorded_origin = self
                .runtime_store
                .find_workspace_tab(&tab_id)
                .await
                .ok()
                .flatten()
                .and_then(|tab| {
                    tab.payload
                        .get("terminalExecutionWorkspaceId")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                });
            if recorded_origin.as_deref() != Some(event.workspace_id.as_str()) {
                tracing::debug!(provider = %event.agent_type, reason = "workspace_mismatch", "Agent Hook ignored");
                return;
            }
        }
        // Agent status is displayed with the tab's *new* workspace, while
        // the running process and original shell environment stay unchanged.
        event.workspace_id = display_workspace_id;
        let pending_prompt = self
            .runtime_store
            .find_workspace_tab(&session.tab_id)
            .await
            .ok()
            .flatten()
            .and_then(|tab| tab.payload.get("pendingAgentPrompt").cloned())
            .is_some_and(|pending| {
                pending.get("agent").and_then(serde_json::Value::as_str)
                    == Some(event.agent_type.as_str())
            });
        // Conversation IDs are provider history pointers, not live status.
        // Persist them even when presence notifications are disabled; only
        // the exact authenticated Host session/workspace/tab reaches here.
        let resets = hook_event_resets_session(&event);
        // Grok can report SessionStart after the first prompt, even during
        // a turn. An unsolicited start must not retire a live conversation
        // before its user prompt or an explicit switch identifies the new one.
        if resets
            && self.agent_presence.get(&event.terminal_session_id).is_some_and(|seen| {
                seen.agent_type == "grok" && seen.state != AgentPresenceState::Done
            })
            && !matches!(event.payload["source"].as_str(), Some("load" | "resume" | "clear" | "new"))
        {
            return;
        }
        let beside = super::agent_title_events::child_conversation(&event);
        let binding = self.observe_hook_title(&event).await;
        let (conversation_id, switched, seed) = match &binding {
            HookContextBinding::Ignore => return,
            HookContextBinding::Legacy => (None, false, None),
            HookContextBinding::Active {
                conversation_id,
                switched,
                seed,
            } => (Some(conversation_id.as_str()), *switched, seed.as_ref()),
        };
        self.note_resumed_conversation(&event);
        let only_reopened = self.note_reopened(
            &event.terminal_session_id,
            event
                .event_name
                .as_deref()
                .or_else(|| event.payload["hook_event_name"].as_str()),
        );
        // A native conversation transition is not a terminal close. Clear
        // the old live presence without revoking the still-running PTY.
        if switched
            || conversation_id.is_some_and(|id| {
                self.agent_presence
                    .get(&event.terminal_session_id)
                    .is_some_and(|old| old.conversation_id.as_deref() != Some(id))
            })
        {
            self.cancel_agent_report_for_handle(&event.terminal_session_id);
            if self.agent_presence.remove(&event.terminal_session_id) {
                self.broadcast_agent_presence_changes(vec![json!({
                    "terminalSessionId": event.terminal_session_id,
                    "removed": true,
                })]);
            }
        }
        let Ok(settings) = AgentHookSettingsQuery::new(&self.runtime_store)
            .load()
            .await
        else {
            return;
        };
        if !settings.is_enabled(&event.agent_type) && !pending_prompt {
            tracing::debug!(provider = %event.agent_type, reason = "hook_disabled", "Agent Hook ignored");
            return;
        }
        self.note_claude_conversation(&event);
        self.follow_work_place(&event).await;
        let now = chrono::Utc::now();
        // A resumed Agent says nothing more until someone gives it work, so
        // this is what makes it reachable. One that is known already may be
        // at work: Grok can report the start after its first prompt.
        let resumed = self
            .sessions
            .get(&event.terminal_session_id)
            .is_some_and(|session| {
                session.agent_identity.resumed == Some(event.agent_type.as_str())
            });
        if event
            .event_name
            .as_deref()
            .or_else(|| event.payload["hook_event_name"].as_str())
            == Some("PreCompact")
        {
            self.note_agent_compaction(&event.tab_id).await;
        }
        let awaits_input = hook_event_awaits_input(&event, resumed)
            && (event.agent_type == "claude"
                || self
                    .agent_presence
                    .get(&event.terminal_session_id)
                    .is_none());
        if resets && !awaits_input {
            self.cancel_agent_report_for_handle(&event.terminal_session_id);
            if self.agent_presence.remove(&event.terminal_session_id) {
                self.broadcast_agent_presence_changes(vec![json!({
                    "terminalSessionId": event.terminal_session_id,
                    "removed": true,
                })]);
            }
            return;
        }
        if let Some(live) = self.sessions.get_mut(&event.terminal_session_id) {
            live.agent_identity.first_message_start = None;
        }
        if hook_event_closes_session(&event) {
            let previous = self.agent_presence.get(&event.terminal_session_id);
            let identity = resolve_agent_status_identity(
                previous,
                &event.agent_type,
                AgentPresenceState::Done,
                now,
                AGENT_STATUS_IDENTITY_STALE_THRESHOLD,
            );
            if identity.should_ignore_event || previous.is_none() {
                return;
            }
            let _ = self
                .orchestration_agent_status_bound(
                    &json!({
                        "entries": [{
                            "terminalSessionId": event.terminal_session_id,
                            "removed": true,
                        }],
                    }),
                    conversation_id,
                    seed,
                )
                .await;
            return;
        }
        let previous = self.agent_presence.get(&event.terminal_session_id);
        // A child prompt belongs to work beside the parent. The parent keeps
        // the task it was already given.
        let kept_prompt = beside.then(|| previous.map(|entry| entry.prompt.clone())).flatten();
        let normalized = if awaits_input {
            Some(NormalizedAgentStatus::awaits_input())
        } else {
            normalize_hook_event(&event, previous)
        };
        let Some(mut normalized) = normalized else {
            tracing::debug!(provider = %event.agent_type, reason = "unsupported_event", "Agent Hook ignored");
            return;
        };
        // Native Claude/Codex Stop hooks can omit the final model message.
        // Previous-turn text is a status fallback, not evidence of a new
        // completed reply. Resolve only the exact registered provider source
        // and native UUID; never trust a caller-supplied arbitrary path.
        let fresh_status = normalize_hook_event(&event, None);
        let fresh_prompt = fresh_status
            .as_ref()
            .map(|value| value.prompt.as_str())
            .unwrap_or("");
        let mut fresh_report = fresh_status
            .as_ref()
            .and_then(|value| value.last_assistant_message.clone());
        if fresh_report.is_none()
            && normalized.state == AgentPresenceState::Done
            && normalized.interrupted != Some(true)
            && matches!(
                event.agent_type.as_str(),
                "claude" | "codex" | "agy" | "copilot"
            )
            && event
                .event_name
                .as_deref()
                .or_else(|| event.payload["hook_event_name"].as_str())
                .or_else(|| event.payload["hookEventName"].as_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("Stop"))
        {
            // An end that is told again belongs to the turn that just ended.
            let store = &self.runtime_store;
            let busy = previous.is_some_and(|entry| entry.state != AgentPresenceState::Done);
            let after = if busy {
                store.last_turn_end(&event.tab_id).await.unwrap_or_default()
            } else {
                None
            };
            let report =
                super::agent_context_transcript::completed_hook_report(store, &event, after);
            if let Some(report) = report.await {
                normalized.last_assistant_message = Some(report.clone());
                fresh_report = Some(report);
                tracing::debug!(provider = %event.agent_type, "Agent Hook report recovered from verified native transcript");
            } else {
                tracing::warn!(
                    provider = %event.agent_type,
                    has_native_id = event.payload["session_id"].is_string(),
                    has_transcript_path = event.payload["transcript_path"].is_string(),
                    "Agent Stop Hook had no final reply and no verified transcript report; keeping last report"
                );
            }
        }
        let identity = resolve_agent_status_identity(
            previous,
            &event.agent_type,
            normalized.state,
            now,
            AGENT_STATUS_IDENTITY_STALE_THRESHOLD,
        );
        if identity.should_ignore_event {
            tracing::debug!(provider = %event.agent_type, reason = "stale_provider_identity", "Agent Hook ignored");
            return;
        }
        let state_started_at = previous
            .filter(|entry| entry.state == normalized.state)
            .map(|entry| entry.state_started_at)
            .unwrap_or(now);
        let news = awaits_input || previous.is_none_or(|old| old.state != normalized.state);
        let previous_state = previous.map(|entry| entry.state);
        let was_busy = previous.is_some_and(|entry| entry.state != AgentPresenceState::Done);
        let previous_report = previous.and_then(|entry| {
            entry
                .context
                .timeline
                .iter()
                .find(|event| event.kind == "report")
                .cloned()
        });
        let completed = identity.effective_agent_type == event.agent_type
            && normalized.state == AgentPresenceState::Done
            && normalized.interrupted != Some(true)
            && !awaits_input
            && !beside;
        if identity.effective_agent_type == event.agent_type {
            self.observe_management_native_turn(
                &event,
                conversation_id,
                normalized.interrupted == Some(true),
                now,
            )
            .await;
        }
        let report = if identity.effective_agent_type == event.agent_type {
            self.words_of_turn(&event, normalized.state, was_busy, fresh_report.clone())
        } else {
            fresh_report.clone()
        };
        let mid_turn = !awaits_input
            && !only_reopened
            && (was_busy || fresh_report.is_some() || normalized.state != AgentPresenceState::Done);
        let named =
            conversation_id.filter(|_| news && identity.effective_agent_type == event.agent_type);
        let mut taken_up = false;
        if let Some(conversation) = named {
            taken_up = self
                .take_up_bot_work(&event, conversation, mid_turn, now)
                .await;
        }
        if identity.effective_agent_type == event.agent_type && !only_reopened && !awaits_input {
            let before = self.work_before(&event.terminal_session_id).await;
            let moment = TitleMoment {
                prompt: fresh_prompt,
                state: normalized.state,
                was_busy: was_busy || (taken_up && mid_turn),
                interrupted: normalized.interrupted == Some(true),
            };
            let title = match beside {
                true => None,
                false => self.title_of_moment(&event, moment).await,
            };
            if let Some(title) = title.as_deref().filter(|_| moment.state == AgentPresenceState::Done) {
                // So its report has the right name.
                self.name_work(&event.tab_id, &event.terminal_session_id, title, true).await;
            }
            let background = hook_event_background_work(&event);
            let waiting = if normalized.state == AgentPresenceState::Done {
                self.unanswered_messages(&event).await
            } else {
                Vec::new()
            };
            let read_before = if normalized.state == AgentPresenceState::Working && !beside {
                self.messages_read_before(&event).await
            } else {
                Vec::new()
            };
            self.track_bot_worker(
                WorkerStatus {
                    session: &event.terminal_session_id,
                    conversation: conversation_id,
                    state: normalized.state,
                    interrupted: normalized.interrupted == Some(true),
                    // Whoever names the conversation only at the end of the
                    // turn was busy with it.
                    was_busy: was_busy || (taken_up && mid_turn),
                    report,
                    prompt: Some(fresh_prompt).filter(|prompt| !prompt.trim().is_empty()),
                    began: normalized.state == AgentPresenceState::Working && !was_busy,
                    questions: asked_questions(&event),
                    background,
                    waiting,
                    read_before,
                    failed: event
                        .event_name
                        .as_deref()
                        .or_else(|| event.payload["hook_event_name"].as_str())
                        .is_some_and(|name| name.eq_ignore_ascii_case("StopFailure")),
                    // Claude Code names the subagent a Hook comes from; tool
                    // events stay visible to presence without starting new work.
                    beside: beside
                        || event.payload["agent_id"]
                            .as_str()
                            .is_some_and(|id| !id.trim().is_empty()),
                },
                now,
            )
            .await;
            self.name_work_after(&event, before.as_deref(), title.as_deref(), moment.state).await;
        }
        if let Some(conversation) = named {
            self.keep_work_conversation(
                &event.terminal_session_id,
                &event.agent_type,
                conversation,
            )
            .await;
        }
        let _ = self
            .orchestration_agent_status_bound(
                &json!({
                    "entries": [{
                        "terminalSessionId": event.terminal_session_id,
                        "workspaceId": event.workspace_id,
                        "tabId": event.tab_id,
                        "agentType": identity.effective_agent_type,
                        "state": normalized.state.as_str(),
                        "stateStartedAt": state_started_at,
                        "updatedAt": now,
                        "prompt": kept_prompt.as_deref().unwrap_or(normalized.prompt.as_str()),
                        "toolName": normalized.tool_name,
                        "toolInput": normalized.tool_input,
                        "lastAssistantMessage": normalized.last_assistant_message,
                        "interrupted": normalized.interrupted,
                        "awaitsInput": awaits_input,
                    }],
                }),
                conversation_id,
                seed,
            )
            .await;
        if normalized.self_stopped {
            self.agent_presence
                .mark_self_stopped(&event.terminal_session_id);
        } else if normalized.interrupted == Some(true) {
            self.agent_presence
                .clear_self_stopped(&event.terminal_session_id);
        }
        if previous_state != Some(normalized.state) {
            self.notice_room_agents();
        }
        // The group chat shows whether a worker is busy right now.
        if previous_state != Some(normalized.state)
            && matches!(
                self.bot_worker(&event.terminal_session_id).await,
                Ok(Some(_))
            )
        {
            self.notice_room(None);
        }
        if normalized.state == AgentPresenceState::Working
            && identity.effective_agent_type == event.agent_type
        {
            self.read_worker_step(&event).await;
        }
        // Retain raw work reports even when presence is cleared on SessionEnd
        // or the Host restarts. Never checkpoint an inherited or interrupted reply.
        if identity.effective_agent_type == event.agent_type {
            self.checkpoint_native_agent_context(
                &event,
                fresh_prompt,
                if completed {
                    fresh_report.as_deref()
                } else {
                    None
                },
                now,
            )
            .await;
        }
        if completed {
            let current_report = self
                .agent_presence
                .get(&event.terminal_session_id)
                .and_then(|entry| {
                    entry
                        .context
                        .timeline
                        .iter()
                        .find(|event| event.kind == "report")
                });
            if current_report.is_some() && current_report != previous_report.as_ref() {
                self.queue_agent_report(&event).await;
            }
        }
        self.deliver_pending_agent_prompt(&event.terminal_session_id)
            .await;
        if awaits_input || normalized.self_stopped {
            self.look_at_rooms();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    use crate::agent_status::AgentHookEvent;
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    use crate::terminal_host::server::actor_test_harness::test_actor;
    use crate::terminal_host::session::Session;

    fn native_hook(name: &str) -> AgentHookEvent {
        AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "claude".into(),
            event_name: Some(name.into()),
            payload: json!({
                "hook_event_name": name,
                "session_id": "disposable-native-claude",
            }),
        }
    }

    #[tokio::test]
    async fn management_native_turn_requires_verified_hook_and_exact_writer_receipt() {
        use crate::management_actions::{AgentInputTarget, WorkspaceTarget};
        use crate::terminal_host::orchestration::agent_presence::ManagementInputPermit;
        use alera_core::{management_acp::ManagementProvider, runtime::WorkspaceTabRecord};
        let dir = tempfile::tempdir().unwrap();
        let session = Session::driver_test_stub("recipient", 80, 24);
        let instance = session.instance_id();
        let mut actor = test_actor(
            &dir,
            HashMap::new(),
            HashMap::from([("recipient".into(), session)]),
        )
        .await;
        let store = actor.runtime_store.clone();
        store
            .set_metadata("settings.agents.agentStatusHooks", r#"{"codex":true}"#)
            .await
            .unwrap();
        let now = chrono::Utc::now();
        let mut tab = WorkspaceTabRecord {
            id: "tab-recipient".into(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Codex".into(),
            created_at: now,
            updated_at: now,
            payload: json!({"agentType":"codex","terminalSessionId":"recipient"}),
        };
        super::super::agent_title_state::initialize(&mut tab, "");
        store.upsert_workspace_tab(tab).await.unwrap();
        let id = || uuid::Uuid::new_v4().to_string();
        let native = id();
        let old_turn = id();
        let new_turn = id();
        let foreign = id();
        let history = dir.path().join("sessions/2026/12/10");
        std::fs::create_dir_all(&history).unwrap();
        let source = history.join(format!("rollout-2026-12-10T09-00-00-{native}.jsonl"));
        std::fs::write(
            &source,
            format!(
                "{}\n",
                json!({"type":"session_meta","payload":{"id":native,"cwd":dir.path()}})
            ),
        )
        .unwrap();
        let hook = |name: &str, turn: &str, prompt: &str, report: &str| {
            let mut event = native_hook(name);
            event.agent_type = "codex".into();
            event.payload = json!({"hook_event_name":name,"session_id":native,"turn_id":turn,"cwd":dir.path(),"transcript_path":source});
            if !prompt.is_empty() {
                event.payload["prompt"] = json!(prompt);
            }
            if !report.is_empty() {
                event.payload["last_agent_message"] = json!(report);
            }
            event
        };
        actor
            .handle_agent_hook_event(hook("SessionStart", &old_turn, "", ""))
            .await;
        actor
            .handle_agent_hook_event(hook("UserPromptSubmit", &old_turn, "Previous task", ""))
            .await;
        actor
            .handle_agent_hook_event(hook("Stop", &old_turn, "", "Old reply"))
            .await;
        let presence = actor.agent_presence.get("recipient").unwrap();
        assert_eq!(presence.state, AgentPresenceState::Done);
        let target = AgentInputTarget {
            workspace: WorkspaceTarget {
                workspace_id: "workspace".into(),
                instance_id: "workspace-instance".into(),
                project_id: "project".into(),
                host_id: "local".into(),
                name: "Fixture".into(),
                path: dir.path().to_string_lossy().into_owned(),
                branch: None,
            },
            session_id: "recipient".into(),
            tab_id: "tab-recipient".into(),
            session_instance_id: instance,
            provider: "codex".into(),
            conversation_id: presence.conversation_id.clone().unwrap(),
            state_started_at: presence.state_started_at,
        };
        let management = id();
        let generation = id();
        let action = id();
        let turn = id();
        store
            .create_management_session(&management, ManagementProvider::Codex, "Manage", true)
            .await
            .unwrap();
        store
            .begin_management_native_open(&management, &generation, None)
            .await
            .unwrap();
        store
            .bind_management_native_session(&management, &generation, "management-native", true)
            .await
            .unwrap();
        let mut receipt = json!({"actionId":action,"turnId":turn,"status":"applying","action":{"kind":"agentMessage","target":target,"text":"Build it"}});
        store
            .claim_management_action_receipt(&management, &generation, &receipt)
            .await
            .unwrap();
        receipt["status"] = json!("queued");
        store
            .settle_management_action_receipt(&management, &generation, &receipt)
            .await
            .unwrap();
        let permit = ManagementInputPermit::new();
        actor.agent_presence.management_tasks.arm(
            target,
            &generation,
            &action,
            "Build it",
            permit.clone(),
        );
        permit.mark_submit_started();
        actor
            .handle_agent_hook_event(hook("UserPromptSubmit", &new_turn, "Build it", ""))
            .await;
        let (_, before) = store
            .management_action_receipt(&generation, &action)
            .await
            .unwrap()
            .unwrap();
        assert!(before["taskObservation"].is_null());
        actor
            .finish_management_agent_message("recipient", instance, &generation, &action, None)
            .await;
        let (_, started) = store
            .management_action_receipt(&generation, &action)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(started["status"], "delivered");
        assert_eq!(started["taskObservation"]["status"], "startObserved");
        actor
            .handle_agent_hook_event(hook("Stop", &foreign, "", "Wrong turn"))
            .await;
        let (_, unchanged) = store
            .management_action_receipt(&generation, &action)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(unchanged["taskObservation"]["status"], "startObserved");
        actor
            .handle_agent_hook_event(hook("Stop", &new_turn, "", "Actual matching reply"))
            .await;
        let (_, ended) = store
            .management_action_receipt(&generation, &action)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ended["status"], "delivered");
        assert_eq!(ended["taskObservation"]["status"], "turnEnded");
        assert_eq!(ended["taskObservation"]["nativeTurnId"], new_turn);
        assert_eq!(
            ended["taskObservation"]["reportExcerpt"],
            "Actual matching reply"
        );
        assert_eq!(ended["taskObservation"]["taskSuccessVerified"], false);
    }

    #[tokio::test]
    async fn real_host_hook_updates_goal_and_assistant_report_across_turns() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(
            &dir,
            HashMap::new(),
            HashMap::from([(
                "recipient".into(),
                Session::driver_test_stub("recipient", 80, 24),
            )]),
        )
        .await;
        actor
            .runtime_store
            .set_metadata("settings.agents.agentStatusHooks", r#"{"claude":true}"#)
            .await
            .unwrap();

        assert!(
            !actor
                .runtime_store
                .effective_ai_assist_settings()
                .await
                .unwrap()
                .auto_summarize_agent_reports
        );
        let mut first = native_hook("UserPromptSubmit");
        first.payload["prompt"] = json!("完成 GPUI 設定頁與 Classic 對齊");
        actor.handle_agent_hook_event(first).await;
        let mut stop = native_hook("Stop");
        stop.payload["last_assistant_message"] = json!("已完成設定搜尋，剩餘主題驗收");
        actor.handle_agent_hook_event(stop).await;
        let first = actor.agent_presence.get("recipient").unwrap();
        assert_eq!(first.context.progress, "已完成設定搜尋，剩餘主題驗收");
        assert_eq!(first.context.timeline.first().unwrap().kind, "report");

        let mut followup = native_hook("UserPromptSubmit");
        followup.payload["prompt"] = json!("新增跨分頁 Agent 狀態顯示");
        actor.handle_agent_hook_event(followup).await;
        let mut next = native_hook("Stop");
        next.payload["last_assistant_message"] = json!("已補上多窗格即時狀態及測試");
        actor.handle_agent_hook_event(next).await;
        let current = actor.agent_presence.get("recipient").unwrap();
        assert!(current
            .context
            .goal
            .contains("完成 GPUI 設定頁與 Classic 對齊"));
        assert!(current.context.goal.contains("新增跨分頁 Agent 狀態顯示"));
        assert_eq!(current.context.progress, "已補上多窗格即時狀態及測試");
        assert_eq!(current.context.timeline[0].kind, "report");
        assert_eq!(current.context.timeline[1].kind, "instruction");
        assert!(current
            .context
            .timeline
            .iter()
            .any(|event| event.kind == "report" && event.text == "已完成設定搜尋，剩餘主題驗收"));
        assert!(!current
            .context
            .timeline
            .iter()
            .any(|event| event.text.contains("SECRET TOOL")));
        assert!(current.context.report_summary.is_none());
        assert!(actor.agent_report_jobs.is_empty());
        let saved = current.context.clone();
        actor.handle_agent_hook_event(native_hook("Stop")).await;
        assert_eq!(
            actor.agent_presence.get("recipient").unwrap().context,
            saved,
            "duplicate Stop with no reply must not invent another report"
        );
    }

    #[tokio::test]
    async fn native_context_follows_same_terminal_session_switch_and_resume() {
        use super::super::agent_title_state::AgentTitleState;
        use alera_core::runtime::WorkspaceTabRecord;

        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(
            &dir,
            HashMap::new(),
            HashMap::from([(
                "recipient".into(),
                Session::driver_test_stub("recipient", 80, 24),
            )]),
        )
        .await;
        actor
            .runtime_store
            .set_metadata("settings.agents.agentStatusHooks", r#"{"claude":true}"#)
            .await
            .unwrap();
        let now = chrono::Utc::now();
        let mut tab = WorkspaceTabRecord {
            id: "tab-recipient".into(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Agent".into(),
            created_at: now,
            updated_at: now,
            payload: json!({"agentType":"claude","terminalSessionId":"recipient"}),
        };
        super::super::agent_title_state::initialize(&mut tab, "");
        actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();

        fn event(name: &str, id: &str, prompt: &str, report: &str) -> AgentHookEvent {
            let mut event = native_hook(name);
            event.payload["session_id"] = json!(id);
            if !prompt.is_empty() {
                event.payload["prompt"] = json!(prompt);
            }
            if !report.is_empty() {
                event.payload["last_assistant_message"] = json!(report);
            }
            event
        }

        actor
            .handle_agent_hook_event(event("SessionStart", "A", "", ""))
            .await;
        actor
            .handle_agent_hook_event(event("UserPromptSubmit", "A", "Original A task", ""))
            .await;
        actor
            .handle_agent_hook_event(event("Stop", "A", "", "A completed report"))
            .await;
        let original_a = actor.agent_presence.get("recipient").unwrap().clone();
        assert_eq!(original_a.context.progress, "A completed report");
        let token_a = original_a.conversation_id.clone().unwrap();

        actor
            .handle_agent_hook_event(event("SessionStart", "B", "", ""))
            .await;
        actor
            .handle_agent_hook_event(event("UserPromptSubmit", "B", "Independent B task", ""))
            .await;
        let b = actor.agent_presence.get("recipient").unwrap().clone();
        assert_ne!(b.conversation_id.as_deref(), Some(token_a.as_str()));
        assert_eq!(b.context.goal, "Independent B task");
        assert!(b.context.progress.is_empty());
        assert!(b.last_assistant_message.is_none());
        assert!(!actor.agent_presence.is_injection_ready("recipient"));

        // Retired Stop, SessionEnd and user prompts cannot change B's state,
        // Context or injection readiness. An unseen child/late Stop cannot
        // silently activate a different UUID either.
        for late in [
            event("Stop", "A", "", "Delayed A report"),
            event("SessionEnd", "A", "", ""),
            event("UserPromptSubmit", "A", "Delayed A prompt", ""),
            event("Stop", "unknown", "", "Unknown report"),
        ] {
            actor.handle_agent_hook_event(late).await;
        }
        // An old Classic debounce/forwarder snapshot cannot recreate A or
        // remove B after the Host has accepted the new native identity.
        actor
            .orchestration_agent_status(&json!({"entries":[{
                "terminalSessionId":"recipient", "agentType":"claude", "state":"done",
                "prompt":"stale Classic A"
            }]}))
            .await
            .unwrap();
        actor
            .orchestration_agent_status(&json!({"entries":[{
                "terminalSessionId":"recipient", "removed":true
            }]}))
            .await
            .unwrap();
        let current = actor.agent_presence.get("recipient").unwrap();
        assert_eq!(current.context, b.context);
        assert_eq!(current.conversation_id, b.conversation_id);
        assert!(!actor.agent_presence.is_injection_ready("recipient"));
        actor
            .handle_agent_hook_event(event("Stop", "B", "", "B completed report"))
            .await;

        // The archive is on disk, not only in the presence registry.
        drop(actor);
        let mut actor = test_actor(
            &dir,
            HashMap::new(),
            HashMap::from([(
                "recipient".into(),
                Session::driver_test_stub("recipient", 80, 24),
            )]),
        )
        .await;
        let saved = actor
            .runtime_store
            .find_workspace_tab("tab-recipient")
            .await
            .unwrap()
            .unwrap();
        let state = AgentTitleState::read(&saved).unwrap();
        assert_eq!(
            state.context_overview.as_ref().unwrap().progress,
            "B completed report"
        );
        assert_eq!(
            state.retired_contexts["claude:A"].overview.progress,
            "A completed report"
        );

        actor
            .handle_agent_hook_event(event("SessionStart", "A", "", ""))
            .await;
        // A fresh real turn, rather than restoring Done from the archive,
        // seeds the current A presence with its own historical Context.
        actor
            .handle_agent_hook_event(event("UserPromptSubmit", "A", "Continue A task", ""))
            .await;
        let resumed = actor.agent_presence.get("recipient").unwrap();
        assert_ne!(resumed.conversation_id.as_deref(), Some(token_a.as_str()));
        assert_eq!(resumed.context.progress, "A completed report");
        assert!(resumed.context.goal.contains("Original A task"));
        assert!(!resumed.context.goal.contains("Independent B task"));
        assert!(resumed
            .context
            .timeline
            .iter()
            .all(|milestone| !milestone.text.contains("B completed")));
        assert!(!actor.agent_presence.is_injection_ready("recipient"));
    }

    #[tokio::test]
    async fn codex_verified_rollout_context_follows_native_thread_switch_and_resume() {
        use super::super::agent_title_state::AgentTitleState;
        use alera_core::runtime::WorkspaceTabRecord;

        let dir = tempfile::tempdir().unwrap();
        let a = "550e8400-e29b-41d4-a716-446655440077";
        let b = "550e8400-e29b-41d4-a716-446655440088";
        let foreign = "550e8400-e29b-41d4-a716-446655440099";
        let sessions = dir.path().join("sessions/2026/11/24");
        std::fs::create_dir_all(&sessions).unwrap();
        let event = |name: &str, id: &str, prompt: &str, report: &str| {
            let path = sessions.join(format!("rollout-2026-11-24T10-00-00-{id}.jsonl"));
            if !path.exists() {
                std::fs::write(&path, format!("{}\n", json!({
                    "type":"session_meta","payload":{"id":id,"session_id":id,"cwd":dir.path()}
                }))).unwrap();
            }
            let mut hook = native_hook(name);
            hook.agent_type = "codex".into();
            hook.payload["session_id"] = json!(id);
            hook.payload["transcript_path"] = json!(path);
            hook.payload["cwd"] = json!(dir.path());
            hook.payload["thread_id"] = json!(foreign);
            hook.payload["turn_id"] = json!(foreign);
            if !prompt.is_empty() {
                hook.payload["prompt"] = json!(prompt);
            }
            if !report.is_empty() {
                hook.payload["last_agent_message"] = json!(report);
            }
            hook
        };
        let new_actor = || async {
            test_actor(
                &dir,
                HashMap::new(),
                HashMap::from([(
                    "recipient".into(),
                    Session::driver_test_stub("recipient", 80, 24),
                )]),
            )
            .await
        };
        let mut actor = new_actor().await;
        actor
            .runtime_store
            .set_metadata("settings.agents.agentStatusHooks", r#"{"codex":true}"#)
            .await
            .unwrap();
        let now = chrono::Utc::now();
        let mut tab = WorkspaceTabRecord {
            id: "tab-recipient".into(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Codex".into(),
            created_at: now,
            updated_at: now,
            payload: json!({"agentType":"codex","terminalSessionId":"recipient"}),
        };
        super::super::agent_title_state::initialize(&mut tab, "");
        actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();

        actor
            .handle_agent_hook_event(event("SessionStart", a, "", ""))
            .await;
        actor
            .handle_agent_hook_event(event("UserPromptSubmit", a, "Codex A objective", ""))
            .await;
        actor
            .handle_agent_hook_event(event("Stop", a, "", "Codex A completed"))
            .await;
        let original = actor.agent_presence.get("recipient").unwrap().clone();
        let token = original.conversation_id.clone().unwrap();
        assert_eq!(original.context.progress, "Codex A completed");

        actor
            .handle_agent_hook_event(event("SessionStart", b, "", ""))
            .await;
        actor
            .handle_agent_hook_event(event("UserPromptSubmit", b, "Codex B objective", ""))
            .await;
        let active = actor.agent_presence.get("recipient").unwrap().clone();
        assert_ne!(active.conversation_id.as_deref(), Some(token.as_str()));
        assert_eq!(active.context.goal, "Codex B objective");
        assert!(active.context.progress.is_empty());
        for late in [
            event("Stop", a, "", "Codex A late report"),
            event("SessionEnd", a, "", ""),
            event("UserPromptSubmit", a, "Codex A late input", ""),
            event("PreToolUse", a, "", ""),
            event("Stop", foreign, "", "Unknown report"),
        ] {
            actor.handle_agent_hook_event(late).await;
        }
        let current = actor.agent_presence.get("recipient").unwrap();
        assert_eq!(current.context, active.context);
        assert_eq!(current.conversation_id, active.conversation_id);
        assert!(!actor.agent_presence.is_injection_ready("recipient"));

        actor
            .handle_agent_hook_event(event("Stop", b, "", "Codex B completed"))
            .await;
        actor
            .handle_agent_hook_event(event("SessionEnd", b, "", ""))
            .await;
        assert!(actor.agent_presence.get("recipient").is_none());
        drop(actor);

        let mut actor = new_actor().await;
        let saved = actor
            .runtime_store
            .find_workspace_tab("tab-recipient")
            .await
            .unwrap()
            .unwrap();
        let state = AgentTitleState::read(&saved).unwrap();
        assert_eq!(state.native_id.as_deref(), Some(b));
        assert_eq!(
            state.context_overview.as_ref().unwrap().progress,
            "Codex B completed"
        );
        assert_eq!(
            state.retired_contexts[&format!("codex:{a}")]
                .overview
                .progress,
            "Codex A completed"
        );
        // A matching ID with a different transcript source is not a resume.
        let wrong_root = dir.path().join("foreign/sessions");
        std::fs::create_dir_all(&wrong_root).unwrap();
        let wrong_path = wrong_root.join(format!("rollout-2026-11-24T10-00-00-{a}.jsonl"));
        std::fs::write(
            &wrong_path,
            format!(
                "{}\n",
                json!({"type":"session_meta","payload":{"id":a,"cwd":dir.path()}})
            ),
        )
        .unwrap();
        let mut wrong = event("SessionStart", a, "", "");
        wrong.payload["transcript_path"] = json!(wrong_path);
        actor.handle_agent_hook_event(wrong).await;
        let saved = actor
            .runtime_store
            .find_workspace_tab("tab-recipient")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            AgentTitleState::read(&saved).unwrap().native_id.as_deref(),
            Some(b)
        );

        // Real Codex 0.171 uses a regular Windows path on startup but
        // the extended-length path of the SAME physical rollout on resume.
        let mut start = event("SessionStart", a, "", "");
        let canonical =
            std::fs::canonicalize(start.payload["transcript_path"].as_str().unwrap()).unwrap();
        start.payload["transcript_path"] = json!(canonical);
        start.payload["source"] = json!("resume");
        actor.handle_agent_hook_event(start).await;
        let mut prompt = event("UserPromptSubmit", a, "Continue Codex A", "");
        prompt.payload["transcript_path"] = json!(canonical);
        actor.handle_agent_hook_event(prompt).await;
        let resumed = actor.agent_presence.get("recipient").unwrap();
        assert_ne!(resumed.conversation_id.as_deref(), Some(token.as_str()));
        assert_eq!(resumed.context.progress, "Codex A completed");
        assert!(resumed.context.goal.contains("Codex A objective"));
        assert!(!resumed.context.goal.contains("Codex B objective"));
        assert!(resumed
            .context
            .timeline
            .iter()
            .all(|entry| !entry.text.contains("Codex B")));
        assert!(!actor.agent_presence.is_injection_ready("recipient"));
        let mut stop = event("Stop", a, "", "Codex A resumed report");
        // A later event may use either equivalent spelling.
        stop.payload["transcript_path"] = json!(canonical);
        actor.handle_agent_hook_event(stop).await;
        let saved = actor
            .runtime_store
            .find_workspace_tab("tab-recipient")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            AgentTitleState::read(&saved)
                .unwrap()
                .context_overview
                .unwrap()
                .progress,
            "Codex A resumed report"
        );
    }

    #[tokio::test]
    async fn native_hook_updates_host_presence_only_when_enabled_and_scoped() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(
            &dir,
            HashMap::new(),
            HashMap::from([(
                "recipient".to_string(),
                Session::driver_test_stub("recipient", 80, 24),
            )]),
        )
        .await;

        // The Host receives a real Hook event without requiring a Flutter
        // status adapter, but must ignore disabled Agent types by default.
        actor
            .handle_agent_hook_event(native_hook("UserPromptSubmit"))
            .await;
        assert!(actor.agent_presence.get("recipient").is_none());

        actor
            .runtime_store
            .set_metadata("settings.agents.agentStatusHooks", r#"{"claude":true}"#)
            .await
            .unwrap();
        actor
            .handle_agent_hook_event(native_hook("UserPromptSubmit"))
            .await;
        assert_eq!(
            actor.agent_presence.get("recipient").unwrap().state,
            AgentPresenceState::Working,
        );

        let mut forged_tab = native_hook("Stop");
        forged_tab.tab_id = "foreign-tab".into();
        actor.handle_agent_hook_event(forged_tab).await;
        let mut forged_workspace = native_hook("Stop");
        forged_workspace.workspace_id = "foreign-workspace".into();
        actor.handle_agent_hook_event(forged_workspace).await;
        assert_eq!(
            actor.agent_presence.get("recipient").unwrap().state,
            AgentPresenceState::Working,
            "an unrelated tab/workspace must never mark an Agent injection-ready",
        );

        // The same native Stop event that a real Claude Code turn emits
        // changes the Host's own state to injection-ready. No synthetic
        // orchestration.agentStatus request is used in this test.
        actor.handle_agent_hook_event(native_hook("Stop")).await;
        assert_eq!(
            actor.agent_presence.get("recipient").unwrap().state,
            AgentPresenceState::Done,
        );
        assert!(actor.agent_presence.is_injection_ready("recipient"));

        // Disabling Claude Hook processing after a completed turn must not
        // allow any new event to corrupt the terminal's last recorded state.
        actor
            .runtime_store
            .set_metadata("settings.agents.agentStatusHooks", r#"{"claude":false}"#)
            .await
            .unwrap();
        actor
            .handle_agent_hook_event(native_hook("UserPromptSubmit"))
            .await;
        assert_eq!(
            actor.agent_presence.get("recipient").unwrap().state,
            AgentPresenceState::Done,
        );
    }
    #[tokio::test]
    async fn real_http_hook_receiver_drives_scoped_host_presence_without_adapter() {
        use std::time::Duration;
        use tokio::sync::mpsc;

        use crate::agent_status::start_hook_receiver;
        use crate::terminal_host::server::ServerCommand;

        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(
            &dir,
            HashMap::new(),
            HashMap::from([(
                "recipient".to_string(),
                Session::driver_test_stub("recipient", 80, 24),
            )]),
        )
        .await;
        actor
            .runtime_store
            .set_metadata("settings.agents.agentStatusHooks", r#"{"claude":true}"#)
            .await
            .unwrap();

        // Bind an actual ephemeral HTTP listener, not a synthetic status
        // request. Only the disposable Host directory receives its token.
        let (tx, mut rx) = mpsc::unbounded_channel();
        let port = start_hook_receiver(dir.path(), tx, Default::default()).await.unwrap();
        let endpoint_path = dir.path().join("agent-hooks").join(if cfg!(windows) {
            "endpoint.cmd"
        } else {
            "endpoint.env"
        });
        let endpoint = std::fs::read_to_string(endpoint_path).unwrap();
        let bearer = endpoint
            .lines()
            .find_map(|line| {
                line.split_once("ALERA_AGENT_HOOK_TOKEN=")
                    .map(|(_, value)| value.trim())
            })
            .filter(|value| !value.is_empty())
            .unwrap()
            .to_owned();
        let client = reqwest::Client::new();
        async fn post(
            client: &reqwest::Client,
            port: u16,
            token: &str,
            workspace: &str,
            tab: &str,
            event: &str,
        ) -> u16 {
            client
                .post(format!("http://127.0.0.1:{port}/hook/claude"))
                .header("X-Alera-Agent-Hook-Token", token)
                .json(&json!({
                    "terminalSessionId": "recipient",
                    "workspaceId": workspace,
                    "tabId": tab,
                    "hookEventName": event,
                    "payload": {
                        "hook_event_name": event,
                        "session_id": "disposable-claude-turn",
                    },
                }))
                .send()
                .await
                .unwrap()
                .status()
                .as_u16()
        }

        assert_eq!(
            post(
                &client,
                port,
                "invalid-token",
                "workspace",
                "tab-recipient",
                "Stop"
            )
            .await,
            403,
        );
        assert!(
            rx.try_recv().is_err(),
            "invalid bearer must not reach Host actor"
        );

        // A genuine HTTP UserPromptSubmit event drives Working, while a
        // forged target cannot force Done or prematurely trigger PTY delivery.
        assert_eq!(
            post(
                &client,
                port,
                &bearer,
                "workspace",
                "tab-recipient",
                "UserPromptSubmit"
            )
            .await,
            204,
        );
        let ServerCommand::AgentHookEvent { event } =
            tokio::time::timeout(Duration::from_secs(3), rx.recv())
                .await
                .unwrap()
                .unwrap()
        else {
            panic!("expected a parsed native Hook event");
        };
        actor.handle_agent_hook_event(event).await;
        assert_eq!(
            actor.agent_presence.get("recipient").unwrap().state,
            AgentPresenceState::Working,
        );

        for (workspace, tab) in [
            ("foreign-workspace", "tab-recipient"),
            ("workspace", "foreign-tab"),
        ] {
            assert_eq!(
                post(&client, port, &bearer, workspace, tab, "Stop").await,
                204
            );
            let ServerCommand::AgentHookEvent { event } =
                tokio::time::timeout(Duration::from_secs(3), rx.recv())
                    .await
                    .unwrap()
                    .unwrap()
            else {
                panic!("expected a native Hook event for Host validation");
            };
            actor.handle_agent_hook_event(event).await;
            assert_eq!(
                actor.agent_presence.get("recipient").unwrap().state,
                AgentPresenceState::Working,
                "cross-workspace or cross-tab Hook must not mark the Agent ready",
            );
        }

        assert_eq!(
            post(&client, port, &bearer, "workspace", "tab-recipient", "Stop").await,
            204,
        );
        let ServerCommand::AgentHookEvent { event } =
            tokio::time::timeout(Duration::from_secs(3), rx.recv())
                .await
                .unwrap()
                .unwrap()
        else {
            panic!("expected native Stop event");
        };
        actor.handle_agent_hook_event(event).await;
        assert_eq!(
            actor.agent_presence.get("recipient").unwrap().state,
            AgentPresenceState::Done,
        );
        assert!(actor.agent_presence.is_injection_ready("recipient"));
    }
}
