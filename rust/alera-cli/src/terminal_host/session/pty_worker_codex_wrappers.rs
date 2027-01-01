//! Which folders of the Codex launcher the shells of live Workers still use.
use super::{read_record, worker_is_alive};
use std::collections::HashSet;
use std::path::Path;

/// None when that cannot be told for every live shell, such as while one of a
/// Worker that did not write it down still runs.
pub(in super::super) fn codex_wrappers_in_use(runtime_dir: &Path) -> Option<HashSet<String>> {
    let entries = match std::fs::read_dir(runtime_dir.join("pty-workers")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(HashSet::new()),
        Err(_) => return None,
    };
    let mut used = HashSet::new();
    for entry in entries {
        let path = entry.ok()?.path();
        if path.extension().is_none_or(|kind| kind != "json") {
            continue;
        }
        let Some(record) = read_record(&path).ok()? else {
            continue;
        };
        if worker_is_alive(&record) {
            used.insert(record.codex_wrapper?);
        }
    }
    used.remove("");
    Some(used)
}

#[cfg(test)]
#[path = "pty_worker_codex_wrappers_tests.rs"]
mod tests;
