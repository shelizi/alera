//! Global, read-only projection of Host-confirmed Agent sessions.
//!
//! This view is intentionally not tied to the currently selected workspace.
//! It neither starts a Host nor attaches to idle Terminal output. Navigation
//! reuses the existing verified Agent notice / draft-safe workspace switch.
use super::*;
use crate::dashboard_lane_ui::{LaneRow, MeasuredLane};
use gpui_kit::component::checkbox::Checkbox;
use std::borrow::Borrow;

pub(crate) mod activity_feed;
mod dashboard_view;
mod history_view;
mod inspector_view;
mod original_conversation;

pub(super) use activity_feed::AgentActivityUi;
pub(super) use dashboard_view::panel;
pub(super) use inspector_view::inspector_overlay;
use original_conversation::{parse_original_conversation_page, prepend_original_conversation};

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
            && hits
                .get(self.index)
                .is_some_and(|hit| history_source_identity(hit) == self.source)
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
        session.shown_state(),
        session.shown_interrupted(),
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
                session.shown_state(),
                session.shown_interrupted(),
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
        let target = HistoryResultTarget {
            revision: 41,
            index: 1,
            source: history_source_identity(&first),
        };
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
            shell_family: None,
            awaits_confirmation: false,
            display_agent_type: None,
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
        let profiles = vec![
            (String::new(), "Default".into()),
            ("profile".into(), "Profile".into()),
        ];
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
            shell_family: None,
            awaits_confirmation: false,
            display_agent_type: None,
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
        let filters = (String::new(), false, false, Vec::new());
        board.reconcile(
            UiLocale::English,
            &sessions.iter().collect::<Vec<_>>(),
            filters.clone(),
            None,
        );
        let lane = &board.lanes[5];
        assert_eq!(lane.rows.len(), 3);
        let original = lane.rows.clone();
        lane.list.scroll_to(gpui::ListOffset {
            item_ix: 1,
            offset_in_item: px(9.),
        });
        // Same displayed content does not invalidate heights or copy sessions.
        sessions[0].agent_updated_at = Some("2026-11-23T06:01:00Z".into());
        board.reconcile(
            UiLocale::English,
            &sessions.iter().collect::<Vec<_>>(),
            filters.clone(),
            None,
        );
        assert!(std::rc::Rc::ptr_eq(&board.lanes[5].rows, &original));
        // Move preceding Agent to another status; exact anchor remains b.
        sessions[0].agent_state = Some(alera_gpui_desktop::terminal::AgentActivityState::Working);
        board.reconcile(
            UiLocale::English,
            &sessions.iter().collect::<Vec<_>>(),
            filters.clone(),
            None,
        );
        assert_eq!(board.lanes[2].rows[0].key.handle, "a");
        let lane = &board.lanes[5];
        assert_eq!(
            lane.rows[lane.list.logical_scroll_top().item_ix].key.handle,
            "b"
        );
        assert_eq!(lane.list.logical_scroll_top().offset_in_item, px(9.));
        // A recycled handle with another provider must not inherit the row key.
        let old_b = lane.rows[0].key.clone();
        sessions[1].agent_type = Some("codex".into());
        assert!(!old_b.matches_session(&sessions[1]));
        board.reconcile(
            UiLocale::English,
            &sessions.iter().collect::<Vec<_>>(),
            filters.clone(),
            None,
        );
        assert_ne!(board.lanes[5].rows[0].key, old_b);
        assert_eq!(
            board.lanes[5].list.logical_scroll_top().offset_in_item,
            px(0.)
        );
        // Filter changes reset position, even when the row set is unchanged.
        board.lanes[5].list.scroll_to(gpui::ListOffset {
            item_ix: 1,
            offset_in_item: px(3.),
        });
        board.reconcile(
            UiLocale::English,
            &sessions.iter().collect::<Vec<_>>(),
            ("query".into(), false, false, Vec::new()),
            None,
        );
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
            a.shown_state(),
            a.shown_interrupted(),
        )
        .0;
        let b_group = alera_gpui_desktop::agent_status_visual::dashboard_status_group(
            b.shown_state(),
            b.shown_interrupted(),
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
                    let registered = bridge.current_registered_workspaces()?;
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
                            let count = hits.len();
                            view.global_agent_history_status = if truncated {
                                format!("{count} preview-only matches · scan capped, may be incomplete")
                            } else {
                                format!("{count} preview-only matches")
                            };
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
        self.global_agent_history_results_revision =
            self.global_agent_history_results_revision.wrapping_add(1);
        self.global_agent_history_results_list.reset(hits.len());
        self.global_agent_history_results = hits;
        self.global_agent_history_located.clear();
        self.global_agent_history_resume_expanded = None;
        self.global_agent_history_resume_armed = None;
    }

    fn history_result_is_current(&self, target: &HistoryResultTarget) -> bool {
        self.global_agent_history_open
            && self.global_agent_history_consent
            && target.matches(
                self.global_agent_history_results_revision,
                &self.global_agent_history_results,
            )
    }

    /// A located badge adds/removes an action button, changing the card height.
    /// Re-measure all matching source cards, including off-screen duplicates.
    fn remeasure_history_source(&self, source: &str) {
        for (index, hit) in self.global_agent_history_results.iter().enumerate() {
            if history_source_identity(hit) == source {
                self.global_agent_history_results_list
                    .remeasure_items(index..index + 1);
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
        &mut self,
        target: HistoryResultTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        if !self.history_result_is_current(&target)
            || self.global_agent_history_busy
            || window.has_active_dialog(cx)
            || self.global_agent_history_results[target.index]
                .account
                .is_empty()
        {
            return;
        }
        self.global_agent_history_resume_dialog_ticket = self
            .global_agent_history_resume_dialog_ticket
            .wrapping_add(1);
        let ticket = self.global_agent_history_resume_dialog_ticket;
        self.global_agent_history_resume_expanded = Some(target.source.clone());
        self.global_agent_history_resume_armed = None;
        let owner = cx.entity().downgrade();
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let content = owner
                .upgrade()
                .map(|entity| {
                    entity.update(cx, |view, cx| {
                        if first_focus.replace(false)
                            && view.history_resume_dialog_is_current(&target, ticket)
                        {
                            window.focus(
                                &view
                                    .global_agent_history_resume_profile_input
                                    .read(cx)
                                    .focus_handle(cx),
                                cx,
                            );
                        }
                        view.render_history_resume_dialog(&target, ticket, cx)
                    })
                })
                .unwrap_or_else(|| div().into_any_element());
            let cancel_owner = owner.clone();
            let close_owner = owner.clone();
            dialog
                .title(tr(locale, "Resume exact Session"))
                .w(px(520.0))
                .centered()
                .close_button(true)
                .overlay_closable(true)
                // Enter never submits a mutation. Escape/cancel must not steal
                // an in-progress IME candidate from the Profile input.
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, window, cx| {
                    cancel_owner
                        .update(cx, |view, cx| {
                            if view.global_agent_history_resume_dialog_ticket == ticket
                                && view.global_agent_history_resume_expanded.is_some()
                                && !view
                                    .global_agent_history_resume_profile_input
                                    .clone()
                                    .update(cx, |input, cx| input.form_action_ready(window, cx))
                            {
                                return false;
                            }
                            view.dismiss_history_resume_dialog(ticket, cx);
                            true
                        })
                        .unwrap_or(true)
                })
                .on_close(move |_, _, cx| {
                    let _ = close_owner.update(cx, |view, cx| {
                        view.dismiss_history_resume_dialog(ticket, cx)
                    });
                })
                .child(content)
        });
        cx.notify();
    }

    fn render_history_resume_dialog(
        &self,
        target: &HistoryResultTarget,
        ticket: u64,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let current = self.history_resume_dialog_is_current(target, ticket);
        let mut content = div().flex().flex_col().gap_2().min_w_0();
        if current {
            let hit = &self.global_agent_history_results[target.index];
            let profile = self
                .global_agent_history_resume_profile_input
                .read(cx)
                .query()
                .trim()
                .to_owned();
            let armed = self.global_agent_history_resume_armed.as_deref()
                == Some(history_resume_identity(hit, &profile).as_str());
            let resume_target = target.clone();
            content = content
                .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(hit.title.clone()))
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                    "{} · {} · {}", hit.provider, hit.account, hit.native_id
                )))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!(
                    "Project {} / Worktree {}", hit.project, hit.workspace
                ))))
                .child(div().text_xs().text_color(rgb(MUTED)).child(
                    tr(locale, "Official CLI Profile ID from Settings · verify account/Worktree · confirm twice to resume"),
                ))
                .child(self.global_agent_history_resume_profile_input.clone())
                .child(native_components::action_button(
                    "global-history-exact-resume",
                    if armed { tr(locale, "Confirm exact Resume of this Session") } else { tr(locale, "Resume exact Session…") },
                    !armed, armed,
                ).disabled(self.global_agent_history_busy).loading(self.global_agent_history_busy)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if view.history_resume_dialog_is_current(&resume_target, ticket) {
                            view.resume_global_agent_history(resume_target.index, window, cx);
                        }
                    })))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &self.global_agent_history_status)));
        } else {
            content = content.child(div().text_sm().child(tr(
                locale,
                "History result changed. Close this dialog and select a current result.",
            )));
        }
        content
            .child(
                native_components::compact_action(
                    "global-history-resume-close",
                    tr(locale, "Close"),
                    true,
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    if view.global_agent_history_resume_dialog_ticket == ticket {
                        view.dismiss_history_resume_dialog(ticket, cx);
                        window.close_dialog(cx);
                    }
                })),
            )
            .into_any_element()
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

    fn resume_global_agent_history(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        format!(
            "global-agent-card:{}",
            serde_json::json!([self.handle, self.workspace_id, self.tab_id, self.agent_type])
        )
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
        cx: &mut Context<Self>,
    ) {
        // The row may be branded before any Hook reports. Navigation still
        // follows the Hook identity, and an unreported Agent opens as the
        // plain Terminal the Host knows it to be.
        let agent_type = self
            .terminals
            .sessions
            .iter()
            .find(|session| {
                session.running
                    && session.handle == handle
                    && session.workspace_id == workspace_id
                    && session.tab_id == tab_id
            })
            .and_then(|session| session.agent_type.clone())
            .unwrap_or_else(|| "terminal".into());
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
        self.start_global_agent_inspector_polling(cx);
        cx.notify();
    }

    fn close_global_agent_inspector(&mut self, cx: &mut Context<Self>) {
        self.global_agent_inspector_epoch = self.global_agent_inspector_epoch.wrapping_add(1);
        self.global_agent_inspector = None;
        // The Host remains fully running. Any late read or key ACK is discarded
        // by the Inspector epoch and cannot select a different Agent.
        cx.notify();
    }

    /// The Inspector's epoch-bound timer calls this only while the Modal is
    /// visible. It never creates, attaches, focuses or resizes a Host PTY.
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

    fn paste_into_global_agent_inspector(&mut self, cx: &mut Context<Self>) {
        let target = self
            .global_agent_inspector
            .as_ref()
            .map(|state| state.target.clone());
        let text = pasted_picture::paste_into_terminal(cx, move |view, saved, cx| {
            // The inspector may show another Agent by the time it is saved.
            if view
                .global_agent_inspector
                .as_ref()
                .map(|state| &state.target)
                != target.as_ref()
            {
                return;
            }
            match saved {
                Ok(path) => view.paste_text_into_global_agent_inspector(&path, cx),
                Err(message) => {
                    if let Some(state) = view.global_agent_inspector.as_mut() {
                        state.status = message.into();
                    }
                    cx.notify();
                }
            }
        });
        if let Some(text) = text {
            self.paste_text_into_global_agent_inspector(&text, cx);
        }
    }

    fn paste_text_into_global_agent_inspector(&mut self, text: &str, cx: &mut Context<Self>) {
        let payload = self
            .global_agent_inspector
            .as_ref()
            .and_then(|state| terminal_clipboard_payload_on_screen(&state.screen, text).ok());
        if let Some(payload) = payload {
            self.enqueue_global_agent_inspector_key(payload, cx);
        }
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
                    self.paste_into_global_agent_inspector(cx);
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
    choices
        .iter()
        .zip(selected)
        .all(|(choices, selected)| choices.iter().any(|(id, _)| Some(id.as_str()) == *selected))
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
        &self,
        target: &GlobalAgentPromptTarget,
        ticket: u64,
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
        &mut self,
        target: GlobalAgentPromptTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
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
        self.global_agent_transcript_dialog_ticket =
            self.global_agent_transcript_dialog_ticket.wrapping_add(1);
        let ticket = self.global_agent_transcript_dialog_ticket;
        self.global_agent_transcript_target = Some(target.clone());
        self.load_original_conversation(target.clone(), false, cx);
        let owner = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, window, cx| {
            let viewport = window.viewport_size();
            let width = (f32::from(viewport.width) - 48.).clamp(280., 900.);
            let height = (f32::from(viewport.height) - 140.).clamp(200., 680.);
            let content = owner
                .upgrade()
                .map(|entity| {
                    entity.update(cx, |view, cx| {
                        view.render_original_conversation_dialog(&target, ticket, height, cx)
                    })
                })
                .unwrap_or_else(|| div().into_any_element());
            let cancel_owner = owner.clone();
            let close_owner = owner.clone();
            dialog
                .title(tr(locale, "Original provider conversation · read only"))
                .w(px(width))
                .centered()
                .close_button(true)
                .overlay_closable(true)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| {
                    let _ = cancel_owner.update(cx, |view, cx| {
                        view.dismiss_original_conversation_dialog(ticket, cx)
                    });
                    true
                })
                .on_close(move |_, _, cx| {
                    let _ = close_owner.update(cx, |view, cx| {
                        view.dismiss_original_conversation_dialog(ticket, cx)
                    });
                })
                .child(content)
        });
        cx.notify();
    }

    fn render_original_conversation_dialog(
        &self,
        target: &GlobalAgentPromptTarget,
        ticket: u64,
        height: f32,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let current = self.original_conversation_dialog_is_current(target, ticket);
        let mut content = div()
            .w_full()
            .min_w_0()
            .h(px(height))
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2();
        if current {
            let live =
                !self.terminals.session_list_is_stale() && target.is_live(&self.terminals.sessions);
            let ready = live && !self.global_agent_transcript_busy;
            let count = self.global_agent_transcript_messages.len();
            let request = self.global_agent_transcript_request;
            let origin = self.global_agent_transcript_message_origin;
            let row_target = target.clone();
            let older_target = target.clone();
            let latest_target = target.clone();
            content = content
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!(
                    "{} · Worktree {} · Tab {}", target.agent_type, target.workspace_id, target.tab_id
                ))))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &self.global_agent_transcript_status)))
                .when(!live, |body| body.child(div().text_xs().text_color(rgb(MUTED)).child(
                    tr(locale, "Live Agent identity is no longer confirmed. Existing read-only messages are retained; reload is disabled.")
                )))
                .child(div().w_full().flex().items_center().gap_2()
                    .child(native_components::compact_action(
                        "global-agent-original-older", tr(locale, "Load older native messages"),
                        ready && self.global_agent_transcript_before.is_some(),
                    ).on_click(cx.listener(move |view, _, _, cx| {
                        if view.original_conversation_dialog_is_current(&older_target, ticket) {
                            view.load_original_conversation(older_target.clone(), true, cx);
                        }
                    })))
                    .child(native_components::compact_action(
                        "global-agent-original-latest", tr(locale, "Latest page"), ready,
                    ).on_click(cx.listener(move |view, _, _, cx| {
                        if view.original_conversation_dialog_is_current(&latest_target, ticket) {
                            view.load_original_conversation(latest_target.clone(), false, cx);
                        }
                    })))
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!("{count} messages"))))
                )
                .child(if count == 0 {
                    div().flex_1().min_h_0().flex().items_center().justify_center().text_sm().text_color(rgb(MUTED))
                        .child(if self.global_agent_transcript_busy { tr(locale, "Loading…") } else { tr(locale, "No original user/assistant messages in this page") })
                        .into_any_element()
                } else {
                    gpui::list(self.global_agent_transcript_list.clone(),
                        cx.processor(move |view, index: usize, _, cx| {
                            if !view.original_conversation_dialog_is_current(&row_target, ticket)
                                || view.global_agent_transcript_request != request
                                || view.global_agent_transcript_message_origin != origin
                            {
                                return div().into_any_element();
                            }
                            let Some(message) = view.global_agent_transcript_messages.get(index) else {
                                return div().into_any_element();
                            };
                            let role = if message.role == "user" { tr(locale, "You") } else { tr(locale, "Agent") };
                            let stable_index = origin.saturating_add(index as i64);
                            div().id(format!("global-agent-original-message:{ticket}:{stable_index}"))
                                .w_full().min_w_0().pb_2()
                                .child(div().w_full().min_w_0().px_2().py_2().rounded_md().bg(rgb(PANEL))
                                    .flex().flex_col().gap_1()
                                    .child(div().text_xs().text_color(rgb(MUTED)).child(
                                        message.timestamp.as_deref().map_or_else(|| role.clone(), |time| format!("{role} · {time}"))
                                    ))
                                    .child(div().w_full().min_w_0().text_sm().child(view.selectable_long_text(
                                        format!("global-agent-original-text:{ticket}:{stable_index}"),
                                        &message.text,
                                        // Measure the row again with its new height.
                                        move |view| view.global_agent_transcript_list.splice(index..index + 1, 1),
                                        cx,
                                    ))))
                                .into_any_element()
                        }),
                    ).flex_1().min_h_0().w_full().into_any_element()
                });
        } else {
            content = content.child(div().flex_1().text_sm().child(tr(
                locale,
                "Original conversation changed or was closed. Select an Agent again.",
            )));
        }
        content
            .child(
                native_components::compact_action(
                    "global-agent-original-close",
                    tr(locale, "Close"),
                    true,
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    if view.global_agent_transcript_dialog_ticket == ticket {
                        view.dismiss_original_conversation_dialog(ticket, cx);
                        window.close_dialog(cx);
                    }
                })),
            )
            .into_any_element()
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
        let locale = self.settings_menu_locale;
        if window.has_active_dialog(cx)
            || !self.global_agent_maximized
            || self.global_agent_history_open
        {
            return;
        }
        self.global_agent_control_armed = None;
        self.confirm_global_agent_control(target.clone(), terminate, cx);
        if self.global_agent_control_armed.as_ref() != Some(&(target.clone(), terminate)) {
            return;
        }
        let owner = cx.entity().downgrade();
        let title = if terminate {
            "Terminate Agent session?"
        } else {
            "Interrupt Agent turn?"
        };
        let description = if terminate {
            "This ends the Host PTY and may erase its retained Terminal history. Use Hide to preserve it instead."
        } else {
            "Only the current Agent turn is interrupted. The Terminal session stays running."
        };
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let confirm_owner = owner.clone();
            let confirm_target = target.clone();
            let confirm: std::rc::Rc<dyn Fn(&mut Window, &mut gpui::App)> =
                std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _ = confirm_owner.update(cx, |view, cx| {
                        if view.global_agent_maximized
                            && !view.global_agent_history_open
                            && view.global_agent_control_armed.as_ref()
                                == Some(&(confirm_target.clone(), terminate))
                        {
                            view.confirm_global_agent_control(
                                confirm_target.clone(),
                                terminate,
                                cx,
                            );
                        }
                    });
                });
            let disarm = {
                let (owner, target) = (owner.clone(), target.clone());
                move |cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| {
                        if view.global_agent_control_armed.as_ref()
                            == Some(&(target.clone(), terminate))
                        {
                            view.global_agent_control_armed = None;
                            view.global_agent_control_status = "Agent control cancelled".into();
                            cx.notify();
                        }
                    });
                }
            };
            let cancel: std::rc::Rc<dyn Fn(&mut Window, &mut gpui::App)> = {
                let disarm = disarm.clone();
                std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| disarm(cx))
            };
            let ok = if terminate {
                tr(locale, "Terminate session")
            } else {
                tr(locale, "Interrupt turn")
            };
            dialog
                .title(tr(locale, title))
                .description(tr(locale, description))
                .footer(crate::native_delete_question::guarded_footer(
                    tr(locale, "Cancel"),
                    ok,
                    true,
                    confirm,
                    Some(cancel),
                ))
                .on_ok(|_, _, _| false)
                .on_close(move |_, _, cx| disarm(cx))
        });
    }

    fn dashboard_more_menu(
        owner: gpui::WeakEntity<Self>,
        target: GlobalAgentPromptTarget,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, _, cx| {
            let locale = ui_locale(cx);
            let Some(entity) = owner.upgrade() else {
                return menu;
            };
            let view = entity.read(cx);
            let key = (
                target.handle.clone(),
                target.workspace_id.clone(),
                target.tab_id.clone(),
            );
            let current = view.terminals.sessions.iter().find(|row| {
                dashboard_identity(row) == key
                    && row.agent_type.as_deref() == Some(target.agent_type.as_str())
            });
            let live =
                !view.terminals.session_list_is_stale() && target.is_live(&view.terminals.sessions);
            let busy = view.global_agent_control_busy || view.global_agent_submit_busy;
            let hidden = view.global_agent_hidden.contains(&key);
            if let Some(generation) = current.and_then(dashboard_completion).map(str::to_owned) {
                let unread = view.agent_completion_acknowledgements.get(&key) != Some(&generation);
                let receipt_owner = owner.clone();
                let receipt_target = target.clone();
                let receipt_key = key.clone();
                menu = menu.item(
                    PopupMenuItem::new(if unread {
                        tr(locale, "Mark as read")
                    } else {
                        tr(locale, "Mark as unread")
                    })
                    .disabled(!live)
                    .on_click(move |_, _, cx| {
                        let _ = receipt_owner.update(cx, |view, cx| {
                            if view.terminals.session_list_is_stale()
                                || !receipt_target.is_live(&view.terminals.sessions)
                            {
                                return;
                            }
                            let current = view
                                .terminals
                                .sessions
                                .iter()
                                .find(|row| dashboard_identity(row) == receipt_key);
                            if current.and_then(dashboard_completion) != Some(generation.as_str()) {
                                return;
                            }
                            if unread {
                                view.agent_completion_acknowledgements
                                    .insert(receipt_key.clone(), generation.clone());
                            } else {
                                view.mark_dashboard_turn_unread(&receipt_key, cx);
                                view.agent_completion_acknowledgements.remove(&receipt_key);
                            }
                            view.global_agent_control_armed = None;
                            cx.notify();
                        });
                    }),
                );
            }
            if matches!(target.agent_type.as_str(), "claude" | "codex") {
                let original_owner = owner.clone();
                let original_target = target.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, "Original conversation · read only"))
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
                        }),
                );
            }
            let hide_owner = owner.clone();
            let hide_target = target.clone();
            menu = menu.item(
                PopupMenuItem::new(if hidden {
                    tr(locale, "Show")
                } else {
                    tr(locale, "Hide")
                })
                .disabled(!live)
                .on_click(move |_, _, cx| {
                    let _ = hide_owner.update(cx, |view, cx| {
                        if view.terminals.session_list_is_stale()
                            || !hide_target.is_live(&view.terminals.sessions)
                        {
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
                                target.handle == key.0
                                    && target.workspace_id == key.1
                                    && target.tab_id == key.2
                            }) {
                                view.global_agent_target = None;
                                view.global_agent_submit_status =
                                    "Hidden card; direct input target cleared".into();
                            }
                        }
                        cx.notify();
                    });
                }),
            );
            menu = menu.separator();
            for (terminate, label) in [(false, "Interrupt turn…"), (true, "Terminate session…")]
            {
                let action_owner = owner.clone();
                let action_target = target.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, label))
                        .disabled(!live || busy)
                        .on_click(move |_, window, cx| {
                            let owner = action_owner.clone();
                            let target = action_target.clone();
                            // The menu dismisses after its callback. Open the modal
                            // only after that dismissal has restored prior focus.
                            window.defer(cx, move |window, cx| {
                                let _ = owner.update(cx, |view, cx| {
                                    view.open_dashboard_control_confirmation(
                                        target, terminate, window, cx,
                                    );
                                });
                            });
                        }),
                );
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
                let fresh = match bridge.current_registered_workspaces() {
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
    fn from_session(locale: UiLocale, session: &TerminalSession, expanded: bool) -> Self {
        let context = session.agent_context.as_ref();
        let goal = context
            .map(|c| c.goal.trim())
            .filter(|s| !s.is_empty())
            .map_or_else(|| tr(locale, "No overall goal reported"), str::to_owned);
        let progress = context
            .map(|c| c.progress.trim())
            .filter(|s| !s.is_empty())
            .map_or_else(|| tr(locale, "No progress report"), str::to_owned);
        let timeline = context.map(|c| c.timeline.as_slice()).unwrap_or_default();
        Self {
            goal: dashboard_card_preview(&goal, 360, 6),
            progress: dashboard_card_preview(&progress, 520, 8),
            has_timeline: !timeline.is_empty(),
            expanded_timeline: (expanded && !timeline.is_empty()).then(|| {
                timeline
                    .iter()
                    .take(16)
                    .map(|event| (event.kind.clone(), event.at.clone(), event.text.clone()))
                    .collect()
            }),
        }
    }
}

pub(super) struct DashboardLaneBoard {
    lanes: [MeasuredLane<GlobalAgentPromptTarget, DashboardCardLayout>; 6],
    filters: Option<(String, bool, bool, Vec<String>)>,
}

impl DashboardLaneBoard {
    pub(super) fn new() -> Self {
        Self {
            lanes: std::array::from_fn(|_| MeasuredLane::new()),
            filters: None,
        }
    }

    fn reconcile(
        &mut self,
        locale: UiLocale,
        sessions: &[&TerminalSession],
        filters: (String, bool, bool, Vec<String>),
        expanded: Option<&GlobalAgentPromptTarget>,
    ) {
        let reset = self.filters.as_ref() != Some(&filters);
        self.filters = Some(filters);
        let mut rows: [_; 6] = std::array::from_fn(|_| Vec::new());
        for &session in sessions {
            let rank = alera_gpui_desktop::agent_status_visual::dashboard_status_group(
                session.shown_state(),
                session.shown_interrupted(),
            )
            .0;
            let key = GlobalAgentPromptTarget::from_session(session);
            let layout = DashboardCardLayout::from_session(locale, session, expanded == Some(&key));
            rows[usize::from(rank)].push(LaneRow { key, layout });
        }
        for (lane, next) in self.lanes.iter_mut().zip(rows) {
            lane.reconcile(next, reset);
        }
    }
}
