//! Presentation metadata for a temporarily independent editable tab.
//! The live EditorSession is moved, not reconstructed from this metadata.
use crate::editor_tabs::MAX_EDITOR_TABS;
use crate::workbench_panes::{PaneSlot, WorkbenchPaneLayout};
use crate::workbench_tabs::{WorkbenchTabIdentity, WorkbenchTabs};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetachedEditorPlacement {
    pub ticket: u64,
    pub workspace_generation: u64,
    pub editor_epoch: u64,
    pub instance: u64,
    pub origin: PaneSlot,
    pub pinned: bool,
    next: Option<WorkbenchTabIdentity>,
    previous: Option<WorkbenchTabIdentity>,
}

impl DetachedEditorPlacement {
    pub fn capture(
        ticket: u64,
        generation: u64,
        id: &WorkbenchTabIdentity,
        tabs: &WorkbenchTabs,
        panes: &WorkbenchPaneLayout,
    ) -> Option<Self> {
        let WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        } = id
        else {
            return None;
        };
        if !tabs.contains(id) {
            return None;
        }
        let origin = [PaneSlot::Primary, PaneSlot::Secondary]
            .into_iter()
            .find(|pane| panes.tabs_in(*pane).contains(id))?;
        let order = panes.tabs_in(origin);
        let index = order.iter().position(|tab| tab == id)?;
        Some(Self {
            ticket,
            workspace_generation: generation,
            editor_epoch: *editor_epoch,
            instance: *instance,
            origin,
            pinned: tabs.is_pinned(id),
            next: order.get(index + 1).cloned(),
            previous: index.checked_sub(1).and_then(|i| order.get(i)).cloned(),
        })
    }

    pub fn identity(&self) -> WorkbenchTabIdentity {
        WorkbenchTabIdentity::Editor {
            editor_epoch: self.editor_epoch,
            instance: self.instance,
        }
    }

    pub fn matches(&self, generation: u64, epoch: u64, instance: u64) -> bool {
        (self.workspace_generation, self.editor_epoch, self.instance)
            == (generation, epoch, instance)
    }

    /// Reserve one slot while detached. Prefer the original surviving pane,
    /// fall back to Primary when its old split collapsed, and only recreate
    /// Secondary when necessary to preserve a full Primary's live buffers.
    pub fn return_destination(
        &self,
        secondary_exists: bool,
        primary_count: usize,
        secondary_count: usize,
    ) -> Option<PaneSlot> {
        let preferred = if self.origin == PaneSlot::Secondary && secondary_exists {
            PaneSlot::Secondary
        } else {
            PaneSlot::Primary
        };
        let other = if preferred == PaneSlot::Primary {
            PaneSlot::Secondary
        } else {
            PaneSlot::Primary
        };
        [preferred, other].into_iter().find(|pane| {
            (match pane {
                PaneSlot::Primary => primary_count,
                PaneSlot::Secondary => secondary_count,
            }) < MAX_EDITOR_TABS
        })
    }

    pub fn restore_order(
        &self,
        generation: u64,
        epoch: u64,
        destination: PaneSlot,
        tabs: &mut WorkbenchTabs,
        panes: &mut WorkbenchPaneLayout,
    ) -> bool {
        let id = self.identity();
        if !self.matches(generation, epoch, self.instance) || !tabs.contains(&id) {
            return false;
        }
        if !panes.tabs_in(destination).contains(&id) {
            panes.move_to(&id, destination);
        }
        if let Some(next) = self
            .next
            .as_ref()
            .filter(|next| panes.tabs_in(destination).contains(next))
        {
            panes.reorder_within(&id, next);
            tabs.move_to(&id, next);
        } else if let Some(previous) = self
            .previous
            .as_ref()
            .filter(|previous| panes.tabs_in(destination).contains(previous))
        {
            let after = panes
                .tabs_in(destination)
                .iter()
                .position(|item| item == previous)
                .and_then(|index| panes.tabs_in(destination).get(index + 1))
                .cloned();
            if let Some(after) = after.as_ref().filter(|item| *item != &id) {
                panes.reorder_within(&id, after);
                tabs.move_to(&id, after);
            } else if after.is_none() {
                panes.move_to_end(&id, destination);
                tabs.move_to_end(&id);
            }
        }
        tabs.set_pinned(&id, self.pinned);
        tabs.select(&id);
        panes.activate(&id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::EditorDraftStore;
    use crate::editor_tabs::EditorTabs;
    use crate::workbench_tabs::{WorkbenchTab, WorkbenchTabKind};

    fn tab(instance: u64) -> WorkbenchTab {
        WorkbenchTab {
            outside_path: None,
            identity: WorkbenchTabIdentity::Editor {
                editor_epoch: 5,
                instance,
            },
            kind: WorkbenchTabKind::Editor,
            title: format!("File {instance}"),
            dirty: true,
            running: true,
            agent_state: None,
            interrupted: false,
        }
    }

    #[test]
    fn independent_tab_roundtrip_retains_dirty_selection_and_both_history_stacks() {
        let root = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let path = root.path().join("data.txt");
        std::fs::write(&path, "original\n").unwrap();
        let mut source = EditorTabs::new(Some(EditorDraftStore::new(state.path())));
        source.open_file(root.path(), &path).unwrap();
        let instance = source.tab_instance_at(0).unwrap();
        let doc = source.document_mut().unwrap();
        doc.replace(None, "alpha").unwrap();
        doc.replace(None, "beta").unwrap();
        doc.undo();
        doc.set_selection(0..3).unwrap();
        let expected = (
            doc.content().to_owned(),
            doc.selection(),
            doc.cursor(),
            doc.history_depth(),
        );
        let mut child = EditorTabs::new(None);
        child.set_capacity(1);
        child
            .insert_from_pane(source.take_for_pane(instance).unwrap())
            .unwrap();
        let doc = child.document().unwrap();
        assert_eq!(
            (
                doc.content().to_owned(),
                doc.selection(),
                doc.cursor(),
                doc.history_depth()
            ),
            expected
        );
        assert!(doc.is_dirty());
        assert_eq!(child.tab_instance_at(0), Some(instance));
        source
            .insert_from_pane(child.take_for_pane(instance).unwrap())
            .unwrap();
        let doc = source.document().unwrap();
        assert_eq!(
            (
                doc.content().to_owned(),
                doc.selection(),
                doc.cursor(),
                doc.history_depth()
            ),
            expected
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), "original\n");
        assert!(child.is_empty());
        source.document_mut().unwrap().redo();
        assert!(source.document().unwrap().content().ends_with("alphabeta"));
    }

    #[test]
    fn redock_restores_pinned_neighbor_order_and_rejects_stale_epochs() {
        let entries = vec![tab(1), tab(2), tab(3)];
        let ids = entries
            .iter()
            .map(|tab| tab.identity.clone())
            .collect::<Vec<_>>();
        let mut tabs = WorkbenchTabs::for_workspace(7);
        tabs.reconcile(7, entries.clone(), None);
        tabs.set_pinned(&ids[1], true);
        let mut panes = WorkbenchPaneLayout::new();
        panes.reconcile(&ids);
        let detached = DetachedEditorPlacement::capture(10, 7, &ids[1], &tabs, &panes).unwrap();
        tabs.reconcile(7, vec![entries[0].clone(), entries[2].clone()], None);
        panes.reconcile(&[ids[0].clone(), ids[2].clone()]);
        tabs.reconcile(7, entries, None);
        panes.reconcile(&ids);
        assert!(!detached.restore_order(8, 5, PaneSlot::Primary, &mut tabs, &mut panes));
        assert!(!detached.restore_order(7, 6, PaneSlot::Primary, &mut tabs, &mut panes));
        assert!(detached.restore_order(7, 5, PaneSlot::Primary, &mut tabs, &mut panes));
        assert_eq!(panes.tabs_in(PaneSlot::Primary), &ids);
        assert!(tabs.is_pinned(&ids[1]));
        assert_eq!(panes.active_in(PaneSlot::Primary), Some(&ids[1]));
    }

    #[test]
    fn return_destination_never_drops_a_full_pane_or_reopens_unneeded_split() {
        let entries = vec![tab(1), tab(2)];
        let ids = entries
            .iter()
            .map(|tab| tab.identity.clone())
            .collect::<Vec<_>>();
        let mut tabs = WorkbenchTabs::for_workspace(7);
        tabs.reconcile(7, entries, None);
        let mut panes = WorkbenchPaneLayout::new();
        panes.reconcile(&ids);
        panes.move_to(&ids[1], PaneSlot::Secondary);
        let detached = DetachedEditorPlacement::capture(10, 7, &ids[1], &tabs, &panes).unwrap();
        assert_eq!(
            detached.return_destination(true, 2, 2),
            Some(PaneSlot::Secondary)
        );
        assert_eq!(
            detached.return_destination(false, 2, 0),
            Some(PaneSlot::Primary)
        );
        assert_eq!(
            detached.return_destination(false, MAX_EDITOR_TABS, 0),
            Some(PaneSlot::Secondary)
        );
        assert_eq!(
            detached.return_destination(true, MAX_EDITOR_TABS, MAX_EDITOR_TABS),
            None
        );
    }
}
