//! Tracks each workspace's tab strip order for the Projects sidebar.
use super::*;
use alera_gpui_desktop::sidebar_tab_order::{HostStripOrder, HostStripTab};
use alera_gpui_desktop::terminal::RegisteredHostWorkspace;

#[derive(Default)]
pub(super) struct SidebarTabOrders {
    /// Host id of the open workspace, whose live strip is authoritative.
    current: Option<String>,
    remembered: HashMap<String, HostStripOrder>,
}

impl SidebarTabOrders {
    pub(super) fn set_current(&mut self, workspace_id: &str) {
        if self.current.as_deref() != Some(workspace_id) {
            self.current = Some(workspace_id.to_owned());
        }
    }

    pub(super) fn known_ids(&self) -> HashSet<String> {
        self.remembered.keys().cloned().collect()
    }

    /// An order remembered from a live strip is newer than any file read.
    pub(super) fn add_saved(&mut self, saved: Vec<(String, HostStripOrder)>) {
        for (workspace_id, order) in saved {
            self.remembered.entry(workspace_id).or_insert(order);
        }
    }
}

/// Blocking file reads; call it off the UI thread.
pub(super) fn load_saved_tab_orders(
    store: &PreviewSessionStore,
    workspaces: &[RegisteredHostWorkspace],
    known: &HashSet<String>,
) -> Vec<(String, HostStripOrder)> {
    workspaces
        .iter()
        .filter(|workspace| !known.contains(&workspace.id))
        .filter_map(|workspace| {
            let root = dunce::canonicalize(&workspace.path).ok()?;
            let path = store.workbench_layout_path(&root).ok()?;
            let saved = SavedWorkbenchLayoutV1::load_from_path(&path).ok()??;
            Some((workspace.id.clone(), HostStripOrder::from_saved(&workspace.id, &saved)))
        })
        .collect()
}

impl Workbench {
    /// Host tabs of a pane in the order its strip shows them. Without a split
    /// the strip renders the shared order instead of the primary pane's.
    pub(super) fn strip_host_targets(&self, slot: PaneSlot) -> Vec<TerminalTabContextTarget> {
        let host = |id: &WorkbenchTabIdentity| match id {
            WorkbenchTabIdentity::Host(target) => Some(target.clone()),
            _ => None,
        };
        if slot == PaneSlot::Primary && !self.mixed_panes.has_secondary() {
            self.mixed_tabs.entries().iter().filter_map(|tab| host(&tab.identity)).collect()
        } else {
            self.mixed_panes.tabs_in(slot).iter().filter_map(host).collect()
        }
    }

    fn live_tab_order(&self, workspace_id: &str) -> HostStripOrder {
        let pane = |slot| {
            self.strip_host_targets(slot)
                .into_iter()
                .filter(|target| target.workspace_id() == workspace_id)
                .map(|target| HostStripTab {
                    tab_id: target.tab_id().to_owned(),
                    pinned: self.mixed_tabs.is_pinned(&WorkbenchTabIdentity::Host(target)),
                })
                .collect()
        };
        HostStripOrder {
            primary: pane(PaneSlot::Primary),
            secondary: pane(PaneSlot::Secondary),
            secondary_first: self.mixed_panes.secondary_first(),
        }
    }

    /// Call before a workspace switch clears the strip.
    pub(super) fn remember_departing_tab_order(&mut self) {
        let Some(workspace_id) = self.sidebar_tab_orders.current.take() else {
            return;
        };
        // An unrestored strip would replace the saved order with a wrong one.
        if self.mixed_layout_restore.is_none() {
            let order = self.live_tab_order(&workspace_id);
            self.sidebar_tab_orders.remembered.insert(workspace_id, order);
        }
    }

    pub(super) fn sort_sidebar_agents(&self, agents: &mut [native_sidebar_agent_icons::SidebarAgent]) {
        let Some(workspace_id) = agents.first().map(|agent| agent.1.clone()) else {
            return;
        };
        let is_current = self.sidebar_tab_orders.current.as_deref() == Some(workspace_id.as_str())
            && self.mixed_layout_restore.is_none();
        let order = if is_current {
            self.live_tab_order(&workspace_id)
        } else {
            self.sidebar_tab_orders.remembered.get(&workspace_id).cloned().unwrap_or_default()
        };
        let live: Vec<_> = agents.iter().map(|agent| agent.2.clone()).collect();
        let ranks = order.ranks(live.iter().map(String::as_str), |tab_id| {
            if is_current {
                return None;
            }
            self.host_pin_snapshots
                .get(&(workspace_id.clone(), tab_id.to_owned()))
                .map(|snapshot| snapshot.pinned)
        });
        agents.sort_by_key(|agent| ranks.get(agent.2.as_str()).copied().unwrap_or(usize::MAX));
    }
}
