//! Bounded, UI-agnostic Git Graph lane layout.
//!
//! The input must be a topologically ordered list of exact Git commit IDs
//! (children before parents). Renderers use the generated light box-drawing
//! rails and true parent edges instead of guessing from the parent count.
//! An unsupported history returns a clear error; no fake connections.

use std::{collections::{HashMap, HashSet}, sync::Arc};

pub const MAX_GRAPH_COMMITS: usize = crate::git_history::MAX_HISTORY_PAGE;
/// Live topology width, not the number of refs/branches in the repository.
pub const MAX_GRAPH_LANES: usize = 128;
/// Native cells are four bytes each (compact edge or u32 palette ID).
/// At most 511 cells per row for 128 lanes, so the complete 32768-row
/// bounded page fits within this 64 MiB payload budget. Row/ID overhead
/// and search metadata are separately bounded by the history limit.
const MAX_GRAPH_LAYOUT_CELLS: usize = 16 * 1024 * 1024;
const MAX_TEXT_GRAPH_LAYOUT_CELLS: usize = 2_000_000;
const _: () = assert!(MAX_GRAPH_LANES <= u8::MAX as usize + 1);
const _: () = assert!(MAX_GRAPH_COMMITS * (MAX_GRAPH_LANES + 1) <= u32::MAX as usize);
const _: () = assert!(std::mem::size_of::<GraphEdge>() == 4);
const _: () = assert!(MAX_GRAPH_COMMITS * (4 * MAX_GRAPH_LANES - 1) <= MAX_GRAPH_LAYOUT_CELLS);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphCommit {
    pub oid: String,
    pub parents: Vec<String>,
}

/// Read-only topology input, shared by the legacy owned API and the
/// native history worker. The worker need not allocate a second ID list.
pub(crate) trait GraphCommitView {
    fn oid(&self) -> &str;
    fn parents(&self) -> &[String];
}

impl GraphCommitView for GraphCommit {
    fn oid(&self) -> &str { &self.oid }
    fn parents(&self) -> &[String] { &self.parents }
}

/// Reserved palette IDs of the checked-out branch, its upstream and a branch
/// the graph was narrowed to. All other
/// lanes rotate through the remaining colors.
pub const CURRENT_LANE_COLOR: u32 = u32::MAX;
pub const UPSTREAM_LANE_COLOR: u32 = u32::MAX - 1;
pub const SELECTED_LANE_COLOR: u32 = u32::MAX - 2;
/// Branch tips, by commit ID, whose line keeps a reserved color.
pub type LaneTints = HashMap<String, u32>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphEdgeKind {
    Through,
    Parent(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphEdge {
    pub from_lane: u8,
    pub to_lane: u8,
    pub kind: GraphEdgeKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphLaneRow {
    pub oid: String,
    pub node_lane: usize,
    /// Whether this commit is connected to an earlier visible child.
    pub has_incoming: bool,
    /// Stable palette IDs, retained when Git lanes shift columns.
    pub lane_colors_before: Arc<[u32]>,
    pub lane_colors_after: Arc<[u32]>,
    pub node_color: u32,
    pub edges: Arc<[GraphEdge]>,
    /// A Unicode rail with one node (● or ◆) and any pending branch lanes.
    pub node_line: String,
    /// Exact topology between this node and the next commit row.
    pub connector_line: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitGraphLayout {
    pub rows: Vec<GraphLaneRow>,
    pub max_lanes: usize,
}

/// Immutable checkpoint of the pending lanes at a verified history prefix.
/// Only vector rendering may resume: legacy text rails depend on final width.
#[derive(Debug, Clone)]
pub(crate) struct GraphLayoutContinuation {
    processed: usize,
    live: Vec<(String, u32)>,
    next_color: u32,
    max_lanes: usize,
    cells: usize,
    colors: Arc<[u32]>,
    straight_edges: Arc<StraightEdgeCache>,
}

// For a straight single-parent replacement, the edge geometry depends only
// on the number of live lanes and the node lane. No OIDs or colors are cached.
// The possible keys are bounded by MAX_GRAPH_LANES * (MAX_GRAPH_LANES + 1) / 2.
type StraightEdgeCache = HashMap<(usize, usize), Arc<[GraphEdge]>>;

fn share_lane_colors(lanes: &[(&str, u32)], old: &Arc<[u32]>) -> Arc<[u32]> {
    if lanes.len() == old.len() && lanes.iter().zip(old.iter()).all(|((_, color), prior)| color == prior) {
        Arc::clone(old)
    } else {
        lanes.iter().map(|(_, color)| *color).collect::<Vec<_>>().into()
    }
}

fn straight_lane_edges(cache: &mut Arc<StraightEdgeCache>, width: usize, node: usize) -> Arc<[GraphEdge]> {
    if let Some(edges) = cache.get(&(width, node)) {
        return Arc::clone(edges);
    }
    let mut edges = Vec::with_capacity(width);
    for lane in 0..width {
        if lane != node {
            edges.push(GraphEdge { from_lane: lane as u8, to_lane: lane as u8, kind: GraphEdgeKind::Through });
        }
    }
    edges.push(GraphEdge { from_lane: node as u8, to_lane: node as u8, kind: GraphEdgeKind::Parent(0) });
    let edges: Arc<[GraphEdge]> = edges.into();
    Arc::make_mut(cache).insert((width, node), Arc::clone(&edges));
    edges
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphLayoutError {
    TooManyCommits,
    TooManyLanes,
    TooComplex,
    Cancelled,
    InvalidCommit,
    DuplicateCommit,
    DuplicateParent,
    WrongCommitOrder,
}

impl GraphLayoutError {
    pub fn message(self) -> &'static str {
        match self {
            Self::TooManyCommits => "Graph reached the explicit history memory budget",
            Self::TooManyLanes => "More than 128 simultaneous graph lanes",
            Self::TooComplex => "Graph reached the topology memory budget",
            Self::Cancelled => "Graph preparation cancelled",
            Self::InvalidCommit => "Commit or parent ID is empty",
            Self::DuplicateCommit => "Duplicate commit in history",
            Self::DuplicateParent => "Repeated commit parent",
            Self::WrongCommitOrder => "History is not topological (child before parent)",
        }
    }
}

/// Public text projection preserves the original padded box-drawing contract.
pub fn layout_git_graph(commits: &[GraphCommit]) -> Result<GitGraphLayout, GraphLayoutError> {
    layout_git_graph_with_budget(commits, true, MAX_TEXT_GRAPH_LAYOUT_CELLS)
}

/// Native vector rails do not consume the two legacy padded text strings.
/// Skip allocating and drawing those strings on every row.
#[cfg(test)]
pub(crate) fn layout_git_graph_for_render(commits: &[GraphCommit]) -> Result<GitGraphLayout, GraphLayoutError> {
    layout_git_graph_for_render_cancellable(commits, || false)
}

#[cfg(test)]
pub(crate) fn layout_git_graph_for_render_cancellable(commits: &[GraphCommit], cancelled: impl Fn() -> bool) -> Result<GitGraphLayout, GraphLayoutError> {
    layout_git_graph_for_render_incremental(commits, &LaneTints::new(), None, cancelled).map(|(graph, _)| graph)
}

/// Caller verifies the exact OID and parent sequence of the reused prefix.
/// Returns only newly computed rows and a checkpoint for the complete page.
pub(crate) fn layout_git_graph_for_render_incremental(
    commits: &[impl GraphCommitView],
    tints: &LaneTints,
    previous: Option<&GraphLayoutContinuation>,
    cancelled: impl Fn() -> bool,
) -> Result<(GitGraphLayout, GraphLayoutContinuation), GraphLayoutError> {
    layout_git_graph_with_resume(commits, false, MAX_GRAPH_LAYOUT_CELLS, tints, previous, cancelled)
}

/// Borrow exact commit IDs, reuse the row-local index and two live-lane
/// buffers. Rebuild lane order once per commit, rather than repeatedly
/// searching and shifting the pending vector for every parent and edge.
/// O(sum of live lane widths + parent counts), excluding optional text rails.
fn layout_git_graph_with_budget(commits: &[GraphCommit], text: bool, budget: usize) -> Result<GitGraphLayout, GraphLayoutError> {
    layout_git_graph_with_budget_cancellable(commits, text, budget, || false)
}

fn layout_git_graph_with_budget_cancellable(commits: &[GraphCommit], text: bool, budget: usize, cancelled: impl Fn() -> bool) -> Result<GitGraphLayout, GraphLayoutError> {
    layout_git_graph_with_resume(commits, text, budget, &LaneTints::new(), None, cancelled).map(|(graph, _)| graph)
}

fn layout_git_graph_with_resume(
    commits: &[impl GraphCommitView],
    text: bool,
    budget: usize,
    tints: &LaneTints,
    previous: Option<&GraphLayoutContinuation>,
    cancelled: impl Fn() -> bool,
) -> Result<(GitGraphLayout, GraphLayoutContinuation), GraphLayoutError> {
    if cancelled() { return Err(GraphLayoutError::Cancelled); }
    if commits.len() > MAX_GRAPH_COMMITS {
        return Err(GraphLayoutError::TooManyCommits);
    }
    let start = previous.map_or(0, |state| state.processed);
    debug_assert!(!text || previous.is_none());
    if start > commits.len() { return Err(GraphLayoutError::WrongCommitOrder); }
    let mut seen = HashSet::<&str>::with_capacity(commits.len());
    for commit in &commits[..start] {
        if cancelled() { return Err(GraphLayoutError::Cancelled); }
        seen.insert(commit.oid());
    }
    let mut parents = HashSet::<&str>::new();
    let mut live = previous.map_or_else(Vec::new, |state| {
        state.live.iter().map(|(oid, color)| (oid.as_str(), *color)).collect()
    });
    let mut next = Vec::<(&str, u32)>::new();
    let mut inserted = Vec::<(&str, u32)>::new();
    let mut positions = HashMap::<&str, usize>::new();
    positions.extend(live.iter().enumerate().map(|(lane, (oid, _))| (*oid, lane)));
    let mut rows = Vec::with_capacity(commits.len() - start);
    let mut next_color = previous.map_or(0, |state| state.next_color);
    let mut max_lanes = previous.map_or(1, |state| state.max_lanes);
    let mut cells = previous.map_or(0, |state| state.cells);
    if cells > budget { return Err(GraphLayoutError::TooComplex); }
    let mut previous_colors: Arc<[u32]> = previous.map_or_else(|| Arc::from([]), |state| Arc::clone(&state.colors));
    let mut straight_edges = previous.map_or_else(|| Arc::new(HashMap::new()), |state| Arc::clone(&state.straight_edges));

    for commit in &commits[start..] {
        if cancelled() { return Err(GraphLayoutError::Cancelled); }
        let oid = commit.oid();
        let parent_ids = commit.parents();
        if oid.is_empty() || parent_ids.iter().any(String::is_empty) {
            return Err(GraphLayoutError::InvalidCommit);
        }
        if !seen.insert(oid) {
            return Err(GraphLayoutError::DuplicateCommit);
        }
        parents.clear();
        for parent in parent_ids {
            let parent = parent.as_str();
            if seen.contains(parent) {
                return Err(GraphLayoutError::WrongCommitOrder);
            }
            if !parents.insert(parent) {
                return Err(GraphLayoutError::DuplicateParent);
            }
            if parents.len() > MAX_GRAPH_LANES {
                return Err(GraphLayoutError::TooManyLanes);
            }
        }

        let (node_lane, has_incoming) = if let Some(&lane) = positions.get(oid) {
            (lane, true)
        } else {
            if live.len() >= MAX_GRAPH_LANES {
                return Err(GraphLayoutError::TooManyLanes);
            }
            let color = tints.get(oid).copied().unwrap_or_else(|| { next_color += 1; next_color - 1 });
            live.push((oid, color));
            (live.len() - 1, false)
        };
        // A branch tip on another line starts its own color from here down.
        let node_color = tints.get(oid).copied().unwrap_or(live[node_lane].1);

        // Already pending parents keep their original position and color.
        // Insert only missing parents, in Git's exact parent order, in the
        // slot released by the node. The first parent inherits its color.
        inserted.clear();
        for (parent_index, parent) in parent_ids.iter().enumerate() {
            if !positions.contains_key(parent.as_str()) {
                if live.len() - 1 + inserted.len() >= MAX_GRAPH_LANES {
                    return Err(GraphLayoutError::TooManyLanes);
                }
                let color = if parent_index == 0 {
                    node_color
                } else if let Some(color) = tints.get(parent.as_str()) {
                    *color
                } else {
                    let color = next_color;
                    next_color += 1;
                    color
                };
                inserted.push((parent.as_str(), color));
            }
        }

        let after = live.len() - 1 + inserted.len();
        let edge_count = live.len() - 1 + parent_ids.len();
        cells = cells.saturating_add(live.len()).saturating_add(after).saturating_add(edge_count);
        if cells > budget {
            return Err(GraphLayoutError::TooComplex);
        }

        let before = if has_incoming {
            // The incoming lanes are exactly the previous row's outgoing lanes.
            Arc::clone(&previous_colors)
        } else {
            share_lane_colors(&live, &previous_colors)
        };
        max_lanes = max_lanes.max(live.len()).max(after);

        let (edges, after_colors) = if parent_ids.len() == 1 && inserted.len() == 1 && inserted[0].1 == live[node_lane].1 {
            // The only parent replaces the node in the same slot and inherits
            // its color. Every other pending lane is unchanged. Reuse exact
            // geometry and update just this entry rather than rebuilding all
            // positions, colors and through edges for every ordinary commit.
            let edges = straight_lane_edges(&mut straight_edges, live.len(), node_lane);
            positions.remove(oid);
            live[node_lane] = inserted[0];
            positions.insert(inserted[0].0, node_lane);
            (edges, Arc::clone(&before))
        } else {
            next.clear();
            next.extend_from_slice(&live[..node_lane]);
            next.extend_from_slice(&inserted);
            next.extend_from_slice(&live[node_lane + 1..]);
            positions.clear();
            positions.extend(next.iter().enumerate().map(|(lane,(oid,_))|(*oid,lane)));
            let mut edges = Vec::with_capacity(edge_count);
            for (from_lane, (id, _)) in live.iter().enumerate() {
                if from_lane == node_lane { continue; }
                edges.push(GraphEdge {
                    from_lane: from_lane as u8,
                    to_lane: positions[id] as u8,
                    kind: GraphEdgeKind::Through,
                });
            }
            for (parent_index, id) in parent_ids.iter().enumerate() {
                edges.push(GraphEdge {
                    from_lane: node_lane as u8,
                    to_lane: positions[id.as_str()] as u8,
                    kind: GraphEdgeKind::Parent(parent_index as u8),
                });
            }
            let colors = share_lane_colors(&next, &before);
            std::mem::swap(&mut live, &mut next);
            (Arc::<[GraphEdge]>::from(edges), colors)
        };

        previous_colors = Arc::clone(&after_colors);
        rows.push(GraphLaneRow {
            oid: oid.to_owned(),
            node_lane,
            has_incoming,
            lane_colors_before: before,
            lane_colors_after: after_colors,
            node_color,
            edges,
            node_line: String::new(),
            connector_line: String::new(),
        });
    }

    if text {
        for row in &mut rows {
            if cancelled() { return Err(GraphLayoutError::Cancelled); }
            let mut symbols = vec![' '; max_lanes * 2 - 1];
            let is_merge = row.edges.iter().any(|edge| matches!(edge.kind,GraphEdgeKind::Parent(1)));
            for lane in 0..row.lane_colors_before.len() {
                symbols[lane * 2] = if lane == row.node_lane {
                    if is_merge { '◆' } else { '●' }
                } else { '│' };
            }
            row.node_line = symbols.into_iter().collect();
            row.connector_line = render_connectors(&row.edges, max_lanes);
        }
    }
    if cancelled() { return Err(GraphLayoutError::Cancelled); }
    let continuation = GraphLayoutContinuation {
        processed: commits.len(),
        live: live.into_iter().map(|(oid, color)| (oid.to_owned(), color)).collect(),
        next_color,
        max_lanes,
        cells,
        colors: previous_colors,
        straight_edges,
    };
    Ok((GitGraphLayout { rows, max_lanes }, continuation))
}

// Box drawing connectivity masks: U, D, L, R. Merging masks preserves
// branches, bends, and crossings rather than dropping extra parent edges.
const UP: u8 = 1;
const DOWN: u8 = 2;
const LEFT: u8 = 4;
const RIGHT: u8 = 8;

fn rail(mask: u8) -> char {
    match mask {
        0 => ' ',
        UP => '╵',
        DOWN => '╷',
        LEFT => '╴',
        RIGHT => '╶',
        3 => '│',
        12 => '─',
        9 => '└',
        5 => '┘',
        10 => '┌',
        6 => '┐',
        11 => '├',
        7 => '┤',
        13 => '┴',
        14 => '┬',
        15 => '┼',
        _ => ' ',
    }
}

fn render_connectors(edges: &[GraphEdge], max_lanes: usize) -> String {
    let mut masks = vec![0u8; max_lanes * 2 - 1];
    for edge in edges {
        let from = usize::from(edge.from_lane) * 2;
        let to = usize::from(edge.to_lane) * 2;
        if from == to {
            masks[from] |= UP | DOWN;
        } else if from < to {
            masks[from] |= UP | RIGHT;
            for mask in &mut masks[from + 1..to] {
                *mask |= LEFT | RIGHT;
            }
            masks[to] |= LEFT | DOWN;
        } else {
            masks[from] |= UP | LEFT;
            for mask in &mut masks[to + 1..from] {
                *mask |= LEFT | RIGHT;
            }
            masks[to] |= RIGHT | DOWN;
        }
    }
    masks.into_iter().map(rail).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_tip_colors_its_line_from_there_down() {
        let commit = |oid: &str, parents: &[&str]| GraphCommit { oid: oid.into(), parents: parents.iter().map(|id| (*id).into()).collect() };
        let commits = [commit("d", &["c", "side"]), commit("c", &["b"]), commit("side", &["b"]), commit("b", &["a"]), commit("a", &[])];
        let tints = LaneTints::from([("d".into(), CURRENT_LANE_COLOR), ("c".into(), UPSTREAM_LANE_COLOR)]);
        let (graph, _) = layout_git_graph_for_render_incremental(&commits, &tints, None, || false).unwrap();
        assert_eq!(graph.rows[0].node_color, CURRENT_LANE_COLOR);
        assert_eq!(*graph.rows[1].lane_colors_before, [CURRENT_LANE_COLOR, 0]);
        assert_eq!(graph.rows[1].node_color, UPSTREAM_LANE_COLOR);
        assert_eq!(*graph.rows[1].lane_colors_after, [UPSTREAM_LANE_COLOR, 0]);
        assert_eq!(graph.rows[4].node_color, UPSTREAM_LANE_COLOR);
    }

    fn c(oid: &str, parents: &[&str]) -> GraphCommit {
        GraphCommit {
            oid: oid.to_owned(),
            parents: parents.iter().map(|parent| (*parent).to_owned()).collect(),
        }
    }

    #[test]
    fn resumed_layout_retains_budget_and_prior_order_validation() {
        let commits = [c("a", &["b"]), c("b", &["c"]), c("c", &[])];
        let (_, checkpoint) = layout_git_graph_with_resume(&commits[..1], false, 5, &LaneTints::new(), None, || false).unwrap();
        assert!(matches!(
            layout_git_graph_with_resume(&commits, false, 5, &LaneTints::new(), Some(&checkpoint), || false),
            Err(GraphLayoutError::TooComplex)
        ));
        assert!(matches!(
            layout_git_graph_for_render_incremental(&commits, &LaneTints::new(), Some(&checkpoint), || true),
            Err(GraphLayoutError::Cancelled)
        ));
        let wrong = [c("a", &["b"]), c("b", &["a"])];
        assert!(matches!(
            layout_git_graph_for_render_incremental(&wrong, &LaneTints::new(), Some(&checkpoint), || false),
            Err(GraphLayoutError::WrongCommitOrder)
        ));
    }

    #[test]
    fn linear_history_uses_one_lane_and_correct_parent_links() {
        let graph = layout_git_graph(&[
            c("new", &["middle"]),
            c("middle", &["root"]),
            c("root", &[]),
        ])
        .unwrap();
        assert_eq!(graph.max_lanes, 1);
        assert_eq!(
            graph
                .rows
                .iter()
                .map(|row| row.node_line.as_str())
                .collect::<Vec<_>>(),
            vec!["●", "●", "●"]
        );
        assert_eq!(graph.rows[0].connector_line, "│");
        assert!(graph.rows[2].edges.is_empty());
    }

    #[test]
    fn merge_exposes_two_parents_and_real_convergence() {
        let graph = layout_git_graph(&[
            c("merge", &["left", "right"]),
            c("left", &["shared"]),
            c("right", &["shared"]),
            c("shared", &["root"]),
            c("root", &[]),
        ])
        .unwrap();
        assert_eq!(graph.max_lanes, 2);
        assert_eq!(graph.rows[0].node_line, "◆  ");
        assert_eq!(graph.rows[0].connector_line, "├─┐");
        assert_eq!(graph.rows[0].edges.len(), 2);
        assert_eq!(graph.rows[2].node_lane, 1);
        assert!(graph.rows[2].edges.contains(&GraphEdge {
            from_lane: 1,
            to_lane: 0,
            kind: GraphEdgeKind::Parent(0),
        }));
        assert_eq!(graph.rows[3].node_lane, 0);
        assert_eq!(graph.rows[4].edges.len(), 0);
        assert_eq!(graph.rows[0].node_color, graph.rows[1].node_color);
        assert_ne!(graph.rows[0].node_color, graph.rows[2].node_color);
        assert!(graph.rows[1].has_incoming);
        assert!(!graph.rows[0].has_incoming);
    }

    #[test]
    fn unrelated_tips_never_receive_fake_edges() {
        let graph = layout_git_graph(&[c("a", &[]), c("b", &[])]).unwrap();
        assert!(graph.rows.iter().all(|row| row.edges.is_empty()));
        assert!(graph.rows.iter().all(|row| !row.has_incoming));
        assert_ne!(graph.rows[0].node_color, graph.rows[1].node_color);
    }

    #[test]
    fn malformed_inputs_fail_instead_of_drawing_wrong_lines() {
        assert_eq!(
            layout_git_graph(&[c("a", &["a"])]),
            Err(GraphLayoutError::WrongCommitOrder)
        );
        assert_eq!(
            layout_git_graph(&[c("a", &[]), c("a", &[])]),
            Err(GraphLayoutError::DuplicateCommit)
        );
        assert_eq!(
            layout_git_graph(&[c("a", &["b", "b"])]),
            Err(GraphLayoutError::DuplicateParent)
        );
        assert_eq!(
            layout_git_graph(&[c("b", &[]), c("a", &["b"])]),
            Err(GraphLayoutError::WrongCommitOrder)
        );
        assert_eq!(
            layout_git_graph(&[c("", &[])]),
            Err(GraphLayoutError::InvalidCommit)
        );
    }

    #[test]
    fn octopus_merge_keeps_three_real_parent_edges_and_stable_colors() {
        let graph = layout_git_graph(&[
            c("octopus", &["left", "middle", "right"]),
            c("left", &["shared"]),
            c("middle", &["shared"]),
            c("right", &["shared"]),
            c("shared", &["root"]),
            c("root", &[]),
        ])
        .unwrap();
        assert_eq!(graph.max_lanes, 3);
        let parents = graph.rows[0]
            .edges
            .iter()
            .filter_map(|edge| match edge.kind {
                GraphEdgeKind::Parent(index) => Some(index),
                GraphEdgeKind::Through => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(parents, vec![0, 1, 2]);
        assert_eq!(graph.rows[0].lane_colors_after.len(), 3);
        assert_eq!(graph.rows[0].lane_colors_after[0], graph.rows[1].node_color);
        assert_eq!(graph.rows[0].lane_colors_after[1], graph.rows[2].node_color);
        assert_eq!(graph.rows[0].lane_colors_after[2], graph.rows[3].node_color);
        assert_eq!(graph.rows[4].node_lane, 0);
        assert!(graph.rows[5].edges.is_empty());
    }
    #[test]
    fn maximum_history_page_keeps_the_graph_visible() {
        let commits = (0..MAX_GRAPH_COMMITS)
            .map(|i| GraphCommit {
                oid: i.to_string(),
                parents: (i + 1 < MAX_GRAPH_COMMITS)
                    .then(|| (i + 1).to_string())
                    .into_iter()
                    .collect(),
            })
            .collect::<Vec<_>>();
        let graph = layout_git_graph(&commits).unwrap();
        assert_eq!(graph.rows.len(), MAX_GRAPH_COMMITS);
        assert_eq!(graph.max_lanes, 1);
        assert!(graph.rows.iter().skip(1).all(|row| row.has_incoming));
        assert!(graph.rows.iter().all(|row| row.node_color == 0));
    }

    fn dense_history(lanes:usize, rounds:usize) -> Vec<GraphCommit> {
        let mut commits=vec![GraphCommit{oid:"merge".into(),
            parents:(0..lanes).map(|lane|format!("branch-{lane}-0")).collect()}];
        for round in 0..rounds {
            for lane in 0..lanes {
                commits.push(GraphCommit{oid:format!("branch-{lane}-{round}"),
                    parents:vec![if round+1==rounds{"root".into()}else{format!("branch-{lane}-{}",round+1)}]});
            }
        }
        commits.push(c("root",&[]));
        commits
    }

    #[test]
    fn dense_128_lane_graph_keeps_exact_parent_and_through_edges() {
        let commits=dense_history(128,3);
        let graph=layout_git_graph_for_render(&commits).unwrap();
        assert_eq!(graph.max_lanes,128);
        assert_eq!(graph.rows.len(),commits.len());
        // Independently reconstruct pending IDs with each produced edge.
        // Every lane and parent must survive, with no synthetic connection.
        let mut live:Vec<Option<&str>>=Vec::new();
        for (commit,row) in commits.iter().zip(&graph.rows) {
            if !row.has_incoming { live.push(Some(commit.oid.as_str())); }
            assert_eq!(live.len(),row.lane_colors_before.len());
            assert_eq!(live[row.node_lane],Some(commit.oid.as_str()));
            let mut next=vec![None;row.lane_colors_after.len()];
            let mut through=HashSet::new();
            let mut parents=HashSet::new();
            for edge in row.edges.iter() {
                let id=match edge.kind {
                    GraphEdgeKind::Through=>{
                        assert_ne!(usize::from(edge.from_lane),row.node_lane);
                        assert!(through.insert(edge.from_lane));
                        assert_eq!(row.lane_colors_before[usize::from(edge.from_lane)],row.lane_colors_after[usize::from(edge.to_lane)]);
                        live[usize::from(edge.from_lane)].unwrap()
                    }
                    GraphEdgeKind::Parent(index)=>{
                        assert_eq!(usize::from(edge.from_lane),row.node_lane);
                        assert!(parents.insert(index));
                        commit.parents[usize::from(index)].as_str()
                    }
                };
                let destination = usize::from(edge.to_lane);
                assert!(next[destination].is_none_or(|existing|existing==id));
                next[destination]=Some(id);
            }
            assert_eq!(through.len(),live.len()-1);
            assert_eq!(parents.len(),commit.parents.len());
            assert!(next.iter().all(Option::is_some));
            assert!(row.node_line.is_empty() && row.connector_line.is_empty());
            live=next;
        }
        assert!(live.is_empty());
        let small=dense_history(32,2);
        let mut text=layout_git_graph(&small).unwrap();
        for row in &mut text.rows {
            assert!(!row.node_line.is_empty());
            row.node_line.clear();
            row.connector_line.clear();
        }
        assert_eq!(text,layout_git_graph_for_render(&small).unwrap());
    }

    #[test]
    fn dense_8130_commit_page_remains_bounded_and_reports_projection_cost() {
        let commits=dense_history(64,127);
        assert_eq!(commits.len(),8130);
        let started=std::time::Instant::now();
        let graph=layout_git_graph_for_render(&commits).unwrap();
        let elapsed=started.elapsed();
        assert_eq!(graph.max_lanes,64);
        assert_eq!(graph.rows.len(),8130);
        let edges:usize=graph.rows.iter().map(|row|row.edges.len()).sum();
        let cells:usize=graph.rows.iter().map(|row|row.edges.len()+row.lane_colors_before.len()+row.lane_colors_after.len()).sum();
        assert!(cells<=MAX_GRAPH_LAYOUT_CELLS);
        assert!(graph.rows.iter().all(|row|row.node_line.capacity()==0 && row.connector_line.capacity()==0));
        println!("DENSE_GRAPH_PERF rows={} lanes={} edges={} cells={} elapsed_ms={:.2}",graph.rows.len(),graph.max_lanes,edges,cells,elapsed.as_secs_f64()*1000.);
        assert_eq!(layout_git_graph_with_budget(&dense_history(32,3),false,1000),Err(GraphLayoutError::TooComplex));
    }

    #[test]
    fn compact_dense_32768_history_preserves_lanes_and_bounded_payload() {
        let commits = dense_history(128, 255);
        assert_eq!(commits.len(), 32642);
        let started = std::time::Instant::now();
        let (prefix, checkpoint) = layout_git_graph_for_render_incremental(
            &commits[..8192], &LaneTints::new(), None, || false,
        ).unwrap();
        let (suffix, finished) = layout_git_graph_for_render_incremental(
            &commits, &LaneTints::new(), Some(&checkpoint), || false,
        ).unwrap();
        assert_eq!(prefix.rows.len() + suffix.rows.len(), commits.len());
        assert_eq!(suffix.max_lanes, 128);
        assert_eq!(finished.processed, commits.len());
        assert!(finished.live.is_empty());
        assert_eq!(std::mem::size_of::<GraphEdge>(), 4);
        let rows = prefix.rows.iter().chain(&suffix.rows);
        let mut cells = 0usize;
        let mut unique_cells = 0usize;
        let mut legacy_bytes = 0usize;
        let mut color_buffers = HashSet::new();
        let mut edge_buffers = HashSet::new();
        let mut live: Vec<Option<&str>> = Vec::new();
        assert!(Arc::ptr_eq(&prefix.rows.last().unwrap().lane_colors_after, &suffix.rows[0].lane_colors_before));
        assert!(Arc::ptr_eq(&prefix.rows[128].edges, &suffix.rows[0].edges));
        for (commit, row) in commits.iter().zip(rows) {
            if !row.has_incoming { live.push(Some(commit.oid.as_str())); }
            assert_eq!(live.len(), row.lane_colors_before.len());
            assert_eq!(live[row.node_lane], Some(commit.oid.as_str()));
            let mut next = vec![None; row.lane_colors_after.len()];
            let mut through = 0usize;
            let mut parents = 0usize;
            for edge in row.edges.iter() {
                let from = usize::from(edge.from_lane);
                let to = usize::from(edge.to_lane);
                let id = match edge.kind {
                    GraphEdgeKind::Through => {
                        assert_ne!(from, row.node_lane);
                        assert_eq!(row.lane_colors_before[from], row.lane_colors_after[to]);
                        through += 1;
                        live[from].unwrap()
                    }
                    GraphEdgeKind::Parent(index) => {
                        assert_eq!(from, row.node_lane);
                        parents += 1;
                        commit.parents[usize::from(index)].as_str()
                    }
                };
                assert!(next[to].is_none_or(|other| other == id));
                next[to] = Some(id);
            }
            assert_eq!(through, live.len() - 1);
            assert_eq!(parents, commit.parents.len());
            assert!(next.iter().all(Option::is_some));
            live = next;
            let colors = row.lane_colors_before.len() + row.lane_colors_after.len();
            cells += colors + row.edges.len();
            legacy_bytes += colors * 8 + row.edges.len() * 32;
            for palette in [&row.lane_colors_before, &row.lane_colors_after] {
                if !palette.is_empty() && color_buffers.insert(palette.as_ptr()) {
                    unique_cells += palette.len();
                }
            }
            if !row.edges.is_empty() && edge_buffers.insert(row.edges.as_ptr()) {
                unique_cells += row.edges.len();
            }
            assert!(row.node_line.capacity() == 0 && row.connector_line.capacity() == 0);
        }
        assert!(live.is_empty());
        let bytes = unique_cells * 4;
        let unshared_bytes = cells * 4;
        assert!(unshared_bytes <= 64 * 1024 * 1024);
        assert!(bytes < unshared_bytes / 10);
        assert!(finished.straight_edges.len() <= MAX_GRAPH_LANES * (MAX_GRAPH_LANES + 1) / 2);
        println!("SHARED_DENSE_GRAPH rows={} lanes={} unique_cell_payload_bytes={} unshared_cell_payload_bytes={} prior_x64_cell_payload_bytes={} color_buffers={} edge_buffers={} elapsed_ms={:.2}",
            commits.len(), suffix.max_lanes, bytes, unshared_bytes, legacy_bytes, color_buffers.len(), edge_buffers.len(), started.elapsed().as_secs_f64()*1000.);
    }

    #[test]
    fn dense_topology_stops_on_cancellation_without_partial_rows() {
        let commits=dense_history(64,127);
        let polls=std::cell::Cell::new(0usize);
        let result=layout_git_graph_for_render_cancellable(&commits,||{
            polls.set(polls.get()+1);
            polls.get()>=300
        });
        assert_eq!(result,Err(GraphLayoutError::Cancelled));
        assert_eq!(polls.get(),300);
        assert_eq!(layout_git_graph_for_render_cancellable(&[],||true),Err(GraphLayoutError::Cancelled));
    }

    #[test]
    fn explicit_row_and_lane_budgets_are_enforced() {
        let commits = (0..=MAX_GRAPH_COMMITS)
            .map(|i| c(&i.to_string(), &[]))
            .collect::<Vec<_>>();
        assert_eq!(
            layout_git_graph(&commits),
            Err(GraphLayoutError::TooManyCommits)
        );
        let parents = (0..=MAX_GRAPH_LANES)
            .map(|i| format!("parent-{i}"))
            .collect();
        assert_eq!(
            layout_git_graph(&[GraphCommit {
                oid: "merge".into(),
                parents
            }]),
            Err(GraphLayoutError::TooManyLanes)
        );
    }
}
