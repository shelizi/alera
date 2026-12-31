//! Files that come with a message of the group chat. A Bot gets them like in
//! its own chat. A worker only has its Terminal, so it reads where they are.
use super::room_requests::{check_text, stored, MAX_WORKER_TEXT_BYTES};
use super::ServerActor;
use crate::management_agent::attachments::{self, Attachment};
use crate::management_bot_instructions::conversation_folder;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::RoomAttachment;
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;

/// A network drive may not answer at all.
const LOOK_FOR: Duration = Duration::from_secs(5);

/// Files alone are a message too.
pub(super) fn check_message(id: &str, text: &str, files: &[RoomAttachment]) -> HostResult<String> {
    if files.is_empty() || !text.trim().is_empty() {
        return check_text(id, text);
    }
    check_text(id, "files").map(|_| String::new())
}

/// Stands between a message and the paths of its files.
pub(super) const FILES_FOLLOW: &str = "Attached files:";

/// What is typed into the Terminal of a worker.
pub(super) fn with_files(text: &str, files: &[RoomAttachment]) -> String {
    if files.is_empty() {
        return text.to_owned();
    }
    let mut all = text.to_owned();
    if !all.is_empty() {
        all.push_str("\n\n");
    }
    all.push_str(FILES_FOLLOW);
    for file in files {
        all.push_str(&format!("\n- {}", file.path));
    }
    all
}

pub(super) fn check_worker_text(text: &str) -> HostResult<()> {
    if text.len() > MAX_WORKER_TEXT_BYTES {
        return Err(HostError::format(
            "A message to a worker can have 4096 bytes.",
        ));
    }
    Ok(())
}

pub(super) fn for_a_bot(files: Vec<RoomAttachment>) -> Vec<Attachment> {
    let files = files.into_iter();
    files
        .map(|file| Attachment {
            id: file.id,
            name: file.name,
            path: file.path.into(),
        })
        .collect()
}

/// Where a file lies on the computer is of no use to a phone.
pub(super) fn hide_message_paths(message: &mut Value) {
    // Only what a phone may read is a file there, and the rest stays words.
    let only_readable = |files: &mut Vec<Value>| {
        files.retain(|file| file["remote"] == true);
        for file in files.iter_mut().filter_map(Value::as_object_mut) {
            file.remove("path");
            file.remove("remote");
            // A picture outside of the worktrees shows no more than its name.
            if file.get("workspaceId").is_some_and(Value::is_null) {
                file.remove("shown");
            }
        }
    };
    if let Some(files) = message.get_mut("namedFiles").and_then(Value::as_array_mut) {
        only_readable(files);
    }
    if let Some(links) = message.get_mut("fileLinks").and_then(Value::as_array_mut) {
        links.retain_mut(|link| {
            let files = link.get_mut("files").and_then(Value::as_array_mut);
            files.is_some_and(|files| {
                only_readable(files);
                !files.is_empty()
            })
        });
    }
    let files = message.get_mut("attachments").and_then(Value::as_array_mut);
    for file in files.into_iter().flatten() {
        if let Some(file) = file.as_object_mut() {
            file.remove("path");
        }
    }
}

pub(super) fn hide_paths(answer: &mut Value) {
    if let Some(message) = answer.get_mut("message") {
        hide_message_paths(message);
    }
    if let Some(messages) = answer.get_mut("messages").and_then(Value::as_array_mut) {
        messages.iter_mut().for_each(hide_message_paths);
    }
}

impl ServerActor {
    /// An upload lies in the chat of a Bot, and the message may go to another.
    pub(super) async fn room_files(
        &self,
        requested: Option<Value>,
    ) -> HostResult<Vec<RoomAttachment>> {
        let requested = requested.unwrap_or_default();
        if requested.is_null() {
            return Ok(Vec::new());
        }
        let mut known = HashSet::new();
        let chats = self.runtime_store.room_chats().await.map_err(stored)?;
        let mut places: Vec<_> = chats
            .into_iter()
            .map(|chat| {
                (
                    conversation_folder(&self.runtime_dir, &chat.chat_id),
                    chat.chat_id,
                )
            })
            .filter(|(folder, _)| known.insert(folder.clone()))
            .collect();
        // A file of this computer needs no chat.
        places.push((self.runtime_dir.join("none"), String::new()));
        let look = tokio::task::spawn_blocking(move || {
            let mut result = Err("Invalid attachment.");
            for (folder, chat) in places {
                result = attachments::resolve(&folder, &chat, &requested, true);
                if result.is_ok() {
                    break;
                }
            }
            result.map(|found| attachments::listed(&found))
        });
        let found = tokio::time::timeout(LOOK_FOR, look)
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or_else(|| HostError::state("Attachments could not be read."))?
            .map_err(HostError::format)?;
        let found: Vec<RoomAttachment> =
            serde_json::from_value(found).map_err(|_| HostError::format("Invalid attachment."))?;
        // Such a name could type keys into a Terminal.
        if found
            .iter()
            .any(|file| file.path.chars().any(char::is_control))
        {
            return Err(HostError::format("Invalid attachment."));
        }
        Ok(found)
    }

    pub(super) async fn files_of(&self, message: &str) -> anyhow::Result<Vec<RoomAttachment>> {
        let mut all = self.runtime_store.room_attachments(&[message]).await?;
        Ok(all.remove(message).unwrap_or_default())
    }
}
