//! Global, read-only projection of Host-confirmed Agent sessions.
//!
//! This view is intentionally not tied to the currently selected workspace.
//! It neither starts a Host nor attaches to idle Terminal output. Navigation
//! reuses the existing verified Agent notice / draft-safe workspace switch.
use super::*;
use gpui_kit::component::checkbox::Checkbox;
use crate::dashboard_lane_ui::{LaneRow, MeasuredLane};
use std::borrow::Borrow;

#[derive(Clone, Debug)]
pub(super) struct GlobalHistoryPreview {
    title: String,
    goal: String,
    progress: String,
    match_field: String,
    provider: String,
    account: String,
    project: String,
    workspace: String,
    native_id: String,
}

/// A recycled history card must not reinterpret an index in a newer search,
/// even when the new result happens to carry the same source identity.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HistoryResultTarget {
    revision: u64,
    index: usize,
    source: String,
}

impl HistoryResultTarget {
    fn matches(&self, revision: u64, hits: &[GlobalHistoryPreview]) -> bool {
        self.revision == revision
            && hits.get(self.index).is_some_and(|hit| history_source_identity(hit) == self.source)
    }
}

// Keep readable multi-line previews bounded without truncating to one line.
fn dashboard_card_preview(text: &str, cap: usize, lines: usize) -> String {
    let mut preview = String::new();
    let mut line_count = 1;
    for (index, ch) in text.chars().enumerate() {
        if index >= cap || (ch == '\n' && line_count >= lines) {
            preview.push('…');
            break;
        }
        if ch == '\n' {
            line_count += 1;
        }
        preview.push(ch);
    }
    preview
}

#[cfg(test)]
mod dashboard_card_preview_tests {
    use super::dashboard_card_preview;

    #[test]
    fn keeps_multiline_text_and_unicode_within_preview_bounds() {
        assert_eq!(dashboard_card_preview("目標\n進度", 20, 6), "目標\n進度");
        assert_eq!(dashboard_card_preview("目標\n進度", 20, 1), "目標…");
        assert_eq!(dashboard_card_preview("進度更新", 3, 6), "進度更…");
        assert_eq!(dashboard_card_preview("進度更新", 4, 6), "進度更新");
    }
}

fn dashboard_completion(session: &TerminalSession) -> Option<&str> {
    if alera_gpui_desktop::agent_status_visual::dashboard_status_group(
        session.agent_state,
        session.interrupted,
    )
    .0 != 4
    {
        return None;
    }
    session
        .agent_state_started_at
        .as_deref()
        .or(session.agent_updated_at.as_deref())
}

fn dashboard_identity(session: &TerminalSession) -> (String, String, String) {
    (
        session.handle.clone(),
        session.workspace_id.clone(),
        session.tab_id.clone(),
    )
}

pub(super) fn dashboard_done_unread(
    session: &TerminalSession,
    receipts: &HashMap<(String, String, String), String>,
) -> bool {
    dashboard_completion(session).is_some_and(|generation| {
        receipts
            .get(&dashboard_identity(session))
            .map(String::as_str)
            != Some(generation)
    })
}

fn sort_dashboard_done_peers<T: Borrow<TerminalSession>>(
    sessions: &mut [T],
    receipts: &HashMap<(String, String, String), String>,
) {
    sessions.sort_by(|a, b| {
        let a = a.borrow();
        let b = b.borrow();
        let group = |session: &TerminalSession| {
            alera_gpui_desktop::agent_status_visual::dashboard_status_group(
                session.agent_state,
                session.interrupted,
            )
            .0
        };
        group(a).cmp(&group(b)).then_with(|| {
            if group(a) != 4 {
                return std::cmp::Ordering::Equal;
            }
            let time = |session: &TerminalSession| {
                dashboard_completion(session)
                    .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
            };
            dashboard_done_unread(b, receipts)
                .cmp(&dashboard_done_unread(a, receipts))
                .then_with(|| time(b).cmp(&time(a)))
                .then_with(|| a.tab_id.cmp(&b.tab_id))
        })
    });
}

fn history_preview_text(value: Option<&serde_json::Value>, cap: usize) -> String {
    value
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(cap)
        .collect::<String>()
}

/// A lost Host ACK must reuse the original mutation UUID after a deliberate
/// second confirmation, never create a different request for the same source.
fn reserve_history_resume_mutation(
    pending: &mut std::collections::HashMap<String, String>,
    identity: &str,
    create_id: impl FnOnce() -> String,
) -> String {
    pending
        .entry(identity.to_owned())
        .or_insert_with(create_id)
        .clone()
}

/// Collision-free source identity for both confirmation and retry state.
/// Never combine untrusted account, project or profile labels with '|'.
fn history_resume_identity(hit: &GlobalHistoryPreview, profile: &str) -> String {
    serde_json::to_string(&[
        hit.provider.as_str(),
        hit.account.as_str(),
        hit.project.as_str(),
        hit.workspace.as_str(),
        hit.native_id.as_str(),
        profile,
    ])
    .expect("history resume identity is a JSON string array")
}

/// Account aliases may include separators: identify the full native tuple
/// without allowing adjacent fields to collide.
fn history_source_identity(hit: &GlobalHistoryPreview) -> String {
    serde_json::to_string(&[
        hit.provider.as_str(),
        hit.account.as_str(),
        hit.project.as_str(),
        hit.workspace.as_str(),
        hit.native_id.as_str(),
    ])
    .expect("history source identity is a JSON array")
}

/// Parse only a Host-confirmed read-only lookup tied to the requested
/// Worktree. This never authorizes a new PTY or chooses an unrelated Tab.
#[derive(Debug, PartialEq, Eq)]
enum LocatedHistoryTab {
    Found { workspace: String, tab_id: String },
    Missing,
}

fn parse_located_history_tab(
    response: &serde_json::Value,
    expected_workspace: &str,
) -> Result<LocatedHistoryTab, &'static str> {
    if response
        .get("noAgentStarted")
        .and_then(serde_json::Value::as_bool)
        != Some(true)
    {
        return Err("History lookup did not prove that no Agent was started");
    }
    match (
        response.get("found").and_then(serde_json::Value::as_bool),
        response.get("tabId").and_then(serde_json::Value::as_str),
        response
            .get("workspaceId")
            .and_then(serde_json::Value::as_str),
    ) {
        (Some(true), Some(tab_id), Some(workspace))
            if !tab_id.is_empty() && tab_id.len() <= 256 && workspace == expected_workspace =>
        {
            Ok(LocatedHistoryTab::Found {
                workspace: workspace.to_owned(),
                tab_id: tab_id.to_owned(),
            })
        }
        (Some(false), None, None) => Ok(LocatedHistoryTab::Missing),
        _ => Err("Host history lookup returned an inconsistent Tab identity"),
    }
}

/// A Host Tab UUID alone is not a terminal attachment. The last
/// authenticated inventory must still contain an explicitly running Agent
/// with the same Worktree, Tab ID and Provider before we schedule navigation.
fn verified_running_history_session<'a>(
    sessions: &'a [TerminalSession],
    workspace: &str,
    tab_id: &str,
    provider: &str,
) -> Option<&'a TerminalSession> {
    sessions.iter().find(|session| {
        session.running
            && session.workspace_id == workspace
            && session.tab_id == tab_id
            && session.agent_type.as_deref() == Some(provider)
    })
}

#[cfg(test)]
mod exact_history_resume_retry_tests {
    use super::*;

    fn sample() -> GlobalHistoryPreview {
        GlobalHistoryPreview {
            title: "Title".into(),
            goal: "Goal".into(),
            progress: "Progress".into(),
            match_field: "goal".into(),
            provider: "codex".into(),
            account: "secondary".into(),
            project: "project".into(),
            workspace: "workspace".into(),
            native_id: "550e8400-e29b-41d4-a716-446655440001".into(),
        }
    }

    #[test]
    fn virtual_history_target_rejects_replaced_results_even_with_same_source() {
        let first = sample();
        let mut second = sample();
        second.account = "different-account".into();
        let target = HistoryResultTarget { revision: 41, index: 1, source: history_source_identity(&first) };
        let rows = vec![second.clone(), first.clone()];
        assert!(target.matches(41, &rows));
        assert!(!target.matches(42, &rows));
        assert!(!target.matches(41, &[first.clone(), second]));
        assert!(!target.matches(41, &[]));
        assert!(!target.matches(41, &[first]));
    }

    #[test]
    fn search_previews_include_progress_and_exact_matched_field() {
        let response = serde_json::json!({
            "hits": [{
                "session": {
                    "title": "Fix Flutter/GPUI parity",
                    "goal": "Move Agent cards to state columns",
                    "progress": "Verified Host session pin ordering",
                    "provider": "claude",
                    "providerAccountId": "account-a",
                    "projectId": "alera",
                    "workspaceId": "wt-one",
                    "providerSessionId": "550e8400-e29b-41d4-a716-446655440001"
                },
                "openAction": "preview_only",
                "matchField": "progress",
                "score": 2
            }],
            "scanTruncated": false
        });
        let (hits, truncated) = parse_history_previews(&response).unwrap();
        assert!(!truncated);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].match_field, "progress");
        assert_eq!(hits[0].progress, "Verified Host session pin ordering");
        assert_eq!(hits[0].workspace, "wt-one");

        let mut invalid = response;
        invalid["hits"][0]["openAction"] = serde_json::json!("resume_exact");
        assert!(parse_history_previews(&invalid).is_err());
    }

    #[test]
    fn located_tab_identity_is_exact_and_profile_independent() {
        let mut first = sample();
        first.account = "one|two".into();
        first.project = "three".into();
        let mut second = sample();
        second.account = "one".into();
        second.project = "two|three".into();
        assert_ne!(
            history_source_identity(&first),
            history_source_identity(&second)
        );
        assert_eq!(
            history_source_identity(&first),
            history_source_identity(&first.clone())
        );
    }

    #[test]
    fn verified_history_navigation_rejects_recycled_or_stopped_host_tabs() {
        let live = TerminalSession {
            handle: "host-session".into(),
            workspace_id: "original-worktree".into(),
            tab_id: "verified-tab".into(),
            running: true,
            agent_type: Some("codex".into()),
            agent_state: None,
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: None,
            agent_context: None,
            builtin_mcp_status: None,
        };
        assert!(verified_running_history_session(
            &[live.clone()],
            "original-worktree",
            "verified-tab",
            "codex"
        )
        .is_some());
        for wrong in [
            TerminalSession {
                tab_id: "recycled-tab".into(),
                ..live.clone()
            },
            TerminalSession {
                workspace_id: "other-worktree".into(),
                ..live.clone()
            },
            TerminalSession {
                agent_type: Some("claude".into()),
                ..live.clone()
            },
            TerminalSession {
                running: false,
                ..live.clone()
            },
        ] {
            assert!(
                verified_running_history_session(
                    &[wrong],
                    "original-worktree",
                    "verified-tab",
                    "codex"
                )
                .is_none(),
                "never navigate from a recycled handle or stopped/mismatched Agent"
            );
        }
    }

    #[test]
    fn located_tab_requires_exact_no_start_host_identity() {
        let good = serde_json::json!({
            "found": true,
            "tabId": "saved-tab",
            "workspaceId": "workspace",
            "noAgentStarted": true,
        });
        assert_eq!(
            parse_located_history_tab(&good, "workspace"),
            Ok(LocatedHistoryTab::Found {
                workspace: "workspace".into(),
                tab_id: "saved-tab".into(),
            })
        );
        assert!(parse_located_history_tab(&good, "other-worktree").is_err());
        for bad in [
            serde_json::json!({"found":true,"tabId":"saved-tab","workspaceId":"workspace"}),
            serde_json::json!({"found":true,"tabId":"saved-tab","workspaceId":"workspace","noAgentStarted":false}),
            serde_json::json!({"found":true,"tabId":"","workspaceId":"workspace","noAgentStarted":true}),
            serde_json::json!({"found":false,"tabId":"forged-tab","noAgentStarted":true}),
        ] {
            assert!(parse_located_history_tab(&bad, "workspace").is_err());
        }
        assert_eq!(
            parse_located_history_tab(
                &serde_json::json!({"found": false, "noAgentStarted": true}),
                "workspace",
            ),
            Ok(LocatedHistoryTab::Missing)
        );
    }

    #[test]
    fn ambiguous_ack_reuses_original_id_until_confirmed() {
        let hit = sample();
        let identity = history_resume_identity(&hit, "official-codex");
        let mut pending = std::collections::HashMap::new();
        assert_eq!(
            reserve_history_resume_mutation(&mut pending, &identity, || "mutation-1".into()),
            "mutation-1"
        );
        assert_eq!(
            reserve_history_resume_mutation(&mut pending, &identity, || panic!(
                "must not generate a new UUID after a lost acknowledgement"
            )),
            "mutation-1"
        );
        assert_eq!(pending.remove(&identity).as_deref(), Some("mutation-1"));
        assert_eq!(
            reserve_history_resume_mutation(&mut pending, &identity, || "mutation-2".into()),
            "mutation-2"
        );
    }

    #[test]
    fn source_and_profile_scopes_cannot_alias_even_with_delimiters() {
        let mut a = sample();
        a.account = "a|b".into();
        a.project = "c".into();
        let mut b = sample();
        b.account = "a".into();
        b.project = "b|c".into();
        let first = history_resume_identity(&a, "official");
        let second = history_resume_identity(&b, "official");
        assert_ne!(first, second);
        assert_ne!(first, history_resume_identity(&a, "other-profile"));

        let mut pending = std::collections::HashMap::new();
        reserve_history_resume_mutation(&mut pending, &first, || "mutation-1".into());
        reserve_history_resume_mutation(&mut pending, &second, || "mutation-2".into());
        assert_eq!(pending.len(), 2);
    }
}

fn parse_history_previews(
    value: &serde_json::Value,
) -> Result<(Vec<GlobalHistoryPreview>, bool), &'static str> {
    let raw = value
        .get("hits")
        .and_then(serde_json::Value::as_array)
        .ok_or("Missing Host history results")?;
    if raw.len() > 100 {
        return Err("Host history result budget exceeded");
    }
    let mut hits = Vec::with_capacity(raw.len().min(30));
    for item in raw.iter().take(30) {
        let session = item
            .get("session")
            .and_then(serde_json::Value::as_object)
            .ok_or("Malformed Host history result")?;
        let provider = history_preview_text(session.get("provider"), 32);
        let native_id = history_preview_text(session.get("providerSessionId"), 64);
        if !matches!(provider.as_str(), "claude" | "codex")
            || item.get("openAction").and_then(serde_json::Value::as_str) != Some("preview_only")
            || native_id.is_empty()
        {
            return Err("History result did not pass preview-only validation");
        }
        hits.push(GlobalHistoryPreview {
            title: history_preview_text(session.get("title"), 160),
            goal: history_preview_text(session.get("goal"), 240),
            progress: history_preview_text(session.get("progress"), 240),
            match_field: history_preview_text(item.get("matchField"), 32),
            provider,
            // Codex account IDs can be absolute CODEX_HOME paths. Do not
            // truncate Host identity fields before sending exact Resume.
            account: history_preview_text(session.get("providerAccountId"), 256),
            project: history_preview_text(session.get("projectId"), 256),
            workspace: history_preview_text(session.get("workspaceId"), 256),
            native_id,
        });
    }
    Ok((
        hits,
        value
            .get("scanTruncated")
            .and_then(serde_json::Value::as_bool)
            == Some(true),
    ))
}

#[cfg(test)]
mod gpui_dashboard_parity_tests {
    use super::*;

    #[test]
    fn dashboard_uses_same_detected_agent_choices_as_new_tab_without_profiles() {
        let installed = [
            InstalledAgentCli {
                id: "codex".into(),
                display_name: "Codex".into(),
                executable_path: PathBuf::from("codex.exe"),
            },
            InstalledAgentCli {
                id: "agy".into(),
                display_name: "Antigravity".into(),
                executable_path: PathBuf::from("agy.exe"),
            },
            InstalledAgentCli {
                id: "pi".into(),
                display_name: "Pi".into(),
                executable_path: PathBuf::from("pi.cmd"),
            },
        ];
        let expected: Vec<_> = installed
            .iter()
            .map(|agent| (agent.id.clone(), agent.new_tab_menu_label().to_owned()))
            .collect();
        assert_eq!(dashboard_installed_choices(&installed), expected);
        assert!(dashboard_installed_choices(&[]).is_empty());
    }

    #[test]
    fn dashboard_creator_requires_current_project_workspace_agent_and_profile_choices() {
        let projects = vec![("project".into(), "Project".into())];
        let workspaces = vec![("workspace".into(), "Workspace".into())];
        let agents = vec![("codex".into(), "Codex".into())];
        let profiles = vec![(String::new(), "Default".into()), ("profile".into(), "Profile".into())];
        let choices = [&projects, &workspaces, &agents, &profiles];
        let selected = [Some("project"), Some("workspace"), Some("codex"), Some("")];
        assert!(dashboard_create_choices_ready(&choices, &selected));
        let mut changed = selected;
        changed[3] = Some("profile");
        assert!(dashboard_create_choices_ready(&choices, &changed));
        for stage in 0..4 {
            let mut stale = selected;
            stale[stage] = Some("removed");
            assert!(!dashboard_create_choices_ready(&choices, &stale));
            stale[stage] = None;
            assert!(!dashboard_create_choices_ready(&choices, &stale));
        }
    }

    #[test]
    fn dashboard_direct_launch_verifies_same_host_identity_as_new_tab() {
        let receipt = GlobalAgentLaunchReceipt::Installed(
            alera_gpui_desktop::terminal::CreatedHostTerminal {
                handle: "session".into(),
                workspace_id: "workspace".into(),
                tab_id: "tab".into(),
            },
        );
        let mut session = running("session", "workspace", "tab", "2026-11-27T12:00:00Z");
        session.agent_type = None;
        assert!(receipt.matches(&[session.clone()], "pi"));
        session.agent_type = Some("pi".into());
        assert!(receipt.matches(&[session.clone()], "pi"));
        assert!(!receipt.matches(&[session.clone()], "codex"));
        session.workspace_id = "other".into();
        assert!(!receipt.matches(&[session.clone()], "pi"));
        session.workspace_id = "workspace".into();
        session.running = false;
        assert!(!receipt.matches(&[session], "pi"));
    }

    #[test]
    fn done_unread_precedes_read_by_completion_not_updated_at() {
        use alera_gpui_desktop::terminal::AgentActivityState;
        let mut old = running("old", "w", "old", "2026-11-27T12:50:00Z");
        old.agent_state = Some(AgentActivityState::Done);
        old.agent_state_started_at = Some("2026-11-27T12:01:00Z".into());
        let mut new = running("new", "w", "new", "2026-11-27T12:03:00Z");
        new.agent_state = Some(AgentActivityState::Done);
        new.agent_state_started_at = Some("2026-11-27T12:03:00Z".into());
        let mut read = running("read", "w", "read", "2026-11-27T12:04:00Z");
        read.agent_state = Some(AgentActivityState::Done);
        read.agent_state_started_at = Some("2026-11-27T12:04:00Z".into());
        let receipts = HashMap::from([(dashboard_identity(&read), "2026-11-27T12:04:00Z".into())]);
        let mut sessions = vec![read.clone(), old, new];
        sort_dashboard_done_peers(&mut sessions, &receipts);
        assert_eq!(
            sessions
                .iter()
                .map(|s| s.handle.as_str())
                .collect::<Vec<_>>(),
            vec!["new", "old", "read"]
        );
        read.agent_updated_at = Some("2026-11-27T12:55:00Z".into());
        assert!(!dashboard_done_unread(&read, &receipts));
        read.agent_state_started_at = Some("2026-11-27T12:56:00Z".into());
        assert!(dashboard_done_unread(&read, &receipts));
    }

    fn running(handle: &str, workspace: &str, tab: &str, updated: &str) -> TerminalSession {
        TerminalSession {
            handle: handle.to_owned(),
            workspace_id: workspace.to_owned(),
            tab_id: tab.to_owned(),
            running: true,
            agent_type: Some("claude".into()),
            agent_state: None,
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: Some(updated.into()),
            agent_context: None,
            builtin_mcp_status: None,
        }
    }

    #[test]
    fn measured_dashboard_board_preserves_identity_across_updates_and_status_moves() {
        let mut sessions = vec![
            running("a", "work", "tab-a", "2026-11-23T06:00:00Z"),
            running("b", "work", "tab-b", "2026-11-23T06:00:00Z"),
            running("c", "work", "tab-c", "2026-11-23T06:00:00Z"),
        ];
        let mut board = DashboardLaneBoard::new();
        let filters = (String::new(), false, false);
        board.reconcile(&sessions.iter().collect::<Vec<_>>(), filters.clone(), None);
        let lane = &board.lanes[5];
        assert_eq!(lane.rows.len(), 3);
        let original = lane.rows.clone();
        lane.list.scroll_to(gpui::ListOffset { item_ix: 1, offset_in_item: px(9.) });
        // Same displayed content does not invalidate heights or copy sessions.
        sessions[0].agent_updated_at = Some("2026-11-23T06:01:00Z".into());
        board.reconcile(&sessions.iter().collect::<Vec<_>>(), filters.clone(), None);
        assert!(std::rc::Rc::ptr_eq(&board.lanes[5].rows, &original));
        // Move preceding Agent to another status; exact anchor remains b.
        sessions[0].agent_state = Some(alera_gpui_desktop::terminal::AgentActivityState::Working);
        board.reconcile(&sessions.iter().collect::<Vec<_>>(), filters.clone(), None);
        assert_eq!(board.lanes[2].rows[0].key.handle, "a");
        let lane = &board.lanes[5];
        assert_eq!(lane.rows[lane.list.logical_scroll_top().item_ix].key.handle, "b");
        assert_eq!(lane.list.logical_scroll_top().offset_in_item, px(9.));
        // A recycled handle with another provider must not inherit the row key.
        let old_b = lane.rows[0].key.clone();
        sessions[1].agent_type = Some("codex".into());
        assert!(!old_b.matches_session(&sessions[1]));
        board.reconcile(&sessions.iter().collect::<Vec<_>>(), filters.clone(), None);
        assert_ne!(board.lanes[5].rows[0].key, old_b);
        assert_eq!(board.lanes[5].list.logical_scroll_top().offset_in_item, px(0.));
        // Filter changes reset position, even when the row set is unchanged.
        board.lanes[5].list.scroll_to(gpui::ListOffset { item_ix: 1, offset_in_item: px(3.) });
        board.reconcile(&sessions.iter().collect::<Vec<_>>(), ("query".into(), false, false), None);
        assert_eq!(board.lanes[5].list.logical_scroll_top().item_ix, 0);
    }

    #[test]
    fn persisted_pin_sorts_first_within_host_state_instead_of_by_age() {
        let mut sessions = vec![
            running("new", "workspace-a", "tab-new", "2026-11-23T06:00:00Z"),
            running("old", "workspace-b", "tab-pinned", "2026-11-22T06:00:00Z"),
            running("other", "workspace-a", "tab-other", "2026-11-21T06:00:00Z"),
        ];
        let pins = HashMap::from([(
            ("workspace-b".into(), "tab-pinned".into()),
            HostTabPinSnapshot {
                workspace_id: "workspace-b".into(),
                id: "tab-pinned".into(),
                updated_at: "2026-11-22T06:00:00Z".into(),
                pinned: true,
                terminal_session_id: Some("old".into()),
                title: None,
                manual_title: false,
                title_generation: None,
            },
        )]);
        sort_dashboard_sessions(&mut sessions, &pins);
        assert_eq!(
            sessions
                .iter()
                .map(|row| row.tab_id.as_str())
                .collect::<Vec<_>>(),
            ["tab-pinned", "tab-new", "tab-other"],
        );
    }

    #[test]
    fn recycled_handle_and_foreign_workspace_cannot_inherit_a_pin() {
        let session = running("current", "workspace-a", "tab-1", "2026-11-23T06:00:00Z");
        let mut pins = HashMap::from([(
            ("workspace-a".into(), "tab-1".into()),
            HostTabPinSnapshot {
                workspace_id: "workspace-a".into(),
                id: "tab-1".into(),
                updated_at: "2026-11-22T06:00:00Z".into(),
                pinned: true,
                terminal_session_id: Some("recycled".into()),
                title: None,
                manual_title: false,
                title_generation: None,
            },
        )]);
        assert!(!dashboard_session_is_pinned(&session, &pins));
        pins.insert(
            ("workspace-b".into(), "tab-1".into()),
            HostTabPinSnapshot {
                workspace_id: "workspace-b".into(),
                id: "tab-1".into(),
                updated_at: "2026-11-22T06:00:00Z".into(),
                pinned: true,
                terminal_session_id: Some("current".into()),
                title: None,
                manual_title: false,
                title_generation: None,
            },
        );
        assert!(!dashboard_session_is_pinned(&session, &pins));
        assert!(!GlobalAgentPromptTarget {
            handle: "current".into(),
            workspace_id: "workspace-b".into(),
            tab_id: "tab-1".into(),
            agent_type: "claude".into(),
        }
        .is_live(&[session]));
    }
}

/// A pinned status-card must represent the same Host session, not a
/// recycled Tab ID or an earlier Workspace owner.
fn dashboard_session_is_pinned(
    session: &TerminalSession,
    pins: &HashMap<(String, String), HostTabPinSnapshot>,
) -> bool {
    pins.get(&(session.workspace_id.clone(), session.tab_id.clone()))
        .filter(|pin| pin.matches_session(session))
        .is_some_and(|pin| pin.pinned)
}

/// Flutter uses this exact ordering: state columns first, then persisted
/// Agent pins, then newest Host update within each column.
fn sort_dashboard_sessions<T: Borrow<TerminalSession>>(
    sessions: &mut [T],
    pins: &HashMap<(String, String), HostTabPinSnapshot>,
) {
    sessions.sort_by(|a, b| {
        let a = a.borrow();
        let b = b.borrow();
        let a_group = alera_gpui_desktop::agent_status_visual::dashboard_status_group(
            a.agent_state,
            a.interrupted,
        )
        .0;
        let b_group = alera_gpui_desktop::agent_status_visual::dashboard_status_group(
            b.agent_state,
            b.interrupted,
        )
        .0;
        a_group
            .cmp(&b_group)
            .then_with(|| {
                dashboard_session_is_pinned(b, pins).cmp(&dashboard_session_is_pinned(a, pins))
            })
            .then_with(|| b.agent_updated_at.cmp(&a.agent_updated_at))
            .then_with(|| a.tab_id.cmp(&b.tab_id))
    });
}

impl Workbench {
    /// Keep the sidebar, board and visible Terminal on the same receipt
    /// stream. Never acknowledge a background Tab behind the maximized board.
    pub(super) fn sync_visible_agent_completion(
        &mut self,
        visible_terminal: Option<&(String, String, String)>,
    ) {
        if self.terminals.session_list_is_stale() {
            return;
        }
        let live: HashSet<_> = self
            .terminals
            .sessions
            .iter()
            .filter(|session| session.running)
            .map(dashboard_identity)
            .collect();
        self.agent_completion_acknowledgements
            .retain(|identity, _| live.contains(identity));
        let inspected = self.global_agent_inspector.as_ref().map(|state| {
            (
                state.target.handle.clone(),
                state.target.workspace_id.clone(),
                state.target.tab_id.clone(),
            )
        });
        let Some(identity) = inspected.as_ref().or(visible_terminal) else {
            return;
        };
        if let Some(session) = self.terminals.sessions.iter().find(|session| {
            session.running
                && session.agent_type.is_some()
                && &dashboard_identity(session) == identity
        }) {
            if let Some(epoch) = dashboard_completion(session) {
                let receipt = self
                    .agent_completion_acknowledgements
                    .entry(identity.clone());
                use std::collections::hash_map::Entry;
                match receipt {
                    Entry::Occupied(mut entry) if entry.get() != epoch => {
                        entry.insert(epoch.to_owned());
                    }
                    Entry::Vacant(entry) => {
                        entry.insert(epoch.to_owned());
                    }
                    _ => {}
                }
            }
        }
    }

    /// Persist dashboard pins through the existing Host-owned Tab CAS API.
    /// Never mutate local-only pin metadata or a different Agent/Worktree.
    fn toggle_dashboard_agent_pin(
        &mut self,
        target: GlobalAgentPromptTarget,
        cx: &mut Context<Self>,
    ) {
        let pin_identity = (
            target.handle.clone(),
            target.workspace_id.clone(),
            target.tab_id.clone(),
        );
        if self.global_agent_pin_pending.as_ref() == Some(&pin_identity) {
            return;
        }
        if self.host_pins_busy || self.host_pins_loading {
            self.global_agent_pin_feedback =
                Some("Host pin synchronization is in progress; retry shortly".into());
            cx.notify();
            return;
        }
        if self.terminals.session_list_is_stale() || !target.is_live(&self.terminals.sessions) {
            self.global_agent_pin_feedback = Some(
                "Agent identity may have changed; refreshing Host inventory before pinning".into(),
            );
            self.refresh_terminals(cx);
            self.refresh_host_tab_pins(cx);
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.global_agent_pin_feedback =
                Some("Host CLI unavailable; Agent pin has not changed".into());
            cx.notify();
            return;
        };
        let observed = self
            .host_pin_snapshots
            .get(&(target.workspace_id.clone(), target.tab_id.clone()))
            .cloned()
            .filter(|pin| {
                pin.workspace_id == target.workspace_id
                    && pin.id == target.tab_id
                    && pin.terminal_session_id.as_deref() == Some(&target.handle)
            });
        let generation = self.workspace_generation;
        self.global_agent_pin_pending = Some(pin_identity);
        self.global_agent_pin_feedback = Some("Saving Agent pin with the verified Host…".into());
        self.host_pins_busy = true;
        self.host_pins_request = self.host_pins_request.wrapping_add(1);
        let ticket = self.host_pins_request;
        let source = target.clone();
        cx.spawn(async move |view, cx| {
            let response = cx
                .background_spawn(async move {
                    let registered = bridge.list_registered_workspaces()?;
                    if !registered.iter().any(|ws| ws.id == source.workspace_id) {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::NotFound,
                            "Agent Worktree no longer registered",
                        ));
                    }
                    let existing = bridge
                        .host_tab_pin_list(&source.workspace_id)?
                        .into_iter()
                        .find(|pin| {
                            pin.workspace_id == source.workspace_id
                                && pin.id == source.tab_id
                                && pin.terminal_session_id.as_deref()
                                    == Some(source.handle.as_str())
                        })
                        .ok_or_else(|| {
                            std::io::Error::new(
                                std::io::ErrorKind::NotFound,
                                "Original Agent Tab identity changed",
                            )
                        })?;
                    if observed
                        .as_ref()
                        .is_some_and(|pin| pin.pinned != existing.pinned)
                    {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::AlreadyExists,
                            "Tab pin changed in another Alera window",
                        ));
                    }
                    let next = !existing.pinned;
                    bridge
                        .host_tab_pin_compare_and_set(&existing, next)
                        .map(|pin| (pin, next))
                })
                .await;
            view.update(cx, |view, cx| {
                if view.host_pins_request != ticket {
                    return;
                }
                view.host_pins_busy = false;
                view.global_agent_pin_pending = None;
                if view.workspace_generation != generation {
                    view.global_agent_pin_feedback = Some(
                        "Workspace changed during Host pin update; reloading verified state".into(),
                    );
                    view.refresh_host_tab_pins(cx);
                    cx.notify();
                    return;
                }
                match response {
                    Ok((pin, pinned))
                        if target.is_live(&view.terminals.sessions)
                            && pin.workspace_id == target.workspace_id
                            && pin.id == target.tab_id
                            && pin.terminal_session_id.as_deref()
                                == Some(target.handle.as_str()) =>
                    {
                        view.host_pin_snapshots
                            .insert((pin.workspace_id.clone(), pin.id.clone()), pin);
                        let ids: Vec<_> = view
                            .mixed_tabs
                            .entries()
                            .iter()
                            .filter_map(|entry| match &entry.identity {
                                WorkbenchTabIdentity::Host(owner)
                                    if owner.handle == target.handle
                                        && owner.workspace_id() == target.workspace_id
                                        && owner.tab_id() == target.tab_id =>
                                {
                                    Some(entry.identity.clone())
                                }
                                _ => None,
                            })
                            .collect();
                        for id in ids {
                            view.mixed_tabs.set_pinned(&id, pinned);
                        }
                        view.terminals.status = if pinned {
                            "Agent pinned in Dashboard and Host Tab".into()
                        } else {
                            "Agent unpinned in Dashboard and Host Tab".into()
                        };
                        view.global_agent_pin_feedback = Some(view.terminals.status.clone());
                    }
                    Ok(_) => {
                        view.terminals.status =
                            "Host saved the pin; Agent identity changed. Refresh".into();
                        view.global_agent_pin_feedback = Some(view.terminals.status.clone());
                        view.refresh_host_tab_pins(cx);
                    }
                    Err(error) => {
                        let detail: String = error
                            .to_string()
                            .chars()
                            .filter(|ch| !ch.is_control())
                            .take(160)
                            .collect();
                        view.terminals.status = format!("Agent pin rejected: {detail}");
                        view.global_agent_pin_feedback = Some(view.terminals.status.clone());
                        view.refresh_host_tab_pins(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Workbench {
    fn search_global_agent_history(&mut self, cx: &mut Context<Self>) {
        if self.global_agent_history_busy || !self.global_agent_history_consent {
            self.global_agent_history_status =
                "Enable explicit local indexing before searching".into();
            cx.notify();
            return;
        }
        let input = self.global_agent_history_input.read(cx);
        if input.composing() {
            self.global_agent_history_status = "Finish IME composition before searching".into();
            cx.notify();
            return;
        }
        let text = input.query().trim().to_owned();
        if text.is_empty() || text.chars().count() > 256 || text.len() > 1024 || text.contains('\0')
        {
            self.global_agent_history_status = "Enter 1–256 UTF-8 characters".into();
            cx.notify();
            return;
        }
        let account = self
            .global_agent_history_account_input
            .read(cx)
            .query()
            .trim()
            .to_owned();
        let project = self
            .global_agent_history_project_input
            .read(cx)
            .query()
            .trim()
            .to_owned();
        let workspace = self
            .global_agent_history_workspace_input
            .read(cx)
            .query()
            .trim()
            .to_owned();
        if account.len() > 256 || project.len() > 256 || workspace.len() > 256 {
            self.global_agent_history_status = "Account/Worktree filter too long".into();
            cx.notify();
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.global_agent_history_status = "Alera CLI not found; no Host started".into();
            cx.notify();
            return;
        };
        let provider = self.global_agent_history_provider.clone();
        self.global_agent_history_busy = true;
        self.global_agent_history_resume_armed = None;
        self.global_agent_history_request = self.global_agent_history_request.wrapping_add(1);
        let ticket = self.global_agent_history_request;
        self.replace_global_agent_history_results(Vec::new());
        self.global_agent_history_status = "Scanning registered Worktrees; preview only…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let reply = cx
                .background_spawn(async move {
                    bridge.search_agent_history(
                        &text,
                        provider.as_deref(),
                        (!account.is_empty()).then_some(account.as_str()),
                        (!project.is_empty()).then_some(project.as_str()),
                        (!workspace.is_empty()).then_some(workspace.as_str()),
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.global_agent_history_request != ticket {
                    return;
                }
                view.global_agent_history_busy = false;
                match reply {
                    Ok(value) => match parse_history_previews(&value) {
                        Ok((hits, truncated)) => {
                            view.global_agent_history_status = format!(
                                "{} preview-only matches{}",
                                hits.len(),
                                if truncated {
                                    " · scan capped, may be incomplete"
                                } else {
                                    ""
                                }
                            );
                            view.replace_global_agent_history_results(hits);
                        }
                        Err(message) => {
                            view.global_agent_history_status = message.into();
                        }
                    },
                    Err(_) => {
                        view.global_agent_history_status =
                            "Host history search unavailable; no Agent started".into();
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn clear_global_agent_history(&mut self, cx: &mut Context<Self>) {
        if self.global_agent_history_busy {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.global_agent_history_status = "Connect an existing Host to clear the cache".into();
            cx.notify();
            return;
        };
        self.global_agent_history_busy = true;
        self.global_agent_history_request = self.global_agent_history_request.wrapping_add(1);
        let ticket = self.global_agent_history_request;
        self.global_agent_history_status = "Clearing only the private search index…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.clear_agent_history_search_cache() })
                .await;
            view.update(cx, |view, cx| {
                if view.global_agent_history_request != ticket {
                    return;
                }
                view.global_agent_history_busy = false;
                if result.is_ok() {
                    view.replace_global_agent_history_results(Vec::new());
                    view.global_agent_history_consent = false;
                    view.global_agent_history_resume_armed = None;
                    view.global_agent_history_status =
                        "Search cache cleared. Provider transcripts preserved".into();
                } else {
                    view.global_agent_history_status =
                        "Cache removal unconfirmed; inspect Host before retrying".into();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Workbench {
    /// Deliberately locate an existing Host-pinned Tab without creating a
    /// terminal or trusting stale UI/session inventory after app restart.
    /// A late callback must never reinterpret an old result index after the
    /// history search has replaced or reordered previews.
    fn replace_global_agent_history_results(&mut self, hits: Vec<GlobalHistoryPreview>) {
        self.global_agent_history_results_revision = self.global_agent_history_results_revision.wrapping_add(1);
        self.global_agent_history_results_list.reset(hits.len());
        self.global_agent_history_results = hits;
        self.global_agent_history_located.clear();
        self.global_agent_history_resume_expanded = None;
        self.global_agent_history_resume_armed = None;
    }

    fn history_result_is_current(&self, target: &HistoryResultTarget) -> bool {
        self.global_agent_history_open
            && self.global_agent_history_consent
            && target.matches(self.global_agent_history_results_revision, &self.global_agent_history_results)
    }

    /// A located badge adds/removes an action button, changing the card height.
    /// Re-measure all matching source cards, including off-screen duplicates.
    fn remeasure_history_source(&self, source: &str) {
        for (index, hit) in self.global_agent_history_results.iter().enumerate() {
            if history_source_identity(hit) == source {
                self.global_agent_history_results_list.remeasure_items(index..index + 1);
            }
        }
    }

    fn history_resume_dialog_is_current(&self, target: &HistoryResultTarget, ticket: u64) -> bool {
        self.global_agent_history_resume_dialog_ticket == ticket
            && self.global_agent_history_resume_expanded.as_deref() == Some(target.source.as_str())
            && self.history_result_is_current(target)
    }

    fn dismiss_history_resume_dialog(&mut self, ticket: u64, cx: &mut Context<Self>) {
        // A delayed close notification from an old dialog may not disarm a
        // newer one. Closing does not cancel a submitted Host mutation.
        if self.global_agent_history_resume_dialog_ticket == ticket {
            self.global_agent_history_resume_expanded = None;
            self.global_agent_history_resume_armed = None;
            cx.notify();
        }
    }

    fn open_history_resume_dialog(
        &mut self, target: HistoryResultTarget, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if !self.history_result_is_current(&target)
            || self.global_agent_history_busy
            || window.has_active_dialog(cx)
            || self.global_agent_history_results[target.index].account.is_empty()
        {
            return;
        }
        self.global_agent_history_resume_dialog_ticket = self.global_agent_history_resume_dialog_ticket.wrapping_add(1);
        let ticket = self.global_agent_history_resume_dialog_ticket;
        self.global_agent_history_resume_expanded = Some(target.source.clone());
        self.global_agent_history_resume_armed = None;
        let owner = cx.entity().downgrade();
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let content = owner.upgrade().map(|entity| {
                entity.update(cx, |view, cx| {
                    if first_focus.replace(false) && view.history_resume_dialog_is_current(&target, ticket) {
                        window.focus(&view.global_agent_history_resume_profile_input.read(cx).focus_handle(cx), cx);
                    }
                    view.render_history_resume_dialog(&target, ticket, cx)
                })
            }).unwrap_or_else(|| div().into_any_element());
            let cancel_owner = owner.clone();
            let close_owner = owner.clone();
            dialog
                .title("Resume exact Session")
                .w(px(520.0))
                .centered()
                .close_button(true)
                .overlay_closable(true)
                // Enter never submits a mutation. Escape/cancel must not steal
                // an in-progress IME candidate from the Profile input.
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, window, cx| {
                    cancel_owner.update(cx, |view, cx| {
                        if view.global_agent_history_resume_dialog_ticket == ticket
                            && view.global_agent_history_resume_expanded.is_some()
                            && !view.global_agent_history_resume_profile_input.clone().update(cx, |input, cx| input.form_action_ready(window, cx))
                        {
                            return false;
                        }
                        view.dismiss_history_resume_dialog(ticket, cx);
                        true
                    }).unwrap_or(true)
                })
                .on_close(move |_, _, cx| {
                    let _ = close_owner.update(cx, |view, cx| view.dismiss_history_resume_dialog(ticket, cx));
                })
                .child(content)
        });
        cx.notify();
    }

    fn render_history_resume_dialog(
        &self, target: &HistoryResultTarget, ticket: u64, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let current = self.history_resume_dialog_is_current(target, ticket);
        let mut content = div().flex().flex_col().gap_2().min_w_0();
        if current {
            let hit = &self.global_agent_history_results[target.index];
            let profile = self.global_agent_history_resume_profile_input.read(cx).query().trim().to_owned();
            let armed = self.global_agent_history_resume_armed.as_deref()
                == Some(history_resume_identity(hit, &profile).as_str());
            let resume_target = target.clone();
            content = content
                .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(hit.title.clone()))
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                    "{} · {} · {}", hit.provider, hit.account, hit.native_id
                )))
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                    "Project {} / Worktree {}", hit.project, hit.workspace
                )))
                .child(div().text_xs().text_color(rgb(MUTED)).child(
                    "Official CLI Profile ID from Settings · verify account/Worktree · confirm twice to resume",
                ))
                .child(self.global_agent_history_resume_profile_input.clone())
                .child(native_components::action_button(
                    "global-history-exact-resume",
                    if armed { "Confirm exact Resume of this Session" } else { "Resume exact Session…" },
                    !armed, armed,
                ).disabled(self.global_agent_history_busy).loading(self.global_agent_history_busy)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if view.history_resume_dialog_is_current(&resume_target, ticket) {
                            view.resume_global_agent_history(resume_target.index, window, cx);
                        }
                    })))
                .child(div().text_xs().text_color(rgb(MUTED)).child(self.global_agent_history_status.clone()));
        } else {
            content = content.child(div().text_sm().child("History result changed. Close this dialog and select a current result."));
        }
        content.child(native_components::compact_action("global-history-resume-close", "Close", true)
            .on_click(cx.listener(move |view, _, window, cx| {
                if view.global_agent_history_resume_dialog_ticket == ticket {
                    view.dismiss_history_resume_dialog(ticket, cx);
                    window.close_dialog(cx);
                }
            }))).into_any_element()
    }

    fn locate_global_agent_history(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.global_agent_history_busy || !self.global_agent_history_consent {
            return;
        }
        let Some(hit) = self.global_agent_history_results.get(index).cloned() else {
            return;
        };
        if hit.account.is_empty() {
            self.global_agent_history_status =
                "Cannot locate a Tab without the original registered account".into();
            cx.notify();
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.global_agent_history_status = "Alera CLI unavailable; no Host started".into();
            cx.notify();
            return;
        };
        self.global_agent_history_busy = true;
        self.global_agent_history_resume_armed = None;
        self.global_agent_history_request = self.global_agent_history_request.wrapping_add(1);
        let ticket = self.global_agent_history_request;
        self.global_agent_history_status =
            "Locating an existing verified Tab; no Agent will start…".into();
        cx.notify();
        let expected_workspace = hit.workspace.clone();
        let source_key = history_source_identity(&hit);
        cx.spawn(async move |view, cx| {
            let reply = cx
                .background_spawn(async move {
                    bridge.locate_exact_agent_history(
                        &hit.provider,
                        &hit.account,
                        &hit.project,
                        &hit.workspace,
                        &hit.native_id,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.global_agent_history_request != ticket {
                    return;
                }
                view.global_agent_history_busy = false;
                view.global_agent_history_located.remove(&source_key);
                view.global_agent_history_status = match reply
                    .as_ref()
                    .map_err(|_| "Host unavailable")
                    .and_then(|value| parse_located_history_tab(value, &expected_workspace))
                {
                    Ok(LocatedHistoryTab::Found { workspace, tab_id }) => {
                        view.global_agent_history_located
                            .insert(source_key.clone(), (workspace, tab_id.clone()));
                        format!("Existing Tab {tab_id} verified. Choose Open verified running Tab to navigate; no Agent started")
                    }
                    Ok(LocatedHistoryTab::Missing) =>
                        "No verified existing Tab. Use confirmed Resume only if you intend to create one".into(),
                    Err(_) => "Existing Tab lookup unavailable or source changed; no Agent started".into(),
                };
                view.remeasure_history_source(&source_key);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A second explicit click must recheck the *same* Host-pinned source
    /// before any navigation. A stale history card and an old live inventory
    /// are never authority to focus a Tab, even if a handle was recycled.
    /// A persisted but stopped Tab never triggers an implicit Agent launch.
    fn open_located_global_agent_history(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.global_agent_history_busy || !self.global_agent_history_consent {
            return;
        }
        let Some(hit) = self.global_agent_history_results.get(index).cloned() else {
            return;
        };
        let source_key = history_source_identity(&hit);
        let Some((expected_workspace, expected_tab)) =
            self.global_agent_history_located.get(&source_key).cloned()
        else {
            return;
        };
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.global_agent_history_status =
                "Cannot recheck verified Tab without the existing Host CLI".into();
            cx.notify();
            return;
        };
        self.global_agent_history_busy = true;
        self.global_agent_history_request = self.global_agent_history_request.wrapping_add(1);
        let ticket = self.global_agent_history_request;
        let original_generation = self.workspace_generation;
        let navigation_epoch = self.agent_navigation.epoch();
        self.global_agent_history_status =
            "Rechecking the original Host account and Tab before navigation…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let live_provider = hit.provider.clone();
            let response = cx
                .background_spawn(async move {
                    bridge.locate_exact_agent_history(
                        &hit.provider,
                        &hit.account,
                        &hit.project,
                        &hit.workspace,
                        &hit.native_id,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.global_agent_history_request != ticket {
                    return;
                }
                view.global_agent_history_busy = false;
                if view.agent_navigation.epoch() != navigation_epoch {
                    view.global_agent_history_status =
                        "Another Tab or Workspace was selected during Host recheck; click Open again"
                            .into();
                    cx.notify();
                    return;
                }
                let verified = response
                    .as_ref()
                    .map_err(|_| "Host unavailable")
                    .and_then(|value| parse_located_history_tab(value, &expected_workspace));
                if !matches!(
                    verified,
                    Ok(LocatedHistoryTab::Found { ref workspace, ref tab_id })
                        if workspace == &expected_workspace && tab_id == &expected_tab
                ) {
                    view.global_agent_history_located.remove(&source_key);
                    view.remeasure_history_source(&source_key);
                    view.global_agent_history_status =
                        "Original Host account or Tab changed. Find it again; no Agent started"
                            .into();
                    cx.notify();
                    return;
                }
                if view.workspace_generation != original_generation {
                    view.global_agent_history_status =
                        "Workspace changed during Host recheck; click Open again".into();
                    cx.notify();
                    return;
                }
                if view.terminals.session_list_is_stale() {
                    view.global_agent_history_status =
                        "Live Host inventory is stale. Refresh before opening".into();
                    view.refresh_terminals(cx);
                    cx.notify();
                    return;
                }
                let live = verified_running_history_session(
                    &view.terminals.sessions,
                    &expected_workspace,
                    &expected_tab,
                    &live_provider,
                );
                let Some(live) = live.cloned() else {
                    view.global_agent_history_status =
                        "Verified Tab is saved but not running. Open it explicitly from the original Worktree"
                            .into();
                    cx.notify();
                    return;
                };

                // Reuse the draft-safe Host session/pane navigation path.
                // The next render owns Window; the queue epoch protects an
                // explicit newer Tab or Workspace selection while it defers.
                view.agent_navigation.begin(
                    AgentNavigationTarget {
                        session_id: live.handle,
                        workspace_id: expected_workspace,
                        tab_id: expected_tab,
                        agent_type: live_provider,
                    },
                    AgentNavigationSource::History,
                );
                // An authenticated refresh rechecks the Host before focus.
                // Keep the search visible until focus really succeeds.
                view.refresh_terminals(cx);
                view.global_agent_history_status =
                    "Navigating to exact verified Tab; history stays open if focus fails".into();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn resume_global_agent_history(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.global_agent_history_busy || !self.global_agent_history_consent {
            return;
        }
        let Some(hit) = self.global_agent_history_results.get(index).cloned() else {
            return;
        };
        if hit.account.is_empty() {
            self.global_agent_history_status =
                "Exact Resume requires a registered Claude/Codex source account".into();
            cx.notify();
            return;
        }
        let input = self.global_agent_history_resume_profile_input.clone();
        if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
            self.global_agent_history_status =
                "Finish IME composition before selecting a Profile".into();
            cx.notify();
            return;
        }
        let profile = input.read(cx).query().trim().to_owned();
        if profile.is_empty() || profile.len() > 256 || profile.chars().any(char::is_control) {
            self.global_agent_history_status =
                "Enter the matching official CLI Profile ID from Settings".into();
            cx.notify();
            return;
        }
        let identity = history_resume_identity(&hit, &profile);
        if self.global_agent_history_resume_armed.as_deref() != Some(identity.as_str()) {
            let retrying = self
                .global_agent_history_pending_mutations
                .contains_key(&identity);
            self.global_agent_history_resume_armed = Some(identity);
            self.global_agent_history_status = if retrying {
                "Previous Resume acknowledgement is unknown. Inspect Live Agents first; then confirm the SAME result to reuse its ORIGINAL request ID".into()
            } else {
                format!("Alera will select the configured {} account '{}', and revalidate its native history. Confirm exact Resume on the SAME result; the provider may reject incompatible credentials", hit.provider, hit.account)
            };
            cx.notify();
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.global_agent_history_status = "Alera CLI unavailable; no Host started".into();
            cx.notify();
            return;
        };
        self.global_agent_history_resume_armed = None;
        self.global_agent_history_busy = true;
        self.global_agent_history_request = self.global_agent_history_request.wrapping_add(1);
        let ticket = self.global_agent_history_request;
        self.global_agent_history_status =
            "Host revalidating native UUID and original registered Worktree…".into();
        cx.notify();
        let mutation_id = reserve_history_resume_mutation(
            &mut self.global_agent_history_pending_mutations,
            &identity,
            || uuid::Uuid::new_v4().to_string(),
        );
        cx.spawn(async move |view, cx| {
            let reply = cx.background_spawn(async move {
                bridge.resume_exact_agent_history(
                    &hit.provider,
                    &hit.account,
                    &hit.project,
                    &hit.workspace,
                    &hit.native_id,
                    &profile,
                    &mutation_id,
                )
            }).await;
            view.update(cx, |view, cx| {
                if view.global_agent_history_request != ticket {
                    return;
                }
                view.global_agent_history_busy = false;
                view.global_agent_history_status = match reply {
                    Ok(value)
                        if value.get("tab")
                            .and_then(|tab| tab.get("id"))
                            .and_then(serde_json::Value::as_str)
                            .is_some() =>
                    {
                        view.global_agent_history_pending_mutations.remove(&identity);
                        "Exact Resume Tab confirmed by Host. Open it from Live Agents; no duplicate launch was made".into()
                    }
                    _ => {
                        "Exact Resume rejected or acknowledgement ambiguous. Inspect Live Agents first; re-confirm the SAME result to reuse the original request ID".into()
                    }
                };
                cx.notify();
            }).ok();
        }).detach();
    }
}

#[derive(Clone, Debug)]
pub(super) struct OriginalConversationMessage {
    role: String,
    text: String,
    timestamp: Option<String>,
}

const ORIGINAL_CONVERSATION_LIMIT: usize = 360;

/// Add older messages without rebuilding the measured layout of surviving
/// messages. An existing logical reading anchor follows the same message;
/// when the retained-window cap evicts that message, clamp to the last row.
fn prepend_original_conversation(
    current: &mut Vec<OriginalConversationMessage>,
    list: &gpui::ListState,
    origin: &mut i64,
    mut older: Vec<OriginalConversationMessage>,
) -> usize {
    let count = older.len();
    if count == 0 {
        return 0;
    }
    let old_count = current.len();
    let old_anchor = list.logical_scroll_top();
    older.append(current);
    let combined_count = older.len();
    let dropped = combined_count.saturating_sub(ORIGINAL_CONVERSATION_LIMIT);
    older.truncate(ORIGINAL_CONVERSATION_LIMIT);
    *current = older;
    *origin = origin.saturating_sub(count as i64);
    list.splice(0..0, count);
    if dropped != 0 {
        list.splice(current.len()..combined_count, 0);
    }
    if old_count != 0 {
        let target_index = old_anchor.item_ix.saturating_add(count);
        let last = current.len().saturating_sub(1);
        list.scroll_to(gpui::ListOffset {
            item_ix: target_index.min(last),
            offset_in_item: if target_index <= last { old_anchor.offset_in_item } else { px(0.) },
        });
    }
    dropped
}

fn parse_original_conversation_page(
    reply: &serde_json::Value,
    previous_before: Option<u64>,
) -> Result<(Vec<OriginalConversationMessage>, Option<u64>), &'static str> {
    if reply.get("source").and_then(serde_json::Value::as_str) != Some("nativeProvider")
        || reply.get("readOnly").and_then(serde_json::Value::as_bool) != Some(true)
    {
        return Err("Historical transcript is not a read-only native source");
    }
    let rows = reply
        .get("messages")
        .and_then(serde_json::Value::as_array)
        .ok_or("Missing native conversation messages")?;
    if rows.len() > 60 {
        return Err("Too many native conversation messages");
    }
    let mut messages = Vec::with_capacity(rows.len());
    for item in rows {
        let role = item
            .get("role")
            .and_then(serde_json::Value::as_str)
            .filter(|role| matches!(*role, "user" | "assistant"))
            .ok_or("Invalid historical message role")?;
        let text = item
            .get("text")
            .and_then(serde_json::Value::as_str)
            .filter(|text| text.chars().count() <= 8000)
            .ok_or("Invalid historical message content")?;
        let timestamp = item
            .get("timestamp")
            .and_then(serde_json::Value::as_str)
            .filter(|timestamp| timestamp.len() <= 64)
            .map(str::to_owned);
        messages.push(OriginalConversationMessage {
            role: role.to_owned(),
            text: text.to_owned(),
            timestamp,
        });
    }
    let before = if reply.get("hasMore").and_then(serde_json::Value::as_bool) == Some(true) {
        Some(
            reply
                .get("nextBefore")
                .and_then(serde_json::Value::as_u64)
                .filter(|next| *next > 0 && previous_before.is_none_or(|old| *next < old))
                .ok_or("Native conversation pagination cursor is stale")?,
        )
    } else {
        None
    };
    Ok((messages, before))
}

#[cfg(test)]
mod original_conversation_tests {
    use super::*;
    use serde_json::json;

    fn conversation_messages(range: std::ops::Range<i32>) -> Vec<OriginalConversationMessage> {
        range.map(|index| OriginalConversationMessage {
            role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
            text: index.to_string(),
            timestamp: None,
        }).collect()
    }

    #[test]
    fn prepend_preserves_exact_reading_anchor_and_retained_message_identity() {
        let mut messages = conversation_messages(0..300);
        let list = gpui::ListState::new(messages.len(), gpui::ListAlignment::Top, px(64.0));
        let mut origin = 0;
        list.scroll_to(gpui::ListOffset { item_ix: 18, offset_in_item: px(12.) });
        assert_eq!(prepend_original_conversation(&mut messages, &list, &mut origin, conversation_messages(-60..0)), 0);
        assert_eq!(messages.len(), 360);
        assert_eq!(list.item_count(), 360);
        assert_eq!(origin, -60);
        assert_eq!(list.logical_scroll_top().item_ix, 78);
        assert_eq!(list.logical_scroll_top().offset_in_item, px(12.));
        assert_eq!(messages[78].text, "18");
        assert_eq!(origin + 78, 18);
        assert_eq!(messages.first().unwrap().text, "-60");
        assert_eq!(messages.last().unwrap().text, "299");
        assert_eq!(prepend_original_conversation(&mut messages, &list, &mut origin, Vec::new()), 0);
        assert_eq!(list.logical_scroll_top().item_ix, 78);
    }

    #[test]
    fn prepend_cap_clamps_evicted_anchor_and_retains_contiguous_older_window() {
        let mut messages = conversation_messages(0..360);
        let list = gpui::ListState::new(messages.len(), gpui::ListAlignment::Top, px(64.));
        let mut origin = 0;
        list.scroll_to(gpui::ListOffset { item_ix: 350, offset_in_item: px(14.) });
        assert_eq!(prepend_original_conversation(&mut messages, &list, &mut origin, conversation_messages(-60..0)), 60);
        assert_eq!(messages.len(), 360);
        assert_eq!(list.item_count(), 360);
        assert_eq!(list.logical_scroll_top().item_ix, 359);
        assert_eq!(list.logical_scroll_top().offset_in_item, px(0.));
        assert_eq!(messages[359].text, "299");
        assert_eq!(origin + 359, 299);
        // An empty initial provider page can still advance its cursor.
        let mut empty = Vec::new();
        let empty_list = gpui::ListState::new(0, gpui::ListAlignment::Top, px(64.));
        let mut empty_origin = 0;
        assert_eq!(prepend_original_conversation(&mut empty, &empty_list, &mut empty_origin, conversation_messages(-2..0)), 0);
        assert_eq!(empty_list.item_count(), 2);
        assert_eq!(empty[0].text, "-2");
    }

    #[test]
    fn native_conversation_read_requires_read_only_source_and_text() {
        let good = json!({"source":"nativeProvider","readOnly":true,"hasMore":true,
        "nextBefore":250,"messages":[
            {"role":"user","text":"question"},
            {"role":"assistant","text":"answer","timestamp":"2026-11-22T01:00:00Z"}
        ]});
        let (messages, next) = parse_original_conversation_page(&good, Some(400)).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].text, "answer");
        assert_eq!(next, Some(250));
        let empty_tool_page = json!({"source":"nativeProvider","readOnly":true,
            "hasMore":true,"nextBefore":300,"messages":[]});
        let (empty, cursor) =
            parse_original_conversation_page(&empty_tool_page, Some(400)).unwrap();
        assert!(empty.is_empty());
        assert_eq!(
            cursor,
            Some(300),
            "tool-only latest page must still permit older original dialogue"
        );
        let mut invalid = good;
        invalid["nextBefore"] = json!(500);
        assert!(parse_original_conversation_page(&invalid, Some(400)).is_err());
        invalid["nextBefore"] = json!(250);
        invalid["messages"][0]["role"] = json!("tool");
        assert!(parse_original_conversation_page(&invalid, Some(400)).is_err());
        invalid["messages"][0]["role"] = json!("user");
        invalid["source"] = json!("untrusted");
        assert!(parse_original_conversation_page(&invalid, Some(400)).is_err());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GlobalAgentPromptTarget {
    handle: String,
    workspace_id: String,
    tab_id: String,
    agent_type: String,
}

impl GlobalAgentPromptTarget {
    fn from_session(session: &TerminalSession) -> Self {
        Self {
            handle: session.handle.clone(),
            workspace_id: session.workspace_id.clone(),
            tab_id: session.tab_id.clone(),
            agent_type: session.agent_type.clone().unwrap_or_default(),
        }
    }

    fn matches_session(&self, session: &TerminalSession) -> bool {
        session.running
            && session.handle == self.handle
            && session.workspace_id == self.workspace_id
            && session.tab_id == self.tab_id
            && session.agent_type.as_deref() == Some(self.agent_type.as_str())
    }

    fn is_live(&self, sessions: &[TerminalSession]) -> bool {
        sessions.iter().any(|session| self.matches_session(session))
    }

    fn dashboard_card_id(&self) -> String {
        // JSON array is unambiguous even for identities with separators.
        format!("global-agent-card:{}", serde_json::json!([
            self.handle, self.workspace_id, self.tab_id, self.agent_type
        ]))
    }
}

#[derive(Debug)]
pub(super) struct GlobalAgentInspectorState {
    target: GlobalAgentPromptTarget,
    /// An independent VT grid, never the Workbench's selected TerminalDock.
    screen: alera_gpui_desktop::vt_screen::VtScreen,
    cursor: Option<u64>,
    read_busy: bool,
    status: String,
    key_queue: std::collections::VecDeque<String>,
    key_sending: bool,
}

impl GlobalAgentInspectorState {
    fn new(target: GlobalAgentPromptTarget) -> Self {
        Self {
            target,
            screen: alera_gpui_desktop::vt_screen::VtScreen::new(50, 160),
            cursor: None,
            read_busy: false,
            status: "Reading the original verified Host Terminal…".into(),
            key_queue: std::collections::VecDeque::new(),
            key_sending: false,
        }
    }
}

impl Workbench {
    /// Sidebar Agent rows follow Classic: focus the verified Host Tab in its
    /// original pane/workspace. Only Dashboard cards open the Inspector modal.
    pub(super) fn open_sidebar_agent_tab(
        &mut self,
        handle: String,
        workspace_id: String,
        tab_id: String,
        agent_type: String,
        cx: &mut Context<Self>,
    ) {
        let target = AgentNavigationTarget {
            session_id: handle,
            workspace_id,
            tab_id,
            agent_type,
        };
        if self.terminals.session_list_is_stale()
            || alera_gpui_desktop::agent_status_notifications::validated_sidebar_navigation_target(
                &target,
                &self.terminals.sessions,
            )
            .is_none()
        {
            self.agent_navigation.cancel();
            self.terminals.status = "Agent identity changed; refresh before opening Tab".into();
            self.refresh_terminals(cx);
            cx.notify();
            return;
        }
        // The shared deferred navigation rechecks the full Host identity,
        // reuses the existing Tab or opens a local view, and never resumes an Agent.
        self.agent_navigation
            .begin(target, AgentNavigationSource::Sidebar);
        cx.notify();
    }

    fn open_global_agent_inspector(
        &mut self,
        target: GlobalAgentPromptTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.terminals.session_list_is_stale() || !target.is_live(&self.terminals.sessions) {
            self.terminals.status = "Agent identity changed; refresh before inspecting".into();
            cx.notify();
            return;
        }
        if let Some(session) = self.terminals.sessions.iter().find(|session| {
            session.handle == target.handle
                && session.workspace_id == target.workspace_id
                && session.tab_id == target.tab_id
        }) {
            if let Some(generation) = dashboard_completion(session) {
                self.agent_completion_acknowledgements
                    .insert(dashboard_identity(session), generation.to_owned());
            }
        }
        self.global_agent_inspector_epoch = self.global_agent_inspector_epoch.wrapping_add(1);
        self.global_agent_inspector = Some(GlobalAgentInspectorState::new(target));
        self.global_agent_control_armed = None;
        self.global_agent_target = None;
        self.global_agent_inspector_input
            .update(cx, |input, cx| input.clear(cx));
        window.focus(
            &self.global_agent_inspector_input.read(cx).focus_handle(cx),
            cx,
        );
        self.refresh_global_agent_inspector(cx);
        cx.notify();
    }

    fn close_global_agent_inspector(&mut self, cx: &mut Context<Self>) {
        self.global_agent_inspector_epoch = self.global_agent_inspector_epoch.wrapping_add(1);
        self.global_agent_inspector = None;
        // The Host remains fully running. Any late read or key ACK is discarded
        // by the Inspector epoch and cannot select a different Agent.
        cx.notify();
    }

    /// A single Workbench timer calls this only while the Modal is visible.
    /// It never creates, attaches, focuses or resizes a Host PTY.
    pub(super) fn refresh_global_agent_inspector(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.global_agent_inspector.as_mut() else {
            return;
        };
        if state.read_busy {
            return;
        }
        if self.terminals.session_list_is_stale() || !state.target.is_live(&self.terminals.sessions)
        {
            state.status = "Agent identity is stale; input is blocked until refreshed".into();
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            state.status = "Existing Host CLI unavailable".into();
            cx.notify();
            return;
        };
        state.read_busy = true;
        let cursor = state.cursor;
        let target = state.target.clone();
        let read_target = target.clone();
        let epoch = self.global_agent_inspector_epoch;
        cx.spawn(async move |view, cx| {
            let reply = cx
                .background_spawn(async move {
                    bridge.read_terminal_bounded(&read_target.handle, cursor, 16 * 1024)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.global_agent_inspector_epoch != epoch {
                    return;
                }
                let Some(state) = view.global_agent_inspector.as_mut() else {
                    return;
                };
                if state.target != target {
                    return;
                }
                state.read_busy = false;
                if view.terminals.session_list_is_stale()
                    || !target.is_live(&view.terminals.sessions)
                {
                    state.status = "Host identity changed; stopped displaying stale output".into();
                    cx.notify();
                    return;
                }
                match reply {
                    Ok(chunk) if chunk.handle == target.handle => {
                        if chunk.truncated {
                            state.screen.reset();
                        }
                        if state.cursor != Some(chunk.next_cursor) || chunk.truncated {
                            state.screen.feed(&chunk.text);
                            state.cursor = Some(chunk.next_cursor);
                        }
                        state.status = if chunk.running {
                            "Live Terminal · type directly · Esc reaches Agent · close with ×"
                                .into()
                        } else {
                            "Terminal is no longer running; input disabled".into()
                        };
                    }
                    _ => state.status = "Cannot read verified Host Terminal; retrying…".into(),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn enqueue_global_agent_inspector_key(
        &mut self,
        text: String,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(state) = self.global_agent_inspector.as_mut() else {
            return false;
        };
        if self.terminals.session_list_is_stale()
            || !state.target.is_live(&self.terminals.sessions)
            || text.is_empty()
            || text.len() > 4096
            || text.contains('\0')
        {
            state.status = "Terminal input blocked: invalid text or stale Agent".into();
            cx.notify();
            return false;
        }
        if state.key_queue.len() >= 256
            || state.key_queue.iter().map(String::len).sum::<usize>() + text.len() > 8192
        {
            state.status = "Terminal input queue is full; retry after pending input".into();
            cx.notify();
            return false;
        }
        state.key_queue.push_back(text);
        self.flush_global_agent_inspector_keys(cx);
        true
    }

    fn flush_global_agent_inspector_keys(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.global_agent_inspector.as_mut() else {
            return;
        };
        if state.key_sending {
            return;
        }
        let Some(mut text) = state.key_queue.pop_front() else {
            return;
        };
        // Amortize per-keystroke CLI startup while preserving byte order,
        // including Escape/Enter and finalized IME characters.
        while let Some(next) = state.key_queue.front() {
            if text.len() + next.len() > 1024 {
                break;
            }
            text.push_str(&state.key_queue.pop_front().expect("queued input"));
        }
        let target = state.target.clone();
        if self.terminals.session_list_is_stale() || !target.is_live(&self.terminals.sessions) {
            state.key_queue.clear();
            state.status = "Agent identity changed; queued input discarded".into();
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            state.key_queue.clear();
            state.status = "Host CLI unavailable; queued input discarded".into();
            cx.notify();
            return;
        };
        state.key_sending = true;
        let input_target = target.clone();
        let epoch = self.global_agent_inspector_epoch;
        cx.spawn(async move |view, cx| {
            let sent = cx
                .background_spawn(async move {
                    bridge.write_verified_agent_raw(
                        &input_target.handle,
                        &input_target.workspace_id,
                        &input_target.tab_id,
                        &text,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.global_agent_inspector_epoch != epoch {
                    return;
                }
                let Some(state) = view.global_agent_inspector.as_mut() else {
                    return;
                };
                if state.target != target {
                    return;
                }
                state.key_sending = false;
                if let Err(error) = sent {
                    state.key_queue.clear();
                    state.status = format!("Host rejected Agent input: {error}");
                } else {
                    view.flush_global_agent_inspector_keys(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn send_global_agent_inspector_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.global_agent_inspector.is_none() {
            return false;
        }
        if self.global_agent_inspector_input.read(cx).composing()
            || win_ime::focused_native_text_mode()
        {
            // Zhuyin/IME candidate controls belong to the IME until commit.
            return false;
        }
        if let Some(shortcut) = alera_gpui_desktop::terminal::terminal_clipboard_shortcut(
            &event.keystroke.key,
            event.keystroke.modifiers.control,
            event.keystroke.modifiers.shift,
            event.keystroke.modifiers.alt,
            event.keystroke.modifiers.platform,
        ) {
            match shortcut {
                TerminalClipboardShortcut::Copy => {
                    if let Some(inspector) = self.global_agent_inspector.as_ref() {
                        let text = inspector.screen.contents();
                        if !text.is_empty() {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                        }
                    }
                    return true;
                }
                TerminalClipboardShortcut::Paste => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        if let Some(inspector) = self.global_agent_inspector.as_ref() {
                            if let Ok(payload) = terminal_clipboard_payload_on_screen(&inspector.screen, &text) {
                                self.enqueue_global_agent_inspector_key(payload, cx);
                            }
                        }
                    }
                    return true;
                }
            }
        }
        let Some(bytes) = encode_terminal_key(
            &event.keystroke.key,
            event.keystroke.key_char.as_deref(),
            event.keystroke.modifiers.control,
            event.keystroke.modifiers.alt,
            event.keystroke.modifiers.platform,
        ) else {
            return false;
        };
        let ascii = bytes.len() == 1
            && (bytes.as_bytes()[0].is_ascii_graphic() || bytes == " ")
            && !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt;
        let sent = self.enqueue_global_agent_inspector_key(bytes.clone(), cx);
        if sent && ascii {
            self.global_agent_inspector_input.update(cx, |input, _| {
                input.note_terminal_ascii_key(&bytes);
            });
        }
        sent
    }
}

/// Host response classification matters: a failed preflight cannot have
/// launched a PTY, while a lost launch acknowledgement might have done so.
enum GlobalAgentCreateReply {
    NotIssued(&'static str),
    Launched(
        GlobalAgentLaunchReceipt,
        Option<Vec<alera_gpui_desktop::terminal::TerminalSession>>,
    ),
    OutcomeUnknown,
}

#[derive(Debug)]
pub(super) enum GlobalAgentLaunchReceipt {
    Installed(alera_gpui_desktop::terminal::CreatedHostTerminal),
    Profile(LaunchedAgentTab),
}

impl GlobalAgentLaunchReceipt {
    fn matches(&self, sessions: &[TerminalSession], expected: &str) -> bool {
        match self {
            Self::Installed(created) => sessions
                .iter()
                .any(|session| created.matches_host_verified_agent_session(session, expected)),
            Self::Profile(created) => matching_agent_handle(created, sessions, expected).is_some(),
        }
    }
}

fn dashboard_installed_choices(agents: &[InstalledAgentCli]) -> Vec<(String, String)> {
    agents
        .iter()
        .map(|agent| (agent.id.clone(), agent.new_tab_menu_label().to_owned()))
        .collect()
}

// The UI must not enable launch on a stale catalog selection. The Host-side
// launch validation still performs its own authoritative identity checks.
fn dashboard_create_choices_ready(
    choices: &[&Vec<(String, String)>; 4],
    selected: &[Option<&str>; 4],
) -> bool {
    choices.iter().zip(selected).all(|(choices, selected)| {
        choices.iter().any(|(id, _)| Some(id.as_str()) == *selected)
    })
}

impl Workbench {
    fn reset_original_conversation_messages(&mut self) {
        self.global_agent_transcript_messages.clear();
        self.global_agent_transcript_list.reset(0);
        self.global_agent_transcript_message_origin = 0;
    }

    pub(super) fn close_original_conversation(&mut self) {
        self.global_agent_transcript_request = self.global_agent_transcript_request.wrapping_add(1);
        self.global_agent_transcript_target = None;
        self.reset_original_conversation_messages();
        self.global_agent_transcript_before = None;
        self.global_agent_transcript_busy = false;
        self.global_agent_transcript_status.clear();
    }

    fn original_conversation_dialog_is_current(
        &self, target: &GlobalAgentPromptTarget, ticket: u64,
    ) -> bool {
        self.global_agent_transcript_dialog_ticket == ticket
            && self.global_agent_transcript_target.as_ref() == Some(target)
            && !self.global_agent_history_open
    }

    fn dismiss_original_conversation_dialog(&mut self, ticket: u64, cx: &mut Context<Self>) {
        if self.global_agent_transcript_dialog_ticket == ticket
            && self.global_agent_transcript_target.is_some()
        {
            self.close_original_conversation();
            cx.notify();
        }
    }

    fn open_original_conversation_dialog(
        &mut self, target: GlobalAgentPromptTarget, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx)
            || self.global_agent_history_open
            || self.terminals.session_list_is_stale()
            || !target.is_live(&self.terminals.sessions)
            || !matches!(target.agent_type.as_str(), "claude" | "codex")
        {
            return;
        }
        self.close_original_conversation();
        self.global_agent_control_armed = None;
        self.global_agent_transcript_dialog_ticket = self.global_agent_transcript_dialog_ticket.wrapping_add(1);
        let ticket = self.global_agent_transcript_dialog_ticket;
        self.global_agent_transcript_target = Some(target.clone());
        self.load_original_conversation(target.clone(), false, cx);
        let owner = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, window, cx| {
            let viewport = window.viewport_size();
            let width = (f32::from(viewport.width) - 48.).clamp(280., 900.);
            let height = (f32::from(viewport.height) - 140.).clamp(200., 680.);
            let content = owner.upgrade().map(|entity| {
                entity.update(cx, |view, cx| view.render_original_conversation_dialog(&target, ticket, height, cx))
            }).unwrap_or_else(|| div().into_any_element());
            let cancel_owner = owner.clone();
            let close_owner = owner.clone();
            dialog.title("Original provider conversation · read only")
                .w(px(width))
                .centered()
                .close_button(true)
                .overlay_closable(true)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| {
                    let _ = cancel_owner.update(cx, |view, cx| view.dismiss_original_conversation_dialog(ticket, cx));
                    true
                })
                .on_close(move |_, _, cx| {
                    let _ = close_owner.update(cx, |view, cx| view.dismiss_original_conversation_dialog(ticket, cx));
                })
                .child(content)
        });
        cx.notify();
    }

    fn render_original_conversation_dialog(
        &self, target: &GlobalAgentPromptTarget, ticket: u64, height: f32, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let current = self.original_conversation_dialog_is_current(target, ticket);
        let mut content = div().w_full().min_w_0().h(px(height)).min_h_0().flex().flex_col().gap_2();
        if current {
            let live = !self.terminals.session_list_is_stale() && target.is_live(&self.terminals.sessions);
            let ready = live && !self.global_agent_transcript_busy;
            let count = self.global_agent_transcript_messages.len();
            let request = self.global_agent_transcript_request;
            let origin = self.global_agent_transcript_message_origin;
            let row_target = target.clone();
            let older_target = target.clone();
            let latest_target = target.clone();
            content = content
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                    "{} · Worktree {} · Tab {}", target.agent_type, target.workspace_id, target.tab_id
                )))
                .child(div().text_xs().text_color(rgb(MUTED)).child(self.global_agent_transcript_status.clone()))
                .when(!live, |body| body.child(div().text_xs().text_color(rgb(MUTED)).child(
                    "Live Agent identity is no longer confirmed. Existing read-only messages are retained; reload is disabled."
                )))
                .child(div().w_full().flex().items_center().gap_2()
                    .child(native_components::compact_action(
                        "global-agent-original-older", "Load older native messages",
                        ready && self.global_agent_transcript_before.is_some(),
                    ).on_click(cx.listener(move |view, _, _, cx| {
                        if view.original_conversation_dialog_is_current(&older_target, ticket) {
                            view.load_original_conversation(older_target.clone(), true, cx);
                        }
                    })))
                    .child(native_components::compact_action(
                        "global-agent-original-latest", "Latest page", ready,
                    ).on_click(cx.listener(move |view, _, _, cx| {
                        if view.original_conversation_dialog_is_current(&latest_target, ticket) {
                            view.load_original_conversation(latest_target.clone(), false, cx);
                        }
                    })))
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{count} messages")))
                )
                .child(if count == 0 {
                    div().flex_1().min_h_0().flex().items_center().justify_center().text_sm().text_color(rgb(MUTED))
                        .child(if self.global_agent_transcript_busy { "Loading…" } else { "No original user/assistant messages in this page" })
                        .into_any_element()
                } else {
                    gpui::list(self.global_agent_transcript_list.clone(),
                        cx.processor(move |view, index: usize, _, _cx| {
                            if !view.original_conversation_dialog_is_current(&row_target, ticket)
                                || view.global_agent_transcript_request != request
                                || view.global_agent_transcript_message_origin != origin
                            {
                                return div().into_any_element();
                            }
                            let Some(message) = view.global_agent_transcript_messages.get(index) else {
                                return div().into_any_element();
                            };
                            let role = if message.role == "user" { "You" } else { "Agent" };
                            let stable_index = origin.saturating_add(index as i64);
                            div().id(format!("global-agent-original-message:{ticket}:{stable_index}"))
                                .w_full().min_w_0().pb_2()
                                .child(div().w_full().min_w_0().px_2().py_2().rounded_md().bg(rgb(PANEL))
                                    .flex().flex_col().gap_1()
                                    .child(div().text_xs().text_color(rgb(MUTED)).child(
                                        message.timestamp.as_deref().map_or_else(|| role.to_owned(), |time| format!("{role} · {time}"))
                                    ))
                                    .child(div().w_full().min_w_0().text_sm().child(message.text.clone())))
                                .into_any_element()
                        }),
                    ).flex_1().min_h_0().w_full().into_any_element()
                });
        } else {
            content = content.child(div().flex_1().text_sm().child("Original conversation changed or was closed. Select an Agent again."));
        }
        content.child(native_components::compact_action("global-agent-original-close", "Close", true)
            .on_click(cx.listener(move |view, _, window, cx| {
                if view.global_agent_transcript_dialog_ticket == ticket {
                    view.dismiss_original_conversation_dialog(ticket, cx);
                    window.close_dialog(cx);
                }
            }))).into_any_element()
    }

    /// Explicit-click, read-only provider transcript page. This never calls
    /// terminal.read/write/attach and never starts or resumes a new Agent.
    fn load_original_conversation(
        &mut self,
        target: GlobalAgentPromptTarget,
        older: bool,
        cx: &mut Context<Self>,
    ) {
        if self.global_agent_transcript_busy
            || self.global_agent_transcript_target.as_ref() != Some(&target)
            || self.global_agent_history_open
        {
            return;
        }
        if self.terminals.session_list_is_stale()
            || !target.is_live(&self.terminals.sessions)
            || !matches!(target.agent_type.as_str(), "claude" | "codex")
        {
            self.global_agent_transcript_status =
                "Live Agent identity changed; refresh Host before reading history".into();
            cx.notify();
            return;
        }
        if older
            && (self.global_agent_transcript_target.as_ref() != Some(&target)
                || self.global_agent_transcript_before.is_none())
        {
            return;
        }
        let before = if older {
            self.global_agent_transcript_before
        } else {
            None
        };
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.global_agent_transcript_status =
                "Local Alera CLI unavailable; original conversation was not read".into();
            cx.notify();
            return;
        };
        if !older {
            self.reset_original_conversation_messages();
            self.global_agent_transcript_before = None;
        }
        self.global_agent_transcript_busy = true;
        self.global_agent_transcript_status =
            "Reading original native user/assistant messages (read only)…".into();
        self.global_agent_transcript_request = self.global_agent_transcript_request.wrapping_add(1);
        let ticket = self.global_agent_transcript_request;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let requested = target.clone();
            let result = cx.background_spawn(async move {
                bridge.read_resumed_agent_messages(
                    &target.workspace_id, &target.tab_id, before
                )
            }).await;
            view.update(cx, |view, cx| {
                if view.global_agent_transcript_request != ticket
                    || view.global_agent_transcript_target.as_ref() != Some(&requested) {
                    return;
                }
                view.global_agent_transcript_busy = false;
                match result {
                    Ok(reply) => match parse_original_conversation_page(&reply, before) {
                        Ok((messages, next_before)) => {
                            let dropped = if older {
                                prepend_original_conversation(
                                    &mut view.global_agent_transcript_messages,
                                    &view.global_agent_transcript_list,
                                    &mut view.global_agent_transcript_message_origin,
                                    messages,
                                )
                            } else {
                                view.global_agent_transcript_list.reset(messages.len());
                                view.global_agent_transcript_message_origin = 0;
                                view.global_agent_transcript_messages = messages;
                                0
                            };
                            view.global_agent_transcript_before = next_before;
                            view.global_agent_transcript_status = if dropped > 0 {
                                format!("Original provider-native dialogue · read only · retained {ORIGINAL_CONVERSATION_LIMIT} messages; {dropped} newer messages removed from this view (Latest page restores recent history)")
                            } else {
                                "Original provider-native dialogue · read only · live Terminal unchanged".into()
                            };
                        }
                        Err(_) => {
                            // A rejected page must not erase previously validated
                            // messages or consume their cursor. Match Classic's
                            // retry behavior, while continuing to reject invalid data.
                            view.global_agent_transcript_status = if older {
                                "Older native history page was invalid; existing messages retained. Retry Load older native messages.".into()
                            } else {
                                "Native history response was invalid; nothing was sent to Agent".into()
                            };
                        }
                    },
                    Err(_) => {
                        // A Host timeout is not proof that the original session
                        // is missing. Preserve the verified page and retry cursor.
                        view.global_agent_transcript_status = if older {
                            "Could not load older native messages; existing messages retained. Retry Load older native messages.".into()
                        } else {
                            "Original history unavailable: Host request failed or no unique verified native Session source. Retry Latest page.".into()
                        };
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
    }
}

impl Workbench {
    /// Popup selection only arms an action. The standard confirmation dialog
    /// must confirm the exact same target, and a cancelled or superseded
    /// request is never promoted into a new control operation.
    fn open_dashboard_control_confirmation(
        &mut self,
        target: GlobalAgentPromptTarget,
        terminate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) || !self.global_agent_maximized || self.global_agent_history_open {
            return;
        }
        self.global_agent_control_armed = None;
        self.confirm_global_agent_control(target.clone(), terminate, cx);
        if self.global_agent_control_armed.as_ref() != Some(&(target.clone(), terminate)) {
            return;
        }
        let owner = cx.entity().downgrade();
        let title = if terminate { "Terminate Agent session?" } else { "Interrupt Agent turn?" };
        let description = if terminate {
            "This ends the Host PTY and may erase its retained Terminal history. Use Hide to preserve it instead."
        } else {
            "Only the current Agent turn is interrupted. The Terminal session stays running."
        };
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let confirm_owner = owner.clone();
            let confirm_target = target.clone();
            let close_owner = owner.clone();
            let close_target = target.clone();
            dialog.confirm()
                .title(title)
                .description(description)
                .ok_text(if terminate { "Terminate session" } else { "Interrupt turn" })
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    let _ = confirm_owner.update(cx, |view, cx| {
                        if view.global_agent_maximized && !view.global_agent_history_open
                            && view.global_agent_control_armed.as_ref() == Some(&(confirm_target.clone(), terminate)) {
                            view.confirm_global_agent_control(confirm_target.clone(), terminate, cx);
                        }
                    });
                    true
                })
                .on_close(move |_, _, cx| {
                    let _ = close_owner.update(cx, |view, cx| {
                        if view.global_agent_control_armed.as_ref() == Some(&(close_target.clone(), terminate)) {
                            view.global_agent_control_armed = None;
                            view.global_agent_control_status = "Agent control cancelled".into();
                            cx.notify();
                        }
                    });
                })
        });
    }

    fn dashboard_more_menu(
        owner: gpui::WeakEntity<Self>,
        target: GlobalAgentPromptTarget,
    ) -> impl Fn(gpui_kit::component::menu::PopupMenu, &mut Window, &mut Context<gpui_kit::component::menu::PopupMenu>) -> gpui_kit::component::menu::PopupMenu + 'static {
        move |mut menu, _, cx| {
            let Some(entity) = owner.upgrade() else { return menu; };
            let view = entity.read(cx);
            let key = (target.handle.clone(), target.workspace_id.clone(), target.tab_id.clone());
            let current = view.terminals.sessions.iter().find(|row| {
                dashboard_identity(row) == key && row.agent_type.as_deref() == Some(target.agent_type.as_str())
            });
            let live = !view.terminals.session_list_is_stale() && target.is_live(&view.terminals.sessions);
            let busy = view.global_agent_control_busy || view.global_agent_submit_busy;
            let hidden = view.global_agent_hidden.contains(&key);
            if let Some(generation) = current.and_then(dashboard_completion).map(str::to_owned) {
                let unread = view.agent_completion_acknowledgements.get(&key) != Some(&generation);
                let receipt_owner = owner.clone();
                let receipt_target = target.clone();
                let receipt_key = key.clone();
                menu = menu.item(PopupMenuItem::new(if unread { "Mark as read" } else { "Mark as unread" })
                    .disabled(!live)
                    .on_click(move |_, _, cx| {
                        let _ = receipt_owner.update(cx, |view, cx| {
                            if view.terminals.session_list_is_stale() || !receipt_target.is_live(&view.terminals.sessions) {
                                return;
                            }
                            let current = view.terminals.sessions.iter().find(|row| dashboard_identity(row) == receipt_key);
                            if current.and_then(dashboard_completion) != Some(generation.as_str()) {
                                return;
                            }
                            if unread {
                                view.agent_completion_acknowledgements.insert(receipt_key.clone(), generation.clone());
                            } else {
                                view.agent_completion_acknowledgements.remove(&receipt_key);
                            }
                            view.global_agent_control_armed = None;
                            cx.notify();
                        });
                    }));
            }
            if matches!(target.agent_type.as_str(), "claude" | "codex") {
                let original_owner = owner.clone();
                let original_target = target.clone();
                menu = menu.item(PopupMenuItem::new("Original conversation · read only")
                    .disabled(!live || view.global_agent_transcript_busy)
                    .on_click(move |_, window, cx| {
                        let owner = original_owner.clone();
                        let target = original_target.clone();
                        // Let the dropdown restore focus before opening the independent modal.
                        window.defer(cx, move |window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                view.open_original_conversation_dialog(target, window, cx);
                            });
                        });
                    }));
            }
            let hide_owner = owner.clone();
            let hide_target = target.clone();
            menu = menu.item(PopupMenuItem::new(if hidden { "Show" } else { "Hide" })
                .disabled(!live)
                .on_click(move |_, _, cx| {
                    let _ = hide_owner.update(cx, |view, cx| {
                        if view.terminals.session_list_is_stale() || !hide_target.is_live(&view.terminals.sessions) {
                            return;
                        }
                        if view.global_agent_hidden.contains(&key) != hidden {
                            return;
                        }
                        view.global_agent_control_armed = None;
                        if hidden {
                            view.global_agent_hidden.remove(&key);
                        } else {
                            view.global_agent_hidden.insert(key.clone());
                            if view.global_agent_target.as_ref().is_some_and(|target| {
                                target.handle == key.0 && target.workspace_id == key.1 && target.tab_id == key.2
                            }) {
                                view.global_agent_target = None;
                                view.global_agent_submit_status = "Hidden card; direct input target cleared".into();
                            }
                        }
                        cx.notify();
                    });
                }));
            menu = menu.separator();
            for (terminate, label) in [(false, "Interrupt turn…"), (true, "Terminate session…")] {
                let action_owner = owner.clone();
                let action_target = target.clone();
                menu = menu.item(PopupMenuItem::new(label)
                    .disabled(!live || busy)
                    .on_click(move |_, window, cx| {
                        let owner = action_owner.clone();
                        let target = action_target.clone();
                        // The menu dismisses after its callback. Open the modal
                        // only after that dismissal has restored prior focus.
                        window.defer(cx, move |window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                view.open_dashboard_control_confirmation(target, terminate, window, cx);
                            });
                        });
                    }));
            }
            menu
        }
    }

    /// Both interrupt and terminate require two deliberate clicks on the SAME
    /// live Host identity. Switching target or hiding a card disarms the action.
    fn confirm_global_agent_control(
        &mut self,
        target: GlobalAgentPromptTarget,
        terminate: bool,
        cx: &mut Context<Self>,
    ) {
        if self.global_agent_control_busy || self.global_agent_submit_busy {
            return;
        }
        if self.terminals.session_list_is_stale() || !target.is_live(&self.terminals.sessions) {
            self.global_agent_control_armed = None;
            self.global_agent_control_status =
                "Agent identity stale; refresh Host inventory before controlling".into();
            cx.notify();
            return;
        }
        if self.global_agent_control_armed.as_ref() != Some(&(target.clone(), terminate)) {
            self.global_agent_control_armed = Some((target, terminate));
            self.global_agent_control_status = if terminate {
                "Confirm in the dialog: termination ends the Host PTY and may erase its retained Terminal history. Hide Card to preserve it"
            } else {
                "Confirm in the dialog: only the Agent's current turn is interrupted; the PTY stays running"
            }.into();
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.global_agent_control_armed = None;
            self.global_agent_control_status =
                "Existing Runtime Host CLI unavailable; no action was taken".into();
            cx.notify();
            return;
        };
        self.global_agent_control_armed = None;
        self.global_agent_control_busy = true;
        self.global_agent_control_status =
            "Requesting Host-verified Agent lifecycle control…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let current_target = target.clone();
            let result = cx.background_spawn(async move {
                bridge.control_verified_agent(
                    &target.handle, &target.workspace_id, &target.tab_id, terminate,
                )
            }).await;
            view.update(cx, |view, cx| {
                view.global_agent_control_busy = false;
                if result.is_ok() {
                    view.global_agent_control_status = if terminate {
                        "Host acknowledged Agent Session termination. Refresh the list"
                    } else {
                        "Host accepted Agent interrupt. Check its next Hook state"
                    }.into();
                    if terminate {
                        view.global_agent_hidden.remove(&(
                            current_target.handle.clone(),
                            current_target.workspace_id.clone(),
                            current_target.tab_id.clone(),
                        ));
                        if view.global_agent_target.as_ref() == Some(&current_target) {
                            view.global_agent_target = None;
                        }
                    }
                    view.refresh_terminals(cx);
                } else {
                    // The Host may have executed the action before its response
                    // was lost. Never auto-repeat a terminate or Ctrl-C.
                    view.global_agent_control_status =
                        "Control outcome unconfirmed. Inspect refreshed Host inventory before any retry".into();
                    view.refresh_terminals(cx);
                }
                cx.notify();
            }).ok();
        }).detach();
    }
}

impl Workbench {
    fn open_global_agent_create(&mut self, cx: &mut Context<Self>) {
        self.global_agent_create_picker = None;
        self.global_agent_create_open = true;
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        if self.runtime_bridge.is_none() {
            self.global_agent_create_status = "Alera CLI unavailable. No Host started".into();
        } else {
            self.global_agent_create_status =
                "Select a Project, Workspace and installed Agent".into();
            self.refresh_mcp_host_workspaces(cx);
            self.refresh_installed_agent_clis(cx);
            self.refresh_agent_profiles(cx);
        }
        cx.notify();
    }

    /// Restore only Dashboard-owned profile launch tracking. A pending
    /// ordinary Terminal create belongs to its original pane owner and must
    /// never be acknowledged from this panel.
    fn select_global_agent_create_workspace(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.global_agent_create_busy || self.global_agent_create_journal.is_some() {
            self.global_agent_create_status =
                "Resolve the previous Agent creation before selecting another Worktree".into();
            cx.notify();
            return;
        }
        let root = match alera_gpui_desktop::terminal::resolve_registered_host_workspace_path(
            id,
            &self.mcp_host_workspaces,
        ) {
            Ok(root) => root,
            Err(_) => {
                self.global_agent_create_status =
                    "Selected Worktree was removed from Host. Refresh to choose again".into();
                cx.notify();
                return;
            }
        };
        if alera_gpui_desktop::terminal::validate_global_agent_launch_workspace(
            id,
            &root,
            &self.mcp_host_workspaces,
        )
        .is_err()
        {
            self.global_agent_create_status = "Ambiguous Worktree; refresh Host inventory".into();
            cx.notify();
            return;
        }
        let Some(store) = self.session_store.as_ref() else {
            self.global_agent_create_status = "Native recovery storage unavailable".into();
            cx.notify();
            return;
        };
        match store.pending_host_create(&root) {
            Ok(Some(marker)) if marker.is_global_agent_profile() => {
                self.global_agent_create_workspace = Some(id.to_owned());
                self.global_agent_create_journal = Some((root, marker));
                self.global_agent_create_pending = None;
                self.global_agent_create_expected_agent = None;
                self.global_agent_create_inventory_verified = false;
                self.global_agent_create_ack_armed = false;
                self.global_agent_create_status =
                    "Recovered an uncertain Dashboard launch from disk; inspect fresh Host sessions before acknowledging".into();
                self.refresh_terminals(cx);
            }
            Ok(Some(_)) => {
                self.global_agent_create_status =
                    "Another Terminal/Agent creation owns this Worktree recovery marker. Reopen its original pane".into();
            }
            Ok(None) => {
                self.global_agent_create_workspace = Some(id.to_owned());
                self.global_agent_create_status =
                    "Workspace selected. Choose an installed Agent".into();
            }
            Err(_) => {
                self.global_agent_create_status =
                    "Invalid create journal; preserve it and inspect Host sessions".into();
            }
        }
        cx.notify();
    }

    /// Launch without switching the editor or stealing another pane's focus.
    /// A durable per-worktree marker is reserved before the Host RPC.
    fn launch_global_agent(&mut self, cx: &mut Context<Self>) {
        self.global_agent_create_picker = None;
        if self.global_agent_create_busy || self.global_agent_create_journal.is_some() {
            self.global_agent_create_status =
                "Previous Agent creation is still pending. Inspect Host sessions; do not retry"
                    .into();
            cx.notify();
            return;
        }
        if self.agent_launch_busy || self.terminal_create_flow.is_active() {
            self.global_agent_create_status =
                "Finish the existing Agent/Terminal create before launching another".into();
            cx.notify();
            return;
        }
        if self.mcp_host_workspaces_loading
            || self.installed_agent_clis_loading
            || (self.global_agent_create_profile.is_some() && self.agent_profiles_loading)
        {
            self.global_agent_create_status =
                "Workspace/Agent inventory is refreshing; try after it completes".into();
            cx.notify();
            return;
        }
        let Some(workspace_id) = self.global_agent_create_workspace.clone() else {
            self.global_agent_create_status = "Select a registered Worktree first".into();
            cx.notify();
            return;
        };
        let valid_project = self
            .global_agent_create_project
            .as_deref()
            .is_some_and(|project| {
                self.runtime_catalog.as_ref().is_some_and(|catalog| {
                    catalog.projects.iter().any(|entry| entry.id == project)
                        && catalog.workspaces.iter().any(|workspace| {
                            workspace.id == workspace_id
                                && workspace.project_id == project
                                && !workspace.is_archived
                        })
                })
            });
        if !valid_project {
            self.global_agent_create_status =
                "Project/Workspace selection changed. Select again.".into();
            cx.notify();
            return;
        }
        let Some(agent_type) = self.global_agent_create_agent.clone() else {
            self.global_agent_create_status = "Select an installed Agent first".into();
            cx.notify();
            return;
        };
        let Some(executable) = self
            .installed_agent_clis
            .iter()
            .find(|agent| agent.id == agent_type)
            .map(|agent| agent.executable_path.to_string_lossy().into_owned())
        else {
            self.global_agent_create_status =
                "Installed Agent changed; refresh before launching".into();
            cx.notify();
            return;
        };
        let profile_id = self.global_agent_create_profile.clone();
        if let Some(id) = profile_id.as_deref() {
            if !self.agent_profiles.iter().any(|profile| {
                profile.id == id
                    && alera_core::agent_descriptor::canonical_agent_id(&profile.agent_type)
                        == Some(agent_type.as_str())
            }) {
                self.global_agent_create_status = "Agent Profile changed; select again".into();
                cx.notify();
                return;
            }
        }
        let root = match alera_gpui_desktop::terminal::resolve_registered_host_workspace_path(
            &workspace_id,
            &self.mcp_host_workspaces,
        ) {
            Ok(root) => root,
            Err(_) => {
                self.global_agent_create_status =
                    "Workspace selection is no longer registered. Refresh Host workspaces".into();
                cx.notify();
                return;
            }
        };
        if alera_gpui_desktop::terminal::validate_global_agent_launch_workspace(
            &workspace_id,
            &root,
            &self.mcp_host_workspaces,
        )
        .is_err()
        {
            self.global_agent_create_status = "Ambiguous Workspace ID or path; refresh".into();
            cx.notify();
            return;
        }
        let input = self.global_agent_create_prompt_input.read(cx);
        if profile_id.is_some() && input.composing() {
            self.global_agent_create_status = "Finish IME composition before launching".into();
            cx.notify();
            return;
        }
        let prompt = input.query().trim().to_owned();
        if profile_id.is_some()
            && (prompt.is_empty() || prompt.len() > 8192 || prompt.contains('\0'))
        {
            self.global_agent_create_status = "Initial Agent task must be 1–8192 bytes".into();
            cx.notify();
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.global_agent_create_status = "Alera CLI unavailable; no Agent launched".into();
            cx.notify();
            return;
        };
        let Some(store) = self.session_store.as_ref() else {
            self.global_agent_create_status =
                "Cannot launch without durable Native recovery storage".into();
            cx.notify();
            return;
        };
        let journal = match store.reserve_global_agent_profile_create(&root) {
            Ok(record) => record,
            Err(_) => {
                self.global_agent_create_status =
                    "Unresolved Host create marker for this Worktree. Inspect existing sessions; no new PTY issued".into();
                cx.notify();
                return;
            }
        };
        self.global_agent_create_journal = Some((root.clone(), journal));
        self.global_agent_create_pending = None;
        self.global_agent_create_expected_agent = Some(agent_type.clone());
        self.global_agent_create_inventory_verified = false;
        self.global_agent_create_ack_armed = false;
        self.global_agent_create_busy = true;
        self.global_agent_create_request = self.global_agent_create_request.wrapping_add(1);
        let ticket = self.global_agent_create_request;
        self.global_agent_create_status =
            "Checking fresh Host Workspace identity before launch…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let reply = cx.background_spawn(async move {
                let fresh = match bridge.list_registered_workspaces() {
                    Ok(fresh) => fresh,
                    Err(_) => return GlobalAgentCreateReply::NotIssued(
                        "Host Workspace inventory unavailable; no Agent started",
                    ),
                };
                if alera_gpui_desktop::terminal::validate_global_agent_launch_workspace(
                    &workspace_id, &root, &fresh,
                ).is_err() {
                    return GlobalAgentCreateReply::NotIssued(
                        "Target Worktree changed since selection; no Agent started",
                    );
                }
                let launched = match profile_id.as_deref() {
                    Some(id) => bridge.launch_agent_profile(id, &workspace_id, &prompt)
                        .map(GlobalAgentLaunchReceipt::Profile),
                    None => bridge.create_agent_terminal(&workspace_id, &agent_type, &executable)
                        .map(GlobalAgentLaunchReceipt::Installed),
                };
                match launched {
                    Ok(created) => GlobalAgentCreateReply::Launched(
                        created, bridge.list_terminals().ok(),
                    ),
                    Err(_) => GlobalAgentCreateReply::OutcomeUnknown,
                }
            }).await;
            view.update(cx, |view, cx| {
                if view.global_agent_create_request != ticket {
                    return;
                }
                view.global_agent_create_busy = false;
                match reply {
                    GlobalAgentCreateReply::NotIssued(message) => {
                        if let Some((root, journal)) = view.global_agent_create_journal.as_ref() {
                            if view.session_store.as_ref()
                                .is_some_and(|store| store.resolve_host_create(root, journal).is_ok())
                            {
                                view.global_agent_create_journal = None;
                                view.global_agent_create_expected_agent = None;
                                view.global_agent_create_status = message.into();
                            } else {
                                view.global_agent_create_status =
                                    "Preflight rejected; journal could not be cleared. Inspect recovery marker".into();
                            }
                        }
                    }
                    GlobalAgentCreateReply::Launched(created, sessions) => {
                        view.global_agent_create_pending = Some(created);
                        view.global_agent_create_status =
                            "Agent launch returned; verifying exact Host tab (no workspace switch)…".into();
                        if let Some(sessions) = sessions {
                            view.global_agent_create_inventory_verified = true;
                            view.confirm_global_agent_created(&sessions);
                        }
                        view.refresh_terminals(cx);
                    }
                    GlobalAgentCreateReply::OutcomeUnknown => {
                        view.global_agent_create_status =
                            "Host launch outcome unknown. Refresh inventory and inspect before acknowledging; never blindly retry".into();
                        view.refresh_terminals(cx);
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Host-verified list is the only authority for resolving a launch marker.
    pub(super) fn confirm_global_agent_created(
        &mut self,
        sessions: &[alera_gpui_desktop::terminal::TerminalSession],
    ) {
        let Some(created) = self.global_agent_create_pending.as_ref() else {
            return;
        };
        let Some(expected) = self.global_agent_create_expected_agent.as_deref() else {
            return;
        };
        if !created.matches(sessions, expected) {
            return;
        }
        let (Some((root, journal)), Some(store)) = (
            self.global_agent_create_journal.as_ref(),
            self.session_store.as_ref(),
        ) else {
            self.global_agent_create_status =
                "Agent verified but Native recovery journal is missing".into();
            return;
        };
        if store.resolve_host_create(root, journal).is_err() {
            self.global_agent_create_status =
                "Host Agent verified, but recovery marker could not be cleared; inspect storage"
                    .into();
            return;
        }
        self.global_agent_create_journal = None;
        self.global_agent_create_pending = None;
        self.global_agent_create_expected_agent = None;
        self.global_agent_create_ack_armed = false;
        self.global_agent_create_status =
            "Host confirmed Agent in chosen Worktree. Provider sign-in is not verified".into();
    }

    /// A launch with a lost response has no trustworthy tab ID. Users must
    /// inspect a FRESH authenticated inventory before acknowledging the marker.
    /// Acknowledging never terminates a PTY and does not imply it was created.
    fn acknowledge_global_agent_create(&mut self, cx: &mut Context<Self>) {
        if self.global_agent_create_busy || self.global_agent_create_journal.is_none() {
            return;
        }
        if !self.global_agent_create_inventory_verified || self.terminals.session_list_is_stale() {
            self.global_agent_create_status =
                "Refresh a live Host session inventory before acknowledging unknown creation"
                    .into();
            self.refresh_terminals(cx);
            cx.notify();
            return;
        }
        if !self.global_agent_create_ack_armed {
            self.global_agent_create_ack_armed = true;
            self.global_agent_create_status =
                "Inspect Host sessions first. Click Acknowledge again to clear ONLY recovery tracking, not PTYs".into();
            cx.notify();
            return;
        }
        let (Some((root, journal)), Some(store)) = (
            self.global_agent_create_journal.as_ref(),
            self.session_store.as_ref(),
        ) else {
            return;
        };
        if store.resolve_host_create(root, journal).is_err() {
            self.global_agent_create_status =
                "Recovery marker changed; cannot acknowledge automatically".into();
            cx.notify();
            return;
        }
        self.global_agent_create_journal = None;
        self.global_agent_create_pending = None;
        self.global_agent_create_expected_agent = None;
        self.global_agent_create_ack_armed = false;
        self.global_agent_create_status =
            "Tracking acknowledged after fresh Host inventory. Existing PTYs left untouched".into();
        cx.notify();
    }
}

fn history_filter_badge(
    provider: Option<&str>,
    fields: [&str; 3],
    expanded: bool,
) -> (usize, String) {
    let count = usize::from(provider.is_some())
        + fields
            .into_iter()
            .filter(|value| !value.trim().is_empty())
            .count();
    let arrow = if expanded { "▴" } else { "▾" };
    let label = if count == 0 {
        format!("Filters {arrow}")
    } else {
        format!("Filters ({count}) {arrow}")
    };
    (count, label)
}

#[cfg(test)]
mod compact_history_filter_tests {
    use super::history_filter_badge;

    #[test]
    fn empty_and_whitespace_fields_do_not_count_as_filters() {
        assert_eq!(
            history_filter_badge(None, ["", " \t", "\u{3000}"], false),
            (0, "Filters ▾".into())
        );
        assert_eq!(
            history_filter_badge(None, ["", "", ""], true),
            (0, "Filters ▴".into())
        );
    }

    #[test]
    fn collapsed_badge_retains_provider_and_field_counts() {
        for (provider, fields, count) in [
            (Some("claude"), ["", "", ""], 1),
            (None, ["project", "worktree", ""], 2),
            (None, ["project", "worktree", "account"], 3),
            (Some("codex"), ["project", "worktree", "account"], 4),
        ] {
            assert_eq!(
                history_filter_badge(provider, fields, false),
                (count, format!("Filters ({count}) ▾"))
            );
            assert_eq!(
                history_filter_badge(provider, fields, true),
                (count, format!("Filters ({count}) ▴"))
            );
        }
    }
}

fn history_panel(view: &Workbench, cx: &mut Context<Workbench>) -> gpui::AnyElement {
    let busy = view.global_agent_history_busy;
    let consented = view.global_agent_history_consent;
    let (filter_count, filter_label) = history_filter_badge(
        view.global_agent_history_provider.as_deref(),
        [
            view.global_agent_history_project_input.read(cx).query(),
            view.global_agent_history_workspace_input.read(cx).query(),
            view.global_agent_history_account_input.read(cx).query(),
        ],
        view.global_agent_history_filters_expanded,
    );
    // Keep search and consent visible while results scroll independently.
    let mut chips = div()
        .id("global-history-provider-chips")
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2();
    for (index, (choice, label)) in [
        (None, "All"),
        (Some("claude"), "Claude"),
        (Some("codex"), "Codex"),
    ]
    .into_iter()
    .enumerate()
    {
        let selected = view.global_agent_history_provider.as_deref() == choice;
        let next = choice.map(str::to_owned);
        chips = chips.child(
            native_components::choice_button(
                ("global-history-provider-chip", index), label, selected, !busy,
            )
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.global_agent_history_busy || view.global_agent_history_provider == next
                    {
                        return;
                    }
                    view.global_agent_history_provider = next.clone();
                    view.replace_global_agent_history_results(Vec::new());
                    view.global_agent_history_clear_armed = false;
                    view.global_agent_history_status =
                        "Provider changed. Search again to refresh previews.".into();
                    cx.notify();
                })),
        );
    }
    let list = div()
        .id("global-agent-history-panel")
        .when(view.global_agent_maximized, |panel| panel.flex_1().min_h_0())
        .when(!view.global_agent_maximized, |panel| panel.h(px(590.0)).flex_shrink_0())
        .px_3()
        .py_2()
        .flex()
        .flex_col()
        .gap_2()
        .border_b_1()
        .border_color(rgb(BORDER))
        .child(
            div().w_full().flex().items_center().gap_3()
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_sm().child("History"))
                .child(div().flex_1())
                .child(
                    native_components::compact_action("global-history-return-to-live", "← Agents", true)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.agent_navigation.cancel();
                            view.global_agent_history_open = false;
                            view.global_agent_history_filters_expanded = false;
                            view.clear_dashboard_popup_state();
                            cx.notify();
                        })),
                ),
        )
        .child(
            gpui_kit::component::collapsible::Collapsible::new()
                .open(view.global_agent_history_filters_expanded)
                .gap_2()
                .child(
            div().w_full().flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().child(view.global_agent_history_input.clone()))
                .child(
                    native_components::action_button("global-history-search", "Search", true, false)
                        .loading(busy)
                        .disabled(busy || !consented)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.search_global_agent_history(cx);
                        })),
                )
                .child(
                    native_components::choice_button(
                        "global-history-advanced-toggle", filter_label,
                        view.global_agent_history_filters_expanded || filter_count > 0, true,
                    ).flex_shrink_0()
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.global_agent_history_filters_expanded =
                                !view.global_agent_history_filters_expanded;
                            if !view.global_agent_history_filters_expanded {
                                window.focus(
                                    &view.global_agent_history_input.read(cx).focus_handle(cx),
                                    cx,
                                );
                            }
                            cx.notify();
                        })),
                ),
                )
                .content(
                div().id("global-history-advanced-filters")
                    .w_full().p_2().rounded_md().bg(rgb(PANEL))
                    .flex().flex_col().gap_2()
                    .child(
                        div().w_full().flex().items_center().gap_2()
                            .child(chips)
                            .child(
                                native_components::compact_action("global-history-reset-filters", "Reset Filters", !busy)
                                    .flex_shrink_0()
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        if view.global_agent_history_busy {
                                            return;
                                        }
                                        view.global_agent_history_provider = None;
                                        for input in [
                                            view.global_agent_history_project_input.clone(),
                                            view.global_agent_history_workspace_input.clone(),
                                            view.global_agent_history_account_input.clone(),
                                        ] {
                                            input.update(cx, |input, cx| input.clear(cx));
                                        }
                                        view.replace_global_agent_history_results(Vec::new());
                                        view.global_agent_history_clear_armed = false;
                                        view.global_agent_history_status =
                                            "Filters reset. Search again to refresh previews.".into();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div().w_full().flex().items_center().gap_2()
                            .child(div().flex_1().min_w_0().child(view.global_agent_history_project_input.clone()))
                            .child(div().flex_1().min_w_0().child(view.global_agent_history_workspace_input.clone()))
                            .child(div().flex_1().min_w_0().child(view.global_agent_history_account_input.clone())),
                    ),
                ),
        )
        .child(
            Checkbox::new("global-history-consent")
                .label(if consented {
                    "Local index on · private SQLite, not encrypted"
                } else {
                    "Enable local index · private SQLite, not encrypted"
                })
                .checked(consented)
                .disabled(busy)
                .on_change(cx.listener(|view, checked: &bool, _, cx| {
                    if view.global_agent_history_busy { return; }
                    view.global_agent_history_consent = *checked;
                    if !view.global_agent_history_consent {
                        view.replace_global_agent_history_results(Vec::new());
                    }
                    cx.notify();
                })),
        )
        .child(
            div().w_full().flex().items_center().gap_3()
                .child(div().text_xs().font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("{} results", view.global_agent_history_results.len())))
                .child(div().flex_1())
                .child(
                    native_components::action_button(
                        "global-history-clear",
                        if view.global_agent_history_clear_armed { "Confirm clear · originals kept" } else { "Clear cache…" },
                        false, view.global_agent_history_clear_armed,
                    ).disabled(busy)
                        .on_click(cx.listener(|view, _, _, cx| {
                            if view.global_agent_history_busy { return; }
                            if !view.global_agent_history_clear_armed {
                                view.global_agent_history_clear_armed = true;
                                view.global_agent_history_status =
                                    "Confirm cache deletion by clicking Clear again. Native Claude/Codex transcripts remain untouched.".into();
                                cx.notify();
                            } else {
                                view.global_agent_history_clear_armed = false;
                                view.clear_global_agent_history(cx);
                            }
                        })),
                ),
        )
        .when(!view.global_agent_history_status.is_empty(), |panel| {
            panel.child(
                div()
                    .max_w(px(700.0))
                    .truncate()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(view.global_agent_history_status.clone()),
            )
        });
    let revision = view.global_agent_history_results_revision;
    let results = gpui::list(
        view.global_agent_history_results_list.clone(),
        cx.processor(move |view, index: usize, _, cx| {
            if revision != view.global_agent_history_results_revision {
                return div().into_any_element();
            }
            render_history_result_card(view, revision, index, cx)
        }),
    ).flex_1().min_h_0().w_full().py_2();
    list.child(results).into_any_element()
}

fn render_history_result_card(
    view: &Workbench, revision: u64, index: usize, cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let Some(hit) = view.global_agent_history_results.get(index) else {
        return div().into_any_element();
    };
    let busy = view.global_agent_history_busy;
    let consented = view.global_agent_history_consent;
    let source_key = history_source_identity(hit);
    let target = HistoryResultTarget { revision, index, source: source_key.clone() };
    let mut card = div()
        .id(format!("global-history-preview:{revision}:{index}"))
        .w_full().min_w_0().bg(rgb(ELEVATED))
        .rounded_md()
        .px_2()
        .py_2()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(hit.title.clone()),
        )
        .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
            "{} · {} · {}",
            hit.provider, hit.account, hit.native_id
        )))
        .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
            "Project {} / Worktree {}",
            hit.project, hit.workspace
        )))
        .child(div().text_xs().child(hit.goal.clone()))
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(hit.progress.clone()),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(format!("Matched: {} · preview only", hit.match_field)),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(if hit.account.is_empty() {
                    "Preview only · source account unavailable"
                } else {
                    "Exact Resume available · Host verifies source account, UUID and Worktree"
                }),
        );
    if !hit.account.is_empty() {
        let locate_target = target.clone();
        card = card.child(
            native_components::compact_action(
                ("global-history-locate-existing", index),
                "Find existing verified Tab (read only)", !busy && consented,
            )
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.history_result_is_current(&locate_target) {
                        view.locate_global_agent_history(index, cx);
                    }
                })),
        );
        if view.global_agent_history_located.contains_key(&source_key) {
            let open_target = target.clone();
            card = card.child(
                native_components::compact_action(
                    ("global-history-open-verified", index),
                    "Open verified running Tab", !busy && consented,
                )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.history_result_is_current(&open_target) {
                            view.open_located_global_agent_history(index, cx);
                        }
                    })),
            );
        }
        let resume_target = target.clone();
        card = card.child(native_components::compact_action(
            ("global-history-resume-toggle", index), "Resume Session…", !busy && consented,
        ).on_click(cx.listener(move |view, _, window, cx| {
            view.open_history_resume_dialog(resume_target.clone(), window, cx);
        })));
    }
    // Keep the spacing outside each measured card so variable heights
    // and wrapping are accounted for by GPUI, not estimated from text.
    div().w_full().min_w_0().pb_2().child(card).into_any_element()
}


/// Overlay above the center Dashboard. This is a real, separately polled VT
/// viewer for the original PTY; it never selects a different Workspace/Tab.
/// The 32px exterior gutter is the only outside-dismiss click target.
pub(super) fn inspector_overlay(view: &Workbench, cx: &mut Context<Workbench>) -> gpui::AnyElement {
    let Some(state) = view.global_agent_inspector.as_ref() else {
        return div().hidden().into_any_element();
    };
    let target = &state.target;
    let verified =
        !view.terminals.session_list_is_stale() && target.is_live(&view.terminals.sessions);
    let session = view.terminals.sessions.iter().find(|session| {
        session.handle == target.handle
            && session.workspace_id == target.workspace_id
            && session.tab_id == target.tab_id
            && session.agent_type.as_deref() == Some(target.agent_type.as_str())
    });
    let (goal, progress, timeline) = session
        .and_then(|session| session.agent_context.as_ref())
        .map(|context| {
            (
                context.goal.clone(),
                context.progress.clone(),
                context.timeline.clone(),
            )
        })
        .unwrap_or_default();
    let mut summary = div()
        .w(px(300.0))
        .flex_shrink_0()
        .min_h_0()
        .border_l_1()
        .border_color(rgb(BORDER))
        .p_3()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child("Overall objective"),
        )
        .child(div().text_sm().child(if goal.is_empty() {
            "No verified goal reported".to_owned()
        } else {
            goal
        }))
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child("Latest progress"),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(if progress.is_empty() {
                    "No verified progress reported".to_owned()
                } else {
                    progress
                }),
        );
    if !timeline.is_empty() {
        summary = summary.child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(format!("Progress timeline ({})", timeline.len())),
        );
        let mut events = div()
            .id("global-inspector-timeline-events")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        for (index, event) in timeline.iter().take(12).enumerate() {
            events = events.child(
                div()
                    .id(("global-inspector-timeline", index))
                    .p_2()
                    .rounded_md()
                    .bg(rgb(ELEVATED))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(event.at.clone()),
                    )
                    .child(div().text_xs().child(event.text.clone())),
            );
        }
        summary = summary.child(events);
    }

    let mut screen = div()
        .id("global-agent-inspector-terminal")
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_x_scroll()
        .overflow_y_scroll()
        .p_3()
        .font_family("JetBrains Mono")
        .text_size(px(13.5))
        .bg(rgb(BG))
        .key_context("AleraGpuiTerminalRaw")
        .track_focus(&view.global_agent_inspector_focus)
        .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
            // Escape is a PTY key, never a modal close shortcut. Suppress
            // bubbling even on a temporarily stale Host identity.
            let is_escape = event.keystroke.key.eq_ignore_ascii_case("escape");
            if view.send_global_agent_inspector_key(event, cx) || is_escape {
                cx.stop_propagation();
            }
        }))
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|view, _, window, cx| {
                window.focus(
                    &view.global_agent_inspector_input.read(cx).focus_handle(cx),
                    cx,
                );
            }),
        )
        .on_mouse_up(
            gpui::MouseButton::Left,
            cx.listener(|view, _, window, cx| {
                window.focus(
                    &view.global_agent_inspector_input.read(cx).focus_handle(cx),
                    cx,
                );
            }),
        )
        .child(
            div()
                .absolute()
                .left(px(1.0))
                .top(px(1.0))
                .w(px(1.0))
                .h(px(1.0))
                .child(view.global_agent_inspector_input.clone()),
        );

    for (row_index, row) in state.screen.styled_rows().into_iter().enumerate() {
        let text =
            gpui::StyledText::new(row.text).with_highlights(row.spans.into_iter().map(|span| {
                let style = span.style;
                (
                    span.range,
                    gpui::HighlightStyle {
                        color: Some(rgb(style.fg).into()),
                        background_color: Some(rgb(style.bg).into()),
                        font_weight: style.bold.then_some(gpui::FontWeight::BOLD),
                        font_style: style.italic.then_some(gpui::FontStyle::Italic),
                        underline: style.underline.then_some(gpui::UnderlineStyle {
                            thickness: px(1.0),
                            color: Some(rgb(style.fg).into()),
                            wavy: false,
                        }),
                        ..Default::default()
                    },
                )
            }));
        screen = screen.child(
            div()
                .id(("global-agent-inspector-row", row_index))
                .whitespace_nowrap()
                .line_height(px(17.5))
                .child(text),
        );
    }

    let status = state.status.clone();
    let target_label = format!(
        "{} / {} · {}",
        target.workspace_id, target.tab_id, target.agent_type
    );
    div()
        .id("global-agent-inspector-backdrop")
        .absolute()
        .inset_0()
        .p_8()
        .bg(rgb(PANEL))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|view, _, _, cx| {
            view.close_global_agent_inspector(cx);
        }))
        .child(
            div()
                .id("global-agent-inspector-dialog")
                .w_full()
                .h_full()
                .min_h_0()
                .rounded_lg()
                .border_1()
                .border_color(rgb(BORDER))
                .bg(rgb(BG))
                .flex()
                .flex_col()
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }))
                .child(
                    div()
                        .h(px(54.0))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_3()
                        .border_b_1()
                        .border_color(rgb(BORDER))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(format!("Live Agent Terminal · {target_label}")),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(if verified { TEXT } else { MUTED }))
                                .child(if verified {
                                    "Verified Host session"
                                } else {
                                    "Stale · read-only"
                                }),
                        )
                        .child(
                            native_components::compact_action("global-agent-inspector-close", "× Close", true)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.close_global_agent_inspector(cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(screen)
                        .child(summary),
                )
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .border_t_1()
                        .border_color(rgb(BORDER))
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(status),
                ),
        )
        .into_any_element()
}

/// Cache only the content that determines a card's height. Updates to
/// timestamps, pin state and unread indicators do not invalidate measurements.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DashboardCardLayout {
    goal: String,
    progress: String,
    has_timeline: bool,
    expanded_timeline: Option<Vec<(String, String, String)>>,
}

impl DashboardCardLayout {
    fn from_session(session: &TerminalSession, expanded: bool) -> Self {
        let context = session.agent_context.as_ref();
        let goal = context.map(|c| c.goal.trim()).filter(|s| !s.is_empty())
            .unwrap_or("No overall goal reported");
        let progress = context.map(|c| c.progress.trim()).filter(|s| !s.is_empty())
            .unwrap_or("No progress report");
        let timeline = context.map(|c| c.timeline.as_slice()).unwrap_or_default();
        Self {
            goal: dashboard_card_preview(goal, 360, 6),
            progress: dashboard_card_preview(progress, 520, 8),
            has_timeline: !timeline.is_empty(),
            expanded_timeline: (expanded && !timeline.is_empty()).then(|| {
                timeline.iter().take(16).map(|event| (
                    event.kind.clone(), event.at.clone(), event.text.clone()
                )).collect()
            }),
        }
    }
}

pub(super) struct DashboardLaneBoard {
    lanes: [MeasuredLane<GlobalAgentPromptTarget, DashboardCardLayout>; 6],
    filters: Option<(String, bool, bool)>,
}

impl DashboardLaneBoard {
    pub(super) fn new() -> Self {
        Self { lanes: std::array::from_fn(|_| MeasuredLane::new()), filters: None }
    }

    fn reconcile(&mut self, sessions: &[&TerminalSession], filters: (String, bool, bool),
        expanded: Option<&GlobalAgentPromptTarget>) {
        let reset = self.filters.as_ref() != Some(&filters);
        self.filters = Some(filters);
        let mut rows: [_; 6] = std::array::from_fn(|_| Vec::new());
        for &session in sessions {
            let rank = alera_gpui_desktop::agent_status_visual::dashboard_status_group(
                session.agent_state, session.interrupted,
            ).0;
            let key = GlobalAgentPromptTarget::from_session(session);
            let layout = DashboardCardLayout::from_session(session, expanded == Some(&key));
            rows[usize::from(rank)].push(LaneRow { key, layout });
        }
        for (lane, next) in self.lanes.iter_mut().zip(rows) {
            lane.reconcile(next, reset);
        }
    }
}

pub(super) fn panel(view: &Workbench, cx: &mut Context<Workbench>) -> gpui::AnyElement {
    if view.global_agent_history_open {
        return history_panel(view, cx);
    }
    let fresh = !view.terminals.session_list_is_stale();
    let search = view
        .global_agent_search_input
        .read(cx)
        .query()
        .trim()
        .to_lowercase();
    let needs_review_count = view
        .terminals
        .sessions
        .iter()
        .filter(|session| {
            alera_gpui_desktop::agent_status_visual::AgentVisualState::needs_host_review(
                session, fresh,
            )
        })
        .count();
    let mut sessions = view
        .terminals
        .sessions
        .iter()
        .filter(|session| {
            session.running
                && session.agent_type.is_some()
                && (!view.global_agent_needs_review_only
                    || alera_gpui_desktop::agent_status_visual::AgentVisualState::needs_host_review(
                        session, fresh,
                    ))
                && (view.global_agent_needs_review_only
                    || view.global_agent_show_hidden
                    || !view.global_agent_hidden.contains(&(
                        session.handle.clone(),
                        session.workspace_id.clone(),
                        session.tab_id.clone(),
                    )))
        })
        .filter(|session| {
            if search.is_empty() {
                return true;
            }
            let catalog = view.runtime_catalog.as_ref();
            let workspace = catalog.and_then(|catalog| {
                catalog
                    .workspaces
                    .iter()
                    .find(|workspace| workspace.id == session.workspace_id)
            });
            let project = workspace.and_then(|workspace| {
                catalog.and_then(|catalog| {
                    catalog
                        .projects
                        .iter()
                        .find(|project| project.id == workspace.project_id)
                })
            });
            let context = session.agent_context.as_ref();
            let text = format!(
                "{} {} {} {} {}",
                project.map(|p| p.name.as_str()).unwrap_or(""),
                workspace.map(|w| w.name.as_str()).unwrap_or(""),
                session.agent_type.as_deref().unwrap_or(""),
                context.map(|c| c.goal.as_str()).unwrap_or(""),
                context.map(|c| c.progress.as_str()).unwrap_or("")
            )
            .to_lowercase();
            search.split_whitespace().all(|term| text.contains(term))
        })
        .take(128)
        .collect::<Vec<_>>();
    // Match Flutter Kanban ordering: status columns, then persisted Host Tab
    // pins at the top of their own column, then most recently updated Agents.
    sort_dashboard_sessions(&mut sessions, &view.host_pin_snapshots);
    sort_dashboard_done_peers(&mut sessions, &view.agent_completion_acknowledgements);

    let mut create_form = div().h(px(0.0)).into_any_element();
    if view.global_agent_create_open {
        let mut form = div()
            .id("global-agent-create-form")
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                native_components::compact_action(
                    "global-agent-refresh-launch-choices",
                    "Refresh choices",
                    !view.global_agent_create_busy
                        && !view.mcp_host_workspaces_loading
                        && !view.installed_agent_clis_loading
                        && !view.agent_profiles_loading,
                ).child(icon(UiIcon::Refresh, 12.0, MUTED))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.global_agent_create_picker = None;
                        view.refresh_mcp_host_workspaces(cx);
                        view.refresh_installed_agent_clis(cx);
                        view.refresh_agent_profiles(cx);
                    })),
            );
        // The RuntimeStore owns Project membership. Only catalog workspaces
        // also registered in the live Host are offered for launch.
        let catalog = view.runtime_catalog.as_ref();
        let registered = |id: &str| view.mcp_host_workspaces.iter().any(|w| w.id == id);
        let projects: Vec<(String, String)> = catalog
            .map(|catalog| {
                catalog
                    .projects
                    .iter()
                    .filter(|project| {
                        catalog.workspaces.iter().any(|workspace| {
                            !workspace.is_archived
                                && workspace.project_id == project.id
                                && registered(&workspace.id)
                        })
                    })
                    .map(|project| (project.id.clone(), project.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let workspaces: Vec<(String, String)> = catalog
            .into_iter()
            .flat_map(|catalog| catalog.workspaces.iter())
            .filter(|workspace| {
                !workspace.is_archived
                    && registered(&workspace.id)
                    && view.global_agent_create_project.as_deref()
                        == Some(workspace.project_id.as_str())
            })
            .map(|workspace| (workspace.id.clone(), workspace.name.clone()))
            .collect();
        let agents = dashboard_installed_choices(&view.installed_agent_clis);
        let mut profiles = vec![(String::new(), "Default (same as New Tab)".to_owned())];
        profiles.extend(
            view.agent_profiles
                .iter()
                .filter(|profile| {
                    view.global_agent_create_agent
                        .as_deref()
                        .is_some_and(|agent| {
                            alera_core::agent_descriptor::canonical_agent_id(&profile.agent_type)
                                == Some(agent)
                        })
                })
                .map(|profile| (profile.id.clone(), profile.name.clone())),
        );
        let locked = view.global_agent_create_busy || view.global_agent_create_journal.is_some();
        let stage_count = if profiles.len() > 1 || view.global_agent_create_profile.is_some() {
            4
        } else {
            3
        };
        let selected = [
            view.global_agent_create_project.as_deref(),
            view.global_agent_create_workspace.as_deref(),
            view.global_agent_create_agent.as_deref(),
            Some(view.global_agent_create_profile.as_deref().unwrap_or("")),
        ];
        let choices = [&projects, &workspaces, &agents, &profiles];
        let labels = ["Project", "Workspace", "Agent", "Profile (optional)"];
        let mut selectors = div().w_full().flex().flex_wrap().gap_2();
        for stage in 0..stage_count {
            let current = choices[stage]
                .iter()
                .find(|(id, _)| Some(id.as_str()) == selected[stage]);
            let enabled = !locked
                && (stage != 2 || !view.installed_agent_clis_loading)
                && (stage != 3 || !view.agent_profiles_loading)
                && (stage == 0
                    || choices[stage - 1]
                        .iter()
                        .any(|(id, _)| Some(id.as_str()) == selected[stage - 1]));
            let open = enabled && view.global_agent_create_picker == Some(stage as u8);
            let trigger = native_components::select_trigger(
                ("global-create-select", stage),
                format!(
                    "{}: {}",
                    labels[stage],
                    current.map(|(_, name)| name.as_str()).unwrap_or("Select")
                ),
                open,
            ).disabled(!enabled);
            if !enabled {
                selectors = selectors.child(trigger);
                continue;
            }
            let stage = stage as u8;
            let mut picker = gpui_kit::component::popover::Popover::new(("global-create-picker", stage as usize))
                .trigger(trigger)
                .open(open)
                .w(px(320.0))
                .on_open_change(cx.listener(move |view, next: &bool, window, cx| {
                    if *next {
                        if view.global_agent_create_busy
                            || view.global_agent_create_journal.is_some()
                            || !view.global_agent_create_open
                            || !view.global_agent_maximized
                            || view.global_agent_history_open
                        {
                            return;
                        }
                        view.global_agent_create_picker = Some(stage);
                        view.global_agent_create_filter_input
                            .update(cx, |input, cx| input.clear(cx));
                        cx.defer_in(window, move |view, window, cx| {
                            if view.global_agent_create_picker == Some(stage)
                                && view.global_agent_create_open
                                && view.global_agent_maximized
                                && !view.global_agent_history_open
                                && !view.global_agent_create_busy
                                && view.global_agent_create_journal.is_none()
                            {
                                window.focus(&view.global_agent_create_filter_input.read(cx).focus_handle(cx), cx);
                            }
                        });
                    } else if view.global_agent_create_picker == Some(stage) {
                        view.global_agent_create_picker = None;
                    }
                    cx.notify();
                }));
            if open {
                let query = view.global_agent_create_filter_input.read(cx)
                    .query().trim().to_lowercase();
                let mut options = div()
                    .id(("global-create-options", stage as usize))
                    .max_h(px(220.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1();
                let mut count = 0;
                for (index, (id, name)) in choices[stage as usize].iter().enumerate() {
                    if !query.split_whitespace().all(|term| name.to_lowercase().contains(term)) {
                        continue;
                    }
                    count += 1;
                    let id = id.clone();
                    let current = selected[stage as usize] == Some(id.as_str());
                    options = options.child(
                        gpui_kit::component::list::ListItem::new(("global-create-option", index))
                        .w_full().min_w_0().text_sm()
                        .selected(current)
                        .accessibility_label(name.clone())
                        .child(div().min_w_0().truncate().child(name.clone()))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            // Guard against a queued click from a dismissed or
                            // replaced picker as well as a concurrent launch.
                            if view.global_agent_create_picker != Some(stage)
                                || view.global_agent_create_busy
                                || view.global_agent_create_journal.is_some()
                                || !view.global_agent_create_open
                                || !view.global_agent_maximized
                                || view.global_agent_history_open
                            {
                                return;
                            }
                            match stage {
                                0 => {
                                    view.global_agent_create_project = Some(id.clone());
                                    view.global_agent_create_workspace = None;
                                    view.global_agent_create_agent = None;
                                    view.global_agent_create_profile = None;
                                }
                                1 => {
                                    view.global_agent_create_workspace = None;
                                    view.global_agent_create_agent = None;
                                    view.global_agent_create_profile = None;
                                    view.select_global_agent_create_workspace(&id, cx);
                                }
                                2 => {
                                    view.global_agent_create_agent = Some(id.clone());
                                    view.global_agent_create_profile = None;
                                }
                                _ => {
                                    view.global_agent_create_profile =
                                        (!id.is_empty()).then(|| id.clone())
                                }
                            }
                            view.global_agent_create_prompt_input
                                .update(cx, |input, cx| input.clear(cx));
                            view.global_agent_create_picker = None;
                            cx.notify();
                        })),
                    );
                }
                if count == 0 {
                    options = options.child(
                        div().text_xs().text_color(rgb(MUTED)).child("No matching choices"),
                    );
                }
                picker = picker.child(
                    div().flex().flex_col().gap_2()
                        .child(view.global_agent_create_filter_input.clone())
                        .child(options),
                );
            }
            selectors = selectors.child(picker);
        }
        form = form.child(selectors);
        if view.installed_agent_clis_loading || agents.is_empty() {
            form = form.child(div().text_xs().text_color(rgb(MUTED)).child(
                if view.installed_agent_clis_loading {
                    "Detecting installed Agents…"
                } else {
                    "No installed Agents detected. Check Settings or refresh choices."
                },
            ));
        }
        if view.global_agent_create_profile.is_some() {
            form = form
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child("Initial task (Profile's Host credentials and settings apply)"),
                )
                .child(view.global_agent_create_prompt_input.clone());
        }
        form = form
            .child(
                native_components::action_button(
                    "global-agent-create-submit", "Launch in selected Worktree", true, false,
                )
                    .loading(view.global_agent_create_busy)
                    .disabled(locked || view.agent_launch_busy
                        || view.terminal_create_flow.is_active()
                        || view.mcp_host_workspaces_loading
                        || view.installed_agent_clis_loading
                        || (view.global_agent_create_profile.is_some() && view.agent_profiles_loading)
                        || !dashboard_create_choices_ready(&choices, &selected))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.launch_global_agent(cx);
                    })),
            )
            .child(
                div()
                    .id("global-agent-create-status")
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(view.global_agent_create_status.clone()),
            );
        if view.global_agent_create_journal.is_some() {
            form = form
                .child(
                    native_components::compact_action(
                        "global-agent-create-recheck",
                        "Recheck existing Host sessions (no duplicate launch)",
                        !view.terminal_list_loading && !view.global_agent_create_busy,
                    ).loading(view.terminal_list_loading)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.global_agent_create_ack_armed = false;
                            view.refresh_terminals(cx);
                        })),
                )
                .child(
                    native_components::action_button(
                        "global-agent-create-acknowledge",
                        if view.global_agent_create_ack_armed {
                            "Confirm acknowledge (does NOT stop PTY)"
                        } else {
                            "Acknowledge uncertain launch after inspection"
                        },
                        false, view.global_agent_create_ack_armed,
                    ).disabled(view.global_agent_create_busy)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.acknowledge_global_agent_create(cx);
                        })),
                );
        }
        form = form.child(
            native_components::compact_action(
                "global-agent-create-close", "Hide creator (keeps pending Host operation)", true,
            )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.global_agent_create_picker = None;
                    view.global_agent_create_ack_armed = false;
                    view.global_agent_create_open = false;
                    cx.notify();
                })),
        );
        create_form = form.into_any_element();
    }

    let list = div()
        .id("global-live-agent-sessions")
        .when(view.global_agent_maximized, |list| list.flex_1().min_h_0())
        .when(!view.global_agent_maximized, |list| {
            list.h(px(if view.global_agent_create_open {
                580.0
            } else {
                340.0
            }))
            .flex_shrink_0()
        })
        .when(!view.global_agent_maximized, |panel| {
            panel.overflow_y_scroll()
        })
        .px_3()
        .py_2()
        .flex()
        .flex_col()
        .gap_2()
        .border_b_1()
        .border_color(rgb(BORDER))
        // One compact tool row; column headers own the status/counts.
        .child(
            div()
                .id("global-agent-toolbar")
                .w_full()
                .min_h(px(36.0))
                .flex()
                .items_center()
                .gap_3()
                .border_b_1()
                .border_color(rgb(BORDER))
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(format!("Agents · {}", sessions.len())),
                )
                .child(
                    div()
                        .w(px(180.0))
                        .min_w_0()
                        .child(view.global_agent_search_input.clone()),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("global-agent-toolbar-actions")
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_x_scroll()
                        .child(
                            icon_button("global-agent-refresh", UiIcon::Refresh, "Refresh Agents", false)
                                .disabled(view.terminal_list_loading)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.refresh_terminals(cx);
                                    view.refresh_host_tab_pins(cx);
                                })),
                        )
                        .child(
                            native_components::choice_button(
                                "global-agent-needs-review-toggle",
                                if view.global_agent_needs_review_only { "All".to_owned() } else { format!("Needs you · {needs_review_count}") },
                                view.global_agent_needs_review_only, true,
                            )
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.global_agent_needs_review_only =
                                        !view.global_agent_needs_review_only;
                                    view.global_agent_collapsed_groups.clear();
                                    view.close_original_conversation();
                                    view.global_agent_control_armed = None;
                                    view.global_agent_target = None;
                                    cx.notify();
                                })),
                        )
                        .when(!view.global_agent_hidden.is_empty(), |actions| {
                            actions.child(
                                native_components::choice_button(
                                    "global-agent-show-hidden",
                                    if view.global_agent_show_hidden { "Visible".to_owned() } else { format!("Hidden · {}", view.global_agent_hidden.len()) },
                                    view.global_agent_show_hidden, true,
                                )
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.global_agent_show_hidden =
                                            !view.global_agent_show_hidden;
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(
                            native_components::compact_action("global-agent-open-history", "History", true)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.clear_dashboard_popup_state();
                                    view.global_agent_history_open = true;
                                    view.global_agent_history_filters_expanded = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            native_components::action_button("global-agent-launch-current-workspace", "+ Agent", true, false)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.open_global_agent_create(cx);
                                })),
                        ),
                ),
        )
        .when(view.global_agent_pin_feedback.is_some(), |panel| {
            panel.child(
                div()
                    .id("global-agent-pin-feedback")
                    .max_w(px(560.0))
                    .truncate()
                    .text_xs()
                    .text_color(rgb(if view.global_agent_pin_pending.is_some() {
                        MUTED
                    } else {
                        TEXT
                    }))
                    .child(view.global_agent_pin_feedback.clone().unwrap_or_default()),
            )
        })
        .child(create_form)
        .when(!view.global_agent_control_status.is_empty(), |panel| {
            panel.child(
                div()
                    .max_w(px(560.0))
                    .truncate()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(view.global_agent_control_status.clone()),
            )
        });

    if !fresh {
        return list
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("Host inventory is stale. Refresh before focusing an Agent."),
            )
            .into_any_element();
    }

    // Keep each status lane stable, even when it has no cards. Logical rows
    // are lightweight identities/layout data; build only the measured viewport.
    let mut lanes = view.global_agent_dashboard_lanes.borrow_mut();
    lanes.reconcile(&sessions,
        (search, view.global_agent_show_hidden, view.global_agent_needs_review_only),
        view.global_agent_expanded_timeline.as_ref());
    let sections = alera_gpui_desktop::agent_status_visual::DASHBOARD_STATUS_GROUPS
        .iter().map(|&(rank, label)| {
            let lane = &lanes.lanes[usize::from(rank)];
            (rank, label, lane.rows.clone(), lane.list.clone())
        }).collect::<Vec<_>>();
    drop(lanes);
    // Every status has its own fixed-width scroll lane. Collapse hides cards
    // only; it does not move other statuses.
    let mut board = div()
        .id("global-agent-kanban-board")
        .w_full()
        .flex_1()
        .min_h_0()
        .overflow_x_scroll()
        .flex()
        .gap_3();
    for (rank, label, rows, state) in sections {
        let count = rows.len();
        let collapsed = view.global_agent_collapsed_groups.contains(&rank);
        let header = native_components::compact_action(
            ("global-agent-state-section", rank as usize),
            format!("{label} · {count}"), true,
        )
            .w_full()
            .child(icon(if collapsed { UiIcon::ChevronRight } else { UiIcon::ChevronDown }, 13.0, MUTED))
            .on_click(cx.listener(move |view, _, _, cx| {
                if !view.global_agent_collapsed_groups.insert(rank) {
                    view.global_agent_collapsed_groups.remove(&rank);
                }
                view.global_agent_target = None;
                view.global_agent_control_armed = None;
                view.close_original_conversation();
                cx.notify();
            }));
        let mut column = div()
            .id(("global-agent-kanban-column", rank as usize))
            .w(px(342.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .min_h_0()
            .rounded_lg()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PANEL))
            .child(header);
        if !collapsed && count != 0 {
            column = column.child(
                div()
                    .id(("global-agent-status-cards", rank as usize))
                    .flex_1().min_h_0().w_full().p_2().flex().flex_col()
                    .child(gpui::list(state,
                        cx.processor(move |view, index: usize, _, cx| {
                            let current = {
                                let lanes = view.global_agent_dashboard_lanes.borrow();
                                std::rc::Rc::ptr_eq(&lanes.lanes[usize::from(rank)].rows, &rows)
                            };
                            if !current || view.global_agent_history_open
                                || view.global_agent_collapsed_groups.contains(&rank)
                                || view.terminals.session_list_is_stale()
                            {
                                return div().into_any_element();
                            }
                            let Some(row) = rows.get(index) else {
                                return div().into_any_element();
                            };
                            let Some(session) = view.terminals.sessions.iter().find(|session| {
                                row.key.matches_session(session)
                                    && alera_gpui_desktop::agent_status_visual::dashboard_status_group(
                                        session.agent_state, session.interrupted,
                                    ).0 == rank
                            }) else {
                                return div().into_any_element();
                            };
                            render_dashboard_agent_card(view, session, &row.key, &row.layout, cx)
                        })
                    ).flex_1().min_h_0().w_full()),
            );
        }
        board = board.child(column);
    }
    list.child(board).into_any_element()
}

fn render_dashboard_agent_card(
    view: &Workbench,
    session: &TerminalSession,
    layout_key: &GlobalAgentPromptTarget,
    layout: &DashboardCardLayout,
    cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let agent = session.agent_type.clone().unwrap_or_default();

    let session_id = session.handle.clone();
    let workspace_id = session.workspace_id.clone();
    let tab_id = session.tab_id.clone();
    // Use the shared RuntimeStore catalog, never raw Host UUIDs as the
    // primary card title. This matches Flutter's Project / Worktree labels.
    let (project_label, workspace_label) = view
        .runtime_catalog
        .as_ref()
        .and_then(|catalog| {
            catalog
                .workspaces
                .iter()
                .find(|workspace| workspace.id == workspace_id)
                .map(|workspace| {
                    let project = catalog
                        .projects
                        .iter()
                        .find(|project| project.id == workspace.project_id)
                        .map(|project| project.name.clone())
                        .unwrap_or_else(|| workspace.name.clone());
                    (project, workspace.name.clone())
                })
        })
        .unwrap_or_else(|| {
            let short_id: String = workspace_id.chars().take(8).collect();
            (agent.clone(), format!("Worktree {short_id}"))
        });
    let done_generation = dashboard_completion(session).map(str::to_owned);
    let done_unread = dashboard_done_unread(session, &view.agent_completion_acknowledgements);
    let agent_type = agent.clone();
    let inspect_target = GlobalAgentPromptTarget {
        handle: session_id.clone(),
        workspace_id: workspace_id.clone(),
        tab_id: tab_id.clone(),
        agent_type: agent_type.clone(),
    };
    let is_pinned = dashboard_session_is_pinned(session, &view.host_pin_snapshots);
    let pin_pending =
        view.global_agent_pin_pending
            .as_ref()
            .is_some_and(|(handle, owner, tab)| {
                handle == &session_id && owner == &workspace_id && tab == &tab_id
            });
    let pin_target = GlobalAgentPromptTarget {
        handle: session_id.clone(),
        workspace_id: workspace_id.clone(),
        tab_id: tab_id.clone(),
        agent_type: agent.clone(),
    };
    let more_target = inspect_target.clone();
    let timeline_identity = GlobalAgentPromptTarget::from_session(session);
    let timeline_expanded =
        view.global_agent_expanded_timeline.as_ref() == Some(&timeline_identity);
    let timeline_events = session
        .agent_context
        .as_ref()
        .map(|context| context.timeline.as_slice())
        .unwrap_or_default();
    let mut timeline_panel = gpui_kit::component::collapsible::Collapsible::new()
        .open(timeline_expanded)
        .gap_1();
    if !timeline_events.is_empty() {
        timeline_panel = timeline_panel.child(
            native_components::compact_action(
                "global-agent-timeline-toggle",
                format!("Timeline ({})", timeline_events.len()),
                true,
            )
                .child(icon(if timeline_expanded { UiIcon::ChevronUp } else { UiIcon::ChevronDown }, 12.0, MUTED))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.terminals.session_list_is_stale() || !timeline_identity.is_live(&view.terminals.sessions) {
                        return;
                    }
                    if view.global_agent_expanded_timeline.as_ref() == Some(&timeline_identity) {
                        view.global_agent_expanded_timeline = None;
                    } else {
                        view.global_agent_expanded_timeline = Some(timeline_identity.clone());
                    }
                    cx.notify();
                })),
        );
        if timeline_expanded {
            timeline_panel = timeline_panel.content(
                div().flex().flex_col().gap_1().children(
                    timeline_events.iter().take(16).enumerate().map(|(event_index, event)| {
                        let label = match event.kind.as_str() {
                            "goal" => "Goal",
                            "instruction" => "Follow-up",
                            "report" => "Agent report",
                            _ => "Update",
                        };
                        div()
                            .id(("global-agent-timeline-item", event_index))
                            .rounded_md().bg(rgb(PANEL)).px_2().py_2()
                            .flex().flex_col().gap_1()
                            .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{label} · {}", event.at)))
                            .child(div().min_w_0().text_xs().child(event.text.clone()))
                    }),
                ),
            );
        }
    }

    div()
        .id(layout_key.dashboard_card_id())
        .w_full().min_w_0().pb_2()
        .child(div()
            .id("global-agent-session-row")
            .w_full()
            .min_w_0()
            .rounded_md()
            .border_1()
            .border_color(rgb(if done_unread { 0x36936A } else { BORDER }))
            .bg(rgb(if done_unread { 0x20382D } else { ELEVATED }))
            .px_3()
            .py_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_sm()
                            .truncate()
                            .child(project_label),
                    )
                    .child(
                        icon_button("global-agent-pin-card",
                            if is_pinned { UiIcon::PinOff } else { UiIcon::Pin },
                            if is_pinned { "Unpin Agent" } else { "Pin Agent" },
                            is_pinned,
                        ).disabled(pin_pending).loading(pin_pending)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.toggle_dashboard_agent_pin(pin_target.clone(), cx);
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .truncate()
                    .child(format!(
                        "{} · {}{}",
                        workspace_label,
                        agent,
                        if done_unread {
                            " · ● Unread"
                        } else if done_generation.is_some() {
                            " · Read"
                        } else {
                            ""
                        }
                    )),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .child(layout.goal.clone()),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(layout.progress.clone()),
            )
            .when(!timeline_events.is_empty(), |card| {
                card.child(timeline_panel)
            })

            // Mount secondary actions only on demand; the default
            // footer stays a single row and reserves no hidden space.
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        native_components::compact_action("global-agent-inspect", "Inspect", true)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.open_global_agent_inspector(
                                    inspect_target.clone(),
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        native_components::compact_action("global-agent-open", "Open Agent", true)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                // Read fresh Host state again; never navigate from a stale
                                // copied row or a recycled handle.
                                if view.terminals.session_list_is_stale() {
                                    view.terminals.status =
                                        "Host Agent inventory is stale; refresh before opening"
                                            .into();
                                    cx.notify();
                                    return;
                                }
                                let current =
                                    view.terminals.sessions.iter().find(|candidate| {
                                        candidate.running
                                            && candidate.handle == session_id
                                            && candidate.workspace_id == workspace_id
                                            && candidate.tab_id == tab_id
                                            && candidate.agent_type.as_deref()
                                                == Some(agent_type.as_str())
                                    });
                                if current.is_some() {
                                    view.agent_navigation.begin(
                                        AgentNavigationTarget {
                                            session_id: session_id.clone(),
                                            workspace_id: workspace_id.clone(),
                                            tab_id: tab_id.clone(),
                                            agent_type: agent_type.clone(),
                                        },
                                        AgentNavigationSource::Dashboard,
                                    );
                                    // Keep the Dashboard visible until the Host's
                                    // exact Tab selection is confirmed by navigation.
                                    cx.notify();
                                } else {
                                    view.terminals.status =
                                        "Global Agent selection no longer matches the Host"
                                            .into();
                                    cx.notify();
                                }
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        native_components::compact_action("global-agent-more", "⋯ More", true)
                            .dropdown_menu(Workbench::dashboard_more_menu(cx.entity().downgrade(), more_target)),
                    ),
            )
        )
        .into_any_element()
}
