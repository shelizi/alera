//! Secret-free, identity-checked Host Tab pin metadata. Never owns a PTY.
use crate::terminal::{RegisteredHostWorkspace, TerminalSession, TerminalTabContextTarget};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::io::{self, ErrorKind};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostTabPinSnapshot {
    pub workspace_id: String,
    pub id: String,
    pub updated_at: String,
    pub pinned: bool,
    pub terminal_session_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub manual_title: bool,
    #[serde(default)]
    pub title_generation: Option<HostTitleGenerationSnapshot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HostTitleGenerationStatus {
    Idle,
    Generating,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostTitleGenerationSnapshot {
    pub guard: String,
    pub generated: bool,
    pub status: HostTitleGenerationStatus,
}

impl HostTitleGenerationSnapshot {
    pub fn valid(&self) -> bool {
        self.guard.len() == 64 && self.guard.bytes().all(|byte| byte.is_ascii_hexdigit())
    }

    pub fn pending(&self) -> bool {
        self.status == HostTitleGenerationStatus::Generating
    }

    pub fn menu_label(&self) -> &'static str {
        if self.pending() {
            "Generating title..."
        } else if self.generated {
            "Regenerate Title"
        } else {
            "Generate Title"
        }
    }

    pub fn status_label(&self) -> Option<&'static str> {
        match self.status {
            HostTitleGenerationStatus::Generating => Some("Generating title..."),
            HostTitleGenerationStatus::Failed => Some("Title generation failed"),
            HostTitleGenerationStatus::Idle => None,
        }
    }
}

impl HostTabPinSnapshot {
    /// Whether the user gave the tab a name, which no work changes.
    pub fn named_by_user(&self) -> bool {
        let generated = self.title_generation.as_ref().map(|state| state.generated);
        self.manual_title && generated == Some(false)
    }

    pub fn matches_session(&self, session: &TerminalSession) -> bool {
        self.workspace_id == session.workspace_id
            && self.id == session.tab_id
            && self.terminal_session_id.as_deref() == Some(session.handle.as_str())
    }

    pub fn matches_target(&self, target: &TerminalTabContextTarget) -> bool {
        self.workspace_id == target.workspace_id()
            && self.id == target.tab_id()
            && self.terminal_session_id.as_deref() == Some(target.handle.as_str())
    }

    fn valid(&self) -> bool {
        let safe = |value: &str| {
            !value.is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
        };
        safe(&self.workspace_id)
            && safe(&self.id)
            && self.terminal_session_id.as_deref().is_none_or(safe)
            && (16..=64).contains(&self.updated_at.len())
            && self.updated_at.is_ascii()
            && self.updated_at.contains('T')
            && self.title.as_deref().is_none_or(valid_host_title)
            && (!self.manual_title || self.title.is_some())
            && self.title_generation.as_ref().is_none_or(|generation| {
                self.title.is_some() && self.terminal_session_id.is_some() && generation.valid()
            })
    }
}

pub fn valid_host_title(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

pub fn parse_title_readback(
    value: &Value,
    original: &HostTabPinSnapshot,
    title: &str,
) -> io::Result<HostTabPinSnapshot> {
    let next = parse_pin_readback(value, original, original.pinned)?;
    if next.title.as_deref() != Some(title.trim()) || !next.manual_title {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Host title readback mismatch",
        ));
    }
    Ok(next)
}

/// The queue response is not a generated title. Only accept an exact
/// owner and a new Host generation guard with a generating status.
pub fn parse_title_generation_readback(
    value: &Value,
    original: &HostTabPinSnapshot,
) -> io::Result<HostTabPinSnapshot> {
    let next: HostTabPinSnapshot = serde_json::from_value(value.clone())
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
    let valid_generation = original
        .title_generation
        .as_ref()
        .zip(next.title_generation.as_ref())
        .is_some_and(|(before, after)| {
            !before.pending() && after.pending() && after.guard != before.guard
        });
    if !next.valid()
        || !valid_generation
        || next.workspace_id != original.workspace_id
        || next.id != original.id
        || next.terminal_session_id != original.terminal_session_id
        || next.title != original.title
        || next.manual_title != original.manual_title
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Host title generation readback mismatch",
        ));
    }
    Ok(next)
}

pub fn parse_pin_snapshot(value: &Value, workspace: &str) -> io::Result<Vec<HostTabPinSnapshot>> {
    let items = value
        .as_array()
        .filter(|items| items.len() <= 256)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Invalid Host pin list"))?;
    let mut seen = HashSet::new();
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let pin: HostTabPinSnapshot = serde_json::from_value(item.clone())
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        if !pin.valid() || pin.workspace_id != workspace || !seen.insert(pin.id.clone()) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Host pin has invalid or duplicate identity",
            ));
        }
        result.push(pin);
    }
    Ok(result)
}

/// Query the active root plus other registered Host workspaces that own an
/// attached Native Terminal/Agent preview. A Host session's workspace ID
/// alone is not authorization to query an unregistered or recycled owner.
/// Keep first-seen order so root remains first, and never duplicate queries.
pub fn host_pin_query_workspaces(
    root_workspace: Option<&str>,
    attached_workspace_ids: &[String],
    registered: &[RegisteredHostWorkspace],
) -> Vec<String> {
    let allowed: HashSet<&str> = registered.iter().map(|item| item.id.as_str()).collect();
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for id in root_workspace
        .into_iter()
        .chain(attached_workspace_ids.iter().map(String::as_str))
    {
        if allowed.contains(id) && seen.insert(id) {
            result.push(id.to_owned());
        }
    }
    result
}

/// A late-attached Host tab might appear while an asynchronous pin refresh
/// is in flight. An unqueried registered owner needs a follow-up refresh,
/// never an assumed false pin from the previous scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostPinOwnerCoverage {
    Queried,
    RegisteredButUnqueried,
    Unregistered,
}

pub fn host_pin_owner_coverage(
    workspace_id: &str,
    queried: &[String],
    registered: &[RegisteredHostWorkspace],
) -> HostPinOwnerCoverage {
    if queried.iter().any(|id| id == workspace_id) {
        HostPinOwnerCoverage::Queried
    } else if registered.iter().any(|item| item.id == workspace_id) {
        HostPinOwnerCoverage::RegisteredButUnqueried
    } else {
        HostPinOwnerCoverage::Unregistered
    }
}

pub fn parse_pin_readback(
    value: &Value,
    original: &HostTabPinSnapshot,
    next: bool,
) -> io::Result<HostTabPinSnapshot> {
    let pin: HostTabPinSnapshot = serde_json::from_value(value.clone())
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
    if !pin.valid()
        || pin.workspace_id != original.workspace_id
        || pin.id != original.id
        || pin.terminal_session_id != original.terminal_session_id
        || pin.pinned != next
        || pin.updated_at == original.updated_at
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Host pin readback mismatch",
        ));
    }
    Ok(pin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pin_refresh_includes_registered_attached_workspaces_without_trusting_unknown_ids() {
        let registered = [
            RegisteredHostWorkspace {
                id: "root".into(),
                path: "C:/root".into(),
            },
            RegisteredHostWorkspace {
                id: "attached".into(),
                path: "C:/other".into(),
            },
        ];
        let observed = vec![
            "attached".to_owned(),
            "attached".to_owned(),
            "unknown".to_owned(),
            "root".to_owned(),
        ];
        assert_eq!(
            host_pin_query_workspaces(Some("root"), &observed, &registered),
            ["root", "attached"]
        );
        assert_eq!(
            host_pin_query_workspaces(None, &observed, &registered),
            ["attached", "root"]
        );
        assert!(
            host_pin_query_workspaces(Some("unregistered"), &["unknown".into()], &registered)
                .is_empty()
        );
    }

    #[test]
    fn mid_refresh_registered_attachment_requires_catchup_instead_of_false_unpin() {
        let registered = [
            RegisteredHostWorkspace {
                id: "root".into(),
                path: "C:/root".into(),
            },
            RegisteredHostWorkspace {
                id: "newly-attached".into(),
                path: "C:/attached".into(),
            },
        ];
        let old_scope = vec!["root".into()];
        assert_eq!(
            host_pin_owner_coverage("root", &old_scope, &registered),
            HostPinOwnerCoverage::Queried
        );
        assert_eq!(
            host_pin_owner_coverage("newly-attached", &old_scope, &registered),
            HostPinOwnerCoverage::RegisteredButUnqueried,
            "newly attached tabs must not be marked unpinned from old scoped replies"
        );
        assert_eq!(
            host_pin_owner_coverage("unknown", &old_scope, &registered),
            HostPinOwnerCoverage::Unregistered,
            "an unregistered workspace must never authorize another Host query"
        );
    }

    #[test]
    fn only_secret_free_workspace_scoped_pin_snapshots_are_accepted() {
        let item = json!({"workspaceId":"ws","id":"tab",
            "updatedAt":"2026-11-09T14:00:00.000Z",
            "pinned":true,"terminalSessionId":"pty-1"});
        assert!(parse_pin_snapshot(&json!([item.clone()]), "ws").is_ok());
        assert!(parse_pin_snapshot(&json!([item.clone()]), "other").is_err());
        assert!(parse_pin_snapshot(&json!([item.clone(), item.clone()]), "ws").is_err());
        let mut unsafe_item = item.clone();
        unsafe_item["payload"] = json!({"initialCommand":"sensitive"});
        assert!(parse_pin_snapshot(&json!([unsafe_item]), "ws").is_err());
        let session = TerminalSession {
            handle: "pty-1".into(),
            workspace_id: "ws".into(),
            tab_id: "tab".into(),
            running: true,
            agent_type: Some("Codex".into()),
            agent_state: None,
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: None,
            agent_context: None,
            builtin_mcp_status: None,
            shell_family: None,
            awaits_confirmation: false,
            display_agent_type: None,
        };
        let pin = parse_pin_snapshot(&json!([item]), "ws").unwrap().remove(0);
        assert!(pin.matches_session(&session));
        assert!(!pin.matches_session(&TerminalSession {
            handle: "recycled".into(),
            ..session
        }));
    }

    #[test]
    fn title_generation_metadata_validates_exact_queue_readback_and_retry_labels() {
        let row = json!({"workspaceId":"ws","id":"tab","updatedAt":"2026-11-09T14:00:00.000Z",
            "pinned":false,"terminalSessionId":"pty-1","title":"Before","manualTitle":false,
            "titleGeneration":{"guard":"a".repeat(64),"generated":false,"status":"idle"}});
        let original = parse_pin_snapshot(&json!([row.clone()]), "ws")
            .unwrap()
            .remove(0);
        assert_eq!(
            original.title_generation.as_ref().unwrap().menu_label(),
            "Generate Title"
        );
        let mut next = row.clone();
        next["titleGeneration"]["guard"] = json!("b".repeat(64));
        next["titleGeneration"]["status"] = json!("generating");
        let accepted = parse_title_generation_readback(&next, &original).unwrap();
        assert_eq!(
            accepted.title_generation.as_ref().unwrap().menu_label(),
            "Generating title..."
        );
        assert!(accepted.title_generation.as_ref().unwrap().pending());
        assert!(parse_title_generation_readback(&next, &accepted).is_err());
        let mut bad = next.clone();
        bad["terminalSessionId"] = json!("other");
        assert!(parse_title_generation_readback(&bad, &original).is_err());
        bad = next.clone();
        bad["title"] = json!("Unexpected replacement");
        assert!(parse_title_generation_readback(&bad, &original).is_err());
        bad = next.clone();
        bad["titleGeneration"]["guard"] = json!("a".repeat(64));
        assert!(parse_title_generation_readback(&bad, &original).is_err());
        bad = next.clone();
        bad["titleGeneration"]["guard"] = json!("not-a-guard");
        assert!(parse_pin_snapshot(&json!([bad]), "ws").is_err());
        next["titleGeneration"]["status"] = json!("failed");
        next["titleGeneration"]["generated"] = json!(true);
        let failed = parse_pin_snapshot(&json!([next.clone()]), "ws")
            .unwrap()
            .remove(0);
        assert_eq!(
            failed.title_generation.as_ref().unwrap().menu_label(),
            "Regenerate Title"
        );
        assert_eq!(
            failed.title_generation.as_ref().unwrap().status_label(),
            Some("Title generation failed")
        );
        assert!(!failed.named_by_user());
        next["manualTitle"] = json!(true);
        let named =
            |row: &Value| parse_pin_snapshot(&json!([row]), "ws").unwrap()[0].named_by_user();
        assert!(!named(&next), "Alera gave it the name");
        next["titleGeneration"]["generated"] = json!(false);
        assert!(named(&next));
        next["titleGeneration"]["secret"] = json!("not-a-projection");
        assert!(parse_pin_snapshot(&json!([next]), "ws").is_err());
    }

    #[test]
    fn optional_title_metadata_is_bounded_and_exact_on_readback() {
        let original = parse_pin_snapshot(
            &json!([{"workspaceId":"ws","id":"tab",
            "updatedAt":"2026-11-09T14:00:00.000Z","pinned":false,
            "terminalSessionId":"pty-1","title":"Before","manualTitle":false}]),
            "ws",
        )
        .unwrap()
        .remove(0);
        let next = json!({"workspaceId":"ws","id":"tab","updatedAt":"2026-11-09T14:00:00.001Z",
            "pinned":false,"terminalSessionId":"pty-1","title":"New title","manualTitle":true});
        assert!(parse_title_readback(&next, &original, " New title ").is_ok());
        assert!(parse_title_readback(&next, &original, "Other title").is_err());
        let mut wrong = next.clone();
        wrong["terminalSessionId"] = json!("recycled");
        assert!(parse_title_readback(&wrong, &original, "New title").is_err());
        wrong = next.clone();
        wrong["manualTitle"] = json!(false);
        assert!(parse_title_readback(&wrong, &original, "New title").is_err());
        wrong = next.clone();
        wrong["title"] = json!("x".repeat(513));
        assert!(parse_pin_snapshot(&json!([wrong]), "ws").is_err());
        let old = json!([{"workspaceId":"ws","id":"tab","updatedAt":"2026-11-09T14:00:00.000Z",
            "pinned":false,"terminalSessionId":"pty-1"}]);
        assert_eq!(parse_pin_snapshot(&old, "ws").unwrap()[0].title, None);
    }

    #[test]
    fn pin_readback_refuses_stale_revision_or_recycled_session() {
        let old = parse_pin_snapshot(
            &json!([{"workspaceId":"ws","id":"tab",
            "updatedAt":"2026-11-09T14:00:00.000Z",
            "pinned":false,"terminalSessionId":"pty-1"}]),
            "ws",
        )
        .unwrap()
        .remove(0);
        let next = json!({"workspaceId":"ws","id":"tab",
            "updatedAt":"2026-11-09T14:00:00.001Z",
            "pinned":true,"terminalSessionId":"pty-1"});
        assert!(parse_pin_readback(&next, &old, true).is_ok());
        let mut stale = next.clone();
        stale["updatedAt"] = json!(old.updated_at);
        assert!(parse_pin_readback(&stale, &old, true).is_err());
        let mut recycled = next;
        recycled["terminalSessionId"] = json!("pty-2");
        assert!(parse_pin_readback(&recycled, &old, true).is_err());
    }
}
