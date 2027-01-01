//! Every build of the Host left a launcher of its own behind, each as large as
//! the Host. Those that no shell uses are removed when a Host starts.
//!
//! Only the files Alera writes there are removed, one by one, and never
//! through a link or junction. Whatever is unexpected stays.
use std::collections::HashSet;
use std::fs;
use std::path::Path;

fn is_plain(path: &Path, folder: bool) -> bool {
    let Ok(found) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if found.file_attributes() & REPARSE_POINT != 0 {
            return false;
        }
    }
    if folder {
        found.is_dir()
    } else {
        found.is_file()
    }
}

fn is_build_folder(name: &str) -> bool {
    name.len() == 16 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The launcher goes first: while it runs, Windows keeps it, and the script
/// beside it must then stay too.
fn removal_order(name: &str) -> Option<u8> {
    match name {
        "codex.exe" => Some(0),
        "codex.cmd" => Some(2),
        _ => name
            .strip_suffix(".tmp")
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
            .map(|_| 1),
    }
}

fn remove_folder(folder: &Path) -> std::io::Result<bool> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let Some(order) = entry.file_name().to_str().and_then(removal_order) else {
            return Ok(false);
        };
        if !is_plain(&entry.path(), false) {
            return Ok(false);
        }
        files.push((order, entry.path()));
    }
    files.sort();
    for (_, file) in files {
        fs::remove_file(file)?;
    }
    fs::remove_dir(folder)?;
    Ok(true)
}

/// Removes the folders of builds other than `current` that `in_use` does not
/// name. Returns how many went.
pub(super) fn remove_unused(runtime_dir: &Path, current: &str, in_use: &HashSet<String>) -> usize {
    let wrappers = runtime_dir.join("agent-command-wrappers");
    let root = wrappers.join("codex");
    if !is_plain(&wrappers, true) || !is_plain(&root, true) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(&root) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| is_build_folder(name)) else {
            continue;
        };
        if name == current || in_use.contains(name) || !is_plain(&entry.path(), true) {
            continue;
        }
        match remove_folder(&entry.path()) {
            Ok(true) => removed += 1,
            Ok(false) => {}
            Err(error) => tracing::debug!("an old Codex launcher stays: {error}"),
        }
    }
    removed
}

/// Blocking. Only Windows keeps a folder for each build; elsewhere there is
/// nothing here to remove.
pub fn clean_codex_wrappers(runtime_dir: &Path) {
    let Some(in_use) =
        crate::terminal_host::session::pty_worker::codex_wrappers_in_use(runtime_dir)
    else {
        return;
    };
    let current = std::env::current_exe()
        .map_err(anyhow::Error::from)
        .and_then(|exe| super::codex_terminal_wrapper::wrapper_fingerprint(&exe));
    let Ok(current) = current else {
        return;
    };
    let removed = remove_unused(runtime_dir, &current, &in_use);
    if removed > 0 {
        tracing::info!(removed, "removed launchers of earlier Codex builds");
    }
}

#[cfg(test)]
#[path = "codex_wrapper_cleanup_tests.rs"]
mod tests;
