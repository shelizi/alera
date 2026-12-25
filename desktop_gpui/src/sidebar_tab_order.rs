//! Makes the agents below a sidebar workspace follow that workspace's tab
//! strip. The Host lists sessions from a hash map, so its order means nothing.
use crate::workbench_layout_store::{SavedWorkbenchHostTab, SavedWorkbenchLayoutV1};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostStripTab {
    pub tab_id: String,
    pub pinned: bool,
}

/// The Host tabs of one workspace as its panes arrange them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostStripOrder {
    pub primary: Vec<HostStripTab>,
    pub secondary: Vec<HostStripTab>,
    pub secondary_first: bool,
}

impl HostStripOrder {
    /// A strip can show another workspace's terminal; only `workspace_id`'s
    /// own tabs say anything about its sidebar row.
    pub fn from_saved(workspace_id: &str, saved: &SavedWorkbenchLayoutV1) -> Self {
        let pane = |hosts: &[SavedWorkbenchHostTab]| {
            hosts
                .iter()
                .filter(|host| host.workspace_id == workspace_id)
                .map(|host| HostStripTab {
                    tab_id: host.tab_id.clone(),
                    pinned: saved.pinned_hosts.contains(host),
                })
                .collect()
        };
        Self {
            primary: pane(&saved.primary_hosts),
            secondary: pane(&saved.secondary_hosts),
            secondary_first: saved.secondary_first,
        }
    }

    /// Position of every live tab. A tab the strip does not know yet joins the
    /// end of the primary pane, where opening the workspace would put it.
    /// `pinned` is the Host's current answer and outranks the recorded one.
    pub fn ranks<'a>(
        &'a self,
        live: impl IntoIterator<Item = &'a str>,
        pinned: impl Fn(&str) -> Option<bool>,
    ) -> HashMap<&'a str, usize> {
        let known = |pane: &'a [HostStripTab]| {
            pane.iter().map(|tab| (tab.tab_id.as_str(), tab.pinned)).collect::<Vec<_>>()
        };
        let mut primary = known(&self.primary);
        let secondary = known(&self.secondary);
        let mut seen: HashSet<_> = primary.iter().chain(&secondary).map(|(id, _)| *id).collect();
        primary.extend(live.into_iter().filter(|id| seen.insert(*id)).map(|id| (id, false)));
        let panes = if self.secondary_first { [secondary, primary] } else { [primary, secondary] };
        let mut ranks = HashMap::new();
        for pane in panes {
            // Each strip shows its pinned tabs ahead of the others.
            let (first, rest): (Vec<_>, Vec<_>) = pane
                .into_iter()
                .partition(|(id, recorded)| pinned(id).unwrap_or(*recorded));
            for (id, _) in first.into_iter().chain(rest) {
                let next = ranks.len();
                ranks.entry(id).or_insert(next);
            }
        }
        ranks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(ids: &[&str]) -> Vec<HostStripTab> {
        ids.iter().map(|id| HostStripTab { tab_id: (*id).into(), pinned: false }).collect()
    }

    fn sorted<'a>(
        order: &'a HostStripOrder,
        live: &[&'a str],
        pinned: impl Fn(&str) -> Option<bool>,
    ) -> Vec<&'a str> {
        let ranks = order.ranks(live.iter().copied(), pinned);
        let mut live = live.to_vec();
        live.sort_by_key(|id| ranks[id]);
        live
    }

    #[test]
    fn agents_follow_the_strip_and_new_tabs_join_the_primary_pane() {
        let mut order = HostStripOrder {
            primary: tabs(&["c", "a"]),
            secondary: tabs(&["b"]),
            secondary_first: false,
        };
        let live = ["a", "b", "new", "c"];
        assert_eq!(sorted(&order, &live, |_| None), ["c", "a", "new", "b"]);
        order.secondary_first = true;
        assert_eq!(sorted(&order, &live, |_| None), ["b", "c", "a", "new"]);
        assert_eq!(sorted(&HostStripOrder::default(), &live, |_| None), live);
    }

    #[test]
    fn pinned_tabs_lead_their_own_pane_and_the_host_answer_wins() {
        let mut order = HostStripOrder {
            primary: tabs(&["a", "b"]),
            secondary: tabs(&["c", "d"]),
            secondary_first: false,
        };
        order.primary[1].pinned = true;
        let live = ["a", "b", "c", "d"];
        assert_eq!(sorted(&order, &live, |_| None), ["b", "a", "c", "d"]);
        let host = |id: &str| Some(id == "d");
        assert_eq!(sorted(&order, &live, host), ["a", "b", "d", "c"]);
    }

    #[test]
    fn saved_layout_ignores_tabs_of_other_workspaces() {
        let host = |workspace: &str, tab: &str| SavedWorkbenchHostTab::new("pty", workspace, tab);
        let empty = r#"{"version":1,"split_enabled":false,"axis":"horizontal","focused_pane":"primary","primary_editors":[],"secondary_editors":[],"primary_active_editor":null,"secondary_active_editor":null}"#;
        let mut saved = SavedWorkbenchLayoutV1::from_json(empty).unwrap();
        saved.primary_hosts = vec![host("ws", "b"), host("other", "x"), host("ws", "a")];
        saved.pinned_hosts = vec![host("ws", "a")];
        let order = HostStripOrder::from_saved("ws", &saved);
        assert_eq!(sorted(&order, &["b", "a"], |_| None), ["a", "b"]);
        assert_eq!(order.primary.len(), 2);
    }
}
