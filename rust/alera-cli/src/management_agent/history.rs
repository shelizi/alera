//! What of a conversation is saved, and under which name.
use super::*;

#[derive(Clone)]
pub(super) struct SessionPersistence {
    pub(super) store: RuntimeStore,
    pub(super) id: String,
    pub(super) gate: Arc<tokio::sync::Mutex<()>>,
    pub(super) choices: Option<PathBuf>,
    pub(super) folder: PathBuf,
}

/// Persist the conversation and tool summaries. What a tool received and
/// produced is stored apart (`updates`), and nothing keeps pending permission payloads. Native replay is
/// tagged and excluded from the historical log to avoid duplicate turns.
pub(crate) fn history_event(value: &Value) -> Option<Value> {
    let mut kept = kept_event(value)?;
    // A summary is made anew, and keeps when it was said.
    if value["at"].is_u64() {
        kept["at"] = value["at"].clone();
    }
    Some(kept)
}

fn kept_event(value: &Value) -> Option<Value> {
    match value["kind"].as_str()? {
        "userPrompt"
        | own_turns::RESUMED
        | own_turns::CERTAIN
        | "promptFinished"
        | "promptRejected"
        | "turnInterrupted"
        | "omitted"
        | "managementActionResult"
        | "permissionCancelled"
        | "historyGap" => Some(value.clone()),
        "update" => {
            if value["replay"] == true {
                return None;
            }
            let update = &value["update"];
            match update["sessionUpdate"].as_str()? {
                "agent_message_chunk" | "agent_thought_chunk"
                    if update["content"]["type"] == "text" =>
                {
                    Some(
                        json!({"kind":"update","update":{"sessionUpdate":update["sessionUpdate"],"content":{"type":"text","text":update["content"]["text"].as_str()?}}}),
                    )
                }
                "tool_call" | "tool_call_update" => Some(json!({"kind":"update","update":
                    alera_core::management_tool_summary::project_tool_update(update)
                })),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(super) async fn checkpoint_history(
    shared: &Shared,
    p: &SessionPersistence,
) -> Result<bool, AcpError> {
    let _gate = p.gate.lock().await;
    let (generation, next, events) = {
        let s = state(shared);
        let known = s.kept_cursor.unwrap_or(s.cursor);
        if !s.native_bound || s.saved_cursor >= known {
            return Ok(false);
        }
        let limit = (known - s.saved_cursor).min(64) as usize;
        let page = s
            .page(s.saved_cursor, limit)
            .map_err(|_| AcpError::Storage)?;
        let next = page["nextCursor"].as_u64().ok_or(AcpError::Storage)?;
        let mut events = Vec::new();
        if page["historyGap"] == true {
            let before = page["firstCursor"]
                .as_u64()
                .ok_or(AcpError::Storage)?
                .saturating_sub(1);
            events.push(ManagementStoredEvent {
                cursor: before as i64,
                event: json!({"kind":"historyGap","reason":"liveRetentionExceeded"}),
            });
        }
        for item in page["items"].as_array().ok_or(AcpError::Storage)? {
            if let Some(event) = history_event(&item["event"]) {
                events.push(ManagementStoredEvent {
                    cursor: item["cursor"].as_i64().ok_or(AcpError::Storage)?,
                    event,
                });
            }
        }
        (s.generation.clone(), next, events)
    };
    let result = timeout(
        Duration::from_secs(5),
        p.store
            .append_management_history(&p.id, &generation, &events),
    )
    .await;
    let mut s = state(shared);
    if !matches!(result, Ok(Ok(()))) {
        s.history_error = true;
        return Err(AcpError::Storage);
    }
    s.saved_cursor = s.saved_cursor.max(next);
    s.history_error = false;
    if !events.is_empty() {
        s.announce_saved();
    }
    Ok(s.saved_cursor < s.kept_cursor.unwrap_or(s.cursor))
}

pub(super) async fn flush_history(shared: &Shared, p: &SessionPersistence) -> Result<(), AcpError> {
    // A bounded suffix, not an unbounded drain of a still-producing turn.
    for _ in 0..64 {
        if !checkpoint_history(shared, p).await? {
            return Ok(());
        }
    }
    state(shared).history_error = true;
    Err(AcpError::Storage)
}

/// The transport verifies every setup update belongs to the opened native
/// session. Bind the durable generation before accepting its first valid title.
pub(super) async fn bind_opened_management_session<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    p: &SessionPersistence,
    generation: &str,
    session: &AcpSession<R, W>,
    updates: &[Value],
) -> Result<(), AcpError> {
    let native = session.session_id().ok_or(AcpError::UnexpectedResponse)?;
    p.store
        .bind_management_native_session(
            &p.id,
            generation,
            native,
            session.capabilities.load_session,
        )
        .await
        .map_err(|_| AcpError::Storage)?;
    apply_reported_management_title(p, generation, updates).await;
    Ok(())
}

/// Metadata can arrive before session/new or session/load responds, or later
/// as a live notification. Both paths use the same bounded write, and only an
/// untouched default title for the exact generation can be replaced in SQLite.
pub(super) async fn apply_reported_management_title(
    p: &SessionPersistence,
    generation: &str,
    updates: &[Value],
) -> bool {
    let candidate = updates
        .iter()
        .filter_map(|update| {
            if update["sessionUpdate"] == "session_info_update" {
                update["title"].as_str().map(str::trim)
            } else {
                None
            }
        })
        .find(|title| {
            !title.is_empty()
                && *title != "New session"
                && title.len() <= 256
                && !title.chars().any(char::is_control)
        });
    let Some(title) = candidate else {
        return false;
    };
    // Never delay setup for multiple invalid or repeated metadata updates.
    // Failure to save optional metadata must not fail a valid conversation.
    let applied = timeout(
        Duration::from_secs(2),
        p.store
            .apply_management_agent_title(&p.id, generation, title),
    )
    .await;
    matches!(applied, Ok(Ok(true)))
}

impl ManagementAgent {
    pub async fn flush_named(&self, id: &str) -> Result<(), ManagerError> {
        let run = self.named.get(id).ok_or(ManagerError::State)?;
        if let Some(p) = &run.persistence {
            flush_history(&run.shared, p)
                .await
                .map_err(|_| ManagerError::State)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
