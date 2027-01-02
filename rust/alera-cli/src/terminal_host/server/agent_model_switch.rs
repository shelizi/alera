//! Live reading and switching of model and thinking level for an assignment's
//! ACP Bot conversation or Terminal Agent.
//!
//! Pending switches live on `RoomCourier` so turns are never interrupted; they
//! apply once the target is idle/ready, read back confirmation when possible,
//! and post a Bot-authored status note in the group chat.
use super::agent_context_copilot;
use super::agent_model_switch_plan::{
    acp_effort_option, acp_model_option, acp_options_view, allowed_terminal_efforts, display_name,
    format_option_values, format_switch_notice, parse_transcript_model, terminal_switch_commands,
    terminal_switch_support, validate_terminal_effort, validate_terminal_model_id,
};
use super::bot_chat_delivery::waits_for_user;
use super::client_delivery::LocalClientRole;
use super::dispatch_profiles::dispatch_profile;
use super::room_delivery::ROOM_GENERATION;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::agent_history_sync::search_roots;
use crate::agent_session_history_scan::{
    discover_exact_native_history, HistoryScanPolicy, RegisteredHistoryWorkspace,
};
use crate::management_agent::{known_options, ManagementSearchLease};
use crate::management_bot_instructions::conversation_folder;
use crate::management_work_mcp::SET_MODEL;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::orchestration::agent_prompt_injection::{
    build_agent_prompt_paste_bytes, AGENT_PROMPT_SUBMIT,
};
use crate::terminal_host::orchestration::message_delivery::DEFERRED_ENTER_DELAY_MS;
use crate::terminal_host::session::{PtyWriteCompletion, NOT_TYPED};
use alera_core::agent_descriptor::canonical_agent_id;
use alera_core::management_acp::management_config_allows;
use alera_core::runtime::{BotAssignment, RuntimeStore, WorkspaceStatus};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Prefix placed on `PtyWriteCompletion::ManagementAgentMessage` action IDs.
pub(super) const MODEL_SWITCH: &str = "model-switch:";
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);
const TRANSCRIPT_TAIL_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
enum SwitchStage {
    Queued,
    Writing,
    Confirming,
}

#[derive(Debug, Clone)]
enum SwitchTarget {
    AcpBot {
        chat_id: String,
        /// Remaining `(config_id, value)` pairs waiting to be sent in order.
        queue: Vec<(String, String)>,
        sent: Vec<(String, String)>,
    },
    Terminal {
        session_id: String,
        session_instance: u64,
        agent_type: String,
        commands: Vec<String>,
        next_index: usize,
        native_id: Option<String>,
    },
}

#[derive(Debug, Clone)]
struct PendingSwitch {
    assignment_id: String,
    title: String,
    bot_id: String,
    bot_name: String,
    project_id: Option<String>,
    workspace_id: Option<String>,
    requested_model: Option<String>,
    requested_effort: Option<String>,
    stage: SwitchStage,
    requested_at: DateTime<Utc>,
    confirm_deadline: Option<Instant>,
    target: SwitchTarget,
}

#[derive(Debug, Clone)]
struct LastSwitchOutcome {
    model: Option<String>,
    effort: Option<String>,
    status: &'static str,
}

#[derive(Default)]
pub(super) struct PendingModelSwitches {
    pending: HashMap<String, PendingSwitch>,
    last_outcomes: HashMap<String, LastSwitchOutcome>,
}

impl PendingModelSwitches {
    pub(super) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    fn pending_view(&self, assignment_id: &str) -> Value {
        let Some(entry) = self.pending.get(assignment_id) else {
            return Value::Null;
        };
        let status = match entry.stage {
            SwitchStage::Queued => "queued",
            SwitchStage::Writing => "applying",
            SwitchStage::Confirming => "confirming",
        };
        json!({
            "model": entry.requested_model,
            "effort": entry.requested_effort,
            "status": status,
            "requestedAt": entry.requested_at,
        })
    }

    fn last_outcome(&self, assignment_id: &str) -> Option<&LastSwitchOutcome> {
        self.last_outcomes.get(assignment_id)
    }
}

#[cfg(test)]
thread_local! {
    static TRANSCRIPT_MODEL_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn reset_transcript_model_read_count() {
    TRANSCRIPT_MODEL_READS.with(|count| count.set(0));
}

#[cfg(test)]
pub(super) fn transcript_model_read_count() -> usize {
    TRANSCRIPT_MODEL_READS.with(std::cell::Cell::get)
}
pub(super) async fn read_terminal_transcript_model(
    store: &RuntimeStore,
    agent_type: &str,
    workspace_id: &str,
    native_id: &str,
) -> (Option<String>, Option<String>) {
    #[cfg(test)]
    TRANSCRIPT_MODEL_READS.with(|count| count.set(count.get().saturating_add(1)));
    if agent_type == "copilot" {
        return (agent_context_copilot::read_model(native_id).await, None);
    }
    if !matches!(agent_type, "claude" | "codex")
        || Uuid::parse_str(native_id)
            .ok()
            .map(|u| u.to_string())
            .as_deref()
            != Some(native_id)
    {
        return (None, None);
    }
    let Ok(Some(workspace)) = store.find_workspace(workspace_id).await else {
        return (None, None);
    };
    if workspace.status != WorkspaceStatus::Active
        || workspace.instance_id.is_empty()
        || workspace.project_id.is_empty()
    {
        return (None, None);
    }
    let Ok(settings) = store.agent_quota_settings().await else {
        return (None, None);
    };
    let roots = search_roots(&settings).await;
    let matching: Vec<_> = roots
        .into_iter()
        .filter(|root| root.provider == agent_type)
        .collect();
    if matching.is_empty() {
        return (None, None);
    }
    let known = RegisteredHistoryWorkspace {
        runtime_instance_id: workspace.instance_id,
        project_id: workspace.project_id,
        workspace_id: workspace.id,
        path: PathBuf::from(workspace.path),
    };
    let agent = agent_type.to_owned();
    let native = native_id.to_owned();
    tokio::task::spawn_blocking(move || {
        let proof = discover_exact_native_history(
            &matching,
            std::slice::from_ref(&known),
            HistoryScanPolicy {
                index_user_text: false,
                max_files: 64,
            },
            &native,
        );
        let Some(source) = proof.source_proofs.iter().find(|s| {
            s.provider == agent
                && s.workspace_id == known.workspace_id
                && s.native_session_id == native
        }) else {
            return (None, None);
        };
        let Ok(mut file) = File::open(&source.canonical_file) else {
            return (None, None);
        };
        let Ok(meta) = file.metadata() else {
            return (None, None);
        };
        let start = meta.len().saturating_sub(TRANSCRIPT_TAIL_BYTES);
        if file.seek(SeekFrom::Start(start)).is_err() {
            return (None, None);
        }
        let mut bytes = Vec::new();
        if file
            .take(TRANSCRIPT_TAIL_BYTES)
            .read_to_end(&mut bytes)
            .is_err()
        {
            return (None, None);
        }
        parse_transcript_model(&agent, &native, &bytes, start > 0)
    })
    .await
    .unwrap_or((None, None))
}

impl ServerActor {
    async fn resolve_assignment_agent_type(&self, item: &BotAssignment) -> String {
        if let Some(session_id) = item.session_id.as_deref() {
            if let Some(live) = self.sessions.get(session_id) {
                if let Some(detected) = live.agent_identity.detected {
                    return canonical_agent_id(detected).unwrap_or(detected).to_owned();
                }
                if let Some(declared) = live.agent_identity.declared.as_deref() {
                    return canonical_agent_id(declared).unwrap_or(declared).to_owned();
                }
            }
            if let Some(presence) = self.agent_presence.get(session_id) {
                let agent = presence.agent_type.as_str();
                return canonical_agent_id(agent).unwrap_or(agent).to_owned();
            }
        }
        if !item.agent_type.trim().is_empty() {
            let agent = item.agent_type.as_str();
            return canonical_agent_id(agent).unwrap_or(agent).to_owned();
        }
        if let Ok(Some(profile)) = dispatch_profile(&self.runtime_store, &item.profile_id).await {
            let agent = profile.agent_type.as_str();
            return canonical_agent_id(agent).unwrap_or(agent).to_owned();
        }
        item.agent_type.clone()
    }

    pub(super) async fn bot_display_name(&self, bot_id: &str) -> String {
        self.bots()
            .await
            .ok()
            .and_then(|all| all.bot(bot_id).map(|b| b.name.clone()))
            .unwrap_or_else(|| "Bot".into())
    }

    async fn post_switch_notice(
        &self,
        bot_id: &str,
        bot_name: &str,
        project_id: Option<&str>,
        workspace_id: Option<&str>,
        assignment_id: &str,
        text: String,
    ) {
        if let Err(error) = self
            .runtime_store
            .post_room_assignment_note(
                bot_id,
                bot_name,
                project_id,
                workspace_id,
                assignment_id,
                &text,
                Utc::now(),
            )
            .await
        {
            tracing::warn!("model switch notice was not posted: {error}");
            return;
        }
        self.notice_room(project_id);
    }

    fn acp_ready_for_config(&self, chat_id: &str) -> bool {
        let Some(live) = self.management_agent.named_status(chat_id) else {
            return false;
        };
        live["phase"] == "ready" && live["configChangePending"] == false && !waits_for_user(&live)
    }

    fn terminal_ready_for_switch(&self, item: &BotAssignment, session_id: &str) -> bool {
        let Some(live) = self.sessions.get(session_id) else {
            return false;
        };
        if !live.running() || Some(live.instance_id()) != item.session_instance {
            return false;
        }
        if self.may_be_a_plain_shell(session_id)
            || self.phone_is_writing(session_id)
            || self.is_being_typed_into(session_id)
            || !live.moved_workspace_fence.is_empty()
            || live.portable_prepare.is_some()
        {
            return false;
        }
        let Some(presence) = self.agent_presence.get(session_id) else {
            return false;
        };
        presence.state == AgentPresenceState::Done
            && !self.agent_presence.asks_the_user(session_id)
            && presence.interrupted != Some(true)
    }

    fn queue_terminal_switch_command(
        &mut self,
        assignment_id: &str,
        session_id: &str,
        session_instance: u64,
        command: &str,
    ) -> Result<(), &'static str> {
        let Some(permit) = self.agent_presence.management_input_permit(session_id) else {
            return Err("Agent state changed before command was queued.");
        };
        let Some(session) = self.sessions.get_mut(session_id) else {
            permit.revoke();
            return Err("Agent Terminal is closed.");
        };
        if !session.running() || session.instance_id() != session_instance {
            permit.revoke();
            return Err("Agent Terminal restarted.");
        }
        let bytes = build_agent_prompt_paste_bytes(command);
        let result = session.queue_write_deferred(
            PtyWriteCompletion::ManagementAgentMessage {
                generation: ROOM_GENERATION.to_owned(),
                action_id: format!("{MODEL_SWITCH}{assignment_id}"),
                session_instance_id: session_instance,
                permit: permit.clone(),
            },
            &bytes,
            Duration::from_millis(DEFERRED_ENTER_DELAY_MS),
            AGENT_PROMPT_SUBMIT,
        );
        if result.is_err() {
            permit.revoke();
            self.agent_presence.revoke_management_input(session_id);
            return Err("PTY input queue rejected the model switch command.");
        }
        Ok(())
    }

    /// Deferred lookup for `alera.get_agent_model`.
    pub(super) async fn start_agent_model_lookup(
        &self,
        client_id: u64,
        request_id: i64,
        generation: &str,
        lease: ManagementSearchLease,
        assignment_id: &str,
    ) -> HostResult<()> {
        let item = self.own_assignment(generation, assignment_id).await?;
        let pending = self.rooms.model_switches.pending_view(&item.id);
        let last_outcome = self.rooms.model_switches.last_outcome(&item.id).cloned();
        if let Some(worker_bot_id) = item.worker_bot_id.as_deref() {
            let Some((chat_id, _, provider)) = self.lead_chat(worker_bot_id).await? else {
                return Err(HostError::state("The assigned Bot has no active chat."));
            };
            let live = self.management_agent.named_status(&chat_id);
            let live_opts: Vec<_> = live
                .as_ref()
                .and_then(|s| serde_json::from_value(s["configOptions"].clone()).ok())
                .unwrap_or_default();
            let (options, source) = if !live_opts.is_empty() {
                (live_opts, "acpLive")
            } else {
                let stored = self.lead_choices(&chat_id, provider, true).await;
                (stored, "acpKnown")
            };
            let model_opt = acp_model_option(&options);
            let effort_opt = acp_effort_option(&options);
            let payload = json!({
                "kind": "agentModel",
                "assignmentId": item.id,
                "title": item.title,
                "state": item.state,
                "targetKind": "acpBot",
                "agentType": provider,
                "current": {
                    "model": model_opt.map(|o| o.current_value.as_str()),
                    "effort": effort_opt.map(|o| o.current_value.as_str()),
                    "source": source,
                },
                "supported": {
                    "model": model_opt.is_some(),
                    "effort": effort_opt.is_some(),
                    "method": "acpSetConfigOption",
                    "readsBack": true,
                },
                "available": acp_options_view(&options),
                "pendingChange": pending,
            });
            return self.deferred_request_scheduler().schedule_typed(
                client_id,
                request_id,
                "managementMcp.lookup",
                async move { Ok(payload) },
                move |client_id, request_id, result| ServerCommand::ManagementLookupFinished {
                    client_id,
                    request_id,
                    lease,
                    result,
                },
            );
        }
        let agent_type = self.resolve_assignment_agent_type(&item).await;
        let support = terminal_switch_support(&agent_type);
        let native_id = self
            .runtime_store
            .assignment_native_conversation(&item.id)
            .await
            .ok()
            .flatten();
        let store = self.runtime_store.clone();
        let models = self.rooms.models.clone();
        let runtime = self.runtime_dir.clone();
        let workspace_id = item.workspace_id.clone();
        let look = async move {
            let offered = if support.model {
                models.find(&store, runtime, &agent_type).await
            } else {
                Default::default()
            };
            let (tx_model, tx_effort) = match native_id.as_deref() {
                Some(native) => {
                    read_terminal_transcript_model(&store, &agent_type, &workspace_id, native).await
                }
                None => (None, None),
            };
            let (cur_model, cur_effort, source) = if tx_model.is_some() || tx_effort.is_some() {
                (tx_model, tx_effort, "transcript")
            } else if let Some(last) = last_outcome {
                (last.model.clone(), last.effort.clone(), last.status)
            } else {
                (None, None, "unknown")
            };
            let mut available = offered.view();
            available["efforts"] = json!(allowed_terminal_efforts(&agent_type));
            Ok(json!({
                "kind": "agentModel",
                "assignmentId": item.id,
                "title": item.title,
                "state": item.state,
                "targetKind": "terminal",
                "agentType": agent_type,
                "current": {
                    "model": cur_model,
                    "effort": cur_effort,
                    "source": source,
                },
                "supported": support,
                "available": available,
                "pendingChange": pending,
            }))
        };
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            "managementMcp.lookup",
            look,
            move |client_id, request_id, result| ServerCommand::ManagementLookupFinished {
                client_id,
                request_id,
                lease,
                result,
            },
        )
    }

    /// Warms `AgentModels` off-actor before `alera.set_agent_model` validates a
    /// Terminal model choice for CLIs that support discovery.
    pub(super) async fn hold_model_switch(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        if request_type != "managementMcp.call" || payload["tool"] != SET_MODEL {
            return Ok(false);
        }
        let cli = self.clients.get(&client_id).is_some_and(|client| {
            client.kind == ClientKind::Local && client.local_role == LocalClientRole::Cli
        });
        let (Some(generation), Some(token)) = (
            payload["generation"].as_str(),
            payload["capability"].as_str(),
        ) else {
            return Ok(false);
        };
        if !cli || !self.management_agent.authorize_mcp(generation, token, true) {
            return Ok(false);
        }
        self.require_auth(client_id)?;
        let args = &payload["arguments"];
        let (Some(assignment_id), Some(_)) =
            (args["assignmentId"].as_str(), args["model"].as_str())
        else {
            return Ok(false);
        };
        let Ok(item) = self.own_assignment(generation, assignment_id).await else {
            return Ok(false);
        };
        if item.is_of_a_bot() {
            return Ok(false);
        }
        let agent = self.resolve_assignment_agent_type(&item).await;
        if agent != "pi" || self.rooms.models.fresh(&agent).is_some() {
            return Ok(false);
        }
        let (models, store) = (self.rooms.models.clone(), self.runtime_store.clone());
        let runtime = self.runtime_dir.clone();
        let (request_type, payload) = (request_type.to_owned(), payload.clone());
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            "managementAgent.switchModels",
            async move {
                models.find(&store, runtime, &agent).await;
                Ok(())
            },
            move |client_id, request_id, _: HostResult<()>| {
                // Reuse HeldWorkerStart to re-enter handle_management_mcp_request.
                ServerCommand::HeldWorkerStart(super::worker_choices::HeldStart::new(
                    client_id,
                    request_id,
                    request_type,
                    payload,
                ))
            },
        )?;
        Ok(true)
    }

    pub(super) async fn set_agent_model(
        &mut self,
        generation: &str,
        assignment_id: &str,
        model: Option<String>,
        effort: Option<String>,
    ) -> HostResult<Value> {
        let item = self.own_assignment(generation, assignment_id).await?;
        let bot_name = self.bot_display_name(&item.bot_id).await;
        if let Some(worker_bot_id) = item.worker_bot_id.clone() {
            return self
                .set_acp_bot_model(&item, &bot_name, &worker_bot_id, model, effort)
                .await;
        }
        self.set_terminal_agent_model(&item, &bot_name, model, effort)
            .await
    }

    async fn set_acp_bot_model(
        &mut self,
        item: &BotAssignment,
        bot_name: &str,
        worker_bot_id: &str,
        model: Option<String>,
        effort: Option<String>,
    ) -> HostResult<Value> {
        let Some((chat_id, _, provider)) = self.lead_chat(worker_bot_id).await? else {
            return Err(HostError::state("The assigned Bot has no active chat."));
        };
        let options = self.lead_choices(&chat_id, provider, true).await;
        let mut requested_pairs: Vec<(String, String)> = Vec::new();
        if let Some(ref model_val) = model {
            let Some(opt) = acp_model_option(&options) else {
                return Err(HostError::format(
                    "This Agent does not expose a selectable model option.",
                ));
            };
            if !management_config_allows(&options, &opt.id, model_val) {
                return Err(HostError::format(format!(
                    "Model {model_val} is not offered. Available: {}.",
                    format_option_values(opt)
                )));
            }
            requested_pairs.push((opt.id.clone(), model_val.clone()));
        }
        if let Some(ref effort_val) = effort {
            let Some(opt) = acp_effort_option(&options) else {
                return Err(HostError::format(
                    "This Agent does not expose a selectable thinking level option.",
                ));
            };
            if !management_config_allows(&options, &opt.id, effort_val) {
                return Err(HostError::format(format!(
                    "Thinking level {effort_val} is not offered. Available: {}.",
                    format_option_values(opt)
                )));
            }
            requested_pairs.push((opt.id.clone(), effort_val.clone()));
        }
        if !self.management_agent.named_is_active(&chat_id) {
            let folder = conversation_folder(&self.runtime_dir, &chat_id);
            let chat = chat_id.clone();
            let pairs = requested_pairs.clone();
            tokio::task::spawn_blocking(move || {
                for (id, value) in pairs {
                    known_options::choose(&folder, &chat, &id, &value)?;
                }
                Ok::<(), std::io::Error>(())
            })
            .await
            .map_err(|_| HostError::state("Failed to save choice."))?
            .map_err(|_| HostError::state("Failed to save choice."))?;
            let notice = format_switch_notice(
                &item.title,
                model.as_deref(),
                effort.as_deref(),
                "saved for next start",
            );
            self.post_switch_notice(
                &item.bot_id,
                bot_name,
                (!item.project_id.is_empty()).then_some(item.project_id.as_str()),
                Some(&item.workspace_id),
                &item.id,
                notice,
            )
            .await;
            return Ok(json!({
                "kind": "agentModelChange",
                "assignmentId": item.id,
                "targetKind": "acpBot",
                "agentType": provider,
                "status": "savedForNextStart",
                "appliesWhen": "nextStart",
                "confirmed": true,
                "model": model,
                "effort": effort,
            }));
        }
        let mut entry = PendingSwitch {
            assignment_id: item.id.clone(),
            title: item.title.clone(),
            bot_id: item.bot_id.clone(),
            bot_name: bot_name.to_owned(),
            project_id: (!item.project_id.is_empty()).then(|| item.project_id.clone()),
            workspace_id: Some(item.workspace_id.clone()),
            requested_model: model.clone(),
            requested_effort: effort.clone(),
            stage: SwitchStage::Queued,
            requested_at: Utc::now(),
            confirm_deadline: None,
            target: SwitchTarget::AcpBot {
                chat_id: chat_id.clone(),
                queue: requested_pairs,
                sent: Vec::new(),
            },
        };
        let (status, applies_when, note) = if self.acp_ready_for_config(&chat_id) {
            if let Err(err) = self.send_next_acp_option(&mut entry) {
                return Err(HostError::state(err));
            }
            (
                "applying",
                "now",
                "Applying via ACP set_config_option; reading back to confirm.",
            )
        } else {
            (
                "queued",
                "afterCurrentTurn",
                "The Agent is busy. Not interrupted; applies after the current turn ends.",
            )
        };
        self.rooms
            .model_switches
            .pending
            .insert(item.id.clone(), entry);
        self.look_at_rooms();
        Ok(json!({
            "kind": "agentModelChange",
            "assignmentId": item.id,
            "targetKind": "acpBot",
            "agentType": provider,
            "status": status,
            "appliesWhen": applies_when,
            "confirmed": false,
            "model": model,
            "effort": effort,
            "note": note,
        }))
    }

    async fn set_terminal_agent_model(
        &mut self,
        item: &BotAssignment,
        bot_name: &str,
        model: Option<String>,
        effort: Option<String>,
    ) -> HostResult<Value> {
        let agent_type = self.resolve_assignment_agent_type(item).await;
        let support = terminal_switch_support(&agent_type);
        let name = display_name(&agent_type);
        if model.is_some() && !support.model {
            return Err(HostError::format(support.reason.unwrap_or(
                "Switching model in a running Terminal is not supported; restart to switch.",
            )));
        }
        if effort.is_some() && !support.effort {
            return Err(HostError::format(format!(
                "{name} does not support switching thinking level in a running Terminal; restart to switch."
            )));
        }
        let mut warning: Option<String> = None;
        if let Some(ref model_id) = model {
            validate_terminal_model_id(&agent_type, model_id).map_err(HostError::format)?;
            let offered = self.rooms.models.last(&agent_type).unwrap_or_default();
            if offered.complete {
                warning = offered
                    .check(&agent_type, name, model_id, effort.as_deref())
                    .map_err(HostError::format)?;
            } else if agent_type == "copilot" {
                warning = Some(
                    "Copilot CLI does not list models non-interactively; sending /model and attempting events.jsonl read-back.".into(),
                );
            } else {
                let problem = offered
                    .problem
                    .as_deref()
                    .unwrap_or("its model list could not be read");
                return Err(HostError::state(format!(
                    "Cannot verify model {model_id} for {name}: {problem}."
                )));
            }
        }
        if let Some(ref effort_val) = effort {
            validate_terminal_effort(&agent_type, effort_val).map_err(HostError::format)?;
        }
        let Some(session_id) = item.session_id.clone() else {
            return Err(HostError::state(
                "This assignment has no running Terminal; restart to switch models.",
            ));
        };
        let Some(session_instance) = self
            .sessions
            .get(&session_id)
            .filter(|s| s.running() && Some(s.instance_id()) == item.session_instance)
            .map(|s| s.instance_id())
        else {
            return Err(HostError::state(
                "The Terminal for this assignment is not running; reopen or restart to switch models.",
            ));
        };
        let commands = terminal_switch_commands(&agent_type, model.as_deref(), effort.as_deref());
        let native_id = self
            .runtime_store
            .assignment_native_conversation(&item.id)
            .await
            .ok()
            .flatten();
        let mut entry = PendingSwitch {
            assignment_id: item.id.clone(),
            title: item.title.clone(),
            bot_id: item.bot_id.clone(),
            bot_name: bot_name.to_owned(),
            project_id: (!item.project_id.is_empty()).then(|| item.project_id.clone()),
            workspace_id: Some(item.workspace_id.clone()),
            requested_model: model.clone(),
            requested_effort: effort.clone(),
            stage: SwitchStage::Queued,
            requested_at: Utc::now(),
            confirm_deadline: None,
            target: SwitchTarget::Terminal {
                session_id: session_id.clone(),
                session_instance,
                agent_type: agent_type.clone(),
                commands: commands.clone(),
                next_index: 0,
                native_id,
            },
        };
        let (status, applies_when, note) = if self.terminal_ready_for_switch(item, &session_id) {
            let cmd = commands[0].clone();
            self.queue_terminal_switch_command(&item.id, &session_id, session_instance, &cmd)
                .map_err(HostError::state)?;
            entry.stage = SwitchStage::Writing;
            (
                "applying",
                "now",
                warning.unwrap_or_else(|| {
                    if support.reads_back {
                        "Sending command now; will read back events.jsonl to confirm.".into()
                    } else {
                        "Sending command now; this CLI has no verified read-back, so result will be marked unconfirmed.".into()
                    }
                }),
            )
        } else {
            (
                "queued",
                "afterCurrentTurn",
                warning.unwrap_or_else(|| {
                    "The Agent is busy or not ready. Not interrupted; applies after the current turn ends.".into()
                }),
            )
        };
        self.rooms
            .model_switches
            .pending
            .insert(item.id.clone(), entry);
        self.look_at_rooms();
        Ok(json!({
            "kind": "agentModelChange",
            "assignmentId": item.id,
            "targetKind": "terminal",
            "agentType": agent_type,
            "status": status,
            "appliesWhen": applies_when,
            "confirmed": false,
            "readsBack": support.reads_back,
            "model": model,
            "effort": effort,
            "note": note,
        }))
    }

    fn send_next_acp_option(&mut self, entry: &mut PendingSwitch) -> Result<(), &'static str> {
        let SwitchTarget::AcpBot {
            chat_id,
            queue,
            sent,
        } = &mut entry.target
        else {
            return Err("Invalid switch target.");
        };
        let (config_id, value) = queue.remove(0);
        let Some(live) = self.management_agent.named_status(chat_id) else {
            return Err("ACP Agent stopped before model switch could be applied.");
        };
        let Some(generation) = live["generation"].as_str() else {
            return Err("ACP Agent generation unavailable.");
        };
        self.management_agent
            .set_config_option(generation, &config_id, &value)
            .map_err(|_| "ACP Agent refused or is busy for set_config_option.")?;
        sent.push((config_id, value));
        entry.stage = SwitchStage::Confirming;
        Ok(())
    }

    pub(super) async fn finish_model_switch_write(
        &mut self,
        assignment_id: &str,
        error: Option<&str>,
    ) {
        let Some(mut entry) = self.rooms.model_switches.pending.remove(assignment_id) else {
            return;
        };
        if let Some(err) = error {
            if err.contains(NOT_TYPED) {
                entry.stage = SwitchStage::Queued;
                self.rooms
                    .model_switches
                    .pending
                    .insert(assignment_id.to_owned(), entry);
                return;
            }
            let notice = format_switch_notice(
                &entry.title,
                entry.requested_model.as_deref(),
                entry.requested_effort.as_deref(),
                &format!("failed: {err}"),
            );
            self.post_switch_notice(
                &entry.bot_id,
                &entry.bot_name,
                entry.project_id.as_deref(),
                entry.workspace_id.as_deref(),
                &entry.assignment_id,
                notice,
            )
            .await;
            return;
        }
        let SwitchTarget::Terminal {
            agent_type,
            commands,
            next_index,
            native_id,
            ..
        } = &mut entry.target
        else {
            return;
        };
        *next_index += 1;
        if *next_index < commands.len() {
            entry.stage = SwitchStage::Queued;
            self.rooms
                .model_switches
                .pending
                .insert(assignment_id.to_owned(), entry);
            return;
        }
        let support = terminal_switch_support(agent_type);
        if support.reads_back && native_id.is_some() && entry.requested_model.is_some() {
            entry.stage = SwitchStage::Confirming;
            entry.confirm_deadline = Some(Instant::now() + CONFIRM_TIMEOUT);
            self.rooms
                .model_switches
                .pending
                .insert(assignment_id.to_owned(), entry);
            return;
        }
        self.settle_switch_outcome(entry, "sent, unconfirmed", "sentUnconfirmed")
            .await;
    }

    async fn settle_switch_outcome(
        &mut self,
        entry: PendingSwitch,
        label: &str,
        status: &'static str,
    ) {
        if let Some(model) = entry.requested_model.as_deref() {
            match self
                .runtime_store
                .bot_assignment(&entry.assignment_id)
                .await
            {
                Ok(Some(item)) => {
                    if let Some(tab_id) = item.tab_id.as_deref() {
                        if let Err(error) = self.remember_agent_model(tab_id, model).await {
                            tracing::warn!("the switched model was not cached: {error}");
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => tracing::warn!("the switched model was not cached: {error}"),
            }
        }
        if let Some(effort) = entry.requested_effort.as_deref() {
            let item = self.runtime_store.bot_assignment(&entry.assignment_id);
            if let Some(tab_id) = item.await.ok().flatten().and_then(|item| item.tab_id) {
                if let Err(error) = self.remember_agent_effort(&tab_id, effort).await {
                    tracing::warn!("the switched thinking level was not kept: {error}");
                }
            }
        }
        self.rooms.model_switches.last_outcomes.insert(
            entry.assignment_id.clone(),
            LastSwitchOutcome {
                model: entry.requested_model.clone(),
                effort: entry.requested_effort.clone(),
                status,
            },
        );
        let notice = format_switch_notice(
            &entry.title,
            entry.requested_model.as_deref(),
            entry.requested_effort.as_deref(),
            label,
        );
        self.post_switch_notice(
            &entry.bot_id,
            &entry.bot_name,
            entry.project_id.as_deref(),
            entry.workspace_id.as_deref(),
            &entry.assignment_id,
            notice,
        )
        .await;
    }

    pub(super) async fn tick_model_switches(&mut self) {
        let ids: Vec<String> = self.rooms.model_switches.pending.keys().cloned().collect();
        for id in ids {
            let Some(mut entry) = self.rooms.model_switches.pending.remove(&id) else {
                continue;
            };
            let keep = match &entry.target {
                SwitchTarget::AcpBot { .. } => self.step_acp_switch(&mut entry).await,
                SwitchTarget::Terminal { .. } => self.step_terminal_switch(&mut entry).await,
            };
            if keep {
                self.rooms.model_switches.pending.insert(id, entry);
            }
        }
    }

    async fn step_acp_switch(&mut self, entry: &mut PendingSwitch) -> bool {
        let chat_id = match &entry.target {
            SwitchTarget::AcpBot { chat_id, .. } => chat_id.clone(),
            _ => return false,
        };
        if !self.management_agent.named_is_active(&chat_id) {
            let notice = format_switch_notice(
                &entry.title,
                entry.requested_model.as_deref(),
                entry.requested_effort.as_deref(),
                "failed: ACP Agent stopped before switch completed",
            );
            self.post_switch_notice(
                &entry.bot_id,
                &entry.bot_name,
                entry.project_id.as_deref(),
                entry.workspace_id.as_deref(),
                &entry.assignment_id,
                notice,
            )
            .await;
            return false;
        }
        match entry.stage {
            SwitchStage::Queued => {
                if !self.acp_ready_for_config(&chat_id) {
                    return true;
                }
                match self.send_next_acp_option(entry) {
                    Ok(()) => true,
                    Err(err) => {
                        let notice = format_switch_notice(
                            &entry.title,
                            entry.requested_model.as_deref(),
                            entry.requested_effort.as_deref(),
                            &format!("failed: {err}"),
                        );
                        self.post_switch_notice(
                            &entry.bot_id,
                            &entry.bot_name,
                            entry.project_id.as_deref(),
                            entry.workspace_id.as_deref(),
                            &entry.assignment_id,
                            notice,
                        )
                        .await;
                        false
                    }
                }
            }
            SwitchStage::Confirming => {
                let Some(live) = self.management_agent.named_status(&chat_id) else {
                    return false;
                };
                if live["configChangePending"] == true {
                    return true;
                }
                if let Some(err) = live["configChangeError"].as_str() {
                    let notice = format_switch_notice(
                        &entry.title,
                        entry.requested_model.as_deref(),
                        entry.requested_effort.as_deref(),
                        &format!("failed: {err}"),
                    );
                    self.post_switch_notice(
                        &entry.bot_id,
                        &entry.bot_name,
                        entry.project_id.as_deref(),
                        entry.workspace_id.as_deref(),
                        &entry.assignment_id,
                        notice,
                    )
                    .await;
                    return false;
                }
                let has_more = matches!(
                    &entry.target,
                    SwitchTarget::AcpBot { queue, .. } if !queue.is_empty()
                );
                if has_more {
                    entry.stage = SwitchStage::Queued;
                    return true;
                }
                let live_opts: Vec<alera_core::management_acp::ManagementConfigOption> =
                    serde_json::from_value(live["configOptions"].clone()).unwrap_or_default();
                let confirmed = match &entry.target {
                    SwitchTarget::AcpBot { sent, .. } => sent.iter().all(|(cfg_id, wanted)| {
                        live_opts
                            .iter()
                            .any(|opt| &opt.id == cfg_id && &opt.current_value == wanted)
                    }),
                    _ => false,
                };
                let (label, status) = if confirmed {
                    ("confirmed", "acpConfirmed")
                } else {
                    ("sent, unconfirmed", "sentUnconfirmed")
                };
                self.settle_switch_outcome(entry.clone(), label, status)
                    .await;
                false
            }
            SwitchStage::Writing => true,
        }
    }

    async fn step_terminal_switch(&mut self, entry: &mut PendingSwitch) -> bool {
        let (session_id, session_instance, commands, next_index, native_id) = match &entry.target {
            SwitchTarget::Terminal {
                session_id,
                session_instance,
                commands,
                next_index,
                native_id,
                ..
            } => (
                session_id.clone(),
                *session_instance,
                commands.clone(),
                *next_index,
                native_id.clone(),
            ),
            _ => return false,
        };
        let alive = self
            .sessions
            .get(&session_id)
            .is_some_and(|s| s.running() && s.instance_id() == session_instance);
        if !alive && entry.stage != SwitchStage::Confirming {
            let notice = format_switch_notice(
                &entry.title,
                entry.requested_model.as_deref(),
                entry.requested_effort.as_deref(),
                "failed: Terminal closed before switch applied",
            );
            self.post_switch_notice(
                &entry.bot_id,
                &entry.bot_name,
                entry.project_id.as_deref(),
                entry.workspace_id.as_deref(),
                &entry.assignment_id,
                notice,
            )
            .await;
            return false;
        }
        match entry.stage {
            SwitchStage::Queued => {
                let Ok(Some(item)) = self
                    .runtime_store
                    .bot_assignment(&entry.assignment_id)
                    .await
                else {
                    return false;
                };
                if !self.terminal_ready_for_switch(&item, &session_id) {
                    return true;
                }
                let Some(cmd) = commands.get(next_index) else {
                    return false;
                };
                match self.queue_terminal_switch_command(
                    &entry.assignment_id,
                    &session_id,
                    session_instance,
                    cmd,
                ) {
                    Ok(()) => {
                        entry.stage = SwitchStage::Writing;
                        true
                    }
                    Err(_) => true,
                }
            }
            SwitchStage::Writing => true,
            SwitchStage::Confirming => {
                if let (Some(native), Some(wanted)) =
                    (native_id.as_deref(), entry.requested_model.as_deref())
                {
                    if agent_context_copilot::read_model(native).await.as_deref() == Some(wanted) {
                        self.settle_switch_outcome(entry.clone(), "confirmed", "transcript")
                            .await;
                        return false;
                    }
                }
                if entry
                    .confirm_deadline
                    .is_some_and(|deadline| Instant::now() >= deadline)
                {
                    self.settle_switch_outcome(
                        entry.clone(),
                        "sent, unconfirmed",
                        "sentUnconfirmed",
                    )
                    .await;
                    return false;
                }
                true
            }
        }
    }
}

#[cfg(test)]
#[path = "agent_model_switch_tests.rs"]
mod agent_model_switch_tests;
