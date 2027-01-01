use super::super::{manifest_path, protect_registry, WorkerRecord, SCHEMA_VERSION};
use super::codex_wrappers_in_use;
use crate::terminal_host::resources::seal_shell_process;
use std::path::Path;

fn write(root: &Path, session: &str, pid: u32, start: u64, wrapper: Option<&str>) {
    let path = manifest_path(root, session);
    let parent = path.parent().unwrap();
    alera_core::runtime::prepare_private_runtime_directory(parent).unwrap();
    protect_registry(parent, true).unwrap();
    let record = WorkerRecord {
        schema_version: SCHEMA_VERSION,
        session_id: session.into(),
        workspace_id: "workspace".into(),
        tab_id: "tab".into(),
        working_directory: root.to_string_lossy().into_owned(),
        worker_pid: pid,
        worker_start_time: start,
        shell_pid: pid,
        shell_creation_filetime: None,
        answers_startup_query: true,
        codex_wrapper: wrapper.map(str::to_owned),
        port: 1,
        token: "550e8400-e29b-41d4-a716-446655440000".into(),
    };
    std::fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    protect_registry(&path, false).unwrap();
}

#[test]
fn only_live_workers_count_and_a_silent_one_leaves_it_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(codex_wrappers_in_use(root).unwrap().is_empty());
    let own = std::process::id();
    let start = seal_shell_process(own).unwrap().start_time;
    // The start time of another process: a recycled PID does not count.
    write(root, "gone", own, 1, None);
    write(root, "plain", own, start, Some(""));
    write(root, "codex", own, start, Some("00112233aabbccdd"));
    let used = codex_wrappers_in_use(root).unwrap();
    assert_eq!(used.into_iter().collect::<Vec<_>>(), ["00112233aabbccdd"]);
    write(root, "older", own, start, None);
    assert!(codex_wrappers_in_use(root).is_none());
}
