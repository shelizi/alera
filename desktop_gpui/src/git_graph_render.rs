//! Immutable, bounded projection for the central Git Graph viewport.
//! Build topology once per history snapshot, then draw only visible rows.
//! Searching retains full-history lane positions to avoid fabricated edges.

use crate::git_graph_layout::{layout_git_graph_for_render_incremental, GraphCommit, GraphLaneRow, GraphLayoutContinuation, GraphLayoutError};
use crate::git_graph_search::{GitGraphSearch,NormalizedCommitSearch};
use crate::git_history::{
    GitCommitRow, GitHistorySnapshot, GitMergedBranchVisibility, GitGraphBoundary, MAX_HISTORY_PAGE,
};
use std::{ops::Range, sync::Arc};

#[derive(Debug, Clone)]
pub struct PreparedGitGraphRow {
    pub commit: GitCommitRow,
    pub labels: Vec<String>,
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
        self.viewport(0..self.len()).position(|entry|match entry{
            GraphViewportEntry::Commit(index)=>graph.rows.get(index).is_some_and(|row|row.commit.oid==oid),
            GraphViewportEntry::Boundary{..}=>false,
        })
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
        let old_position=old_position.min(previous.len().checked_sub(1)?);
        let oid=previous.real_oid(previous_graph,old_position)?;
        if let Some(GraphViewportEntry::Boundary{boundary,..})=previous.entry(old_position){
            if let Some((position,_,_))=self.insertions.iter().find(|(_,_,marker)|
                marker.kind==boundary.kind && marker.anchor_oid==oid){
                return Some(*position);
            }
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

/// Extra lowercase search data is capped independently of the topology.
const MAX_NORMALIZED_SEARCH_BYTES:usize=8*1024*1024;

#[derive(Debug, Clone)]
pub struct PreparedGitGraph {
    pub rows: Vec<PreparedGitGraphRow>,
    pub lane_count: usize,
    pub topology_error: Option<String>,
    normalized_search:Vec<Option<NormalizedCommitSearch>>,
    continuation: Option<GraphLayoutContinuation>,
}

/// One page's filter state, shared by both viewports. Equivalent parsed
/// queries reuse the same indices; only provably narrower queries may use
/// a previous subset. Never reuse this object across history snapshots.
#[derive(Debug)]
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

    pub fn update(&mut self,graph:&PreparedGitGraph,filter:&str){
        let key=if self.sparse{""}else{filter.trim()};
        if self.key==key{return;}
        let query=GitGraphSearch::parse(key);
        self.key=key.to_owned();
        if self.query==query{return;}
        if !query.is_active(){
            self.indices=Arc::clone(&self.all_indices);
            self.examined=0;
        }else if query.narrows(&self.query){
            self.examined=self.indices.len();
            self.indices=Arc::new(self.indices.iter().copied().filter(|index|graph.matches_index(*index,&query)).collect());
        }else{
            self.examined=graph.rows.len();
            self.indices=Arc::new(graph.matching_indices(&query,false));
        }
        self.query=query;
    }

    pub fn indices(&self)->&Arc<Vec<usize>>{&self.indices}
    pub fn all_indices(&self)->&Arc<Vec<usize>>{&self.all_indices}

    /// Number of candidate rows examined by the last actual filter change.
    pub fn examined(&self)->usize{self.examined}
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
        let mut reuse = previous.filter(|graph| {
            !sparse_search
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
            let mut input=Vec::with_capacity(commits.len());
            for row in &commits {
                if cancelled() { return None; }
                input.push(GraphCommit {oid:row.oid.clone(),parents:row.parent_ids.clone()});
            }
            Some(layout_git_graph_for_render_incremental(
                &input, reuse.and_then(|graph| graph.continuation.as_ref()), &cancelled,
            ))
        };
        if cancelled() || matches!(layout,Some(Err(GraphLayoutError::Cancelled))) { return None; }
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
            capacity.saturating_mul(std::mem::size_of::<Option<NormalizedCommitSearch>>()));
        for (index, commit) in commits.into_iter().take(MAX_HISTORY_PAGE).enumerate() {
                if cancelled() { return None; }
                if !sparse_search{normalized_search.push(NormalizedCommitSearch::bounded(&commit,&mut remaining));}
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
