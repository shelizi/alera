use gpui::{px, ListAlignment, ListOffset, ListState};
use std::rc::Rc;

/// Lightweight exact identity and height-affecting content; no widget tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LaneRow<K, L> {
    pub key: K,
    pub layout: L,
}

pub(super) struct MeasuredLane<K, L> {
    pub list: ListState,
    pub rows: Rc<Vec<LaneRow<K, L>>>,
}

impl<K: Eq, L: Eq> MeasuredLane<K, L> {
    pub fn new() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, px(64.)),
            rows: Rc::new(Vec::new()),
        }
    }

    /// Preserve measured rows outside the changed range, and follow the same
    /// exact card when its rank changes. At the top, show new top-priority
    /// cards immediately. A user filter change deliberately resets to top.
    pub fn reconcile(&mut self, next: Vec<LaneRow<K, L>>, reset: bool) {
        let old = self.rows.as_slice();
        if reset {
            self.list.reset(next.len());
            self.rows = Rc::new(next);
            return;
        }
        if old == next.as_slice() {
            return;
        }
        let prefix = old.iter().zip(&next).take_while(|(a, b)| a.key == b.key).count();
        let suffix = old[prefix..].iter().rev().zip(next[prefix..].iter().rev())
            .take_while(|(a, b)| a.key == b.key).count();
        let old_end = old.len() - suffix;
        let new_end = next.len() - suffix;
        let order_changed = prefix != old.len() || prefix != next.len();
        let anchor = self.list.logical_scroll_top();
        if order_changed {
            self.list.splice(prefix..old_end, new_end - prefix);
            if !next.is_empty() {
                let at_top = anchor.item_ix == 0 && anchor.offset_in_item == px(0.);
                let retained = old.get(anchor.item_ix).and_then(|row| {
                    next.iter().position(|candidate| candidate.key == row.key)
                });
                let index = if at_top { 0 } else {
                    retained.unwrap_or_else(|| anchor.item_ix.min(next.len() - 1))
                };
                self.list.scroll_to(ListOffset {
                    item_ix: index,
                    offset_in_item: if !at_top && retained.is_some() { anchor.offset_in_item } else { px(0.) },
                });
            } else {
                self.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
            }
        }
        // Only retained rows whose height-affecting content changed need to
        // be measured again. Spliced rows are already unmeasured.
        for index in 0..prefix {
            if old[index].layout != next[index].layout {
                self.list.remeasure_items(index..index + 1);
            }
        }
        for offset in 0..suffix {
            let new_index = new_end + offset;
            if old[old_end + offset].layout != next[new_index].layout {
                self.list.remeasure_items(new_index..new_index + 1);
            }
        }
        self.rows = Rc::new(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows(ids: &[u32]) -> Vec<LaneRow<u32, u32>> {
        ids.iter().map(|&key| LaneRow { key, layout: key }).collect()
    }

    #[test]
    fn reorders_keep_reading_anchor_but_top_follows_priority() {
        let mut lane = MeasuredLane::new();
        lane.reconcile(rows(&[1, 2, 3, 4, 5]), true);
        let old_snapshot = lane.rows.clone();
        lane.reconcile(rows(&[1, 2, 3, 4, 5]), false);
        assert!(Rc::ptr_eq(&old_snapshot, &lane.rows));
        lane.list.scroll_to(ListOffset { item_ix: 2, offset_in_item: px(11.) });
        lane.reconcile(rows(&[5, 1, 2, 4, 3]), false);
        assert_eq!(lane.list.item_count(), 5);
        assert_eq!(lane.list.logical_scroll_top().item_ix, 4);
        assert_eq!(lane.list.logical_scroll_top().offset_in_item, px(11.));
        assert_eq!(lane.rows[4].key, 3);
        assert!(!Rc::ptr_eq(&old_snapshot, &lane.rows));
        lane.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
        lane.reconcile(rows(&[4, 5, 1, 2, 3]), false);
        assert_eq!(lane.list.logical_scroll_top().item_ix, 0);
        assert_eq!(lane.rows[0].key, 4);
    }

    #[test]
    fn removal_and_filter_shrink_never_leave_stale_indices() {
        let mut lane = MeasuredLane::new();
        lane.reconcile(rows(&[1, 2, 3, 4]), true);
        lane.list.scroll_to(ListOffset { item_ix: 3, offset_in_item: px(5.) });
        lane.reconcile(rows(&[1, 2]), false);
        assert_eq!(lane.list.item_count(), 2);
        assert_eq!(lane.list.logical_scroll_top().item_ix, 1);
        assert_eq!(lane.list.logical_scroll_top().offset_in_item, px(0.));
        lane.reconcile(rows(&[2]), true);
        assert_eq!(lane.list.logical_scroll_top().item_ix, 0);
        lane.reconcile(Vec::new(), false);
        assert_eq!(lane.list.item_count(), 0);
        lane.reconcile(rows(&[9]), false);
        assert_eq!(lane.list.logical_scroll_top().item_ix, 0);
        assert_eq!(lane.rows[0].key, 9);
    }

    #[test]
    fn content_change_keeps_same_identity_and_logical_offset() {
        let mut lane = MeasuredLane::new();
        lane.reconcile(rows(&[1, 2, 3]), true);
        lane.list.scroll_to(ListOffset { item_ix: 1, offset_in_item: px(7.) });
        let mut updated = rows(&[1, 2, 3]);
        updated[1].layout = 99;
        lane.reconcile(updated, false);
        assert_eq!(lane.list.logical_scroll_top().item_ix, 1);
        assert_eq!(lane.list.logical_scroll_top().offset_in_item, px(7.));
        assert_eq!(lane.rows[1].layout, 99);
    }
}
