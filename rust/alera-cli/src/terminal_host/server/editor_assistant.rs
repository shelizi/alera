//! Which conversations are editor assistants. Their program can read the
//! project and propose a change to the file of the request, nothing else. Only
//! the desktop app of this computer reaches this: a phone can neither make one
//! nor give one back its other tools.
use super::ServerActor;
use crate::management_agent::editor_assistant::editor_mark;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::management_acp::ManagementProvider;
use serde_json::{json, Value};

pub(super) const METHOD: &str = "managementAgent.editorAssistant";
const BUSY: &str = "Wait for the current response, or cancel it, first.";

fn failed<E>(_: E) -> HostError {
    HostError::state("The editor assistant is unavailable.")
}

impl ServerActor {
    pub(super) async fn handle_editor_assistant_request(
        &mut self,
        payload: &Value,
    ) -> HostResult<Value> {
        super::management_session_requests::fields(
            payload,
            &["managementSessionId", "workspaceId", "file", "release"],
        )?;
        let id = super::management_session_requests::id(payload)?;
        let was = self.is_editor_assistant(id).await?;
        if payload["release"] == true {
            if was {
                // Its program was started with less and has to start again.
                self.stop_for_other_tools(id).await?;
                self.runtime_store
                    .set_metadata(&editor_mark(id), "")
                    .await
                    .map_err(failed)?;
                self.management_agent.forget_editor(id);
            }
            return Ok(json!({}));
        }
        // A Bot keeps its own rules.
        if self.owner_of(id).await?.is_some() {
            return Err(HostError::state(
                "A conversation of a Bot cannot be the editor assistant.",
            ));
        }
        let record = self
            .runtime_store
            .management_session(id)
            .await
            .map_err(failed)?
            .ok_or_else(|| HostError::state("Management session not found."))?;
        if record.provider != ManagementProvider::Claude {
            return Err(HostError::state(
                "The editor assistant can only limit Claude Code. Choose Claude Code for it.",
            ));
        }
        let workspace = payload["workspaceId"]
            .as_str()
            .ok_or_else(|| HostError::format("Invalid workspaceId."))?;
        let root = self
            .runtime_store
            .list_all_workspaces()
            .await
            .map_err(failed)?
            .into_iter()
            .find(|one| one.id == workspace)
            .ok_or_else(|| HostError::state("Active workspace not found."))?
            .path;
        if !was {
            self.stop_for_other_tools(id).await?;
        }
        self.management_agent
            .set_editor_file(id, payload["file"].as_str())
            .map_err(HostError::state)?;
        self.runtime_store
            .set_metadata(&editor_mark(id), &root)
            .await
            .map_err(failed)?;
        Ok(json!({}))
    }

    async fn stop_for_other_tools(&mut self, id: &str) -> HostResult<()> {
        if self.management_agent.named_is_active(id) && !self.management_agent.release(id).await {
            return Err(HostError::state(BUSY));
        }
        Ok(())
    }

    pub(super) async fn is_editor_assistant(&self, session: &str) -> HostResult<bool> {
        let mark = self.runtime_store.get_metadata(&editor_mark(session)).await;
        Ok(mark.map_err(failed)?.is_some_and(|root| !root.is_empty()))
    }

    /// The status of an editor assistant carries what it proposed.
    pub(super) async fn after_editor_assistant_request(
        &mut self,
        request_type: &str,
        payload: &Value,
        answer: &mut Value,
    ) {
        if request_type != "managementAgent.sessionStatus" {
            return;
        }
        let id = payload["managementSessionId"].as_str();
        if let Some(proposal) = id.and_then(|id| self.management_agent.editor_proposal(id)) {
            answer["live"]["editorProposal"] = proposal.clone();
        }
    }
}
