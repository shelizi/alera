//! Read-only navigation from a resource row to an existing, local pane tab.

use crate::{
    resource_monitor::{Session, Snapshot},
    terminal::{
        resolve_registered_host_workspace_path, select_registered_host_workspace,
        RegisteredHostWorkspace, TerminalDock, TerminalTabContextTarget,
    },
    workbench_panes::{PaneAttachGuard, PaneSlot, WorkbenchPaneLayout},
    workbench_tabs::WorkbenchTabIdentity,
};
use std::{collections::HashSet, path::Path};

#[derive(Default)]
pub struct ProjectDisclosure(HashSet<String>);

impl ProjectDisclosure {
    pub fn is_collapsed(&self, project: &str) -> bool {
        self.0.contains(project)
    }

    pub fn set_collapsed(&mut self, project: String, collapsed: bool) {
        if collapsed {
            self.0.insert(project);
        } else {
            self.0.remove(&project);
        }
    }
}

/// Requested identity only; proof of the Host-owned saved link and a
/// fresh registered workspace are independently checked before navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceWorkspaceTarget {
    pub workspace: String,
    pub tab: String,
    pub session: String,
}

impl ResourceWorkspaceTarget {
    pub fn capture(snapshot: &Snapshot, row: &Session) -> Option<Self> {
        let target = Self {
            workspace: row.workspace_id.clone(),
            tab: row.tab_id.clone(),
            session: row.session_id.clone(),
        };
        target.matches_sample(snapshot).then_some(target)
    }

    pub fn matches_sample(&self, snapshot: &Snapshot) -> bool {
        if snapshot.warming
            || snapshot.processes.app.is_none()
            || [&self.workspace, &self.tab, &self.session]
                .iter()
                .any(|id| id.trim().is_empty() || id.len() > 256 || id.contains(char::is_control))
        {
            return false;
        }
        let mut related = snapshot.sessions.iter().filter(|row| {
            row.session_id == self.session
                || (row.workspace_id == self.workspace && row.tab_id == self.tab)
        });
        related.next().is_some_and(|row| {
            row.running && row.workspace_id == self.workspace
                && row.tab_id == self.tab && row.session_id == self.session
        }) && related.next().is_none()
    }

    pub fn matches_registered_root(&self, path: &Path, rows: &[RegisteredHostWorkspace]) -> bool {
        resolve_registered_host_workspace_path(&self.workspace, rows)
            .is_ok_and(|registered| registered == path)
            && select_registered_host_workspace(path, rows)
                .is_ok_and(|id| id == self.workspace)
    }

    pub fn matches_claim(&self, value: &serde_json::Value) -> bool {
        value.as_object().is_some_and(|fields| fields.len() == 4)
            && value["kind"].as_str() == Some("nativeTerminalClaimV2")
            && value["workspace"].as_str() == Some(&self.workspace)
            && value["tabId"].as_str() == Some(&self.tab)
            && value["sessionId"].as_str() == Some(&self.session)
    }

    pub fn resolve_existing_tab(
        &self, generation: u64, dock: &TerminalDock, panes: &WorkbenchPaneLayout,
    ) -> Option<WorkbenchTabIdentity> {
        if dock.workspace_generation() != generation || dock.session_list_is_stale() {
            return None;
        }
        let index = dock.tabs.iter().position(|tab| {
            tab.workspace_id == self.workspace && tab.tab_id == self.tab
                && tab.handle == self.session && tab.running
        })?;
        let target = dock.context_target_at(index)?;
        if !matches_live_dock(dock, &target)
            || dock.sessions.iter().filter(|session| session.handle == self.session).count() != 1
            || !dock.sessions.iter().any(|session| {
                session.running && session.workspace_id == self.workspace
                    && session.tab_id == self.tab && session.handle == self.session
            })
        {
            return None;
        }
        let identity = WorkbenchTabIdentity::Host(target);
        matches!(
            [PaneSlot::Primary, PaneSlot::Secondary]
                .map(|pane| panes.tabs_in(pane).contains(&identity)),
            [true, false] | [false, true]
        ).then_some(identity)
    }
}

pub struct ResourceTabFocus {
    identity: WorkbenchTabIdentity,
    pane: PaneAttachGuard,
    collected_at: i64,
}

impl ResourceTabFocus {
    pub fn capture(
        snapshot: &Snapshot,
        row: &Session,
        workspace: &str,
        generation: u64,
        dock: &TerminalDock,
        panes: &WorkbenchPaneLayout,
    ) -> Option<Self> {
        if !row.running || row.workspace_id != workspace {
            return None;
        }
        let index = dock.tabs.iter().position(|tab| {
            tab.workspace_id == workspace
                && tab.handle == row.session_id
                && tab.tab_id == row.tab_id
        })?;
        let target = dock.context_target_at(index)?;
        if !matches_sample(snapshot, &target) || !matches_live_dock(dock, &target) {
            return None;
        }
        let identity = WorkbenchTabIdentity::Host(target);
        let slot = match [PaneSlot::Primary, PaneSlot::Secondary]
            .map(|slot| panes.tabs_in(slot).contains(&identity))
        {
            [true, false] => PaneSlot::Primary,
            [false, true] => PaneSlot::Secondary,
            _ => return None,
        };
        Some(Self {
            identity,
            pane: PaneAttachGuard::capture(generation, slot, panes)?,
            collected_at: snapshot.collected_at,
        })
    }

    pub fn resolve(
        &self,
        snapshot: &Snapshot,
        workspace: &str,
        generation: u64,
        dock: &TerminalDock,
        panes: &WorkbenchPaneLayout,
    ) -> Option<&WorkbenchTabIdentity> {
        let WorkbenchTabIdentity::Host(target) = &self.identity else {
            return None;
        };
        (workspace == target.workspace_id()
            && snapshot.collected_at == self.collected_at
            && self.pane.still_valid(generation, panes)
            && panes.tabs_in(self.pane.pane()).contains(&self.identity)
            && matches_sample(snapshot, target)
            && matches_live_dock(dock, target))
        .then_some(&self.identity)
    }
}

fn matches_sample(snapshot: &Snapshot, target: &TerminalTabContextTarget) -> bool {
    if snapshot.warming
        || snapshot.processes.app.is_none()
        || target.workspace_id().is_empty()
        || target.tab_id().is_empty()
        || target.handle.is_empty()
    {
        return false;
    }
    let mut related = snapshot.sessions.iter().filter(|row| {
        row.workspace_id == target.workspace_id()
            && (row.session_id == target.handle || row.tab_id == target.tab_id())
    });
    related.next().is_some_and(|row| {
        row.running && row.session_id == target.handle && row.tab_id == target.tab_id()
    }) && related.next().is_none()
}

fn matches_live_dock(dock: &TerminalDock, target: &TerminalTabContextTarget) -> bool {
    // Context lookup rejects closed/reopened tabs even if the Host reuses all IDs.
    if !dock.context_target_is_live(target) {
        return false;
    }
    let mut tabs = dock.tabs.iter().filter(|tab| {
        tab.workspace_id == target.workspace_id()
            && (tab.handle == target.handle || tab.tab_id == target.tab_id())
    });
    let mut sessions = dock.sessions.iter().filter(|session| {
        session.workspace_id == target.workspace_id()
            && (session.handle == target.handle || session.tab_id == target.tab_id())
    });
    tabs.next().is_some_and(|tab| tab.running)
        && tabs.next().is_none()
        && sessions.next().is_some()
        && sessions.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        native_i18n::{tr, UiLocale},
        resource_monitor::parse,
        terminal::TerminalSession,
    };
    use serde_json::{json, Value};

    fn sample() -> Value {
        json!({
            "collectedAt": 1, "warming": false,
            "host": {"cpuCoreCount": 8, "usedMemoryBytes": 100, "totalMemoryBytes": 200},
            "processes": {"app": {"pid": 11, "memoryBytes": 10, "cpuPercent": 0.0}},
            "totals": {"cpuPercent": 0.0, "memoryBytes": 10},
            "sessions": [{
                "workspaceId": "w", "sessionId": "s", "tabId": "t", "measured": false,
                "running": true, "cpuPercent": 0.0, "memoryBytes": 0
            }]
        })
    }

    fn read(value: Value) -> Snapshot {
        parse(&serde_json::to_vec(&value).unwrap(), 11).unwrap()
    }

    fn dock() -> TerminalDock {
        let mut dock = TerminalDock::for_workspace(7);
        dock.update_sessions(vec![TerminalSession {
            handle: "s".into(),
            workspace_id: "w".into(),
            tab_id: "t".into(),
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
        }]);
        assert!(dock.open("s"));
        dock
    }

    fn panes(dock: &TerminalDock) -> (WorkbenchPaneLayout, WorkbenchTabIdentity) {
        let mut panes = WorkbenchPaneLayout::default();
        let id = WorkbenchTabIdentity::Host(dock.context_target_at(0).unwrap());
        panes.reconcile(&[WorkbenchTabIdentity::GitHistory, id.clone()]);
        (panes, id)
    }

    #[test]
    fn resource_navigation_discloses_by_project_identity_not_name_or_position() {
        let mut state = ProjectDisclosure::default();
        state.set_collapsed("stable-a".into(), true);
        state.set_collapsed("stable-a".into(), true);
        assert!(state.is_collapsed("stable-a"));
        assert!(!state.is_collapsed("stable-b"));
        assert!(!state.is_collapsed(""));
        state.set_collapsed("stable-a".into(), false);
        assert!(!state.is_collapsed("stable-a"));
    }

    #[test]
    fn resource_navigation_focus_valid_in_exact_pane_but_not_move_or_recreated_pane() {
        let dock = dock();
        let (mut panes, id) = panes(&dock);
        let snapshot = read(sample());
        assert!(panes.move_to(&id, PaneSlot::Secondary));
        let row = &snapshot.sessions[0];
        let ticket = ResourceTabFocus::capture(&snapshot, row, "w", 7, &dock, &panes).unwrap();
        assert_eq!(ticket.resolve(&snapshot, "w", 7, &dock, &panes), Some(&id));
        assert_eq!(ticket.resolve(&snapshot, "w", 8, &dock, &panes), None);
        assert_eq!(ticket.resolve(&snapshot, "other", 7, &dock, &panes), None);
        assert!(panes.move_to(&id, PaneSlot::Primary));
        assert_eq!(ticket.resolve(&snapshot, "w", 7, &dock, &panes), None);
        assert!(panes.move_to(&id, PaneSlot::Secondary));
        assert_eq!(ticket.resolve(&snapshot, "w", 7, &dock, &panes), None);
    }

    #[test]
    fn resource_navigation_rejects_replaced_closed_and_off_window_tabs() {
        let mut dock = dock();
        let (panes, _) = panes(&dock);
        let snapshot = read(sample());
        let row = &snapshot.sessions[0];
        let ticket = ResourceTabFocus::capture(&snapshot, row, "w", 7, &dock, &panes).unwrap();
        assert!(ResourceTabFocus::capture(
            &snapshot,
            row,
            "w",
            7,
            &dock,
            &WorkbenchPaneLayout::default()
        )
        .is_none());
        dock.close(0);
        assert_eq!(ticket.resolve(&snapshot, "w", 7, &dock, &panes), None);
        assert!(dock.open("s"));
        assert_eq!(ticket.resolve(&snapshot, "w", 7, &dock, &panes), None);
    }

    #[test]
    fn resource_navigation_requires_fresh_unambiguous_running_sample_and_inventory() {
        let mut dock = dock();
        let (panes, _) = panes(&dock);
        let snapshot = read(sample());
        let ticket =
            ResourceTabFocus::capture(&snapshot, &snapshot.sessions[0], "w", 7, &dock, &panes)
                .unwrap();
        let mut newer = sample();
        newer["collectedAt"] = json!(2);
        assert_eq!(ticket.resolve(&read(newer), "w", 7, &dock, &panes), None);
        for (key, value) in [
            ("workspaceId", json!("other")),
            ("sessionId", json!("wrong")),
            ("tabId", json!("wrong")),
            ("running", json!(false)),
        ] {
            let mut changed = sample();
            changed["sessions"][0][key] = value;
            assert_eq!(ticket.resolve(&read(changed), "w", 7, &dock, &panes), None);
        }
        let mut duplicate = sample();
        let mut row = duplicate["sessions"][0].clone();
        row["tabId"] = json!("wrong");
        duplicate["sessions"].as_array_mut().unwrap().push(row);
        assert_eq!(
            ticket.resolve(&read(duplicate), "w", 7, &dock, &panes),
            None
        );
        let mut warm = sample();
        warm["warming"] = json!(true);
        assert_eq!(ticket.resolve(&read(warm), "w", 7, &dock, &panes), None);
        dock.note_session_list_failure();
        assert_eq!(ticket.resolve(&snapshot, "w", 7, &dock, &panes), None);
    }

    #[test]
    fn resource_workspace_requires_exact_sample_and_proof() {
        let snapshot = read(sample());
        let target = ResourceWorkspaceTarget::capture(&snapshot, &snapshot.sessions[0]).unwrap();
        let proof = json!({"kind":"nativeTerminalClaimV2","workspace":"w","tabId":"t","sessionId":"s"});
        assert!(target.matches_claim(&proof));
        for (key, value) in [("workspace", json!("other")), ("tabId", json!("other")),
            ("sessionId", json!("other")), ("kind", json!("nativeTerminalClaimsV1"))] {
            let mut wrong = proof.clone();
            wrong[key] = value;
            assert!(!target.matches_claim(&wrong));
        }
        let mut older = sample();
        older["sessions"][0]["running"] = json!(false);
        assert!(!target.matches_sample(&read(older)));
        let mut duplicate = sample();
        let mut alias = duplicate["sessions"][0].clone();
        alias["workspaceId"] = json!("other");
        duplicate["sessions"].as_array_mut().unwrap().push(alias);
        assert!(!target.matches_sample(&read(duplicate)));
    }

    #[test]
    fn resource_workspace_requires_unique_registered_id_and_path_and_live_current_pane() {
        let snapshot = read(sample());
        let target = ResourceWorkspaceTarget::capture(&snapshot, &snapshot.sessions[0]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let row = RegisteredHostWorkspace { id: "w".into(), path: root.clone() };
        assert!(target.matches_registered_root(&root, &[row.clone()]));
        assert!(!target.matches_registered_root(&root, &[row.clone(), row.clone()]));
        assert!(!target.matches_registered_root(&root, &[row, RegisteredHostWorkspace {
            id: "other".into(), path: root.clone(),
        }]));
        let mut dock = dock();
        let (panes, id) = panes(&dock);
        assert_eq!(target.resolve_existing_tab(7, &dock, &panes), Some(id));
        assert_eq!(target.resolve_existing_tab(8, &dock, &panes), None);
        assert_eq!(target.resolve_existing_tab(7, &dock, &WorkbenchPaneLayout::default()), None);
        dock.close(0);
        assert_eq!(target.resolve_existing_tab(7, &dock, &panes), None);
        assert!(dock.open("s"));
        assert_eq!(target.resolve_existing_tab(7, &dock, &panes), None);
        dock.note_session_list_failure();
        assert_eq!(target.resolve_existing_tab(7, &dock, &panes), None);
    }

    #[test]
    fn resource_navigation_has_localized_control_labels() {
        for key in ["Expand Project", "Collapse Project", "Focus Terminal", "Open Saved Terminal",
            "Saved terminal is no longer available",
            "Workspace opened, but the saved terminal is unavailable"] {
            assert_eq!(tr(UiLocale::English, key), key);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, key), key);
            }
        }
    }
}
