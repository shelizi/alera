use std::collections::HashSet;

use alera_core::git::hosted_review::HostedReviewOperation;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub(super) fn active_operation_ids(operations: &[HostedReviewOperation]) -> HashSet<String> {
    // Each pid only once: `sysinfo` drops a live process that is named twice,
    // and the refs of a process with two open reviews were deleted.
    let pids = operations
        .iter()
        .map(|operation| Pid::from_u32(operation.owner_pid))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if pids.is_empty() {
        return HashSet::new();
    }
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&pids),
        true,
        ProcessRefreshKind::nothing().without_tasks(),
    );
    // A recycled pid can only preserve stale refs. That safe leak is preferable
    // to deleting a live fetch owned by another app process.
    operations
        .iter()
        .filter(|operation| system.process(Pid::from_u32(operation.owner_pid)).is_some())
        .map(|operation| operation.retention_id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_process_keeps_all_of_its_operations() {
        let operation = |id: &str, owner_pid| HostedReviewOperation {
            repo_path: "repo".into(),
            retention_id: id.into(),
            owner_pid,
        };
        let me = std::process::id();
        let active = active_operation_ids(&[
            operation("first", me),
            operation("second", me),
            operation("gone", u32::MAX),
        ]);
        assert_eq!(active, HashSet::from(["first".into(), "second".into()]));
    }
}
