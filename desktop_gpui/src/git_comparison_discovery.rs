//! Bound the expensive changed-file discovery shared by Graph and Source
//! Control to a single running job plus the latest pending selection.
use crate::git_branch_compare::{
    compare_branch_discovery, compare_commit_discovery, compare_commit_range_discovery, range_comparison_root,
    BranchFileComparison, CompareDirection,
};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComparisonIntent {
    Commit(String),
    CommitRange {base:String,head:String},
    Branch {
        selected: String,
        direction: CompareDirection,
        center: bool,
    },
}

impl ComparisonIntent {
    pub fn center(&self) -> bool {
        match self {
            Self::Commit(_) | Self::CommitRange{..} => true,
            Self::Branch { center, .. } => *center,
        }
    }
}

#[derive(Clone)]
pub struct DiscoveryRequest {
    pub generation: u64,
    pub ticket: u64,
    workspace: PathBuf,
    scope: Option<String>,
    pub intent: ComparisonIntent,
    cancel: Arc<AtomicBool>,
}

impl DiscoveryRequest {
    pub fn new(
        generation: u64,
        ticket: u64,
        workspace: PathBuf,
        scope: Option<String>,
        intent: ComparisonIntent,
    ) -> Self {
        Self {
            generation,
            ticket,
            workspace,
            scope,
            intent,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn load(&self) -> Result<(PathBuf, BranchFileComparison), String> {
        let check = || {
            if self.cancelled() {
                Err("Git comparison discovery cancelled".to_owned())
            } else {
                Ok(())
            }
        };
        check()?;
        let root = if self.intent.center() {
            range_comparison_root(&self.workspace, self.scope.as_deref())?
        } else {
            self.workspace.clone()
        };
        check()?;
        let snapshot = match &self.intent {
            ComparisonIntent::Commit(oid) => {
                compare_commit_discovery(&root, oid, || self.cancelled())
            }
            ComparisonIntent::CommitRange{base,head}=>compare_commit_range_discovery(&root,base,head,||self.cancelled()),
            ComparisonIntent::Branch {
                selected,
                direction,
                center,
            } => {
                compare_branch_discovery(&root, selected, *direction, *center, || self.cancelled())
            }
        }?;
        check()?;
        Ok((root, snapshot))
    }
}

#[derive(Default)]
pub struct DiscoveryQueue {
    running: Option<DiscoveryRequest>,
    pending: Option<DiscoveryRequest>,
    #[cfg(any(test, feature = "workbench-graph-smoke"))]
    dispatched: usize,
}

impl DiscoveryQueue {
    pub fn contains(
        &self,
        generation: u64,
        ticket: u64,
        workspace: &Path,
        scope: Option<&str>,
        intent: &ComparisonIntent,
    ) -> bool {
        self.running.iter().chain(self.pending.iter()).any(|r| {
            !r.cancelled()
                && r.generation == generation
                && r.ticket == ticket
                && r.workspace == workspace
                && r.scope.as_deref() == scope
                && &r.intent == intent
        })
    }

    pub fn cancel(&mut self) {
        if let Some(r) = &self.running {
            r.cancel();
        }
        if let Some(r) = self.pending.take() {
            r.cancel();
        }
    }

    pub fn enqueue(&mut self, request: DiscoveryRequest) -> Option<DiscoveryRequest> {
        self.cancel();
        self.pending = Some(request);
        self.start_next()
    }

    pub fn start_next(&mut self) -> Option<DiscoveryRequest> {
        if self.running.is_some() {
            return None;
        }
        let request = self.pending.take()?;
        if request.cancelled() {
            return None;
        }
        self.running = Some(request.clone());
        #[cfg(any(test, feature = "workbench-graph-smoke"))]
        {
            self.dispatched += 1;
        }
        Some(request)
    }

    /// A cancelled synchronous libgit2 call still owns the slot until its
    /// actual completion. Reject stale or duplicated completions by token.
    pub fn finish(&mut self, request: &DiscoveryRequest) -> bool {
        if !self
            .running
            .as_ref()
            .is_some_and(|r| Arc::ptr_eq(&r.cancel, &request.cancel))
        {
            return false;
        }
        self.running = None;
        true
    }

    #[cfg(any(test, feature = "workbench-graph-smoke"))]
    pub fn dispatched(&self) -> usize {
        self.dispatched
    }

    #[cfg(any(test, feature = "workbench-graph-smoke"))]
    pub fn is_idle(&self) -> bool {
        self.running.is_none() && self.pending.is_none()
    }
}

impl Drop for DiscoveryQueue {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(ticket: u64) -> DiscoveryRequest {
        DiscoveryRequest::new(
            4,
            ticket,
            "fixture".into(),
            None,
            ComparisonIntent::Commit(format!("{ticket:040x}")),
        )
    }

    #[test]
    fn burst_dispatches_only_first_and_latest_across_commit_branch_intents() {
        let mut queue = DiscoveryQueue::default();
        let first = queue.enqueue(request(1)).unwrap();
        for ticket in 2..128 {
            assert!(queue.enqueue(request(ticket)).is_none());
        }
        let latest = DiscoveryRequest::new(
            4,
            128,
            "fixture".into(),
            Some("nested".into()),
            ComparisonIntent::Branch {
                selected: "topic".into(),
                direction: CompareDirection::CurrentToSelected,
                center: true,
            },
        );
        assert!(queue.enqueue(latest.clone()).is_none());
        assert!(first.cancelled());
        assert!(queue.contains(4, 128, Path::new("fixture"), Some("nested"), &latest.intent));
        assert!(!queue.contains(4, 128, Path::new("fixture"), None, &latest.intent));
        assert_eq!(queue.dispatched(), 1);
        assert!(queue.start_next().is_none());
        assert!(first.load().unwrap_err().contains("cancelled"));
        assert!(queue.finish(&first));
        let running = queue.start_next().unwrap();
        assert_eq!(running.ticket, 128);
        assert_eq!(queue.dispatched(), 2);
        assert!(!queue.finish(&first));
        assert!(queue.finish(&running));
        assert!(queue.is_idle());
    }

    #[test]
    fn ordered_commit_range_intent_coalesces_with_single_commit_and_keeps_scope() {
        let mut queue=DiscoveryQueue::default();
        let first=queue.enqueue(request(1)).unwrap();
        let base="1".repeat(40);
        let head="2".repeat(40);
        let latest=DiscoveryRequest::new(4,2,"fixture".into(),Some("nested".into()),
            ComparisonIntent::CommitRange{base:base.clone(),head:head.clone()});
        assert!(queue.enqueue(latest.clone()).is_none());
        assert!(first.cancelled());
        assert!(latest.intent.center());
        assert!(queue.contains(4,2,Path::new("fixture"),Some("nested"),&latest.intent));
        assert!(!queue.contains(4,2,Path::new("fixture"),None,&latest.intent));
        assert!(!queue.contains(4,2,Path::new("fixture"),Some("nested"),&ComparisonIntent::CommitRange{base:head,head:base}));
        assert!(queue.finish(&first));
        let running=queue.start_next().unwrap();
        assert_eq!(running.intent,latest.intent);
        assert_eq!(queue.dispatched(),2);
        assert!(queue.finish(&running));
        assert!(queue.is_idle());
    }

    #[test]
    fn cancel_and_drop_keep_running_slot_until_acknowledged() {
        let mut queue = DiscoveryQueue::default();
        let first = queue.enqueue(request(1)).unwrap();
        let next = request(2);
        queue.enqueue(next.clone());
        queue.cancel();
        assert!(first.cancelled() && next.cancelled());
        assert!(!queue.is_idle());
        assert!(queue.start_next().is_none());
        assert!(queue.finish(&first));
        assert!(queue.is_idle());
        let running = queue.enqueue(request(3)).unwrap();
        drop(queue);
        assert!(running.cancelled());
    }
}
