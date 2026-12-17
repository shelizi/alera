//! Single-flight, latest-wins committed preview scheduling.
use crate::git_branch_compare::BranchFileComparison;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone)]
pub struct CommittedPreviewRequest {
    pub generation: u64,
    pub ticket: u64,
    pub root: PathBuf,
    pub snapshot: Arc<BranchFileComparison>,
    pub index: usize,
    pub all_files: bool,
    pub center: bool,
    pub original: bool,
    pub full: bool,
    pub page: Option<usize>,
    search_page: bool,
    pub change_ordinal: Option<usize>,
    cancel: Arc<AtomicBool>,
}

impl CommittedPreviewRequest {
    pub fn new(
        generation: u64,
        ticket: u64,
        root: PathBuf,
        snapshot: Arc<BranchFileComparison>,
        index: usize,
        center: bool,
        original: bool,
    ) -> Self {
        Self {
            generation,
            ticket,
            root,
            snapshot,
            index,
            all_files: false,
            center,
            original,
            full: false,
            page: None,
            search_page: false,
            change_ordinal: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn new_all(
        generation: u64,
        ticket: u64,
        root: PathBuf,
        snapshot: Arc<BranchFileComparison>,
        center: bool,
    ) -> Self {
        Self {
            generation,
            ticket,
            root,
            snapshot,
            index: 0,
            all_files: true,
            center,
            original: false,
            full: false,
            page: None,
            search_page: false,
            change_ordinal: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn with_full(mut self, full: bool) -> Self {
        self.full = self.center && !self.original && !self.all_files && full;
        self
    }

    pub fn with_page(mut self, page: usize) -> Self {
        if self.center && !self.original && !self.all_files {
            self.full = true;
            self.page = Some(page);
        }
        self
    }

    pub fn for_search_page(mut self) -> Self {
        self.search_page = self.page.is_some();
        self
    }

    pub fn for_change_page(mut self, ordinal: usize) -> Self {
        self.change_ordinal = self.page.map(|_| ordinal);
        self.search_page = false;
        self
    }

    pub fn is_search_page(&self) -> bool {
        self.search_page
    }

    pub fn cancellation(&self) -> &AtomicBool {
        &self.cancel
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.cancelled() {
            Err("Committed preview cancelled".into())
        } else {
            Ok(())
        }
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    fn same_worker(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.cancel, &other.cancel)
    }

    fn matches(
        &self,
        generation: u64,
        ticket: u64,
        snapshot: &Arc<BranchFileComparison>,
        index: usize,
        all_files: bool,
        center: bool,
        original: bool,
    ) -> bool {
        !self.cancelled()
            && self.generation == generation
            && self.ticket == ticket
            && Arc::ptr_eq(&self.snapshot, snapshot)
            && self.all_files == all_files
            && (all_files || self.index == index)
            && self.center == center
            && self.original == original
    }
}

/// Exactly one worker may own the execution slot, even after cancellation.
/// Only the newest request waits. A cancelled worker must acknowledge its
/// exit before the next one starts, so blocking Git calls cannot pile up.
#[derive(Default)]
pub struct CommittedPreviewQueue {
    running: Option<CommittedPreviewRequest>,
    pending: Option<CommittedPreviewRequest>,
}

impl CommittedPreviewQueue {
    pub fn contains(
        &self,
        generation: u64,
        ticket: u64,
        snapshot: &Arc<BranchFileComparison>,
        index: usize,
        center: bool,
        original: bool,
    ) -> bool {
        self.running
            .iter()
            .chain(self.pending.iter())
            .any(|request| request.matches(generation, ticket, snapshot, index, false, center, original))
    }

    pub fn contains_all(
        &self,
        generation: u64,
        ticket: u64,
        snapshot: &Arc<BranchFileComparison>,
        center: bool,
    ) -> bool {
        self.running
            .iter()
            .chain(self.pending.iter())
            .any(|request| request.matches(generation, ticket, snapshot, 0, true, center, false))
    }

    /// Explicit page navigation owns the viewport until its worker finishes.
    pub fn manual_page_pending(&self, ticket: u64) -> bool {
        self.running.iter().chain(self.pending.iter()).any(|request|
            !request.cancelled() && request.ticket == ticket && request.page.is_some() && !request.is_search_page())
    }

    pub fn cancel(&mut self) {
        if let Some(running) = &self.running {
            running.cancel();
        }
        if let Some(pending) = self.pending.take() {
            pending.cancel();
        }
    }

    /// A newer find intent must not commit an obsolete automatic page jump.
    /// Explicit paging and unrelated file previews are left alone.
    pub fn cancel_search_page_except(&mut self, ticket: u64, target: Option<usize>) -> bool {
        let obsolete = |request: &CommittedPreviewRequest| {
            !request.cancelled() && request.ticket == ticket && request.search_page
                && (target.is_none() || request.page != target)
        };
        let mut changed = false;
        if let Some(running) = self.running.as_ref().filter(|request| obsolete(request)) {
            running.cancel();
            changed = true;
        }
        if self.pending.as_ref().is_some_and(obsolete) {
            self.pending.take().expect("pending").cancel();
            changed = true;
        }
        changed
    }

    pub fn enqueue(&mut self, request: CommittedPreviewRequest) -> Option<CommittedPreviewRequest> {
        self.cancel();
        self.pending = Some(request);
        self.start_next()
    }

    pub fn start_next(&mut self) -> Option<CommittedPreviewRequest> {
        if self.running.is_some() {
            return None;
        }
        let request = self.pending.take()?;
        if request.cancelled() {
            return None;
        }
        self.running = Some(request.clone());
        Some(request)
    }

    /// Only the actual running worker may release the slot. A late or
    /// duplicated completion cannot retire an unrelated worker.
    pub fn finish(&mut self, request: &CommittedPreviewRequest) -> bool {
        if !self
            .running
            .as_ref()
            .is_some_and(|running| running.same_worker(request))
        {
            return false;
        }
        self.running = None;
        true
    }
}

impl Drop for CommittedPreviewQueue {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_branch_compare::{CompareDirection, ComparedFile, ComparisonBasis};

    #[test]
    fn manual_difference_page_retains_priority_over_obsolete_search_jump() {
        let snapshot = snapshot();
        let mut queue = CommittedPreviewQueue::default();
        let search = queue.enqueue(request(&snapshot, 1, 10, 0).with_page(3).for_search_page()).unwrap();
        assert!(!queue.manual_page_pending(10));
        assert!(queue.cancel_search_page_except(10, None));
        assert!(search.cancelled());
        let manual = request(&snapshot, 1, 10, 0).with_page(4).for_change_page(7);
        assert!(queue.enqueue(manual.clone()).is_none());
        assert!(queue.manual_page_pending(10));
        assert!(!queue.manual_page_pending(11));
        assert!(!queue.cancel_search_page_except(10, Some(3)));
        assert!(queue.finish(&search));
        let running = queue.start_next().unwrap();
        assert_eq!(running.page, Some(4));
        assert_eq!(running.change_ordinal, Some(7));
        assert!(!running.is_search_page() && !running.cancelled());
        assert!(queue.manual_page_pending(10));
        assert!(queue.finish(&running));
        assert!(!queue.manual_page_pending(10));
    }

    fn snapshot() -> Arc<BranchFileComparison> {
        Arc::new(BranchFileComparison {
            current_branch: "main".into(),
            selected_branch: "topic".into(),
            direction: CompareDirection::CurrentToSelected,
            basis: ComparisonBasis::BranchTips,
            merge_base_oid: "base".into(),
            source_oid: "source".into(),
            source_branch: "main".into(),
            target_oid: "target".into(),
            target_branch: "topic".into(),
            ahead: 1,
            behind: 0,
            files: (0..256)
                .map(|index| ComparedFile {
                    old_path: Some(format!("file-{index}").into()),
                    new_path: Some(format!("file-{index}").into()),
                    status: "M",
                })
                .collect(),
        })
    }

    fn request(
        snap: &Arc<BranchFileComparison>,
        generation: u64,
        ticket: u64,
        index: usize,
    ) -> CommittedPreviewRequest {
        CommittedPreviewRequest::new(
            generation,
            ticket,
            PathBuf::from("fixture"),
            snap.clone(),
            index,
            true,
            false,
        )
    }

    #[test]
    fn burst_keeps_first_running_and_only_latest_pending() {
        let snap = snapshot();
        let mut queue = CommittedPreviewQueue::default();
        let first = queue.enqueue(request(&snap, 1, 1, 0)).unwrap();
        let mut previous = None::<CommittedPreviewRequest>;
        for index in 1..128 {
            let next = request(&snap, 1, index as u64 + 1, index);
            assert!(queue.enqueue(next.clone()).is_none());
            if let Some(previous) = previous.replace(next) {
                assert!(previous.cancelled());
            }
            assert!(queue.start_next().is_none());
        }
        assert!(first.cancelled());
        assert!(first.check().is_err());
        assert!(queue.finish(&first));
        let latest = queue.start_next().unwrap();
        assert_eq!((latest.ticket, latest.index), (128, 127));
        assert!(!latest.cancelled());
        assert!(!queue.finish(&first));
        assert!(queue.start_next().is_none());
        assert!(queue.finish(&latest));
        assert!(queue.start_next().is_none());
    }

    #[test]
    fn duplicate_checks_use_ticket_snapshot_and_preview_kind() {
        let snap = snapshot();
        let mut queue = CommittedPreviewQueue::default();
        let first = queue.enqueue(request(&snap, 1, 1, 0)).unwrap();
        assert!(queue.contains(1, 1, &snap, 0, true, false));
        assert!(!queue.contains(1, 2, &snap, 0, true, false));
        assert!(!queue.contains(1, 1, &snap, 0, false, false));
        assert!(!queue.contains(1, 1, &snap, 0, true, true));
        let refreshed = Arc::new((*snap).clone());
        assert!(!queue.contains(1, 1, &refreshed, 0, true, false));
        assert!(queue.enqueue(request(&snap, 1, 2, 1)).is_none());
        assert!(!queue.contains(1, 1, &snap, 0, true, false));
        assert!(queue.contains(1, 2, &snap, 1, true, false));
        assert!(queue.enqueue(request(&snap, 1, 3, 0)).is_none());
        assert!(queue.contains(1, 3, &snap, 0, true, false));
        assert!(queue.finish(&first));
        let latest = queue.start_next().unwrap();
        assert_eq!(latest.ticket, 3);
        assert!(latest.check().is_ok());
    }

    #[test]
    fn cancelled_worker_holds_slot_across_workspace_switch_and_close() {
        let snap = snapshot();
        let mut queue = CommittedPreviewQueue::default();
        let first = queue.enqueue(request(&snap, 1, 1, 0)).unwrap();
        let waiting = request(&snap, 1, 2, 1);
        assert!(queue.enqueue(waiting.clone()).is_none());
        queue.cancel();
        assert!(first.cancelled() && waiting.cancelled());
        let fresh = Arc::new((*snap).clone());
        assert!(queue.enqueue(request(&fresh, 2, 3, 0)).is_none());
        assert!(!queue.finish(&waiting));
        assert!(queue.finish(&first));
        let next = queue.start_next().unwrap();
        assert_eq!(next.generation, 2);
        assert!(!next.cancelled());
        queue.cancel();
        assert!(next.cancelled());
        assert!(queue.finish(&next));
        assert!(queue.start_next().is_none());
    }

    #[test]
    fn drop_cancels_running_and_pending_requests() {
        let snap = snapshot();
        let mut queue = CommittedPreviewQueue::default();
        let first = queue.enqueue(request(&snap, 1, 1, 0)).unwrap();
        let pending = request(&snap, 1, 2, 1);
        assert!(queue.enqueue(pending.clone()).is_none());
        drop(queue);
        assert!(first.cancelled() && pending.cancelled());
    }

    #[test]
    fn changing_find_target_cancels_only_obsolete_automatic_pages() {
        let snap = snapshot();
        let mut queue = CommittedPreviewQueue::default();
        let first = queue.enqueue(request(&snap, 1, 8, 0).with_page(2).for_search_page()).unwrap();
        assert!(!queue.cancel_search_page_except(8, Some(2)));
        assert!(!queue.cancel_search_page_except(9, None));
        assert!(queue.cancel_search_page_except(8, Some(4)));
        assert!(first.cancelled());
        assert!(!queue.cancel_search_page_except(8, None));
        let pending = request(&snap, 1, 8, 0).with_page(4).for_search_page();
        assert!(queue.enqueue(pending.clone()).is_none());
        assert!(queue.cancel_search_page_except(8, None));
        assert!(pending.cancelled());
        assert!(queue.finish(&first));
        assert!(queue.start_next().is_none());
        let manual = queue.enqueue(request(&snap, 1, 8, 0).with_page(5)).unwrap();
        assert!(!queue.cancel_search_page_except(8, None));
        assert!(!manual.cancelled());
        assert!(queue.finish(&manual));
    }

}
