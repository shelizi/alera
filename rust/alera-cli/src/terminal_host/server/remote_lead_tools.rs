//! The tools of the lead for work on another computer. Its assignments have the
//! ID of the message that asked for them, so the usual tools find them and no
//! tool needs to name the computer again.
use super::bot_worker_dispatch::refusal;
use super::remote_lead_work::{By, RemotePost};
use super::remote_room_work::{words, RemoteProjects, StartRemote};
use super::room_requests::stored;
use super::ServerActor;
use crate::management_actions::WorkerChoice;
use crate::management_mcp::ExtraRequest;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::{scope::Catalog, PEER_LEAD_WORK_FEATURE};
use alera_core::runtime::{PeerActor, RemoteLead, RemoteRoomWork};
use serde_json::{json, Value};

pub(super) const NOT_LEAD: &str =
    "Only the lead of the group chat can give work to another computer or see what it offers.";
const REVIEWED: &str = "A Bot cannot give or change work on another computer while MCP auto approval is off, because an action the user has to review cannot wait for that computer. The user can do it in the group chat, also give the work to that computer.";
const ONLY_ELSEWHERE: &str = "Files of a chat message can only go with work on another computer. Name their paths in the text for work here.";
const DOES_NOT_APPLY: &str = "title cannot be chosen for another computer. Leave it out.";

fn view(work: &RemoteRoomWork) -> Value {
    json!({"assignmentId":work.command,"title":work.title,"state":work.state,
        "agent":work.profile_name,"hostId":work.runtime_id,"host":work.host_name,
        "projectName":work.project_name,"workspaceName":work.workspace_name,
        "model":work.model,"effort":work.effort,
        "modelNote":work.model_note.as_deref().map(super::remote_agent_models::refusal_words),
        "onAnotherComputer":true,"inCharge":work.owner,"createdAt":work.created_at,
        "updatedAt":work.changed_at,"lastError":work.stop_problem,
        "contactProblem":work.contact_problem})
}

impl ServerActor {
    async fn is_lead(&self, bot: &str) -> HostResult<bool> {
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        Ok(state.lead_bot_id.as_deref() == Some(bot))
    }

    /// The lead as work elsewhere keeps it, when it may act now.
    pub(super) async fn leading(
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
    pub(super) async fn own_remote_work(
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
                if self.restricts_dispatch().await? {
                    return Err(HostError::state("Restricted dispatch cannot verify a profile on another Host. Choose a local Agent from agents.dispatchOrder."));
                }
                if title.is_some() {
                    return Err(HostError::state(DOES_NOT_APPLY));
                }
                let profile = profile_id.as_deref().ok_or_else(|| {
                    HostError::state("Give the profileId the other computer offers.")
                })?;
                let lead = self.leading(generation, background.clone()).await?;
                let task = (workspace_id.as_str(), profile, text.as_str(), choice);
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
        (workspace, profile, text, choice): (&str, &str, &str, &WorkerChoice),
        attachments_from: Option<&str>,
    ) -> HostResult<Value> {
        let (account, target, _) = self.remote_target(host).await?;
        let stale = self
            .peer_failed_lately(&account, host)
            .then(|| old_list(target.catalog_at));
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
            model: choice.model.clone(),
            effort: choice.effort.clone(),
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
        let mut started = json!({"kind":"workerStarted","assignmentId":message.id,"hostId":host,
            "host":host_name,"delivery":message.delivery,
            "note":"Sent to the other computer. Nothing waits in a queue: when it cannot be reached you are told. Alera tells you when the Agent reports or needs an answer, so end your turn."});
        if let Some(stale) = stale {
            started["listNote"] = json!(stale);
        }
        Ok(started)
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
        let (account, target, _) = self.remote_target(host).await?;
        // Old data says how old it is.
        if self.peer_failed_lately(&account, host) {
            found["note"] = json!(old_list(target.catalog_at));
        }
        let able = target
            .features
            .iter()
            .any(|it| it == PEER_LEAD_WORK_FEATURE);
        found["supportsLeadWork"] = json!(able);
        Ok(json!({"kind":"hostProjects","host":found}))
    }
}

fn old_list(read_at: Option<chrono::DateTime<chrono::Utc>>) -> String {
    let at = read_at.map_or_else(|| "an unknown time".to_owned(), |at| at.to_rfc3339());
    format!("That computer did not answer just now. This uses its list read at {at}.")
}
