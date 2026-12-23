use super::*;

#[test]
fn scoped_selection_ranges_and_exact_batch_validation() {
    let row = |path: &str, area| GitChangeRow { relative: path.into(), area, label: "M" };
    let rows = vec![
        row("same.txt", GitChangeArea::Staged),
        row("a.txt", GitChangeArea::Changes),
        row("same.txt", GitChangeArea::Changes),
        row("c.txt", GitChangeArea::Changes),
        row("new.txt", GitChangeArea::Untracked),
    ];
    let mut selection = ScopedChangeSelection::default();
    assert!(selection.select(rows[1].clone(), &rows, false, false));
    assert!(selection.select(rows[3].clone(), &rows, false, true));
    assert_eq!(selection.eligible(&rows, true), rows[1..4]);
    assert!(selection.select(rows[0].clone(), &rows, true, false));
    assert_eq!(selection.eligible(&rows, false), vec![rows[0].clone()]);
    assert!(selection.select(rows[2].clone(), &rows, true, false));
    let staged = selection.eligible(&rows, true);
    assert_eq!(staged, vec![rows[1].clone(), rows[3].clone()]);
    assert_eq!(reviewed_scoped_batch_paths(&rows, &rows, &staged, true).unwrap(), vec![PathBuf::from("a.txt"), PathBuf::from("c.txt")]);
    assert!(reviewed_scoped_batch_paths(&rows, &rows[..3], &staged, true).is_err());
    assert!(reviewed_scoped_batch_paths(&rows, &rows, &staged, false).is_err());
    assert!(reviewed_scoped_batch_paths(&rows, &rows, &[rows[1].clone(), rows[1].clone()], true).is_err());
    let stale = row("not-visible.txt", GitChangeArea::Changes);
    assert!(!selection.select(stale, &rows, false, false));
    selection.clear();
    assert!(selection.eligible(&rows, true).is_empty());
}

#[test]
fn scoped_filter_preserves_full_status_and_invalidates_old_selection_and_actions() {
    use git2::Status;
    let change = |path: &str, status| GitChange { relative: path.into(), label: "M", status };
    let snapshot = GitSnapshot {
        branch: "main".into(), upstream: None, upstream_configured: false,
        has_stashes: false, has_head_commit: true,
        merge_in_progress: false, merge_message: None,
        changed_files: vec![
            change("Src/Alpha.rs", Status::WT_MODIFIED),
            change("Src/文件.rs", Status::WT_MODIFIED | Status::INDEX_MODIFIED),
            change("test/other.rs", Status::WT_MODIFIED),
            change("notes.txt", Status::WT_NEW),
            change("hidden-conflict.txt", Status::CONFLICTED),
        ],
        truncated: false, repository_root: PathBuf::from("child"),
    };
    let mut filter = ScopedChangeFilter::default();
    let mut selection = ScopedChangeSelection::default();
    let all = filter.rows(&snapshot);
    let revision = filter.revision();
    let other = all.iter().find(|r| r.relative == Path::new("test/other.rs")).unwrap().clone();
    assert!(selection.select(other.clone(), &all, false, false));
    assert!(!filter.update(String::new(), &mut selection));
    assert!(selection.contains(&other));
    assert!(filter.update(" sRc/ ".into(), &mut selection));
    let filtered = filter.rows(&snapshot);
    assert_eq!(filtered.len(), 3);
    assert!(filtered.iter().all(|row| row.relative.starts_with("Src")));
    assert!(!selection.contains(&other));
    assert!(!filter.contains(&snapshot, &other, filter.revision()));
    let matching: Vec<_> = filtered.iter().filter(|row| row.area == GitChangeArea::Changes).cloned().collect();
    assert!(filter.group_is_current(&snapshot, GitChangeArea::Changes, &matching, filter.revision()));
    assert!(!filter.group_is_current(&snapshot, GitChangeArea::Changes, &matching, revision));
    assert!(selection.select(matching[0].clone(), &filtered, false, false));
    assert!(selection.select(matching[1].clone(), &filtered, false, true));
    assert_eq!(selection.eligible(&filtered, true), matching);
    let prior = filter.revision();
    assert!(filter.update("文件".into(), &mut selection));
    assert_eq!(filter.rows(&snapshot).len(), 2);
    assert!(!filter.group_is_current(&snapshot, GitChangeArea::Changes, &matching, prior));
    assert!(selection.eligible(&filter.rows(&snapshot), true).is_empty());
    assert!(filter.update("nothing matches".into(), &mut selection));
    assert!(filter.rows(&snapshot).is_empty());
    assert_eq!(snapshot.visible_rows(""), all);
    assert!(all.iter().any(|row| row.area == GitChangeArea::Conflicts));
    assert!(all.iter().any(|row| row.area == GitChangeArea::Staged));
    assert!(filter.update(String::new(), &mut selection));
    assert_eq!(filter.rows(&snapshot), all);
    let mut truncated = snapshot.clone();
    truncated.truncated = true;
    let group: Vec<_> = all.iter().filter(|r| r.area == GitChangeArea::Changes).cloned().collect();
    assert!(!filter.group_is_current(&truncated, GitChangeArea::Changes, &group, filter.revision()));
}

#[test]
fn source_control_scope_reads_and_stages_only_the_selected_repository() {
    let temp = tempfile::tempdir().unwrap();
    let parent = git2::Repository::init(temp.path()).unwrap();
    let root = dunce::canonicalize(temp.path()).unwrap();
    let nested = root.join("packages/child");
    fs::create_dir_all(&nested).unwrap();
    let child = git2::Repository::init(&nested).unwrap();
    for (repo, path, branch) in [(&parent, root.as_path(), "parent-only"), (&child, nested.as_path(), "child-only")] {
        fs::write(path.join("same.txt"), "base\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("same.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let oid = repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
        repo.branch(branch, &repo.find_commit(oid).unwrap(), false).unwrap();
        fs::write(path.join("same.txt"), branch).unwrap();
    }
    let scope = GitSourceControlScope::new(&root, Some(Path::new("packages/child"))).unwrap();
    let snapshot = GitSnapshot::load_scoped(&scope).unwrap();
    assert_eq!(snapshot.repository_root, nested);
    assert!(snapshot.visible_rows("").iter().any(|row| row.relative == Path::new("same.txt")));
    let branches = scope.local_branch_names().unwrap();
    assert!(branches.contains(&"child-only".to_owned()));
    assert!(!branches.contains(&"parent-only".to_owned()));
    assert_eq!(scope.to_workspace_relative(Path::new("deleted.txt")), Some(PathBuf::from("packages/child/deleted.txt")));
    assert_eq!(scope.to_source_relative(Path::new("packages/child/deleted.txt")), Some(PathBuf::from("deleted.txt")));
    assert_eq!(scope.to_source_relative(Path::new("packages/child")), Some(PathBuf::new()));
    assert!(scope.to_source_relative(Path::new("packages/child-other/same.txt")).is_none());
    assert!(scope.to_workspace_relative(Path::new("../same.txt")).is_none());
    assert!(scope.to_source_relative(Path::new("packages/child/../same.txt")).is_none());
    let writer = crate::git_actions::GitActions::open_scoped(&scope).unwrap();
    let patch = read_scoped_file_diff(&scope, Path::new("same.txt"), GitChangeArea::Changes).unwrap();
    assert!(patch.contains("child-only"));
    assert!(!patch.contains("parent-only"));
    writer.stage_file(Path::new("same.txt")).unwrap();
    assert!(child.status_file(Path::new("same.txt")).unwrap().contains(git2::Status::INDEX_MODIFIED));
    assert!(!parent.status_file(Path::new("same.txt")).unwrap().contains(git2::Status::INDEX_MODIFIED));
    assert!(parent.status_file(Path::new("same.txt")).unwrap().contains(git2::Status::WT_MODIFIED));
    let staged = read_scoped_file_diff(&scope, Path::new("same.txt"), GitChangeArea::Staged).unwrap();
    assert!(staged.contains("child-only"));
    writer.unstage_file(Path::new("same.txt")).unwrap();
    assert!(!child.status_file(Path::new("same.txt")).unwrap().contains(git2::Status::INDEX_MODIFIED));
    writer.stage_file(Path::new("same.txt")).unwrap();
    child.config().unwrap().set_str("user.name", "Test").unwrap();
    child.config().unwrap().set_str("user.email", "test@example.invalid").unwrap();
    let parent_head = parent.head().unwrap().target();
    let child_head = child.head().unwrap().target();
    writer.commit("scoped commit").unwrap();
    assert_ne!(child.head().unwrap().target(), child_head);
    assert_eq!(parent.head().unwrap().target(), parent_head);
}

#[test]
fn scoped_paged_diff_and_originals_use_exact_area_and_child_repository() {
    let temp = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(temp.path()).unwrap();
    let child_root = root.join("nested");
    fs::create_dir_all(&child_root).unwrap();
    let parent = git2::Repository::init(&root).unwrap();
    let child = git2::Repository::init(&child_root).unwrap();
    let base = "child-head\n".repeat(1600);
    for (repo, directory, content) in [(&parent, &root, "parent-head\n".to_owned()), (&child, &child_root, base.clone())] {
        fs::write(directory.join("same.txt"), content).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("same.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
    }
    fs::write(root.join("same.txt"), "parent dirty\n").unwrap();
    let staged = "child-index\n".repeat(1600);
    let working = "child-worktree\n".repeat(1600);
    fs::write(child_root.join("same.txt"), &staged).unwrap();
    let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
    crate::git_actions::GitActions::open_scoped(&scope).unwrap().stage_file(Path::new("same.txt")).unwrap();
    fs::write(child_root.join("same.txt"), &working).unwrap();
    let parent_index = fs::read(parent.path().join("index")).unwrap();
    let child_index = fs::read(child.path().join("index")).unwrap();
    let path = Path::new("same.txt");
    let original = read_scoped_git_original_snapshot(&scope, path, GitChangeArea::Staged).unwrap();
    assert_eq!(original.relative, Path::new("nested/same.txt"));
    assert_eq!(original.content, base);
    let indexed = read_scoped_git_original_snapshot(&scope, path, GitChangeArea::Changes).unwrap();
    assert_eq!(indexed.relative, original.relative);
    assert_eq!(indexed.content, staged);
    assert_ne!(indexed.blob_oid, original.blob_oid);
    for (area, expected, unexpected) in [
        (GitChangeArea::Staged, "+child-index", "+child-worktree"),
        (GitChangeArea::Changes, "+child-worktree", "-child-head"),
    ] {
        let mut start = 0;
        let mut pages = 0;
        let mut saw_expected = false;
        loop {
            let page = read_scoped_file_diff_page(&scope, path, area, start).unwrap();
            assert_eq!(page.start_line, start);
            assert!(page.text.len() <= MAX_PATCH_BYTES + 128);
            assert!(!page.text.contains("parent dirty"));
            assert!(!page.text.contains(unexpected));
            saw_expected |= page.text.contains(expected);
            pages += 1;
            match page.next_line {
                Some(next) => { assert!(next > start && pages < 32); start = next; }
                None => break,
            }
        }
        assert!(saw_expected && pages > 1);
    }
    fs::write(child_root.join("new.txt"), "new child file\n").unwrap();
    let new_file = Path::new("new.txt");
    let page = read_scoped_file_diff_page(&scope, new_file, GitChangeArea::Untracked, 0).unwrap();
    assert!(page.text.contains("new child file") && page.next_line.is_none());
    let parent_head = parent.head().unwrap().target();
    let child_head = child.head().unwrap().target();
    let all = read_scoped_all_changes_diff(&scope).unwrap();
    assert!(all.text.contains("# STAGED CHANGES · same.txt"));
    assert!(all.text.contains("# CHANGES · same.txt"));
    assert!(all.text.contains("# UNTRACKED · new.txt"));
    // This fixture's removed lines alone exceed the per-file budget.
    // Verify the two different bases rather than expecting later adds.
    assert!(all.text.contains("-child-head"));
    assert!(all.text.contains("-child-index"));
    assert!(all.text.contains("new child file"));
    assert!(!all.text.contains("parent dirty"));
    assert!(!all.text.contains("parent-head"));
    assert!(all.text.contains("file preview limited"));
    assert!(all.text.len() <= MAX_ALL_CHANGES_BYTES + 200);
    assert!(all.next_line.is_none());
    assert_eq!(parent.head().unwrap().target(), parent_head);
    assert_eq!(child.head().unwrap().target(), child_head);
    assert!(read_scoped_git_original_snapshot(&scope, new_file, GitChangeArea::Untracked).is_err());
    assert!(read_scoped_file_diff_page(&scope, new_file, GitChangeArea::Untracked, 1).is_err());
    assert!(read_scoped_file_diff_page(&scope, path, GitChangeArea::Conflicts, 0).is_err());
    assert!(read_scoped_file_diff_page(&scope, Path::new("../same.txt"), GitChangeArea::Changes, 0).is_err());
    assert_eq!(fs::read(parent.path().join("index")).unwrap(), parent_index);
    assert_eq!(fs::read(child.path().join("index")).unwrap(), child_index);
    assert_eq!(fs::read_to_string(child_root.join("same.txt")).unwrap(), working);
    drop(child);
    fs::rename(child_root.join(".git"), child_root.join(".retired-git")).unwrap();
    assert!(read_scoped_all_changes_diff(&scope).is_err(),
        "a missing nested repository must never show the enclosing repository's patches");
    assert!(read_scoped_file_diff_page(&scope, path, GitChangeArea::Changes, 0).is_err());
    assert!(read_scoped_git_original_snapshot(&scope, path, GitChangeArea::Staged).is_err());
}

#[test]
fn scoped_batch_stage_unstage_preserves_parent_index_and_worktree() {
    let temp = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(temp.path()).unwrap();
    let parent = git2::Repository::init(&root).unwrap();
    let nested = root.join("packages/child");
    fs::create_dir_all(&nested).unwrap();
    let child = git2::Repository::init(&nested).unwrap();
    for (repo, path) in [(&parent, root.as_path()), (&child, nested.as_path())] {
        for name in ["same.txt", "deleted.txt", "untouched.txt"] {
            fs::write(path.join(name), "base").unwrap();
        }
        let mut index = repo.index().unwrap();
        for name in ["same.txt", "deleted.txt", "untouched.txt"] { index.add_path(Path::new(name)).unwrap(); }
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
    }
    fs::write(root.join("same.txt"), "parent dirty").unwrap();
    fs::write(nested.join("same.txt"), "child dirty").unwrap();
    fs::remove_file(nested.join("deleted.txt")).unwrap();
    fs::write(nested.join("new.txt"), "new").unwrap();
    fs::write(nested.join("untouched.txt"), "not selected").unwrap();
    let parent_index = fs::read(parent.path().join("index")).unwrap();
    let scope = GitSourceControlScope::new(&root, Some(Path::new("packages/child"))).unwrap();
    let reviewed = GitSnapshot::load_scoped(&scope).unwrap().visible_rows("");
    let selected = reviewed.iter().filter(|row| row.area.can_stage() && row.relative != Path::new("untouched.txt")).cloned().collect::<Vec<_>>();
    assert_eq!(selected.len(), 3);
    let live = GitSnapshot::load_scoped(&scope).unwrap().visible_rows("");
    let writer = crate::git_actions::GitActions::open_scoped(&scope).unwrap();
    let paths = reviewed_scoped_batch_paths(&reviewed, &live, &selected, true).unwrap();
    assert_eq!(writer.stage_files(&paths).unwrap(), 3);
    let staged = GitSnapshot::load_scoped(&scope).unwrap().visible_rows("");
    assert_eq!(staged.iter().filter(|r| r.area.can_unstage()).count(), 3);
    assert!(staged.iter().any(|r| r.relative == Path::new("untouched.txt") && r.area == GitChangeArea::Changes));
    assert!(reviewed_scoped_batch_paths(&reviewed, &staged, &selected, true).is_err());
    let unstage = staged.iter().filter(|r| r.area.can_unstage()).cloned().collect::<Vec<_>>();
    assert_eq!(writer.unstage_files(&reviewed_scoped_batch_paths(&staged, &staged, &unstage, false).unwrap()).unwrap(), 3);
    let after = GitSnapshot::load_scoped(&scope).unwrap().visible_rows("");
    assert!(!after.iter().any(|r| r.area.can_unstage()));
    assert_eq!(after, reviewed);
    assert_eq!(fs::read(parent.path().join("index")).unwrap(), parent_index);
    assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "parent dirty");
    assert_eq!(fs::read_to_string(nested.join("same.txt")).unwrap(), "child dirty");
    assert_eq!(fs::read_to_string(nested.join("new.txt")).unwrap(), "new");
    assert!(!nested.join("deleted.txt").exists());
}

#[test]
fn source_control_scope_switches_only_reviewed_clean_child_branches() {
    let temp = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(temp.path()).unwrap();
    let parent = git2::Repository::init(&root).unwrap();
    let child_path = root.join("nested");
    fs::create_dir(&child_path).unwrap();
    let child = git2::Repository::init(&child_path).unwrap();
    for (repo, path, content) in [(&parent, root.as_path(), "parent"), (&child, child_path.as_path(), "child")] {
        fs::write(path.join("same.txt"), content).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("same.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let base = repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
        repo.branch("shared-topic", &repo.find_commit(base).unwrap(), false).unwrap();
    }
    let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
    let target = scope.local_branch_targets().unwrap().into_iter().find(|b| b.name == "shared-topic").unwrap();
    let parent_head = parent.head().unwrap().target();
    let parent_branch = parent.head().unwrap().shorthand().unwrap().to_owned();
    let child_branch = child.head().unwrap().shorthand().unwrap().to_owned();
    let writer = crate::git_actions::GitActions::open_scoped(&scope).unwrap();
    // A parent branch with the same name is not a valid child target.
    let wrong_oid = parent.find_branch("shared-topic", git2::BranchType::Local).unwrap().get().target().unwrap().to_string();
    assert_ne!(wrong_oid, target.oid);
    assert!(writer.switch_reviewed_branch(&target.name, &wrong_oid).is_err());
    fs::write(child_path.join("same.txt"), "dirty").unwrap();
    assert!(writer.switch_reviewed_branch(&target.name, &target.oid).is_err());
    assert_eq!(child.head().unwrap().shorthand().unwrap(), child_branch.as_str());
    fs::write(child_path.join("same.txt"), "child").unwrap();
    let manager = crate::worktree_manager::WorktreeManager::discover(&child_path).unwrap();
    let linked = manager.create_existing(&target.name).unwrap();
    let refused = writer.switch_reviewed_branch(&target.name, &target.oid);
    manager.remove(&linked, true).unwrap();
    assert!(refused.unwrap_err().contains("another worktree"));
    writer.switch_reviewed_branch(&target.name, &target.oid).unwrap();
    assert_eq!(child.head().unwrap().shorthand().unwrap(), target.name.as_str());
    assert_eq!(parent.head().unwrap().target(), parent_head);
    assert_eq!(parent.head().unwrap().shorthand().unwrap(), parent_branch.as_str());
    assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "parent");
    assert_eq!(fs::read_to_string(child_path.join("same.txt")).unwrap(), "child");
}

#[test]
fn source_control_scope_rejects_parent_fallback_and_stale_nested_root() {
    let temp = tempfile::tempdir().unwrap();
    let parent = git2::Repository::init(temp.path()).unwrap();
    let root = dunce::canonicalize(temp.path()).unwrap();
    fs::create_dir_all(root.join("ordinary")).unwrap();
    assert!(GitSourceControlScope::new(&root, Some(Path::new("ordinary"))).is_err());
    assert!(GitSourceControlScope::new(&root, Some(Path::new("../outside"))).is_err());
    assert!(GitSourceControlScope::new(&root, Some(Path::new(""))).is_err());
    assert_eq!(GitSourceControlScope::new(&root, None).unwrap().repository_root(), root);
    let nested = root.join("nested");
    fs::create_dir(&nested).unwrap();
    drop(git2::Repository::init(&nested).unwrap());
    let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
    drop(parent);
    fs::rename(nested.join(".git"), nested.join(".git-saved")).unwrap();
    assert!(GitSnapshot::load_scoped(&scope).is_err());
    assert!(scope.local_branch_names().is_err());
    assert!(read_scoped_file_diff(&scope, Path::new("same.txt"), GitChangeArea::Changes).is_err());
    assert!(crate::git_actions::GitActions::open_scoped(&scope).is_err());
}

#[test]
fn deleted_file_history_filter_is_lexical_and_cannot_escape_workspace() {
    // Deleted files no longer exist on disk, but their Git history is valid.
    assert_eq!(
        git_history_file_filter(Path::new("docs/deleted file.md")).unwrap(),
        "docs/deleted file.md"
    );
    assert!(git_history_file_filter(Path::new("../outside.txt")).is_err());
    assert!(git_history_file_filter(Path::new("docs/../outside.txt")).is_err());
    assert!(git_history_file_filter(Path::new("./file.txt")).is_err());
    assert!(git_history_file_filter(Path::new("")).is_err());
    assert!(git_history_file_filter(Path::new("/outside.txt")).is_err());
}

#[test]
fn refresh_gate_queues_manual_refresh_and_coalesces_many_requests() {
    let mut gate = GitRefreshGate::default();
    assert!(gate.request());
    assert!(!gate.request());
    assert!(!gate.request());
    assert!(gate.complete(), "one extra refresh must run");
    assert!(gate.active(), "work must stay marked active");
    assert!(!gate.complete());
    assert!(!gate.active());
    assert!(gate.request(), "refresh remains available after completion");
    gate.reset();
    assert!(!gate.active());
    assert!(gate.request(), "a new worktree starts a fresh refresh");
}

#[test]
fn staged_and_working_changes_are_distinct_and_filterable() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    fs::write(temp.path().join("shared.txt"), "base\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("shared.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "base", &tree, &[])
        .unwrap();
    drop(tree);
    fs::write(temp.path().join("shared.txt"), "staged\n").unwrap();
    index.add_path(Path::new("shared.txt")).unwrap();
    index.write().unwrap();
    drop(index);
    fs::write(temp.path().join("shared.txt"), "working\n").unwrap();
    fs::write(temp.path().join("new.txt"), "untracked\n").unwrap();
    let snapshot = GitSnapshot::load(temp.path()).unwrap();
    let rows = snapshot.visible_rows("");
    assert_eq!(rows.len(), 3);
    assert!(rows
        .iter()
        .any(|r| r.area == GitChangeArea::Staged && r.relative == Path::new("shared.txt")));
    assert!(rows
        .iter()
        .any(|r| r.area == GitChangeArea::Changes && r.relative == Path::new("shared.txt")));
    assert!(rows
        .iter()
        .any(|r| r.area == GitChangeArea::Untracked && r.relative == Path::new("new.txt")));
    assert_eq!(snapshot.visible_rows("SHARED").len(), 2);
    assert!(snapshot.visible_rows("nonexistent").is_empty());
}

#[test]
fn immutable_original_snapshots_keep_exact_head_and_index_content() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    fs::write(dir.path().join("same.txt"), "committed\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("same.txt")).unwrap();
    let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .unwrap();
    drop(tree);
    fs::write(dir.path().join("same.txt"), "staged\n").unwrap();
    index.add_path(Path::new("same.txt")).unwrap();
    index.write().unwrap();
    drop(index);
    fs::write(dir.path().join("same.txt"), "working\n").unwrap();
    let head =
        read_git_original_snapshot(dir.path(), Path::new("same.txt"), GitChangeArea::Staged)
            .unwrap();
    let indexed =
        read_git_original_snapshot(dir.path(), Path::new("same.txt"), GitChangeArea::Changes)
            .unwrap();
    assert_eq!(head.content, "committed\n");
    assert_eq!(indexed.content, "staged\n");
    assert_ne!(head.blob_oid, indexed.blob_oid);
    assert!(head.title().contains("HEAD"));
    assert!(indexed.title().contains("INDEX"));
    assert_eq!(
        fs::read_to_string(dir.path().join("same.txt")).unwrap(),
        "working\n"
    );
    fs::write(dir.path().join("untracked.txt"), "untracked").unwrap();
    assert!(read_git_original_snapshot(
        dir.path(),
        Path::new("untracked.txt"),
        GitChangeArea::Untracked
    )
    .is_err());
    assert!(read_git_original_snapshot(
        dir.path(),
        Path::new("../escape"),
        GitChangeArea::Staged
    )
    .is_err());
}

#[test]
fn area_aware_diff_and_original_preserve_staged_vs_unstaged() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    fs::write(temp.path().join("shared.txt"), "head-only\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("shared.txt")).unwrap();
    let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
        .unwrap();
    drop(tree);
    fs::write(temp.path().join("shared.txt"), "index-only\n").unwrap();
    index.add_path(Path::new("shared.txt")).unwrap();
    index.write().unwrap();
    drop(index);
    fs::write(temp.path().join("shared.txt"), "worktree-only\n").unwrap();
    fs::write(temp.path().join("untracked.txt"), "do not stage\n").unwrap();
    let path = Path::new("shared.txt");
    let staged = read_file_diff_for_area(temp.path(), path, GitChangeArea::Staged).unwrap();
    assert!(staged.contains("+index-only"), "{staged}");
    assert!(!staged.contains("worktree-only"), "{staged}");
    let changes = read_file_diff_for_area(temp.path(), path, GitChangeArea::Changes).unwrap();
    assert!(changes.contains("+worktree-only"), "{changes}");
    assert!(!changes.contains("head-only"), "{changes}");
    let head_original =
        read_git_original_for_area(temp.path(), path, GitChangeArea::Staged).unwrap();
    let index_original =
        read_git_original_for_area(temp.path(), path, GitChangeArea::Changes).unwrap();
    assert!(head_original.contains("head-only"));
    assert!(!head_original.contains("index-only"));
    assert!(index_original.contains("index-only"));
    assert!(!index_original.contains("worktree-only"));
    let untracked = read_file_diff_for_area(
        temp.path(),
        Path::new("untracked.txt"),
        GitChangeArea::Untracked,
    )
    .unwrap();
    assert!(untracked.contains("do not stage"));
    assert!(read_git_original_for_area(
        temp.path(),
        Path::new("untracked.txt"),
        GitChangeArea::Untracked
    )
    .unwrap()
    .contains("no Git original"));
    let row_count = GitSnapshot::load(temp.path())
        .unwrap()
        .visible_rows("")
        .len();
    assert_eq!(row_count, 3);
    assert_eq!(
        fs::read_to_string(temp.path().join("shared.txt")).unwrap(),
        "worktree-only\n"
    );
}

#[test]
fn g02_exact_staged_and_worktree_pages_never_mix_for_one_file() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    let relative = Path::new("dual.txt");
    let path = temp.path().join(relative);
    fs::write(&path, "head line\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    let sig = git2::Signature::now("Diff QA", "qa@example.invalid").unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
        .unwrap();
    drop(tree);
    fs::write(&path, "index line\n").unwrap();
    index.add_path(relative).unwrap();
    index.write().unwrap();
    drop(index);
    fs::write(&path, "worktree line\n").unwrap();
    let original_head = repo.head().unwrap().target();
    let index_blob = repo.index().unwrap().get_path(relative, 0).unwrap().id;
    let staged =
        read_file_diff_page_for_area(temp.path(), relative, GitChangeArea::Staged, 0).unwrap();
    let working =
        read_file_diff_page_for_area(temp.path(), relative, GitChangeArea::Changes, 0).unwrap();
    assert!(staged.text.contains("+index line"), "{staged:?}");
    assert!(!staged.text.contains("worktree line"), "{staged:?}");
    assert!(working.text.contains("+worktree line"), "{working:?}");
    assert!(!working.text.contains("+index line"), "{working:?}");
    assert_eq!(staged.next_line, None);
    assert_eq!(working.next_line, None);
    assert!(
        read_file_diff_page_for_area(temp.path(), relative, GitChangeArea::Untracked, 0)
            .is_err()
    );
    assert!(read_file_diff_page_for_area(
        temp.path(),
        Path::new("../dual.txt"),
        GitChangeArea::Staged,
        0
    )
    .is_err());
    assert_eq!(repo.head().unwrap().target(), original_head);
    assert_eq!(
        repo.index().unwrap().get_path(relative, 0).unwrap().id,
        index_blob
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "worktree line\n");
}
#[test]
fn area_aware_preview_rejects_stale_status_and_unsafe_paths() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    fs::write(temp.path().join("tracked.txt"), "base").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("tracked.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
        .unwrap();
    index.write().unwrap();
    drop(tree);
    drop(index);
    assert!(read_file_diff_for_area(
        temp.path(),
        Path::new("tracked.txt"),
        GitChangeArea::Changes
    )
    .is_err());
    assert!(read_git_original_for_area(
        temp.path(),
        Path::new("tracked.txt"),
        GitChangeArea::Staged
    )
    .is_err());
    for path in ["../escape", "."] {
        assert!(
            read_file_diff_for_area(temp.path(), Path::new(path), GitChangeArea::Staged)
                .is_err()
        );
        assert!(read_git_original_for_area(
            temp.path(),
            Path::new(path),
            GitChangeArea::Changes
        )
        .is_err());
    }
}

#[test]
fn read_only_git_status_and_unified_diff_support_unicode_paths() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    fs::write(temp.path().join("existing.rs"), "before\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("existing.rs")).unwrap();
    let tree_oid = index.write_tree().unwrap();
    index.write().unwrap();
    drop(index);
    let tree = repo.find_tree(tree_oid).unwrap();
    let signature = git2::Signature::now("Alera Test", "test@local.invalid").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "fixture", &tree, &[])
        .unwrap();
    drop(tree);
    fs::write(temp.path().join("existing.rs"), "after\n").unwrap();
    fs::write(temp.path().join("中文檔案.txt"), "測試文字").unwrap();
    let snapshot = GitSnapshot::load(temp.path()).unwrap();
    assert_eq!(snapshot.changed_files.len(), 2);
    assert!(snapshot
        .changed_files
        .iter()
        .any(|x| x.relative == Path::new("中文檔案.txt")));
    let patch = read_file_diff(temp.path(), Path::new("existing.rs")).unwrap();
    assert!(
        patch.contains("+after"),
        "expected Git unified addition, got: {patch}"
    );
    assert!(read_file_diff(temp.path(), Path::new("中文檔案.txt"))
        .unwrap()
        .contains("測試文字"));
    assert!(read_file_diff(temp.path(), Path::new("../escape")).is_err());
}

#[test]
fn staged_patch_preview_does_not_change_head_index_or_worktree_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    let relative = Path::new("example.rs");
    let file = temp.path().join(relative);
    fs::write(&file, "fn main() { println!(\"before\"); }\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    let base_tree_id = index.write_tree().unwrap();
    index.write().unwrap();
    let base_tree = repo.find_tree(base_tree_id).unwrap();
    let signature = git2::Signature::now("Alera QA", "test@local.invalid").unwrap();
    repo.commit(
        Some("HEAD"),
        &signature,
        &signature,
        "baseline",
        &base_tree,
        &[],
    )
    .unwrap();
    drop(base_tree);
    fs::write(&file, "fn main() { println!(\"staged\"); }\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    index.write().unwrap();
    let staged_id = index.get_path(relative, 0).unwrap().id;
    drop(index);

    let head_before = repo.head().unwrap().target().unwrap();
    let bytes_before = fs::read(&file).unwrap();
    let patch = read_file_diff(temp.path(), relative).unwrap();
    assert!(
        patch.contains("+fn main() { println!(\"staged\"); }"),
        "{patch}"
    );
    assert_eq!(repo.head().unwrap().target(), Some(head_before));
    assert_eq!(
        repo.index().unwrap().get_path(relative, 0).unwrap().id,
        staged_id
    );
    assert_eq!(fs::read(file).unwrap(), bytes_before);
}

#[test]
fn untracked_large_patch_is_bounded_and_cannot_escape_workspace() {
    let temp = tempfile::tempdir().unwrap();
    git2::Repository::init(temp.path()).unwrap();
    let path = temp.path().join("large-untracked.txt");
    let text = "x".repeat(MAX_PATCH_BYTES + 2048);
    fs::write(&path, &text).unwrap();
    let message = read_file_diff(temp.path(), Path::new("large-untracked.txt")).unwrap();
    assert!(message.contains("too large"), "{message}");
    assert!(message.len() < MAX_PATCH_BYTES);
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    assert!(read_file_diff(temp.path(), Path::new("../large-untracked.txt")).is_err());
    assert!(read_file_diff(temp.path(), &path).is_err());
}

#[test]
fn untracked_file_at_exact_size_limit_does_not_overflow_paged_preview() {
    let temp = tempfile::tempdir().unwrap();
    git2::Repository::init(temp.path()).unwrap();
    let relative = Path::new("exactly-limit.txt");
    let path = temp.path().join(relative);
    let contents = "x".repeat(MAX_PATCH_BYTES);
    fs::write(&path, &contents).unwrap();
    let page = read_file_diff_page(temp.path(), relative, 0).unwrap();
    assert!(page.text.len() <= MAX_PATCH_BYTES + 64);
    assert!(
        page.text.contains("preview truncated"),
        "Untracked preview header must not silently exceed page limit"
    );
    assert!(page.next_line.is_none());
    assert_eq!(fs::read_to_string(path).unwrap(), contents);
}

#[test]
fn oversized_tracked_ascii_patch_explicitly_reports_truncation_without_writes() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    let relative = Path::new("large-ascii.txt");
    let path = temp.path().join(relative);
    fs::write(&path, "baseline\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    let tree_oid = index.write_tree().unwrap();
    index.write().unwrap();
    drop(index);
    let tree = repo.find_tree(tree_oid).unwrap();
    let signature = git2::Signature::now("Alera QA", "test@local.invalid").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "baseline", &tree, &[])
        .unwrap();
    drop(tree);
    let content = "plain ASCII content in a tracked change\n".repeat(3_000);
    fs::write(&path, &content).unwrap();
    let head_before = repo.head().unwrap().target();
    let index_before = repo.index().unwrap().get_path(relative, 0).unwrap().id;

    let preview = read_file_diff(temp.path(), relative).unwrap();
    assert!(preview.starts_with("diff --git "), "{preview:?}");
    assert!(
        preview.ends_with("\n… diff preview truncated"),
        "A partial tracked patch must carry a visible truncation warning"
    );
    assert!(preview.len() <= MAX_PATCH_BYTES + 64);
    assert!(preview.is_char_boundary(preview.len()));
    assert_eq!(fs::read_to_string(path).unwrap(), content);
    assert_eq!(repo.head().unwrap().target(), head_before);
    assert_eq!(
        repo.index().unwrap().get_path(relative, 0).unwrap().id,
        index_before
    );
}

#[test]
fn truncated_tracked_unicode_patch_stays_valid_utf8_and_bounded() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    let relative = Path::new("unicode.txt");
    let file = temp.path().join(relative);
    fs::write(&file, "original\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    let tree_id = index.write_tree().unwrap();
    index.write().unwrap();
    drop(index);
    let tree = repo.find_tree(tree_id).unwrap();
    let sig = git2::Signature::now("Alera QA", "test@local.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .unwrap();
    drop(tree);
    let content = "中文修改🙂\n".repeat(6_000);
    fs::write(&file, &content).unwrap();
    let patch = read_file_diff(temp.path(), relative).unwrap();
    assert!(patch.ends_with("\n… diff preview truncated"));
    assert!(patch.len() <= MAX_PATCH_BYTES + 64);
    assert!(patch.is_char_boundary(patch.len()));
    assert_eq!(fs::read_to_string(file).unwrap(), content);
}

#[test]
fn large_tracked_patch_can_be_read_across_bounded_pages_without_git_writes() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    let relative = Path::new("pages.txt");
    let file = temp.path().join(relative);
    fs::write(&file, "original\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    let tree_id = index.write_tree().unwrap();
    index.write().unwrap();
    drop(index);
    let tree = repo.find_tree(tree_id).unwrap();
    let sig = git2::Signature::now("Alera Test", "test@local.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .unwrap();
    drop(tree);
    let modified = (0..2_500)
        .map(|index| format!("line-{index:04} 中文🙂 checked and safe\n"))
        .collect::<String>();
    fs::write(&file, &modified).unwrap();
    let head_before = repo.head().unwrap().target();
    let index_before = repo.index().unwrap().get_path(relative, 0).unwrap().id;

    let mut cursor = 0;
    let mut pages = 0;
    let mut seen_text = String::new();
    loop {
        let page = read_file_diff_page(temp.path(), relative, cursor).unwrap();
        assert_eq!(page.start_line, cursor);
        assert!(!page.clipped_long_line);
        assert!(!page.text.is_empty());
        assert!(page.text.len() <= MAX_PATCH_BYTES);
        seen_text.push_str(&page.text);
        pages += 1;
        assert!(pages < 16, "Pagination must always advance");
        match page.next_line {
            Some(next) => {
                assert!(next > cursor, "The next cursor must make progress");
                cursor = next;
            }
            None => break,
        }
    }
    assert!(pages >= 3, "Expected more than two bounded pages");
    assert!(seen_text.contains("line-0000 中文🙂"));
    assert!(seen_text.contains("line-2499 中文🙂"));
    let first_again = read_file_diff_page(temp.path(), relative, 0).unwrap();
    assert_eq!(first_again.start_line, 0);
    assert_eq!(first_again.text, seen_text[..first_again.text.len()]);
    assert_eq!(fs::read_to_string(file).unwrap(), modified);
    assert_eq!(repo.head().unwrap().target(), head_before);
    assert_eq!(
        repo.index().unwrap().get_path(relative, 0).unwrap().id,
        index_before
    );
    assert!(read_file_diff_page(temp.path(), Path::new("../escape"), 0).is_err());
    assert!(read_file_diff_page(temp.path(), relative, MAX_PAGED_DIFF_LINES).is_err());
    assert!(read_file_diff_page(temp.path(), relative, cursor + 99_000).is_err());
}

#[test]
fn staged_only_patch_pages_without_changing_head_index_or_disk() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    let relative = Path::new("staged.rs");
    let path = temp.path().join(relative);
    fs::write(&path, "before\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    let tree_id = index.write_tree().unwrap();
    index.write().unwrap();
    drop(index);
    let tree = repo.find_tree(tree_id).unwrap();
    let sig = git2::Signature::now("Alera Test", "test@local.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .unwrap();
    drop(tree);
    let staged_text = (0..2_000)
        .map(|i| format!("let staged_line_{i:04} = true;\n"))
        .collect::<String>();
    fs::write(&path, &staged_text).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    index.write().unwrap();
    drop(index);
    let head_before = repo.head().unwrap().target();
    let staged_oid = repo.index().unwrap().get_path(relative, 0).unwrap().id;
    let mut cursor = 0;
    let mut seen = String::new();
    let mut pages = 0;
    loop {
        let page = read_file_diff_page(temp.path(), relative, cursor).unwrap();
        seen.push_str(&page.text);
        pages += 1;
        assert!(pages < 12);
        if let Some(next) = page.next_line {
            assert!(next > cursor);
            cursor = next;
        } else {
            break;
        }
    }
    assert!(pages > 1);
    assert!(seen.contains("+let staged_line_0000 = true;"));
    assert!(seen.contains("+let staged_line_1999 = true;"));
    assert_eq!(repo.head().unwrap().target(), head_before);
    assert_eq!(
        repo.index().unwrap().get_path(relative, 0).unwrap().id,
        staged_oid
    );
    assert_eq!(fs::read_to_string(path).unwrap(), staged_text);
}

#[test]
fn paged_preview_clips_oversized_single_line_with_explicit_warning() {
    let temp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(temp.path()).unwrap();
    let relative = Path::new("long.txt");
    let file = temp.path().join(relative);
    fs::write(&file, "old\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    let tree_id = index.write_tree().unwrap();
    index.write().unwrap();
    drop(index);
    let tree = repo.find_tree(tree_id).unwrap();
    let sig = git2::Signature::now("Alera Test", "test@local.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .unwrap();
    drop(tree);
    let changed = format!("{}\nEND\n", "很長🙂".repeat(MAX_PATCH_BYTES));
    fs::write(&file, &changed).unwrap();
    let mut cursor = 0;
    let mut clipped = false;
    let mut found_end = false;
    for _ in 0..8 {
        let page = read_file_diff_page(temp.path(), relative, cursor).unwrap();
        clipped |= page.clipped_long_line && page.text.contains("was clipped");
        found_end |= page.text.contains("+END");
        if let Some(next) = page.next_line {
            assert!(next > cursor);
            cursor = next;
        } else {
            break;
        }
    }
    assert!(
        clipped,
        "A single oversized line must not be shown as complete"
    );
    assert!(found_end, "Later complete lines must remain accessible");
    assert_eq!(fs::read_to_string(file).unwrap(), changed);
}
