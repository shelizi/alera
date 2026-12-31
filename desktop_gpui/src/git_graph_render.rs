//! Immutable, bounded projection for the central Git Graph viewport.
//! Build topology once per history snapshot, then draw only visible rows.
//! Searching retains full-history lane positions to avoid fabricated edges.

use crate::git_graph_layout::{layout_git_graph_for_render_incremental, GraphCommitView, GraphLaneRow, GraphLayoutContinuation, GraphLayoutError, LaneTints, CURRENT_LANE_COLOR, SELECTED_LANE_COLOR, UPSTREAM_LANE_COLOR};
use crate::git_graph_search::{GitGraphSearch,NormalizedCommitSearch};
use crate::git_history::{
    GitCommitRow, GitHistorySnapshot, GitMergedBranchVisibility, GitGraphBoundary, MAX_HISTORY_PAGE,
};
use std::{ops::Range, sync::Arc};

impl GraphCommitView for GitCommitRow {
    fn oid(&self) -> &str { &self.oid }
    fn parents(&self) -> &[String] { &self.parent_ids }
}

#[derive(Debug, Clone)]
pub struct PreparedGitGraphRow {
    pub commit: GitCommitRow,
    pub labels: Arc<[String]>,
    pub topology: Option<Arc<GraphLaneRow>>,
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

    /// Map a real commit's identity (not its old display ordinal) through
    /// filtering and the optional two tracking insertions.
    pub fn commit_position(&self,graph:&PreparedGitGraph,oid:&str)->Option<usize>{
        let mut position=self.indices.iter().position(|&index|
            graph.rows.get(index).is_some_and(|row|row.commit.oid==oid))?;
        // Tracking entries are sorted in final display coordinates. A marker
        // at the same position precedes its real commit.
        for (inserted,_,_) in &self.insertions {
            if *inserted>position {break;}
            position+=1;
        }
        Some(position)
    }

    /// Common append-only expansion keeps the exact old ordinal; a refresh
    /// with a few new commits or changed tracking markers moves it slightly.
    /// Check at most 34 candidate positions, without allocating a page index.
    /// A positional hint is never accepted without checking the real SHA.
    fn hinted_commit_position(&self,graph:&PreparedGitGraph,oid:&str,
        old_position:usize,previous_len:usize,
    )->Option<usize>{
        // Malformed topologies may contain duplicate IDs. Preserve the
        // existing first-match behavior on that exceptional path.
        if graph.topology_error.is_some(){return None;}
        let shifted=if self.len()>=previous_len {
            old_position.checked_add(self.len()-previous_len)
        }else{
            old_position.checked_sub(previous_len-self.len())
        };
        let matches=|position|matches!(self.entry(position),
            Some(GraphViewportEntry::Commit(index)) if graph.rows.get(index).is_some_and(|row|row.commit.oid==oid));
        if matches(old_position){return Some(old_position);}
        if let Some(position)=shifted.filter(|&position|position!=old_position){
            if matches(position){return Some(position);}
        }
        // The second base also covers inserted/removed boundary markers.
        for distance in 1..=8{
            for base in [Some(old_position),shifted].into_iter().flatten(){
                for position in [base.checked_add(distance),base.checked_sub(distance)].into_iter().flatten(){
                    if matches(position){return Some(position);}
                }
            }
        }
        None
    }

    fn real_oid<'a>(&self,graph:&'a PreparedGitGraph,position:usize)->Option<&'a str>{
        let index=match self.entry(position)?{
            GraphViewportEntry::Commit(index)=>index,
            GraphViewportEntry::Boundary{anchor,..}=>anchor,
        };
        graph.rows.get(index).map(|row|row.commit.oid.as_str())
    }

    /// Preserve the exact displayed row across a replacement history page.
    /// Tracking markers match by kind and anchor OID. If a marker disappears,
    /// use its real commit. If a commit disappears (rewrite, truncation, etc.),
    /// prefer the closest surviving old commit, older on equal distance.
    /// Linear in the page size even when no old commit survives.
    pub fn remap_reading_position(
        &self,previous:&Self,previous_graph:&PreparedGitGraph,
        graph:&PreparedGitGraph,old_position:usize,
    )->Option<usize>{
        if self.indices.is_empty(){return None;}
        let old_position=old_position.min(previous.len().checked_sub(1)?);
        let oid=previous.real_oid(previous_graph,old_position)?;
        if let Some(GraphViewportEntry::Boundary{boundary,..})=previous.entry(old_position){
            if let Some((position,_,_))=self.insertions.iter().find(|(_,_,marker)|
                marker.kind==boundary.kind && marker.anchor_oid==oid){
                return Some(*position);
            }
        }
        if let Some(position)=self.hinted_commit_position(graph,oid,old_position,previous.len()){
            return Some(position);
        }
        if let Some(position)=self.commit_position(graph,oid){return Some(position);}
        // Build a borrowed lookup only on the uncommon missing-anchor path.
        // Do not repeatedly scan the replacement page for each old neighbor.
        let positions:std::collections::HashMap<&str,usize>=self.viewport(0..self.len())
            .enumerate().filter_map(|(position,entry)|match entry{
                GraphViewportEntry::Commit(index)=>graph.rows.get(index).map(|row|(row.commit.oid.as_str(),position)),
                GraphViewportEntry::Boundary{..}=>None,
            }).collect();
        for distance in 1..previous.len(){
            for candidate in [old_position.checked_add(distance),old_position.checked_sub(distance)].into_iter().flatten(){
                if let Some(position)=previous.real_oid(previous_graph,candidate)
                    .and_then(|oid|positions.get(oid)){
                    return Some(*position);
                }
            }
        }
        None
    }

    /// Map only GPUI's requested viewport. In the ordinary no-boundary
    /// case the projection retains the original shared index allocation.
    pub fn viewport(&self,range:Range<usize>)->impl Iterator<Item=GraphViewportEntry<'_>> {
        let start=range.start.min(self.len());
        let end=range.end.min(self.len()).max(start);
        (start..end).filter_map(move |position|self.entry(position))
    }
}

/// Observe real multi-row virtual viewports, not the single-row sizing probe.
/// Each installed page starts with a fresh baseline, so a refresh, clamped
/// offset or passive repaint cannot recursively load the entire history.
#[derive(Debug, Default)]
pub struct GraphAutoPage {
    last_start: Option<usize>,
    last_end: usize,
}

impl GraphAutoPage {
    pub fn observe(&mut self, range: &Range<usize>, count: usize, ahead: usize) -> bool {
        if range.end.saturating_sub(range.start) < 2 || range.start >= count {
            return false;
        }
        let end = range.end.min(count);
        let advanced = self.last_start.replace(range.start).is_some_and(|old| range.start > old);
        self.last_end = end;
        advanced && count.saturating_sub(end) <= ahead
    }

    pub fn near_end(&self, count: usize, ahead: usize) -> bool {
        self.last_start.is_some() && count.saturating_sub(self.last_end) <= ahead
    }
}

/// Keep the number of instantiated native submenu entities bounded at
/// every level, even for a commit with thousands of references. Ranges
/// are half-open offsets into the shared prepared labels, never copies.
pub const GRAPH_REF_PAGE_SIZE: usize = 40;
const GRAPH_REF_GROUP_FANOUT: usize = 32;

pub fn graph_ref_overflow_ranges(range: Range<usize>) -> Vec<Range<usize>> {
    let pages = range.len().div_ceil(GRAPH_REF_PAGE_SIZE);
    if pages == 0 { return Vec::new(); }
    let step = pages.div_ceil(GRAPH_REF_GROUP_FANOUT).saturating_mul(GRAPH_REF_PAGE_SIZE);
    (range.start..range.end).step_by(step)
        .map(|start| start..start.saturating_add(step).min(range.end))
        .collect()
}

/// Extra lowercase search data is capped independently of the topology.
const MAX_NORMALIZED_SEARCH_BYTES:usize=8*1024*1024;

#[derive(Debug, Clone)]
pub struct PreparedGitGraph {
    pub rows: Vec<PreparedGitGraphRow>,
    pub lane_count: usize,
    pub topology_error: Option<String>,
    normalized_search:Vec<Option<Arc<NormalizedCommitSearch>>>,
    continuation: Option<GraphLayoutContinuation>,
    tints: LaneTints,
}

/// One page's filter state, shared by both viewports. Equivalent parsed
/// queries reuse the same indices; only provably narrower queries may use
/// a previous subset. Never reuse this object across history snapshots.
#[derive(Debug, Clone)]
pub struct GraphMatchCache {
    key:String,
    query:GitGraphSearch,
    indices:Arc<Vec<usize>>,
    all_indices:Arc<Vec<usize>>,
    sparse:bool,
    examined:usize,
}

impl GraphMatchCache {
    pub fn new(graph:&PreparedGitGraph,filter:&str,sparse:bool)->Self{
        let key=if sparse{""}else{filter.trim()};
        let query=GitGraphSearch::parse(key);
        let all_indices=Arc::new((0..graph.rows.len()).collect());
        let examined=if sparse || !query.is_active(){0}else{graph.rows.len()};
        let indices=if examined==0{Arc::clone(&all_indices)}else{Arc::new(graph.matching_indices(&query,sparse))};
        Self{key:key.to_owned(),indices,all_indices,query,sparse,examined}
    }

    /// Number of rows a changed query would inspect. Equivalent queries
    /// and clearing the filter are pointer-only operations.
    pub fn candidate_count(&self, graph: &PreparedGitGraph, filter: &str) -> usize {
        let key = if self.sparse { "" } else { filter.trim() };
        if self.key == key { return 0; }
        let query = GitGraphSearch::parse(key);
        if self.query == query || !query.is_active() { return 0; }
        if query.narrows(&self.query) { self.indices.len() }
        else { graph.rows.len() }
    }

    pub fn update(&mut self, graph: &PreparedGitGraph, filter: &str) {
        self.update_cancellable(graph, filter, || false);
    }

    /// No state is published until the complete result is ready. A cancelled
    /// worker cannot turn a partial subset into a future narrowing source.
    pub fn update_cancellable(&mut self, graph: &PreparedGitGraph, filter: &str,
        cancelled: impl Fn() -> bool,
    ) -> bool {
        if cancelled() { return false; }
        let key = if self.sparse { "" } else { filter.trim() };
        if self.key == key { return true; }
        let query = GitGraphSearch::parse(key);
        if self.query == query {
            self.key = key.to_owned();
            return true;
        }
        let (indices, examined) = if !query.is_active() {
            (Arc::clone(&self.all_indices), 0)
        } else {
            let candidates = if query.narrows(&self.query) { &self.indices } else { &self.all_indices };
            let mut matches = Vec::new();
            for index in candidates.iter().copied() {
                if cancelled() { return false; }
                if graph.matches_index(index, &query) { matches.push(index); }
            }
            (Arc::new(matches), candidates.len())
        };
        if cancelled() { return false; }
        self.key = key.to_owned();
        self.query = query;
        self.indices = indices;
        self.examined = examined;
        true
    }

    pub fn indices(&self)->&Arc<Vec<usize>>{&self.indices}
    pub fn all_indices(&self)->&Arc<Vec<usize>>{&self.all_indices}

    /// Number of candidate rows examined by the last actual filter change.
    pub fn examined(&self)->usize{self.examined}
}

/// Project the already prepared, filtered graph rows, not the repository.
/// Exclude synthetic tracking boundaries and keep whole commit records.
pub fn loaded_git_graph_text<'a>(
    rows: impl IntoIterator<Item = &'a PreparedGitGraphRow>,
    has_more: bool,
    max_bytes: usize,
) -> Option<String> {
    use std::fmt::Write;
    const HEADER: &str = "[Loaded Git History rows; retained full messages and graph metadata]\n";
    const LIMIT: &str = "[Snapshot size limit reached; later loaded commits omitted]\n";
    const MORE: &str = "[More history may exist; unloaded commits not searched]\n";
    let budget = max_bytes.checked_sub(LIMIT.len() + MORE.len())?;
    if budget < HEADER.len() { return None; }
    let mut text = HEADER.to_owned();
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let commit = &row.commit;
        if !seen.insert(commit.oid.as_str()) { continue; }
        let mut record = String::new();
        let _ = write!(record, "\nCommit: {}\nSubject: {}\nParents: {}\nAuthor: {}\nTimestamp (Unix): {}\n",
            commit.oid, commit.subject, commit.parent_ids.join(" "), commit.author, commit.timestamp);
        for label in row.labels.iter() {
            let _ = writeln!(record, "Ref: {label}");
        }
        match commit.full_message.as_deref() {
            Some(message) => {
                let _ = writeln!(record, "Message:\n{message}");
            }
            None => record.push_str("[Full commit message unavailable or omitted by retention limits]\n"),
        }
        if record.len() > budget.saturating_sub(text.len()) {
            text.push_str(LIMIT);
            break;
        }
        text.push_str(&record);
    }
    if has_more { text.push_str(MORE); }
    Some(text)
}

/// Classic paints the checked-out branch green, its upstream blue and a branch
/// chosen in the graph amber.
fn lane_tints(history: &GitHistorySnapshot) -> LaneTints {
    let mut tints = LaneTints::new();
    if let Some(tip) = &history.selected_tip { tints.insert(tip.clone(), SELECTED_LANE_COLOR); }
    if let Some(tracking) = &history.tracking { tints.insert(tracking.upstream_oid.clone(), UPSTREAM_LANE_COLOR); }
    if let Some(head) = history.branches.iter().find(|branch| branch.current && !branch.remote) {
        tints.insert(head.oid.clone(), CURRENT_LANE_COLOR);
    }
    tints
}

impl PreparedGitGraph {
    pub fn new(
        history: &GitHistorySnapshot,
        visibility: GitMergedBranchVisibility,
        sparse_search: bool,
    ) -> Self {
        Self::new_cancellable(history, visibility, sparse_search, || false)
            .expect("non-cancellable graph preparation")
    }

    /// Prepare the entire immutable view on the history worker. Cancellation
    /// produces no partial projection and cannot masquerade as a topology error.
    pub fn new_cancellable(
        history: &GitHistorySnapshot,
        visibility: GitMergedBranchVisibility,
        sparse_search: bool,
        cancelled: impl Fn() -> bool,
    ) -> Option<Self> {
        Self::new_cancellable_reusing(history, visibility, sparse_search, None, cancelled)
    }

    /// Reuse only a strictly shorter, exact display-topology prefix. Ref
    /// labels, head, search metadata and tracking still come from the new
    /// snapshot. A ref move, reorder, collapse change or prior error must
    /// never attach old rails to a different graph.
    pub fn new_cancellable_reusing(
        history: &GitHistorySnapshot,
        visibility: GitMergedBranchVisibility,
        sparse_search: bool,
        previous: Option<&PreparedGitGraph>,
        cancelled: impl Fn() -> bool,
    ) -> Option<Self> {
        if cancelled() { return None; }
        let commits = history.display_commits(visibility);
        if cancelled() { return None; }
        let tints = lane_tints(history);
        let mut reuse = previous.filter(|graph| {
            !sparse_search
                && graph.tints == tints
                && graph.continuation.is_some()
                && graph.rows.len() < commits.len()
                && graph.rows.iter().zip(&commits).all(|(old, new)| {
                    !cancelled() && old.commit.oid == new.oid && old.commit.parent_ids == new.parent_ids
                })
        });
        if cancelled() { return None; }
        let layout = if sparse_search {
            None
        } else {
            Some(layout_git_graph_for_render_incremental(
                &commits, &tints, reuse.and_then(|graph| graph.continuation.as_ref()), &cancelled,
            ))
        };
        if matches!(layout,Some(Err(GraphLayoutError::Cancelled))) || cancelled() { return None; }
        let (rails, lane_count, topology_error, continuation) = match layout {
            Some(Ok((graph, checkpoint))) => (Some(graph.rows), graph.max_lanes, None, Some(checkpoint)),
            Some(Err(error)) => {
                reuse = None;
                (None, 1, Some(error.message().to_owned()), None)
            },
            None => (None, 1, None, None),
        };
        let head_tip = history
            .branches
            .iter()
            .find(|branch| branch.current)
            .map(|branch| branch.oid.as_str());
        // Move each topology into its shared Arc once. Sidebar, central graph,
        // and tracking rows clone only a pointer, not edges and color arrays.
        let mut rails = rails.map(Vec::into_iter);
        let capacity=commits.len().min(MAX_HISTORY_PAGE);
        let mut rows=Vec::with_capacity(capacity);
        let mut normalized_search=if sparse_search{Vec::new()}else{Vec::with_capacity(capacity)};
        let mut remaining=MAX_NORMALIZED_SEARCH_BYTES.saturating_sub(
            capacity.saturating_mul(std::mem::size_of::<Option<Arc<NormalizedCommitSearch>>>()));
        let search_source = previous.filter(|old| !sparse_search && old.rows.len() < capacity);
        let empty_labels: Arc<[String]> = Arc::from([]);
        for (index, commit) in commits.into_iter().take(MAX_HISTORY_PAGE).enumerate() {
                if cancelled() { return None; }
                if !sparse_search {
                    let shared = search_source.and_then(|old| {
                        let row = &old.rows.get(index)?.commit;
                        if row.oid != commit.oid || row.subject != commit.subject ||
                            row.author != commit.author || row.labels != commit.labels {
                            return None;
                        }
                        old.normalized_search.get(index)?.as_ref()
                    });
                    let normalized = if let Some(cached) = shared {
                        cached.charge(&mut remaining).then(|| Arc::clone(cached))
                    } else {
                        NormalizedCommitSearch::bounded(&commit, &mut remaining).map(Arc::new)
                    };
                    normalized_search.push(normalized);
                }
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
                let labels = if labels.is_empty() { Arc::clone(&empty_labels) } else { Arc::from(labels) };
                let is_head = head_tip.is_some_and(|tip| tip == commit.oid);
                let topology = match reuse.and_then(|graph| graph.rows.get(index)) {
                    Some(old) => old.topology.clone(),
                    None => rails.as_mut().and_then(Iterator::next).map(Arc::new),
                };
                rows.push(PreparedGitGraphRow {
                    commit,
                    labels,
                    topology,
                    is_head,
                });
        }
        if cancelled() { return None; }
        Some(Self {
            rows,
            lane_count,
            topology_error,
            normalized_search,
            continuation,
            tints,
        })
    }

    fn matches_index(&self,index:usize,query:&GitGraphSearch)->bool{
        self.rows.get(index).is_some_and(|row|
            self.normalized_search.get(index).and_then(Option::as_ref)
                .map_or_else(||query.commit(&row.commit),|fields|fields.matches(query)))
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
            .filter_map(|(index, _)| self.matches_index(index,query).then_some(index))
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
                full_message: Some(Arc::from(format!("commit {i}"))),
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
            selected_tip: None,
            tracking: None,
            revision_order: None,
            revision_order_reused: false,
        }
    }

    #[test]
    fn overflow_groups_cover_every_ref_in_order_with_bounded_fanout() {
        fn visit(range: Range<usize>, leaves: &mut Vec<usize>) {
            if range.len() <= GRAPH_REF_PAGE_SIZE {
                leaves.extend(range);
                return;
            }
            let groups = graph_ref_overflow_ranges(range.clone());
            assert!(groups.len() > 1 && groups.len() <= GRAPH_REF_GROUP_FANOUT);
            assert!(groups.iter().all(|group| group.len() < range.len()));
            for group in groups { visit(group, leaves); }
        }
        for count in [0, 1, 40, 41, 1280, 1281, 8192, 100000] {
            let mut actual = Vec::new();
            let range = 7..7+count;
            let groups = graph_ref_overflow_ranges(range.clone());
            assert!(groups.len() <= GRAPH_REF_GROUP_FANOUT);
            for group in groups { visit(group, &mut actual); }
            assert_eq!(actual, range.collect::<Vec<_>>());
        }
    }

    #[test]
    fn automatic_history_page_requires_forward_viewport_motion() {
        let mut page = GraphAutoPage::default();
        assert!(!page.observe(&(0..1), 96, 12));
        assert!(!page.observe(&(0..20), 96, 12));
        assert!(!page.observe(&(20..40), 96, 12));
        assert!(page.observe(&(65..85), 96, 12));
        assert!(page.near_end(96, 12));
        assert!(!page.observe(&(65..85), 96, 12));
        assert!(!page.observe(&(0..1), 96, 12));
        assert!(page.near_end(96, 12));
        assert!(!page.observe(&(10..30), 96, 12));
        assert!(!page.near_end(96, 12));
        assert!(page.observe(&(88..96), 96, 4));

        // A new page, shrink, resize or measurement never chains a request.
        let mut next = GraphAutoPage::default();
        assert!(!next.observe(&(88..96), 96, 4));
        assert!(!next.observe(&(88..97), 96, 4));
        assert!(!next.observe(&(0..1), 96, 4));
        assert!(!next.observe(&(0..96), 96, 12));
        assert!(!next.observe(&(0..20), 163, 12));
        assert!(next.observe(&(150..163), 163, 12));
    }

    #[test]
    fn expanding_history_reuses_exact_prefix_across_merge_and_width_changes() {
        let mut history = fixture(512);
        // A merge in the first page crosses the page boundary; another
        // merge in the appended page widens the graph.
        let parent = history.commits[140].oid.clone();
        history.commits[12].parent_ids.push(parent);
        history.commits[12].parents += 1;
        let parent = history.commits[180].oid.clone();
        history.commits[100].parent_ids.push(parent);
        history.commits[100].parents += 1;
        let parent = history.commits[190].oid.clone();
        history.commits[100].parent_ids.push(parent);
        history.commits[100].parents += 1;
        let mut first = history.clone();
        first.commits.truncate(96);
        let old = PreparedGitGraph::new(&first, Visibility::ShowAll, false);
        history.commits[0].labels.push("refs/tags/new-label".into());
        let mut middle = history.clone();
        middle.commits.truncate(192);
        let expanded = PreparedGitGraph::new_cancellable_reusing(
            &middle, Visibility::ShowAll, false, Some(&old), || false,
        ).unwrap();
        let complete = PreparedGitGraph::new_cancellable_reusing(
            &history, Visibility::ShowAll, false, Some(&expanded), || false,
        ).unwrap();
        let rebuilt = PreparedGitGraph::new(&history, Visibility::ShowAll, false);
        assert!(expanded.lane_count > old.lane_count);
        // Fresh labels must not reuse the old normalized search buffer;
        // unchanged rows share their exact allocations across expansions.
        assert!(!Arc::ptr_eq(old.normalized_search[0].as_ref().unwrap(), expanded.normalized_search[0].as_ref().unwrap()));
        assert!(Arc::ptr_eq(old.normalized_search[1].as_ref().unwrap(), expanded.normalized_search[1].as_ref().unwrap()));
        assert!(Arc::ptr_eq(expanded.normalized_search[1].as_ref().unwrap(), complete.normalized_search[1].as_ref().unwrap()));
        let label_query = GitGraphSearch::parse("new-label");
        assert!(old.matching_indices(&label_query, false).is_empty());
        assert_eq!(complete.matching_indices(&label_query, false), vec![0]);
        assert_eq!(complete.lane_count, rebuilt.lane_count);
        assert_eq!(complete.topology_error, None);
        assert_eq!(complete.rows.len(), rebuilt.rows.len());
        assert_eq!(complete.rows[0].labels, rebuilt.rows[0].labels);
        for (index, row) in complete.rows.iter().enumerate() {
            assert_eq!(row.topology.as_deref(), rebuilt.rows[index].topology.as_deref());
            if index < old.rows.len() {
                assert!(Arc::ptr_eq(row.topology.as_ref().unwrap(), old.rows[index].topology.as_ref().unwrap()));
            }
            if index < expanded.rows.len() {
                assert!(Arc::ptr_eq(row.topology.as_ref().unwrap(), expanded.rows[index].topology.as_ref().unwrap()));
            }
        }
        // Changed parent topology or sparse search must not reuse old rails.
        let changed_parent = history.commits[20].oid.clone();
        history.commits[0].parent_ids.push(changed_parent);
        history.commits[0].parents += 1;
        let changed = PreparedGitGraph::new_cancellable_reusing(
            &history, Visibility::ShowAll, false, Some(&old), || false,
        ).unwrap();
        let fresh = PreparedGitGraph::new(&history, Visibility::ShowAll, false);
        assert!(!Arc::ptr_eq(changed.rows[0].topology.as_ref().unwrap(), old.rows[0].topology.as_ref().unwrap()));
        assert_eq!(changed.rows[0].topology, fresh.rows[0].topology);
        assert!(PreparedGitGraph::new_cancellable_reusing(
            &history, Visibility::ShowAll, false, Some(&old), || true,
        ).is_none());
        let sparse = PreparedGitGraph::new_cancellable_reusing(
            &history, Visibility::ShowAll, true, Some(&old), || false,
        ).unwrap();
        assert!(sparse.rows.iter().all(|row| row.topology.is_none()));
    }

    #[test]
    fn cancellable_preparation_never_publishes_partial_or_sparse_rows() {
        let history=fixture(512);
        for sparse in [false,true] {
            let polls=std::cell::Cell::new(0usize);
            assert!(PreparedGitGraph::new_cancellable(&history,Visibility::ShowAll,sparse,||{
                polls.set(polls.get()+1);
                polls.get()>=64
            }).is_none());
            assert_eq!(polls.get(),64);
            let ready=PreparedGitGraph::new_cancellable(&history,Visibility::ShowAll,sparse,||false).unwrap();
            assert_eq!(ready.rows.len(),512);
            assert_eq!(ready.rows[0].topology.is_none(),sparse);
        }
    }

    #[test]
    fn incremental_search_matches_full_predicate_across_edits_and_scope_changes(){
        let mut history=fixture(MAX_HISTORY_PAGE);
        for (index,row) in history.commits.iter_mut().enumerate(){
            if index%64==0{row.subject="NEEDLE unique 中文".into();row.author="Élodie".into();}
            if index%173==0{row.labels.push("refs/heads/功能".into());}
        }
        let mut graph=PreparedGitGraph::new(&history,Visibility::ShowAll,false);
        // Simulate a budget-exhausted row: fallback must have identical semantics.
        graph.normalized_search[0]=None;
        let mut cache=GraphMatchCache::new(&graph,"",false);
        let mut samples=Vec::new();
        for raw in ["message:n","message:needle","message:needle unique","message:needle unique 中文",
            "MESSAGE:NEEDLE UNIQUE 中文","message:needle","author:él","author:ÉLODIE",
            "commit:功能","commit:功能 needle","branch:","tag:","sha:commit-000","sha:",
            "","commit:ALERA","commit:alera tester","commit:tester","commit:missing","commit:missing token",""]
        {
            let query=GitGraphSearch::parse(raw);
            let expected=graph.rows.iter().enumerate().filter_map(|(i,row)|query.commit(&row.commit).then_some(i)).collect::<Vec<_>>();
            cache.update(&graph,raw);
            assert_eq!(cache.indices().as_ref(),&expected,"{raw}");
            samples.push((raw,cache.examined()));
        }
        cache.update(&graph,"message:needle");
        let prior=cache.indices().len();
        assert!(prior<MAX_HISTORY_PAGE);
        cache.update(&graph,"message:needle unique");
        assert_eq!(cache.examined(),prior);
        let same=cache.indices().clone();
        cache.update(&graph," MESSAGE:NEEDLE  UNIQUE ");
        assert!(Arc::ptr_eq(&same,cache.indices()));
        cache.update(&graph,"message:needle");
        assert_eq!(cache.examined(),MAX_HISTORY_PAGE);
        cache.update(&graph,"");
        assert_eq!(cache.examined(),0);
        assert_eq!(cache.indices().len(),MAX_HISTORY_PAGE);
        println!("GRAPH_SEARCH_CANDIDATES rows={} narrow={} samples={:?}",MAX_HISTORY_PAGE,prior,samples);
    }

    #[test]
    fn cancellable_local_filter_never_publishes_partial_indices() {
        use std::cell::Cell;
        let graph = PreparedGitGraph::new(&fixture(12_288), Visibility::ShowAll, false);
        let mut cache = GraphMatchCache::new(&graph, "", false);
        let all = cache.indices().clone();
        assert_eq!(cache.candidate_count(&graph, "message:missing"), 12_288);
        let calls = Cell::new(0);
        assert!(!cache.update_cancellable(&graph, "message:missing", || {
            calls.set(calls.get()+1); calls.get() >= 65
        }));
        assert_eq!(calls.get(), 65);
        assert!(Arc::ptr_eq(cache.indices(), &all));
        assert_eq!(cache.examined(), 0);
        assert_eq!(cache.candidate_count(&graph, "message:missing"), 12_288);
        assert!(cache.update_cancellable(&graph, "message:missing", || false));
        let empty = cache.indices().clone();
        assert!(empty.is_empty());
        assert_eq!(cache.examined(), 12_288);
        assert_eq!(cache.candidate_count(&graph, " MESSAGE:MISSING "), 0);
        assert_eq!(cache.candidate_count(&graph, "message:missing more"), 0);
        assert!(cache.update_cancellable(&graph, " MESSAGE:MISSING ", || false));
        assert!(Arc::ptr_eq(cache.indices(), &empty));
        cache.update(&graph, "");
        assert!(Arc::ptr_eq(cache.indices(), &all));
        assert_eq!(cache.examined(), 0);
        let mut worker = cache.clone();
        worker.update(&graph, "sha:commit-000");
        assert_eq!(worker.indices().as_ref(), &graph.matching_indices(&GitGraphSearch::parse("sha:commit-000"), false));
        assert!(Arc::ptr_eq(cache.indices(), &all));
    }

    #[test]
    fn normalized_search_expansion_shares_exact_fields_with_bounded_budget() {
        let mut history = fixture(12_288);
        for (index, row) in history.commits.iter_mut().enumerate() {
            row.subject = format!("Revision {index} 中文 ΟΣ");
            row.author = "Élodie".into();
            if index % 127 == 0 { row.labels.push("refs/tags/版本".into()); }
        }
        let mut old_history = history.clone();
        old_history.commits.truncate(8192);
        let old = PreparedGitGraph::new(&old_history, Visibility::ShowAll, false);
        history.commits[0].labels.push("refs/tags/NEW".into());
        history.commits[1].author = "Different author".into();
        history.commits[2].subject = "Different subject".into();
        let next = PreparedGitGraph::new_cancellable_reusing(
            &history, Visibility::ShowAll, false, Some(&old), || false,
        ).unwrap();
        let fresh = PreparedGitGraph::new(&history, Visibility::ShowAll, false);
        let shared = old.normalized_search.iter().zip(&next.normalized_search)
            .filter(|(a, b)| a.as_ref().zip(b.as_ref()).is_some_and(|(a,b)| Arc::ptr_eq(a,b)))
            .count();
        assert_eq!(shared, 8192 - 3);
        for index in 0..3 {
            assert!(!Arc::ptr_eq(old.normalized_search[index].as_ref().unwrap(), next.normalized_search[index].as_ref().unwrap()));
        }
        let mut remaining = MAX_NORMALIZED_SEARCH_BYTES - next.normalized_search.capacity() * std::mem::size_of::<Option<Arc<NormalizedCommitSearch>>>();
        for cached in next.normalized_search.iter().flatten() {
            assert!(cached.charge(&mut remaining));
        }
        for raw in ["NEW", "author:Different", "message:Different", "中文", "ΟΣ", "版本", "sha:commit-", "author:ÉLODIE", "branch:", "tag:"] {
            let q = GitGraphSearch::parse(raw);
            assert_eq!(next.matching_indices(&q,false), fresh.matching_indices(&q,false));
            assert_eq!(next.matching_indices(&q,false), history.commits.iter().enumerate()
                .filter_map(|(i,row)| q.commit(row).then_some(i)).collect::<Vec<_>>());
        }
        println!("SEARCH_EXPANSION rows={} old_rows={} shared={} accounted_bytes={}",
            next.rows.len(), old.rows.len(), shared, MAX_NORMALIZED_SEARCH_BYTES - remaining);
    }

    #[test]
    #[ignore = "opt-in graph preparation benchmark"]
    fn benchmark_large_graph_preparation_reuse() {
        use std::time::Instant;
        let mut history = fixture(12_288);
        for (index,row) in history.commits.iter_mut().enumerate() {
            row.subject = format!("Revision {index} 中文 ΟΣ");
            row.author = "Élodie".into();
            if index % 127 == 0 { row.labels.push("refs/tags/版本".into()); }
        }
        let mut prefix = history.clone();
        prefix.commits.truncate(8192);
        let old = PreparedGitGraph::new(&prefix, Visibility::ShowAll, false);
        let measure = |reuse| {
            let started = Instant::now();
            let result = PreparedGitGraph::new_cancellable_reusing(
                &history, Visibility::ShowAll, false, reuse, || false,
            ).unwrap();
            (result, started.elapsed().as_secs_f64() * 1000.)
        };
        let (a,_) = measure(None);
        let (b,_) = measure(Some(&old));
        let query = GitGraphSearch::parse("中文");
        assert_eq!(a.matching_indices(&query,false),b.matching_indices(&query,false));
        assert_eq!(a.rows.len(),b.rows.len());
        assert!(Arc::ptr_eq(old.normalized_search[8191].as_ref().unwrap(), b.normalized_search[8191].as_ref().unwrap()));
        drop(a);drop(b);
        let (mut full,mut cached)=(Vec::new(),Vec::new());
        for i in 0..9 {
            if i%2==0 {full.push(measure(None).1);cached.push(measure(Some(&old)).1);}
            else {cached.push(measure(Some(&old)).1);full.push(measure(None).1);}
        }
        full.sort_by(f64::total_cmp);cached.sort_by(f64::total_cmp);
        println!("PREPARE_GRAPH_BENCH old=8192 new=12288 samples=9 full_median_ms={:.3} cached_median_ms={:.3}",full[4],cached[4]);
    }

    #[test]
    fn sparse_search_needs_no_normalized_index_and_reuses_all_matches(){
        let graph=PreparedGitGraph::new(&fixture(512),Visibility::ShowAll,true);
        assert!(graph.normalized_search.is_empty());
        let mut cache=GraphMatchCache::new(&graph,"needle",true);
        let first=cache.indices().clone();
        cache.update(&graph,"branch:missing");
        assert!(Arc::ptr_eq(&first,cache.indices()));
        assert_eq!(first.len(),512);
        assert_eq!(cache.examined(),0);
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
    fn reading_position_remaps_inserted_commits_filters_and_tracking_boundaries(){
        use crate::git_history::GitGraphBoundaryKind;
        let before=PreparedGitGraph::new(&fixture(32),Visibility::ShowAll,false);
        let after=PreparedGitGraph::new(&fixture(35),Visibility::ShowAll,false);
        let all=|graph:&PreparedGitGraph|Arc::new((0..graph.rows.len()).collect());
        let marker=|graph:&PreparedGitGraph,index:usize,kind|GitGraphBoundary{
            kind,anchor_oid:graph.rows[index].commit.oid.clone(),count:1,reference:"origin/main".into(),
        };
        let old=GraphViewportProjection::new(all(&before),&before,vec![marker(&before,10,GitGraphBoundaryKind::Incoming)]);
        let new=GraphViewportProjection::new(all(&after),&after,vec![
            marker(&after,0,GitGraphBoundaryKind::Outgoing),
            marker(&after,13,GitGraphBoundaryKind::Incoming),
        ]);
        assert_eq!(new.remap_reading_position(&old,&before,&after,10),Some(14));
        assert_eq!(new.remap_reading_position(&old,&before,&after,11),Some(15));
        assert_eq!(new.remap_reading_position(&old,&before,&after,20),Some(24));
        let no_markers=GraphViewportProjection::new(all(&after),&after,vec![]);
        assert_eq!(no_markers.remap_reading_position(&old,&before,&after,10),Some(13));
        // Anchor filtered out; older neighbor wins over equally near newer one.
        let filtered=GraphViewportProjection::new(Arc::new(vec![12,14]),&after,vec![]);
        assert_eq!(filtered.remap_reading_position(&old,&before,&after,11),Some(1));
        let empty=GraphViewportProjection::new(Arc::new(vec![]),&after,vec![]);
        assert_eq!(empty.remap_reading_position(&old,&before,&after,11),None);
        let unrelated=GraphViewportProjection::new(Arc::new(vec![0,1,2]),&after,vec![]);
        assert_eq!(unrelated.remap_reading_position(&old,&before,&after,11),None);
        // Old scroll position can include the trailing Load Older control.
        assert_eq!(no_markers.remap_reading_position(&old,&before,&after,old.len()),Some(34));
        let empty_old=GraphViewportProjection::new(Arc::new(vec![]),&before,vec![]);
        assert_eq!(new.remap_reading_position(&empty_old,&before,&after,0),None);
    }

    #[test]
    fn reading_position_uses_exact_bounded_hints_on_large_pages(){
        use crate::git_history::GitGraphBoundaryKind;
        let history=fixture(MAX_HISTORY_PAGE);
        let mut first=history.clone();
        first.commits.truncate(MAX_HISTORY_PAGE-4096);
        let old=PreparedGitGraph::new(&first,Visibility::ShowAll,false);
        let new=PreparedGitGraph::new(&history,Visibility::ShowAll,false);
        let all=|graph:&PreparedGitGraph|Arc::new((0..graph.rows.len()).collect());
        let before=GraphViewportProjection::new(all(&old),&old,vec![]);
        let after=GraphViewportProjection::new(all(&new),&new,vec![]);
        let position=old.rows.len()-12;
        let oid=&old.rows[position].commit.oid;
        assert_eq!(after.hinted_commit_position(&new,oid,position,before.len()),Some(position));
        assert_eq!(after.remap_reading_position(&before,&old,&new,position),Some(position));
        // An actual tracking marker shifts the display ordinal but may not
        // masquerade as a commit, even when it carries the same OID.
        let marker=GitGraphBoundary{kind:GitGraphBoundaryKind::Incoming,anchor_oid:oid.clone(),count:1,reference:"origin/main".into()};
        let marked=GraphViewportProjection::new(all(&new),&new,vec![marker]);
        assert_eq!(marked.hinted_commit_position(&new,oid,position,before.len()),Some(position+1));
        assert_eq!(marked.commit_position(&new,oid),Some(position+1));
        assert_eq!(marked.remap_reading_position(&before,&old,&new,position),Some(position+1));
        // Changing the filtered ordinal far outside the hint window must
        // still find the same exact SHA through the general lookup.
        let filtered=GraphViewportProjection::new(Arc::new(vec![0,position]),&new,vec![]);
        assert_eq!(filtered.hinted_commit_position(&new,oid,position,before.len()),None);
        assert_eq!(filtered.remap_reading_position(&before,&old,&new,position),Some(1));
        let empty=GraphViewportProjection::new(Arc::new(vec![]),&new,vec![]);
        assert_eq!(empty.remap_reading_position(&before,&old,&new,position),None);

        // Compare the ordinary append fast path to the exact scan over the
        // same large viewport, alternating order and consuming the result.
        use std::{hint::black_box,time::Instant};
        let mut scan=Vec::new();
        let mut hints=Vec::new();
        for sample in 0..9 {
            let linear=||{let started=Instant::now();
                for _ in 0..32 { assert_eq!(black_box(after.commit_position(black_box(&new),black_box(oid))),Some(position)); }
                started.elapsed().as_secs_f64()*1000.};
            let bounded=||{let started=Instant::now();
                for _ in 0..32 { assert_eq!(black_box(after.remap_reading_position(black_box(&before),black_box(&old),black_box(&new),black_box(position))),Some(position)); }
                started.elapsed().as_secs_f64()*1000.};
            if sample%2==0 {scan.push(linear());hints.push(bounded());}
            else {hints.push(bounded());scan.push(linear());}
        }
        scan.sort_by(f64::total_cmp);hints.sort_by(f64::total_cmp);
        println!("GRAPH_ANCHOR_BENCH rows={} anchor={position} lookups=32 samples=9 scan_ms={:.6} hint_ms={:.6}",new.rows.len(),scan[4],hints[4]);
    }

    #[test]
    fn reading_position_fallback_is_bounded_on_large_rewritten_page(){
        let mut rewritten=fixture(MAX_HISTORY_PAGE);
        for row in &mut rewritten.commits{
            row.oid=format!("rewrite-{}",row.oid);
            for parent in &mut row.parent_ids{*parent=format!("rewrite-{parent}");}
        }
        let before=PreparedGitGraph::new(&fixture(MAX_HISTORY_PAGE),Visibility::ShowAll,false);
        let after=PreparedGitGraph::new(&rewritten,Visibility::ShowAll,false);
        let indices=Arc::new((0..MAX_HISTORY_PAGE).collect::<Vec<_>>());
        let old=GraphViewportProjection::new(indices.clone(),&before,vec![]);
        let new=GraphViewportProjection::new(indices,&after,vec![]);
        assert_eq!(new.remap_reading_position(&old,&before,&after,4096),None);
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
                assert!(!center.contains("GraphViewportProjection::new"));
        assert!(center.contains("prepared.zip(projection)"));
        assert!(!center.contains(".children(rows)"));
        let rows = include_str!("native_git_graph_rows_ui.rs");
        assert!(rows.contains("graph_lane_with_density"));
    }

    #[test]
    fn sidebar_uses_shared_virtual_projection_for_all_loaded_commits() {
        let sidebar=include_str!("native_git_graph_sidebar_ui.rs");
        let main=crate::workbench_sources::WORKBENCH_SOURCE;
        let center=include_str!("native_git_graph_center_ui.rs");
        assert!(sidebar.contains("v_virtual_list("));
        assert!(center.contains("projection.viewport(range)"));
        assert!(include_str!("native_git_history_sidebar.rs").contains("render_sidebar_git_history("));
        let panel=include_str!("native_right_sidebar/git.rs");
        assert!(!main.contains("git_commit_rows.into_iter()"));
        assert!(!panel.contains("git_commit_rows.into_iter()"));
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
    #[ignore = "opt-in stress test with 9001 real Git commit objects"]
    fn real_git_history_crosses_8192_page_boundary() {
        use crate::git_history::{GitHistoryOptions, next_history_limit};
        use git2::{Repository, Signature};
        use std::time::Instant;

        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = Signature::now("Alera", "stress@example.invalid").unwrap();
        let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
        let mut parent = None;
        let setup = Instant::now();
        for i in 0..9001 {
            let parents = parent.iter().collect::<Vec<_>>();
            let oid = repo.commit(None, &sig, &sig, &format!("large history {i}"), &tree, &parents).unwrap();
            parent = Some(repo.find_commit(oid).unwrap());
        }
        let head = parent.unwrap().id();
        repo.reference("refs/heads/main", head, false, "stress fixture").unwrap();
        repo.set_head("refs/heads/main").unwrap();
        let old_options = GitHistoryOptions { max_commits: 8192, ..Default::default() };
        let initial = Instant::now();
        let old = GitHistorySnapshot::load_filtered(dir.path(), &old_options).unwrap();
        let graph = PreparedGitGraph::new(&old, Visibility::ShowAll, false);
        let initial_ms = initial.elapsed().as_secs_f64()*1000.;
        assert_eq!(old.commits.len(), 8192);
        assert!(old.truncated);
        assert!(graph.topology_error.is_none());
        let options = GitHistoryOptions { max_commits: next_history_limit(8192).unwrap(), ..old_options };
        let expand = Instant::now();
        let next = GitHistorySnapshot::load_filtered_reusing_cancellable(dir.path(), &options, Some(&old), || false).unwrap();
        let prepared = PreparedGitGraph::new_cancellable_reusing(&next, Visibility::ShowAll, false, Some(&graph), || false).unwrap();
        let expand_ms = expand.elapsed().as_secs_f64()*1000.;
        assert_eq!(next.commits.len(), 9001);
        assert!(!next.truncated);
        assert!(next.revision_order_reused);
        assert!(prepared.topology_error.is_none());
        assert_eq!(prepared.rows.len(), 9001);
        assert!(Arc::ptr_eq(graph.rows[8191].topology.as_ref().unwrap(), prepared.rows[8191].topology.as_ref().unwrap()));
        assert!(prepared.rows[9000].topology.as_ref().unwrap().edges.is_empty());
        let all = GraphMatchCache::new(&prepared, "", false);
        let projection = GraphViewportProjection::new(all.indices().clone(), &prepared, vec![]);
        assert_eq!(projection.viewport(8991..9001).count(), 10);
        assert_eq!(projection.entry(9000), Some(GraphViewportEntry::Commit(9000)));
        assert_eq!(repo.head().unwrap().target(), Some(head));
        assert_eq!(next.commits, GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap().commits);
        println!("REAL_HISTORY_STRESS rows={} setup_ms={:.2} initial_ms={:.2} expand_ms={:.2}",
            next.commits.len(), setup.elapsed().as_secs_f64()*1000.-initial_ms-expand_ms, initial_ms, expand_ms);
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
