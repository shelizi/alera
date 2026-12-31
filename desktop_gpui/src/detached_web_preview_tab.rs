//! Pane and strip placement retained while a persisted preview owns a child window.
use alera_gpui_desktop::workbench_panes::{PaneSlot, WorkbenchPaneLayout};
use alera_gpui_desktop::workbench_tabs::{WorkbenchTabIdentity, WorkbenchTabs};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetachedWebPreviewPlacement {
    pub ticket: u64,
    pub workspace_generation: u64,
    pub id: String,
    pub origin: PaneSlot,
    pub was_active: bool,
    pub pinned: bool,
    previous: Option<WorkbenchTabIdentity>,
    next: Option<WorkbenchTabIdentity>,
}

impl DetachedWebPreviewPlacement {
    pub fn capture(
        ticket: u64,
        workspace_generation: u64,
        id: &str,
        tabs: &WorkbenchTabs,
        panes: &WorkbenchPaneLayout,
    ) -> Option<Self> {
        let identity = WorkbenchTabIdentity::WebPreview(id.to_owned());
        if !tabs.contains(&identity) {
            return None;
        }
        let origin = [PaneSlot::Primary, PaneSlot::Secondary]
            .into_iter()
            .find(|slot| panes.tabs_in(*slot).contains(&identity))?;
        let order = panes.tabs_in(origin);
        let index = order.iter().position(|tab| tab == &identity)?;
        Some(Self {
            ticket,
            workspace_generation,
            id: id.to_owned(),
            origin,
            was_active: panes.active_in(origin) == Some(&identity),
            pinned: tabs.is_pinned(&identity),
            previous: index.checked_sub(1).and_then(|i| order.get(i)).cloned(),
            next: order.get(index + 1).cloned(),
        })
    }

    pub fn identity(&self) -> WorkbenchTabIdentity {
        WorkbenchTabIdentity::WebPreview(self.id.clone())
    }

    pub fn restore(
        &self,
        workspace_generation: u64,
        tabs: &mut WorkbenchTabs,
        panes: &mut WorkbenchPaneLayout,
    ) -> bool {
        let identity = self.identity();
        if self.workspace_generation != workspace_generation || !tabs.contains(&identity) {
            return false;
        }
        if !panes.tabs_in(self.origin).contains(&identity) {
            let _ = panes.move_to(&identity, self.origin);
        }
        if let Some(next) = self
            .next
            .as_ref()
            .filter(|next| panes.tabs_in(self.origin).contains(next))
        {
            panes.reorder_within(&identity, next);
            tabs.move_to(&identity, next);
        } else if let Some(previous) = self
            .previous
            .as_ref()
            .filter(|previous| panes.tabs_in(self.origin).contains(previous))
        {
            let after = panes
                .tabs_in(self.origin)
                .iter()
                .position(|item| item == previous)
                .and_then(|index| panes.tabs_in(self.origin).get(index + 1))
                .cloned();
            if let Some(after) = after.as_ref().filter(|item| *item != &identity) {
                panes.reorder_within(&identity, after);
                tabs.move_to(&identity, after);
            } else if after.is_none() {
                panes.move_to_end(&identity, self.origin);
                tabs.move_to_end(&identity);
            }
        }
        tabs.set_pinned(&identity, self.pinned);
        if self.was_active {
            tabs.select(&identity);
            panes.activate(&identity);
            panes.focus_pane(self.origin);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_gpui_desktop::workbench_tabs::{WorkbenchTab, WorkbenchTabKind};

    fn tab(id: WorkbenchTabIdentity) -> WorkbenchTab {
        WorkbenchTab {
            outside_path: None,
            title: match &id {
                WorkbenchTabIdentity::WebPreview(id) => id.clone(),
                _ => format!("{id:?}"),
            },
            identity: id,
            kind: WorkbenchTabKind::WebPreview,
            dirty: false,
            running: true,
            agent_state: None,
            interrupted: false,
        }
    }

    #[test]
    fn detached_preview_restores_its_split_order_pin_and_active_state() {
        let first = WorkbenchTabIdentity::WebPreview("first".into());
        let id = WorkbenchTabIdentity::WebPreview("detached".into());
        let last = WorkbenchTabIdentity::WebPreview("last".into());
        let mut panes = WorkbenchPaneLayout::new();
        panes.reconcile(&[first.clone(), id.clone(), last.clone()]);
        panes.move_to(&first, PaneSlot::Secondary);
        panes.move_to(&id, PaneSlot::Secondary);
        panes.move_to(&last, PaneSlot::Secondary);
        panes.activate(&id);
        let mut tabs = WorkbenchTabs::for_workspace(7);
        tabs.reconcile(
            7,
            vec![tab(first.clone()), tab(id.clone()), tab(last.clone())],
            Some(id.clone()),
        );
        tabs.set_pinned(&id, true);
        let placement =
            DetachedWebPreviewPlacement::capture(3, 7, "detached", &tabs, &panes).unwrap();

        panes.reconcile(&[first.clone(), last.clone()]);
        tabs.reconcile(
            7,
            vec![tab(first.clone()), tab(last.clone())],
            Some(first.clone()),
        );
        panes.reconcile(&[first.clone(), id.clone(), last.clone()]);
        tabs.reconcile(7, vec![tab(first.clone()), tab(id.clone()), tab(last.clone())], None);

        assert!(placement.restore(7, &mut tabs, &mut panes));
        assert_eq!(panes.active_in(PaneSlot::Secondary), Some(&id));
        assert_eq!(
            panes.tabs_in(PaneSlot::Secondary),
            &[first, id.clone(), last]
        );
        assert!(tabs.is_pinned(&id));
        assert_eq!(tabs.active(), Some(&id));
    }
}
