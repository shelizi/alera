//! Workers a person starts from a group chat, and messages that do not wait
//! until a worker is free.
use super::bot_worker_dispatch::refusal;
use super::dispatch_profiles::{dispatch_profile, dispatch_profiles, is_saved};
use super::room_attachments::with_files;
use super::room_delivery::ROOM_GENERATION;
use super::room_requests::{check_peer_task_text, check_text, stored};
use super::work_titles::TitleOrigin;
use super::worker_choices::launch_choices;
use super::{ServerActor, ServerCommand};
use crate::management_actions::{Outcome, WorkerChoice, WorkerTarget};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::{AgentPresence, AgentPresenceState};
use crate::terminal_host::orchestration::agent_prompt_injection::{
    build_agent_prompt_paste_bytes, AGENT_PROMPT_SUBMIT,
};
use crate::terminal_host::orchestration::message_delivery::DEFERRED_ENTER_DELAY_MS;
use crate::terminal_host::session::PtyWriteCompletion;
use alera_core::agent_descriptor::agent_descriptor;
use alera_core::runtime::{
    BotAssignment, BotReportFormat, NewBotAssignment, NewRoomMessage, RoomAuthor, RoomDelivery,
    RoomDeliveryEvent, RoomMessage, RoomTarget, RoomTargetKind, USER_ASSIGNMENTS,
};
use anyhow::Result;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

/// An Agent needs a moment after its interrupt before it takes text again.
pub(super) const AFTER_INTERRUPT: Duration = Duration::from_millis(1500);
/// Claude Code ignores Ctrl+C while its question is on screen, and
/// text typed there becomes the answer to its first question.
const CLOSE_PROMPT: &[u8] = b"\x1b";
const GONE: &str = "The worker is no longer there.";
const NO_REPORTS: &str = "Status Hooks are off for this Agent, so its reports do not appear here.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Start {
    message_id: String,
    project_id: String,
    workspace_id: String,
    profile_id: String,
    text: String,
    attachments: Option<Value>,
    model: Option<String>,
    effort: Option<String>,
}

/// What makes a busy Agent take a new message.
pub(super) fn stop_key(seen: &AgentPresence) -> Option<&'static [u8]> {
    let agent = agent_descriptor(&seen.agent_type)?;
    let asks = matches!(
        seen.state,
        AgentPresenceState::Waiting | AgentPresenceState::Blocked
    );
    Some(if asks && agent.id == "claude" {
        CLOSE_PROMPT
    } else {
        agent.interrupt_bytes
    })
}

impl ServerActor {
    /// Agents and worktrees a new worker can have, in one project or in all.
    pub(super) async fn room_start_choices(&self, project: Option<&str>) -> HostResult<Value> {
        let store = &self.runtime_store;
        let busy: Vec<String> = store.busy_assignment_workspaces().await.map_err(stored)?;
        let agents: Vec<Value> = dispatch_profiles(store)
            .await?
            .into_iter()
            .map(|agent| {
                let (model, efforts) = launch_choices(&agent);
                json!({"id":agent.id,"name":agent.name,"agentType":agent.agent_type,
                    "saved":is_saved(&agent),"choosesModel":model,"efforts":efforts})
            })
            .collect();
        let worktrees: Vec<Value> = store
            .room_worktrees(project)
            .await
            .map_err(stored)?
            .iter()
            .map(|item| {
                json!({"id":item.id,"name":item.name,"projectId":item.project_id,
                    "busy":busy.contains(&item.id)})
            })
            .collect();
        Ok(json!({"agents":agents,"workspaces":worktrees}))
    }

    /// The message is the task of the new worker. Sending the same request
    /// again only returns what was stored.
    pub(super) async fn start_room_worker(&mut self, request: Start) -> HostResult<RoomMessage> {
        self.start_scoped_worker(request, None).await
    }
    pub(super) async fn start_scoped_worker(
        &mut self,
        request: Start,
        peer: Option<(&str, &str, &str)>,
    ) -> HostResult<RoomMessage> {
        let text = if peer.is_some() {
            check_peer_task_text(&request.message_id, &request.text)?
        } else {
            check_text(&request.message_id, &request.text)?
        };
        let files = self.room_files(request.attachments).await?;
        let task = with_files(&text, &files);
        let store = self.runtime_store.clone();
        let workspace = self
            .management_workspace_target(&request.workspace_id)
            .await?;
        if workspace.project_id != request.project_id {
            return Err(HostError::state("Workspace not found in this project."));
        }
        let profile = dispatch_profile(&store, &request.profile_id)
            .await?
            .ok_or_else(|| HostError::state("Configured Agent profile not found."))?;
        if peer.is_some()
            && !crate::terminal_host::peer_access::scope::profile_allowed(
                &store.peer_access_settings().await.map_err(stored)?,
                &profile,
            )
        {
            return Err(HostError::state("Profile not allowed."));
        }
        let mut choice = WorkerChoice {
            model: request.model,
            effort: request.effort,
        };
        // Work from another computer is held to the list of this one.
        if peer.is_some() {
            self.enforce_dispatch(None, &profile.agent_type, &mut choice, &Default::default())
                .await?;
        }
        // The app only offers what the Agent has, and its Terminal shows the rest.
        self.check_worker_choice(&profile, &choice)?;
        let free = self
            .mutation_queue
            .permits_workspace_execution(&store, &request.workspace_id, None)
            .await;
        if !free {
            return Err(HostError::state("The worktree is being changed."));
        }
        let id = uuid::Uuid::new_v4().to_string();
        let new = NewBotAssignment {
            id: id.clone(),
            bot_id: USER_ASSIGNMENTS.into(),
            chat_id: String::new(),
            title: None,
            task: task.clone(),
            project_id: request.project_id.clone(),
            workspace_id: request.workspace_id.clone(),
            workspace_instance_id: workspace.instance_id.clone(),
            workspace_name: workspace.name.clone(),
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            agent_type: profile.agent_type.clone(),
        };
        let message = NewRoomMessage {
            id: request.message_id.clone(),
            project_id: Some(request.project_id),
            workspace_id: Some(request.workspace_id),
            text,
            reply_to: None,
            target: Some(RoomTarget {
                kind: RoomTargetKind::Assignment,
                id: id.clone(),
                name: profile.name.clone(),
            }),
            attachments: files,
        };
        let created = store
            .create_scoped_assignment(new, message, Utc::now(), peer)
            .await
            .map_err(|error| HostError::state(refusal(&error)))?;
        if created.is_some() {
            if peer.is_some() {
                self.note_peer_choice(&id, &profile, &choice).await;
            }
            let target = WorkerTarget {
                dispatch: None,
                workspace,
                provider: profile.agent_type,
                profile_id: profile.id,
                profile_revision: profile.revision,
                profile_name: profile.name,
                choice,
            };
            let report_format = store.bot_report_format().await.unwrap_or_default();
            let report_language = self.current_report_language().await;
            let mut launch = json!({"workspaceId":target.workspace.workspace_id,
                "profileId":target.profile_id,"prompt":super::bot_worker_dispatch::worker_prompt_with(&task, report_format, &report_language)});
            if peer.is_some() {
                launch["peerDispatch"] = json!(true);
            }
            target.choice.add_to(&mut launch);
            let outcome = self
                .launch_recorded_worker(
                    None,
                    USER_ASSIGNMENTS,
                    &id,
                    TitleOrigin::Derived,
                    &target,
                    &launch,
                )
                .await;
            if matches!(outcome, Outcome::Applied(_) | Outcome::Uncertain(_)) {
                if let Err(error) = store
                    .record_bot_report_format_sent(&id, report_format)
                    .await
                {
                    tracing::warn!("report format state was not recorded: {error}");
                }
            }
            if peer.is_some() {
                if let Outcome::Applied(receipt) = &outcome {
                    self.await_peer_start(&id, &request.message_id, receipt)
                        .await;
                }
                if let Outcome::Failed(receipt) = &outcome {
                    if receipt["code"] == super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE {
                        store
                            .forget_unstarted_peer_work(&id, &request.message_id)
                            .await
                            .map_err(stored)?;
                        return Err(HostError::conflict(
                            super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE,
                            super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE_MESSAGE,
                            Value::Null,
                        ));
                    }
                }
            }
            let reason = |receipt: &Value| receipt["message"].as_str().map(str::to_owned);
            let (event, problem) = match &outcome {
                Outcome::Failed(receipt) => (RoomDeliveryEvent::SendFailed, reason(receipt)),
                Outcome::Uncertain(receipt) => (RoomDeliveryEvent::SendUnknown, reason(receipt)),
                Outcome::Applied(receipt)
                | Outcome::Queued(receipt)
                | Outcome::Delivered(receipt) => (
                    RoomDeliveryEvent::Written,
                    (receipt["reportsAutomatically"] == false).then(|| NO_REPORTS.to_owned()),
                ),
            };
            if peer.is_some() && matches!(outcome, Outcome::Applied(_)) {
                let message = store
                    .room_message(&request.message_id)
                    .await
                    .map_err(stored)?
                    .ok_or_else(|| HostError::state("Message not found."))?;
                self.notice_room(message.project_id.as_deref());
                return Ok(message);
            }
            store
                .change_room_delivery(
                    &request.message_id,
                    event.change().problem(problem.as_deref()),
                )
                .await
                .map_err(stored)?;
        }
        let message = store
            .room_message(&request.message_id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Message not found."))?;
        self.notice_room(message.project_id.as_deref());
        Ok(message)
    }

    /// Promotes a pending peer dispatch after every attachment passed SHA-256
    /// verification and launches its Agent with B's local paths only.
    pub(super) async fn start_peer_ready_worker(
        &mut self,
        pending: alera_core::runtime::PeerPendingDispatch,
        owner: &str,
        files: Vec<alera_core::runtime::RoomAttachment>,
    ) -> HostResult<RoomMessage> {
        let text = check_peer_task_text(&pending.command, &pending.text)?;
        let task = with_files(&text, &files);
        if task.len() > super::room_requests::MAX_WORKER_TEXT_BYTES {
            return Err(HostError::conflict(
                "task_too_large",
                "The message and attached file paths exceed 4096 bytes.",
                Value::Null,
            ));
        }
        let store = self.runtime_store.clone();
        let workspace = self
            .management_workspace_target(&pending.workspace_id)
            .await?;
        if workspace.project_id != pending.project_id {
            return Err(HostError::state("Workspace not found in this project."));
        }
        let profile = dispatch_profile(&store, &pending.profile_id)
            .await?
            .ok_or_else(|| HostError::state("Configured Agent profile not found."))?;
        if !crate::terminal_host::peer_access::scope::profile_allowed(
            &store.peer_access_settings().await.map_err(stored)?,
            &profile,
        ) {
            return Err(HostError::state("Profile not allowed."));
        }
        let free = self
            .mutation_queue
            .permits_workspace_execution(&store, &pending.workspace_id, None)
            .await;
        if !free {
            return Err(HostError::state("The worktree is being changed."));
        }
        // The list may have become stricter while the files came. Refused work
        // must not become an assignment, which would look like a start.
        let body = serde_json::from_str(&pending.body).unwrap_or_default();
        let mut choice = WorkerChoice::of(&body)?;
        self.enforce_dispatch(None, &profile.agent_type, &mut choice, &Default::default())
            .await
            .map_err(|error| {
                HostError::conflict("profile_denied", error.to_string(), Value::Null)
            })?;
        let id = pending.assignment_id.clone();
        let new = NewBotAssignment {
            id: id.clone(),
            bot_id: USER_ASSIGNMENTS.into(),
            chat_id: String::new(),
            title: None,
            task: task.clone(),
            project_id: pending.project_id.clone(),
            workspace_id: pending.workspace_id.clone(),
            workspace_instance_id: workspace.instance_id.clone(),
            workspace_name: workspace.name.clone(),
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            agent_type: profile.agent_type.clone(),
        };
        let created = store
            .promote_peer_pending_dispatch(owner, &pending.command, new, Utc::now())
            .await
            .map_err(|error| HostError::state(refusal(&error)))?;
        if created.is_some() {
            self.note_peer_choice(&id, &profile, &choice).await;
            let target = WorkerTarget {
                dispatch: None,
                workspace,
                provider: profile.agent_type,
                profile_id: profile.id,
                profile_revision: profile.revision,
                profile_name: profile.name,
                choice,
            };
            let report_format = store.bot_report_format().await.unwrap_or_default();
            let report_language = self.current_report_language().await;
            let mut launch = json!({
                "workspaceId": target.workspace.workspace_id,
                "profileId": target.profile_id,
                "prompt": super::bot_worker_dispatch::worker_prompt_with(&task, report_format, &report_language),
                "peerDispatch": true,
            });
            target.choice.add_to(&mut launch);
            let outcome = self
                .launch_recorded_worker(
                    None,
                    USER_ASSIGNMENTS,
                    &id,
                    TitleOrigin::Derived,
                    &target,
                    &launch,
                )
                .await;
            if matches!(outcome, Outcome::Applied(_) | Outcome::Uncertain(_)) {
                if let Err(error) = store
                    .record_bot_report_format_sent(&id, report_format)
                    .await
                {
                    tracing::warn!("report format state was not recorded: {error}");
                }
            }
            if let Outcome::Applied(receipt) = &outcome {
                self.await_peer_start(&id, &pending.message_id, receipt)
                    .await;
            }
            if let Outcome::Failed(receipt) = &outcome {
                if receipt["code"] == super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE {
                    store
                        .forget_unstarted_peer_work(&id, &pending.message_id)
                        .await
                        .map_err(stored)?;
                    return Err(HostError::conflict(
                        super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE,
                        super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE_MESSAGE,
                        Value::Null,
                    ));
                }
            }
            let reason = |receipt: &Value| receipt["message"].as_str().map(str::to_owned);
            let (event, problem) = match &outcome {
                Outcome::Failed(receipt) => (RoomDeliveryEvent::SendFailed, reason(receipt)),
                Outcome::Uncertain(receipt) => (RoomDeliveryEvent::SendUnknown, reason(receipt)),
                Outcome::Applied(receipt)
                | Outcome::Queued(receipt)
                | Outcome::Delivered(receipt) => (
                    RoomDeliveryEvent::Written,
                    (receipt["reportsAutomatically"] == false).then(|| NO_REPORTS.to_owned()),
                ),
            };
            if matches!(outcome, Outcome::Applied(_)) {
                let message = store
                    .room_message(&pending.message_id)
                    .await
                    .map_err(stored)?
                    .ok_or_else(|| HostError::state("Message not found."))?;
                self.notice_room(message.project_id.as_deref());
                return Ok(message);
            }
            store
                .change_room_delivery(
                    &pending.message_id,
                    event.change().problem(problem.as_deref()),
                )
                .await
                .map_err(stored)?;
        }
        let message = store
            .room_message(&pending.message_id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Message not found."))?;
        self.notice_room(message.project_id.as_deref());
        Ok(message)
    }

    /// Interrupts a busy worker, so a waiting message reaches it now. Only an
    /// answer to what it shows may close that.
    pub(super) async fn send_room_message_now(
        &mut self,
        id: &str,
        answers: bool,
    ) -> HostResult<RoomMessage> {
        use RoomDelivery::Queued;
        let store = self.runtime_store.clone();
        let message = store
            .room_message(id)
            .await
            .map_err(stored)?
            .filter(|message| message.delivery == Some(Queued))
            .ok_or_else(|| HostError::state("The message is no longer in that state."))?;
        // It only skips the wait. Nobody has to be interrupted for that.
        let holds = store.room_holds(Utc::now()).await.map_err(stored)?;
        if holds.contains_key(id) {
            for each in self.room_message_and_copies(id).await? {
                store.end_room_hold(&each).await.map_err(stored)?;
            }
            self.notice_room(message.project_id.as_deref());
            self.look_at_rooms();
            return Ok(message);
        }
        let item = match &message.target {
            Some(target) if target.kind == RoomTargetKind::Assignment => {
                self.live_room_worker(&target.id).await.map_err(stored)?
            }
            _ => return Err(HostError::state("Only a worker can be interrupted.")),
        };
        let item = item.ok_or_else(|| HostError::state(GONE))?;
        if item.is_of_a_bot() {
            return Err(HostError::state("Only an Agent in a Terminal can be interrupted. The Bot gets the message by itself."));
        }
        // Nobody knows of a turn, so there is nothing to interrupt. The usual
        // way checks the Terminal itself and says what it still waits for.
        let reported = item
            .session_id
            .as_deref()
            .is_some_and(|session| self.agent_presence.get(session).is_some());
        if !answers && !reported {
            self.tell_room_worker(&message, &item.id)
                .await
                .map_err(stored)?;
            let message = store
                .room_message(id)
                .await
                .map_err(stored)?
                .ok_or_else(|| HostError::state("Message not found."))?;
            return match (message.delivery, &message.problem) {
                (Some(Queued), Some(problem)) => Err(HostError::state(problem.clone())),
                _ => Ok(message),
            };
        }
        if !self.peer_message_may_go(&message).await.map_err(stored)? {
            return Err(HostError::state("The message cannot be sent now."));
        }
        let session = self.room_worker_input(&item).await?;
        // The key that interrupts could also answer what it shows.
        if !answers && self.agent_presence.asks_the_user(&session) {
            return Err(HostError::state(
                "The worker shows a question or an approval in its Terminal.",
            ));
        }
        if !store
            .change_room_delivery(id, RoomDeliveryEvent::Taken.change().problem(None))
            .await
            .map_err(stored)?
        {
            return Err(HostError::state("The message is no longer in that state."));
        }
        // In an idle Agent the same key could close it. An empty agy composer
        // is that case even while background work keeps the status Working.
        let busy = self
            .agent_presence
            .get(&session)
            .filter(|seen| !seen.state.accepts_injection())
            .and_then(stop_key)
            .filter(|_| !self.agy_ctrl_c_closes(&session));
        if let Some(key) = busy {
            self.agent_presence.invalidate_management_input(&session);
            if let Err(error) = self.queue_orchestration_control(&session, key) {
                store
                    .change_room_delivery(id, RoomDeliveryEvent::NotSent.change().problem(None))
                    .await
                    .map_err(stored)?;
                return Err(error);
            }
            let (inbox, id) = (self.inbox.clone(), id.to_owned());
            tokio::spawn(async move {
                tokio::time::sleep(AFTER_INTERRUPT).await;
                let _ = inbox.send(ServerCommand::RoomWorkerInterrupted(id));
            });
        } else {
            self.type_to_room_worker(&message, &item)
                .await
                .map_err(stored)?;
        }
        self.notice_room(message.project_id.as_deref());
        store
            .room_message(id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Message not found."))
    }

    pub(super) async fn handle_room_worker_interrupted(&mut self, id: &str) {
        let result: Result<()> = async {
            let message = self.runtime_store.room_message(id).await?;
            let Some(message) =
                message.filter(|message| message.delivery == Some(RoomDelivery::Sending))
            else {
                return Ok(());
            };
            let worker = match &message.target {
                Some(target) => self.room_worker_on_the_way(&target.id).await?,
                None => None,
            };
            match worker {
                Some(item) => self.type_to_room_worker(&message, &item).await,
                None => {
                    self.settle_room_message(
                        &message,
                        RoomDeliveryEvent::SendFailed.change().problem(Some(GONE)),
                    )
                    .await
                }
            }
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("a message to an interrupted worker was not sent: {error}");
        }
    }

    /// The Terminal of the worker, as long as nothing else writes to it.
    pub(super) async fn room_worker_input(&mut self, item: &BotAssignment) -> HostResult<String> {
        self.room_worker_input_checked(item, false).await
    }

    async fn room_worker_input_checked(
        &mut self,
        item: &BotAssignment,
        allow_unheard_resume: bool,
    ) -> HostResult<String> {
        let (Some(tab), Some(session)) = (&item.tab_id, &item.session_id) else {
            return Err(HostError::state(GONE));
        };
        if !self.is_ready_again(session) {
            return Err(HostError::state(super::room_delivery::OPENING_WORKER));
        }
        if self.may_be_a_plain_shell(session) {
            return Err(HostError::state(super::room_delivery::UNHEARD_WORKER));
        }
        let allow_recovered_resume = allow_unheard_resume
            && self.agent_presence.agent_type(session).is_none()
            && self.session_screen_safe_to_resume(session)
            && self.sessions.get(session).is_some_and(|live| {
                live.running()
                    && live.workspace_id == item.workspace_id
                    && live.tab_id == *tab
                    && live.moved_workspace_fence.is_empty()
                    && Some(live.instance_id()) == item.session_instance
            });
        if !allow_recovered_resume {
            self.verify_global_agent_control_target(
                session,
                &json!({"expectedWorkspaceId":item.workspace_id,"expectedTabId":tab}),
            )?;
        }
        if self.phone_is_writing(session) {
            return Err(HostError::state(super::room_delivery::PHONE_WRITES));
        }
        let other = self
            .sessions
            .get(session)
            .is_none_or(|live| live.portable_prepare.is_some());
        let free = self
            .mutation_queue
            .permits_workspace_execution(&self.runtime_store, &item.workspace_id, None)
            .await;
        if other || !free {
            return Err(HostError::state("The Terminal is in use."));
        }
        Ok(session.clone())
    }

    /// Writes a message that is marked as `sending`, without asking whether
    /// the Agent says it is idle: not every Agent reports its interrupt.
    pub(super) async fn type_to_room_worker(
        &mut self,
        message: &RoomMessage,
        item: &BotAssignment,
    ) -> Result<()> {
        let handover = match &item.tab_id {
            Some(tab) => self.handover_before(message, tab).await,
            None => String::new(),
        };
        let mut text = handover + &with_files(&message.text, &self.files_of(&message.id).await?);
        let is_resume = self.is_claimed_quota_resume(&item.id, &message.id).await;
        let mut attach_mode: Option<BotReportFormat> = None;
        if !is_resume
            && message.author == RoomAuthor::Bot
            && self
                .runtime_store
                .bot_report_format_sent(&item.id)
                .await?
                .is_none()
        {
            let mode = self.runtime_store.bot_report_format().await?;
            if mode == BotReportFormat::Outline {
                let language = self.current_report_language().await;
                text.push_str("\n\n[Alera] ");
                text.push_str(super::bot_worker_dispatch::outline_instruction(&language));
            }
            attach_mode = Some(mode);
        }
        let sent = match self.room_worker_input_checked(item, is_resume).await {
            // Only the exit confirmation that is on screen now. An empty
            // composer, including one whose turn is already done, still
            // receives the message.
            Ok(session) if self.agy_exit_confirm_showing(&session) => {
                self.runtime_store
                    .change_room_delivery(
                        &message.id,
                        RoomDeliveryEvent::NotSent
                            .change()
                            .problem(Some(super::agy_background_input::EMPTY_INTERRUPT)),
                    )
                    .await?;
                self.notice_room(message.project_id.as_deref());
                return Ok(());
            }
            Ok(session) if self.session_has_quota_menu(&session) => {
                // Keep queued rather than marking failed if a menu appeared
                // right before writing.
                self.runtime_store
                    .change_room_delivery(
                        &message.id,
                        RoomDeliveryEvent::NotSent
                            .change()
                            .problem(Some(super::bot_quota_recovery::QUOTA_MENU_WORKER)),
                    )
                    .await?;
                self.notice_room(message.project_id.as_deref());
                return Ok(());
            }
            Ok(session) => {
                let queued = self.queue_room_text(&session, &message.id, &text);
                if queued.is_ok() {
                    if let Some(mode) = attach_mode {
                        if let Err(error) = self
                            .runtime_store
                            .record_bot_report_format_sent(&item.id, mode)
                            .await
                        {
                            tracing::warn!("report format state was not recorded: {error}");
                        }
                    }
                }
                queued
            }
            Err(error) => Err(error),
        };
        if let Err(error) = sent {
            // Nothing was written yet.
            let error = error.to_string();
            if self
                .runtime_store
                .settle_unsent_assignment_message(
                    &message.id,
                    RoomDeliveryEvent::SendFailed,
                    &error,
                    Utc::now(),
                )
                .await?
            {
                self.notice_room(message.project_id.as_deref());
                self.notice_bot_work(&item.bot_id);
            }
        }
        Ok(())
    }

    pub(super) fn queue_room_text(
        &mut self,
        session: &str,
        id: &str,
        text: &str,
    ) -> HostResult<()> {
        self.queue_agent_text(ROOM_GENERATION, session, id, text)
    }

    /// Pastes the text and submits it. `generation` says who hears of the write.
    pub(super) fn queue_agent_text(
        &mut self,
        generation: &str,
        session: &str,
        id: &str,
        text: &str,
    ) -> HostResult<()> {
        let permit = if self.agy_background_input_open(session) {
            self.agent_presence
                .management_input_permit_for_idle_composer(session)
        } else {
            self.agent_presence
                .terminal_management_input_permit(session)
        }
        .ok_or_else(|| HostError::state("Another message is on its way."))?;
        let live = self
            .sessions
            .get_mut(session)
            .ok_or_else(|| HostError::state(GONE))?;
        let completion = PtyWriteCompletion::ManagementAgentMessage {
            generation: generation.into(),
            action_id: id.to_owned(),
            session_instance_id: live.instance_id(),
            permit: permit.clone(),
        };
        let queued = live.queue_write_deferred(
            completion,
            &build_agent_prompt_paste_bytes(text),
            Duration::from_millis(DEFERRED_ENTER_DELAY_MS),
            AGENT_PROMPT_SUBMIT,
        );
        if queued.is_err() {
            permit.revoke();
            self.agent_presence.revoke_management_input(session);
        } else {
            self.agent_presence.note_interrupted_send(session);
        }
        queued.map(|_| ())
    }
}
