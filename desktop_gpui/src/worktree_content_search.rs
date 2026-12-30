//! Read-only content search over the selected Git repository's real worktrees.
//! Each result carries its owning checkout. Never reinterpret a relative hit
//! against the currently active workspace (two worktrees may have same paths).
use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::project_search::{ContentMatch, ContentSearchOptions, ProjectSearch, SearchLimits};
use crate::worktree_manager::WorktreeManager;

const MAX_SEARCH_WORKTREES: usize = 24;
const MAX_COMBINED_MATCHES: usize = 1_000;
const MAX_MATCHES_PER_WORKTREE: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeContentScope {
    Current,
    AllWorktrees,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeContentMatch {
    pub root: PathBuf,
    pub branch: Option<String>,
    pub hit: ContentMatch,
}

/// Fixed single-line content fields, plus optional reference file headers.
/// Shared by the native renderer and its geometry/interaction fixtures.
pub const CONTENT_RESULT_ROW_HEIGHT: f32 = 72.0;
pub const REFERENCE_RESULT_ROW_HEIGHT: f32 = 48.0;
pub const REFERENCE_HEADER_HEIGHT: f32 = 32.0;

/// Group headers are keyed by checkout AND relative path, even when the same
/// file exists in more than one worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentResultRow {
    File { first: usize, count: usize },
    Match(usize),
}

pub type ContentFileKey = (PathBuf, PathBuf);

pub fn content_file_key(hit: &WorktreeContentMatch) -> ContentFileKey {
    (hit.root.clone(), hit.hit.path.clone())
}

pub fn grouped_content_rows(
    matches: &[WorktreeContentMatch],
    collapsed: &HashSet<ContentFileKey>,
) -> Vec<ContentResultRow> {
    let mut rows = Vec::with_capacity(matches.len().saturating_mul(2));
    let mut first = 0;
    while first < matches.len() {
        let key = content_file_key(&matches[first]);
        let mut end = first + 1;
        while end < matches.len()
            && matches[end].root == key.0 && matches[end].hit.path == key.1
        {
            end += 1;
        }
        rows.push(ContentResultRow::File { first, count: end - first });
        if !collapsed.contains(&key) {
            rows.extend((first..end).map(ContentResultRow::Match));
        }
        first = end;
    }
    rows
}

/// Directory keys are independently scoped by checkout. Empty relative path
/// denotes that checkout's root header in all-worktree tree view.
pub type ContentDirectoryKey = (PathBuf, PathBuf);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentDisplayRow {
    Directory { key: ContentDirectoryKey, first: usize, count: usize, depth: usize },
    File { first: usize, count: usize, depth: usize },
    Match { index: usize, depth: usize },
}

#[derive(Default)]
struct ResultDirectory {
    children: std::collections::BTreeMap<PathBuf, ResultDirectory>,
    files: Vec<(usize, usize)>,
    first: usize,
    count: usize,
}

impl ResultDirectory {
    fn insert(&mut self, directories: &[PathBuf], first: usize, count: usize) {
        if self.count == 0 { self.first = first; }
        self.count += count;
        if let Some((name, rest)) = directories.split_first() {
            self.children.entry(name.clone()).or_default().insert(rest, first, count);
        } else {
            self.files.push((first, count));
        }
    }

    fn append(&self, root: &Path, path: &Path, depth: usize, show_header: bool,
        matches: &[WorktreeContentMatch], collapsed_files: &HashSet<ContentFileKey>,
        collapsed_dirs: &HashSet<ContentDirectoryKey>, rows: &mut Vec<ContentDisplayRow>)
    {
        let depth = if show_header {
            let key = (root.to_path_buf(), path.to_path_buf());
            let collapsed = collapsed_dirs.contains(&key);
            rows.push(ContentDisplayRow::Directory { key, first: self.first, count: self.count, depth });
            if collapsed { return; }
            depth + 1
        } else { depth };
        for (name, child) in &self.children {
            child.append(root, &path.join(name), depth, true, matches, collapsed_files, collapsed_dirs, rows);
        }
        for &(first, count) in &self.files {
            rows.push(ContentDisplayRow::File { first, count, depth });
            if !collapsed_files.contains(&content_file_key(&matches[first])) {
                rows.extend((first..first+count).map(|index| ContentDisplayRow::Match { index, depth: depth + 1 }));
            }
        }
    }
}

pub fn content_display_rows(
    matches: &[WorktreeContentMatch], collapsed_files: &HashSet<ContentFileKey>,
    collapsed_dirs: &HashSet<ContentDirectoryKey>, tree: bool, all_worktrees: bool,
) -> Vec<ContentDisplayRow> {
    if !tree {
        return grouped_content_rows(matches, collapsed_files).into_iter().map(|row| match row {
            ContentResultRow::File { first, count } => ContentDisplayRow::File { first, count, depth: 0 },
            ContentResultRow::Match(index) => ContentDisplayRow::Match { index, depth: 1 },
        }).collect();
    }
    let mut roots = Vec::<(PathBuf, ResultDirectory)>::new();
    let mut root_indices = std::collections::HashMap::new();
    for row in grouped_content_rows(matches, &HashSet::new()) {
        let ContentResultRow::File { first, count } = row else { continue; };
        let hit = &matches[first];
        let index = *root_indices.entry(hit.root.clone()).or_insert_with(|| {
            roots.push((hit.root.clone(), ResultDirectory::default()));
            roots.len() - 1
        });
        let directories: Vec<PathBuf> = hit.hit.path.parent().into_iter()
            .flat_map(Path::components).map(|part| PathBuf::from(part.as_os_str())).collect();
        roots[index].1.insert(&directories, first, count);
    }
    let mut rows = Vec::new();
    for (root, directory) in roots {
        directory.append(&root, Path::new(""), 0, all_worktrees,
            matches, collapsed_files, collapsed_dirs, &mut rows);
    }
    rows
}

pub fn content_directory_keys(matches: &[WorktreeContentMatch], all_worktrees: bool) -> HashSet<ContentDirectoryKey> {
    let mut keys = HashSet::new();
    for hit in matches {
        for parent in hit.hit.path.ancestors().skip(1) {
            if all_worktrees || !parent.as_os_str().is_empty() {
                keys.insert((hit.root.clone(), parent.to_path_buf()));
            }
        }
    }
    keys
}

pub const GROUPED_CONTENT_ROW_HEIGHT: f32 = 30.0;

/// A file header belongs to the exact checkout and relative file, not the
/// current viewport's first row. This also handles a viewport beginning mid-file.
pub fn reference_starts_file(matches: &[WorktreeContentMatch], index: usize) -> bool {
    matches.get(index).is_some_and(|hit| {
        index == 0 || matches.get(index - 1).is_none_or(|previous| {
            previous.root != hit.root || previous.hit.path != hit.hit.path
        })
    })
}

/// A linked checkout may physically live inside its primary checkout's
/// .worktrees/ directory. Containment is NOT ownership: route by the exact
/// registered Worktree root from the search result.
pub fn worktree_hit_requires_switch(active_root: &Path, hit: &WorktreeContentMatch) -> bool {
    active_root != hit.root
}

impl WorktreeContentMatch {
    /// The file must still resolve to this exact checkout at click time.
    /// Never join the result to the *currently active* workspace root.
    pub fn checked_path(&self) -> io::Result<PathBuf> {
        let search = ProjectSearch::new(&self.root)?;
        if search.root() != self.root {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "Search hit no longer belongs to its original worktree",
            ));
        }
        search.checked_hit_path(&self.hit.path)
    }

    pub fn label(&self) -> String {
        let display = self.branch.clone().unwrap_or_else(|| {
            self.root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "detached worktree".to_owned())
        });
        format!("{display} · {}", self.root.display())
    }
}

#[derive(Debug, Default)]
pub struct WorktreeContentResults {
    pub matches: Vec<WorktreeContentMatch>,
    pub truncated: bool,
    pub searched_worktrees: usize,
    pub skipped_worktrees: usize,
}

/// Called only from the GPUI background worker. All-worktree mode discovers
/// Git's actual registered checkouts rather than crawling arbitrary folders.
/// A single unreadable linked checkout causes a partial result, not a silent
/// result from the wrong workspace.
pub fn search_worktree_contents(
    active_root: &Path,
    query: &str,
    scope: WorktreeContentScope,
) -> io::Result<WorktreeContentResults> {
    search_worktree_contents_with_options(active_root, query, scope, ContentSearchOptions::default())
}

pub fn search_worktree_contents_with_options(
    active_root: &Path,
    query: &str,
    scope: WorktreeContentScope,
    options: ContentSearchOptions,
) -> io::Result<WorktreeContentResults> {
    search_worktree_contents_impl(active_root, query, scope, options, None)
}

pub fn search_worktree_contents_with_filters(
    active_root: &Path, query: &str, scope: WorktreeContentScope, options: ContentSearchOptions,
    filters: &crate::project_search::SearchPathFilters, cancellation: &std::sync::atomic::AtomicBool,
) -> io::Result<WorktreeContentResults> {
    search_worktree_contents_impl(active_root, query, scope, options, Some((filters, cancellation)))
}

fn search_worktree_contents_impl(
    active_root: &Path, query: &str, scope: WorktreeContentScope, options: ContentSearchOptions,
    filters: Option<(&crate::project_search::SearchPathFilters, &std::sync::atomic::AtomicBool)>,
) -> io::Result<WorktreeContentResults> {
    // Validate before scanning all worktrees; an invalid regex is not a
    // skipped checkout. The first root always exists.
    let active_root = dunce::canonicalize(active_root)?;
    let mut roots = vec![(active_root.clone(), None)];
    let mut out = WorktreeContentResults::default();
    if scope == WorktreeContentScope::AllWorktrees {
        let entries = WorktreeManager::discover(&active_root)?.list()?;
        let mut seen = HashSet::from([active_root.clone()]);
        for entry in entries {
            if entry.prunable {
                out.skipped_worktrees += 1;
                continue;
            }
            let Ok(root) = dunce::canonicalize(&entry.path) else {
                out.skipped_worktrees += 1;
                continue;
            };
            if root == active_root {
                roots[0].1 = entry.branch;
            } else if seen.insert(root.clone()) {
                roots.push((root, entry.branch));
            }
        }
        if roots.len() > MAX_SEARCH_WORKTREES {
            roots.truncate(MAX_SEARCH_WORKTREES);
            out.truncated = true;
        }
    }

    for (root, branch) in roots {
        let scan = ProjectSearch::new(&root).and_then(|search| {
            let limits = if scope == WorktreeContentScope::Current {
                SearchLimits::default()
            } else {
                SearchLimits { max_results: MAX_MATCHES_PER_WORKTREE, ..SearchLimits::default() }
            };
            if let Some((filters, cancellation)) = filters {
                search.search_with_filters(query, limits, options, filters, cancellation)
            } else {
                search.search_with_options(query, limits, options)
            }
        });
        let result = match scan {
            Ok(result) => result,
            Err(error) if matches!(error.kind(), ErrorKind::InvalidInput | ErrorKind::Interrupted) => return Err(error),
            Err(error) if scope == WorktreeContentScope::AllWorktrees => {
                let _ = error;
                out.skipped_worktrees += 1;
                continue;
            }
            Err(error) => return Err(error),
        };
        out.searched_worktrees += 1;
        out.truncated |= result.truncated;
        for hit in result.matches {
            if out.matches.len() == MAX_COMBINED_MATCHES {
                out.truncated = true;
                break;
            }
            out.matches.push(WorktreeContentMatch {
                root: root.clone(),
                branch: branch.clone(),
                hit,
            });
        }
    }
    if out.skipped_worktrees != 0 {
        out.truncated = true;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::{Repository, Signature};
    use std::fs;

    #[test]
    fn content_groups_preserve_exact_worktree_identity_and_match_indices() {
        let hit = |root: &str, path: &str, line| WorktreeContentMatch {
            root: root.into(), branch: None,
            hit: ContentMatch { path: path.into(), line, column: 1, snippet: "needle".into(), snippet_match: 0..6 },
        };
        let matches = [
            hit("first", "same.rs", 1),
            hit("first", "same.rs", 2),
            hit("second", "same.rs", 4),
        ];
        let mut collapsed = HashSet::new();
        assert_eq!(grouped_content_rows(&matches, &collapsed), [
            ContentResultRow::File { first: 0, count: 2 },
            ContentResultRow::Match(0), ContentResultRow::Match(1),
            ContentResultRow::File { first: 2, count: 1 }, ContentResultRow::Match(2),
        ]);
        collapsed.insert(content_file_key(&matches[0]));
        assert_eq!(grouped_content_rows(&matches, &collapsed), [
            ContentResultRow::File { first: 0, count: 2 },
            ContentResultRow::File { first: 2, count: 1 }, ContentResultRow::Match(2),
        ]);
        assert!(grouped_content_rows(&[], &collapsed).is_empty());
    }

    #[test]
    fn content_tree_preserves_directory_counts_and_checkout_identity() {
        let hit = |root: &str, path: &str, line| WorktreeContentMatch {
            root: root.into(), branch: None,
            hit: ContentMatch { path: path.into(), line, column: 1, snippet: "needle".into(), snippet_match: 0..6 },
        };
        let matches = [
            hit("first", "src/deep/a.rs", 1), hit("first", "src/deep/a.rs", 2),
            hit("first", "src/z.rs", 3), hit("first", "root.rs", 4),
            hit("second", "src/deep/a.rs", 5),
        ];
        let files = HashSet::new();
        let mut dirs = HashSet::new();
        let key = (PathBuf::from("first"), PathBuf::from("src"));
        let rows = content_display_rows(&matches, &files, &dirs, true, true);
        assert!(rows.contains(&ContentDisplayRow::Directory { key: key.clone(), first: 0, count: 3, depth: 1 }));
        assert!(rows.contains(&ContentDisplayRow::File { first: 0, count: 2, depth: 3 }));
        assert!(rows.contains(&ContentDisplayRow::Match { index: 1, depth: 4 }));
        dirs.insert(key);
        let collapsed = content_display_rows(&matches, &files, &dirs, true, true);
        assert!(!collapsed.iter().any(|r| matches!(r, ContentDisplayRow::Match { index: 0..=2, .. })));
        assert!(collapsed.iter().any(|r| matches!(r, ContentDisplayRow::Match { index: 4, .. })));
        let flat = content_display_rows(&matches, &files, &dirs, false, true);
        assert_eq!(flat.len(), 9);
        assert!(flat.iter().all(|r| !matches!(r, ContentDisplayRow::Directory { .. })));
        assert_eq!(content_directory_keys(&matches, true).len(), 6);
        assert_eq!(content_directory_keys(&matches, false).len(), 4);
    }

    #[test]
    fn reference_headers_are_absolute_to_the_logical_result_set() {
        let hit = |root: &str, path: &str, line| WorktreeContentMatch {
            root: root.into(), branch: None,
            hit: ContentMatch { path: path.into(), line, column: 1, snippet: "needle".into(), snippet_match: 0..6 },
        };
        let rows = [
            hit("first", "same.rs", 1),
            hit("first", "same.rs", 2),
            hit("first", "other.rs", 1),
            hit("second", "other.rs", 1),
            hit("second", "other.rs", 2),
        ];
        let headers: Vec<_> = (0..rows.len()).filter(|i| reference_starts_file(&rows, *i)).collect();
        assert_eq!(headers, [0, 2, 3]);
        assert!(!reference_starts_file(&rows, 1));
        assert!(!reference_starts_file(&rows, 4));
        assert!(!reference_starts_file(&rows, usize::MAX));
        assert!(!reference_starts_file(&[], 0));
    }

    fn two_worktrees_with_same_relative_file() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("primary");
        fs::create_dir_all(&root).unwrap();
        let repo = Repository::init(&root).unwrap();
        fs::write(root.join("README"), "initial").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("README")).unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let identity = Signature::now("E05 Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &identity, &identity, "first", &tree, &[])
            .unwrap();
        drop(tree);
        drop(repo);
        let linked = WorktreeManager::discover(&root)
            .unwrap()
            .create("feature/e05-second")
            .unwrap();
        for tree in [&root, &linked] {
            fs::create_dir_all(tree.join("src")).unwrap();
        }
        fs::write(root.join("src/same.txt"), "needle primary text").unwrap();
        fs::write(linked.join("src/same.txt"), "needle linked text").unwrap();
        (
            tmp,
            dunce::canonicalize(root).unwrap(),
            dunce::canonicalize(linked).unwrap(),
        )
    }

    #[test]
    fn e05_scopes_results_to_exact_worktree_with_duplicate_relative_paths() {
        let (_fixture, main, linked) = two_worktrees_with_same_relative_file();
        let current =
            search_worktree_contents(&main, "needle", WorktreeContentScope::Current).unwrap();
        assert_eq!(current.searched_worktrees, 1);
        assert_eq!(current.matches.len(), 1);
        assert_eq!(
            current.matches[0].checked_path().unwrap(),
            main.join("src/same.txt")
        );

        let all =
            search_worktree_contents(&main, "needle", WorktreeContentScope::AllWorktrees).unwrap();
        assert_eq!(all.searched_worktrees, 2);
        assert_eq!(all.matches.len(), 2);
        assert!(!all.truncated);
        let first = all.matches.iter().find(|hit| hit.root == main).unwrap();
        let second = all.matches.iter().find(|hit| hit.root == linked).unwrap();
        assert_eq!(
            first.hit.path, second.hit.path,
            "deliberately same relative file"
        );
        assert_eq!(first.checked_path().unwrap(), main.join("src/same.txt"));
        assert_eq!(second.checked_path().unwrap(), linked.join("src/same.txt"));
        assert_eq!(
            fs::read_to_string(second.checked_path().unwrap()).unwrap(),
            "needle linked text"
        );
        assert!(second.label().contains("feature/e05-second"));

        let from_linked =
            search_worktree_contents(&linked, "needle", WorktreeContentScope::AllWorktrees)
                .unwrap();
        assert_eq!(from_linked.matches.len(), 2, "search from either checkout");
    }

    #[test]
    fn search_modes_isolate_registered_checkouts_outside_managed_directory() {
        use crate::project_search::SearchPathFilters;
        use std::sync::atomic::AtomicBool;

        let (_fixture, main, linked) = two_worktrees_with_same_relative_file();
        // Do not depend on the conventional .worktrees directory exclusion.
        let repo = Repository::open(&main).unwrap();
        let custom = main.join("custom-checkout");
        repo.worktree("custom-checkout", &custom, None).unwrap();
        let custom = dunce::canonicalize(custom).unwrap();
        fs::create_dir_all(custom.join("src")).unwrap();
        fs::write(custom.join("src/same.txt"), "needle custom text").unwrap();
        // A different repository is not a registered checkout of this repo.
        let unrelated = main.join("unrelated");
        Repository::init(&unrelated).unwrap();
        fs::write(unrelated.join("source.txt"), "needle unrelated text").unwrap();

        let cancel = AtomicBool::new(false);
        for filters in [None, Some(false), Some(true)] {
            let scan = |root: &Path, scope| match filters {
                None => search_worktree_contents(root, "needle", scope),
                Some(include_ignored) => search_worktree_contents_with_filters(
                    root, "needle", scope, ContentSearchOptions::default(),
                    &SearchPathFilters { include_ignored, ..Default::default() }, &cancel),
            };
            let current = scan(&main, WorktreeContentScope::Current).unwrap();
            assert_eq!(current.searched_worktrees, 1);
            assert_eq!(current.matches.len(), 2);
            assert!(current.matches.iter().all(|hit| hit.root == main));
            assert_eq!(current.matches.iter().map(|hit| hit.hit.path.clone()).collect::<Vec<_>>(),
                [PathBuf::from("src/same.txt"), PathBuf::from("unrelated/source.txt")]);
            let custom_only = scan(&custom, WorktreeContentScope::Current).unwrap();
            assert_eq!(custom_only.matches.len(), 1);
            assert_eq!(custom_only.matches[0].checked_path().unwrap(), custom.join("src/same.txt"));

            for starting_root in [&main, &custom] {
                let all = scan(starting_root, WorktreeContentScope::AllWorktrees).unwrap();
                assert_eq!(all.searched_worktrees, 3);
                assert_eq!(all.skipped_worktrees, 0);
                assert!(!all.truncated);
                assert_eq!(all.matches.len(), 4, "no duplicate linked checkout hits");
                for owner in [&main, &linked, &custom] {
                    let matching = all.matches.iter().filter(|hit| &hit.root == owner && hit.hit.path == Path::new("src/same.txt")).collect::<Vec<_>>();
                    assert_eq!(matching.len(), 1);
                    assert_eq!(matching[0].checked_path().unwrap(), owner.join("src/same.txt"));
                }
                assert!(all.matches.iter().any(|hit| hit.root == main && hit.hit.path == Path::new("unrelated/source.txt")));
            }
        }
    }

    #[test]
    fn e05_same_relative_file_opens_owner_after_explicit_worktree_selection() {
        let (_fixture, main, linked) = two_worktrees_with_same_relative_file();
        let found =
            search_worktree_contents(&main, "needle", WorktreeContentScope::AllWorktrees).unwrap();
        let linked_hit = found.matches.iter().find(|hit| hit.root == linked).unwrap();
        let destination = linked_hit.checked_path().unwrap();
        assert!(worktree_hit_requires_switch(&main, linked_hit));
        assert!(!worktree_hit_requires_switch(&linked, linked_hit));

        // The primary and linked checkout deliberately share one *relative*
        // file name. Never reconstruct a linked hit under the old root.
        let wrong = main.join(&linked_hit.hit.path);
        let mut original = crate::model::WorkbenchModel::new(&main).unwrap();
        assert!(original.open_path(&wrong));
        assert_eq!(original.content(), "needle primary text");
        assert_ne!(wrong, destination);

        // The handler must select the owning checkout BEFORE opening the
        // resolved absolute path, even if .worktrees physically nests under
        // the primary checkout directory.
        let mut selected = crate::model::WorkbenchModel::new(&linked).unwrap();
        assert!(selected.open_path(&destination));
        assert_eq!(selected.selected_path(), Some(destination.as_path()));
        assert_eq!(selected.content(), "needle linked text");
    }

    #[test]
    fn stale_hit_cannot_open_newly_registered_nested_worktree() {
        let (_fixture, main, _linked) = two_worktrees_with_same_relative_file();
        let future = main.join("future-checkout");
        fs::create_dir_all(future.join("src")).unwrap();
        let same_file = future.join("src/same.txt");
        fs::write(&same_file, "needle ordinary folder").unwrap();
        let results = search_worktree_contents(&main, "needle", WorktreeContentScope::Current).unwrap();
        let stale = results.matches.iter()
            .find(|hit| hit.hit.path == Path::new("future-checkout/src/same.txt")).unwrap();
        assert_eq!(stale.checked_path().unwrap(), same_file);

        // A real registered linked checkout now owns this path. The file
        // is still present at the same absolute address, but not in main.
        fs::remove_dir_all(&future).unwrap();
        let repo = Repository::open(&main).unwrap();
        repo.worktree("future-checkout", &future, None).unwrap();
        fs::create_dir_all(future.join("src")).unwrap();
        fs::write(&same_file, "needle new checkout").unwrap();
        assert_eq!(stale.checked_path().unwrap_err().kind(), ErrorKind::PermissionDenied);
        let fresh = search_worktree_contents(&future, "needle", WorktreeContentScope::Current).unwrap();
        assert_eq!(fresh.matches.len(), 1);
        assert_eq!(fresh.matches[0].checked_path().unwrap(), same_file);
    }

    #[test]
    fn hit_validation_rejects_metadata_generated_directories_and_directory_paths() {
        let (_fixture, main, linked) = two_worktrees_with_same_relative_file();
        let results = search_worktree_contents(&main, "needle", WorktreeContentScope::Current).unwrap();
        let hit = &results.matches[0];
        let mut candidate = hit.clone();
        fs::create_dir_all(main.join("target")).unwrap();
        fs::write(main.join("target/generated.txt"), "needle").unwrap();
        fs::write(main.join(".gitignore"), "# needle").unwrap();
        for path in [".git/config", "target/generated.txt", "src", "", "../src/same.txt"] {
            candidate.hit.path = PathBuf::from(path);
            assert!(candidate.checked_path().is_err(), "{path}");
        }
        candidate.hit.path = PathBuf::from(".gitignore");
        assert_eq!(candidate.checked_path().unwrap(), main.join(".gitignore"));
        // A normal file named 'target' is not an excluded generated directory.
        fs::write(main.join("src/target"), "needle").unwrap();
        candidate.hit.path = PathBuf::from("src/target");
        assert_eq!(candidate.checked_path().unwrap(), main.join("src/target"));
        let child = search_worktree_contents(&linked, "needle", WorktreeContentScope::Current).unwrap();
        assert_eq!(child.matches[0].checked_path().unwrap(), linked.join("src/same.txt"));
    }

    #[cfg(windows)]
    #[test]
    fn hit_validation_refuses_junction_redirect_inside_original_workspace() {
        let root = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(root.path()).unwrap();
        let dir = root.join("original");
        let alternate = root.join("alternate");
        fs::create_dir(&dir).unwrap();
        fs::create_dir(&alternate).unwrap();
        fs::write(dir.join("a.txt"), "needle original").unwrap();
        fs::write(alternate.join("a.txt"), "different file").unwrap();
        let results = search_worktree_contents(&root, "needle", WorktreeContentScope::Current).unwrap();
        let hit = &results.matches[0];
        assert_eq!(hit.checked_path().unwrap(), dir.join("a.txt"));
        fs::remove_file(dir.join("a.txt")).unwrap();
        fs::remove_dir(&dir).unwrap();
        let result = alera_core::child_process::windowless_command("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(&dir).arg(&alternate).output().unwrap();
        assert!(result.status.success(), "junction setup failed");
        let validation = hit.checked_path();
        fs::remove_dir(&dir).unwrap();
        assert_eq!(validation.unwrap_err().kind(), ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(alternate.join("a.txt")).unwrap(), "different file");
    }

    #[cfg(unix)]
    #[test]
    fn hit_validation_refuses_symlink_redirect_inside_original_workspace() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("original");
        let alternate = root.path().join("alternate");
        fs::create_dir(&dir).unwrap();
        fs::create_dir(&alternate).unwrap();
        fs::write(dir.join("a.txt"), "needle original").unwrap();
        fs::write(alternate.join("a.txt"), "different file").unwrap();
        let results = search_worktree_contents(root.path(), "needle", WorktreeContentScope::Current).unwrap();
        let hit = &results.matches[0];
        fs::remove_file(dir.join("a.txt")).unwrap();
        std::os::unix::fs::symlink(alternate.join("a.txt"), dir.join("a.txt")).unwrap();
        assert_eq!(hit.checked_path().unwrap_err().kind(), ErrorKind::PermissionDenied);
        fs::remove_file(dir.join("a.txt")).unwrap();
        fs::remove_dir(&dir).unwrap();
        std::os::unix::fs::symlink(&alternate, &dir).unwrap();
        assert_eq!(hit.checked_path().unwrap_err().kind(), ErrorKind::PermissionDenied);
    }

    #[test]
    fn e05_deleted_or_escaped_hit_is_never_opened_from_another_workspace() {
        let (_fixture, main, linked) = two_worktrees_with_same_relative_file();
        let mut results =
            search_worktree_contents(&main, "needle", WorktreeContentScope::AllWorktrees).unwrap();
        let linked_hit = results
            .matches
            .iter()
            .find(|hit| hit.root == linked)
            .unwrap();
        fs::remove_file(linked_hit.checked_path().unwrap()).unwrap();
        assert!(
            linked_hit.checked_path().is_err(),
            "stale destination refused"
        );
        let escaped = results.matches.first_mut().unwrap();
        escaped.hit.path = PathBuf::from("../src/same.txt");
        assert!(
            escaped.checked_path().is_err(),
            "relative path escape refused"
        );
    }
}
