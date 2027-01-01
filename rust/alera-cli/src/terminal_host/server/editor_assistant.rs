//! Which conversations are editor assistants, and whether they may act without
//! asking. Only the desktop app of this computer reaches this: a phone never
//! marks a conversation, changes the setting or begins a turn that counts.
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use serde_json::{json, Value};

pub(super) const METHOD: &str = "managementAgent.editorAssistant";
/// Present while the user wants to be asked. Acting unasked is the default.
const ASKS: &str = "editorAssistant.asks";

fn mark(session: &str) -> String {
    format!("editorAssistant.session.{session}")
}

fn failed<E>(_: E) -> HostError {
    HostError::state("The editor assistant setting is unavailable.")
}

impl ServerActor {
    pub(super) async fn handle_editor_assistant_request(
        &mut self,
        payload: &Value,
    ) -> HostResult<Value> {
        super::management_session_requests::fields(payload, &["managementSessionId", "autoAllow"])?;
        if let Some(allow) = payload.get("autoAllow") {
            let allow = allow
                .as_bool()
                .ok_or_else(|| HostError::format("Invalid autoAllow."))?;
            self.runtime_store
                .set_metadata(ASKS, if allow { "" } else { "1" })
                .await
                .map_err(failed)?;
        }
        if payload.get("managementSessionId").is_some() {
            let id = super::management_session_requests::id(payload)?;
            // A Bot keeps its own rules.
            if self.owner_of(id).await?.is_none() {
                self.runtime_store
                    .set_metadata(&mark(id), "1")
                    .await
                    .map_err(failed)?;
            }
        }
        Ok(json!({"autoAllow": self.editor_assistant_acts().await}))
    }

    async fn editor_assistant_acts(&self) -> bool {
        matches!(
            self.runtime_store.get_metadata(ASKS).await,
            Ok(value) if value.as_deref() != Some("1")
        )
    }

    async fn is_editor_assistant(&self, session: &str) -> bool {
        matches!(
            self.runtime_store.get_metadata(&mark(session)).await,
            Ok(Some(_))
        )
    }

    /// After a request of the desktop: a turn it began for an editor assistant
    /// counts, and the status of one says how it acts.
    pub(super) async fn after_editor_assistant_request(
        &mut self,
        request_type: &str,
        payload: &Value,
        answer: &mut Value,
    ) {
        let Some(id) = payload["managementSessionId"].as_str() else {
            return;
        };
        if !matches!(
            request_type,
            "managementAgent.prompt" | "managementAgent.sessionStatus"
        ) || !self.is_editor_assistant(id).await
        {
            return;
        }
        let allows = self.editor_assistant_acts().await;
        if request_type == "managementAgent.sessionStatus" {
            answer["live"]["editorAssistant"] = json!({"autoAllow": allows});
        } else if let (true, Some(generation), Some(turn)) = (
            allows,
            payload["generation"].as_str(),
            answer["turnId"].as_str(),
        ) {
            let file = payload["text"].as_str().and_then(asked_about);
            self.management_agent
                .allow_unasked(generation, turn, file.as_deref());
        }
    }
}

/// The file a request of the prompt box asks about, from the context block at
/// the end of its message. Only those carry `ask`.
fn asked_about(text: &str) -> Option<String> {
    let block = &text[text.rfind("<alera-editor-context>")?..];
    let context: Value = serde_json::from_str(block.lines().nth(2)?).ok()?;
    context["ask"].as_str()?;
    context["absolutePath"].as_str().map(str::to_owned)
}
