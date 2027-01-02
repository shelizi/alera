//! What belongs to a page of the group chat: the start of what each message
//! answers, its question, and the work it speaks of.
use super::attachment_content::add_references;
use super::room_requests::{can_be_told, stored};
use super::ServerActor;
use crate::terminal_host::host_error::HostResult;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::runtime::{
    comparable_source_path, without_question_details, BotAssignment, BotAssignmentState,
    RemoteRoomWork, RoomAuthor, RoomMessage, RoomTargetKind, WorkspaceTabRecord,
};
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const MAX_QUOTE: usize = 200;
/// The message of the acceptance has all of it.
const MAX_EVIDENCE: usize = 500;
const MAX_BOARD: i64 = 100;
/// Of a report on the board and of a pinned message.
pub(super) const MAX_START: usize = 300;

pub(super) fn start_of(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// The work a message may be about. The one that asked another computer for
/// work has the ID of that work.
fn work_id(message: &RoomMessage) -> &str {
    message.assignment_id.as_deref().unwrap_or(&message.id)
}

impl ServerActor {
    pub(super) async fn room_page(
        &self,
        messages: &[RoomMessage],
        more: bool,
        project: Option<&str>,
    ) -> HostResult<Value> {
        let work = self.work_in_room(messages, project).await?;
        // Where each Bot answers, for a person who has to step in.
        let chats = self.runtime_store.room_chats().await.map_err(stored)?;
        let chats: Vec<Value> = chats
            .iter()
            .filter(|chat| chat.project_id.is_none())
            .map(|chat| {
                json!({"projectId":project.unwrap_or_default(),"botId":chat.bot_id,
                    "chatId":chat.chat_id})
            })
            .collect();
        let messages = self.with_quotes(messages).await?;
        Ok(json!({"messages":messages,"hasMore":more,"assignments":work,"chats":chats}))
    }

    /// The start of the message each one answers, which may be on another page.
    pub(super) async fn with_quotes(&self, messages: &[RoomMessage]) -> HostResult<Vec<Value>> {
        let store = &self.runtime_store;
        let ids: Vec<&str> = messages.iter().map(|message| message.id.as_str()).collect();
        let also = store.room_also_answered(&ids).await.map_err(stored)?;
        // Every Bot that got a message answers a copy of it, which nobody sees.
        let answered: Vec<&str> = messages
            .iter()
            .filter_map(|message| message.reply_to.as_deref())
            .chain(also.values().flatten().map(String::as_str))
            .collect();
        let originals = store.room_originals(&answered).await.map_err(stored)?;
        let answered_by = |message: &RoomMessage| {
            let id = message.reply_to.as_ref()?;
            Some(originals.get(id).unwrap_or(id).clone())
        };
        let also_answered = |message: &RoomMessage| -> Vec<String> {
            let ids = also.get(&message.id).into_iter().flatten();
            ids.map(|id| originals.get(id).unwrap_or(id).clone())
                .collect()
        };
        let answered: Vec<String> = messages
            .iter()
            .flat_map(|message| {
                answered_by(message)
                    .into_iter()
                    .chain(also_answered(message))
            })
            .collect();
        let here: HashMap<&str, &RoomMessage> = messages
            .iter()
            .map(|message| (message.id.as_str(), message))
            .collect();
        let far: Vec<&str> = answered
            .iter()
            .map(String::as_str)
            .filter(|id| !here.contains_key(id))
            .collect();
        let far = store.room_messages_named(&far).await.map_err(stored)?;
        let quoted: HashMap<&str, &RoomMessage> = answered
            .iter()
            .map(String::as_str)
            .filter_map(|id| Some((id, here.get(id).copied().or_else(|| far.get(id))?)))
            .collect();
        // Not every event of a worker comes with words.
        let silent: Vec<&str> = quoted
            .values()
            .filter(|message| message.text.trim().is_empty())
            .filter_map(|message| message.assignment_id.as_deref())
            .collect();
        let silent = store.bot_assignments_named(&silent).await.map_err(stored)?;
        let ids: Vec<&str> = here.keys().copied().collect();
        let wordless: Vec<&str> = quoted
            .values()
            .filter(|message| message.text.is_empty())
            .map(|message| message.id.as_str())
            .collect();
        let named = store.room_attachments(&wordless).await.map_err(stored)?;
        let questions = store.room_questions_of(&ids).await.map_err(stored)?;
        let explained: Vec<&str> = quoted.keys().copied().collect();
        let explained = store.room_questions_of(&explained).await.map_err(stored)?;
        let terminals = store.room_terminals(&ids).await.map_err(stored)?;
        let worktrees = store.shown_worktrees(&ids).await.map_err(stored)?;
        let handoffs = store.room_handoffs(&ids).await.map_err(stored)?;
        // When another computer saw what this one only heard of later.
        let remote_times = store.remote_times(&ids).await.map_err(stored)?;
        let files = store.room_attachments(&ids).await.map_err(stored)?;
        let report_sources = match files.is_empty() {
            true => HashMap::new(),
            false => store.report_picture_sources(&ids).await.map_err(stored)?,
        };
        let remote = self.remote_work_of(messages).await?;
        let sources = store.peer_message_sources(&ids).await.map_err(stored)?;
        let pending_peer = store
            .peer_pending_dispatch_by_message(&ids)
            .await
            .map_err(stored)?;
        let pending_map: HashMap<String, _> = pending_peer
            .into_iter()
            .map(|item| (item.message_id.clone(), item))
            .collect();
        let incoming_files = if pending_map.is_empty() {
            Vec::new()
        } else {
            store
                .peer_incoming_files_for_messages(&ids)
                .await
                .map_err(stored)?
        };
        let mut incoming_by_message: HashMap<String, Vec<Value>> = HashMap::new();
        for file in incoming_files {
            incoming_by_message
                .entry(file.message_id)
                .or_default()
                .push(json!({
                    "fileId": file.file_id,
                    "name": file.safe_name,
                    "size": file.expected_size,
                    "receivedBytes": file.received_bytes,
                    "state": file.state,
                    "problem": file.problem,
                }));
        }
        // What another computer names is not on this one.
        let own: Vec<RoomMessage>;
        let own = match remote.is_empty() {
            true => messages,
            false => {
                let messages = messages.iter();
                own = messages
                    .filter(|message| !remote.contains_key(work_id(message)))
                    .cloned()
                    .collect();
                own.as_slice()
            }
        };
        let named_files = self.files_named_in(own).await?;
        let key = match files.is_empty() && named_files.is_empty() {
            true => String::new(),
            false => store.attachment_reference_key().await.map_err(stored)?,
        };
        let changes = store.room_changes(&ids).await.map_err(stored)?;
        let citations = self.citations_in(messages).await?;
        let copies = store.room_copies(&ids).await.map_err(stored)?;
        let copied = copies.values().flatten().map(|copy| copy.id.as_str());
        let sent: Vec<&str> = ids.iter().copied().chain(copied).collect();
        let recalls = store.room_recalls(&sent).await.map_err(stored)?;
        let holds = store.room_holds(Utc::now()).await.map_err(stored)?;
        let of_work: Vec<&str> = messages
            .iter()
            .chain(quoted.values().copied())
            .filter(|message| message.assignment_id.is_some())
            .map(|message| message.id.as_str())
            .collect();
        let earlier = store.earlier_work_titles(&of_work).await.map_err(stored)?;
        let limits = store.bot_wake_notices().await.map_err(stored)?;
        // The apps make no links of addresses that an outside Agent wrote.
        let of_workers: Vec<&str> = messages
            .iter()
            .filter(|message| message.author == RoomAuthor::Worker)
            .filter_map(|message| message.assignment_id.as_deref())
            .collect();
        let outside = store
            .bot_assignments_named(&of_workers)
            .await
            .map_err(stored)?;
        let quote_of = |id: &str| {
            let quoted = quoted.get(id)?;
            let work = quoted.assignment_id.as_deref();
            let details = explained.get(id).and_then(|asked| asked.details.as_deref());
            let text = work
                .filter(|_| quoted.text.trim().is_empty())
                .and_then(|work| silent.get(work))
                .map(|work| earlier.get(&quoted.id).unwrap_or(&work.title))
                .or_else(|| Some(&named.get(&quoted.id)?.first()?.name))
                .map_or_else(
                    || without_question_details(&quoted.text, details),
                    String::as_str,
                );
            Some(json!({"authorName":quoted.author_name,"text":start_of(text, MAX_QUOTE)}))
        };
        let with = |message: &RoomMessage| {
            fn shown_problem(item: &RoomMessage) -> Option<&str> {
                item.problem
                    .as_deref()
                    .filter(|p| *p != super::lead_rotation::CONTINUATION)
            }
            let mut value = json!(message);
            if message.problem.as_deref() == Some(super::lead_rotation::CONTINUATION) {
                value["problem"] = Value::Null;
            }
            let notice = |item: &RoomMessage| {
                shown_problem(item).and_then(crate::terminal_host::host_notices::notice_of)
            };
            if let Some(notice) = notice(message) {
                value["problemNotice"] = notice;
            }
            // A later message to that work is stored without a project.
            let sent_to = message.target.as_ref().map(|it| it.id.as_str());
            if let Some(work) = remote
                .get(work_id(message))
                .or_else(|| remote.get(sent_to?))
            {
                value["projectId"] = json!(work.project);
            }
            if let Some(source) = sources.get(&message.id) {
                value["from"] = json!(source);
            }
            if let Some(pending) = pending_map.get(&message.id) {
                if pending.state == "waiting" || pending.state == "starting" {
                    value["peerFiles"] = json!({
                        "state": "waitingFiles",
                        "files": incoming_by_message.get(&message.id).cloned().unwrap_or_default(),
                    });
                }
            }
            let answered = answered_by(message);
            value["replyTo"] = json!(answered);
            if let Some(copies) = copies.get(&message.id) {
                let each = |message: &RoomMessage| {
                    let mut shown = json!(message.target);
                    shown["delivery"] = json!(message.delivery);
                    shown["problem"] = json!(shown_problem(message));
                    if let Some(notice) = notice(message) {
                        shown["problemNotice"] = notice;
                    }
                    shown["recall"] = json!(recalls.get(&message.id));
                    shown
                };
                let all = std::iter::once(message).chain(copies);
                value["targets"] = all.map(each).collect();
            }
            if let Some(quote) = answered.as_deref().and_then(quote_of) {
                value["quote"] = quote;
            }
            let others: Vec<Value> = also_answered(message)
                .iter()
                .filter_map(|id| {
                    let mut quote = quote_of(id)?;
                    quote["messageId"] = json!(id);
                    Some(quote)
                })
                .collect();
            if !others.is_empty() {
                value["alsoAnswers"] = json!(others);
            }
            if let Some(title) = earlier.get(&message.id) {
                value["workTitle"] = json!(title);
            }
            if let Some(files) = files.get(&message.id) {
                value["attachments"] = json!(files);
                add_references(&key, &message.id, &mut value["attachments"]);
            }
            if let Some(named) = named_files.get(&message.id) {
                let copied = report_sources.get(&message.id);
                let visible_named: Vec<_> = named
                    .files
                    .iter()
                    .filter(|file| {
                        copied.is_none_or(|sources| {
                            !sources.contains(&comparable_source_path(&file.path))
                        })
                    })
                    .cloned()
                    .collect();
                value["namedFiles"] = json!(visible_named);
                add_references(&key, &message.id, &mut value["namedFiles"]);
                for file in value["namedFiles"].as_array_mut().into_iter().flatten() {
                    let path = file["path"].as_str().unwrap_or_default();
                    file["remote"] = json!(named.readable.contains(path));
                }
                if !named.links.is_empty() {
                    value["fileLinks"] = json!(named.links);
                    for link in value["fileLinks"].as_array_mut().into_iter().flatten() {
                        add_references(&key, &message.id, &mut link["files"]);
                    }
                }
            }
            let from_outside = message.author == RoomAuthor::Worker
                && message
                    .assignment_id
                    .as_deref()
                    .and_then(|work| outside.get(work))
                    .is_some_and(|work| work.is_external());
            if from_outside {
                value["externalAgent"] = json!(true);
            }
            if let Some(cited) = citations.get(&message.id) {
                value["citations"] = json!(cited);
            }
            if let Some(changes) = changes.get(&message.id) {
                value["changes"] = json!(changes);
            }
            if let Some(notice) = limits.get(&message.id) {
                value["event"] = json!(notice.event);
                value["wakes"] = json!(notice);
            }
            if let Some(recall) = recalls.get(&message.id) {
                value["recall"] = json!(recall);
            }
            if let Some(until) = holds.get(&message.id) {
                value["heldUntil"] = json!(until);
            }
            if let Some(question) = questions.get(&message.id) {
                value["question"] = json!(question);
                super::room_question_state::mark(&mut value["question"]);
            }
            if let Some(terminal) = terminals.get(&message.id) {
                value["opensTerminal"] = json!(terminal);
            }
            if let Some(worktree) = worktrees.get(&message.id) {
                value["showsWorktree"] = json!(worktree);
            }
            if let Some(handoff) = handoffs.get(&message.id) {
                value["handoff"] = json!(handoff);
            }
            if let Some((at, while_away)) = remote_times.get(&message.id) {
                value["remoteAt"] = json!(at);
                value["whileAway"] = json!(while_away);
            }
            // Reads what was set above, so it stays last.
            if let Some(outbound) = super::room_outbound::outbound(&value) {
                value["outbound"] = outbound;
            }
            value
        };
        Ok(messages.iter().map(with).collect())
    }

    pub(super) async fn show_message(&self, message: &RoomMessage) -> HostResult<Value> {
        let shown = self.with_quotes(std::slice::from_ref(message)).await?;
        Ok(json!({"message":shown.first()}))
    }

    /// The current state of the work these messages speak of, and of the
    /// workers that can be written to.
    pub(super) async fn work_in_room(
        &self,
        messages: &[RoomMessage],
        project: Option<&str>,
    ) -> HostResult<Vec<Value>> {
        let named: HashSet<&str> = messages
            .iter()
            .flat_map(|message| {
                let told = message.target.as_ref();
                let told = told.filter(|target| target.kind == RoomTargetKind::Assignment);
                [
                    message.assignment_id.as_deref(),
                    told.map(|target| target.id.as_str()),
                ]
            })
            .flatten()
            .collect();
        let ids: Vec<&str> = named.iter().copied().collect();
        let store = &self.runtime_store;
        let of_messages = store.bot_assignments_named(&ids).await.map_err(stored)?;
        let mut found: Vec<BotAssignment> = of_messages.into_values().collect();
        let open = store.open_bot_assignments().await.map_err(stored)?;
        found.extend(open.into_iter().filter(|item| {
            !named.contains(item.id.as_str())
                && project.is_none_or(|project| item.project_id == project)
                && can_be_told(item)
        }));
        found.sort_by(|a, b| (b.created_at, &a.id).cmp(&(a.created_at, &b.id)));
        let mut shown = self.show_assignments(&found).await?;
        shown.extend(self.remote_work_in_room(messages, project).await?);
        Ok(shown)
    }

    pub(super) async fn show_assignments(&self, found: &[BotAssignment]) -> HostResult<Vec<Value>> {
        let ids: Vec<&str> = found.iter().map(|item| item.id.as_str()).collect();
        let closed = self.runtime_store.closed_tabs(&ids).await;
        let closed = closed.map_err(stored)?;
        let reports = self.runtime_store.latest_room_reports(&ids).await;
        let reports = reports.map_err(stored)?;
        let goes_on = self.runtime_store.continued_assignments(&ids).await;
        let goes_on = goes_on.map_err(stored)?;
        let show = |item: &BotAssignment| {
            let mut shown = self.show_assignment(item, closed.get(&item.id));
            // The accepted work this is new progress of.
            shown["continues"] = json!(goes_on.get(&item.id));
            shown["reportMessageId"] = json!(reports.get(&item.id));
            shown
        };
        let mut shown: Vec<Value> = found.iter().map(show).collect();
        let mut checks = self.checks_of(found.iter()).await?;
        let mut titles = self.shown_titles(found).await?;
        let sources = self.runtime_store.peer_work_sources(&ids).await;
        let sources = sources.map_err(stored)?;
        let controls = self.runtime_store.peer_controls(&ids).await;
        let controls = controls.map_err(stored)?;
        let pauses = self.runtime_store.open_bot_quota_pauses_map().await;
        let pauses = pauses.map_err(stored)?;
        let (handovers_out, handovers_in) = self
            .runtime_store
            .quota_handovers_for_assignments(&ids)
            .await
            .map_err(stored)?;
        let merging = self.waiting_reports_of_lead().await.map_err(stored)?;
        let renewals = self.renewals().await.map_err(stored)?;
        for (value, item) in shown.iter_mut().zip(found) {
            // Only work that still has a Terminal can be given more.
            if !item.is_of_a_bot() && item.ended_at.is_none()
                || item.state == BotAssignmentState::Accepted
            {
                value["renewal"] = self.renewal_view(&renewals, item).await;
            }
            if let Some(due) = merging.get(&item.id) {
                value["mergeUntil"] = json!(due);
            }
            if let Some(pause) = pauses.get(&item.id) {
                value["quotaPause"] = json!({"kind":pause.kind,"reason":pause.reason,
                    "resetsAt":pause.resets_at,"menuOpen":pause.menu_open});
            }
            if matches!(
                item.state,
                BotAssignmentState::Running
                    | BotAssignmentState::NeedsInput
                    | BotAssignmentState::Preparing
                    | BotAssignmentState::Uncertain
            ) {
                value["currentUsage"] = self
                    .agent_quota_pace
                    .assignment_cumulative_usage_json(&item.id, &item.agent_type);
            }
            if let Some(h) = handovers_out.get(&item.id) {
                value["handedOverTo"] = json!({
                    "assignmentId": h.new_assignment_id,
                    "profileName": h.to_profile_name,
                    "agentType": h.to_agent_type,
                    "state": h.state,
                });
            }
            if let Some(old_id) = handovers_in.get(&item.id) {
                value["handedOverFrom"] = json!(old_id);
            }
            if let Some(title) = titles.remove(&item.id) {
                value["title"] = json!(title);
            }
            if let Some(source) = sources.get(&item.id) {
                value["from"] = json!(source);
            }
            if let Some(control) = controls.get(&item.id) {
                let open = !matches!(
                    item.state,
                    BotAssignmentState::Accepted
                        | BotAssignmentState::Stopped
                        | BotAssignmentState::Failed
                );
                value["peerControl"] = json!({"owner":control.owner,"since":control.since,
                    "background":control.background,"acceptedBy":control.accepted_by,
                    "canTakeOver":open && !control.owner.is_here(),
                    "canHandBack":open && control.owner.is_here()});
            }
            if let Some((state, problem)) = checks.remove(&item.id) {
                value["leadCheck"] = json!(state);
                value["leadCheckProblem"] = json!(problem);
            }
            if let Some(external) = self.external_work_view(item).await.map_err(stored)? {
                value["external"] = external;
            }
        }
        Ok(shown)
    }

    async fn remote_work_of(
        &self,
        messages: &[RoomMessage],
    ) -> HostResult<HashMap<String, RemoteRoomWork>> {
        let sent_to = messages.iter().filter_map(|it| it.target.as_ref());
        let ids: Vec<&str> = messages
            .iter()
            .map(work_id)
            .chain(sent_to.map(|it| it.id.as_str()))
            .collect();
        let found = self.runtime_store.remote_room_work_named(&ids).await;
        let found = found.map_err(stored)?.into_iter();
        Ok(found.map(|work| (work.command.clone(), work)).collect())
    }

    /// Everything the board shows, with the start of each report.
    pub(super) async fn room_board(&self, project: Option<&str>) -> HostResult<Value> {
        let store = &self.runtime_store;
        let found = store.latest_bot_assignments(project, MAX_BOARD).await;
        let found = found.map_err(stored)?;
        let mut shown = self.show_assignments(&found).await?;
        for (value, item) in shown.iter_mut().zip(&found) {
            let report = item.report.as_deref();
            value["report"] = json!(report.map(|text| start_of(text, MAX_START)));
        }
        self.add_remote_board(&mut shown, project, MAX_BOARD)
            .await?;
        Ok(json!({"assignments":shown}))
    }

    /// `closed` is its tab when it was closed from the group chat.
    pub(super) fn show_assignment(
        &self,
        item: &BotAssignment,
        closed: Option<&WorkspaceTabRecord>,
    ) -> Value {
        json!({"id":item.id,"botId":item.bot_id,"chatId":item.chat_id,"title":item.title,
            "workerBotId":item.worker_bot_id,
            "state":item.state,"projectId":item.project_id,"workspaceId":item.workspace_id,
            "workspaceInstanceId":item.workspace_instance_id,"createdAt":item.created_at,
            "workspaceName":item.workspace_name,"profileName":item.profile_name,
            "followed":item.is_followed(),
            "agentType":item.agent_type,"tabId":item.tab_id,"sessionId":item.session_id,
            "canBeTold":self.can_reach(item),
            "canClose":self.can_close(item),"canReopen":self.can_reopen(closed),
            "updatedAt":item.updated_at,"reportedAt":item.reported_at,"endedAt":item.ended_at,
            "lastError":item.last_error,"acceptedBy":item.accepted_by,
            "acceptedEvidence":item.accepted_evidence.as_deref().map(|text| start_of(text, MAX_EVIDENCE)),
            "approval":null,"activity":self.worker_activity(item),
            "cache":self.worker_cache(item)})
    }

    fn worker_cache(&self, item: &BotAssignment) -> Value {
        let session = item.session_id.as_deref();
        let session = session.filter(|_| self.can_reach(item));
        session.map_or(Value::Null, |session| self.rooms.warm.cache(session))
    }

    /// What the Agent does right now, as its own status says. An Agent without
    /// status has none.
    fn worker_activity(&self, item: &BotAssignment) -> Value {
        // A Bot works in a chat, whose turns move its work along.
        if item.is_of_a_bot() {
            let state = match item.state {
                BotAssignmentState::Running => AgentPresenceState::Working,
                BotAssignmentState::NeedsInput => AgentPresenceState::Waiting,
                BotAssignmentState::Reported => AgentPresenceState::Done,
                _ => return Value::Null,
            };
            return json!({"state":state.as_str(),"since":item.updated_at});
        }
        let seen = item
            .session_id
            .as_deref()
            .filter(|_| self.can_reach(item))
            .and_then(|session| self.agent_presence.get(session));
        // An app knows only these states, and its work is not done while
        // background work continues or while we wait for a newly delivered
        // message to start within the expect_bot_worker deadline.
        let awaiting_start = (item.state == BotAssignmentState::Running)
            .then_some(item.waiting_since)
            .flatten()
            .filter(|since| {
                chrono::Utc::now()
                    .signed_duration_since(*since)
                    .to_std()
                    .is_ok_and(|waited| waited < super::bot_worker_tracking::ASK_AFTER)
            });
        match seen {
            Some(seen)
                if seen.state == AgentPresenceState::Done && item.background_until.is_some() =>
            {
                json!({"state":AgentPresenceState::Working.as_str(),"since":seen.state_started_at})
            }
            Some(seen) if seen.state == AgentPresenceState::Done => match awaiting_start {
                Some(since) => json!({"state":AgentPresenceState::Working.as_str(),"since":since}),
                None => json!({"state":seen.state.as_str(),"since":seen.state_started_at}),
            },
            Some(seen) => json!({"state":seen.state.as_str(),"since":seen.state_started_at}),
            None => match awaiting_start {
                Some(since) => json!({"state":AgentPresenceState::Working.as_str(),"since":since}),
                None => Value::Null,
            },
        }
    }
}

#[cfg(test)]
#[path = "room_page_tests.rs"]
mod room_page_tests;
