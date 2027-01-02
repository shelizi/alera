//! Which conversations are editor assistants. Their program can read the
//! project and propose a change to the file of the request, nothing else. Only
//! the desktop app of this computer reaches this: a phone can neither make one
//! nor give one back its other tools.
use super::ServerActor;
use crate::management_agent::editor_assistant::{
    editor_mark, editor_model_key, DEVIN_EDITOR_MODEL,
};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::managed_agent_launch::valid_launch_model;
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
            &[
                "managementSessionId",
                "workspaceId",
                "file",
                "release",
                "model",
            ],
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
        let devin = record.provider == ManagementProvider::Devin;
        if !devin && record.provider != ManagementProvider::Claude {
            return Err(HostError::state(
                "The editor assistant works with Claude Code or Devin. Choose one of them for it.",
            ));
        }
        let model = match payload["model"].as_str().filter(|model| !model.is_empty()) {
            Some(model) if !valid_launch_model(model) => {
                return Err(HostError::format("Invalid model."))
            }
            model => model.unwrap_or(DEVIN_EDITOR_MODEL),
        };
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
        // Devin takes its model only when its program starts.
        let mut other_model = false;
        if devin {
            let key = editor_model_key(id);
            let before = self.runtime_store.get_metadata(&key).await;
            other_model = before.map_err(failed)?.as_deref() != Some(model);
            if other_model {
                self.runtime_store
                    .set_metadata(&key, model)
                    .await
                    .map_err(failed)?;
            }
        }
        if !was || other_model {
            self.stop_for_other_tools(id).await?;
        }
        self.management_agent
            .set_editor_file(id, payload["file"].as_str())
            .map_err(HostError::state)?;
        self.runtime_store
            .set_metadata(&editor_mark(id), &root)
            .await
            .map_err(failed)?;
        Ok(if devin {
            json!({"model": model, "models": self.devin_editor_models()})
        } else {
            json!({})
        })
    }

    /// The models of `devin models` as far as they are known. Asking takes a
    /// while, so it never holds up the answer.
    fn devin_editor_models(&self) -> Vec<Value> {
        let cache = self.rooms.models.clone();
        if cache.fresh("devin").is_none() {
            let (models, store) = (cache.clone(), self.runtime_store.clone());
            let runtime = self.runtime_dir.clone();
            tokio::spawn(async move {
                models.find(&store, runtime, "devin").await;
            });
        }
        let offered = cache.last("devin").unwrap_or_default();
        offered
            .models
            .into_iter()
            .map(|model| {
                let free = model.cost.as_deref() == Some("Free");
                json!({"value": model.id, "name": model.name, "free": free})
            })
            .collect()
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
            answer["live"]["editorProposal"] = proposal;
        }
        if let Some(problem) = id.and_then(|id| self.management_agent.editor_problem(id)) {
            answer["live"]["editorProblem"] = json!(problem);
        }
    }
}
