//! The tools of the lead for work on another computer. Its assignments have the
//! ID of the message that asked for them, so the usual tools find them and no
//! tool needs to name the computer again.
use super::bot_worker_dispatch::refusal;
use super::client_delivery::LocalClientRole;
use super::remote_files::{prepare_outgoing_manifest, PreparedFiles};
use super::remote_lead_work::{By, RemotePost};
use super::remote_room_work::{words, RemoteProjects, StartRemote};
use super::room_requests::stored;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::management_mcp::ExtraRequest;
use crate::management_room_mcp::MESSAGE_LINK;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::{
    scope::Catalog, PEER_FILES_FEATURE, PEER_LEAD_WORK_FEATURE,
};
use alera_core::runtime::{PeerActor, RemoteLead, RemoteRoomWork, RoomAttachment};
use serde_json::{json, Value};

const NOT_LEAD: &str =
    "Only the lead of the group chat can give work to another computer or see what it offers.";
const REVIEWED: &str = "A Bot cannot give or change work on another computer while MCP auto approval is off, because an action the user has to review cannot wait for that computer. The user can do it in the group chat, also give the work to that computer.";
const ONLY_ELSEWHERE: &str = "Files of a chat message can only go with work on another computer. Name their paths in the text for work here.";
const NO_FILES: &str = "That message of the group chat has no files.";
const NOT_OF_HERE: &str = "Files that came from another computer cannot be sent on.";
const GONE: &str = "A file of that message was removed already.";
const CANNOT_RECEIVE: &str =
    "That computer cannot receive files yet. Update Alera there, or send without files.";
const DOES_NOT_APPLY: &str =
    "title, model and effort cannot be chosen for another computer. Leave them out.";

fn view(work: &RemoteRoomWork) -> Value {
    json!({"assignmentId":work.command,"title":work.title,"state":work.state,
        "agent":work.profile_name,"hostId":work.runtime_id,"host":work.host_name,
        "projectName":work.project_name,"workspaceName":work.workspace_name,
        "onAnotherComputer":true,"inCharge":work.owner,"createdAt":work.created_at,
        "updatedAt":work.changed_at,"lastError":work.stop_problem,
        "contactProblem":work.contact_problem})
}

/// Files of a lead request that were read beside the server actor.
pub(super) struct LeadFiles {
    source: String,
    /// The ID the new message gets, which the file IDs are made from.
    message_id: String,
    prepared: HostResult<PreparedFiles>,
}

pub(crate) struct HeldLeadFiles {
    pub(super) client_id: u64,
    pub(super) request_id: i64,
    pub(super) payload: Value,
    pub(super) files: HostResult<LeadFiles>,
}

impl ServerActor {
    /// The files of one message of the group chat, and nothing else: no tool
    /// takes a path.
    async fn chat_files(&self, message: &str) -> HostResult<Vec<RoomAttachment>> {
        let store = &self.runtime_store;
        let known = store.room_message(message).await.map_err(stored)?;
        if known.is_none() {
            return Err(HostError::state("No such message in the group chat."));
        }
        let theirs = store.peer_message_here(message).await.map_err(stored)?;
        let mut files = store.room_attachments(&[message]).await.map_err(stored)?;
        let files = files.remove(message).unwrap_or_default();
        if theirs.is_some() {
            return Err(HostError::state(NOT_OF_HERE));
        }
        if files.is_empty() {
            return Err(HostError::state(NO_FILES));
        }
        if files.iter().any(|file| file.deleted) {
            return Err(HostError::state(GONE));
        }
        Ok(files)
    }

    /// Reading up to ten files of 25 MB takes a while, so it happens beside the
    /// server actor and the tool call goes on afterwards.
    pub(super) async fn hold_lead_files(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        let tool = payload["tool"].as_str().unwrap_or_default();
        if request_type != "managementMcp.call"
            || !matches!(tool, "alera.propose_worker" | "alera.message_worker")
        {
            return Ok(false);
        }
        let source = payload["arguments"]["attachmentsFromMessageId"].as_str();
        let Some(source) = source else {
            return Ok(false);
        };
        let cli = self.clients.get(&client_id).is_some_and(|client| {
            client.kind == ClientKind::Local && client.local_role == LocalClientRole::Cli
        });
        let (generation, token) = (&payload["generation"], &payload["capability"]);
        let allowed = matches!((generation.as_str(), token.as_str()),
            (Some(generation), Some(token))
                if cli && self.management_agent.authorize_mcp(generation, token, true));
        let source = source.strip_prefix(MESSAGE_LINK).unwrap_or(source);
        // Anything wrong with it is said when the request goes on.
        let files = match allowed {
            true => self.chat_files(source).await.ok(),
            false => None,
        };
        let Some(files) = files else {
            return Ok(false);
        };
        let (source, message_id) = (source.to_owned(), uuid::Uuid::new_v4().to_string());
        let (runtime_dir, payload) = (self.runtime_dir.clone(), payload.clone());
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            "managementAgent.leadFiles",
            async move {
                let prepared =
                    prepare_outgoing_manifest(runtime_dir, message_id.clone(), files).await;
                Ok(LeadFiles {
                    source,
                    message_id,
                    prepared,
                })
            },
            move |client_id, request_id, files| {
                ServerCommand::HeldLeadFiles(HeldLeadFiles {
                    client_id,
                    request_id,
                    payload,
                    files,
                })
            },
        )?;
        Ok(true)
    }

    pub(super) async fn finish_held_lead_files(&mut self, held: HeldLeadFiles) {
        // Whoever asked has gone.
        if self.require_auth(held.client_id).is_err() {
            return;
        }
        let result = match held.files {
            Ok(files) => {
                self.rooms.lead_files = Some(files);
                let result = self
                    .handle_management_mcp_request(
                        held.client_id,
                        "managementMcp.call",
                        &held.payload,
                    )
                    .await;
                self.rooms.lead_files = None;
                result
            }
            Err(error) => Err(error),
        };
        self.finish_deferred_request(held.client_id, held.request_id, result);
    }

    /// The files to send with the new message `source` names, with the ID that
    /// message has to get.
    async fn lead_files(
        &mut self,
        host: &str,
        source: Option<&str>,
    ) -> HostResult<(String, Vec<RoomAttachment>, PreparedFiles)> {
        let Some(source) = source else {
            let id = uuid::Uuid::new_v4().to_string();
            return Ok((id, Vec::new(), Default::default()));
        };
        let files = self.chat_files(source).await?;
        let (_, target, _) = self.remote_target(host).await?;
        if !target.features.iter().any(|it| it == PEER_FILES_FEATURE) {
            return Err(HostError::state(CANNOT_RECEIVE));
        }
        let held = self.rooms.lead_files.take();
        let (id, prepared) = match held.filter(|held| held.source == source) {
            Some(held) => (held.message_id, held.prepared?),
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                let runtime_dir = self.runtime_dir.clone();
                let prepared =
                    prepare_outgoing_manifest(runtime_dir, id.clone(), files.clone()).await?;
                (id, prepared)
            }
        };
        Ok((id, files, prepared))
    }

    async fn is_lead(&self, bot: &str) -> HostResult<bool> {
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        Ok(state.lead_bot_id.as_deref() == Some(bot))
    }

    /// The lead as work elsewhere keeps it, when it may act now.
    async fn leading(
        &self,
        generation: &str,
        background: Option<String>,
    ) -> HostResult<RemoteLead> {
        let bot_id = self.calling_bot(generation).await?;
        if !self.is_lead(&bot_id).await? {
            return Err(HostError::state(NOT_LEAD));
        }
        let store = &self.runtime_store;
        let preferences = store.management_preferences().await.map_err(stored)?;
        if !preferences.preferences.mcp_auto_approve {
            return Err(HostError::state(REVIEWED));
        }
        let state = store.bot_dispatch_state(&bot_id).await.map_err(stored)?;
        if state.paused_reason.is_some() {
            return Err(HostError::state(
                "This Bot is paused. Only the user can resume it.",
            ));
        }
        let chat_id = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(super::management_action_requests::action_error)?
            .unwrap_or_default();
        let bots = self.bots().await?;
        let bot_name = bots
            .bot(&bot_id)
            .map_or_else(String::new, |bot| bot.name.clone());
        Ok(RemoteLead {
            bot_id,
            chat_id,
            bot_name,
            background,
        })
    }

    /// Work elsewhere that this Bot gave out. Never tells of that of others.
    async fn own_remote_work(
        &self,
        generation: &str,
        id: &str,
    ) -> HostResult<Option<RemoteRoomWork>> {
        let found = self.runtime_store.remote_room_work(id).await;
        let Some(work) = found.map_err(stored)? else {
            return Ok(None);
        };
        let bot = self.calling_bot(generation).await?;
        Ok(Some(work).filter(|work| work.bot_id.as_deref() == Some(bot.as_str())))
    }

    /// None when the request is about nothing on another computer.
    pub(super) async fn remote_work_tool(
        &mut self,
        generation: &str,
        request: &ExtraRequest,
    ) -> HostResult<Option<Value>> {
        let id = match request {
            ExtraRequest::StartWorker {
                host_id: Some(host),
                workspace_id,
                profile_id,
                choice,
                title,
                text,
                background,
                attachments_from,
                ..
            } => {
                if title.is_some() || choice.model.is_some() || choice.effort.is_some() {
                    return Err(HostError::state(DOES_NOT_APPLY));
                }
                let profile = profile_id.as_deref().ok_or_else(|| {
                    HostError::state("Give the profileId the other computer offers.")
                })?;
                let lead = self.leading(generation, background.clone()).await?;
                let task = (workspace_id.as_str(), profile, text.as_str());
                return self
                    .start_lead_remote_worker(lead, host, task, attachments_from.as_deref())
                    .await
                    .map(Some);
            }
            ExtraRequest::GetAssignment { assignment_id, .. }
            | ExtraRequest::AcceptAssignment { assignment_id, .. }
            | ExtraRequest::StopAssignment { assignment_id }
            | ExtraRequest::MessageWorker { assignment_id, .. }
            | ExtraRequest::KeepAssignmentOpen { assignment_id, .. } => assignment_id,
            _ => return Ok(None),
        };
        let Some(work) = self.own_remote_work(generation, id).await? else {
            // Never drop files without saying so.
            return match request {
                ExtraRequest::MessageWorker {
                    attachments_from: Some(_),
                    ..
                } => Err(HostError::state(ONLY_ELSEWHERE)),
                _ => Ok(None),
            };
        };
        let store = self.runtime_store.clone();
        let result = match request {
            ExtraRequest::GetAssignment { .. } => {
                store
                    .consume_remote_reminders(&work.command)
                    .await
                    .map_err(stored)?;
                let mut value = view(&work);
                let task = store.room_message(&work.command).await.map_err(stored)?;
                value["task"] = json!(task.map(|message| message.text));
                value["background"] = json!(work.background);
                value["report"] = json!(work.report);
                value["reportedAt"] = json!(work.reported_at);
                value["untrustedReport"] = json!(true);
                value["acceptedBy"] = json!(work.accepted_by);
                let asked = store.remote_open_question(&work.command).await;
                value["question"] = json!(asked.map_err(stored)?);
                value["taskSuccessVerified"] = json!(work.state == "accepted");
                json!({"kind":"assignment","assignment":value})
            }
            ExtraRequest::MessageWorker {
                assignment_id,
                text,
                attachments_from,
                ..
            } => {
                let lead = self.leading(generation, None).await?;
                let (message_id, files, prepared) = self
                    .lead_files(&work.runtime_id, attachments_from.as_deref())
                    .await?;
                let post = RemotePost {
                    message_id,
                    work: assignment_id.clone(),
                    text: text.clone(),
                    reply_to: None,
                    files,
                    confirmed: false,
                };
                let message = self
                    .post_remote_message(By(Some(lead)), post, Some(prepared))
                    .await?;
                json!({"kind":"messageQueued","messageId":message.id,
                    "assignmentId":work.command,"host":work.host_name,
                    "note":"Queued for the other computer. It is given up if that computer cannot be reached within 10 minutes, and you are told then."})
            }
            ExtraRequest::AcceptAssignment { evidence, .. } => {
                self.leading(generation, None).await?;
                self.accept_remote_work(&work.command, PeerActor::Lead, evidence.clone(), false)
                    .await?;
                json!({"kind":"assignment","assignment":view(&work),
                    "note":"Sent to the other computer, which decides. Read the assignment to see whether it is accepted. You are told if it refuses."})
            }
            ExtraRequest::StopAssignment { .. } => {
                self.leading(generation, None).await?;
                self.stop_remote_work(&work.command, PeerActor::Lead, false)
                    .await?;
                json!({"kind":"assignment","assignment":view(&work),
                    "note":"Sent to the other computer. Read the assignment to see whether it stopped."})
            }
            _ => json!({"kind":"assignment","assignment":view(&work),
                "note":"Work on another computer is not reminded again, so nothing has to be noted."}),
        };
        Ok(Some(result))
    }

    async fn start_lead_remote_worker(
        &mut self,
        lead: RemoteLead,
        host: &str,
        (workspace, profile, text): (&str, &str, &str),
        attachments_from: Option<&str>,
    ) -> HostResult<Value> {
        let (_, target, _) = self.remote_target(host).await?;
        let catalog = target.catalog.as_ref();
        let catalog: Catalog = catalog
            .and_then(|catalog| serde_json::from_value(catalog.clone()).ok())
            .ok_or_else(|| {
                HostError::state("Look at its projects with alera.list_projects and hostId first.")
            })?;
        let project = catalog
            .projects
            .iter()
            .find(|project| project.worktrees.iter().any(|it| it.id == workspace))
            .ok_or_else(|| HostError::state("That computer offers no such worktree."))?;
        let (message_id, chat_files, prepared) = self.lead_files(host, attachments_from).await?;
        let request = StartRemote {
            message_id,
            runtime_id: host.to_owned(),
            project_id: project.id.clone(),
            workspace_id: workspace.to_owned(),
            profile_id: profile.to_owned(),
            text: text.to_owned(),
            attachments: None,
        };
        let (mut start, _) = self.check_remote_start(&request).await?;
        if start.body["origin"].is_null() {
            return Err(HostError::state(
                "That computer takes no work of a lead yet. Update Alera there.",
            ));
        }
        start.body["origin"] = json!(PeerActor::Lead);
        if let Some(background) = &lead.background {
            start.body["background"] = json!(background);
        }
        start.new.lead = Some(lead);
        let host_name = start.new.host_name.clone();
        let message = self
            .store_remote_start((start, chat_files), prepared)
            .await
            .map_err(|error| {
                // The limit and the pause have words of their own.
                let code = words(&error);
                let text = refusal(&anyhow::anyhow!(code.clone()));
                match code.starts_with("bot") {
                    true => HostError::state(text),
                    false => error,
                }
            })?;
        Ok(
            json!({"kind":"workerStarted","assignmentId":message.id,"hostId":host,
            "host":host_name,"delivery":message.delivery,
            "note":"Sent to the other computer. Nothing waits in a queue: when it cannot be reached you are told. Alera tells you when the Agent reports or needs an answer, so end your turn."}),
        )
    }

    pub(super) async fn add_own_remote_work(
        &self,
        generation: &str,
        include_completed: bool,
        limit: usize,
        list: &mut Value,
    ) -> HostResult<()> {
        let bot = self.calling_bot(generation).await?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let found = self.runtime_store.remote_work_of_bot(&bot, limit).await;
        let found: Vec<Value> = found
            .map_err(stored)?
            .iter()
            .filter(|work| {
                include_completed || !matches!(work.state.as_str(), "accepted" | "stopped")
            })
            .map(view)
            .collect();
        if !found.is_empty() {
            list["onOtherComputers"] = json!(found);
        }
        Ok(())
    }

    /// Only the lead is told of other computers.
    pub(super) async fn add_lead_hosts(
        &mut self,
        generation: &str,
        page: &mut Value,
    ) -> HostResult<()> {
        let Ok(bot) = self.calling_bot(generation).await else {
            return Ok(());
        };
        if !self.account_push.private_cloud_enabled || !self.is_lead(&bot).await? {
            return Ok(());
        }
        let known = self
            .remote_projects(RemoteProjects { refresh: false })
            .await?;
        let hosts: Vec<Value> = known["hosts"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|host| json!({"hostId":host["runtimeId"],"name":host["name"]}))
            .collect();
        if !hosts.is_empty() {
            page["hosts"] = json!(hosts);
        }
        Ok(())
    }

    pub(super) async fn lead_host_projects(
        &mut self,
        generation: &str,
        host: &str,
    ) -> HostResult<Value> {
        let bot = self.calling_bot(generation).await?;
        if !self.is_lead(&bot).await? {
            return Err(HostError::state(NOT_LEAD));
        }
        // Answers with what is known and asks again beside this.
        let known = self
            .remote_projects(RemoteProjects { refresh: true })
            .await?;
        let mut found = known["hosts"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|it| it["runtimeId"] == host)
            .cloned()
            .ok_or_else(|| HostError::state("No such computer is connected."))?;
        let (_, target, _) = self.remote_target(host).await?;
        let able = target
            .features
            .iter()
            .any(|it| it == PEER_LEAD_WORK_FEATURE);
        found["supportsLeadWork"] = json!(able);
        Ok(json!({"kind":"hostProjects","host":found}))
    }
}
