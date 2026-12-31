//! What a Bot sent to its workers, and how far each requirement is.
use super::room_requests::stored;
use super::ServerActor;
use crate::management_room_mcp::message_link;
use crate::management_work_mcp::WorkRequest;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    compact_with_fallback, slim_requirement_json, slim_sent_message_json, BotRequirement,
    RoomAuthor, RoomDelivery, RoomMessage, RoomTargetKind,
};
use chrono::Utc;
use serde_json::{json, Value};

const MAX_SHOWN_CHARS: usize = 500;
/// The newest matter most when there are more.
const MAX_REQUIREMENTS: usize = 100;

fn shown(text: &str) -> String {
    text.chars().take(MAX_SHOWN_CHARS).collect()
}

fn sent(message: &RoomMessage) -> Value {
    json!({"messageId":message.id,"link":message_link(&message.id),"assignmentId":message.target.as_ref().map(|target| &target.id),
        "worker":message.target.as_ref().map(|target| &target.name),
        "text":shown(&message.text),"deliveryStatus":message.delivery,
        "reason":message.problem,"createdAt":message.created_at})
}

pub(super) fn requirements(all: &[BotRequirement]) -> Vec<Value> {
    requirements_view(all, false)
}

pub(super) fn requirements_view(all: &[BotRequirement], include_full: bool) -> Vec<Value> {
    let from = all.len().saturating_sub(MAX_REQUIREMENTS);
    all[from..]
        .iter()
        .map(|entry| {
            let raw = json!({"requirementId":entry.id,"text":shown(&entry.text),"state":entry.state,
                "note":entry.note,"messageId":entry.message_id,"fromUser":entry.author == Some(RoomAuthor::User),"deliveryStatus":entry.delivery,
                "updatedAt":entry.updated_at});
            compact_with_fallback(raw, |v| slim_requirement_json(v, include_full))
        })
        .collect()
}

fn sent_preview(message: &RoomMessage, include_text: bool) -> Value {
    compact_with_fallback(sent(message), |v| {
        slim_sent_message_json(v, include_text, false)
    })
}

fn sent_receipt(message: &RoomMessage) -> Value {
    compact_with_fallback(sent(message), |v| slim_sent_message_json(v, false, true))
}

impl ServerActor {
    pub(super) async fn handle_bot_work_tool(
        &mut self,
        generation: &str,
        request: WorkRequest,
    ) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        match request {
            WorkRequest::ListSent {
                assignment_id,
                limit,
                include_text,
            } => {
                let bot = self.calling_bot(generation).await?;
                let all = store
                    .bot_sent_messages(&bot, assignment_id.as_deref(), limit)
                    .await;
                let items: Vec<_> = all
                    .map_err(stored)?
                    .iter()
                    .map(|message| sent_preview(message, include_text))
                    .collect();
                let mut result =
                    json!({"kind":"sentMessages","items":items,"completionConfirmed":false});
                if items.iter().any(|item| item["textTruncated"] == true) {
                    result["note"] =
                        json!("Previewed; includeText=true or alera.read_room_message.");
                }
                Ok(result)
            }
            WorkRequest::CancelSent { message_id } => {
                self.cancel_sent_message(generation, &message_id).await
            }
            WorkRequest::ReorderSent {
                assignment_id,
                message_ids,
            } => {
                let item = self.own_assignment(generation, &assignment_id).await?;
                let changed = store
                    .reorder_bot_messages(&item.bot_id, &assignment_id, &message_ids)
                    .await
                    .map_err(stored)?;
                self.look_at_rooms();
                let all = store
                    .bot_sent_messages(&item.bot_id, Some(&assignment_id), 50)
                    .await;
                let waiting: Vec<_> = all
                    .map_err(stored)?
                    .iter()
                    .filter(|message| message.delivery == Some(RoomDelivery::Queued))
                    .map(sent_receipt)
                    .collect();
                let mut result = json!({"kind":"sentMessagesReordered","changed":changed,
                    "assignmentId":assignment_id,"queued":waiting});
                if !changed {
                    result["reason"] = json!("One of these messages is not queued for this worker any more, so nothing changed.");
                }
                if waiting.iter().any(|item| item["textOmitted"] == true) {
                    result["note"] = json!("Text omitted; use alera.read_room_message.");
                }
                Ok(result)
            }
            WorkRequest::SetRequirement {
                assignment_id,
                requirement_id,
                state,
                note,
            } => {
                self.own_assignment(generation, &assignment_id).await?;
                if !store
                    .set_bot_requirement(
                        &assignment_id,
                        &requirement_id,
                        state,
                        note.as_deref(),
                        Utc::now(),
                    )
                    .await
                    .map_err(stored)?
                {
                    return Err(HostError::state("This assignment has no such requirement."));
                }
                let all = store
                    .bot_requirements(&assignment_id)
                    .await
                    .map_err(stored)?;
                Ok(
                    json!({"kind":"requirementUpdated","assignmentId":assignment_id,
                    "requirements":requirements(&all)}),
                )
            }
            WorkRequest::SearchRoom(lookup) => self.search_room_for_bot(generation, lookup).await,
            WorkRequest::ReadRoomMessage { message_id } => {
                self.read_room_message_for_bot(generation, &message_id)
                    .await
            }
            WorkRequest::HandToLead(request) => self.hand_to_lead(generation, request).await,
            WorkRequest::ReadHandedOver(request) => {
                self.read_handed_over_chat(generation, request).await
            }
            WorkRequest::RenameWork {
                assignment_id,
                title,
            } => self.rename_work(generation, &assignment_id, &title).await,
            WorkRequest::ListBots => self.list_bots(generation).await,
            WorkRequest::AssignBot(work) => self.assign_bot(generation, work).await,
            WorkRequest::ProposeBotCreation(draft) => {
                self.propose_bot_creation(generation, draft).await
            }
            WorkRequest::CreateMergeBatch { title, project_id } => {
                self.create_merge_batch(generation, title, project_id).await
            }
            WorkRequest::ListMergeBatches => self.list_merge_batches(generation).await,
            WorkRequest::AddMergeBatchBranch {
                batch_id,
                branch,
                workspace_id,
                assignment_id,
                required_checks,
            } => {
                self.add_merge_batch_branch(
                    generation,
                    batch_id,
                    branch,
                    workspace_id,
                    assignment_id,
                    required_checks,
                )
                .await
            }
            WorkRequest::RecordMergeCheck {
                batch_id,
                branch,
                check,
                passed,
                actor,
                commit_id,
                note,
            } => {
                self.record_merge_batch_check(
                    generation,
                    super::bot_merge_batches::MergeBatchCheckInput {
                        batch_id,
                        branch,
                        check,
                        passed,
                        actor,
                        commit_id,
                        note,
                    },
                )
                .await
            }
            WorkRequest::GetMergeBatch { batch_id, details } => {
                self.get_merge_batch(generation, batch_id, details).await
            }
            WorkRequest::MergeBatchBranch {
                batch_id,
                branch,
                integration_branch,
            } => {
                self.merge_batch_branch(generation, batch_id, branch, integration_branch)
                    .await
            }
            WorkRequest::Lead(lead_request) => {
                use crate::management_lead_tools_mcp::LeadToolRequest;
                match lead_request {
                    LeadToolRequest::ListSchedules => self.mcp_list_schedules(generation).await,
                    LeadToolRequest::SetSchedule(spec) => {
                        self.mcp_set_schedule(generation, spec).await
                    }
                    LeadToolRequest::DeleteSchedule { id } => {
                        self.mcp_delete_schedule(generation, &id).await
                    }
                    LeadToolRequest::ListTodos => self.mcp_list_todos(generation).await,
                    LeadToolRequest::UpsertTodo(patch) => {
                        self.mcp_upsert_todo(generation, patch).await
                    }
                    LeadToolRequest::DeleteTodo { id } => {
                        self.mcp_delete_todo(generation, &id).await
                    }
                }
            }
            WorkRequest::SetAgentModel {
                assignment_id,
                model,
                effort,
            } => {
                self.set_agent_model(generation, &assignment_id, model, effort)
                    .await
            }
            WorkRequest::ReadTerminalScreen {
                workspace_id,
                tab_id,
                handle,
            } => {
                self.read_terminal_screen_for_lead(generation, &workspace_id, &tab_id, &handle)
                    .await
            }
            WorkRequest::SendAgentKeys {
                workspace_id,
                tab_id,
                handle,
                screen_id,
                keys,
                reason,
            } => {
                self.send_agent_keys_for_lead(
                    generation,
                    &workspace_id,
                    &tab_id,
                    &handle,
                    &screen_id,
                    &keys,
                    &reason,
                )
                .await
            }
            WorkRequest::CheckAssignment { .. }
            | WorkRequest::Changes { .. }
            | WorkRequest::CloseAgent { .. }
            | WorkRequest::AgentModels { .. }
            | WorkRequest::GetAgentModel { .. }
            | WorkRequest::BranchFavorites(_)
            | WorkRequest::Health => Err(HostError::state(
                "This tool requires a deferred request with an explicit request ID.",
            )),
        }
    }

    /// Never tells a Bot about a message of someone else.
    async fn own_sent_message(
        &self,
        generation: &str,
        id: &str,
    ) -> HostResult<Option<RoomMessage>> {
        let bot = self.calling_bot(generation).await?;
        let message = self.runtime_store.room_message(id).await.map_err(stored)?;
        Ok(message.filter(|message| {
            let target = message.target.as_ref();
            message.author == RoomAuthor::Bot
                && message.author_id.as_ref() == Some(&bot)
                && target.is_some_and(|target| target.kind == RoomTargetKind::Assignment)
        }))
    }

    /// Lets `alera.get_agent_message_status` know these messages too. None
    /// when it has to be one of the other kind.
    pub(super) async fn sent_message_status(&self, generation: &str, id: &str) -> Option<Value> {
        let message = self.own_sent_message(generation, id).await.ok()??;
        let mut status = sent_receipt(&message);
        status["kind"] = json!("agentMessageStatus");
        status["completionConfirmed"] = json!(false);
        Some(status)
    }

    async fn cancel_sent_message(&self, generation: &str, id: &str) -> HostResult<Value> {
        let store = &self.runtime_store;
        let missing = || HostError::state("This Bot sent no such message.");
        let message = self
            .own_sent_message(generation, id)
            .await?
            .ok_or_else(missing)?;
        let cancelled = store
            .move_room_message(id, RoomDelivery::Queued, RoomDelivery::Cancelled, None)
            .await
            .map_err(stored)?;
        if cancelled {
            self.notice_room(message.project_id.as_deref());
            self.look_at_rooms();
        }
        let now = store
            .room_message(id)
            .await
            .map_err(stored)?
            .ok_or_else(missing)?;
        let mut result = sent_receipt(&now);
        result["kind"] = json!("sentMessageCancelled");
        result["cancelled"] = json!(now.delivery == Some(RoomDelivery::Cancelled));
        if !cancelled {
            result["note"] =
                json!("Only a queued message can be taken back. This one was not changed.");
        }
        Ok(result)
    }
}
