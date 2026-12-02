//! Immutable, bounded projection for the central Git Graph viewport.
//! Build topology once per history snapshot, then draw only visible rows.
//! Searching retains full-history lane positions to avoid fabricated edges.

use crate::git_graph_layout::{layout_git_graph, GraphCommit, GraphLaneRow};
use crate::git_graph_search::GitGraphSearch;
use crate::git_history::{
    GitCommitRow, GitHistorySnapshot, GitMergedBranchVisibility, GitGraphBoundary, MAX_HISTORY_PAGE,
};
use std::ops::Range;

#[derive(Debug, Clone)]
pub struct PreparedGitGraphRow {
    pub commit: GitCommitRow,
    pub labels: Vec<String>,
    pub topology: Option<GraphLaneRow>,
    pub is_head: bool,
}

/// Boundary entries refer to an existing real row and never become Git
/// commits. Borrowed markers avoid allocating another history-sized vector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphViewportEntry<'a> {
    Commit(usize),
    Boundary{anchor:usize,boundary:&'a GitGraphBoundary},
}

#[derive(Debug)]
pub struct GraphViewportProjection {
    indices: std::sync::Arc<Vec<usize>>,
    // At most one entry per direction; positions are in display coordinates.
    insertions: Vec<(usize,usize,GitGraphBoundary)>,
}

impl GraphViewportProjection {
    pub fn new(indices:std::sync::Arc<Vec<usize>>,graph:&PreparedGitGraph,boundaries:Vec<GitGraphBoundary>)->Self {
        let mut insertions=Vec::with_capacity(boundaries.len().min(2));
        for boundary in boundaries.into_iter().take(2) {
            if let Some((position,anchor))=indices.iter().copied().enumerate().find(|(_,index)|
                graph.rows.get(*index).is_some_and(|row|row.commit.oid==boundary.anchor_oid)) {
                insertions.push((position,anchor,boundary));
            }
        }
        insertions.sort_by_key(|(position,_,_)|*position);
        for (offset,(position,_,_)) in insertions.iter_mut().enumerate(){*position+=offset;}
        Self{indices,insertions}
    }

    pub fn len(&self)->usize {self.indices.len()+self.insertions.len()}

    pub fn entry(&self,position:usize)->Option<GraphViewportEntry<'_>> {
        let mut offset=0;
        for (inserted,anchor,boundary) in &self.insertions {
            if *inserted==position{return Some(GraphViewportEntry::Boundary{anchor:*anchor,boundary});}
            if *inserted>position{break;}
            offset+=1;
        }
        self.indices.get(position.checked_sub(offset)?).copied().map(GraphViewportEntry::Commit)
    }

    /// Map only GPUI's requested viewport. In the ordinary no-boundary
    /// case the projection retains the original shared index allocation.
    pub fn viewport(&self,range:Range<usize>)->impl Iterator<Item=GraphViewportEntry<'_>> {
        let start=range.start.min(self.len());
        let end=range.end.min(self.len()).max(start);
        (start..end).filter_map(move |position|self.entry(position))
    }
}

#[derive(Debug, Clone)]
pub struct PreparedGitGraph {
    pub rows: Vec<PreparedGitGraphRow>,
    pub lane_count: usize,
    pub topology_error: Option<String>,
}

impl PreparedGitGraph {
    pub fn new(
        history: &GitHistorySnapshot,
        visibility: GitMergedBranchVisibility,
        sparse_search: bool,
    ) -> Self {
        let commits = history.display_commits(visibility);
        let layout = if sparse_search {
            None
        } else {
            Some(layout_git_graph(
                &commits
                    .iter()
                    .map(|row| GraphCommit {
                        oid: row.oid.clone(),
                        parents: row.parent_ids.clone(),
                    })
                    .collect::<Vec<_>>(),
            ))
        };
        let (rails, lane_count, topology_error) = match layout {
            Some(Ok(graph)) => (Some(graph.rows), graph.max_lanes, None),
            Some(Err(error)) => (None, 1, Some(error.message().to_owned())),
            None => (None, 1, None),
        };
        let head_tip = history
            .branches
            .iter()
            .find(|branch| branch.current)
            .map(|branch| branch.oid.as_str());
        let rows = commits
            .into_iter()
            .enumerate()
            .map(|(index, commit)| {
                let mut labels = commit.labels.clone();
                labels.sort_by_key(|label| {
                    if label == &history.current {
                        0
                    } else if label.starts_with("refs/tags/") {
                        1
                    } else if label.starts_with("refs/remotes/") {
                        3
                    } else {
                        2
                    }
                });
                let is_head = head_tip.is_some_and(|tip| tip == commit.oid);
                PreparedGitGraphRow {
                    commit,
                    labels,
                    topology: rails.as_ref().and_then(|rows| rows.get(index).cloned()),
                    is_head,
                }
            })
            .take(MAX_HISTORY_PAGE)
            .collect();
        Self {
            rows,
            lane_count,
            topology_error,
        }
    }

    /// Return original unfiltered indices; sparse matches do NOT rewire rails.
    pub fn matching_indices(&self, query: &GitGraphSearch, sparse_search: bool) -> Vec<usize> {
        // Empty filter and sparse global search need no string matching or
        // per-commit temporary label arrays on each GPUI render.
        if sparse_search || !query.is_active() {
            return (0..self.rows.len().min(MAX_HISTORY_PAGE)).collect();
        }
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                (sparse_search || query.commit(&row.commit)).then_some(index)
            })
            .take(MAX_HISTORY_PAGE)
            .collect()
    }

    /// Read only the window supplied by GPUI's uniform_list, even if it spans
    /// the end of the loaded history page. This mapping never creates UI elements.
    pub fn viewport_indices<'a>(matches: &'a [usize], range: Range<usize>) -> &'a [usize] {
        let start = range.start.min(matches.len());
        let end = range.end.min(matches.len()).max(start);
        &matches[start..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_history::{GitBranchRow, GitMergedBranchVisibility as Visibility};

    fn fixture(count: usize) -> GitHistorySnapshot {
        let commits = (0..count)
            .rev()
            .map(|i| GitCommitRow {
                oid: format!("commit-{i:04}"),
                short: format!("{i:04}"),
                subject: if i == 1 {
                    "needle unique".into()
                } else {
                    format!("commit {i}")
                },
                author: "Alera tester".into(),
                timestamp: 0,
                parents: usize::from(i > 0),
                parent_ids: if i > 0 {
                    vec![format!("commit-{:04}", i - 1)]
                } else {
                    vec![]
                },
                labels: if i == count - 1 {
                    vec!["main".into()]
                } else {
                    vec![]
                },
            })
            .collect();
        GitHistorySnapshot {
            current: "main".into(),
            repository_relative_root:Some(None),
            branches: vec![GitBranchRow {
                name: "main".into(),
                current: true,
                remote: false,
                favorite: false,
                tip: format!("{:04}", count.saturating_sub(1)),
                oid: format!("commit-{:04}", count.saturating_sub(1)),
            }],
            tags: vec![],
            remotes: vec![],
            commits,
            truncated: false,
            scanned_commits: count,
            scan_limit_reached: false,
            merged_branch_refs: vec![],
            merged_target_oid: None,
            tracking: None,
        }
    }

    #[test]
    fn complete_512_commit_page_retains_original_parent_lanes() {
        let prepared = PreparedGitGraph::new(&fixture(512), Visibility::ShowAll, false);
        assert_eq!(prepared.rows.len(), 512);
        assert_eq!(prepared.lane_count, 1);
        assert!(prepared.topology_error.is_none());
        assert!(prepared.rows[0].is_head);
        assert!(prepared.rows[0].topology.as_ref().unwrap().has_incoming == false);
        assert!(prepared.rows[511]
            .topology
            .as_ref()
            .unwrap()
            .edges
            .is_empty());
        let matches = prepared.matching_indices(&GitGraphSearch::parse(""), false);
        assert_eq!(matches.len(), 512);
        assert_eq!(
            PreparedGitGraph::viewport_indices(&matches, 0..18).len(),
            18
        );
        assert_eq!(
            PreparedGitGraph::viewport_indices(&matches, 500..525),
            &(500..512).collect::<Vec<_>>()
        );
        assert!(PreparedGitGraph::viewport_indices(&matches, 512..600).is_empty());
    }

    #[test]
    fn filtered_match_uses_original_topology_not_adjacent_filtered_commit() {
        let prepared = PreparedGitGraph::new(&fixture(512), Visibility::ShowAll, false);
        let matches = prepared.matching_indices(&GitGraphSearch::parse("message:needle"), false);
        assert_eq!(matches, vec![510]);
        assert_eq!(prepared.rows[matches[0]].commit.oid, "commit-0001");
        let row = prepared.rows[matches[0]].topology.as_ref().unwrap();
        assert_eq!(row.oid, "commit-0001");
        assert!(!row.edges.is_empty());
        // A sparse global search intentionally never shows incomplete rails.
        let sparse = PreparedGitGraph::new(&fixture(512), Visibility::ShowAll, true);
        assert!(sparse.rows.iter().all(|row| row.topology.is_none()));
        assert_eq!(
            sparse
                .matching_indices(&GitGraphSearch::parse("needle"), true)
                .len(),
            512
        );
    }

    #[test]
    fn tracking_projection_keeps_shared_large_page_and_materializes_only_viewport() {
        use crate::git_history::GitGraphBoundaryKind;
        let graph=PreparedGitGraph::new(&fixture(MAX_HISTORY_PAGE),Visibility::ShowAll,false);
        let indices=std::sync::Arc::new((0..graph.rows.len()).collect::<Vec<_>>());
        let boundary=|index:usize,kind|GitGraphBoundary{
            kind,anchor_oid:graph.rows[index].commit.oid.clone(),count:1,reference:"origin/main".into(),
        };
        let projection=GraphViewportProjection::new(indices.clone(),&graph,vec![
            boundary(4096,GitGraphBoundaryKind::Incoming),
            boundary(0,GitGraphBoundaryKind::Outgoing),
        ]);
        assert!(std::sync::Arc::ptr_eq(&indices,&projection.indices));
        assert_eq!(projection.insertions.len(),2);
        assert_eq!(projection.len(),indices.len()+2);
        assert!(matches!(projection.entry(0),Some(GraphViewportEntry::Boundary{anchor:0,..})));
        assert_eq!(projection.entry(1),Some(GraphViewportEntry::Commit(0)));
        let window=projection.viewport(4096..4100).collect::<Vec<_>>();
        assert_eq!(window[0],GraphViewportEntry::Commit(4095));
        assert!(matches!(window[1],GraphViewportEntry::Boundary{anchor:4096,..}));
        assert_eq!(window[2],GraphViewportEntry::Commit(4096));
        assert_eq!(window[3],GraphViewportEntry::Commit(4097));
        assert_eq!(projection.entry(projection.len()-1),Some(GraphViewportEntry::Commit(indices.len()-1)));
        assert!(projection.entry(projection.len()).is_none());
        let ordinary=GraphViewportProjection::new(indices.clone(),&graph,Vec::new());
        assert!(std::sync::Arc::ptr_eq(&indices,&ordinary.indices));
        assert!(ordinary.insertions.is_empty());
        assert_eq!(ordinary.viewport(100..110).count(),10);
    }

    #[test]
    fn central_graph_uses_virtualized_rows_not_eager_commit_children() {
        let center = include_str!("native_git_graph_center_ui.rs");
        assert!(center.contains("gpui::uniform_list("));
        assert!(center.contains("projection.viewport(range)"));
        assert!(center.contains("GraphViewportProjection::new"));
        assert!(!center.contains(".children(rows)"));
        let rows = include_str!("native_git_graph_rows_ui.rs");
        assert!(rows.contains("graph_lane_with_density"));
    }

    #[test]
    fn sidebar_uses_shared_virtual_projection_for_all_loaded_commits() {
        let rows=include_str!("native_git_graph_rows_ui.rs");
        let main=include_str!("main.rs");
        let center=include_str!("native_git_graph_center_ui.rs");
        assert!(rows.contains("git-sidebar-graph-virtual-commits"));
        assert!(rows.contains("projection.viewport(range)"));
        assert!(rows.contains("render_sidebar_git_commit(index,row"));
        assert!(main.contains("render_sidebar_git_history("));
        assert!(!main.contains("git_commit_rows.into_iter()"));
        assert!(!main.contains("Sidebar preview: first 512 commits"));
        assert!(center.contains("prepared_git_graph_for_filter"));
        let graph=PreparedGitGraph::new(&fixture(MAX_HISTORY_PAGE),Visibility::ShowAll,false);
        let indices=std::sync::Arc::new(graph.matching_indices(&GitGraphSearch::parse(""),false));
        let projection=GraphViewportProjection::new(indices,&graph,Vec::new());
        assert_eq!(projection.len(),MAX_HISTORY_PAGE);
        assert_eq!(projection.viewport(MAX_HISTORY_PAGE-5..MAX_HISTORY_PAGE+9).count(),5);
        assert_eq!(projection.entry(MAX_HISTORY_PAGE-1),Some(GraphViewportEntry::Commit(MAX_HISTORY_PAGE-1)));
    }

    #[test]
    fn real_git_history_513_commits_can_load_past_old_512_limit() {
        use git2::{Repository, Signature};
        use std::path::Path;
        use std::time::Instant;

        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        let signature = Signature::now("Alera", "test@example.invalid").unwrap();
        for i in 0..513 {
            std::fs::write(dir.path().join("timeline.txt"), format!("commit {i}\n")).unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("timeline.txt")).unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
            let parents = parent.iter().collect::<Vec<_>>();
            repo.commit(
                Some("HEAD"),
                &signature,
                &signature,
                &format!("history {i}"),
                &tree,
                &parents,
            )
            .unwrap();
            index.write().unwrap();
        }
        let options = crate::git_history::GitHistoryOptions {
            max_commits: 512,
            ..Default::default()
        };
        let start = Instant::now();
        let history = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
        let load_time = start.elapsed();
        assert_eq!(history.commits.len(), 512);
        assert!(history.truncated);
        let expanded = crate::git_history::GitHistoryOptions { max_commits: crate::git_history::next_history_limit(512).unwrap(), ..options };
        let history = GitHistorySnapshot::load_filtered(dir.path(), &expanded).unwrap();
        assert_eq!(history.commits.len(), 513);
        assert!(!history.truncated);
        let start = Instant::now();
        let prepared = PreparedGitGraph::new(&history, Visibility::ShowAll, false);
        let prep_time = start.elapsed();
        assert_eq!(prepared.rows.len(), 513);
        assert!(prepared.topology_error.is_none());
        let matches = prepared.matching_indices(&GitGraphSearch::parse(""), false);
        assert_eq!(
            PreparedGitGraph::viewport_indices(&matches, 0..20).len(),
            20
        );
        assert_eq!(
            PreparedGitGraph::viewport_indices(&matches, 495..513).len(),
            18
        );
        println!(
            "513 Git history page: initial load={load_time:?}, cached topology={prep_time:?}, visible rows=20/513"
        );
    }

    #[test]
    fn empty_graph_and_out_of_range_windows_do_not_panic() {
        let prepared = PreparedGitGraph::new(&fixture(0), Visibility::ShowAll, false);
        assert!(prepared.rows.is_empty());
        assert!(prepared
            .matching_indices(&GitGraphSearch::parse(""), false)
            .is_empty());
        assert!(PreparedGitGraph::viewport_indices(&[], 100..999).is_empty());
    }
}
