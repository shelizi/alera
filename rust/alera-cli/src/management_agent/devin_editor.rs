//! Devin as the editor assistant. Devin writes files and runs commands in its
//! usual modes without asking, so its program is started as its agent without
//! tools, held in Ask mode, and answers with JSON that the Host reads.
use super::*;
use crate::management_acp_transport::AcpSession;
use alera_core::management_acp::ManagementConfigOption;
use std::path::Path;

const MAX_REPLY: usize = 2 << 20;
const ASK: &str = "ask";

pub(crate) const UNREADABLE: &str =
    "The answer could not be read as a change, so nothing is proposed. Ask again.";
pub(crate) const DOES_NOT_FIT: &str =
    "The proposed change does not fit the file, so nothing is proposed. Ask again.";

const ANSWER_FORMAT: &str = "\n\n[Alera editor assistant] You have no tools here, so do not call alera.propose_edit or anything else; work only from the text of this conversation. Answer with one JSON object and nothing around it: {\"message\":\"a short answer for the user\",\"edits\":[{\"old\":\"lines copied exactly from the file\",\"new\":\"what replaces them\"}]}. Each old must occur exactly once in the file. Instead of edits you may give \"text\": the replacement for the selection, or what to insert at the cursor when nothing is selected. Give neither when nothing should change.";

/// Without tools, and with the model of the request.
pub(super) fn arguments(model: &str) -> [String; 4] {
    ["--agent-type", "summarizer", "--model", model].map(str::to_owned)
}

const SETTINGS_FILE: &str = "devin-editor-settings.json";

/// Devin reports every hook that runs as a tool call, and any tool ends the
/// editor assistant. It is therefore started with a copy of the settings of the
/// user that has no hooks. The own file of the user is only read, and the sign
/// in of Devin is not kept in it.
pub(super) fn settings_arguments(cwd: &Path) -> Result<[String; 2], AcpError> {
    let own = crate::agent_status::devin_user_config_path()
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok());
    let path = cwd.join(SETTINGS_FILE);
    std::fs::write(&path, settings_without_hooks(own.as_deref()))?;
    Ok(["--config".to_owned(), path.to_string_lossy().into_owned()])
}

/// The settings that may be copied. Anything that runs on its own or may hold
/// a key is left out, and so is everything where the file cannot be read.
fn settings_without_hooks(own: Option<&str>) -> String {
    let mut settings = own
        .and_then(|own| serde_json::from_str::<Value>(own).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({"version": 1}));
    leave_out(&mut settings);
    // Devin would otherwise take the hooks of these programs as its own.
    settings["read_config_from"] =
        json!({"claude": false, "cursor": false, "windsurf": false, "codex": false});
    settings.to_string()
}

fn leave_out(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.retain(|name, _| !left_out(name));
            fields.values_mut().for_each(leave_out);
        }
        Value::Array(items) => items.iter_mut().for_each(leave_out),
        _ => {}
    }
}

fn left_out(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace(['_', '-'], "");
    matches!(name.as_str(), "hooks" | "mcpservers" | "env" | "headers")
        || [
            "apikey",
            "secret",
            "password",
            "credential",
            "authorization",
        ]
        .iter()
        .any(|part| name.contains(part))
        || name.ends_with("token")
        || name.ends_with("key")
}

/// What the running program of a Devin editor assistant keeps.
pub(super) struct DevinEditor {
    draft: editor_assistant::SharedDraft,
    reply: String,
}

fn asks_only(options: &[ManagementConfigOption]) -> bool {
    options
        .iter()
        .any(|option| option.id == "mode" && option.current_value == ASK)
}

/// Sets Ask mode and makes sure of it. Nothing may be sent otherwise.
pub(super) async fn hold_in_ask<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    session: &mut AcpSession<R, W>,
) -> Result<Vec<Value>, AcpError> {
    let offered = session.config_options().iter().any(|option| {
        option.id == "mode" && option.options.iter().any(|choice| choice.value == ASK)
    });
    if !offered {
        return Err(AcpError::EditorNotHeld);
    }
    let updates = if asks_only(session.config_options()) {
        Vec::new()
    } else {
        match session.set_config_option("mode", ASK).await {
            Ok((true, updates)) => updates,
            _ => return Err(AcpError::EditorNotHeld),
        }
    };
    if !asks_only(session.config_options()) {
        return Err(AcpError::EditorNotHeld);
    }
    Ok(updates)
}

impl DevinEditor {
    pub(super) fn new(draft: editor_assistant::SharedDraft) -> Self {
        Self {
            draft,
            reply: String::new(),
        }
    }

    /// Checked before each message, which then says how to answer. A command
    /// of the program stays as it is.
    pub(super) fn outgoing(
        &mut self,
        options: &[ManagementConfigOption],
        text: &str,
    ) -> Result<String, AcpError> {
        if !asks_only(options) {
            return Err(AcpError::EditorNotHeld);
        }
        self.reply.clear();
        Ok(if text.starts_with('/') {
            text.to_owned()
        } else {
            format!("{text}{ANSWER_FORMAT}")
        })
    }

    /// Takes the words of the answer, which are shown once it is read. Any
    /// other mode, and any tool, ends the program.
    pub(super) fn hear(
        &mut self,
        options: &[ManagementConfigOption],
        update: Value,
    ) -> Result<Option<Value>, AcpError> {
        match update["sessionUpdate"].as_str() {
            Some("current_mode_update") if update["currentModeId"] != ASK => {
                Err(AcpError::EditorNotHeld)
            }
            Some("config_option_update") if !asks_only(options) => Err(AcpError::EditorNotHeld),
            Some("tool_call" | "tool_call_update") => Err(AcpError::EditorNotHeld),
            Some("agent_message_chunk") => {
                if self.reply.len() < MAX_REPLY {
                    let text = update["content"]["text"].as_str().unwrap_or_default();
                    self.reply.push_str(text);
                }
                Ok(None)
            }
            _ => Ok(Some(update)),
        }
    }

    /// The end of a turn: keeps a change that fits, and gives what the
    /// conversation shows as the answer.
    pub(super) fn finish(&mut self, complete: bool) -> Option<Value> {
        let reply = std::mem::take(&mut self.reply);
        let shown = if complete {
            let mut draft = self
                .draft
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            draft.read_answer(&reply)
        } else {
            reply
        };
        (!shown.is_empty()).then(|| {
            json!({"sessionUpdate":"agent_message_chunk",
                "content":{"type":"text","text":shown}})
        })
    }
}

#[cfg(test)]
#[path = "devin_editor_tests.rs"]
mod tests;
