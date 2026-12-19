use std::path::{Path, PathBuf};

use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use serde_json::Value;

use crate::agent_status::AgentHookEvent;

use super::super::terminal_startup_commands::{
    tab_agent_type, terminal_session_id, user_agent_recovery_allowed,
};
use super::{
    LocalNativeTerminalCheckpoint, bounded_file, canonical_native_id, grok_home, local_path,
};

fn same_alias<'a>(payload: &'a Value, a: &str, b: &str) -> Option<&'a str> {
    match (payload.get(a), payload.get(b)) {
        (Some(a), Some(b)) => a.as_str().filter(|v| b.as_str() == Some(v)),
        (Some(v), None) | (None, Some(v)) => v.as_str(),
        _ => None,
    }
}

/// Only the two spellings from Grok's native Hook envelope, never generic
/// thread/conversation aliases which may belong to a child or a turn.
pub(in crate::terminal_host::server) fn grok_hook_id(payload: &Value) -> Option<&str> {
    same_alias(payload, "sessionId", "session_id").filter(|id| canonical_native_id(id))
}

fn decode_group(group: &str) -> Option<PathBuf> {
    let bytes = group.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let first = (*bytes.get(i + 1)? as char).to_digit(16)?;
            let second = (*bytes.get(i + 2)? as char).to_digit(16)?;
            decoded.push((first * 16 + second) as u8);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8(decoded).ok()?))
}

fn grok_group_directory(group: &Path) -> Option<PathBuf> {
    let marker = group.join(".cwd");
    match std::fs::symlink_metadata(&marker) {
        Ok(meta)
            if meta.is_file()
                && meta.len() <= 4096
                && dunce::canonicalize(&marker).ok()? == marker =>
        {
            Some(PathBuf::from(
                String::from_utf8(bounded_file(&marker, 4097)?).ok()?.trim(),
            ))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            decode_group(group.file_name()?.to_str()?)
        }
        _ => None,
    }
}

pub(super) fn verify_grok(
    root: &Path,
    cwd: &Path,
    native: &str,
    claimed: &Path,
    unique: bool,
) -> Option<PathBuf> {
    if !canonical_native_id(native) || !local_path(claimed) {
        return None;
    }
    let sessions = root.join("sessions");
    if dunce::canonicalize(&sessions).ok()? != sessions {
        return None;
    }
    let canonical = dunce::canonicalize(claimed).ok()?;
    let session_dir = canonical.parent()?;
    let group = session_dir.parent()?;
    // Resolve every component under the same CLI home. Validate the *literal*
    // native location, not just a suffix or a title/UUID-looking candidate.
    if canonical != claimed
        || group.parent()? != sessions
        || canonical.file_name()?.to_str()? != "updates.jsonl"
        || group.join(native) != session_dir
        || !canonical.is_file()
        || dunce::canonicalize(grok_group_directory(group).filter(|path| local_path(path))?).ok()?
            != cwd
    {
        return None;
    }

    if unique {
        // The native ID selector can search across workspace groups. Never
        // offer it a duplicate ID, even when another copy is in another cwd.
        for (count, entry) in std::fs::read_dir(&sessions).ok()?.enumerate() {
            if count >= 2048 {
                return None;
            }
            let path = entry.ok()?.path();
            if path != group && path.is_dir() {
                match std::fs::symlink_metadata(path.join(native)) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    _ => return None,
                }
            }
        }
    }
    // Verify a bounded prefix of the authoritative native ACP update stream.
    // It is never returned, logged or used to reconstruct messages.
    let bytes = bounded_file(&canonical, 64 * 1024)?;
    let has_identity = bytes.split(|byte| *byte == b'\n').take(32).any(|line| {
        serde_json::from_slice::<Value>(line)
            .ok()
            .is_some_and(|row| {
                row.get("method").and_then(Value::as_str) == Some("session/update")
                    && row.pointer("/params/sessionId").and_then(Value::as_str) == Some(native)
            })
    });
    has_identity.then_some(canonical)
}

async fn grok_terminal_hook_owner(store: &RuntimeStore, event: &AgentHookEvent) -> Option<String> {
    let tab = store.find_workspace_tab(&event.tab_id).await.ok()??;
    if tab.workspace_id != event.workspace_id
        || tab.kind != "terminal"
        || tab.payload["spawnOnCreate"] != true
        || !user_agent_recovery_allowed(&tab)
        || !tab.payload["lastTerminalTabTransfer"].is_null()
        || terminal_session_id(&tab) != event.terminal_session_id
        || tab_agent_type(&tab) != Some("grok")
    {
        return None;
    }
    let workspace = store.find_workspace(&tab.workspace_id).await.ok()??;
    (workspace.status == WorkspaceStatus::Active).then_some(workspace.path)
}

/// A real native start may intentionally switch the tab to a new conversation
/// before that conversation has written its transcript. Retire the old proof,
/// but still fail closed until the new conversation itself has a checkpoint.
pub(in crate::terminal_host::server) async fn grok_terminal_hook_activation(
    store: &RuntimeStore,
    event: &AgentHookEvent,
) -> bool {
    if grok_hook_id(&event.payload).is_none() {
        return false;
    }
    let Some(cwd) = event.payload["cwd"]
        .as_str()
        .filter(|cwd| cwd.len() <= 4096 && local_path(Path::new(cwd)))
    else {
        return false;
    };
    let Some(workspace) = grok_terminal_hook_owner(store, event).await else {
        return false;
    };
    let cwd = cwd.to_owned();
    tokio::task::spawn_blocking(move || {
        dunce::canonicalize(cwd)
            .ok()
            .zip(dunce::canonicalize(workspace).ok())
            .is_some_and(|(cwd, workspace)| cwd == workspace)
    })
    .await
    .unwrap_or(false)
}

pub(in crate::terminal_host::server) async fn grok_terminal_hook_checkpoint(
    store: &RuntimeStore,
    event: &AgentHookEvent,
) -> Option<LocalNativeTerminalCheckpoint> {
    let native = grok_hook_id(&event.payload)?.to_owned();
    let transcript = same_alias(&event.payload, "transcriptPath", "transcript_path")?;
    let cwd = event.payload["cwd"].as_str()?;
    if transcript.len() > 4096
        || cwd.len() > 4096
        || !local_path(Path::new(transcript))
        || !local_path(Path::new(cwd))
    {
        return None;
    }
    let workspace = grok_terminal_hook_owner(store, event).await?;
    let cwd = PathBuf::from(cwd);
    let transcript = PathBuf::from(transcript);
    let environment = super::terminal_launch_defaults::terminal_environment().await;
    tokio::task::spawn_blocking(move || {
        let cwd = dunce::canonicalize(cwd).ok()?;
        if cwd != dunce::canonicalize(workspace).ok()? {
            return None;
        }
        let root = grok_home(&environment)?;
        if !local_path(&root) {
            return None;
        }
        // Native paths may use a platform spelling (e.g. the Windows
        // verbatim prefix); remember only the normalized canonical path.
        let canonical = dunce::canonicalize(&transcript).ok()?;
        if canonical != dunce::simplified(&transcript) {
            return None;
        }
        let path = verify_grok(&root, &cwd, &native, &canonical, false)?;
        Some(LocalNativeTerminalCheckpoint {
            transcript: path.to_str()?.to_owned(),
            cwd: cwd.to_str()?.to_owned(),
        })
    })
    .await
    .ok()
    .flatten()
}
