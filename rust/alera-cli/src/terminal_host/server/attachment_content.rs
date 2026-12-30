//! The content of a file that came with a message. A phone gets no place of a
//! file, so it names one by a reference that says nothing about the place.
//! Only what a message or a conversation really holds can be read.
use super::named_file_looks::FileLooks;
use super::room_mentioned_files::Mentions;
use super::room_requests::{parse, stored};
use super::{ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{RoomAttachment, RuntimeStore};
use base64::Engine as _;
use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::HashMap;
use std::future::Future;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tokio::sync::mpsc::UnboundedSender;

/// With base64 below the 1 MiB that one message of the relay may have.
const PART: u64 = 512 * 1024;
const MAX_FILE: u64 = 25 * 1024 * 1024;
/// A network drive may not answer at all.
const DEADLINE: Duration = Duration::from_secs(10);
const MAX_BEGUN: usize = 256;

const UNKNOWN: &str = "This file does not belong to this message or conversation.";
const GONE: &str = "This file no longer exists.";
const FOLDER: &str = "This is a folder, not a file.";
const SPECIAL: &str = "This is not an ordinary file.";
const TOO_LARGE: &str = "This file is larger than 25 MB, so it cannot be shown here.";
const CHANGED: &str = "This file changed while it was read. Open it again.";
const UNREADABLE: &str = "This file could not be read.";

#[derive(Clone, PartialEq)]
struct Look {
    size: u64,
    modified: Option<SystemTime>,
}

/// How a file looked when a client read its first part, by client and
/// reference. Forgetting one only loses the check between the parts.
#[derive(Clone, Default)]
pub(super) struct Begun(Arc<Mutex<HashMap<(u64, String), Look>>>);

impl Begun {
    fn unchanged(&self, client: u64, name: &str, offset: u64, look: &Look) -> bool {
        let mut begun = self.0.lock().unwrap_or_else(|broken| broken.into_inner());
        let key = (client, name.to_owned());
        if offset > 0 {
            return begun.get(&key).is_none_or(|first| first == look);
        }
        if begun.len() >= MAX_BEGUN {
            begun.clear();
        }
        begun.insert(key, look.clone());
        true
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    message_id: Option<String>,
    management_session_id: Option<String>,
    #[serde(rename = "ref")]
    reference: String,
    #[serde(default)]
    offset: u64,
}

/// The same file has another reference in another message or conversation.
fn reference(key: &str, scope: &str, path: &str) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC takes a key of any length");
    mac.update(scope.as_bytes());
    mac.update(&[0]);
    mac.update(path.as_bytes());
    let bytes = mac.finalize().into_bytes();
    bytes[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `files` in the form a message or the history holds them.
pub(super) fn add_references(key: &str, scope: &str, files: &mut Value) {
    for file in files.as_array_mut().into_iter().flatten() {
        if file["deleted"] == true {
            continue;
        }
        if let Some(path) = file["path"].as_str().filter(|path| !path.is_empty()) {
            file["ref"] = json!(reference(key, scope, path));
        }
    }
}

fn unreadable(error: std::io::Error) -> &'static str {
    match error.kind() {
        ErrorKind::NotFound => GONE,
        ErrorKind::UnexpectedEof => CHANGED,
        _ => UNREADABLE,
    }
}

fn read_part(
    file: &RoomAttachment,
    begun: &Begun,
    client: u64,
    request: &Request,
) -> Result<Value, &'static str> {
    // Looked at before it is opened: opening a pipe could wait forever.
    let found = std::fs::metadata(&file.path).map_err(unreadable)?;
    if found.is_dir() {
        return Err(FOLDER);
    }
    if !found.is_file() {
        return Err(SPECIAL);
    }
    let mut opened = std::fs::File::open(&file.path).map_err(unreadable)?;
    let found = opened.metadata().map_err(unreadable)?;
    let look = Look {
        size: found.len(),
        modified: found.modified().ok(),
    };
    let (size, offset) = (look.size, request.offset);
    if !begun.unchanged(client, &request.reference, offset, &look) || offset > 0 && offset >= size {
        return Err(CHANGED);
    }
    if size > MAX_FILE {
        return Err(TOO_LARGE);
    }
    let mut data = vec![0; (size - offset).min(PART) as usize];
    opened.seek(SeekFrom::Start(offset)).map_err(unreadable)?;
    opened.read_exact(&mut data).map_err(unreadable)?;
    let end = offset + data.len() as u64;
    Ok(json!({"name":file.name,"size":size,"offset":offset,
        "data":base64::engine::general_purpose::STANDARD.encode(data),
        "next":(end < size).then_some(end)}))
}

async fn recorded(
    store: &RuntimeStore,
    request: &Request,
    live: Vec<Value>,
    looks: &FileLooks,
    inbox: &UnboundedSender<ServerCommand>,
) -> HostResult<RoomAttachment> {
    let key = store.attachment_reference_key().await.map_err(stored)?;
    let (scope, files) = match (&request.message_id, &request.management_session_id) {
        (Some(message), None) => {
            let mut found = store.room_attachments(&[message]).await.map_err(stored)?;
            let mut files = found.remove(message.as_str()).unwrap_or_default();
            let wanted = |path: &str| reference(&key, message, path) == request.reference;
            if !files.iter().any(|file| wanted(&file.path)) {
                let named = store.room_messages_named(&[message]).await;
                if let Some(named) = named.map_err(stored)?.remove(message.as_str()) {
                    let all = Mentions::new(store, looks, std::slice::from_ref(&named), inbox);
                    let all = all.await?;
                    files.extend(all.readable_in(&named, wanted, inbox).await);
                }
            }
            (message, files)
        }
        (None, Some(session)) => {
            let saved = store.management_history_attachments(session).await;
            let all = live.into_iter().chain(saved.map_err(stored)?);
            // What cannot be understood is not offered for reading.
            let known = all.filter_map(|files| serde_json::from_value(files).ok());
            (
                session,
                known.flat_map(|files: Vec<RoomAttachment>| files).collect(),
            )
        }
        _ => return Err(HostError::format("Name one message or one conversation.")),
    };
    files
        .into_iter()
        .find(|file| reference(&key, scope, &file.path) == request.reference)
        .ok_or_else(|| HostError::state(UNKNOWN))
}

impl ServerActor {
    /// Checks who asks. The rest runs beside the Host.
    pub(super) async fn attachment_part(
        &self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<impl Future<Output = HostResult<Value>> + Send + 'static> {
        if request_type.starts_with("mobile.") {
            self.admit_mobile_management(client_id, request_type, payload)
                .await?;
        } else {
            self.require_desktop_app(client_id)?;
        }
        let request: Request = parse(payload)?;
        // What was just sent may not be saved yet.
        let live = request.management_session_id.as_deref();
        let live = live.map_or_else(Vec::new, |id| self.management_agent.live_attachments(id));
        let (store, begun) = (self.runtime_store.clone(), self.rooms.begun.clone());
        let (looks, inbox) = (self.rooms.files.clone(), self.inbox.clone());
        Ok(async move {
            let file = recorded(&store, &request, live, &looks, &inbox).await?;
            let path = std::path::PathBuf::from(&file.path);
            let read = move || read_part(&file, &begun, client_id, &request);
            looks
                .read(&path, DEADLINE, read)
                .await
                .unwrap_or(Err(UNREADABLE))
                .map_err(HostError::state)
        })
    }

    /// For a page of the history or of the running conversation.
    pub(super) async fn refer_to_files(&self, session: &str, page: &mut Value) -> HostResult<()> {
        let items = page.get_mut("items").and_then(Value::as_array_mut);
        let mut files: Vec<&mut Value> = items
            .into_iter()
            .flatten()
            .filter_map(|item| item.get_mut("event")?.get_mut("attachments"))
            .collect();
        if !files.is_empty() {
            let key = self.runtime_store.attachment_reference_key().await;
            let key = key.map_err(stored)?;
            for files in &mut files {
                add_references(&key, session, files);
            }
        }
        Ok(())
    }
}
