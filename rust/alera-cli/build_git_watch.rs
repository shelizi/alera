//! Which Git files tell that the commit written into the binary is outdated.
//! `build.rs` uses this, and the tests of the crate load it as a module.
//!
//! Cargo runs the build script again, and then compiles the whole crate, when
//! a watched file is newer or missing. All worktrees share one `refs` folder,
//! so that folder must not be watched: a commit in one worktree would rebuild
//! the Host in every other one.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Only paths that exist, so a build without changes stays one.
pub fn git_paths_to_watch(directory: &Path) -> Vec<PathBuf> {
    // Changes on a switch to another branch, and holds a detached commit.
    let Some(head) = git_path(directory, "HEAD").filter(|path| path.exists()) else {
        return Vec::new();
    };
    let mut watched = vec![head];
    let Some(reference) = git_output(directory, &["symbolic-ref", "-q", "HEAD"]) else {
        return watched;
    };
    let Some(branch) = git_path(directory, &reference) else {
        return watched;
    };
    if branch.is_file() {
        watched.push(branch);
        return watched;
    }
    // The branch is only in `packed-refs`, and its next commit creates the file.
    // The log of the branch gets a line at that moment.
    if let Some(log) =
        git_path(directory, &format!("logs/{reference}")).filter(|path| path.is_file())
    {
        watched.push(log);
        return watched;
    }
    // Without logs only the folder shows the new file. Other branches in it
    // cause builds too, which is better than a wrong commit.
    if let Some(folder) = branch.ancestors().skip(1).find(|path| path.is_dir()) {
        watched.push(folder.to_path_buf());
    }
    watched.extend(git_path(directory, "packed-refs").filter(|path| path.is_file()));
    watched
}

pub fn git_commit(directory: &Path) -> Option<String> {
    git_output(directory, &["rev-parse", "HEAD"])
}

fn git_path(directory: &Path, name: &str) -> Option<PathBuf> {
    git_output(
        directory,
        &["rev-parse", "--path-format=absolute", "--git-path", name],
    )
    .map(PathBuf::from)
}

// It runs under cargo in a console, so the console-window suppression in
// `alera_core::child_process` does not apply.
#[allow(clippy::disallowed_methods)]
fn git_output(directory: &Path, arguments: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|value| !value.is_empty())
}
