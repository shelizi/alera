//! Native GPUI terminal session explorer and explicitly requested input.
//! Terminal process, PTY, authentication and session lifetime remain owned by
//! the existing Alera Runtime Host; this frontend uses CLI --no-start only.
use crate::runtime_bridge::RuntimeCliBridge;
use crate::session::TerminalLayout;
use crate::terminal_output_budget::TerminalParseBudget;
use crate::vt_screen::{VtScreen, DEFAULT_SCROLLBACK_LINES};
#[path = "terminal_viewport.rs"]
mod terminal_viewport;
#[path = "terminal_text_anchor.rs"]
mod terminal_text_anchor;
#[path = "terminal_selection.rs"]
mod terminal_selection;
pub use terminal_selection::TerminalLineSelection;
pub use terminal_viewport::{
    estimate_terminal_viewport, estimate_terminal_viewport_with_appearance,
    estimate_terminal_viewport_with_cell_metrics, estimate_terminal_viewport_with_line_height,
    terminal_ime_anchor_px, terminal_ime_anchor_with_appearance, terminal_ime_anchor_with_cell_metrics,
    terminal_ime_anchor_with_top_inset,
    terminal_ime_anchor_with_line_height, terminal_theme_from_shared, TerminalAutoResizeGate,
    TerminalGridAppearance, TerminalViewportProposal, TERMINAL_PADDING_X, TERMINAL_PADDING_Y,
};
use serde_json::Value;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// A 1.5s / 8 KiB polling budget throttled busy terminals to roughly 5 KiB/s.
// Stay within the existing Host 64 KiB read window and bounded local screen.
pub const TERMINAL_READ_BYTES: u64 = 64 * 1024;
pub const MAX_TERMINALS: usize = 128;
/// The Host session list is global. It is not a view of the open workspace.
pub const HOST_SESSION_LIST_SCOPE: &str =
    "Existing Host sessions · all workspaces · input only to selected session";
pub const MAX_OPEN_TABS: usize = MAX_TERMINALS;
#[path = "terminal_transcript_history.rs"]
mod transcript_history;
pub use transcript_history::{transcript_byte_budget, TranscriptPage, TranscriptPageMove, TRANSCRIPT_PAGE_BYTES};
use transcript_history::TranscriptHistory;
#[cfg(test)]
use transcript_history::{MAX_TRANSCRIPT_BYTES, MIN_TRANSCRIPT_BYTES};
#[path = "terminal_commands.rs"]
mod terminal_commands;
pub use terminal_commands::*;
#[path = "terminal_key_encoding.rs"]
mod terminal_key_encoding;
pub use terminal_key_encoding::*;
#[path = "terminal_poll_cadence.rs"]
mod terminal_poll_cadence;
pub use terminal_poll_cadence::*;
#[path = "terminal_dock.rs"]
mod terminal_dock;
pub use terminal_dock::*;

const MAX_HOST_WORKSPACES: usize = 256;
const MAX_HOST_PATH_BYTES: usize = 4096;

/// Host-confirmed Agent Hook status. This is independent of the PTY process
/// running flag: a live session may be waiting for user approval, blocked, or
/// finished with the current turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentActivityState {
    Working,
    Waiting,
    Blocked,
    Done,
}

impl AgentActivityState {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "working" => Some(Self::Working),
            "waiting" => Some(Self::Waiting),
            "blocked" => Some(Self::Blocked),
            "done" => Some(Self::Done),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Blocked => "blocked",
            Self::Done => "done",
        }
    }
}

/// Bounded text derived from an authenticated Host Agent presence snapshot.
/// Unlike status-only push events, this is never forwarded to the PTY sidecar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentContextOverview {
    pub goal: String,
    pub progress: String,
    pub timeline: Vec<AgentContextMilestone>,
    pub conversation_id: String,
    pub has_report: bool,
    pub is_summary: bool,
    pub overall_summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentContextMilestone {
    pub kind: String,
    pub text: String,
    pub at: String,
    pub is_summary: bool,
}

impl AgentContextOverview {
    fn text(value: Option<&Value>, max: usize) -> String {
        value
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .filter(|ch| !ch.is_control())
            .take(max)
            .collect::<String>()
            .trim()
            .to_owned()
    }

    pub fn parse(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let goal = Self::text(object.get("goal"), 600);
        let summary = Self::text(object.get("reportSummary"), 420);
        let is_summary = !summary.is_empty();
        let progress = if is_summary { summary.clone() } else { Self::text(object.get("progress"), 420) };
        let has_report = !progress.is_empty();
        let mut first_report = true;
        let timeline = object
            .get("timeline")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .take(16)
            .filter_map(|item| {
                let kind = item.get("kind")?.as_str()?;
                if !matches!(kind, "goal" | "instruction" | "report") {
                    return None;
                }
                let at = item.get("at")?.as_str()?;
                if at.len() > 64 || agent_host_utc_time_key(at).is_none() {
                    return None;
                }
                let (text, event_is_summary) = if kind == "report" {
                    let event_summary = Self::text(item.get("summary"), 420);
                    let event_summary = if first_report && event_summary.is_empty() {
                        summary.clone()
                    } else {
                        event_summary
                    };
                    first_report = false;
                    if event_summary.is_empty() {
                        (Self::text(item.get("text"), 260), false)
                    } else {
                        (event_summary, true)
                    }
                } else {
                    (Self::text(item.get("text"), 120), false)
                };
                if kind != "report" && text.is_empty() {
                    return None;
                }
                Some(AgentContextMilestone {
                    kind: kind.to_owned(),
                    text,
                    at: at.to_owned(),
                    is_summary: event_is_summary,
                })
            })
            .collect::<Vec<_>>();
        if goal.is_empty() && !has_report && timeline.is_empty() {
            return None;
        }
        Some(Self {
            goal,
            progress,
            timeline,
            conversation_id: Self::text(object.get("conversationId"), 128),
            has_report,
            is_summary,
            overall_summary: Self::text(object.get("overallSummary"), 1000),
        })
    }
}

#[cfg(test)]
mod agent_context_overview_tests {
    use super::*;

    #[test]
    fn only_a_verified_running_agent_receives_bounded_context() {
        let long = "任".repeat(900);
        let at = "2026-11-21T12:00:00+00:00";
        let value = serde_json::json!({
            "items": [
                {
                    "handle": "pty-one", "workspaceId": "ws-one",
                    "tabId": "tab-one", "running": true,
                    "agentType": "claude", "agentState": "working",
                    "contextOverview": {
                        "goal": long, "progress": "設定功能對齊中",
                        "timeline": [
                            {"kind":"report", "text":"已補設定驗證", "at":at},
                            {"kind":"toolInput", "text":"SECRET", "at":at},
                            {"kind":"instruction", "text":"補齊 UI", "at":"invalid"},
                        ]
                    }
                },
                {
                    "handle": "pty-two", "workspaceId":"ws-two",
                    "tabId":"tab-two", "running": false,
                    "agentType": "claude", "agentState":"done",
                    "contextOverview": {"goal":"SHOULD NOT DISPLAY"}
                },
                {
                    "handle": "pty-three", "workspaceId":"ws-three",
                    "tabId":"tab-three", "running":true,
                    "agentType":null, "agentState":null,
                    "contextOverview": {"goal":"SHOULD NOT DISPLAY"}
                }
            ]
        });
        let sessions = parse_terminal_list(&value).unwrap();
        let context = sessions[0].agent_context.as_ref().unwrap();
        // The expanded goal preview deliberately retains up to 600 Unicode
        // scalars; it must still reject longer or unverified context.
        assert_eq!(context.goal.chars().count(), 600);
        assert_eq!(context.goal, long.chars().take(600).collect::<String>());
        assert_eq!(context.progress, "設定功能對齊中");
        assert!(!context.is_summary);
        assert!(context.has_report);
        assert_eq!(context.timeline.len(), 1);
        assert_eq!(context.timeline[0].text, "已補設定驗證");
        assert!(!context.timeline[0].is_summary);
        assert!(sessions[1].agent_context.is_none());
        assert!(sessions[2].agent_context.is_none());
    }

    #[test]
    fn host_context_delivers_evolving_goal_and_two_model_reports_to_right_sidebar() {
        let at = "2026-11-22T08:00:00+00:00";
        let newer = "2026-11-22T09:00:00+00:00";
        let reply = serde_json::json!({
            "items": [{
                "handle":"active-agent","workspaceId":"project-worktree",
                "tabId":"agent-tab","running":true,"agentType":"codex",
                "agentState":"done",
                "contextOverview":{
                    "goal":"修正 Agent Context｜目前重點：顯示完成回覆與最新匯報",
                    "progress":"已加入回覆摘要與時間線，測試通過",
                    "reportSummary":"完成摘要與時間線，測試通過",
                    "overallSummary":"跨輪次整體進度",
                    "initialGoal":"修正 Agent Context",
                    "currentFocus":"顯示完成回覆與最新匯報",
                    "timeline":[
                        {"kind":"report","text":"已加入回覆摘要與時間線，測試通過","at":newer},
                        {"kind":"instruction","text":"顯示完成回覆與最新匯報","at":newer},
                        {"kind":"report","text":"第一輪原始回覆","summary":"第一輪已完成","at":at},
                        {"kind":"toolInput","text":"PRIVATE TOOL OUTPUT","at":at}
                    ]
                }
            }]
        });
        let sessions = parse_terminal_list(&reply).unwrap();
        let context = sessions[0].agent_context.as_ref().unwrap();
        assert!(context.goal.contains("目前重點"));
        assert_eq!(context.progress, "完成摘要與時間線，測試通過");
        assert!(context.is_summary);
        assert!(context.timeline[0].is_summary);
        assert_eq!(context.overall_summary, "跨輪次整體進度");
        assert_eq!(context.timeline.len(), 3);
        assert_eq!(context.timeline[0].kind, "report");
        assert_eq!(context.timeline[2].text, "第一輪已完成");
        assert!(!context
            .timeline
            .iter()
            .any(|event| event.text.contains("PRIVATE")));
    }

    #[test]
    fn malformed_context_is_treated_as_unavailable() {
        assert!(AgentContextOverview::parse(&serde_json::json!(null)).is_none());
        assert!(AgentContextOverview::parse(&serde_json::json!({"timeline":[]})).is_none());
    }
}

/// Sanitized, status-only Host push. No Prompt, tool input, tokens or PTY
/// bytes cross this model. Exact Host identities prevent recycled-handle
/// events from changing a different Agent Tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentPresenceChange {
    pub session_id: String,
    pub workspace_id: String,
    pub tab_id: String,
    pub agent_type: Option<String>,
    pub state: Option<AgentActivityState>,
    pub state_started_at: String,
    pub updated_at: String,
    pub interrupted: bool,
    /// Non-sensitive invalidation bit. Private Context text never crosses status stream.
    pub context_changed: bool,
    pub removed: bool,
}

/// All Host Agent timestamps are UTC; the Host JSON encoder may choose Z
/// while the delta encoder emits +00:00. Canonicalize fractional seconds so
/// lexicographic ordering means chronological ordering in UTC.
pub(crate) fn agent_host_utc_time_key(raw: &str) -> Option<String> {
    let trimmed = raw
        .strip_suffix('Z')
        .or_else(|| raw.strip_suffix("+00:00"))?;
    let (seconds, fraction) = trimmed.split_once('.').unwrap_or((trimmed, ""));
    let bytes = seconds.as_bytes();
    if bytes.len() != 19
        || !bytes.iter().enumerate().all(|(i, byte)| match i {
            4 | 7 => *byte == b'-',
            10 => *byte == b'T',
            13 | 16 => *byte == b':',
            _ => byte.is_ascii_digit(),
        })
        || fraction.len() > 9
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(format!("{seconds}.{fraction:0<9}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalSession {
    pub handle: String,
    pub workspace_id: String,
    pub tab_id: String,
    pub running: bool,
    pub agent_type: Option<String>,
    /// None means unconfirmed/unknown, never implicitly 'working'.
    pub agent_state: Option<AgentActivityState>,
    pub interrupted: bool,
    /// Host revision of the current state. Used to reject stale async lists.
    pub agent_state_started_at: Option<String>,
    pub agent_updated_at: Option<String>,
    pub agent_context: Option<AgentContextOverview>,
    /// Confirmed by the current Host inventory; missing on older Hosts.
    pub builtin_mcp_status: Option<String>,
    /// Host launch or process identity, for icons only. It can precede the
    /// first Hook, so it never authorizes navigation, input or notifications.
    pub display_agent_type: Option<String>,
    /// Quoting of the launched shell; missing when the Host does not know it.
    pub shell_family: Option<String>,
    /// An open question card of the group chat points to this Agent.
    pub awaits_confirmation: bool,
}

impl TerminalSession {
    /// The state to show. An Agent with an open card waits for the user, even
    /// after its turn ended. Notifications keep the Hook state.
    pub fn shown_state(&self) -> Option<AgentActivityState> {
        if self.awaits_confirmation && self.agent_state != Some(AgentActivityState::Blocked) {
            Some(AgentActivityState::Waiting)
        } else {
            self.agent_state
        }
    }

    pub fn shown_interrupted(&self) -> bool {
        self.interrupted && !self.awaits_confirmation
    }

    /// The shell quoting for a path dropped on this terminal. None while an
    /// Agent reads the text, which keeps the format Agents already get.
    pub fn path_shell(&self) -> Option<&str> {
        if self.agent_type.is_some() || self.display_agent_type.is_some() {
            return None;
        }
        self.shell_family.as_deref()
    }

    /// The Agent to draw for this live PTY. Older Hosts only send agentType.
    pub fn display_agent(&self) -> Option<&str> {
        self.display_agent_type
            .as_deref()
            .or(self.agent_type.as_deref())
            .filter(|agent| self.running && !agent.trim().is_empty())
    }

    pub fn label(&self) -> String {
        let name = self.agent_type.as_deref().unwrap_or("Terminal");
        let state = if self.running { "●" } else { "○" };
        let activity = self
            .agent_state
            .map(|state| {
                if state == AgentActivityState::Done && self.interrupted {
                    " · interrupted"
                } else {
                    match state {
                        AgentActivityState::Working => " · working",
                        AgentActivityState::Waiting => " · waiting",
                        AgentActivityState::Blocked => " · blocked",
                        AgentActivityState::Done => " · done",
                    }
                }
            })
            .unwrap_or("");
        format!("{state} {name}{activity} · {}", self.handle)
    }

    /// Menu snapshots must not attach a recycled handle to the wrong Host
    /// workspace/tab. A valid snapshot and the latest authenticated list
    /// must agree on all three identifiers and both be running.
    pub fn matches_running_identity(&self, current: &TerminalSession) -> bool {
        self.running
            && current.running
            && self.handle == current.handle
            && self.workspace_id == current.workspace_id
            && self.tab_id == current.tab_id
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalChunk {
    pub handle: String,
    pub cursor: u64,
    pub next_cursor: u64,
    pub truncated: bool,
    pub running: bool,
    pub text: String,
}

/// A workspace already registered with the running Runtime Host. `id` is the
/// Host-assigned identifier accepted by `terminal create`; `path` is the
/// workspace root reported by the Host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredHostWorkspace {
    pub id: String,
    pub path: PathBuf,
}

/// Identity returned after the Host creates a terminal tab inside a registered
/// workspace. `handle` is the session id used by terminal list/read/write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedHostTerminal {
    pub handle: String,
    pub workspace_id: String,
    pub tab_id: String,
}

impl CreatedHostTerminal {
    /// A Host creation reply is not sufficient to attach to a PTY: the next
    /// authenticated session list must corroborate all three identities.
    pub fn matches_live_session(&self, session: &TerminalSession) -> bool {
        session.running
            && session.handle == self.handle
            && session.workspace_id == self.workspace_id
            && session.tab_id == self.tab_id
    }

    /// A typed direct Agent create reply has already verified the persisted
    /// executable and adapter. Hook presence can arrive later; conflicting
    /// adapter reports, stopped sessions and recycled handles fail closed.
    pub fn matches_host_verified_agent_session(
        &self,
        session: &TerminalSession,
        expected_agent: &str,
    ) -> bool {
        self.matches_live_session(session)
            && session.agent_type.as_deref().is_none_or(|reported| reported == expected_agent)
    }
}

pub fn parse_terminal_list(value: &Value) -> io::Result<Vec<TerminalSession>> {
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("CLI terminal list has no items"))?;
    if items.len() > MAX_TERMINALS {
        return Err(invalid("Too many terminal sessions for preview"));
    }
    let mut sessions = Vec::with_capacity(items.len());
    for item in items {
        let handle = item
            .get("handle")
            .and_then(Value::as_str)
            .filter(|handle| valid_handle(handle))
            .ok_or_else(|| invalid("Terminal session has invalid handle"))?;
        let workspace_id = item
            .get("workspaceId")
            .and_then(Value::as_str)
            .filter(|id| valid_host_id(id))
            .ok_or_else(|| invalid("Terminal session has no workspaceId"))?;
        let tab_id = item
            .get("tabId")
            .and_then(Value::as_str)
            .filter(|id| valid_host_id(id))
            .ok_or_else(|| invalid("Terminal session has no tabId"))?;
        let running = item
            .get("running")
            .and_then(Value::as_bool)
            .ok_or_else(|| invalid("Terminal session has no running state"))?;
        let agent_type = item
            .get("agentType")
            .and_then(Value::as_str)
            .filter(|agent| agent.len() <= 64)
            // Taken over from an earlier Host and silent since. It is listed
            // without a state, like the Agents page of the phone does.
            .or_else(|| {
                item.get("unreportedAgentType")
                    .and_then(Value::as_str)
                    .filter(|agent| running && !agent.trim().is_empty() && agent.len() <= 64)
            })
            .map(ToString::to_string);
        // The status is trustworthy only for a live, positively identified
        // Agent. A plain Terminal or stopped PTY has no current Hook state.
        let agent_state = (running && agent_type.is_some())
            .then(|| item.get("agentState").and_then(Value::as_str))
            .flatten()
            .and_then(AgentActivityState::parse);
        let interrupted = agent_state == Some(AgentActivityState::Done)
            && item.get("interrupted").and_then(Value::as_bool) == Some(true);
        let agent_state_started_at = agent_state.and_then(|_| {
            item.get("stateStartedAt")
                .and_then(Value::as_str)
                .filter(|value| agent_host_utc_time_key(value).is_some())
                .map(str::to_string)
        });
        let agent_updated_at = agent_state.and_then(|_| {
            item.get("updatedAt")
                .and_then(Value::as_str)
                .filter(|value| agent_host_utc_time_key(value).is_some())
                .map(str::to_string)
        });
        if sessions
            .iter()
            .any(|session: &TerminalSession| session.handle == handle)
        {
            return Err(invalid("Duplicate terminal session handle"));
        }
        let awaits_confirmation = running
            && agent_type.is_some()
            && item.get("awaitsConfirmation").and_then(Value::as_bool) == Some(true);
        let agent_context = if running && agent_type.is_some() {
            item.get("contextOverview")
                .and_then(AgentContextOverview::parse)
        } else {
            None
        };
        sessions.push(TerminalSession {
            handle: handle.to_string(),
            workspace_id: workspace_id.to_string(),
            tab_id: tab_id.to_string(),
            running,
            agent_type,
            agent_state,
            interrupted,
            agent_state_started_at,
            agent_updated_at,
            agent_context,
            awaits_confirmation,
            display_agent_type: running
                .then(|| item.get("displayAgentType").and_then(Value::as_str))
                .flatten()
                .filter(|agent| !agent.trim().is_empty() && agent.len() <= 64)
                .map(str::to_owned),
            shell_family: running
                .then(|| item.get("shellFamily").and_then(Value::as_str))
                .flatten()
                .filter(|family| matches!(*family, "cmd" | "powershell" | "posix"))
                .map(str::to_owned),
            builtin_mcp_status: running
                .then(|| item.get("builtinMcpStatus").and_then(Value::as_str))
                .flatten()
                .filter(|status| {
                    matches!(
                        *status,
                        "connected"
                            | "awaiting_discovery"
                            | "disconnected"
                            | "disabled"
                            | "not_injected"
                            | "setting_unavailable"
                            | "unsupported"
                    )
                })
                .map(str::to_owned),
        });
    }
    Ok(sessions)
}

pub fn parse_terminal_chunk(value: &Value, expected_handle: &str) -> io::Result<TerminalChunk> {
    let handle = value
        .get("handle")
        .and_then(Value::as_str)
        .filter(|handle| *handle == expected_handle)
        .ok_or_else(|| invalid("CLI terminal output handle mismatch"))?;
    let cursor = value
        .get("cursor")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid("CLI terminal output missing cursor"))?;
    let next_cursor = value
        .get("nextCursor")
        .and_then(Value::as_u64)
        .filter(|next| *next >= cursor)
        .ok_or_else(|| invalid("CLI terminal output cursor went backwards"))?;
    let text = value
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| text.len() <= (TERMINAL_READ_BYTES as usize + 64))
        .ok_or_else(|| invalid("CLI terminal text missing or exceeds preview limit"))?;
    let truncated = value
        .get("truncated")
        .and_then(Value::as_bool)
        .ok_or_else(|| invalid("CLI terminal output missing truncated state"))?;
    let running = value
        .get("running")
        .and_then(Value::as_bool)
        .ok_or_else(|| invalid("CLI terminal output missing running state"))?;
    Ok(TerminalChunk {
        handle: handle.to_string(),
        cursor,
        next_cursor,
        truncated,
        running,
        text: text.to_string(),
    })
}

/// Parse `terminal workspaces` output: `{items:[{id,path}]}`. Ids and paths
/// are bounded, duplicate ids are rejected, and the item count is capped so a
/// malformed Host reply cannot hand the UI an unbounded list.
pub fn parse_registered_workspaces(value: &Value) -> io::Result<Vec<RegisteredHostWorkspace>> {
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("CLI workspace list has no items"))?;
    if items.len() > MAX_HOST_WORKSPACES {
        return Err(invalid("Too many registered workspaces for preview"));
    }
    let mut workspaces = Vec::with_capacity(items.len());
    for item in items {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| valid_host_id(id))
            .ok_or_else(|| invalid("Registered workspace has invalid id"))?;
        let path = item
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| valid_host_path(path))
            .ok_or_else(|| invalid("Registered workspace has invalid path"))?;
        if workspaces
            .iter()
            .any(|workspace: &RegisteredHostWorkspace| workspace.id == id)
        {
            return Err(invalid("Duplicate registered workspace id"));
        }
        workspaces.push(RegisteredHostWorkspace {
            id: id.to_string(),
            path: PathBuf::from(path),
        });
    }
    Ok(workspaces)
}

/// Resolve exactly one Host-registered workspace for this already-canonical
/// project path. Never infer an ID from a repo name, Git branch or CLI argv.
/// No Host mutation or process start occurs here.
pub fn select_registered_host_workspace(
    root: &Path,
    registered: &[RegisteredHostWorkspace],
) -> io::Result<String> {
    let active = dunce::canonicalize(root)?;
    if active != root || !active.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Active workspace must be a canonical existing directory",
        ));
    }
    let mut selected: Option<&str> = None;
    for entry in registered {
        // Workspace paths from an authenticated Host are still untrusted
        // identity data. Relative paths must never resolve from GPUI's CWD.
        if !entry.path.is_absolute() {
            continue;
        }
        if dunce::canonicalize(&entry.path).ok().as_deref() != Some(active.as_path()) {
            continue;
        }
        if selected.is_some() {
            return Err(invalid(
                "Multiple Host workspaces match this project; terminal create refused",
            ));
        }
        selected = Some(&entry.id);
    }
    selected.map(ToString::to_string).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "Current project is not registered with the running Alera Host",
        )
    })
}

/// Resolve a notification's exact authenticated Host workspace ID to a
/// canonical existing directory. A duplicate ID is ambiguous even when two
/// entries point at the same folder. Never guess from a repo name.
pub fn resolve_registered_host_workspace_path(
    workspace_id: &str,
    registered: &[RegisteredHostWorkspace],
) -> io::Result<PathBuf> {
    if !valid_host_id(workspace_id) {
        return Err(invalid("Invalid Agent notification Host workspace ID"));
    }
    let mut matched = registered.iter().filter(|entry| entry.id == workspace_id);
    let first = matched.next().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "Agent workspace is not registered with Host",
        )
    })?;
    if matched.next().is_some() || !first.path.is_absolute() {
        return Err(invalid("Ambiguous or relative Agent workspace path"));
    }
    let canonical = dunce::canonicalize(&first.path)?;
    if !canonical.is_dir() {
        return Err(invalid("Agent workspace directory is not available"));
    }
    Ok(canonical)
}

/// Verify a Dashboard new-Agent target against a fresh authenticated Host
/// snapshot. Both the ID and canonical path must be unique. A renamed,
/// deleted or re-registered checkout must not receive a stale launch intent.
pub fn validate_global_agent_launch_workspace(
    workspace_id: &str,
    expected_root: &Path,
    registered: &[RegisteredHostWorkspace],
) -> io::Result<()> {
    let actual_root = resolve_registered_host_workspace_path(workspace_id, registered)?;
    if actual_root != expected_root
        || select_registered_host_workspace(expected_root, registered)?.as_str() != workspace_id
    {
        return Err(invalid(
            "Global Agent launch target changed; refresh Host workspaces",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod global_agent_launch_workspace_tests {
    use super::*;

    #[test]
    fn launch_target_requires_the_same_unique_registered_workspace() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let root_a = dunce::canonicalize(a.path()).unwrap();
        let root_b = dunce::canonicalize(b.path()).unwrap();
        let registered = vec![
            RegisteredHostWorkspace {
                id: "alera-ws".into(),
                path: root_a.clone(),
            },
            RegisteredHostWorkspace {
                id: "mcp-ws".into(),
                path: root_b.clone(),
            },
        ];
        assert!(validate_global_agent_launch_workspace("mcp-ws", &root_b, &registered).is_ok());
        assert!(validate_global_agent_launch_workspace("mcp-ws", &root_a, &registered).is_err());
        assert!(
            validate_global_agent_launch_workspace("deleted-ws", &root_b, &registered).is_err()
        );
        let mut recycled = registered.clone();
        recycled[1].path = root_a.clone();
        assert!(validate_global_agent_launch_workspace("mcp-ws", &root_b, &recycled).is_err());
        let mut duplicate_id = registered.clone();
        duplicate_id.push(RegisteredHostWorkspace {
            id: "mcp-ws".into(),
            path: root_b.clone(),
        });
        assert!(validate_global_agent_launch_workspace("mcp-ws", &root_b, &duplicate_id).is_err());
        let mut duplicate_path = registered.clone();
        duplicate_path.push(RegisteredHostWorkspace {
            id: "other-ws".into(),
            path: root_b.clone(),
        });
        assert!(
            validate_global_agent_launch_workspace("mcp-ws", &root_b, &duplicate_path).is_err()
        );
    }
}

#[cfg(test)]
mod h03_workspace_notice_tests {
    use super::*;

    #[test]
    fn notification_workspace_routing_requires_exact_unique_host_id_and_existing_directory() {
        let temp = tempfile::tempdir().expect("temp workspace");
        let root = dunce::canonicalize(temp.path()).expect("canonical workspace");
        let registered = vec![RegisteredHostWorkspace {
            id: "h03-workspace".to_owned(),
            path: root.clone(),
        }];
        assert_eq!(
            resolve_registered_host_workspace_path("h03-workspace", &registered).unwrap(),
            root
        );
        assert!(resolve_registered_host_workspace_path("other-workspace", &registered).is_err());
        let mut ambiguous = registered.clone();
        ambiguous.push(registered[0].clone());
        assert!(resolve_registered_host_workspace_path("h03-workspace", &ambiguous).is_err());
        let relative = vec![RegisteredHostWorkspace {
            id: "h03-workspace".to_owned(),
            path: PathBuf::from("relative"),
        }];
        assert!(resolve_registered_host_workspace_path("h03-workspace", &relative).is_err());
    }
}

/// Parse the real Host `terminal create` reply:
/// `{tab:{id,workspaceId,payload:{terminalSessionId}},attachment:{sessionId}}`.
/// Older Hosts may also include attachment.workspaceId/tabId instead of the
/// tab payload's terminalSessionId. Accept either *corroborated* identity
/// shape; never trust the bare attachment sessionId or mismatched fields.
fn parse_initial_terminal_result(value: &Value, workspace_id: &str) -> io::Result<Option<CreatedHostTerminal>> {
    if value.get("workspaceId").and_then(Value::as_str) != Some(workspace_id) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Initial terminal workspace mismatch"));
    }
    match value.get("created").and_then(Value::as_bool) {
        Some(false) if value.get("terminal").is_none() => Ok(None),
        Some(true) => parse_created_terminal(
            value.get("terminal").ok_or_else(|| io::Error::new(
                io::ErrorKind::InvalidData, "Missing initial terminal receipt",
            ))?,
            workspace_id,
        ).map(Some),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid initial terminal receipt")),
    }
}

#[cfg(test)]
#[test]
fn initial_terminal_receipt_requires_exact_workspace_and_explicit_result() {
    let existing = serde_json::json!({"workspaceId":"ws-1","created":false});
    assert!(parse_initial_terminal_result(&existing, "ws-1").unwrap().is_none());
    assert!(parse_initial_terminal_result(&existing, "ws-2").is_err());
    for invalid in [
        serde_json::json!({"workspaceId":"ws-1"}),
        serde_json::json!({"workspaceId":"ws-1","created":true}),
        serde_json::json!({"workspaceId":"ws-1","created":false,"terminal":{}}),
    ] {
        assert!(parse_initial_terminal_result(&invalid, "ws-1").is_err());
    }
}

pub fn parse_created_terminal(
    value: &Value,
    expected_workspace_id: &str,
) -> io::Result<CreatedHostTerminal> {
    let tab = value
        .get("tab")
        .ok_or_else(|| invalid("CLI create response has no tab"))?;
    let tab_id = tab
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| valid_host_id(id))
        .ok_or_else(|| invalid("CLI create response tab id is invalid"))?;
    let tab_workspace = tab
        .get("workspaceId")
        .and_then(Value::as_str)
        .filter(|id| valid_host_id(id))
        .ok_or_else(|| invalid("CLI create response tab has no workspaceId"))?;
    let attachment = value
        .get("attachment")
        .ok_or_else(|| invalid("CLI create response has no attachment"))?;
    let handle = attachment
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|handle| valid_handle(handle))
        .ok_or_else(|| invalid("CLI create response session handle is invalid"))?;
    let attachment_workspace = attachment
        .get("workspaceId")
        .map(|value| {
            value
                .as_str()
                .filter(|id| valid_host_id(id))
                .ok_or_else(|| invalid("CLI create response attachment has invalid workspaceId"))
        })
        .transpose()?;
    let attachment_tab = attachment
        .get("tabId")
        .map(|value| {
            value
                .as_str()
                .filter(|id| valid_host_id(id))
                .ok_or_else(|| invalid("CLI create response attachment has invalid tabId"))
        })
        .transpose()?;
    let tab_session = tab
        .get("payload")
        .and_then(|payload| payload.get("terminalSessionId"))
        .map(|value| {
            value
                .as_str()
                .filter(|id| valid_handle(id))
                .ok_or_else(|| invalid("CLI create response tab has invalid terminalSessionId"))
        })
        .transpose()?;
    if tab_workspace != expected_workspace_id
        || attachment_workspace.is_some_and(|id| id != expected_workspace_id)
        || attachment_tab.is_some_and(|id| id != tab_id)
        || tab_session.is_some_and(|id| id != handle)
    {
        return Err(invalid(
            "CLI create response does not match the requested workspace",
        ));
    }
    // The active Host omits attachment.workspaceId/tabId; its tab payload
    // independently binds the session to the already verified workspace/tab.
    // Legacy replies need both attachment IDs if that payload is absent.
    if tab_session != Some(handle)
        && !(attachment_workspace == Some(expected_workspace_id) && attachment_tab == Some(tab_id))
    {
        return Err(invalid(
            "CLI create response has no corroborated terminal identity",
        ));
    }
    Ok(CreatedHostTerminal {
        handle: handle.to_string(),
        workspace_id: expected_workspace_id.to_string(),
        tab_id: tab_id.to_string(),
    })
}

/// A direct-Agent Host create reply must corroborate the exact requested
/// adapter and executable in its persisted tab payload, in addition to its
/// workspace/tab/session identity. A running PTY without Hook presence may
/// attach only after this stronger verification succeeds.
pub fn parse_created_agent_terminal(
    value: &Value,
    expected_workspace_id: &str,
    expected_agent_id: &str,
    expected_executable: &str,
) -> io::Result<CreatedHostTerminal> {
    let created = parse_created_terminal(value, expected_workspace_id)?;
    let tab = value
        .get("tab")
        .ok_or_else(|| invalid("Agent create response has no tab"))?;
    let payload = tab
        .get("payload")
        .ok_or_else(|| invalid("Agent create response has no payload"))?;
    let exact_agent = payload.get("agentType").and_then(Value::as_str) == Some(expected_agent_id);
    let exact_executable = payload
        .pointer("/initialManagedAgentLaunch/executable")
        .and_then(Value::as_str)
        == Some(expected_executable);
    let no_unrequested_arguments = payload
        .pointer("/initialManagedAgentLaunch/arguments")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty);
    let host_spawn_requested = payload.get("spawnOnCreate").and_then(Value::as_bool) == Some(true);
    if !exact_agent || !exact_executable || !no_unrequested_arguments || !host_spawn_requested {
        return Err(invalid(
            "Host Agent tab does not match the requested adapter and executable",
        ));
    }
    Ok(created)
}

/// Separate proven PTY readiness from the Agent Hook identity. A direct
/// Agent's exact Host persisted tab was already authenticated before this
/// function is called; a missing Hook must not leave the workbench showing
/// an endless 'Agent starting' state.
pub fn direct_agent_ready_feedback(
    session: &TerminalSession,
    expected_agent: &str,
) -> Option<&'static str> {
    if !session.running
        || session
            .agent_type
            .as_deref()
            .is_some_and(|reported| reported != expected_agent)
    {
        return None;
    }
    Some(if session.agent_type.is_some() {
        "Host PTY ready; Agent Hook recognized"
    } else {
        "Host PTY ready; Agent Hook not yet detected"
    })
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn valid_handle(handle: &str) -> bool {
    !handle.is_empty()
        && handle.len() <= 128
        && handle
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// Only the exact bounded ASCII identifier syntax accepted by the paired
/// Alera CLI is forwarded, so a workspace cannot appear selectable then fail
/// at the create boundary.
fn valid_host_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

/// Registered workspace paths are bounded identity data; a malformed Host
/// reply must not hand the UI an unbounded or control-laden string.
fn valid_host_path(path: &str) -> bool {
    !path.is_empty() && path.len() <= MAX_HOST_PATH_BYTES && !path.chars().any(|c| c.is_control())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum EscapeMode {
    #[default]
    Text,
    Esc,
    Csi,
    Osc,
    OscEsc,
    ControlString,
    ControlEsc,
}

/// A conservative, bounded terminal *text transcript* decoder.
/// This is not a VT terminal emulator: styling, cursor movement and TUI
/// redraws are intentionally not emulated. Strips OSC52, OSC8, DCS and CSI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TextDecoder {
    mode: EscapeMode,
}

impl TextDecoder {
    fn append(&mut self, into: &mut String, text: &str) {
        for character in text.chars() {
            use EscapeMode::*;
            match self.mode {
                Text => match character {
                    '\u{1b}' => self.mode = Esc,
                    '\u{009b}' => self.mode = Csi,
                    '\u{009d}' => self.mode = Osc,
                    '\u{0090}' | '\u{0098}' | '\u{009e}' | '\u{009f}' => self.mode = ControlString,
                    '\r' => into.push('\n'),
                    '\n' | '\t' => into.push(character),
                    c if !c.is_control() => into.push(c),
                    _ => {}
                },
                Esc => {
                    self.mode = match character {
                        '[' => Csi,
                        ']' => Osc,
                        'P' | 'X' | '^' | '_' => ControlString,
                        _ => Text,
                    };
                }
                Csi => {
                    if ('@'..='~').contains(&character) {
                        self.mode = Text;
                    } else if character == '\u{1b}' {
                        self.mode = Esc;
                    }
                }
                Osc => match character {
                    '\u{0007}' | '\u{009c}' => self.mode = Text,
                    '\u{1b}' => self.mode = OscEsc,
                    _ => {}
                },
                OscEsc => {
                    self.mode = if character == '\\' || character == '\u{009c}' {
                        Text
                    } else if character == '\u{1b}' {
                        OscEsc
                    } else {
                        Osc
                    };
                }
                ControlString => {
                    if character == '\u{1b}' {
                        self.mode = ControlEsc;
                    } else if character == '\u{009c}' {
                        self.mode = Text;
                    }
                }
                ControlEsc => {
                    self.mode = if character == '\\' || character == '\u{009c}' {
                        Text
                    } else if character == '\u{1b}' {
                        ControlEsc
                    } else {
                        ControlString
                    };
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct TerminalTab {
    pub handle: String,
    pub tab_id: String,
    pub workspace_id: String,
    pub title: String,
    pub running: bool,
    pub output: String,
    transcript: TranscriptHistory,
    pub next_cursor: Option<u64>,
    pub screen: VtScreen,
    parse_budget: TerminalParseBudget,
    generation: u64,
    decoder: TextDecoder,
    stream_utf8_pending: Vec<u8>,
    stream_attached: bool,
    stream_fallback_pending: bool,
    stream_resume_cursor: Option<u64>,
    stream_resume_deadline: Option<Instant>,
    staged_snapshot: Option<StagedTerminalSnapshot>,
    buffer_evicted: bool,
    buffer_restoring: bool,
    buffer_read_epoch: u64,
    last_buffer_visible_at: Option<Instant>,
}

/// Build a Host restore snapshot offscreen at the same adaptive byte budget
/// as live output. The previous Agent frame remains visible until complete.
#[derive(Debug)]
struct StagedTerminalSnapshot {
    screen: VtScreen,
    output: String,
    transcript: TranscriptHistory,
    decoder: TextDecoder,
    utf8_pending: Vec<u8>,
    parse_budget: TerminalParseBudget,
    cursor: u64,
}

impl StagedTerminalSnapshot {
    fn new(rows: u16, cols: u16, scrollback_lines: usize, cursor: u64) -> Self {
        Self {
            screen: VtScreen::with_scrollback(rows, cols, scrollback_lines),
            output: String::new(),
            transcript: TranscriptHistory::new(scrollback_lines),
            decoder: TextDecoder::default(),
            utf8_pending: Vec::new(),
            parse_budget: TerminalParseBudget::default(),
            cursor,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        let started = Instant::now();
        #[cfg(feature = "ghostty-vt-experiment")]
        self.screen.feed_ghostty_raw(bytes);
        let text = decode_terminal_stream_text(&mut self.utf8_pending, bytes);
        self.screen.feed(&text);
        self.decoder.append(&mut self.output, &text);
        self.transcript.trim(&mut self.output);
        self.parse_budget
            .observe(Instant::now(), bytes.len(), started.elapsed());
        self.cursor = self.cursor.saturating_add(bytes.len() as u64);
    }
}

/// Host output events contain raw PTY bytes; unlike CLI terminal.read JSON
/// they are not guaranteed to stop at a UTF-8 character boundary.
fn decode_terminal_stream_text(pending: &mut Vec<u8>, bytes: &[u8]) -> String {
    pending.extend_from_slice(bytes);
    let mut output = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(text) => {
                output.push_str(text);
                pending.clear();
                break;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                if valid > 0 {
                    output.push_str(std::str::from_utf8(&pending[..valid]).unwrap_or_default());
                }
                if let Some(invalid) = error.error_len() {
                    output.push('\u{fffd}');
                    pending.drain(..valid + invalid);
                } else {
                    // A valid prefix followed by a partial Unicode sequence:
                    // only retain the handful of incomplete trailing bytes.
                    pending.drain(..valid);
                    break;
                }
            }
        }
    }
    output
}

/// Stable target for a Terminal tab context action. The same opaque Host
/// handle can be recycled; indexes alone do not identify a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalTabContextTarget {
    pub handle: String,
    workspace_id: String,
    tab_id: String,
    generation: u64,
    workspace_generation: u64,
}

impl TerminalTabContextTarget {
    pub fn workspace_id(&self) -> &str {
        &self.workspace_id
    }

    pub fn tab_id(&self) -> &str {
        &self.tab_id
    }
}

/// Measured cell-relative pointer sample. Coordinates use actual renderer
/// geometry (including DPI), not inferred window or placeholder cell sizes.
#[derive(Debug,Clone,Copy)]
pub struct TerminalPointerSample {
    pub row:u16,
    pub column:u16,
    pub x_fraction:f32,
    pub y_fraction:f32,
    pub cell_width:u32,
    pub cell_height:u32,
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum TerminalPointerButton { Left, Right, Middle }
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum TerminalPointerAction {
    Press, Release, Motion, WheelUp, WheelDown,
    ButtonPress(TerminalPointerButton), ButtonRelease(TerminalPointerButton),
    ButtonMotion(TerminalPointerButton),
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub enum TerminalPointerRoute { Local, Report(String), Consumed, Unsupported }

/// A single pointer report lease belongs to one exact observed engine.
/// Releases from another button, pane or recycled parser cannot reuse it.
#[derive(Debug,Clone)]
pub struct TerminalPointerCapture {
    pub target:TerminalTabContextTarget,
    pub epoch:u64,
    pub sample:TerminalPointerSample,
    pub button:TerminalPointerButton,
    pub control:bool,
    pub alt:bool,
}
impl TerminalPointerCapture {
    pub fn matches_screen(&self,target:&TerminalTabContextTarget,screen:&VtScreen)->bool{
        &self.target==target&&screen.ghostty_input_epoch()==Some(self.epoch)
    }
}

/// Shift forces local selection. Alt selects a rectangle only in local mode.
/// Binary legacy mouse reports cannot pass the existing UTF-8 input queue:
/// consume them rather than corrupting bytes or accidentally selecting text.
pub fn terminal_pointer_route(screen:&VtScreen,sample:TerminalPointerSample,action:TerminalPointerAction,shift:bool,control:bool,alt:bool,left_down:bool)->TerminalPointerRoute{
    #[cfg(feature = "ghostty-vt-experiment")]
    if !shift && screen.uses_ghostty(){
        use crate::ghostty_vt::{GhosttyMouseAction as A,GhosttyMouseButton as B,GhosttyMouseGeometry,GhosttyMouseInput,GhosttyModifiers};
        if sample.row>=screen.dimensions().0 || sample.column>=screen.dimensions().1
            || !(0.0..1.0).contains(&sample.x_fraction)||!(0.0..1.0).contains(&sample.y_fraction)
            || sample.cell_width==0 || sample.cell_height==0 {return TerminalPointerRoute::Consumed;}
        let button_code=|button|match button{
            TerminalPointerButton::Left=>B::Left,TerminalPointerButton::Right=>B::Right,TerminalPointerButton::Middle=>B::Middle,
        };
        let (event,button,pressed)=match action{
            TerminalPointerAction::Press=>(A::Press,Some(B::Left),true),
            TerminalPointerAction::Release=>(A::Release,Some(B::Left),false),
            TerminalPointerAction::Motion=>(A::Motion,left_down.then_some(B::Left),left_down),
            TerminalPointerAction::WheelUp=>(A::Press,Some(B::WheelUp),left_down),
            TerminalPointerAction::WheelDown=>(A::Press,Some(B::WheelDown),left_down),
            TerminalPointerAction::ButtonPress(button)=>(A::Press,Some(button_code(button)),true),
            TerminalPointerAction::ButtonRelease(button)=>(A::Release,Some(button_code(button)),false),
            TerminalPointerAction::ButtonMotion(button)=>(A::Motion,Some(button_code(button)),true),
        };
        let geometry=GhosttyMouseGeometry{cell_width:sample.cell_width,cell_height:sample.cell_height,padding_top:0,padding_bottom:0,padding_right:0,padding_left:0};
        let input=GhosttyMouseInput{action:event,button,modifiers:GhosttyModifiers{control,alt,..Default::default()},
            x:(f32::from(sample.column)+sample.x_fraction)*sample.cell_width as f32,
            y:(f32::from(sample.row)+sample.y_fraction)*sample.cell_height as f32,any_button_pressed:pressed};
        if let Some(result)=screen.ghostty_mouse_bytes(geometry,input){
            return match result {
                Ok(bytes) if bytes.is_empty()=>TerminalPointerRoute::Consumed,
                Ok(bytes)=>String::from_utf8(bytes).map(TerminalPointerRoute::Report).unwrap_or(TerminalPointerRoute::Unsupported),
                Err(_)=>TerminalPointerRoute::Unsupported,
            };
        }
    }
    let _=(screen,sample,action,shift,control,alt,left_down);
    TerminalPointerRoute::Local
}

/// The legacy second pane is a passive preview until explicitly focused.
/// No click or scroll in that pane may emit a TUI mouse report.
pub fn terminal_preview_pointer_route(screen:&VtScreen,sample:TerminalPointerSample,action:TerminalPointerAction,control:bool,alt:bool,left_down:bool)->TerminalPointerRoute{
    terminal_pointer_route(screen,sample,action,true,control,alt,left_down)
}

/// A late reply for PTY A may not discard pending keys for PTY B. Only
/// the exact still-live active session may receive queued raw input; a
/// failure for the *same* session stops its own queue.
pub fn raw_key_reply_may_drain(
    sent: &TerminalTabContextTarget,
    queued: Option<&TerminalTabContextTarget>,
    active: Option<&TerminalTabContextTarget>,
    active_is_live: bool,
    send_succeeded: bool,
) -> bool {
    match (queued, active) {
        (Some(queued), Some(active)) if active_is_live && queued == active => {
            sent != active || send_succeeded
        }
        _ => false,
    }
}

impl TerminalTab {
    pub fn view_generation(&self) -> u64 {
        self.generation
    }

    fn new(session: &TerminalSession, generation: u64, scrollback_lines: usize) -> Self {
        Self {
            handle: session.handle.clone(),
            tab_id: session.tab_id.clone(),
            workspace_id: session.workspace_id.clone(),
            title: session
                .agent_type
                .clone()
                .unwrap_or_else(|| "Terminal".into()),
            running: session.running,
            output: String::new(),
            transcript: TranscriptHistory::new(scrollback_lines),
            next_cursor: None,
            screen: VtScreen::with_scrollback(24, 80, scrollback_lines),
            parse_budget: TerminalParseBudget::default(),
            generation,
            decoder: TextDecoder::default(),
            stream_utf8_pending: Vec::new(),
            stream_attached: false,
            stream_fallback_pending: false,
            stream_resume_cursor: None,
            stream_resume_deadline: None,
            staged_snapshot: None,
            buffer_evicted: false,
            buffer_restoring: false,
            buffer_read_epoch: 0,
            last_buffer_visible_at: None,
        }
    }

    pub fn estimated_buffer_bytes(&self) -> usize {
        let staged=self.staged_snapshot.as_ref().map_or(0,|staged|{
            staged.screen.estimated_buffer_bytes().saturating_add(staged.output.capacity())
                .saturating_add(staged.utf8_pending.capacity())
        });
        self.screen.estimated_buffer_bytes().saturating_add(self.output.capacity())
            .saturating_add(self.stream_utf8_pending.capacity()).saturating_add(staged)
    }

    pub fn buffer_is_evicted(&self)->bool{self.buffer_evicted}

    pub fn buffer_is_restoring(&self)->bool{self.buffer_restoring}

    /// Only the local presentation is dropped. Host, tab and context
    /// generations are unchanged; invalidate only the old read tickets.
    fn evict_buffer(&mut self,scrollback_lines:usize) {
        let (rows,cols)=self.screen.dimensions();
        self.screen=VtScreen::with_scrollback(rows,cols,scrollback_lines);
        self.output=String::new();
        self.transcript=TranscriptHistory::new(scrollback_lines);
        self.decoder=TextDecoder::default();
        self.stream_utf8_pending=Vec::new();
        self.parse_budget=TerminalParseBudget::default();
        self.next_cursor=None;
        self.stream_attached=false;
        self.stream_fallback_pending=false;
        self.stream_resume_cursor=None;
        self.stream_resume_deadline=None;
        self.staged_snapshot=None;
        self.buffer_evicted=true;
        self.buffer_restoring=true;
        self.buffer_read_epoch=self.buffer_read_epoch.wrapping_add(1);
    }

    pub fn transcript_page(&self) -> TranscriptPage {
        self.transcript.page(&self.output)
    }

    pub fn navigate_transcript(&mut self, direction: TranscriptPageMove) -> bool {
        self.transcript.navigate(&self.output, direction)
    }

    pub fn retained_stream_resume_cursor(&self) -> Option<u64> {
        self.stream_resume_cursor.filter(|_| self.stream_fallback_pending && self.staged_snapshot.is_none())
    }

    /// Briefly prefer a validated Host delta to a destructive CLI reread.
    /// The fallback remains available after the grace period.
    pub fn defer_stream_fallback(&self) -> bool {
        self.retained_stream_resume_cursor().is_some()
            && self.stream_resume_deadline.is_some_and(|deadline| Instant::now() < deadline)
    }

    fn apply(&mut self, chunk: TerminalChunk) -> bool {
        if self.buffer_evicted || self.handle != chunk.handle {
            return false;
        }
        self.buffer_restoring = false;
        // Only authenticated raw stream frames can maintain a Ghostty mirror.
        // A polled CLI read has different replay/UTF-8 semantics.
        #[cfg(feature = "ghostty-vt-experiment")]
        self.screen.disable_ghostty();
        if self.stream_fallback_pending {
            // A stream snapshot may contain synthetic VT restore bytes rather
            // than a byte-for-byte replay of Host scrollback. Start the next
            // polled read from Host's actual retained cursor, never append
            // it to stale partial stream-rendered output.
            self.output.clear();
            self.transcript.reset();
            self.screen.reset();
            self.decoder = TextDecoder::default();
            self.stream_utf8_pending.clear();
            self.parse_budget = TerminalParseBudget::default();
            self.stream_fallback_pending = false;
            self.stream_resume_cursor = None;
            self.stream_resume_deadline = None;
            self.stream_attached = false;
        }
        if let Some(last) = self.next_cursor {
            if chunk.next_cursor < last {
                // Host restarted / scrollback reset; next read starts from
                // the fresh tail, rather than using an invalid old cursor.
                self.output.clear();
                self.transcript.reset();
                self.decoder = TextDecoder::default();
                self.screen.reset();
                self.stream_utf8_pending.clear();
                self.parse_budget = TerminalParseBudget::default();
                self.next_cursor = None;
                self.running = chunk.running;
                return true;
            }
            if chunk.next_cursor == last {
                self.running = chunk.running;
                return false;
            }
        }
        if chunk.truncated {
            self.decoder = TextDecoder::default();
            self.screen.reset();
            self.stream_utf8_pending.clear();
            self.parse_budget = TerminalParseBudget::default();
            self.output
                .push_str("\n[Earlier terminal scrollback was truncated]\n");
        }
        // Replay exactly the Host bytes returned in this chunk into the VT
        // screen before stripping escapes from the optional text transcript.
        let parse_started = Instant::now();
        self.screen.feed(&chunk.text);
        self.decoder.append(&mut self.output, &chunk.text);
        self.transcript.trim(&mut self.output);
        self.parse_budget
            .observe(Instant::now(), chunk.text.len(), parse_started.elapsed());
        self.next_cursor = Some(chunk.next_cursor);
        self.running = chunk.running;
        true
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TerminalViewMode {
    #[default]
    Screen,
    Transcript,
}

/// Correlates a read with exactly one local preview tab and cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalReadTicket {
    pub handle: String,
    pub cursor: Option<u64>,
    pub max_bytes: u64,
    generation: u64,
    buffer_read_epoch: u64,
}

/// Host creation confirmation uses the slower 1.5s housekeeping timer.
/// Never issue another create RPC because Host list propagation is delayed:
/// only re-list the existing Host.
pub const TERMINAL_CONFIRM_TIMEOUT_TICKS: u8 = 20;
const TERMINAL_CONFIRM_REFRESH_INTERVAL_TICKS: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalCreateTick {
    None,
    RefreshSessions,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum TerminalCreatePhase {
    #[default]
    Idle,
    Creating {
        request_id: u64,
    },
    OutcomeUnknown {
        request_id: u64,
    },
    Awaiting {
        created: CreatedHostTerminal,
        ticks: u8,
    },
    TimedOut {
        created: CreatedHostTerminal,
    },
}

/// Local view-only lifecycle for a Host-owned Terminal creation RPC.
/// Cancel only invalidates UI callbacks; it never terminates or creates a PTY.
#[derive(Debug, Default)]
pub struct TerminalCreateFlow {
    phase: TerminalCreatePhase,
    next_request_id: u64,
}

impl TerminalCreateFlow {
    pub fn is_active(&self) -> bool {
        !matches!(self.phase, TerminalCreatePhase::Idle)
    }

    pub fn is_creating(&self) -> bool {
        matches!(self.phase, TerminalCreatePhase::Creating { .. })
    }

    pub fn is_outcome_unknown(&self) -> bool {
        matches!(self.phase, TerminalCreatePhase::OutcomeUnknown { .. })
    }

    /// Rehydrate a create that was already submitted when the GUI exited.
    /// No Host identity was proven, so recovery only permits listing and
    /// explicit acknowledgement, never another create or auto-attach.
    pub fn restore_outcome_unknown(&mut self) -> bool {
        if self.is_active() {
            return false;
        }
        self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
        self.phase = TerminalCreatePhase::OutcomeUnknown {
            request_id: self.next_request_id,
        };
        true
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self.phase, TerminalCreatePhase::Awaiting { .. })
    }

    pub fn is_timed_out(&self) -> bool {
        matches!(self.phase, TerminalCreatePhase::TimedOut { .. })
    }

    /// Returns a unique local request ID; repeated clicks while pending or
    /// timed out are ignored instead of spawning duplicate Host PTYs.
    pub fn start_request(&mut self) -> Option<u64> {
        if self.is_active() {
            return None;
        }
        self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
        let request_id = self.next_request_id;
        self.phase = TerminalCreatePhase::Creating { request_id };
        Some(request_id)
    }

    /// Reject any result from an operation canceled/replaced in the meantime.
    pub fn finish_request(&mut self, request_id: u64, created: CreatedHostTerminal) -> bool {
        if !matches!(self.phase, TerminalCreatePhase::Creating { request_id: active } if active == request_id)
        {
            return false;
        }
        self.phase = TerminalCreatePhase::Awaiting { created, ticks: 0 };
        true
    }

    /// A lost CLI reply cannot prove that the Host did not already create a PTY.
    /// Keep the request blocked until the user reviews existing sessions and
    /// explicitly dismisses the uncertain result.
    pub fn mark_request_outcome_unknown(&mut self, request_id: u64) -> bool {
        if !matches!(self.phase, TerminalCreatePhase::Creating { request_id: active } if active == request_id)
        {
            return false;
        }
        self.phase = TerminalCreatePhase::OutcomeUnknown { request_id };
        true
    }

    pub fn fail_request(&mut self, request_id: u64) -> bool {
        if !matches!(self.phase, TerminalCreatePhase::Creating { request_id: active } if active == request_id)
        {
            return false;
        }
        self.phase = TerminalCreatePhase::Idle;
        true
    }

    /// Only an exact triple identity from an authenticated Host list can
    /// complete attachment. A failed/missing list preserves this expectation.
    pub fn confirm_sessions(
        &mut self,
        sessions: &[TerminalSession],
    ) -> Option<CreatedHostTerminal> {
        self.confirm_sessions_with_agent(sessions, None)
    }

    /// Call only after parse_created_agent_terminal corroborates the Host's
    /// persisted Agent type and executable. Hook presence can arrive later.
    /// A running PTY with the exact Host identity and no Hook report is safe
    /// to show, but a stopped session or conflicting Hook type is not.
    pub fn confirm_sessions_with_host_verified_agent(
        &mut self,
        sessions: &[TerminalSession],
        expected_agent: &str,
    ) -> Option<CreatedHostTerminal> {
        let TerminalCreatePhase::Awaiting { created, .. } = &self.phase else {
            return None;
        };
        if !sessions.iter().any(|session| {
            created.matches_host_verified_agent_session(session, expected_agent)
        }) {
            return None;
        }
        let confirmed = created.clone();
        self.phase = TerminalCreatePhase::Idle;
        Some(confirmed)
    }

    /// Strict Hook-confirmed adapter matching for callers that have not
    /// verified a direct Agent create response. Ordinary terminals unchanged.
    pub fn confirm_sessions_with_agent(
        &mut self,
        sessions: &[TerminalSession],
        expected_agent: Option<&str>,
    ) -> Option<CreatedHostTerminal> {
        let TerminalCreatePhase::Awaiting { created, .. } = &self.phase else {
            return None;
        };
        if !sessions.iter().any(|session| {
            created.matches_live_session(session)
                && expected_agent.is_none_or(|agent| {
                    session.running && session.agent_type.as_deref() == Some(agent)
                })
        }) {
            return None;
        }
        let confirmed = created.clone();
        self.phase = TerminalCreatePhase::Idle;
        Some(confirmed)
    }

    /// Advance once per native 1500ms tick. 20 ticks = 30s timeout.
    /// Refresh requests are read-only list operations, never create RPCs.
    pub fn tick(&mut self) -> TerminalCreateTick {
        let TerminalCreatePhase::Awaiting { created, ticks } = &mut self.phase else {
            return TerminalCreateTick::None;
        };
        *ticks = ticks.saturating_add(1);
        if *ticks >= TERMINAL_CONFIRM_TIMEOUT_TICKS {
            let created = created.clone();
            self.phase = TerminalCreatePhase::TimedOut { created };
            return TerminalCreateTick::TimedOut;
        }
        if *ticks % TERMINAL_CONFIRM_REFRESH_INTERVAL_TICKS == 0 {
            TerminalCreateTick::RefreshSessions
        } else {
            TerminalCreateTick::None
        }
    }

    /// After timeout the user can retry confirmation; no second Host create.
    pub fn retry_confirmation(&mut self) -> bool {
        let TerminalCreatePhase::TimedOut { created } = &self.phase else {
            return false;
        };
        self.phase = TerminalCreatePhase::Awaiting {
            created: created.clone(),
            ticks: 0,
        };
        true
    }

    /// Dismiss all waiting/creation UI state and reject its future callbacks.
    /// Does not send any Host session termination or process signal.
    pub fn cancel(&mut self) -> bool {
        if !self.is_active() {
            return false;
        }
        self.phase = TerminalCreatePhase::Idle;
        true
    }
}

#[cfg(test)]
mod test_fixtures {
    use super::*;

    pub(super) fn session(handle: &str) -> TerminalSession {
        TerminalSession {
            handle: handle.into(),
            workspace_id: "workspace-1".into(),
            tab_id: format!("tab-{handle}"),
            running: true,
            agent_type: Some("codex".into()),
            agent_state: None,
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: None,
            agent_context: None,
            builtin_mcp_status: None,
            shell_family: None,
            awaits_confirmation: false,
            display_agent_type: None,
        }
    }

    pub(super) fn chunk(handle: &str, cursor: u64, next: u64, text: &str) -> TerminalChunk {
        TerminalChunk {
            handle: handle.into(),
            cursor,
            next_cursor: next,
            truncated: false,
            running: true,
            text: text.into(),
        }
    }
}

#[cfg(test)]

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::test_fixtures::chunk;
    use crate::terminal::test_fixtures::session;
    use serde_json::json;

    #[test]
    fn host_menu_target_requires_same_live_triple_not_just_reused_handle() {
        let expected = TerminalSession {
            handle: "h1".into(),
            workspace_id: "workspace-a".into(),
            tab_id: "tab-1".into(),
            running: true,
            agent_type: None,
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
        assert!(expected.matches_running_identity(&expected));
        let mut current = expected.clone();
        current.tab_id = "tab-2".into();
        assert!(!expected.matches_running_identity(&current));
        current = expected.clone();
        current.workspace_id = "workspace-b".into();
        assert!(!expected.matches_running_identity(&current));
        current = expected.clone();
        current.running = false;
        assert!(!expected.matches_running_identity(&current));
        let mut stopped_snapshot = expected.clone();
        stopped_snapshot.running = false;
        assert!(!stopped_snapshot.matches_running_identity(&expected));
    }

    #[test]
    fn native_ime_candidate_anchor_tracks_vt_cursor_inside_each_visible_pane() {
        let at_origin = terminal_ime_anchor_px((0, 0), 420.0, 470.0, 14.0).unwrap();
        assert_eq!(at_origin, (12.0, 12.0));

        let moved = terminal_ime_anchor_px((11, 20), 420.0, 470.0, 14.0).unwrap();
        assert!((moved.0 - (12.0 + 20.0 * 14.0 * 0.62)).abs() < 0.01);
        assert!((moved.1 - (12.0 + 11.0 * 14.0 * 1.3)).abs() < 0.01);

        let narrow = terminal_ime_anchor_px((99, 239), 220.0, 180.0, 14.0).unwrap();
        assert!(narrow.0 >= 12.0 && narrow.0 <= 218.0);
        assert!(narrow.1 >= 12.0 && narrow.1 <= 178.0);
        assert!(terminal_ime_anchor_px((0, 0), f32::NAN, 100.0, 14.0).is_none());
        assert!(terminal_ime_anchor_px((0, 0), 500.0, f32::INFINITY, 14.0).is_none());
        assert!(terminal_ime_anchor_px((0, 0), 500.0, 500.0, 0.0).is_none());
    }

    #[test]
    fn terminal_auto_viewport_fits_minimum_and_bounds_dimensions() {
        assert_eq!(estimate_terminal_viewport(24.0, 160.0, 13.0), None);
        assert_eq!(estimate_terminal_viewport(500.0, 10.0, 13.0), None);
        assert_eq!(estimate_terminal_viewport(f32::NAN, 500.0, 13.0), None);
        assert_eq!(estimate_terminal_viewport(500.0, f32::INFINITY, 13.0), None);
        assert_eq!(estimate_terminal_viewport(500.0, 200.0, 0.0), None);
        assert_eq!(
            estimate_terminal_viewport(1200.0, 600.0, 13.0),
            Some((145, 34))
        );
        assert_eq!(
            estimate_terminal_viewport(50_000.0, 50_000.0, 13.0),
            Some((512, 200))
        );
        let smaller = estimate_terminal_viewport(800.0, 480.0, 13.0).unwrap();
        let larger = estimate_terminal_viewport(1200.0, 780.0, 13.0).unwrap();
        assert!(larger.0 > smaller.0 && larger.1 > smaller.1);
    }

    #[test]
    fn gpui_measured_cell_metrics_keep_pty_and_ime_aligned() {
        let (narrow_cols, _) =
            estimate_terminal_viewport_with_cell_metrics(820.0, 470.0, 9.0, 18.0).unwrap();
        let (wide_cols, _) =
            estimate_terminal_viewport_with_cell_metrics(820.0, 470.0, 11.0, 18.0).unwrap();
        assert!(narrow_cols > wide_cols, "Wider actual font must request fewer PTY columns");
        let cursor = (3, 9);
        let anchor =
            terminal_ime_anchor_with_cell_metrics(cursor, 820.0, 470.0, 11.0, 18.0).unwrap();
        assert_eq!(anchor, (12.0 + 9.0 * 11.0, 12.0 + 3.0 * 18.0));
        assert!(estimate_terminal_viewport_with_cell_metrics(820.0, 470.0, 0.0, 18.0).is_none());
        assert!(terminal_ime_anchor_with_cell_metrics(
            cursor, 820.0, 470.0, f32::NAN, 18.0
        ).is_none());
    }

    #[test]
    fn shared_terminal_color_overrides_apply_to_live_vt_without_resetting_ansi(){
        let mut values=serde_json::json!({"terminal.themeName":"Dracula","terminal.colorOverrides":{
            "foreground":"#abcdef","background":"010203","cursor":"#ff0022","selection":"#334455"
        }}).as_object().unwrap().clone();
        let base=crate::terminal_theme::theme_for_name("Dracula");
        let themed=terminal_theme_from_shared(&values);
        assert_eq!((themed.foreground,themed.background,themed.cursor,themed.selection),(0xabcdef,0x010203,0xff0022,0x334455));
        assert_eq!(themed.ansi,base.ansi);
        let mut screen=VtScreen::new(5,40);
        screen.feed("Default \x1b[31mRed\x1b[0m");
        let rows=screen.styled_rows_themed_with_cursor_opacity(&themed,0.0);
        assert!(rows[0].text.starts_with("Default Red"));
        assert!(rows[0].spans.iter().any(|span|span.style.fg==themed.foreground && span.style.bg==themed.background));
        assert!(rows[0].spans.iter().any(|span|span.style.fg==base.ansi[1]));
        values.insert("terminal.colorOverrides".into(),serde_json::json!({}));
        assert_eq!(terminal_theme_from_shared(&values),*base);
        assert!(screen.contents().contains("Default Red"));
        values.insert("terminal.colorOverrides".into(),serde_json::json!({"cursor":"invalid"}));
        assert_eq!(terminal_theme_from_shared(&values),*base);
    }

    #[test]
    fn shared_terminal_padding_changes_viewport_and_ime_together() {
        let values=serde_json::json!({"terminal.fontWeight":700,"terminal.cursorOpacity":0.5,"terminal.paddingX":24.0,"terminal.paddingY":8.0});
        let appearance=TerminalGridAppearance::from_shared(values.as_object().unwrap());
        assert_eq!(appearance.font_weight,700);
        assert_eq!(appearance.cursor_opacity,0.5);
        assert_eq!(estimate_terminal_viewport_with_appearance(820.0,470.0,10.0,18.0,appearance),Some((77,25)));
        assert_eq!(terminal_ime_anchor_with_appearance((3,9),820.0,470.0,10.0,18.0,appearance),Some((114.0,62.0)));
        let zero=TerminalGridAppearance{padding_x:0.0,padding_y:0.0,..appearance};
        assert_eq!(estimate_terminal_viewport_with_appearance(820.0,470.0,10.0,18.0,zero),Some((82,26)));
        let invalid=TerminalGridAppearance{padding_x:f32::NAN,..appearance};
        assert!(estimate_terminal_viewport_with_appearance(820.0,470.0,10.0,18.0,invalid).is_none());
        assert!(terminal_ime_anchor_with_appearance((3,9),820.0,470.0,10.0,18.0,invalid).is_none());
        let empty=serde_json::Map::new();
        assert_eq!(TerminalGridAppearance::from_shared(&empty),TerminalGridAppearance::default());
    }

    #[test]
    fn terminal_ime_anchor_accounts_for_reserved_top_and_remaining_height() {
        let appearance = TerminalGridAppearance::default();
        assert_eq!(
            terminal_ime_anchor_with_top_inset((0, 0), 400.0, 200.0, 10.0, 18.0, appearance, 32.0),
            Some((12.0, 44.0)),
        );
        assert_eq!(
            terminal_ime_anchor_with_top_inset((u16::MAX, u16::MAX), 400.0, 200.0, 10.0, 18.0, appearance, 32.0),
            Some((372.0, 170.0)),
        );
        assert!(terminal_ime_anchor_with_top_inset((0, 0), 400.0, 200.0, 10.0, 18.0, appearance, 180.0).is_none());
        assert!(terminal_ime_anchor_with_top_inset((0, 0), 400.0, 200.0, 10.0, 18.0, appearance, f32::NAN).is_none());
    }

    #[test]
    fn shared_terminal_line_height_keeps_pty_rows_and_ime_anchor_in_sync() {
        let tight = estimate_terminal_viewport_with_line_height(820.0, 470.0, 14.0, 0.8).unwrap();
        let loose = estimate_terminal_viewport_with_line_height(820.0, 470.0, 14.0, 2.4).unwrap();
        assert_eq!(tight.0, loose.0, "Line height must not change PTY width");
        assert!(
            tight.1 > loose.1,
            "Larger line height reduces Host PTY rows"
        );
        let compact_ime =
            terminal_ime_anchor_with_line_height((11, 20), 820.0, 470.0, 14.0, 0.8).unwrap();
        let loose_ime =
            terminal_ime_anchor_with_line_height((11, 20), 820.0, 470.0, 14.0, 2.4).unwrap();
        assert!(
            loose_ime.1 > compact_ime.1,
            "IME anchor must match visible cursor row"
        );
        assert!(estimate_terminal_viewport_with_line_height(820.0, 470.0, 14.0, 0.7).is_none());
        assert!(
            terminal_ime_anchor_with_line_height((0, 0), 820.0, 470.0, 14.0, f32::NAN).is_none()
        );
        assert_eq!(
            estimate_terminal_viewport_with_line_height(1200.0, 600.0, 13.0, 1.3),
            estimate_terminal_viewport(1200.0, 600.0, 13.0)
        );
    }

    #[test]
    fn wide_viewport_estimation_does_not_letterbox_at_240_columns() {
        let (cols, rows) = estimate_terminal_viewport_with_line_height(3030.0, 920.0, 14.0, 1.3)
            .expect("large Windows viewport");
        assert!(cols > 240, "Host supports more than 240 columns: {cols}");
        assert!(cols <= 512);
        assert!(rows >= 40);
    }

    #[test]
    fn auto_resize_waits_for_inflight_pty_and_keeps_latest_geometry() {
        let start = std::time::Instant::now();
        let ms = |n| start + std::time::Duration::from_millis(n);
        let target = TerminalTabContextTarget {
            handle: "term-a".into(),
            workspace_id: "ws".into(),
            tab_id: "tab".into(),
            generation: 4,
            workspace_generation: 7,
        };
        let proposal = |cols, rows| TerminalViewportProposal {
            target: target.clone(), cols, rows,
        };
        let mut gate = TerminalAutoResizeGate::default();
        gate.observe(vec![proposal(80, 24)], start);
        assert_eq!(gate.take_ready(ms(300)), vec![proposal(80, 24)]);
        let inflight = vec![target.handle.clone()];
        gate.observe(vec![proposal(100, 30)], ms(310));
        assert!(gate.take_ready_excluding(ms(650), &inflight).is_empty());
        gate.observe(vec![proposal(140, 45)], ms(660));
        assert!(gate.take_ready_excluding(ms(1000), &inflight).is_empty());
        assert!(!gate.can_apply_response(&proposal(80, 24)));
        assert_eq!(gate.take_ready_excluding(ms(1001), &[]), vec![proposal(140, 45)]);
        assert!(gate.can_apply_response(&proposal(140, 45)));
        assert!(gate.take_ready(ms(1500)).is_empty());
    }

    #[test]
    fn auto_resize_coalesces_visible_host_identity_and_new_dimensions() {
        let start = std::time::Instant::now();

        let tab = TerminalTabContextTarget {
            handle: "term-a".into(),
            workspace_id: "ws".into(),
            tab_id: "tab".into(),
            generation: 4,
            workspace_generation: 7,
        };
        let first = TerminalViewportProposal {
            target: tab.clone(),
            cols: 80,
            rows: 24,
        };
        let second = TerminalViewportProposal {
            target: tab.clone(),
            cols: 120,
            rows: 36,
        };
        let mut gate = TerminalAutoResizeGate::default();
        gate.observe(vec![first.clone()], start);
        assert!(gate
            .take_ready(start + std::time::Duration::from_millis(299))
            .is_empty());
        gate.observe(
            vec![second.clone()],
            start + std::time::Duration::from_millis(100),
        );
        assert!(gate
            .take_ready(start + std::time::Duration::from_millis(350))
            .is_empty());
        assert_eq!(
            gate.take_ready(start + std::time::Duration::from_millis(401)),
            vec![second.clone()]
        );
        gate.observe(
            vec![second.clone()],
            start + std::time::Duration::from_millis(420),
        );
        assert!(gate
            .take_ready(start + std::time::Duration::from_millis(1600))
            .is_empty());
        let mut recycled = tab.clone();
        recycled.tab_id = "new-tab".into();
        let changed = TerminalViewportProposal {
            target: recycled,
            cols: 120,
            rows: 36,
        };
        gate.observe(
            vec![changed.clone()],
            start + std::time::Duration::from_millis(1700),
        );
        assert_eq!(
            gate.take_ready(start + std::time::Duration::from_millis(2100)),
            vec![changed]
        );
        gate.observe(vec![], start + std::time::Duration::from_millis(2200));
        gate.observe(
            vec![second.clone()],
            start + std::time::Duration::from_millis(2300),
        );
        assert_eq!(
            gate.take_ready(start + std::time::Duration::from_millis(2600)),
            vec![second]
        );
        gate.clear();
        assert!(gate
            .take_ready(start + std::time::Duration::from_millis(3000))
            .is_empty());
    }

    #[test]
    fn auto_resize_deadline_dispatches_after_one_observation_without_another_event() {
        let start = std::time::Instant::now();
        let proposal = TerminalViewportProposal {
            target: TerminalTabContextTarget {
                handle: "term-once".into(),
                workspace_id: "ws".into(),
                tab_id: "tab".into(),
                generation: 1,
                workspace_generation: 2,
            },
            cols: 100,
            rows: 32,
        };
        let mut gate = TerminalAutoResizeGate::default();
        gate.observe(vec![proposal.clone()], start);
        let deadline = gate.next_wake_deadline(&[]).expect("pending viewport deadline");
        assert_eq!(deadline, start + std::time::Duration::from_millis(300));
        assert_eq!(gate.take_ready(deadline), vec![proposal.clone()]);
        assert!(gate
            .take_ready(deadline + std::time::Duration::from_millis(300))
            .is_empty());
    }

    #[test]
    fn manual_resize_preserves_preset_until_pane_geometry_changes() {
        let target = TerminalTabContextTarget {
            handle: "term".into(),
            workspace_id: "ws".into(),
            tab_id: "tab".into(),
            generation: 1,
            workspace_generation: 2,
        };
        let start = std::time::Instant::now();
        let first = TerminalViewportProposal {
            target: target.clone(),
            cols: 84,
            rows: 25,
        };
        let second = TerminalViewportProposal {
            target: target.clone(),
            cols: 96,
            rows: 30,
        };
        let mut gate = TerminalAutoResizeGate::default();
        gate.observe(vec![first.clone()], start);
        gate.suspend_until_changed(&target);
        gate.observe(vec![first], start + std::time::Duration::from_secs(2));
        assert!(gate
            .take_ready(start + std::time::Duration::from_secs(4))
            .is_empty());
        gate.observe(
            vec![second.clone()],
            start + std::time::Duration::from_secs(5),
        );
        assert_eq!(
            gate.take_ready(start + std::time::Duration::from_millis(5300)),
            vec![second]
        );
    }

    #[test]
    fn manual_resize_invalidates_inflight_auto_reply_until_geometry_changes() {
        let now = std::time::Instant::now();
        let target = TerminalTabContextTarget {
            handle: "pty".into(),
            workspace_id: "ws".into(),
            tab_id: "tab".into(),
            generation: 1,
            workspace_generation: 1,
        };
        let first = TerminalViewportProposal {
            target: target.clone(), cols: 90, rows: 30,
        };
        let next = TerminalViewportProposal {
            target: target.clone(), cols: 130, rows: 45,
        };
        let mut gate = TerminalAutoResizeGate::default();
        gate.observe(vec![first.clone()], now);
        assert_eq!(
            gate.take_ready(now + std::time::Duration::from_millis(310)),
            vec![first.clone()],
        );
        assert!(gate.can_apply_response(&first));
        gate.suspend_until_changed(&target);
        assert!(!gate.can_apply_response(&first));
        gate.observe(
            vec![first.clone()],
            now + std::time::Duration::from_millis(320),
        );
        assert!(gate
            .take_ready(now + std::time::Duration::from_secs(3))
            .is_empty());
        gate.observe(vec![next.clone()], now + std::time::Duration::from_secs(4));
        assert_eq!(
            gate.take_ready(now + std::time::Duration::from_millis(4310)),
            vec![next.clone()],
        );
        assert!(gate.can_apply_response(&next));
    }

    #[test]
    fn host_resize_disposition_is_explicit_and_legacy_compatible() {
        assert_eq!(
            TerminalResizeOutcome::from_host_payload(&serde_json::json!({
                "applied": true, "deferred": false, "cols": 100, "rows": 30
            })),
            TerminalResizeOutcome::Applied,
        );
        assert_eq!(
            TerminalResizeOutcome::from_host_payload(&serde_json::json!({
                "applied": false, "deferred": true, "cols": 48, "rows": 22
            })),
            TerminalResizeOutcome::Deferred,
        );
        assert_eq!(
            TerminalResizeOutcome::from_host_payload(&serde_json::json!({})),
            TerminalResizeOutcome::LegacyUnconfirmed,
        );
        assert!(!TerminalResizeOutcome::Deferred.may_update_preview());
        assert!(TerminalResizeOutcome::Applied.may_update_preview());
        assert!(TerminalResizeOutcome::LegacyUnconfirmed.may_update_preview());
    }

    #[test]
    fn stale_host_resize_reply_must_not_overwrite_newer_viewport() {
        let now = std::time::Instant::now();
        let target = TerminalTabContextTarget {
            handle: "same-host".into(),
            workspace_id: "ws".into(),
            tab_id: "tab".into(),
            generation: 4,
            workspace_generation: 7,
        };
        let old = TerminalViewportProposal {
            target: target.clone(), cols: 80, rows: 24,
        };
        let latest = TerminalViewportProposal {
            target, cols: 120, rows: 40,
        };
        let mut gate = TerminalAutoResizeGate::default();
        gate.observe(vec![old.clone()], now);
        assert_eq!(
            gate.take_ready(now + std::time::Duration::from_millis(310)),
            vec![old.clone()],
        );
        assert!(gate.can_apply_response(&old));
        gate.observe(
            vec![latest.clone()],
            now + std::time::Duration::from_millis(320),
        );
        assert!(
            !gate.can_apply_response(&old),
            "newer pending dimensions win"
        );
        assert!(!gate.can_apply_response(&latest), "not yet sent to Host");
        assert_eq!(
            gate.take_ready(now + std::time::Duration::from_millis(630)),
            vec![latest.clone()],
        );
        assert!(!gate.can_apply_response(&old), "older response must remain stale");
        assert!(gate.can_apply_response(&latest));
        gate.observe(vec![], now + std::time::Duration::from_secs(2));
        assert!(!gate.can_apply_response(&latest), "hidden tab invalidates reply");
    }

    #[test]
    fn three_visible_terminal_previews_each_receive_an_auto_resize() {
        let now = std::time::Instant::now();
        let proposals = (0..3)
            .map(|index| TerminalViewportProposal {
                target: TerminalTabContextTarget {
                    handle: format!("pty-{index}"),
                    workspace_id: "workspace".into(),
                    tab_id: format!("tab-{index}"),
                    generation: 1,
                    workspace_generation: 1,
                },
                cols: 100 - index * 10,
                rows: 30 - index * 5,
            })
            .collect::<Vec<_>>();
        let mut gate = TerminalAutoResizeGate::default();
        gate.observe(proposals.clone(), now);
        assert_eq!(
            gate.take_ready(now + std::time::Duration::from_millis(301)),
            proposals,
        );
    }

    #[test]
    fn duplicated_host_viewport_stabilizes_on_smallest_visible_size() {
        let now = std::time::Instant::now();
        let target = TerminalTabContextTarget {
            handle: "same-host".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab".into(),
            generation: 1,
            workspace_generation: 1,
        };
        let large = TerminalViewportProposal {
            target: target.clone(),
            cols: 145,
            rows: 35,
        };
        let small = TerminalViewportProposal {
            target,
            cols: 90,
            rows: 20,
        };
        let mut gate = TerminalAutoResizeGate::default();
        gate.observe(vec![large.clone(), small.clone()], now);
        // The Host appears in both panes and their enumeration order flips.
        gate.observe(
            vec![small.clone(), large],
            now + std::time::Duration::from_millis(180),
        );
        assert_eq!(
            gate.take_ready(now + std::time::Duration::from_millis(310)),
            vec![small.clone()],
        );
        gate.observe(vec![small], now + std::time::Duration::from_secs(1));
        assert!(gate.take_ready(now + std::time::Duration::from_secs(2)).is_empty());
    }

    #[test]
    fn terminal_grid_viewport_and_ime_share_configured_padding_and_clamp() {
        let appearance = TerminalGridAppearance {
            padding_x: 16.0,
            padding_y: 4.0,
            ..TerminalGridAppearance::default()
        };
        assert_eq!(
            estimate_terminal_viewport_with_appearance(324.0, 104.0, 8.0, 16.0, appearance),
            Some((36, 6)),
        );
        assert_eq!(
            terminal_ime_anchor_with_appearance((u16::MAX, u16::MAX), 324.0, 104.0, 8.0, 16.0, appearance),
            Some((296.0, 84.0)),
        );
        let invalid = TerminalGridAppearance { padding_x: f32::NAN, ..appearance };
        assert!(estimate_terminal_viewport_with_appearance(324.0, 104.0, 8.0, 16.0, invalid).is_none());
        assert!(terminal_ime_anchor_with_appearance((0, 0), 324.0, 104.0, 8.0, 16.0, invalid).is_none());
    }

    #[test]
    fn alacritty_pointer_selection_supports_cells_cjk_and_survives_same_tab_output() {
        let mut screen = VtScreen::new(5, 40);
        screen.feed("A中Bcd\r\n12345\r\n");
        let target = TerminalTabContextTarget {
            handle: "pty-1".into(),
            workspace_id: "ws-1".into(),
            tab_id: "tab-1".into(),
            generation: 1,
            workspace_generation: 1,
        };
        let mut selection =
            TerminalLineSelection::begin_pointer(target.clone(), &screen, 0, 1, false)
                .unwrap();
        // Plain click without moving does not create a copyable selection.
        assert!(!selection.has_explicit_selection());
        assert!(selection.word_columns(0).is_none());
        assert!(selection.copyable_text(&target, &screen).is_none());

        // Dragging across CJK wide cell to next row selects exact characters.
        assert!(selection.extend_pointer(&target, &screen, 1, 2));
        assert!(selection.has_explicit_selection());
        assert_eq!(selection.word_columns(0), Some(1..40));
        assert_eq!(selection.word_columns(1), Some(0..3));
        assert_eq!(
            selection.copyable_text(&target, &screen).as_deref(),
            Some("中Bcd\n123")
        );
        selection.finish();

        // Subsequent PTY output on the SAME tab must not lose the user's finished selection.
        screen.feed("spinner tick\r\n");
        assert!(selection.is_current_on_screen(&target, &screen));
        assert_eq!(
            selection.copyable_text(&target, &screen).as_deref(),
            Some("中Bcd\n123")
        );

        // A recycled or different tab must NEVER copy another tab's selection.
        let other = TerminalTabContextTarget {
            tab_id: "tab-2".into(),
            ..target.clone()
        };
        assert!(selection.copyable_text(&other, &screen).is_none());

        // Triple-click line selection immediately exposes explicit selection.
        let line = TerminalLineSelection::begin_line(target.clone(), &screen, 0).unwrap();
        assert!(line.has_explicit_selection());
        assert_eq!(
            line.copyable_text(&target, &screen).as_deref(),
            Some("A中Bcd")
        );
    }

    #[test]
    fn late_raw_key_reply_cannot_discard_keys_for_a_new_active_host() {
        let first = TerminalTabContextTarget {
            handle: "pty-a".into(),
            workspace_id: "ws".into(),
            tab_id: "tab-a".into(),
            generation: 1,
            workspace_generation: 7,
        };
        let second = TerminalTabContextTarget {
            handle: "pty-b".into(),
            tab_id: "tab-b".into(),
            ..first.clone()
        };
        // B keys arrive while A's asynchronous CLI write is still running.
        // A's success OR failure must permit the still-live B queue to flush.
        assert!(raw_key_reply_may_drain(
            &first,
            Some(&second),
            Some(&second),
            true,
            true,
        ));
        assert!(raw_key_reply_may_drain(
            &first,
            Some(&second),
            Some(&second),
            true,
            false,
        ));
        // A failure for the currently active A is not silently ignored.
        assert!(!raw_key_reply_may_drain(
            &first,
            Some(&first),
            Some(&first),
            true,
            false,
        ));
        assert!(raw_key_reply_may_drain(
            &first,
            Some(&first),
            Some(&first),
            true,
            true,
        ));
        // Neither a stale tab identity nor a stopped session can receive
        // queued keyboard data, even if the Host reuses the same handle.
        let reused = TerminalTabContextTarget {
            tab_id: "new-tab-a".into(),
            ..first.clone()
        };
        assert!(!raw_key_reply_may_drain(
            &first,
            Some(&first),
            Some(&reused),
            true,
            true,
        ));
        assert!(!raw_key_reply_may_drain(
            &first,
            Some(&second),
            Some(&second),
            false,
            true,
        ));
        assert!(!raw_key_reply_may_drain(
            &first,
            None,
            Some(&second),
            true,
            true,
        ));
    }

    #[test]
    fn native_parse_budget_restarts_after_host_cursor_reset_or_truncation() {
        let s = session("pty-1");
        let started = Instant::now();
        let mut rewind_tab = TerminalTab::new(&s, 1, DEFAULT_SCROLLBACK_LINES);
        rewind_tab
            .parse_budget
            .observe(started, 16 * 1024, Duration::from_millis(1));
        assert_eq!(rewind_tab.parse_budget.max_read_bytes(), 24 * 1024);
        rewind_tab.next_cursor = Some(500);
        assert!(rewind_tab.apply(chunk("pty-1", 0, 10, "reset")));
        assert_eq!(rewind_tab.parse_budget.max_read_bytes(), 16 * 1024);

        let mut truncated_tab = TerminalTab::new(&s, 2, DEFAULT_SCROLLBACK_LINES);
        truncated_tab
            .parse_budget
            .observe(started, 16 * 1024, Duration::from_millis(1));
        assert_eq!(truncated_tab.parse_budget.max_read_bytes(), 24 * 1024);
        let mut truncated = chunk("pty-1", 0, 10, "snapshot");
        truncated.truncated = true;
        assert!(truncated_tab.apply(truncated));
        assert_eq!(truncated_tab.parse_budget.max_read_bytes(), 16 * 1024);
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    #[test]
    fn ghostty_pointer_reports_right_middle_and_hover_only_in_tracking_mode(){
        let mut screen=VtScreen::new(5,40);
        screen.start_ghostty(true);
        let sample=TerminalPointerSample{row:1,column:2,x_fraction:0.2,y_fraction:0.4,cell_width:16,cell_height:32};
        let route=|screen:&VtScreen,action|terminal_pointer_route(screen,sample,action,false,false,false,false);
        assert_eq!(route(&screen,TerminalPointerAction::ButtonPress(TerminalPointerButton::Right)),TerminalPointerRoute::Local);
        screen.feed_ghostty_raw(b"\x1b[?1003h\x1b[?1006h");
        assert_eq!(route(&screen,TerminalPointerAction::ButtonPress(TerminalPointerButton::Right)),TerminalPointerRoute::Report("\x1b[<2;3;2M".into()));
        assert_eq!(route(&screen,TerminalPointerAction::ButtonRelease(TerminalPointerButton::Right)),TerminalPointerRoute::Report("\x1b[<2;3;2m".into()));
        assert_eq!(route(&screen,TerminalPointerAction::ButtonPress(TerminalPointerButton::Middle)),TerminalPointerRoute::Report("\x1b[<1;3;2M".into()));
        assert_eq!(route(&screen,TerminalPointerAction::ButtonRelease(TerminalPointerButton::Middle)),TerminalPointerRoute::Report("\x1b[<1;3;2m".into()));
        let hover=TerminalPointerSample{column:3,..sample};
        assert_eq!(terminal_pointer_route(&screen,hover,TerminalPointerAction::Motion,false,false,false,false),TerminalPointerRoute::Report("\x1b[<35;4;2M".into()));
        assert_eq!(terminal_pointer_route(&screen,hover,TerminalPointerAction::Motion,false,false,false,false),TerminalPointerRoute::Consumed);
        assert_eq!(terminal_pointer_route(&screen,hover,TerminalPointerAction::Motion,true,false,false,false),TerminalPointerRoute::Local);
    }

    #[test]
    fn direct_agent_reply_must_bind_host_tab_type_and_executable_before_session_attach() {
        let exe = std::env::current_exe().unwrap();
        let exe = exe.to_string_lossy().into_owned();
        let response = serde_json::json!({
            "tab": {
                "id": "tab-pty-1",
                "workspaceId": "workspace-1",
                "kind": "terminal",
                "payload": {
                    "terminalSessionId": "pty-1",
                    "agentType": "codex",
                    "spawnOnCreate": true,
                    "initialManagedAgentLaunch": {"executable": exe, "arguments":[]}
                }
            },
            "attachment": {"sessionId": "pty-1", "workspaceId":"workspace-1", "tabId":"tab-pty-1"}
        });
        let expected =
            parse_created_agent_terminal(&response, "workspace-1", "codex", &exe).unwrap();
        assert_eq!(expected.handle, "pty-1");
        assert_eq!(expected.tab_id, "tab-pty-1");
        for wrong in ["claude", "unknown-agent"] {
            assert!(parse_created_agent_terminal(&response, "workspace-1", wrong, &exe).is_err());
        }
        let mut swapped = response.clone();
        swapped["tab"]["payload"]["initialManagedAgentLaunch"]["executable"] =
            serde_json::json!("C:/wrong-agent.exe");
        assert!(parse_created_agent_terminal(&swapped, "workspace-1", "codex", &exe).is_err());
        swapped = response.clone();
        swapped["tab"]["payload"]["agentType"] = serde_json::Value::Null;
        assert!(parse_created_agent_terminal(&swapped, "workspace-1", "codex", &exe).is_err());
        swapped = response.clone();
        swapped["attachment"]["sessionId"] = serde_json::json!("other-pty");
        assert!(parse_created_agent_terminal(&swapped, "workspace-1", "codex", &exe).is_err());
    }

    #[test]
    fn direct_agent_hook_delay_can_confirm_running_pty_only_after_verified_reply() {
        let mut flow = TerminalCreateFlow::default();
        let request = flow.start_request().unwrap();
        let mut sess = session("pty-no-hook");
        sess.agent_type = None;
        let created = CreatedHostTerminal {
            handle: sess.handle.clone(),
            workspace_id: sess.workspace_id.clone(),
            tab_id: sess.tab_id.clone(),
        };
        assert!(flow.finish_request(request, created.clone()));
        assert_eq!(
            flow.confirm_sessions_with_host_verified_agent(&[sess.clone()], "codex"),
            Some(created.clone()),
            "A Host-verified Agent PTY must not block on delayed Hook presence",
        );
        let mut stopped = sess.clone();
        stopped.running = false;
        let mut flow = TerminalCreateFlow::default();
        let request = flow.start_request().unwrap();
        assert!(flow.finish_request(request, created.clone()));
        assert!(flow
            .confirm_sessions_with_host_verified_agent(&[stopped], "codex")
            .is_none());
        let mut mismatch = sess;
        mismatch.agent_type = Some("claude".into());
        assert!(flow
            .confirm_sessions_with_host_verified_agent(&[mismatch], "codex")
            .is_none());
        assert!(flow.is_waiting());
    }

    #[test]
    fn direct_agent_status_separates_live_host_pty_from_hook_identity() {
        let mut session = session("pty-feedback");
        session.agent_type = None;
        assert_eq!(
            direct_agent_ready_feedback(&session, "codex"),
            Some("Host PTY ready; Agent Hook not yet detected"),
            "A real interactive PTY must not be mislabeled 'Agent starting' forever"
        );
        session.agent_type = Some("codex".into());
        assert_eq!(
            direct_agent_ready_feedback(&session, "codex"),
            Some("Host PTY ready; Agent Hook recognized")
        );
        session.agent_type = Some("claude".into());
        assert!(direct_agent_ready_feedback(&session, "codex").is_none());
        session.running = false;
        assert!(direct_agent_ready_feedback(&session, "claude").is_none());
    }

    #[test]
    fn direct_agent_confirmation_requires_correct_running_agent_not_only_same_host_tab() {
        let mut flow = TerminalCreateFlow::default();
        let request = flow.start_request().unwrap();
        let sess = session("pty-1");
        let created = CreatedHostTerminal {
            handle: sess.handle.clone(),
            workspace_id: sess.workspace_id.clone(),
            tab_id: sess.tab_id.clone(),
        };
        assert!(flow.finish_request(request, created.clone()));
        assert!(flow
            .confirm_sessions_with_agent(&[sess.clone()], Some("claude"))
            .is_none());
        assert!(flow.is_waiting());
        assert_eq!(
            flow.confirm_sessions_with_agent(&[sess], Some("codex")),
            Some(created)
        );
    }

    #[test]
    fn parses_registered_workspace_list_shape() {
        let value = json!({
            "items": [
                {"id":"ws-1", "path":"C:/repo/one"},
                {"id":"ws-2", "path":"/home/user/two"}
            ]
        });
        let items = parse_registered_workspaces(&value).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "ws-1");
        assert_eq!(items[0].path, PathBuf::from("C:/repo/one"));
        assert_eq!(items[1].path, PathBuf::from("/home/user/two"));
        assert!(parse_registered_workspaces(&json!({"items":[{"id":"ws-1"}]})).is_err());
        assert!(parse_registered_workspaces(&json!({"items":[{"id":"ws-1","path":""}]})).is_err());
        assert!(parse_registered_workspaces(&json!({"kind":"workspaces"})).is_err());
        assert!(parse_registered_workspaces(&json!({"items":[
            {"id":"ws-1","path":"/a"},{"id":"ws-1","path":"/b"}
        ]}))
        .is_err());
        let oversized = json!({"items": (0..=MAX_HOST_WORKSPACES)
            .map(|i| json!({"id":format!("ws-{i}"),"path":"/p"}))
            .collect::<Vec<_>>()});
        assert!(parse_registered_workspaces(&oversized).is_err());
    }

    #[test]
    fn terminal_list_must_reject_empty_or_control_laden_host_identity() {
        let valid = json!({"items":[{"handle":"term-1","workspaceId":"ws-1","tabId":"tab-1","running":true}]});
        assert_eq!(parse_terminal_list(&valid).unwrap().len(), 1);
        for bad_workspace in ["", "ws\nother", "ws\0other", "ws\\other"] {
            let reply = json!({"items":[{"handle":"term-1","workspaceId":bad_workspace,"tabId":"tab-1","running":true}]});
            assert!(
                parse_terminal_list(&reply).is_err(),
                "accepted workspace id {bad_workspace:?}"
            );
        }
        for bad_tab in ["", "tab\rspoof", "tab/other"] {
            let reply = json!({"items":[{"handle":"term-1","workspaceId":"ws-1","tabId":bad_tab,"running":true}]});
            assert!(
                parse_terminal_list(&reply).is_err(),
                "accepted tab id {bad_tab:?}"
            );
        }
    }

    #[test]
    fn registered_workspace_selection_is_canonical_exact_and_unique() {
        let project = tempfile::tempdir().unwrap();
        let unrelated = tempfile::tempdir().unwrap();
        let project_root = dunce::canonicalize(project.path()).unwrap();
        let unrelated_root = dunce::canonicalize(unrelated.path()).unwrap();
        let registered = vec![
            RegisteredHostWorkspace {
                id: "ws-unrelated".into(),
                path: unrelated_root.clone(),
            },
            RegisteredHostWorkspace {
                id: "ws-project".into(),
                path: project_root.join("."),
            },
        ];
        assert_eq!(
            select_registered_host_workspace(&project_root, &registered).unwrap(),
            "ws-project"
        );
        assert_eq!(
            select_registered_host_workspace(&unrelated_root, &registered).unwrap(),
            "ws-unrelated"
        );
        assert_eq!(
            select_registered_host_workspace(&project_root, &registered[..1])
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        let ambiguous = vec![
            registered[1].clone(),
            RegisteredHostWorkspace {
                id: "ws-alias".into(),
                path: project_root.clone(),
            },
        ];
        assert_eq!(
            select_registered_host_workspace(&project_root, &ambiguous)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn created_terminal_confirmation_matches_workspace_tab_and_session() {
        let created = CreatedHostTerminal {
            handle: "term-1".into(),
            workspace_id: "workspace-1".into(),
            tab_id: "tab-term-1".into(),
        };
        let valid = session("term-1");
        assert!(created.matches_live_session(&valid));
        let mut wrong = valid.clone();
        wrong.tab_id = "old-tab".into();
        assert!(!created.matches_live_session(&wrong));
        wrong = valid.clone();
        wrong.workspace_id = "workspace-2".into();
        assert!(!created.matches_live_session(&wrong));
        wrong = valid;
        wrong.handle = "term-2".into();
        assert!(!created.matches_live_session(&wrong));
    }

    #[test]
    fn parses_created_terminal_and_rejects_workspace_mismatch() {
        let value = json!({
            "tab":{"id":"tab-1","workspaceId":"ws-1"},
            "attachment":{"sessionId":"term-9","workspaceId":"ws-1","tabId":"tab-1"}
        });
        let created = parse_created_terminal(&value, "ws-1").unwrap();
        assert_eq!(created.handle, "term-9");
        assert_eq!(created.workspace_id, "ws-1");
        assert_eq!(created.tab_id, "tab-1");
        // A reply for a different requested workspace is malformed.
        assert!(parse_created_terminal(&value, "ws-2").is_err());
        let spoofed_workspace = json!({
            "tab":{"id":"tab-1","workspaceId":"ws-2"},
            "attachment":{"sessionId":"term-9","workspaceId":"ws-1","tabId":"tab-1"}
        });
        assert!(parse_created_terminal(&spoofed_workspace, "ws-1").is_err());
        let mismatched_tab = json!({
            "tab":{"id":"tab-1","workspaceId":"ws-1"},
            "attachment":{"sessionId":"term-9","workspaceId":"ws-1","tabId":"tab-2"}
        });
        assert!(parse_created_terminal(&mismatched_tab, "ws-1").is_err());
        assert!(parse_created_terminal(
            &json!({"tab":{"id":"tab-1","workspaceId":"ws-1"}}),
            "ws-1"
        )
        .is_err());
        let bad_handle = json!({
            "tab":{"id":"tab-1","workspaceId":"ws-1"},
            "attachment":{"sessionId":"bad\nhandle","workspaceId":"ws-1","tabId":"tab-1"}
        });
        assert!(parse_created_terminal(&bad_handle, "ws-1").is_err());
    }

    #[test]
    fn parses_actual_host_creation_without_attachment_workspace_or_tab_fields() {
        // The live CLI Host returns session identity in attachment and the
        // workspace/tab correlation in tab + tab.payload, NOT attachment.
        let value = json!({
            "tab":{
                "id":"tab-live","workspaceId":"ws-live","kind":"terminal",
                "payload":{"source":"mobile","terminalSessionId":"session-live"}
            },
            "attachment":{
                "sessionId":"session-live","created":true,"running":true,
                "snapshotCols":80,"snapshotRows":24
            }
        });
        let created = parse_created_terminal(&value, "ws-live").unwrap();
        assert_eq!(created.handle, "session-live");
        assert_eq!(created.workspace_id, "ws-live");
        assert_eq!(created.tab_id, "tab-live");

        let mut wrong_session = value.clone();
        wrong_session["tab"]["payload"]["terminalSessionId"] = json!("other-session");
        assert!(parse_created_terminal(&wrong_session, "ws-live").is_err());

        let mut missing_proof = value.clone();
        missing_proof["tab"]["payload"] = json!({});
        assert!(parse_created_terminal(&missing_proof, "ws-live").is_err());

        let mut mismatched_workspace = value.clone();
        mismatched_workspace["attachment"]["workspaceId"] = json!("other-workspace");
        assert!(parse_created_terminal(&mismatched_workspace, "ws-live").is_err());

        let mut mismatched_tab = value.clone();
        mismatched_tab["attachment"]["tabId"] = json!("other-tab");
        assert!(parse_created_terminal(&mismatched_tab, "ws-live").is_err());
    }

    #[test]
    fn parses_actual_host_terminal_list_shape() {
        let value = json!({
            "kind": "terminals",
            "items": [
                {"handle":"term-1", "workspaceId":"workspace-1", "tabId":"tab-1",
                 "running":true, "agentType":"codex", "agentState":"working"},
                {"handle":"term-2", "workspaceId":"workspace-2", "tabId":"tab-2",
                 "running":false, "agentType":null}
            ]
        });
        let items = parse_terminal_list(&value).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[0].label().contains("codex"));
        assert!(!items[1].running);
        assert!(parse_terminal_list(&json!({"items":[{"handle": "bad\\nvalue"}]})).is_err());
        assert!(parse_terminal_list(&json!({"kind":"terminals"})).is_err());
    }

    #[test]
    fn host_agent_status_distinguishes_four_states_from_process_running() {
        let items = ["working", "waiting", "blocked", "done"]
            .into_iter()
            .enumerate()
            .map(|(i, state)| {
                json!({
                    "handle":format!("term-{i}"), "workspaceId":"workspace-1",
                    "tabId":format!("tab-{i}"), "running":true,
                    "agentType":"claude", "agentState":state,
                    "interrupted":state == "done"
                })
            })
            .collect::<Vec<_>>();
        let parsed = parse_terminal_list(&json!({"items":items})).unwrap();
        assert_eq!(
            parsed.iter().map(|s| s.agent_state).collect::<Vec<_>>(),
            vec![
                Some(AgentActivityState::Working),
                Some(AgentActivityState::Waiting),
                Some(AgentActivityState::Blocked),
                Some(AgentActivityState::Done),
            ]
        );
        assert!(parsed[1].running, "a waiting agent still owns a live PTY");
        assert!(parsed[1].label().contains("waiting"));
        assert!(parsed[3].interrupted);
        assert!(parsed[3].label().contains("interrupted"));
    }

    #[test]
    fn an_open_card_counts_only_for_a_running_agent() {
        let parsed = parse_terminal_list(&json!({"items":[
            {"handle":"p1","workspaceId":"w","tabId":"t1","running":true,
             "agentType":"codex","agentState":"done","awaitsConfirmation":true},
            {"handle":"p2","workspaceId":"w","tabId":"t2","running":false,
             "agentType":"codex","awaitsConfirmation":true}
        ]}))
        .unwrap();
        assert_eq!(parsed[0].shown_state(), Some(AgentActivityState::Waiting));
        assert_eq!(parsed[0].agent_state, Some(AgentActivityState::Done));
        assert!(!parsed[1].awaits_confirmation);
    }

    #[test]
    fn unproven_or_stopped_agent_status_never_defaults_to_working() {
        let parsed = parse_terminal_list(&json!({"items":[
            {"handle":"p1","workspaceId":"w","tabId":"t1","running":true,
             "agentType":"codex"},
            {"handle":"p2","workspaceId":"w","tabId":"t2","running":true,
             "agentType":"codex","agentState":"future-extension"},
            {"handle":"p3","workspaceId":"w","tabId":"t3","running":false,
             "agentType":"codex","agentState":"working"},
            {"handle":"p4","workspaceId":"w","tabId":"t4","running":true,
             "agentType":null,"agentState":"waiting"}
        ]}))
        .unwrap();
        assert!(parsed.iter().all(|s| s.agent_state.is_none()));
        assert!(parsed.iter().all(|s| !s.label().contains("working")));
    }

    #[test]
    fn display_identity_is_read_without_becoming_a_verified_agent() {
        let parsed = parse_terminal_list(&json!({"items":[
            {"handle":"p1","workspaceId":"w","tabId":"t1","running":true,
             "agentType":null,"displayAgentType":"claude"},
            {"handle":"p2","workspaceId":"w","tabId":"t2","running":true,
             "agentType":"codex"},
            {"handle":"p3","workspaceId":"w","tabId":"t3","running":false,
             "displayAgentType":"claude"},
            {"handle":"p4","workspaceId":"w","tabId":"t4","running":true,
             "displayAgentType":" "}
        ]}))
        .unwrap();
        assert_eq!(
            parsed.iter().map(TerminalSession::display_agent).collect::<Vec<_>>(),
            [Some("claude"), Some("codex"), None, None]
        );
        assert_eq!(parsed[0].agent_type, None);
    }

    #[test]
    fn parses_cursor_and_rejects_host_handle_spoofing() {
        let value = json!({
            "handle":"term-1", "cursor":42, "nextCursor":50,
            "truncated":false,"running":true,"text":"八個"
        });
        let entry = parse_terminal_chunk(&value, "term-1").unwrap();
        assert_eq!(entry.next_cursor, 50);
        assert!(parse_terminal_chunk(&value, "term-2").is_err());
        assert!(parse_terminal_chunk(
            &json!({"handle":"term-1","cursor":50,"nextCursor":40,"text":""}),
            "term-1"
        )
        .is_err());
    }

    #[test]
    fn terminal_create_confirm_times_out_without_duplicate_pty_and_can_retry_listing() {
        let mut flow = TerminalCreateFlow::default();
        let request = flow.start_request().expect("first create allowed");
        assert!(
            flow.start_request().is_none(),
            "double click must not create twice"
        );
        let created = CreatedHostTerminal {
            handle: "term-1".into(),
            workspace_id: "workspace-1".into(),
            tab_id: "tab-term-1".into(),
        };
        assert!(flow.finish_request(request, created));
        assert!(
            flow.start_request().is_none(),
            "awaiting Host list is not a new create"
        );
        let mut refreshes = 0usize;
        for tick in 1..=TERMINAL_CONFIRM_TIMEOUT_TICKS {
            match flow.tick() {
                TerminalCreateTick::RefreshSessions => refreshes += 1,
                TerminalCreateTick::TimedOut => assert_eq!(tick, TERMINAL_CONFIRM_TIMEOUT_TICKS),
                TerminalCreateTick::None => {}
            }
        }
        assert!(refreshes > 0 && refreshes < TERMINAL_CONFIRM_TIMEOUT_TICKS as usize);
        assert!(flow.is_timed_out());
        assert!(
            flow.start_request().is_none(),
            "timeout must not start second PTY"
        );
        assert_eq!(flow.tick(), TerminalCreateTick::None);
        assert!(
            flow.retry_confirmation(),
            "retry only relists existing Host session"
        );
        assert!(flow.is_waiting());
    }

    #[test]
    fn terminal_create_cancel_drops_stale_host_callback_without_killing_session() {
        let mut flow = TerminalCreateFlow::default();
        let old_request = flow.start_request().unwrap();
        assert!(flow.cancel());
        let fresh_request = flow.start_request().unwrap();
        assert_ne!(old_request, fresh_request);
        let created = CreatedHostTerminal {
            handle: "term-old".into(),
            workspace_id: "workspace-1".into(),
            tab_id: "tab-old".into(),
        };
        assert!(!flow.finish_request(old_request, created.clone()));
        assert!(flow.is_creating());
        assert!(flow.finish_request(fresh_request, created));
        assert!(
            flow.cancel(),
            "cancel detaches UI expectation, never kills Host PTY"
        );
        assert!(flow.confirm_sessions(&[session("term-old")]).is_none());
        assert!(!flow.cancel());
    }

    #[test]
    fn terminal_create_confirmation_requires_all_three_id_fields() {
        let mut flow = TerminalCreateFlow::default();
        let id = flow.start_request().unwrap();
        let created = CreatedHostTerminal {
            handle: "term-1".into(),
            workspace_id: "workspace-1".into(),
            tab_id: "tab-term-1".into(),
        };
        assert!(flow.finish_request(id, created));
        let mut spoofed = session("term-1");
        spoofed.tab_id = "previous-tab".into();
        assert!(flow.confirm_sessions(&[spoofed]).is_none());
        assert!(flow.is_waiting());
        assert!(flow.confirm_sessions(&[session("term-2")]).is_none());
        assert!(flow.confirm_sessions(&[session("term-1")]).is_some());
        assert!(!flow.is_active());
        assert!(flow.start_request().is_some());
    }

    #[test]
    fn terminal_create_cannot_confirm_a_host_session_that_exited_before_attach() {
        let mut flow = TerminalCreateFlow::default();
        let request = flow.start_request().unwrap();
        let created = CreatedHostTerminal {
            handle: "term-1".into(),
            workspace_id: "workspace-1".into(),
            tab_id: "tab-term-1".into(),
        };
        assert!(flow.finish_request(request, created.clone()));

        let mut exited = session("term-1");
        exited.running = false;
        exited.agent_type = None;
        assert!(
            !created.matches_live_session(&exited),
            "a matching Host identity is not proof that its PTY is still running"
        );
        assert!(
            flow.confirm_sessions(&[exited]).is_none(),
            "an exited PTY must never become a successfully attached Terminal"
        );
        assert!(flow.is_waiting(), "keep the existing confirmation request");
        assert!(
            flow.start_request().is_none(),
            "do not spawn a second PTY while the first Host result is unresolved"
        );
    }

    #[test]
    fn terminal_create_rpc_failure_resets_state_but_rejects_stale_failures() {
        let mut flow = TerminalCreateFlow::default();
        let first = flow.start_request().unwrap();
        assert!(flow.fail_request(first));
        assert!(
            !flow.is_active(),
            "failure must reenable an intentional new request"
        );
        let second = flow.start_request().unwrap();
        assert_ne!(first, second);
        assert!(
            !flow.fail_request(first),
            "late failure must not cancel a new request"
        );
        assert!(flow.is_creating());
        assert!(flow.fail_request(second));
        assert!(!flow.is_active());
    }

    #[test]
    fn recovered_create_outcome_never_reissues_a_host_create() {
        let mut flow = TerminalCreateFlow::default();
        assert!(flow.restore_outcome_unknown());
        assert!(flow.is_outcome_unknown());
        assert!(flow.start_request().is_none());
        assert_eq!(flow.tick(), TerminalCreateTick::None);
        assert!(!flow.retry_confirmation());
        assert!(flow.confirm_sessions(&[session("term-1")]).is_none());
        assert!(!flow.restore_outcome_unknown());
        assert!(flow.cancel());
        assert!(flow.start_request().is_some());
    }

    #[test]
    fn ambiguous_terminal_creation_requires_manual_reconciliation_before_another_create() {
        let mut flow = TerminalCreateFlow::default();
        let request = flow.start_request().unwrap();
        assert!(flow.mark_request_outcome_unknown(request));
        assert!(flow.is_outcome_unknown());
        assert!(flow.is_active());
        assert!(
            flow.start_request().is_none(),
            "no blind duplicate Host create RPC"
        );
        assert!(!flow.mark_request_outcome_unknown(request));
        assert!(
            !flow.retry_confirmation(),
            "no unverified Host IDs to retry"
        );
        assert!(flow.confirm_sessions(&[session("term-1")]).is_none());
        assert!(
            flow.cancel(),
            "user deliberately dismisses after inspecting Host"
        );
        let next = flow.start_request().unwrap();
        assert_ne!(next, request);
        assert!(!flow.mark_request_outcome_unknown(request));
        assert!(flow.is_creating());
    }

    #[test]
    fn terminal_create_timeout_requires_explicit_retry_before_attach() {
        let mut flow = TerminalCreateFlow::default();
        let request = flow.start_request().unwrap();
        let created = CreatedHostTerminal {
            handle: "term-1".into(),
            workspace_id: "workspace-1".into(),
            tab_id: "tab-term-1".into(),
        };
        assert!(flow.finish_request(request, created));
        for _ in 0..TERMINAL_CONFIRM_TIMEOUT_TICKS {
            flow.tick();
        }
        assert!(flow.is_timed_out());
        assert!(flow.confirm_sessions(&[session("term-1")]).is_none());
        assert!(flow.retry_confirmation());
        assert_eq!(
            flow.confirm_sessions(&[session("term-1")])
                .map(|terminal| terminal.handle),
            Some("term-1".into())
        );
        assert!(!flow.is_active());
    }

    #[test]
    fn terminal_close_inspection_requires_verified_identity_and_distinguishes_busy(){
        let target=TerminalTabContextTarget{
            handle:"session-1".into(),workspace_id:"workspace-2".into(),tab_id:"tab-3".into(),
            generation:1,workspace_generation:1,
        };
        let idle=serde_json::json!({"sessionId":"session-1","workspaceId":"workspace-2","tabId":"tab-3",
            "running":true,"agentWorking":false,"checked":true,"processes":[]});
        assert_eq!(parse_terminal_close_inspection(&idle,&target).unwrap(),TerminalCloseInspection::Idle);
        let mut busy=idle.clone();
        busy["agentWorking"]=serde_json::json!(true);
        assert_eq!(parse_terminal_close_inspection(&busy,&target).unwrap(),TerminalCloseInspection::BusyAgent);
        busy["agentWorking"]=serde_json::json!(false);
        busy["processes"]=serde_json::json!([{"pid":42,"name":"cargo.exe"},{"pid":43,"name":"cargo.exe"}]);
        assert_eq!(parse_terminal_close_inspection(&busy,&target).unwrap(),TerminalCloseInspection::BusyProcesses(vec!["cargo.exe".into()]));
        busy["checked"]=serde_json::json!(false);
        assert_eq!(parse_terminal_close_inspection(&busy,&target).unwrap(),TerminalCloseInspection::Unknown);
        assert!(parse_terminal_close_inspection(&serde_json::json!({"processes":[]}),&target).is_err());
        let mut wrong=idle.clone();wrong["tabId"]=serde_json::json!("other-tab");
        assert!(parse_terminal_close_inspection(&wrong,&target).is_err());
        let mut stopped=idle.clone();stopped["running"]=serde_json::json!(false);
        assert_eq!(parse_terminal_close_inspection(&stopped,&target).unwrap(),TerminalCloseInspection::Idle);
        stopped["agentWorking"]=serde_json::json!(true);
        assert!(parse_terminal_close_inspection(&stopped,&target).is_err());
    }
}
