//! What Bots and the desktop apps can see and decide about workers.
use super::bot_wake_queue::today;
use super::bot_work_tools::requirements_view;
use super::management_action_requests::action_error;
use super::room_worker_start::stop_key;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    assignment_omission_note, extract_worker_summary, filter_assignments_by_completion,
    page_report, trim_external_history, BotAssignment, BotAssignmentAccepter, BotAssignmentEvent,
    BotAssignmentState, BotProgress, PeerActor,
};
use anyhow::Result;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_LISTED: usize = 50;

pub(super) fn is_bot_work_request(method: &str) -> bool {
    matches!(
        method,
        "managementAgent.botWork"
            | "managementAgent.setBotWorkPaused"
            | "managementAgent.acceptAssignment"
            | "managementAgent.stopAssignment"
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfBot {
    bot_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Paused {
    bot_id: String,
    paused: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Accept {
    assignment_id: String,
    evidence: String,
    #[serde(default)]
    confirmed: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stop {
    assignment_id: String,
    #[serde(default)]
    confirmed: bool,
}

fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> HostResult<T> {
    serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid Bot work request field."))
}
pub(super) fn stored(error: anyhow::Error) -> HostError {
    HostError::state(error.to_string())
}

/// Why there is nothing to accept, for the Bot or the card that still offers
/// it. The user marks work as done.
fn not_to_accept(state: BotAssignmentState, by: BotAssignmentAccepter) -> Option<&'static str> {
    let user = by == BotAssignmentAccepter::User;
    use BotAssignmentState as State;
    match state {
        State::Reported | State::Accepted => None,
        State::Preparing | State::Running | State::NeedsInput => Some(match user {
            true => "The Agent works on this again. Mark it as done after its next report.",
            false => "The Agent works on this again. Accept it after its next report.",
        }),
        State::Stopped => Some(match user {
            true => "This work was stopped, so there is nothing to mark as done.",
            false => "This work was stopped, so there is nothing to accept.",
        }),
        State::Failed | State::Lost | State::Uncertain => Some(match user {
            true => "This work ended without a result that can be marked as done.",
            false => "This work ended without a result that can be accepted.",
        }),
    }
}

/// What a Bot reads about its own work.
fn for_bot(item: &BotAssignment, full: bool) -> Value {
    let mut value = json!({"assignmentId":item.id,"title":item.title,"state":item.state,
        "agent":item.profile_name,"projectId":item.project_id,"workspaceId":item.workspace_id,
        "workspaceName":item.workspace_name,"tabId":item.tab_id,"handle":item.session_id,
        "createdAt":item.created_at,"updatedAt":item.updated_at,"lastError":item.last_error});
    if let Some(bot) = &item.worker_bot_id {
        value["workerBotId"] = json!(bot);
    }
    if full {
        value["task"] = json!(item.task);
        value["report"] = json!(item.report);
        value["reportTruncated"] = json!(item.report_truncated);
        value["reportedAt"] = json!(item.reported_at);
        value["acceptedEvidence"] = json!(item.accepted_evidence);
        value["untrustedReport"] = json!(true);
        if let Some(until) = item.background_until {
            value["waitsForBackgroundWork"] = json!({"tasks":item.background,"until":until,
                "note":"The report is only a step. The Agent ended its turn and goes on when this work ends."});
        }
        value["taskSuccessVerified"] = json!(item.state == BotAssignmentState::Accepted);
    }
    value
}

impl ServerActor {
    pub(super) async fn calling_bot(&self, generation: &str) -> HostResult<String> {
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?;
        self.bot_of_chat(chat.as_deref())
            .await?
            .ok_or_else(|| HostError::state("Only a chat of a Bot can use this tool."))
    }

    /// Never tells a Bot that the assignment of another one exists.
    pub(super) async fn own_assignment(
        &self,
        generation: &str,
        id: &str,
    ) -> HostResult<BotAssignment> {
        let bot = self.calling_bot(generation).await?;
        self.runtime_store
            .bot_assignment(id)
            .await
            .map_err(stored)?
            .filter(|item| item.bot_id == bot)
            .ok_or_else(|| HostError::state("This Bot has no such assignment."))
    }

    pub(super) async fn list_own_assignments(
        &self,
        generation: &str,
        include_completed: bool,
        limit: usize,
    ) -> HostResult<Value> {
        let bot = self.calling_bot(generation).await?;
        let all = self
            .runtime_store
            .bot_assignments(&bot)
            .await
            .map_err(stored)?;
        let progress = self
            .runtime_store
            .bot_progress(&bot)
            .await
            .map_err(stored)?;
        let pauses = self
            .runtime_store
            .bot_quota_pauses(&bot)
            .await
            .map_err(stored)?;
        let reasons = self
            .runtime_store
            .open_reasons(&bot)
            .await
            .map_err(stored)?;
        let filtered = filter_assignments_by_completion(&all, include_completed, limit);
        let ids: Vec<&str> = filtered.items.iter().map(|item| &*item.id).collect();
        let links = self.links_of_work(&ids).await?;
        let owned: Vec<BotAssignment> = filtered.items.iter().map(|item| (*item).clone()).collect();
        let titles = self.shown_titles(&owned).await?;
        let renewals = self.renewal_words(&owned).await?;
        let items: Vec<_> = filtered
            .items
            .iter()
            .map(|item| {
                let mut value = for_bot(item, false);
                if let Some(map) = value.as_object_mut() {
                    if map.get("lastError").is_some_and(Value::is_null) {
                        map.remove("lastError");
                    }
                }
                if let Some(title) = titles.get(&item.id) {
                    value["title"] = json!(title);
                }
                if let Some(reason) = reasons.get(&item.id) {
                    value["openReason"] = json!(reason);
                }
                if let Some(entry) = progress.get(&item.id) {
                    value["progress"] = json!(entry);
                }
                if let Some(link) = links.get(&item.id) {
                    value["link"] = json!(link);
                }
                if let Some(word) = renewals.get(&item.id) {
                    value["renewal"] = word.clone();
                }
                if let Some(pause) = pauses.get(&item.id) {
                    value["quotaPause"] = json!(pause);
                }
                self.show_neighbours(&mut value, item);
                value
            })
            .collect();
        let mut response = json!({
            "kind": "assignments",
            "items": items,
            "total": all.len(),
            "includeCompleted": include_completed,
            "omittedCount": filtered.omitted_ended_count,
            "openQuestions": self.asked_by(&bot).await?,
        });
        let woken = self.lead_wake_summary(&bot, 7).await.map_err(stored)?;
        if woken.as_array().is_some_and(|days| !days.is_empty()) {
            response["wakeLog"] = woken;
        }
        if !filtered.omitted_by_state.is_empty() {
            response["omittedByState"] = json!(filtered.omitted_by_state);
        }
        if filtered.truncated_by_limit > 0 {
            response["truncatedByLimit"] = json!(filtered.truncated_by_limit);
        }
        if let Some(note) = assignment_omission_note(
            filtered.omitted_ended_count,
            &filtered.omitted_by_state,
            filtered.truncated_by_limit,
        ) {
            response["note"] = json!(note);
        }
        Ok(response)
    }

    pub(super) async fn read_own_assignment(
        &self,
        generation: &str,
        id: &str,
        report_offset: usize,
        report_limit: usize,
        include_full_requirements: bool,
    ) -> HostResult<Value> {
        let item = self.own_assignment(generation, id).await?;
        // The Bot now knows, so a message about it would cost a turn.
        self.runtime_store
            .consume_bot_assignment_wakes(id)
            .await
            .map_err(stored)?;
        let saved = self
            .runtime_store
            .assignment_full_report(id)
            .await
            .map_err(stored)?;
        let mut value = for_bot(&item, true);
        let source = saved
            .as_ref()
            .map(|row| (row.report.as_str(), row.original_bytes, row.truncated, true))
            .or_else(|| {
                item.report
                    .as_deref()
                    .map(|text| (text, text.len(), item.report_truncated, false))
            });
        if let Some((full_text, original_bytes, storage_truncated, full_saved)) = source {
            let page = page_report(
                full_text,
                original_bytes,
                storage_truncated,
                report_offset,
                report_limit,
            );
            // Skip repeating the summary when page 1 already contains the full report.
            if report_offset == 0 && page.has_more {
                let extracted = extract_worker_summary(full_text);
                if let Some(summary) = extracted.summary {
                    value["reportSummary"] = json!(summary);
                }
            }
            value["report"] = json!(page.text);
            value["reportTruncated"] = json!(storage_truncated);
            value["reportPage"] = json!({
                "offset": page.offset,
                "limit": page.limit,
                "returnedChars": page.returned_chars,
                "totalChars": page.total_chars,
                "totalBytes": page.total_bytes,
                "originalBytes": page.original_bytes,
                "nextOffset": page.next_offset,
                "hasMore": page.has_more,
                "fullReportSaved": full_saved,
                "storageTruncated": page.storage_truncated,
            });
        }
        if let Some(title) = self
            .shown_titles(std::slice::from_ref(&item))
            .await?
            .remove(id)
        {
            value["title"] = json!(title);
        }
        let reasons = self.runtime_store.open_reasons(&item.bot_id).await;
        value["openReason"] = json!(reasons.map_err(stored)?.get(id));
        let all = self
            .runtime_store
            .bot_requirements(id)
            .await
            .map_err(stored)?;
        value["requirements"] = json!(requirements_view(&all, include_full_requirements));
        value["link"] = json!(self.link_of_work(id).await?);
        value["progress"] = json!(self.progress(&item).await?);
        if let Some(mut external) = self.external_work_view(&item).await.map_err(stored)? {
            let messages = self.runtime_store.external_messages(id).await;
            let messages = messages.map_err(stored)?;
            let total = messages.len();
            let kept = trim_external_history(messages);
            if kept.len() < total {
                external["omittedMessages"] = json!(total - kept.len());
            }
            external["messages"] = kept
                .iter()
                .map(|message| {
                    json!({"from":message.author,"kind":message.kind,"text":message.text,
                        "at":message.created_at,"read":message.read})
                })
                .collect();
            value["external"] = external;
        }
        if let Some(pause) = self
            .runtime_store
            .bot_quota_pause(id)
            .await
            .map_err(stored)?
        {
            value["quotaPause"] = json!(pause);
        }
        self.show_neighbours(&mut value, &item);
        Ok(json!({"kind":"assignment","assignment":value}))
    }

    async fn progress(&self, item: &BotAssignment) -> HostResult<Option<BotProgress>> {
        let mut all = self
            .runtime_store
            .bot_progress(&item.bot_id)
            .await
            .map_err(stored)?;
        Ok(all.remove(&item.id))
    }

    /// Only work that goes on can collide with other work.
    fn show_neighbours(&self, value: &mut Value, item: &BotAssignment) {
        if matches!(
            item.state,
            BotAssignmentState::Running | BotAssignmentState::NeedsInput
        ) {
            self.show_agents_beside(value, &item.workspace_id, item.session_id.as_deref());
        }
    }

    /// Ends one of this Bot's workers that never became reported. The slot is
    /// freed and nothing is accepted. A busy Terminal is interrupted first.
    pub(super) async fn stop_own_assignment(
        &mut self,
        generation: &str,
        id: &str,
    ) -> HostResult<Value> {
        self.own_assignment(generation, id).await?;
        self.stop_worker(id).await?;
        let item = self.own_assignment(generation, id).await?;
        let mut value = for_bot(&item, false);
        value["progress"] = json!(self.progress(&item).await?);
        value["link"] = json!(self.link_of_work(id).await?);
        Ok(json!({
            "kind": "assignment",
            "assignment": value,
            "note": "The worker was stopped and its slot is free. Nothing was accepted."
        }))
    }

    pub(super) async fn accept_own_assignment(
        &self,
        generation: &str,
        id: &str,
        evidence: String,
    ) -> HostResult<Value> {
        self.own_assignment(generation, id).await?;
        let item = self
            .accept(id, BotAssignmentAccepter::Bot, evidence)
            .await?;
        let mut value = for_bot(&item, false);
        value["progress"] = json!(self.progress(&item).await?);
        value["link"] = json!(self.link_of_work(id).await?);
        Ok(json!({"kind":"assignment","assignment":value}))
    }

    pub(super) async fn accept(
        &self,
        id: &str,
        by: BotAssignmentAccepter,
        evidence: String,
    ) -> HostResult<BotAssignment> {
        let store = &self.runtime_store;
        let known = store.bot_assignment(id).await.map_err(stored)?;
        if let Some(reason) = known.and_then(|item| not_to_accept(item.state, by)) {
            return Err(HostError::state(reason));
        }
        let (item, _) = store
            .advance_bot_assignment(
                id,
                BotAssignmentEvent::Accepted { by, evidence },
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        store
            .consume_bot_assignment_wakes(id)
            .await
            .map_err(stored)?;
        store.clear_bot_quota_pause(id).await.map_err(stored)?;
        self.notice_bot_work(&item.bot_id);
        Ok(item)
    }

    pub(super) async fn handle_bot_work_request(
        &mut self,
        method: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        let bot = match method {
            "managementAgent.botWork" => parse::<OfBot>(payload)?.bot_id,
            "managementAgent.setBotWorkPaused" => {
                let request: Paused = parse(payload)?;
                let store = &self.runtime_store;
                if self.bots().await?.bot(&request.bot_id).is_none() {
                    return Err(HostError::state("Bot not found"));
                }
                if request.paused {
                    store.pause_bot_dispatch(&request.bot_id).await
                } else {
                    store.resume_bot_dispatch(&request.bot_id, Utc::now()).await
                }
                .map_err(stored)?;
                self.notice_bot_work(&request.bot_id);
                request.bot_id
            }
            "managementAgent.acceptAssignment" => {
                let request: Accept = parse(payload)?;
                if self.is_remote_work(&request.assignment_id).await? {
                    let id = &request.assignment_id;
                    let (by, confirmed) = (PeerActor::User, request.confirmed);
                    self.accept_remote_work(id, by, request.evidence, confirmed)
                        .await?;
                    alera_core::runtime::USER_ASSIGNMENTS.to_owned()
                } else {
                    self.accept(
                        &request.assignment_id,
                        BotAssignmentAccepter::User,
                        request.evidence,
                    )
                    .await?
                    .bot_id
                }
            }
            "managementAgent.stopAssignment" => {
                let Stop {
                    assignment_id: id,
                    confirmed,
                } = parse(payload)?;
                if self.is_remote_work(&id).await? {
                    self.stop_remote_work(&id, PeerActor::User, confirmed)
                        .await?;
                    alera_core::runtime::USER_ASSIGNMENTS.to_owned()
                } else {
                    self.stop_worker(&id).await?
                }
            }
            _ => return Err(HostError::format("Unknown Bot work request.")),
        };
        self.bot_work(&bot).await.map_err(stored)
    }

    pub(super) async fn bot_work(&self, bot: &str) -> Result<Value> {
        let store = &self.runtime_store;
        let mut assignments = store.bot_assignments(bot).await?;
        assignments.truncate(MAX_LISTED);
        // Apps ask often and do not show it. Fifty long tasks would also come
        // close to the size limit of a reply.
        for item in &mut assignments {
            item.task.clear();
        }
        let waiting: Vec<_> = store
            .queued_bot_wakes()
            .await?
            .into_iter()
            .filter(|wake| wake.bot_id == bot)
            .collect();
        let quota_pauses = store.bot_quota_pauses(bot).await?;
        let mut listed = serde_json::to_value(&assignments)?;
        let merging = self.waiting_reports_of_lead().await?;
        for (index, item) in assignments.iter().enumerate() {
            if let Some(due) = merging.get(&item.id) {
                listed[index]["mergeUntil"] = json!(due);
            }
            if let Some(external) = self.external_work_view(item).await? {
                listed[index]["external"] = external;
            }
        }
        let woken = self.lead_wake_summary(bot, 7).await?;
        Ok(
            json!({"botId":bot,"assignments":listed,"wakeLog":woken,"waitingNotices":waiting,
            "quotaPauses":quota_pauses,
            "dispatch":store.bot_dispatch_state(bot).await?,
            "maxWorkers":store.bot_worker_limit().await?,"maxWakesADay":store.bot_wakes_a_day().await?,
            "wakesToday":store.bot_wake_batches_since(bot, today(Utc::now())).await?}),
        )
    }

    /// Interrupts the Agent and leaves its Terminal open.
    pub(super) async fn stop_worker(&mut self, id: &str) -> HostResult<String> {
        self.cancel_peer_start(id).await;
        let item = self
            .runtime_store
            .bot_assignment(id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Assignment not found"))?;
        if !item.state.is_active() {
            if item.state == BotAssignmentState::Stopped
                && self
                    .runtime_store
                    .clear_bot_quota_pause(id)
                    .await
                    .map_err(stored)?
            {
                self.notice_bot_work(&item.bot_id);
                return Ok(item.bot_id);
            }
            return Err(HostError::state("This worker is not active any more."));
        }
        if item.is_of_a_bot() {
            self.stop_lead_work(&item).await?;
            self.notice_bot_work(&item.bot_id);
            return Ok(item.bot_id);
        }
        let _held = match item.is_external() {
            true => self.external_write_lock(&item).await?,
            false => None,
        };
        if let Some(session) = item.session_id.as_deref() {
            let same = self.sessions.get(session).is_some_and(|live| {
                live.running() && Some(live.instance_id()) == item.session_instance
            });
            // Only an Agent that is seen at work gets the interrupt. In an
            // idle one the same key could close it.
            let busy = self
                .agent_presence
                .get(session)
                .filter(|seen| !seen.state.accepts_injection())
                .and_then(stop_key);
            // An empty agy prompt treats Ctrl+C as exit. Leave the process up.
            if let Some(key) = busy.filter(|_| same && !self.agy_ctrl_c_closes(session)) {
                self.agent_presence.invalidate_management_input(session);
                self.queue_orchestration_control(session, key)?;
            }
        }
        let (item, _) = self
            .runtime_store
            .advance_bot_assignment(id, BotAssignmentEvent::Stopped, Utc::now())
            .await
            .map_err(stored)?;
        self.runtime_store
            .consume_ended_bot_wakes(id)
            .await
            .map_err(stored)?;
        self.runtime_store
            .clear_bot_quota_pause(id)
            .await
            .map_err(stored)?;
        self.notice_bot_work(&item.bot_id);
        Ok(item.bot_id)
    }

    /// Runs once the Terminals of the last Host are back, and before any Bot
    /// can be told something.
    pub(super) async fn recover_bot_work(&mut self) {
        if let Err(error) = self.settle_bot_work().await {
            // Without this step a Bot could hear about work twice.
            tracing::error!("the workers of Bots were not recovered: {error}");
            return;
        }
        self.settle_merge_runs().await;
        self.load_quota_history(Utc::now()).await;
        self.start_quota_calibration_if_due();
        self.bot_wakes.enabled = true;
        self.handle_bot_wake_tick(Utc::now()).await;
    }

    async fn settle_bot_work(&self) -> Result<()> {
        use BotAssignmentState as State;
        let store = &self.runtime_store;
        store.settle_interrupted_bot_wakes().await?;
        store.settle_interrupted_quota_threshold_alerts().await?;
        store.settle_interrupted_bot_reminders().await?;
        self.rebind_recovered_quota_pauses(Utc::now()).await?;
        self.settle_interrupted_quota_handovers(Utc::now()).await?;
        for (id, live) in &self.sessions {
            if live.running() && (live.recovered || live.agent_identity.resumed.is_some()) {
                store.keep_accepted_terminal(id, live.instance_id()).await?;
            }
        }
        for item in store.open_bot_assignments().await? {
            // It has no Terminal. Its messages say how far it is.
            if item.is_of_a_bot() || item.is_external() {
                continue;
            }
            let live = item
                .session_id
                .as_deref()
                .and_then(|id| self.sessions.get(id))
                .filter(|session| session.recovered && session.running());
            if let Some(session) = live {
                store
                    .rebind_bot_assignment(&item.id, session.instance_id())
                    .await?;
                if item.state == State::Running && item.waiting_since.is_some() {
                    self.check_waiting_bot_worker(item.id);
                }
                continue;
            }
            // The Host has just started its Terminal again.
            let reopened = item
                .session_id
                .as_deref()
                .and_then(|id| self.sessions.get(id))
                .filter(|live| live.running() && live.agent_identity.resumed.is_some());
            if let Some(session) =
                reopened.filter(|_| matches!(item.state, State::Reported | State::Stopped))
            {
                store
                    .rebind_bot_assignment(&item.id, session.instance_id())
                    .await?;
                continue;
            }
            let event = match item.state {
                State::Preparing => BotAssignmentEvent::Uncertain {
                    error: "Alera closed while the worker started.".into(),
                },
                // The user closed what the user ran.
                State::Running | State::NeedsInput if item.is_followed() => {
                    BotAssignmentEvent::Stopped
                }
                State::Running | State::NeedsInput => BotAssignmentEvent::Lost {
                    error: "Alera closed before the worker reported.".into(),
                },
                _ => continue,
            };
            store
                .advance_bot_assignment(&item.id, event, Utc::now())
                .await?;
        }
        Ok(())
    }
}
