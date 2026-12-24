//! Native Git Graph lane painting. The immutable layout comes from the
//! headless graph module; this GPUI canvas never reads or modifies a repo.
use alera_gpui_desktop::git_graph_layout::{GraphEdge, GraphEdgeKind, GraphLaneRow, MAX_GRAPH_LANES};
use gpui::{canvas, point, prelude::*, px, rgb, IntoElement, PathBuilder, Pixels, Point, Window};

const PITCH: f32 = 16.0;
const COMPACT_PITCH: f32 = 12.0;
const REGULAR_LANE_COUNT: usize = 12;
const MIN_DENSE_PITCH: f32 = 0.5;
use std::sync::Arc;
// Match Classic GitHistoryGraphPainter.laneHeight and its 28px commit rows.
const HEIGHT: f32 = 28.0;
const RAIL_BLEED: f32 = 1.0;
// Identical to Classic's AleraTokens GitHistoryGraphColorId palette.
pub const REF_LOCAL_COLOR: u32 = 0x22C55E;
pub const REF_REMOTE_COLOR: u32 = 0x60A5FA;
pub const REF_TAG_COLOR: u32 = 0xF59E0B;
/// Lanes other than the current branch and its upstream rotate through these.
const PALETTE: [u32; 5] = [
    0x82AAFF, // syntaxFunction (lane1)
    0xC792EA, // syntaxKeyword (lane2)
    0xFFCB6B, // syntaxLiteral (lane3)
    0x89DDFF, // syntaxOperator (lane4)
    0xA1A1A1, // foregroundMuted (lane5)
];

fn lane_color(color_id: u32) -> u32 {
    use alera_gpui_desktop::git_graph_layout::{CURRENT_LANE_COLOR, SELECTED_LANE_COLOR, UPSTREAM_LANE_COLOR};
    match color_id {
        CURRENT_LANE_COLOR => REF_LOCAL_COLOR,
        UPSTREAM_LANE_COLOR => REF_REMOTE_COLOR,
        SELECTED_LANE_COLOR => REF_TAG_COLOR,
        id => PALETTE[id as usize % PALETTE.len()],
    }
}

fn stroke(
    window: &mut Window,
    color: u32,
    start: Point<Pixels>,
    end: Point<Pixels>,
    control_a: Option<Point<Pixels>>,
    control_b: Option<Point<Pixels>>,
    pitch: f32,
) {
    let mut builder = PathBuilder::stroke(px(rail_stroke_width(pitch)));
    builder.move_to(start);
    if let (Some(a), Some(b)) = (control_a, control_b) {
        builder.cubic_bezier_to(end, a, b);
    } else {
        builder.line_to(end);
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, rgb(color));
    }
}

// Four cubic segments make a smooth, DPI-independent circle without
// allocating images or importing a second rendering engine.
fn circle(window: &mut Window, center: Point<Pixels>, radius: f32, color: gpui::Rgba, stroke_width: Option<f32>) {
    let mut builder = if let Some(width) = stroke_width {
        PathBuilder::stroke(px(width))
    } else {
        PathBuilder::fill()
    };
    let x = center.x;
    let y = center.y;
    let r = px(radius);
    let k = px(radius * 0.5522848);
    builder.move_to(point(x + r, y));
    builder.cubic_bezier_to(point(x, y + r), point(x + r, y + k), point(x + k, y + r));
    builder.cubic_bezier_to(point(x - r, y), point(x - k, y + r), point(x - r, y + k));
    builder.cubic_bezier_to(point(x, y - r), point(x - r, y - k), point(x - k, y - r));
    builder.cubic_bezier_to(point(x + r, y), point(x + k, y - r), point(x + r, y - k));
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn rail_stroke_width(pitch: f32) -> f32 {
    (pitch * 0.25).clamp(0.125, 1.5)
}

fn node_scale(pitch: f32) -> f32 {
    (pitch / PITCH).clamp(0.0, 1.0)
}

fn graph_lane_width(columns: usize, pitch: f32) -> f32 {
    (columns.min(MAX_GRAPH_LANES) as f32 + 1.0) * pitch
}

/// Shared by the central Graph header and every row, even sparse rows.
pub(super) fn center_graph_lane_width(columns:usize,pitch:f32)->f32 {
    graph_lane_width(columns.max(1),pitch)
}

/// Fixed-width window into an immutable lane layout. Zoom affects only the
/// lane pitch, never the subject/metadata width or vertical row heights.
#[derive(Clone,Copy,Debug,PartialEq)]
pub(super) struct GraphRailViewport {
    pub pitch:f32,
    pub width:f32,
    pub offset:f32,
}

impl GraphRailViewport {
    pub(super) fn fit(lanes:usize,pitch:f32)->Self{
        Self{pitch,width:center_graph_lane_width(lanes,pitch),offset:0.}
    }

    fn max_offset(self,lanes:usize)->f32{
        (center_graph_lane_width(lanes,self.pitch)-self.width).max(0.)
    }

    fn contains_span(self,from:usize,to:usize)->bool{
        // Every route control point lies within its endpoint X hull.
        // Retain a margin for node radii and antialiasing at the clip edges.
        let left=self.pitch*(from.min(to) as f32+1.);
        let right=self.pitch*(from.max(to) as f32+1.);
        right+12.>=self.offset && left-12.<=self.offset+self.width
    }

    pub(super) fn visible_range(self,lanes:usize)->(usize,usize){
        let lanes=lanes.clamp(1,MAX_GRAPH_LANES);
        let start=((self.offset/self.pitch).ceil() as usize).clamp(1,lanes);
        let end=(((self.offset+self.width)/self.pitch).floor() as usize).clamp(start,lanes);
        (start,end)
    }
}

#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub(super) struct DenseRailNavigation{
    detail_pitch:f32,
    left_lane:f32,
}

impl DenseRailNavigation{
    pub(super) fn viewport(self,lanes:usize,fit:GraphRailViewport)->GraphRailViewport{
        if lanes<=REGULAR_LANE_COUNT{return fit;}
        let pitch=fit.pitch.max(self.detail_pitch).min(PITCH);
        let mut view=GraphRailViewport{pitch,width:fit.width,offset:0.};
        view.offset=(self.left_lane*pitch).clamp(0.,view.max_offset(lanes));
        view
    }

    pub(super) fn is_fit(self)->bool{self.detail_pitch==0.}

    pub(super) fn can_zoom_in(self,lanes:usize,fit:GraphRailViewport)->bool{
        self.viewport(lanes,fit).pitch+0.01<PITCH
    }

    pub(super) fn zoom(self,lanes:usize,fit:GraphRailViewport,increase:bool)->Self{
        let current=self.viewport(lanes,fit);
        let detail=if increase{
            [4.,8.,12.,16.].into_iter().find(|pitch|*pitch>current.pitch+0.01).unwrap_or(PITCH)
        }else{
            [16.,12.,8.,4.].into_iter().find(|pitch|*pitch<current.pitch-0.01 && *pitch>fit.pitch+0.01).unwrap_or(0.)
        };
        if detail==0.{return Self::default();}
        // Preserve the visible left lane when changing zoom. Normalize the
        // effective clamp first so resizing cannot leave an invisible pan.
        Self{detail_pitch:detail,left_lane:current.offset/current.pitch}
    }

    pub(super) fn can_pan(self,lanes:usize,fit:GraphRailViewport,right:bool)->bool{
        let view=self.viewport(lanes,fit);
        if right{view.offset+0.01<view.max_offset(lanes)}else{view.offset>0.01}
    }

    pub(super) fn pan(self,lanes:usize,fit:GraphRailViewport,right:bool)->Self{
        let view=self.viewport(lanes,fit);
        let step=(view.width*0.75).max(view.pitch);
        let offset=(view.offset+if right{step}else{-step}).clamp(0.,view.max_offset(lanes));
        Self{left_lane:offset/view.pitch,..self}
    }
}

/// Preserve every computed lane, compressing spacing only when a narrow
/// pane cannot reserve enough room for the commit subject and Ref overflow.
pub(super) fn graph_lane_pitch(columns:usize,compact:bool,available:f32)->f32 {
    let preferred=if compact{COMPACT_PITCH}else{PITCH};
    let floor=if columns>REGULAR_LANE_COUNT { MIN_DENSE_PITCH } else { 6.0 };
    let columns=(columns.clamp(1,MAX_GRAPH_LANES)+1) as f32;
    preferred.min((available/columns).max(floor))
}

// The sidebar has variable-height rows when commit text and labels wrap.
// Rails must cover the measured canvas rather than a hard-coded 28px.
#[derive(Debug, Clone, Copy)]
struct RailY {
    top: f32,
    middle: f32,
    shift_start: f32,
    bend: f32,
    bottom: f32,
}

fn rail_y(actual_height: f32) -> RailY {
    let height = actual_height.max(HEIGHT);
    let middle = height / 2.0;
    RailY {
        top: -RAIL_BLEED,
        middle,
        // Classic begins shifted through-lanes at y=6 in a 28px row.
        // Scale the vertical rhythm for the taller sidebar.
        shift_start: height * (6.0 / HEIGHT),
        bend: (middle + height) / 2.0,
        bottom: height + RAIL_BLEED,
    }
}

type RailPoint = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
enum RailSegment {
    Line(RailPoint),
    Quad { control: RailPoint, to: RailPoint },
    Cubic { a: RailPoint, b: RailPoint, to: RailPoint },
}

#[derive(Debug, Clone, Copy)]
struct RailRoute {
    start: RailPoint,
    segments: [Option<RailSegment>; 3],
}

impl RailRoute {
    fn builder(self, origin: Point<Pixels>, pitch: f32) -> PathBuilder {
        let at = |p: RailPoint| point(origin.x + px(p.0), origin.y + px(p.1));
        let mut builder = PathBuilder::stroke(px(rail_stroke_width(pitch)));
        builder.move_to(at(self.start));
        for segment in self.segments.into_iter().flatten() {
            match segment {
                RailSegment::Line(to) => builder.line_to(at(to)),
                RailSegment::Quad { control, to } => builder.curve_to(at(to), at(control)),
                RailSegment::Cubic { a, b, to } => builder.cubic_bezier_to(at(to), at(a), at(b)),
            }
        }
        builder
    }
}

/// Translate exact topology edges into Classic-style routes. Coordinates are
/// local to a single row; the next row always starts on the same lane center.
/// No new lane or parent is inferred by the renderer.
fn rail_route(edge: &GraphEdge, node_lane: usize, pitch: f32, y: RailY) -> RailRoute {
    let from = pitch * (edge.from_lane as f32 + 1.0);
    let to = pitch * (edge.to_lane as f32 + 1.0);
    let through = edge.kind == GraphEdgeKind::Through;
    let start = (from, if through { y.top } else { y.middle });
    let end = (to, y.bottom);
    let segments = if edge.from_lane == edge.to_lane {
        [Some(RailSegment::Line(end)), None, None]
    } else if through
        && (usize::from(edge.from_lane.min(edge.to_lane))..=usize::from(edge.from_lane.max(edge.to_lane))).contains(&node_lane)
    {
        // The native topology can release a commit's lane and reuse it
        // for an unrelated pending branch. Never route that branch across
        // the commit's node or HEAD halo. Only shift below the largest node.
        let clear = (y.middle + 10.0 * node_scale(pitch) + 1.5).min(y.bottom - 1.0);
        let bend = (clear + y.bottom) / 2.0;
        [
            Some(RailSegment::Line((from, clear))),
            Some(RailSegment::Cubic { a: (from, bend), b: (to, bend), to: end }),
            None,
        ]
    } else if through {
        // Shift above the node line, then continue vertically across the
        // lower half. This leaves the lower half for actual parent edges.
        [
            Some(RailSegment::Line((from, y.shift_start))),
            Some(RailSegment::Quad {
                control: (from, y.middle),
                to: (to, y.middle),
            }),
            Some(RailSegment::Line(end)),
        ]
    } else if matches!(edge.kind, GraphEdgeKind::Parent(0)) {
        // Unlike Classic, this topology may reuse a first-parent lane.
        // Preserve the actual target and its smooth convergence.
        [
            Some(RailSegment::Cubic {
                a: (from, y.bend),
                b: (to, y.bend),
                to: end,
            }),
            None,
            None,
        ]
    } else {
        // Additional merge parents branch from the node horizontally,
        // like Classic. Round the elbow without adding a dependency.
        let radius = (pitch * 0.25).min(3.0).min((to - from).abs() / 2.0);
        let direction = (to - from).signum();
        [
            Some(RailSegment::Line((to - direction * radius, y.middle))),
            Some(RailSegment::Quad {
                control: (to, y.middle),
                to: (to, y.middle + radius),
            }),
            Some(RailSegment::Line(end)),
        ]
    };
    RailRoute { start, segments }
}

fn paint_rail_edge(window: &mut Window, origin: Point<Pixels>, edge: &GraphEdge, row: &GraphLaneRow, pitch: f32, y: RailY) {
    // The destination palette is stable even when a pending lane shifts.
    let color = row.lane_colors_after.get(usize::from(edge.to_lane)).copied().unwrap_or(row.node_color);
    if let Ok(path) = rail_route(edge, row.node_lane, pitch, y).builder(origin,pitch).build() {
        window.paint_path(path, rgb(lane_color(color)));
    }
}

fn is_additional_parent(edge: &GraphEdge) -> bool {
    matches!(edge.kind, GraphEdgeKind::Parent(index) if index > 0)
}

/// Farther merge branches paint first. A nearer branch must not lose its
/// colored horizontal segment beneath a more distant octopus parent.
fn merge_edges_in_paint_order(row: &GraphLaneRow) -> Vec<&GraphEdge> {
    let mut edges: Vec<_> = row.edges.iter().filter(|edge| is_additional_parent(edge)).collect();
    edges.sort_unstable_by_key(|edge| std::cmp::Reverse(edge.from_lane.abs_diff(edge.to_lane)));
    edges
}

#[cfg(test)]
mod compact_layout_tests {
    use super::*;

    #[test]
    fn compact_twelve_lanes_preserve_all_columns_in_logical_pixels() {
        assert_eq!(graph_lane_width(12, PITCH), 208.0);
        assert_eq!(graph_lane_width(12, COMPACT_PITCH), 156.0);
        assert_eq!(graph_lane_width(1, COMPACT_PITCH), 24.0);
        assert_eq!(graph_lane_width(MAX_GRAPH_LANES + 10, COMPACT_PITCH), graph_lane_width(MAX_GRAPH_LANES,COMPACT_PITCH));
    }

    #[test]
    fn dense_graph_reserves_commit_space_and_never_drops_lanes() {
        for lanes in [13,32,64,128] {
            for available in [80.,160.,320.,800.,1600.] {
                let pitch=graph_lane_pitch(lanes,true,available);
                assert!(pitch>=MIN_DENSE_PITCH && pitch<=COMPACT_PITCH);
                let width=graph_lane_width(lanes,pitch);
                assert!(width<=available+0.01);
                assert!(rail_stroke_width(pitch)<pitch);
                assert!(10.*node_scale(pitch)<pitch);
                let edge=GraphEdge { from_lane:(lanes-1) as u8,to_lane:0,kind:GraphEdgeKind::Parent(1) };
                let route=rail_route(&edge,lanes-1,pitch,rail_y(28.));
                assert_eq!(route.start.0,pitch*lanes as f32);
                assert!(route.builder(point(px(0.),px(0.)),pitch).build().is_ok());
            }
        }
    }

    #[test]
    fn classic_node_radii_scale_with_compressed_lanes() {
        assert_eq!(node_scale(PITCH), 1.0);
        assert_eq!(node_scale(COMPACT_PITCH), 0.75);
        for pitch in [6.0, 8.0, 12.0, 16.0] {
            let scale = node_scale(pitch);
            assert!(4.0 * scale < 5.0 * scale);
            assert!(5.0 * scale < pitch / 2.0);
            assert!(10.0 * scale < pitch);
        }
    }

    #[test]
    fn classic_routes_preserve_exact_topology_and_tessellate_at_all_densities() {
        // Exhaustively cover regular lanes and sample distant dense lanes
        // without expanding the old path test to hundreds of thousands.
        let lanes=[0,1,2,3,4,5,6,7,8,9,10,11,12,31,63,127];
        for pitch in [0.5, 1.5, 3.0, 6.0, 8.0, 12.0, 16.0] {
            for height in [28.0, 44.0] {
                let y = rail_y(height);
                for from_lane in lanes {
                    for to_lane in lanes {
                        for kind in [GraphEdgeKind::Through, GraphEdgeKind::Parent(0), GraphEdgeKind::Parent(1)] {
                            let edge = GraphEdge { from_lane:from_lane as u8, to_lane:to_lane as u8, kind };
                            let route = rail_route(&edge, (from_lane + 1) % MAX_GRAPH_LANES, pitch, y);
                            assert_eq!(route.start, (pitch * (from_lane as f32 + 1.0), if kind == GraphEdgeKind::Through { y.top } else { y.middle }));
                            let mut last = route.start;
                            for segment in route.segments.into_iter().flatten() {
                                let (points, to) = match segment {
                                    RailSegment::Line(to) => ([to, to, to], to),
                                    RailSegment::Quad { control, to } => ([control, to, to], to),
                                    RailSegment::Cubic { a, b, to } => ([a, b, to], to),
                                };
                                for p in points {
                                    assert!(p.0 >= pitch && p.0 <= pitch * MAX_GRAPH_LANES as f32);
                                    assert!(p.1 >= last.1 && p.1 <= y.bottom);
                                }
                                last = to;
                            }
                            assert_eq!(last, (pitch * (to_lane as f32 + 1.0), y.bottom));
                            assert!(route.builder(point(px(0.), px(0.)),pitch).build().is_ok());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn shifted_through_and_merge_routes_use_distinct_halves_of_row() {
        let y = rail_y(28.);
        let through = rail_route(&GraphEdge {from_lane:2,to_lane:1,kind:GraphEdgeKind::Through},0,16.,y);
        assert_eq!(through.segments, [
            Some(RailSegment::Line((48.,6.))),
            Some(RailSegment::Quad {control:(48.,14.),to:(32.,14.)}),
            Some(RailSegment::Line((32.,29.))),
        ]);
        let merge = rail_route(&GraphEdge {from_lane:0,to_lane:2,kind:GraphEdgeKind::Parent(2)},0,16.,y);
        assert_eq!(merge.start,(16.,14.));
        assert_eq!(merge.segments,[
            Some(RailSegment::Line((45.,14.))),
            Some(RailSegment::Quad {control:(48.,14.),to:(48.,17.)}),
            Some(RailSegment::Line((48.,29.))),
        ]);
    }

    #[test]
    fn released_node_lane_does_not_connect_unrelated_pending_branch() {
        use alera_gpui_desktop::git_graph_layout::{layout_git_graph,GraphCommit};
        let c = |oid: &str, parents: &[&str]| GraphCommit {
            oid: oid.into(), parents: parents.iter().map(|parent|(*parent).into()).collect(),
        };
        // The left root releases lane zero while the right branch is pending.
        let graph=layout_git_graph(&[c("merge",&["left-root","right"]),c("left-root",&[]),c("right",&[])]).unwrap();
        let row=&graph.rows[1];
        assert_eq!(row.node_lane,0);
        assert_eq!(row.edges.len(),1);
        let edge=&row.edges[0];
        assert_eq!(*edge,GraphEdge {from_lane:1,to_lane:0,kind:GraphEdgeKind::Through});
        for pitch in [6.,8.,12.,16.] {
            for height in [28.,44.] {
                let y=rail_y(height);
                let route=rail_route(edge,row.node_lane,pitch,y);
                let clearance=y.middle+10.*node_scale(pitch)+1.5;
                let Some(RailSegment::Line((x,clear)))=route.segments[0] else {panic!("missing isolated vertical stem")};
                assert_eq!(x,2.*pitch);
                assert!(clear>=clearance-0.001);
                let Some(RailSegment::Cubic {a,b,to})=route.segments[1] else {panic!("missing late shift")};
                assert!(a.1>=clear && b.1>=clear && to.1>=clear);
                assert_eq!(to,(pitch,y.bottom));
                assert!(route.builder(point(px(0.),px(0.)),pitch).build().is_ok());
            }
        }
    }

    #[test]
    fn dense_navigation_preserves_width_and_covers_every_lane(){
        for lanes in [13,32,64,128]{
            for width in [80.,160.,320.,800.]{
                let pitch=graph_lane_pitch(lanes,false,width);
                let fit=GraphRailViewport::fit(lanes,pitch);
                let mut nav=DenseRailNavigation::default();
                for _ in 0..5{nav=nav.zoom(lanes,fit,true);}
                let detail=nav.viewport(lanes,fit);
                assert_eq!(detail.pitch,16.);
                assert_eq!(detail.width,fit.width);
                let mut seen=vec![false;lanes];
                for _ in 0..256{
                    let view=nav.viewport(lanes,fit);
                    let (first,last)=view.visible_range(lanes);
                    for lane in first..=last{seen[lane-1]=true;}
                    assert!(view.offset<=view.max_offset(lanes));
                    if !nav.can_pan(lanes,fit,true){break;}
                    nav=nav.pan(lanes,fit,true);
                }
                assert!(seen.into_iter().all(|seen|seen),"{lanes} {width}");
                let end=nav.viewport(lanes,fit);
                assert_eq!(end.offset,end.max_offset(lanes));
                assert!(!nav.can_pan(lanes,fit,true));
                assert!(end.contains_span(0,lanes-1),"crossing edge must survive culling");
                for _ in 0..5{nav=nav.zoom(lanes,fit,false);}
                assert!(nav.is_fit());
                assert_eq!(nav.viewport(lanes,fit),fit);
            }
        }
    }

    #[test]
    fn octopus_merge_draws_farther_parent_first_without_dropping_any_edge() {
        use alera_gpui_desktop::git_graph_layout::{layout_git_graph,GraphCommit};
        let graph=layout_git_graph(&[GraphCommit {
            oid:"merge".into(), parents:vec!["left".into(),"middle".into(),"right".into()],
        }]).unwrap();
        let row=&graph.rows[0];
        let order=merge_edges_in_paint_order(row);
        assert_eq!(row.edges.len(),3);
        assert_eq!(order.len(),2);
        assert_eq!(order[0].kind,GraphEdgeKind::Parent(2));
        assert_eq!(order[1].kind,GraphEdgeKind::Parent(1));
        assert!(row.edges.iter().any(|edge|edge.kind==GraphEdgeKind::Parent(0)));
    }

    #[test]
    fn rail_geometry_covers_wrapped_sidebar_rows_and_overlaps_neighbors() {
        for height in [28.0, 36.0, 44.0, 60.0] {
            let y = rail_y(height);
            assert_eq!(y.middle, height / 2.0);
            assert!((y.shift_start - height * 6.0 / 28.0).abs() < 0.001);
            assert!(y.shift_start > 0.0 && y.shift_start < y.middle);
            assert_eq!(y.bend, height * 0.75);
            assert!(y.top < 0.0 && y.bottom > height);
            assert!(y.bottom > height + rail_y(28.0).top);
        }
    }
}

/// Fixed 28px vector rail for center-pane commit rows. Tighten lane spacing
/// in narrow windows without dropping edges; geometry uses logical pixels.
pub fn graph_lane_with_density(
    layout: Option<Arc<GraphLaneRow>>,
    max_lanes: usize,
    is_merge: bool,
    is_head: bool,
    viewport:GraphRailViewport,
) -> impl IntoElement {
    graph_lane_impl(layout,max_lanes,is_merge,is_head,viewport,false)
}

/// Insert a non-commit tracking decoration before a real commit without
/// changing its topology. Only already pending parent lanes pass through.
pub(super) fn graph_tracking_lane(anchor:Option<Arc<GraphLaneRow>>,viewport:GraphRailViewport,incoming:bool,height:f32)->impl IntoElement {
    let pitch=viewport.pitch;
    canvas(|bounds,_,_|bounds,move |bounds,_,window,_|{
        let mask=rail_clip(bounds);
        window.with_content_mask(Some(mask),|window|{
        let y=rail_y(f32::from(bounds.size.height));
        let at=|lane:usize,y:f32|point(bounds.left()+px(pitch*(lane as f32+1.0)-viewport.offset),bounds.top()+px(y));
        if let Some(row)=anchor.as_ref(){
            for (lane,color) in row.lane_colors_before.iter().enumerate(){
                if (lane!=row.node_lane || row.has_incoming) && viewport.contains_span(lane,lane){
                    stroke(window,lane_color(*color),at(lane,y.top),at(lane,y.bottom),None,None,pitch);
                }
            }
        }
        let node=anchor.as_ref().map_or(0,|row|row.node_lane);
        if !viewport.contains_span(node,node){return;}
        // Classic boundary marker: outer lane color, dark cutout, thin ring.
        // It is still a decoration of the existing topology, not a commit.
        let center = at(node,y.middle);
        let scale = node_scale(pitch);
        let color = rgb(if incoming{REF_REMOTE_COLOR}else{REF_LOCAL_COLOR});
        circle(window,center,7.0*scale,color,None);
        circle(window,center,4.0*scale,rgb(alera_gpui_desktop::visual_tokens::TOOLBAR),None);
        circle(window,center,5.0*scale,color,Some(rail_stroke_width(pitch)));
        });
    }).w(px(viewport.width)).h(px(height)).flex_shrink_0()
}

/// Clip horizontally while retaining the one-pixel vertical rail bleed.
/// The parent virtual list still clips the entire scrollable viewport.
fn rail_clip(bounds:gpui::Bounds<Pixels>)->gpui::ContentMask<Pixels>{
    gpui::ContentMask{bounds:gpui::Bounds::new(
        point(bounds.left(),bounds.top()-px(RAIL_BLEED)),
        gpui::size(bounds.size.width,bounds.size.height+px(2.*RAIL_BLEED)),
    )}
}

fn graph_lane_impl(
    layout: Option<Arc<GraphLaneRow>>,
    _max_lanes: usize,
    is_merge: bool,
    is_head: bool,
    viewport:GraphRailViewport,
    stretch_height: bool,
) -> impl IntoElement {
    // Sparse rows still occupy the same column as their neighbors.
    let pitch=viewport.pitch;
    let rail = canvas(
        |bounds, _, _| bounds,
        move |bounds, _, window, _| {
            window.with_content_mask(Some(rail_clip(bounds)),|window|{
            let y = rail_y(f32::from(bounds.size.height));
            let at = |lane: usize, y: f32| {
                point(
                    bounds.left() + px(pitch * (lane as f32 + 1.0)-viewport.offset),
                    bounds.top() + px(y),
                )
            };
            let (node_lane, node_color) = if let Some(row) = layout.as_ref() {
                // Through-lanes are drawn together with their outgoing
                // edges as a single path; separate half-strokes can crack.
                // Only the node lane needs an independent incoming stem.
                if row.has_incoming && viewport.contains_span(row.node_lane,row.node_lane) {
                    stroke(
                        window,
                        lane_color(row.node_color),
                        at(row.node_lane, y.top),
                        at(row.node_lane, y.middle),
                        None,
                        None,
                        pitch,
                    );
                }
                let origin = point(bounds.left()-px(viewport.offset), bounds.top());
                for edge in row.edges.iter().filter(|edge| !is_additional_parent(edge) && viewport.contains_span(usize::from(edge.from_lane),usize::from(edge.to_lane))) {
                    paint_rail_edge(window, origin, edge, row, pitch, y);
                }
                for edge in merge_edges_in_paint_order(row).into_iter().filter(|edge|viewport.contains_span(usize::from(edge.from_lane),usize::from(edge.to_lane))) {
                    paint_rail_edge(window, origin, edge, row, pitch, y);
                }
                (row.node_lane, lane_color(row.node_color))
            } else {
                (0, REF_LOCAL_COLOR)
            };
            if !viewport.contains_span(node_lane,node_lane){return;}
            let center = at(node_lane, y.middle);
            // Classic uses a filled node, a hollow merge, and a four-layer
            // HEAD marker. Scale all radii together in compressed lanes.
            let scale = node_scale(pitch);
            let node_color = rgb(node_color);
            let cutout = rgb(alera_gpui_desktop::visual_tokens::TOOLBAR);
            if is_head {
                circle(window, center, 10.0 * scale, gpui::rgba(0xe0e0e029), None);
                circle(window, center, 8.0 * scale, gpui::rgba(0xe0e0e0e6), Some(rail_stroke_width(pitch)));
                circle(window, center, 7.0 * scale, node_color, None);
                circle(window, center, 4.0 * scale, cutout, None);
            } else if is_merge {
                circle(window, center, 5.0 * scale, node_color, None);
                circle(window, center, 2.5 * scale, cutout, None);
            } else {
                circle(window, center, 4.0 * scale, node_color, None);
            }
            });
        },
    )
    .w(px(viewport.width)).flex_shrink_0();
    if stretch_height {
        rail.min_h(px(HEIGHT)).into_any_element()
    } else {
        rail.h(px(HEIGHT)).into_any_element()
    }
}
