use std::path::{Path, PathBuf};

#[path = "../build_git_watch.rs"]
mod build_git_watch;

use build_git_watch::{git_commit, git_paths_to_watch};

struct Repository {
    _directory: tempfile::TempDir,
    main: PathBuf,
    other: PathBuf,
}

fn git(directory: &Path, arguments: &[&str]) {
    let output = alera_core::child_process::windowless_command("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn commit(directory: &Path) {
    git(
        directory,
        &["commit", "--quiet", "--allow-empty", "-m", "next"],
    );
}

/// Two worktrees, each on a branch of its own in the same folder of `refs`.
fn repository() -> Repository {
    let directory = tempfile::tempdir().unwrap();
    let main = directory.path().join("main");
    let other = directory.path().join("other");
    std::fs::create_dir(&main).unwrap();
    git(&main, &["init", "--quiet", "--initial-branch=fix/one"]);
    git(&main, &["config", "core.logAllRefUpdates", "true"]);
    commit(&main);
    let other_path = other.to_string_lossy().into_owned();
    git(
        &main,
        &["worktree", "add", "--quiet", "-b", "fix/two", &other_path],
    );
    Repository {
        _directory: directory,
        main,
        other,
    }
}

/// The content of everything Cargo looks at, with the names in a folder.
fn state(watched: &[PathBuf]) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut state = Vec::new();
    for path in watched {
        if path.is_dir() {
            for entry in std::fs::read_dir(path).unwrap() {
                let path = entry.unwrap().path();
                state.push((path.clone(), std::fs::read(path).ok()));
            }
        } else {
            state.push((path.clone(), std::fs::read(path).ok()));
        }
    }
    state.sort();
    state
}

fn assert_only_own_commits_count(repository: &Repository) {
    let watched = git_paths_to_watch(&repository.main);
    assert!(watched.iter().all(|path| path.exists()), "{watched:?}");
    let before = state(&watched);
    let built = git_commit(&repository.main);

    commit(&repository.other);
    git(&repository.main, &["branch", "fix/three"]);
    assert_eq!(state(&watched), before, "another worktree changed nothing");

    commit(&repository.main);
    assert_ne!(git_commit(&repository.main), built);
    assert_ne!(state(&watched), before, "the own commit is seen");
}

#[test]
fn a_branch_with_a_file_is_watched_alone() {
    assert_only_own_commits_count(&repository());
}

#[test]
fn a_branch_in_packed_refs_is_watched_alone() {
    let repository = repository();
    git(&repository.main, &["pack-refs", "--all"]);
    assert_only_own_commits_count(&repository);
}

#[test]
fn a_detached_head_is_watched_alone() {
    let repository = repository();
    git(&repository.main, &["checkout", "--quiet", "--detach"]);
    assert_only_own_commits_count(&repository);
}

#[test]
fn the_second_worktree_watches_its_own_branch() {
    let repository = repository();
    let swapped = Repository {
        main: repository.other.clone(),
        other: repository.main.clone(),
        _directory: repository._directory,
    };
    assert_only_own_commits_count(&swapped);
}

#[test]
fn a_switch_to_another_branch_is_seen() {
    let repository = repository();
    let watched = git_paths_to_watch(&repository.main);
    let before = state(&watched);
    git(&repository.main, &["switch", "--quiet", "-c", "fix/four"]);
    assert_ne!(state(&watched), before);
}

#[test]
fn a_packed_branch_without_a_log_still_shows_its_commit() {
    let repository = repository();
    git(
        &repository.main,
        &["config", "core.logAllRefUpdates", "false"],
    );
    std::fs::remove_dir_all(repository.main.join(".git/logs")).unwrap();
    git(&repository.main, &["pack-refs", "--all"]);
    let watched = git_paths_to_watch(&repository.main);
    assert!(watched.iter().all(|path| path.exists()), "{watched:?}");
    let before = state(&watched);
    commit(&repository.main);
    assert_ne!(state(&watched), before);
}

#[test]
fn a_folder_without_git_watches_nothing() {
    let directory = tempfile::tempdir().unwrap();
    // A temporary folder inside a repository would find that one.
    if git_commit(directory.path()).is_none() {
        assert!(git_paths_to_watch(directory.path()).is_empty());
    }
}
