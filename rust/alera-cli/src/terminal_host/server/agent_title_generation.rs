use alera_core::runtime::{RuntimeAiAssistSettings, RuntimeStore, WorkspaceTabRecord};
use serde_json::{json, Value};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{error_response, ok_response};

use super::agent_title_context::{clean_terminal, parse_title, title_prompt};
use super::agent_title_state::{is_manual, AgentTitleState};
use super::ai_assist_requests::{plan_command, run_command};
use super::workspace_tab_requests::{tab_title_generation_summary, title_generation_guard, WorkspaceTabStoreHandler};
use super::{ServerActor, ServerCommand};

pub(super) struct AgentTitleSettingsQuery<'a> {
    runtime_store: &'a RuntimeStore,
}

impl<'a> AgentTitleSettingsQuery<'a> {
    pub(super) const fn new(runtime_store: &'a RuntimeStore) -> Self {
        Self { runtime_store }
    }

    pub(super) async fn load(&self) -> HostResult<RuntimeAiAssistSettings> {
        self.runtime_store
            .effective_ai_assist_settings()
            .await
            .map_err(|error| HostError::state(error.to_string()))
    }
}

/// Only the new Native request is bound to a live PTY instance; preserve
/// existing Classic/automatic job behavior.
struct NativeTitleOwner {
    workspace_id: String,
    session_id: String,
    instance_id: u64,
}

pub(super) struct AgentTitleJob {
    pub id: String,
    pub conversation: String,
    pub revision: Value,
    pub automatic: bool,
    pub reply: Option<(u64, i64)>,
    pub cancel: Option<oneshot::Sender<()>>,
    native_owner: Option<NativeTitleOwner>,
}

impl ServerActor {
    pub(super) async fn request_agent_title(
        &mut self,
        client: u64,
        request: i64,
        payload: &Value,
    ) -> HostResult<()> {
        let tab_id = super::requests::require_string_key(payload, "tabId")?;
        let mut tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
            .find(&tab_id)
            .await?
            .ok_or_else(|| HostError::state("Workspace tab not found."))?;
        if !matches!(tab.kind.as_str(), "terminal" | "codex") {
            return Err(HostError::state(
                "This tab does not contain an agent conversation.",
            ));
        }
        if payload.get("expectedConversationId") != Some(&tab.payload["agentTitleConversationId"])
            || payload.get("expectedRevision") != Some(&tab.payload["agentTitleRevision"])
        {
            return Err(HostError::state(
                "The conversation or title changed. Try again.",
            ));
        }
        let settings = AgentTitleSettingsQuery::new(&self.runtime_store)
            .load()
            .await?;
        if !settings.enabled {
            return Err(HostError::state("AI Assist is disabled."));
        }
        if self.agent_title_jobs.contains_key(&tab_id) {
            return Err(HostError::state("Title generation is already running."));
        }
        let state = AgentTitleState::read(&tab).unwrap_or_else(|| AgentTitleState::new(false));
        state.write(&mut tab);
        self.queue_agent_title(tab, state, Some((client, request)))
            .await
    }

    /// Acknowledge the same manual generation job immediately. Model work is
    /// still executed by the existing bounded Host scheduler, not the GPUI
    /// client or a second provider process.
    pub(super) async fn queue_native_agent_title(&mut self, payload: &Value) -> HostResult<Value> {
        let tab_id = super::requests::require_string_key(payload, "id")?;
        let workspace_id = super::requests::require_string_key(payload, "workspaceId")?;
        let session_id = super::requests::require_string_key(payload, "terminalSessionId")?;
        let guard = super::requests::require_string_key(payload, "expectedTitleGuard")?;
        if [&tab_id, &workspace_id, &session_id].iter().any(|value| value.is_empty()
            || value.len() > 256 || value.chars().any(char::is_control))
            || guard.len() != 64 || !guard.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(HostError::state("Invalid Agent title target."));
        }
        let mut tab = WorkspaceTabStoreHandler::new(&self.runtime_store).find(&tab_id).await?
            .ok_or_else(|| HostError::state("Workspace tab not found."))?;
        if tab.workspace_id != workspace_id
            || tab.payload["terminalSessionId"].as_str() != Some(session_id.as_str())
            || title_generation_guard(&tab).as_deref() != Some(guard.as_str()) {
            return Err(HostError::state("The conversation or title changed. Try again."));
        }
        let session = self.sessions.get(&session_id)
            .filter(|session| session.running() && session.workspace_id == workspace_id && session.tab_id == tab_id)
            .ok_or_else(|| HostError::state("The original Agent is no longer live."))?;
        let is_agent = self.agent_presence.agent_type(&session_id).is_some()
            || session.verified_history_provider.is_some();
        if !is_agent {
            return Err(HostError::state("This tab does not contain a verified Agent."));
        }
        let owner = NativeTitleOwner { workspace_id, session_id, instance_id: session.instance_id() };
        let settings = AgentTitleSettingsQuery::new(&self.runtime_store).load().await?;
        if !settings.enabled {
            return Err(HostError::state("AI Assist is disabled."));
        }
        if self.agent_title_jobs.contains_key(&tab_id) {
            return Err(HostError::state("Title generation is already running."));
        }
        let state = AgentTitleState::read(&tab).unwrap_or_else(|| AgentTitleState::new(false));
        state.write(&mut tab);
        // A new explicit attempt receives a new revision, so a duplicate of
        // a failed request cannot requeue a second job after completion.
        tab.payload["agentTitleRevision"] = json!(Uuid::new_v4().to_string());
        self.queue_agent_title_job(tab, state, false, None, Some(owner)).await?;
        let queued = WorkspaceTabStoreHandler::new(&self.runtime_store).find(&tab_id).await?
            .ok_or_else(|| HostError::state("Workspace tab not found."))?;
        Ok(tab_title_generation_summary(&queued, true))
    }

    pub(super) async fn queue_agent_title(
        &mut self,
        tab: WorkspaceTabRecord,
        state: AgentTitleState,
        reply: Option<(u64, i64)>,
    ) -> HostResult<()> {
        self.queue_agent_title_job(tab, state, reply.is_none(), reply, None).await
    }

    async fn queue_agent_title_job(
        &mut self,
        mut tab: WorkspaceTabRecord,
        mut state: AgentTitleState,
        automatic: bool,
        reply: Option<(u64, i64)>,
        native_owner: Option<NativeTitleOwner>,
    ) -> HostResult<()> {
        if self.agent_title_jobs.contains_key(&tab.id) {
            return Ok(());
        }
        if automatic {
            if !state.eligible || state.attempted || is_manual(&tab) {
                return Ok(());
            }
            let settings = AgentTitleSettingsQuery::new(&self.runtime_store)
                .load()
                .await?;
            // Do not rename an old conversation merely because the setting is enabled later.
            state.attempted = true;
            state.write(&mut tab);
            if !settings.enabled || !settings.auto_generate_agent_titles {
                WorkspaceTabStoreHandler::new(&self.runtime_store)
                    .upsert(tab)
                    .await?;
                return Ok(());
            }
        } else {
            state.attempted = true;
            state.write(&mut tab);
        }
        let id = Uuid::new_v4().to_string();
        let tab_id = tab.id.clone();
        let job = AgentTitleJob {
            id: id.clone(),
            conversation: state.conversation_id,
            revision: tab.payload["agentTitleRevision"].clone(),
            automatic,
            reply,
            cancel: None,
            native_owner,
        };
        tab.payload["agentTitleStatus"] = json!("generating");
        let workspace_id = tab.workspace_id.clone();
        WorkspaceTabStoreHandler::new(&self.runtime_store)
            .upsert(tab)
            .await?;
        self.agent_title_jobs.insert(tab_id.clone(), job);
        self.broadcast_workspace_tabs_changed(Some(&workspace_id));
        let inbox = self.inbox.clone();
        let task_tab_id = tab_id.clone();
        let task_id = id.clone();
        let result = self.deferred_admission.schedule(
            super::deferred_admission::DeferredRequestClass::Bulk,
            "aiText.agentTitle.ready",
            reply.map(|(client_id, _)| client_id),
            async move {
                if automatic {
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
                let _ = inbox.send(ServerCommand::AgentTitleReady {
                    tab_id: task_tab_id,
                    id: task_id,
                });
            },
        );
        if let Err(error) = result {
            self.agent_title_jobs.remove(&tab_id);
            if let Ok(Some(mut tab)) = WorkspaceTabStoreHandler::new(&self.runtime_store)
                .find(&tab_id)
                .await
            {
                tab.payload["agentTitleStatus"] = json!("failed");
                let workspace_id = tab.workspace_id.clone();
                let _ = WorkspaceTabStoreHandler::new(&self.runtime_store)
                    .upsert(tab)
                    .await;
                self.broadcast_workspace_tabs_changed(Some(&workspace_id));
            }
            return Err(error);
        }
        Ok(())
    }

    pub(super) async fn start_agent_title(&mut self, tab_id: String, id: String) {
        let result = self.prepare_agent_title(&tab_id, &id).await;
        if let Err(error) = result {
            self.finish_agent_title(tab_id, id, Err(error)).await;
        }
    }

    async fn prepare_agent_title(&mut self, tab_id: &str, id: &str) -> HostResult<()> {
        let Some(job) = self.agent_title_jobs.get(tab_id).filter(|job| job.id == id) else {
            return Ok(());
        };
        let tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
            .find(tab_id)
            .await?
            .ok_or_else(|| HostError::state("The tab was closed."))?;
        if !job_matches(job, &tab) || !self.native_title_owner_is_live(job, &tab) {
            return Err(HostError::state("The conversation or title changed."));
        }
        let settings = AgentTitleSettingsQuery::new(&self.runtime_store)
            .load()
            .await?;
        if !settings.enabled || (job.automatic && !settings.auto_generate_agent_titles) {
            return Err(HostError::state("Title generation is disabled."));
        }
        let state = AgentTitleState::read(&tab)
            .ok_or_else(|| HostError::state("Conversation state is unavailable."))?;
        let session_id =
            super::requests::terminal_session_id_from_tab(&tab).unwrap_or_else(|| tab.id.clone());
        let recent = self
            .sessions
            .get(&session_id)
            .map(|session| {
                let bytes = session.recent_output_since(state.cursor, 64 * 1024);
                String::from_utf8_lossy(&bytes).to_string()
            })
            .unwrap_or_default();
        let automatic = job.automatic;
        let initial = state.initial_prompt;
        let inbox = self.inbox.clone();
        let tab_id = tab_id.to_string();
        let id = id.to_string();
        let directory = self.runtime_dir.join("agent-title-jobs").join(&id);
        let reply_client = job.reply.as_ref().map(|(client_id, _)| *client_id);
        let (cancel_tx, cancel_rx) = oneshot::channel();
        self.agent_title_jobs
            .get_mut(&tab_id)
            .expect("job exists")
            .cancel = Some(cancel_tx);
        let task = async move {
            let result = async {
                // Bounded parsing and command preparation stay off the server actor.
                let recent = if automatic && !initial.is_empty() { String::new() } else { clean_terminal(&recent) };
                let prompt = title_prompt(&initial, &recent, settings.instructions_by_operation.get("agentTitle").map(String::as_str).unwrap_or_default())?;
                let plan = plan_command(&settings, "agentTitle", &prompt)?;
                tokio::fs::create_dir_all(&directory).await.map_err(|_| HostError::state("Could not prepare title generation."))?;
                let output = run_command(plan, &directory.to_string_lossy(), settings.timeout_seconds, cancel_rx).await
                    .map_err(|_| HostError::state("AI Assist could not generate a title. Check the configured provider and try again."))?;
                parse_title(&output)
            }.await;
            let _ = tokio::fs::remove_dir_all(&directory).await;
            let _ = inbox.send(ServerCommand::AgentTitleFinished { tab_id, id, result });
        };
        self.deferred_admission.schedule(
            super::deferred_admission::DeferredRequestClass::Bulk,
            "aiText.agentTitle.generate",
            reply_client,
            task,
        )?;
        Ok(())
    }

    pub(super) async fn finish_agent_title(
        &mut self,
        tab_id: String,
        id: String,
        result: HostResult<String>,
    ) {
        if self
            .agent_title_jobs
            .get(&tab_id)
            .is_none_or(|job| job.id != id)
        {
            return;
        }
        let job = self.agent_title_jobs.remove(&tab_id).expect("job exists");
        let outcome = self.apply_agent_title(&tab_id, &job, result).await;
        if let Some((client, request)) = job.reply {
            match outcome {
                Ok(value) => self.client_write(client, ok_response(request, value)),
                Err(error) => self.client_write(client, error_response(request, &error)),
            }
        } else if outcome.is_err() {
            tracing::debug!(tab_id, "background agent title was not applied");
        }
    }

    async fn apply_agent_title(
        &mut self,
        tab_id: &str,
        job: &AgentTitleJob,
        result: HostResult<String>,
    ) -> HostResult<Value> {
        let mut tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
            .find(tab_id)
            .await?
            .ok_or_else(|| HostError::state("The tab was closed."))?;
        if !job_matches(job, &tab) || !self.native_title_owner_is_live(job, &tab) {
            return Err(HostError::state(
                "The conversation or title changed. The generated title was discarded.",
            ));
        }
        let settings = AgentTitleSettingsQuery::new(&self.runtime_store)
            .load()
            .await?;
        let result = if !settings.enabled || (job.automatic && !settings.auto_generate_agent_titles)
        {
            Err(HostError::state("Title generation is disabled."))
        } else {
            result
        };
        let title = match result {
            Ok(title) => title,
            Err(error) => {
                tab.payload["agentTitleStatus"] = json!("failed");
                let workspace_id = tab.workspace_id.clone();
                let _ = WorkspaceTabStoreHandler::new(&self.runtime_store)
                    .upsert(tab)
                    .await;
                self.broadcast_workspace_tabs_changed(Some(&workspace_id));
                return Err(error);
            }
        };
        tab.title = title.clone();
        if let Some(mut state) = AgentTitleState::read(&tab) {
            state.automatic = Some(title.clone());
            state.write(&mut tab);
        }
        // Older clients already honor manualTitle over OSC titles.
        tab.payload["manualTitle"] = json!(true);
        tab.payload["agentTitleSource"] = json!("generated");
        tab.payload["agentTitleStatus"] = json!("idle");
        tab.payload["agentTitleRevision"] = json!(Uuid::new_v4().to_string());
        let workspace_id = tab.workspace_id.clone();
        WorkspaceTabStoreHandler::new(&self.runtime_store)
            .upsert(tab)
            .await?;
        self.broadcast_workspace_tabs_changed(Some(&workspace_id));
        // The work in this tab is shown under the same name.
        self.notice_room(None);
        Ok(json!({"title": title}))
    }

    fn native_title_owner_is_live(&self, job: &AgentTitleJob, tab: &WorkspaceTabRecord) -> bool {
        job.native_owner.as_ref().is_none_or(|owner|
            self.sessions.get(&owner.session_id).is_some_and(|session|
                session.running() && session.instance_id() == owner.instance_id
                    && session.workspace_id == owner.workspace_id && session.tab_id == tab.id))
    }

    pub(super) fn cancel_agent_title_job(&mut self, tab_id: &str) {
        if let Some(mut job) = self.agent_title_jobs.remove(tab_id) {
            if let Some(cancel) = job.cancel.take() {
                let _ = cancel.send(());
            }
            if let Some((client, request)) = job.reply {
                self.client_write(
                    client,
                    error_response(request, &HostError::state("Title generation was canceled.")),
                );
            }
        }
    }
}

pub(super) fn job_matches(job: &AgentTitleJob, tab: &WorkspaceTabRecord) -> bool {
    tab.payload["agentTitleConversationId"].as_str() == Some(job.conversation.as_str())
        && tab.payload["agentTitleRevision"] == job.revision
        && (!job.automatic || !is_manual(tab))
        && job.native_owner.as_ref().is_none_or(|owner|
            tab.workspace_id == owner.workspace_id
                && tab.payload["terminalSessionId"].as_str() == Some(owner.session_id.as_str()))
}
