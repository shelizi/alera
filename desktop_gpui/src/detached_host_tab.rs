//! A detached window is a presentation reservation, not a second PTY.
//! The original TerminalDock retains the exact tab, stream and VT screen.
use crate::terminal::{TerminalDock, TerminalSession, TerminalTabContextTarget};
use crate::workbench_panes::{PaneSlot, WorkbenchPaneLayout};
use crate::workbench_tabs::{WorkbenchTabIdentity, WorkbenchTabs};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetachedHostTab {
    pub ticket: u64,
    pub workspace_generation: u64,
    pub target: TerminalTabContextTarget,
    origin: PaneSlot,
    next: Option<WorkbenchTabIdentity>,
    previous: Option<WorkbenchTabIdentity>,
    pinned: bool,
}

impl DetachedHostTab {
    pub fn capture(
        ticket: u64,
        workspace_generation: u64,
        target: TerminalTabContextTarget,
        dock: &TerminalDock,
        tabs: &WorkbenchTabs,
        panes: &WorkbenchPaneLayout,
    ) -> Option<Self> {
        let identity = WorkbenchTabIdentity::Host(target.clone());
        if !dock.context_target_is_live(&target) || !tabs.contains(&identity) {
            return None;
        }
        let origin = [PaneSlot::Primary, PaneSlot::Secondary]
            .into_iter()
            .find(|pane| panes.tabs_in(*pane).contains(&identity))?;
        let order = panes.tabs_in(origin);
        let index = order.iter().position(|id| id == &identity)?;
        Some(Self {
            ticket,
            workspace_generation,
            target,
            origin,
            next: order.get(index + 1).cloned(),
            previous: index.checked_sub(1).and_then(|i| order.get(i)).cloned(),
            pinned: tabs.is_pinned(&identity),
        })
    }

    pub fn identity(&self) -> WorkbenchTabIdentity {
        WorkbenchTabIdentity::Host(self.target.clone())
    }

    /// Exact local generation as well as the complete Host triple. A recycled
    /// handle, even with the same persisted Tab, does not inherit reservation.
    pub fn hides(&self, generation: u64, target: &TerminalTabContextTarget) -> bool {
        self.workspace_generation == generation && &self.target == target
    }

    pub fn matches_triple(&self, handle: &str, workspace: &str, tab: &str) -> bool {
        self.target.handle == handle
            && self.target.workspace_id() == workspace
            && self.target.tab_id() == tab
    }

    pub fn matches_session(&self, session: &TerminalSession) -> bool {
        session.running
            && self.matches_triple(&session.handle, &session.workspace_id, &session.tab_id)
    }

    pub fn still_live(&self, generation: u64, dock: &TerminalDock) -> bool {
        self.workspace_generation == generation && dock.context_target_is_live(&self.target)
    }

    /// After reconciliation reintroduces this exact local preview, restore
    /// the source pane if it survives. Never recreate a closed split merely
    /// to return a window; in that case dock in the primary pane.
    pub fn restore(
        &self,
        generation: u64,
        dock: &TerminalDock,
        tabs: &mut WorkbenchTabs,
        panes: &mut WorkbenchPaneLayout,
    ) -> Option<WorkbenchTabIdentity> {
        let id = self.identity();
        if self.workspace_generation != generation
            || dock.index_for_context(&self.target).is_none()
            || !tabs.contains(&id)
        {
            return None;
        }
        let destination = if self.origin == PaneSlot::Secondary && panes.has_secondary() {
            PaneSlot::Secondary
        } else {
            PaneSlot::Primary
        };
        if !panes.tabs_in(destination).contains(&id) {
            panes.move_to(&id, destination);
        }
        // Place next to a surviving neighbor rather than blindly using the
        // original numeric index after other tabs have closed or moved.
        if let Some(next) = self
            .next
            .as_ref()
            .filter(|neighbor| panes.tabs_in(destination).contains(neighbor))
        {
            panes.reorder_within(&id, next);
            tabs.move_to(&id, next);
        } else if let Some(previous) = self
            .previous
            .as_ref()
            .filter(|neighbor| panes.tabs_in(destination).contains(neighbor))
        {
            let after = panes
                .tabs_in(destination)
                .iter()
                .position(|candidate| candidate == previous)
                .and_then(|index| panes.tabs_in(destination).get(index + 1))
                .cloned();
            if let Some(after) = after.filter(|neighbor| neighbor != &id) {
                panes.reorder_within(&id, &after);
                tabs.move_to(&id, &after);
            }
        }
        tabs.set_pinned(&id, self.pinned);
        tabs.select(&id);
        panes.activate(&id);
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench_tabs::{WorkbenchTab, WorkbenchTabKind};

    fn session(handle: &str) -> TerminalSession {
        TerminalSession {
            handle: handle.into(),
            workspace_id: "ws".into(),
            tab_id: format!("tab-{handle}"),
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
        }
    }

    fn fixture() -> (
        TerminalDock,
        WorkbenchTabs,
        WorkbenchPaneLayout,
        Vec<WorkbenchTab>,
    ) {
        let mut dock = TerminalDock::for_workspace(7);
        dock.update_sessions(["a", "b", "c"].into_iter().map(session).collect());
        for handle in ["a", "b", "c"] {
            assert!(dock.open(handle));
        }
        let entries = (0..dock.tabs.len())
            .map(|index| WorkbenchTab {
                outside_path: None,
                identity: WorkbenchTabIdentity::Host(dock.context_target_at(index).unwrap()),
                kind: WorkbenchTabKind::Terminal,
                title: dock.tabs[index].title.clone(),
                dirty: false,
                running: true,
                agent_state: None,
                interrupted: false,
            })
            .collect::<Vec<_>>();
        let mut tabs = WorkbenchTabs::for_workspace(7);
        tabs.reconcile(7, entries.clone(), None);
        let mut panes = WorkbenchPaneLayout::new();
        panes.reconcile(
            &entries
                .iter()
                .map(|entry| entry.identity.clone())
                .collect::<Vec<_>>(),
        );
        (dock, tabs, panes, entries)
    }

    #[test]
    fn detached_projection_keeps_the_original_live_terminal_and_pin() {
        let (mut dock, mut tabs, mut panes, entries) = fixture();
        let target = dock.context_target_at(1).unwrap();
        let id = WorkbenchTabIdentity::Host(target.clone());
        tabs.set_pinned(&id, true);
        dock.tabs[1].screen.feed("existing agent screen");
        let detached =
            DetachedHostTab::capture(1, 7, target.clone(), &dock, &tabs, &panes).unwrap();
        let visible = entries
            .iter()
            .filter(|entry| entry.identity != id)
            .cloned()
            .collect::<Vec<_>>();
        tabs.reconcile(7, visible.clone(), None);
        panes.reconcile(
            &visible
                .iter()
                .map(|entry| entry.identity.clone())
                .collect::<Vec<_>>(),
        );
        assert!(!tabs.contains(&id));
        assert!(detached.still_live(7, &dock));
        assert!(detached.hides(7, &target));
        assert!(dock.tabs[1]
            .screen
            .contents()
            .contains("existing agent screen"));
        assert_eq!(dock.tabs.len(), 3);
        tabs.reconcile(7, entries.clone(), None);
        panes.reconcile(
            &tabs
                .entries()
                .iter()
                .map(|entry| entry.identity.clone())
                .collect::<Vec<_>>(),
        );
        assert_eq!(
            detached.restore(7, &dock, &mut tabs, &mut panes),
            Some(id.clone())
        );
        assert_eq!(
            panes.tabs_in(PaneSlot::Primary),
            entries
                .iter()
                .map(|entry| entry.identity.clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(panes.active_in(PaneSlot::Primary), Some(&id));
        assert!(tabs.is_pinned(&id));
        assert!(dock.tabs[1]
            .screen
            .contents()
            .contains("existing agent screen"));
        assert_eq!(dock.context_target_at(1), Some(target));
    }

    #[test]
    fn a_closed_split_is_not_resurrected_and_stale_return_is_ignored() {
        let (dock, mut tabs, mut panes, entries) = fixture();
        let target = dock.context_target_at(1).unwrap();
        let id = WorkbenchTabIdentity::Host(target.clone());
        panes.move_to(&id, PaneSlot::Secondary);
        let detached = DetachedHostTab::capture(2, 7, target, &dock, &tabs, &panes).unwrap();
        panes.reconcile(&[entries[0].identity.clone(), entries[2].identity.clone()]);
        assert!(!panes.has_secondary());
        panes.reconcile(
            &entries
                .iter()
                .map(|entry| entry.identity.clone())
                .collect::<Vec<_>>(),
        );
        assert_eq!(detached.restore(8, &dock, &mut tabs, &mut panes), None);
        assert_eq!(detached.restore(7, &dock, &mut tabs, &mut panes), Some(id));
        assert!(!panes.has_secondary());
    }

    #[test]
    fn detached_identity_rejects_other_workspace_generation_and_recycled_handle() {
        let (dock, tabs, panes, _) = fixture();
        let target = dock.context_target_at(1).unwrap();
        let detached =
            DetachedHostTab::capture(3, 7, target.clone(), &dock, &tabs, &panes).unwrap();
        assert!(!detached.hides(8, &target));
        assert!(!detached.matches_triple("b", "other", "tab-b"));
        assert!(detached.matches_session(&session("b")));
        let mut other = TerminalDock::for_workspace(8);
        other.update_sessions(vec![session("b")]);
        assert!(other.open("b"));
        assert!(!detached.still_live(8, &other));
        assert!(!detached.hides(7, &other.context_target_at(0).unwrap()));
    }

    #[test]
    fn recycled_local_tab_cannot_inherit_a_detached_window() {
        let (mut dock, mut tabs, mut panes, mut entries) = fixture();
        let original = dock.context_target_at(1).unwrap();
        let detached =
            DetachedHostTab::capture(4, 7, original.clone(), &dock, &tabs, &panes).unwrap();
        dock.close(1);
        assert!(dock.open("b"));
        let new = dock.context_target_at(dock.tabs.len() - 1).unwrap();
        assert_ne!(original, new);
        assert!(!detached.still_live(7, &dock));
        assert!(!detached.hides(7, &new));
        entries[1].identity = WorkbenchTabIdentity::Host(new);
        tabs.reconcile(7, entries, None);
        panes.reconcile(
            &tabs
                .entries()
                .iter()
                .map(|entry| entry.identity.clone())
                .collect::<Vec<_>>(),
        );
        let before = panes.clone();
        assert!(detached.restore(7, &dock, &mut tabs, &mut panes).is_none());
        assert_eq!(panes, before);
    }
}
