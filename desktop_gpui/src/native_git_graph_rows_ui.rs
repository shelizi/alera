//! Viewport-only central Git Graph row rendering. Header and commits share
//! identical logical column geometry, including sparse search results.
use super::*;
use alera_gpui_desktop::git_history::GitCommitRow;
use alera_gpui_desktop::visual_tokens::{ACCENT,FAINT};

const ROW_HEIGHT: f32 = 28.0;
const SIDEBAR_ROW_HEIGHT: f32 = 44.0;
// Classic central row: 8px leading + 12px trailing + 4px graph gap.
// Additional metadata columns each retain Classic's 8px gap.
const CENTER_ROW_FIXED_WIDTH: f32 = 8.0 + 12.0 + 4.0;
const CENTER_META_GAP: f32 = 8.0;
const HEAD_ROW_BACKGROUND: u32 = 0x212121;
const REF_STAR_HEIGHT: f32 = 24.;
const REF_TAG_HEIGHT: f32 = 18.;
// Use explicit logical text metrics instead of the shell's inherited
// text_sm/text_xs scale. Classic bodySmall is 12px and labelSmall 10px.
const GRAPH_SUBJECT_FONT: f32 = 12.;
const GRAPH_SUBJECT_LINE: f32 = 16.;
const GRAPH_META_FONT: f32 = 10.;
const GRAPH_META_LINE: f32 = 14.;
const COMPACT_SUBJECT_PREFERRED: f32 = 112.;

/// Match Classic's category tint, warning-colored favorites and current-ref
/// accent without treating other refs at the same commit as current.
fn ref_badge_colors(color: u32, current: bool, favorite: bool) -> (u32,u32) {
    let fill = if favorite {(native_git_graph_ui::REF_TAG_COLOR << 8) | 0x29}
        else {(color << 8) | if current {0x47} else {0x24}};
    let outline = if current {(ACCENT << 8) | 0xff}
        else if favorite {(native_git_graph_ui::REF_TAG_COLOR << 8) | 0xff}
        else {(color << 8) | 0xb8};
    (fill,outline)
}

/// Keep the persistent selection distinct from transient hover. Classic
/// compare anchors use surfaceVariant; the native selected commit also has
/// its own visual state because its details can stay open.
fn graph_row_colors(head: bool, selected: bool, anchor: bool) -> (Option<u32>, u32) {
    if anchor {
        (Some(PANEL), PANEL)
    } else if selected {
        (Some(ACTIVE), ACTIVE)
    } else if head {
        (Some(HEAD_ROW_BACKGROUND), 0x292929)
    } else {
        (None, ELEVATED)
    }
}

#[derive(Debug,Clone,PartialEq,Eq)]
pub(super) struct GraphRangeAnchor {
    pub oid:String,
    pub generation:u64,
    pub request:u64,
    pub filter:String,
    pub perspective:GitHistoryOptions,
}

impl GraphRangeAnchor {
    fn matches(&self,view:&Workbench,filter:&str)->bool {
        self.generation==view.workspace_generation && self.request==view.git_history_request && self.filter==filter
            && self.perspective.same_history_perspective(&view.git_history_options) && view.git_history_tab_open
    }
}

fn range_modifier(modifiers:gpui::Modifiers)->bool {
    if cfg!(target_os="macos") {modifiers.platform} else {modifiers.control}
}
const AUTHOR_WIDTH: f32 = 140.0;
const DATE_WIDTH: f32 = 88.0;
const HASH_WIDTH: f32 = 76.0;
const REF_OVERFLOW_WIDTH:f32=44.;
const REF_GAP:f32=4.;
const MIN_REF_WIDTH:f32=54.;

// A small incremental subset is cheaper to filter immediately. A larger
// candidate scan must not block the native UI thread.
const MAX_FOREGROUND_GRAPH_FILTER_CANDIDATES:usize=512;

struct PendingGraphFilter {
    key:String,
    cancelled:Arc<AtomicBool>,
}

impl Drop for PendingGraphFilter {
    fn drop(&mut self) {
        self.cancelled.store(true,Ordering::Release);
    }
}

pub(super) struct GitGraphViewCache {
    pub workspace_generation: u64,
    pub history_request: u64,
    pub visibility: GitMergedBranchVisibility,
    pub sparse_search: bool,
    perspective: GitHistoryOptions,
    verified_repository: bool,
    display_filter:String,
    pending_filter:Option<PendingGraphFilter>,
    auto_page: [alera_gpui_desktop::git_graph_render::GraphAutoPage; 2],
    auto_page_pending: bool,
    pub prepared: Arc<PreparedGitGraph>,
    pub matching: alera_gpui_desktop::git_graph_render::GraphMatchCache,
    pub projection: Arc<GraphViewportProjection>,
    unfiltered_projection: Arc<GraphViewportProjection>,
    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
    pub built_on: std::thread::ThreadId,
}

impl GitGraphViewCache {
    /// Constructed exclusively inside the existing history background worker.
    pub(super) fn prepare(history:&GitHistorySnapshot,options:&GitHistoryOptions,workspace_generation:u64,history_request:u64,filter:&str,cancelled:impl Fn()->bool)->Option<Self>{
        Self::prepare_reusing(history,options,workspace_generation,history_request,filter,None,cancelled)
    }

    pub(super) fn prepare_reusing(history:&GitHistorySnapshot,options:&GitHistoryOptions,workspace_generation:u64,history_request:u64,filter:&str,previous:Option<&PreparedGitGraph>,cancelled:impl Fn()->bool)->Option<Self>{
        let visibility=options.merged_visibility;
        let sparse_search=options.search_query.is_some();
        let prepared=Arc::new(PreparedGitGraph::new_cancellable_reusing(history,visibility,sparse_search,previous,&cancelled)?);
        let matching=alera_gpui_desktop::git_graph_render::GraphMatchCache::new(&prepared,filter,sparse_search);
        // Tracking eligibility belongs to the loaded perspective. Only an
        // unfiltered projection may show boundaries; never scan refs/rows
        // again during scroll, repaint, or a return from a local filter.
        let unfiltered_projection=Arc::new(GraphViewportProjection::new(
            Arc::clone(matching.all_indices()),&prepared,history.tracking_boundaries(options,"")));
        let projection=if sparse_search || filter.trim().is_empty(){Arc::clone(&unfiltered_projection)}
            else{Arc::new(GraphViewportProjection::new(Arc::clone(matching.indices()),&prepared,Vec::new()))};
        if cancelled(){return None;}
        Some(Self{workspace_generation,history_request,visibility,sparse_search,prepared,
            perspective:options.clone(),verified_repository:history.repository_relative_root.is_some(),
            display_filter:filter.to_owned(),pending_filter:None,matching,projection,unfiltered_projection,
            auto_page: Default::default(),auto_page_pending:false,
            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
            built_on:std::thread::current().id(),
        })
    }

    fn update_filter(&mut self,filter:&str){
        self.pending_filter=None;
        if self.display_filter==filter{return;}
        let mut matching=self.matching.clone();
        matching.update(&self.prepared,filter);
        self.install_filter(filter,matching);
    }

    fn install_filter(&mut self,filter:&str,matching:alera_gpui_desktop::git_graph_render::GraphMatchCache){
        let previous=Arc::clone(self.matching.indices());
        if self.display_filter.trim()!=filter.trim() {
            self.auto_page=Default::default();
        }
        self.display_filter=filter.to_owned();
        self.matching=matching;
        if self.sparse_search || filter.trim().is_empty(){
            self.projection=Arc::clone(&self.unfiltered_projection);
        }else if Arc::ptr_eq(&self.projection,&self.unfiltered_projection)
            || !Arc::ptr_eq(&previous,self.matching.indices()){
            self.projection=Arc::new(GraphViewportProjection::new(
                Arc::clone(self.matching.indices()),&self.prepared,Vec::new()));
        }
    }

    pub(super) fn retains_perspective(&self,generation:u64,options:&GitHistoryOptions)->bool{
        self.verified_repository && self.workspace_generation==generation
            && self.perspective.same_history_perspective(options)
    }

    fn is_page_expansion(&self,generation:u64,options:&GitHistoryOptions)->bool{
        self.retains_perspective(generation,options)
            && options.max_commits > self.perspective.max_commits
    }

    pub(super) fn expansion_source(&self,generation:u64,options:&GitHistoryOptions)->Option<Arc<PreparedGitGraph>>{
        self.is_page_expansion(generation,options).then(||Arc::clone(&self.prepared))
    }

    fn matches(&self,generation:u64,request:u64,visibility:GitMergedBranchVisibility,sparse:bool)->bool{
        self.workspace_generation==generation && self.history_request==request
            && self.visibility==visibility && self.sparse_search==sparse
    }
}

/// Restore the top reading row with its fractional row offset. GPUI's
/// uniform-list base handle accepts pixel offsets; prepaint clamps the
/// final offset to the new content size. Do not override an explicit
/// pending scroll request (keyboard, filter reset or navigation).
fn restore_graph_reading_offset(
    scroll:&UniformListScrollHandle,previous:&GitGraphViewCache,next:&GitGraphViewCache,
    height:f32,trailing_rows:usize,
){
    let state=scroll.0.borrow();
    if state.deferred_scroll_to_item.is_some() || state.y_flipped || state.last_item_size.is_none(){return;}
    // GPUI 0.3.11 stores padded viewport dimensions in ItemSize::item,
    // not the height of one uniform-list row. Use our fixed row contract.
    let viewport=f32::from(state.base_handle.bounds().size.height);
    let offset=state.base_handle.offset();
    let top=-f32::from(offset.y);
    if !height.is_finite() || height<=0. || !viewport.is_finite() || viewport<=0. || !top.is_finite() || top<=0.{return;}
    let old_position=(top/height).floor() as usize;
    let remainder=(top-old_position as f32*height).clamp(0.,height);
    let target=next.projection.remap_reading_position(&previous.projection,&previous.prepared,&next.prepared,old_position);
    let new_top=target.map_or(0.,|position|position as f32*height+remainder);
    // Clamp now as well, including the case where the new list is shorter
    // than the viewport, which otherwise may leave a positive scroll offset.
    let max_top=((next.projection.len()+trailing_rows) as f32*height-viewport).max(0.);
    state.base_handle.set_offset(gpui::point(offset.x,px(-new_top.min(max_top))));
}

impl Workbench {
    /// Use the live retained viewport immediately before the replacement
    /// snapshot installs, so scrolling during the background refresh wins.
    pub(super) fn restore_git_graph_reading_position(&self,next:&mut GitGraphViewCache,history:&GitHistorySnapshot,filter:&str){
        // A query typed during the history worker must not cause a large
        // synchronous scan when that snapshot installs. The next render
        // schedules it, and the old reading anchor is irrelevant.
        if next.matching.candidate_count(&next.prepared,filter)>MAX_FOREGROUND_GRAPH_FILTER_CANDIDATES{return;}
        next.update_filter(filter);
        let Some(previous)=self.git_graph_render_cache.as_ref()else{return;};
        if !previous.retains_perspective(self.workspace_generation,&self.git_history_options)
            || !next.retains_perspective(self.workspace_generation,&self.git_history_options)
            || previous.display_filter!=filter{return;}
        let more=history.truncated && !history.scan_limit_reached
            && self.git_history_options.max_commits.max(HISTORY_PAGE_STEP)<MAX_HISTORY_PAGE;
        if self.git_history_tab_open && self.git_graph_center_open
            && self.git_center_graph_filter==format!("{}:{filter}",next.sparse_search){
            restore_graph_reading_offset(&self.git_center_graph_scroll,previous,next,ROW_HEIGHT,usize::from(more));
        }
        if self.git_history_sidebar_open && self.git_sidebar_commit_filter.as_ref().is_some_and(|identity|
            identity.0==self.workspace_generation && identity.2==next.visibility && identity.3==next.sparse_search && identity.4==filter){
            restore_graph_reading_offset(&self.git_sidebar_commit_scroll,previous,next,SIDEBAR_ROW_HEIGHT,0);
        }
    }
}

fn relative_commit_time(timestamp: i64, now: i64) -> String {
    let age = now.saturating_sub(timestamp).max(0);
    match age {
        0..=59 => "just now".into(),
        60..=3599 => format!("{}m ago", age / 60),
        3600..=86399 => format!("{}h ago", age / 3600),
        86400..=2591999 => format!("{}d ago", age / 86400),
        _ => chrono::DateTime::<chrono::Utc>::from_timestamp(timestamp, 0)
            .map(|date| date.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()).unwrap_or_else(|| "—".into()),
    }
}

/// Exact metadata remains available when responsive columns are hidden.
fn commit_metadata_tooltip(commit:&GitCommitRow)->String{
    let date=chrono::DateTime::<chrono::Utc>::from_timestamp(commit.timestamp,0)
        .map(|value|value.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S %:z").to_string())
        .unwrap_or_else(||"—".into());
    format!("{}\n{}\n{}\n{}",commit.subject,commit.author,date,commit.oid)
}

/// Paint Classic's 3px HEAD stripe and subtle 1px outline without consuming
/// flex space or introducing a different lane origin for HEAD rows.
fn head_outline_bounds(bounds: gpui::Bounds<gpui::Pixels>) -> [gpui::Bounds<gpui::Pixels>; 4] {
    let stripe = px(3.).min(bounds.size.width);
    let edge = px(1.).min(bounds.size.height / 2.).min((bounds.size.width - stripe).max(px(0.)));
    let width = (bounds.size.width - stripe).max(px(0.));
    let rect = |x, y, w, h| gpui::Bounds::new(gpui::point(x, y), gpui::size(w, h));
    [
        rect(bounds.left(), bounds.top(), stripe, bounds.size.height),
        rect(bounds.left() + stripe, bounds.top(), width, edge),
        rect(bounds.right() - edge, bounds.top() + edge, edge, (bounds.size.height - edge * 2.).max(px(0.))),
        rect(bounds.left() + stripe, bounds.bottom() - edge, width, edge),
    ]
}

fn head_row_accent(_sidebar:bool,_oid:String)->impl IntoElement{
    gpui::canvas(|bounds,_,_|bounds,move |bounds,_,window,_|{
        let outline = head_outline_bounds(bounds);
        window.paint_quad(gpui::fill(outline[0],rgb(ACCENT)));
        for edge in &outline[1..] {
            window.paint_quad(gpui::fill(*edge,gpui::rgba((ACCENT << 8) | 0x47)));
        }
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){
            crate::native_git_graph_workbench_smoke::record_head_outline(_sidebar,_oid.clone(),outline);
        }
    }).absolute().inset_0()
}

fn date_cell(label:impl Into<gpui::SharedString>,width:f32,_key:String)->impl IntoElement{
    let text=div().min_w_0().truncate().text_size(px(GRAPH_META_FONT)).line_height(px(GRAPH_META_LINE)).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(FAINT)).child(label.into());
    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
    let text=if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){
        text.relative().child(gpui::canvas(|bounds,_,_|bounds,move |bounds,_,_,_|{
            crate::native_git_graph_workbench_smoke::record_graph_date(_key.clone(),bounds);
        }).absolute().top_0().left_0().w_full().h_full())
    }else{text};
    div().ml_1().w(px(width)).min_w_0().flex_shrink_0().flex().items_center().justify_end().child(text)
}

fn meta_cell(label: impl Into<gpui::SharedString>, width: f32) -> impl IntoElement {
    div().w(px(width)).flex_shrink_0().min_w_0().truncate()
        .text_size(px(GRAPH_META_FONT)).line_height(px(GRAPH_META_LINE)).font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(MUTED)).child(label.into())
}

fn center_meta_cell(label: impl Into<gpui::SharedString>, width: f32) -> impl IntoElement {
    div().ml_1().w(px(width)).flex_shrink_0().min_w_0().child(meta_cell(label, width))
}

/// Instrument actual commit-column geometry only in the native QA build.
fn probe_commit_column(_key: String) -> impl IntoElement {
    gpui::canvas(|bounds,_,_|bounds,move |_bounds,_,_,_|{
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        crate::native_git_graph_workbench_smoke::record_graph_subject(_key.clone(),_bounds);
    }).absolute().inset_0()
}

/// Shared width budget for the header, commit rows and boundary rails.
/// Inputs are logical pane widths after sidebar/split chrome is accounted for.
#[derive(Clone,Copy,Debug)]
pub(super) struct GraphRowGeometry{
    pub pitch:f32,
    pub rail:native_git_graph_ui::GraphRailViewport,
    pub compact:bool,
    author:f32,
    date:f32,
    hash:f32,
    content:f32,
    width:f32,
    sidebar:bool,
}
#[derive(Clone,Copy,Debug)]
struct RefBudget{visible:usize,max_width:f32}

impl GraphRowGeometry{
    pub(super) fn new(width:f32,lanes:usize,sidebar:bool)->Self{
        let width=width.max(0.);
        let compact=sidebar || width<700.;
        let subject=if width<260.{32.}else{64.};
        let available=(width-CENTER_ROW_FIXED_WIDTH).max(0.);
        let pitch=native_git_graph_ui::graph_lane_pitch(lanes,compact,available-subject-REF_OVERFLOW_WIDTH-REF_GAP);
        let body=(available-native_git_graph_ui::center_graph_lane_width(lanes,pitch)).max(0.);
        let (author,date,hash)=if sidebar{
            (0.,0.,if body>=140.{64.}else{0.})
        }else if width>=700. && body>=470.{
            (AUTHOR_WIDTH,DATE_WIDTH,HASH_WIDTH)
        }else if width>=540. && body>=380.{
            (96.,72.,68.)
        }else if width>=360. && body>=220.{
            (0.,0.,68.)
        }else{(0.,0.,0.)};
        let meta=if sidebar{0.}else{[author,date,hash].into_iter().filter(|w|*w>0.).map(|w|w+CENTER_META_GAP).sum()};
        Self{pitch,rail:native_git_graph_ui::GraphRailViewport::fit(lanes,pitch),compact,author,date,hash,content:(body-meta).max(0.),width,sidebar}
    }

    fn anchor_chip(self,anchor:bool)->bool{anchor && self.content>=216. && !self.sidebar}

    fn refs(self,count:usize,anchor:bool)->RefBudget{
        let minimum=if self.sidebar || self.width<260.{32.}else{64.};
        // Keep the commit subject useful when a long badge consumes its
        // entire pixel budget. The preferred reserve applies only when
        // enough room remains for one useful pill (and overflow if needed).
        // Extremely narrow panes keep the former minimum and never drop lanes.
        let overhead=if count>1{REF_OVERFLOW_WIDTH+REF_GAP}else{0.}
            +if self.anchor_chip(anchor){44.}else{0.};
        let preferred=if !self.sidebar && self.compact && self.width>=400.{
            (self.content-overhead-MIN_REF_WIDTH-REF_GAP).clamp(minimum,COMPACT_SUBJECT_PREFERRED)
        }else{minimum};
        let available=(self.content-preferred-if self.anchor_chip(anchor){44.}else{0.}).max(0.);
        let cap=if self.sidebar{if self.width>=416.{2}else{1}}else if self.compact{if self.width>=460.{2}else{1}}else{3};
        for visible in (1..=count.min(cap)).rev(){
            let overflow=if visible<count{REF_OVERFLOW_WIDTH+REF_GAP}else{0.};
            let each=(available-overflow-REF_GAP*visible as f32)/visible as f32;
            if each>=MIN_REF_WIDTH{
                return RefBudget{visible,max_width:each.min(if self.sidebar{110.}else if self.compact{116.}else{160.})};
            }
        }
        RefBudget{visible:0,max_width:0.}
    }
}

pub(super) fn graph_column_header(lanes:usize,geometry:GraphRowGeometry)->gpui::AnyElement {
    let compact=geometry.compact;
    div().id("git-center-graph-column-header").h(px(26.)).flex_shrink_0().w_full()
        .flex().items_center().gap_1().pl_2().pr_3()
        .bg(rgb(PANEL)).border_b_1().border_color(rgb(BORDER))
        .child(meta_cell(if lanes>12 {format!("Graph ({lanes})")} else {"Graph".into()}, geometry.rail.width))
        .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED))
            .when(cfg!(all(feature="workbench-graph-smoke",debug_assertions)) && std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"),
                |column|column.relative().child(probe_commit_column("column:header".into())))
            .child(if compact {"Commit"}else if cfg!(target_os="macos") {"Commit - Cmd+click two commits to compare"}else{"Commit - Ctrl+click two commits to compare"}))
        .when(geometry.author>0.,|row|row.child(center_meta_cell("Author",geometry.author)))
        .when(geometry.date>0.,|row|row.child(date_cell("Date",geometry.date,"header".into())))
        .when(geometry.hash>0.,|row|row.child(center_meta_cell("Hash",geometry.hash))).into_any_element()
}

impl Workbench {
    /// Central and sidebar use the same immutable history projection and
    /// matching-index allocation. Repaint/scroll do not rebuild topology.
    pub(super) fn retains_git_graph_while_loading(&self)->bool{
        self.git_history_loading && self.git_history_open && self.git_graph_render_cache.as_ref().is_some_and(|cache|
            cache.retains_perspective(self.workspace_generation,&self.git_history_options))
    }

    pub(super) fn git_graph_more_available(&self)->bool{
        !self.git_history_loading && self.git_history_open
            && self.git_history.as_ref().is_some_and(|history|history.truncated && !history.scan_limit_reached)
            && self.git_history_options.max_commits.max(HISTORY_PAGE_STEP)<MAX_HISTORY_PAGE
    }

    /// A retained page already had a trailing row before this request.
    /// Keep that row even if the requested limit has reached the final cap.
    pub(super) fn git_graph_loading_older(&self)->bool{
        self.retains_git_graph_while_loading()
            && self.git_history.as_ref().is_some_and(|history|history.truncated && !history.scan_limit_reached)
            && self.git_graph_render_cache.as_ref().is_some_and(|cache|
                cache.is_page_expansion(self.workspace_generation,&self.git_history_options))
    }

    /// The installed request belongs to the snapshot, not to the worker
    /// currently in flight. Old menus must never acquire the new ticket.
    pub(super) fn installed_graph_request(&self)->u64{
        self.git_graph_render_cache.as_ref().map_or_else(||
            if self.git_history_loading{self.git_history_request.wrapping_sub(1)}else{self.git_history_request},
            |cache|cache.history_request)
    }

    /// Only the exact completed graph already prepared for this workspace,
    /// perspective and visible filter. Do not schedule filter or Git work.
    pub(super) fn mcp_loaded_git_graph(&self, cx:&App)->Option<String>{
        if !self.git_history_tab_open || self.git_history_loading || self.git_history_error.is_some() {
            return None;
        }
        let cache=self.git_graph_render_cache.as_ref()?;
        let history=self.git_history.as_ref()?;
        if !cache.retains_perspective(self.workspace_generation,&self.git_history_options)
            || !cache.matches(self.workspace_generation,self.git_history_request,
                self.git_history_options.merged_visibility,self.git_history_options.search_query.is_some())
            || cache.pending_filter.is_some()
            || cache.display_filter.trim()!=self.git_graph_search_input.read(cx).query().trim()
            || cache.prepared.topology_error.is_some() {
            return None;
        }
        let rows=cache.projection.viewport(0..cache.projection.len()).filter_map(|entry|match entry{
            GraphViewportEntry::Commit(index)=>cache.prepared.rows.get(index),
            GraphViewportEntry::Boundary{..}=>None,
        });
        alera_gpui_desktop::git_graph_render::loaded_git_graph_text(
            rows,history.truncated || history.scan_limit_reached || self.git_graph_more_available(),
            2*1024*1024,
        )
    }

    pub(super) fn git_graph_local_filter_pending(&self)->bool{
        self.git_graph_render_cache.as_ref().is_some_and(|cache|cache.pending_filter.is_some())
    }

    /// Invalidate a queued worker immediately when the input changes, rather
    /// than waiting for the next render. Completed old queries cannot install.
    pub(super) fn cancel_obsolete_git_graph_filter(&mut self,filter:&str){
        if let Some(cache)=self.git_graph_render_cache.as_mut(){
            if cache.pending_filter.as_ref().is_some_and(|pending|pending.key!=filter.trim()){
                cache.pending_filter=None;
            }
        }
    }

    pub(super) fn prepared_git_graph_for_filter(&mut self,filter:&str,sparse:bool,cx:&mut Context<Self>)->(Option<Arc<PreparedGitGraph>>,Arc<Vec<usize>>,Option<Arc<GraphViewportProjection>>){
        let retained=self.retains_git_graph_while_loading();
        let visibility=self.git_history_options.merged_visibility;
        let Some(cache)=self.git_graph_render_cache.as_mut().filter(|cache|
            if self.git_history_loading{retained && cache.sparse_search==sparse}
            else{cache.matches(self.workspace_generation,self.git_history_request,visibility,sparse)})
        else{return (None,Arc::new(Vec::new()),None);};
        let pending_view=|| (None,Arc::new(Vec::new()),None);
        if cache.pending_filter.as_ref().is_some_and(|pending|pending.key==filter.trim()){
            return pending_view();
        }
        if cache.matching.candidate_count(&cache.prepared,filter)<=MAX_FOREGROUND_GRAPH_FILTER_CANDIDATES{
            cache.update_filter(filter);
            return (Some(Arc::clone(&cache.prepared)),Arc::clone(cache.matching.indices()),Some(Arc::clone(&cache.projection)));
        }

        let filter=filter.trim().to_owned();
        let graph=Arc::clone(&cache.prepared);
        let worker_graph=Arc::clone(&graph);
        let mut matching=cache.matching.clone();
        let cancelled=Arc::new(AtomicBool::new(false));
        cache.pending_filter=Some(PendingGraphFilter{key:filter.clone(),cancelled:Arc::clone(&cancelled)});
        let worker_cancelled=Arc::clone(&cancelled);
        let worker_filter=filter.clone();
        cx.spawn(async move |view,cx|{
            let result=cx.background_spawn(async move{
                matching.update_cancellable(&worker_graph,&worker_filter,||worker_cancelled.load(Ordering::Acquire))
                    .then_some(matching)
            }).await;
            view.update(cx,|view,cx|{
                let current=view.git_graph_search_input.read(cx).query().trim()==filter;
                let Some(cache)=view.git_graph_render_cache.as_mut()else{return;};
                if !Arc::ptr_eq(&cache.prepared,&graph) || !cache.pending_filter.as_ref().is_some_and(|pending|
                    Arc::ptr_eq(&pending.cancelled,&cancelled)){return;}
                let valid=current && !cancelled.load(Ordering::Acquire);
                cache.pending_filter=None;
                if valid {
                    if let Some(matching)=result{cache.install_filter(&filter,matching);}
                }
                cx.notify();
            }).ok();
        }).detach();
        pending_view()
    }

    /// Deferred virtual-list processors must not attach fresh action
    /// identities to a retired snapshot or to an obsolete filtered view.
    /// None means discard the row; Some(false) is the retained read-only view.
    pub(super) fn graph_viewport_interaction(&self,graph:&Arc<PreparedGitGraph>,projection:&Arc<GraphViewportProjection>)->Option<bool>{
        let cache=self.git_graph_render_cache.as_ref()?;
        if !self.git_history_open || cache.pending_filter.is_some() || !Arc::ptr_eq(&cache.prepared,graph)
            || !Arc::ptr_eq(&cache.projection,projection){return None;}
        if self.git_history_loading {
            self.retains_git_graph_while_loading().then_some(false)
        }else{
            cache.matches(self.workspace_generation,self.git_history_request,
                self.git_history_options.merged_visibility,self.git_history_options.search_query.is_some()).then_some(true)
        }
    }

    /// Trigger one shared page request from either actual scrolling list.
    /// Explicit full-history searches and local filters retain manual paging:
    /// a short match list must not cause an unbounded repository-wide walk.
    pub(super) fn observe_graph_auto_page(
        &mut self, graph:&Arc<PreparedGitGraph>, projection:&Arc<GraphViewportProjection>,
        range:&std::ops::Range<usize>, sidebar:bool, window:&mut Window, cx:&mut Context<Self>,
    ) {
        if self.git_history_options.search_query.is_some()
            || !self.git_graph_search_input.read(cx).query().trim().is_empty()
            || self.graph_viewport_interaction(graph,projection)!=Some(true)
            || !self.git_graph_more_available() {
            return;
        }
        let pane=usize::from(sidebar);
        let ahead=if sidebar {4}else{12};
        let Some(cache)=self.git_graph_render_cache.as_mut()else{return;};
        let advanced=cache.auto_page[pane].observe(range,projection.len(),ahead);
        if !advanced || cache.auto_page_pending {return;}
        cache.auto_page_pending=true;
        let owner=cx.entity().downgrade();
        let graph=Arc::clone(graph);
        let projection=Arc::clone(projection);
        window.defer(cx,move |_,cx|{
            let _=owner.update(cx,|view,cx|{
                let Some(cache)=view.git_graph_render_cache.as_mut()else{return;};
                if !Arc::ptr_eq(&cache.prepared,&graph){return;}
                cache.auto_page_pending=false;
                let near_end=cache.auto_page[pane].near_end(projection.len(),ahead);
                if !near_end || view.graph_viewport_interaction(&graph,&projection)!=Some(true)
                    || !view.git_graph_search_input.read(cx).query().trim().is_empty()
                    || view.git_history_options.search_query.is_some()
                    || (sidebar && !view.git_history_sidebar_open)
                    || (!sidebar && (!view.git_history_tab_open || !view.git_graph_center_open)){
                    return;
                }
                view.load_more_git_history(cx);
            });
        });
    }

    /// Compact fixed-height commit rows, identical targets to central Graph.
    fn render_sidebar_git_commit(&mut self,index:usize,row:&PreparedGitGraphRow,lanes:usize,geometry:GraphRowGeometry,interactive:bool,cx:&mut Context<Self>)->gpui::AnyElement {
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){
            crate::native_git_graph_workbench_smoke::record_sidebar_commit(index);
        }
        let oid=row.commit.oid.clone();
        let menu_oid=oid.clone();
        let generation=self.workspace_generation;
        let request=self.git_history_request;
        let anchor=self.current_graph_range_anchor(cx).is_some_and(|anchor|anchor.oid==oid);
        let expanded=self.git_sidebar_commit_inspector.expanded(&oid);
        let selected=expanded || self.git_graph_selected_commit.as_deref()==Some(oid.as_str());
        let inspector_subject=row.commit.subject.clone();
        let probe_oid=format!("sidebar-subject:{oid}");
        let budget=geometry.refs(row.labels.len(),false);
        let badge_limit=budget.visible;
        let hidden=row.labels.len().saturating_sub(badge_limit);
        let overflow=(interactive && hidden>0).then(||Self::kit_git_graph_ref_overflow_menu(cx.entity().downgrade(),oid.clone(),Arc::clone(&row.labels),badge_limit,generation,request));
        let badges=self.render_graph_ref_badges(&oid,&row.labels,badge_limit,budget.max_width,true,true,interactive,cx);
        let (background,hover)=graph_row_colors(row.is_head,selected,anchor);
        let item=div().id(("git-graph-commit",index)).h(px(SIDEBAR_ROW_HEIGHT)).w_full().min_w_0().flex_shrink_0()
            .flex().items_stretch().gap_1().pl_2().pr(px(6.)).when(interactive,|item|item.cursor_pointer())
            .text_size(px(GRAPH_META_FONT)).line_height(px(GRAPH_META_LINE))
            .when_some(background,|item,color|item.bg(rgb(color)))
            .relative().when(row.is_head,|item|item.child(head_row_accent(true,oid.clone())))
            .when(interactive,|item|item.hover(move |style|style.bg(rgb(hover))))
            .child(native_git_graph_ui::graph_lane_stretched_compact(row.topology.clone(),lanes,row.commit.parent_ids.len()>1,row.is_head,geometry.pitch))
            .child(div().flex_1().min_w_0().flex().flex_col().justify_center().overflow_hidden()
                .child(div().flex().items_center().gap_1().h(px(18.)).min_w_0()
                    .child(icon(if expanded {UiIcon::ChevronDown} else {UiIcon::ChevronRight},12.,MUTED))
                    .when(anchor && geometry.content>=180.,|line|line.child(native_components::status_tag("Base",ELEVATED,TEXT)))
                    .child(div().id(("git-sidebar-commit-subject",index)).flex_1().min_w_0().truncate()
                        .text_size(px(GRAPH_SUBJECT_FONT)).line_height(px(GRAPH_SUBJECT_LINE)).text_color(rgb(TEXT))
                        .tooltip({let detail=commit_metadata_tooltip(&row.commit);move |window,cx|gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(window,cx)})
                        .font_weight(gpui::FontWeight::NORMAL)
                        .relative()
                        .child(row.commit.subject.clone())
                        .when(cfg!(all(feature="workbench-graph-smoke",debug_assertions)),|subject|subject.child(probe_commit_column(probe_oid))))
                    .when(geometry.hash>0.,|line|line.child(meta_cell(row.commit.short.clone(),geometry.hash))))
                .child(div().flex().items_center().gap_1().h(px(24.)).min_w_0().overflow_hidden()
                    .children(badges)
                    .when_some(overflow,|line,menu|line.child(Button::new(("git-sidebar-ref-overflow",index)).small().ghost().w(px(REF_OVERFLOW_WIDTH)).h(px(22.)).p_0().flex_shrink_0().label(format!("+{hidden}")).tooltip("Show remaining references").dropdown_menu(menu)))
                    .when(!interactive && hidden>0,|line|line.child(Button::new(("git-sidebar-ref-overflow",index)).small().ghost().w(px(REF_OVERFLOW_WIDTH)).h(px(22.)).p_0().flex_shrink_0().label(format!("+{hidden}")).disabled(true)))
                    .child(div().flex_1().min_w_0().truncate().text_color(rgb(MUTED)).child(row.commit.author.clone()))));
        if !interactive{return item.into_any_element();}
        item.on_click(cx.listener(move |view,event:&gpui::ClickEvent,_,cx|{
                if view.workspace_generation!=generation || view.git_history_request!=request || view.git_history_loading{return;}
                if view.git_history_tab_open && range_modifier(event.modifiers()){
                    view.select_graph_commit_row(oid.clone(),event.modifiers(),generation,request,cx);
                }else{view.toggle_sidebar_commit_files(oid.clone(),inspector_subject.clone(),generation,request,cx);}
            }))
            .context_menu(Self::kit_git_graph_commit_menu(cx.entity().downgrade(),GraphCommitTarget::commit(self,menu_oid,row.commit.subject.clone()),row.commit.parents))
            .into_any_element()
    }

    /// The history has its own explicit-height virtual viewport. Ref/filter
    /// controls scroll separately so the list never disappears in a clipped
    /// natural-height column. All already-loaded commits remain accessible.
    pub(super) fn render_sidebar_git_history(&mut self,filter:&str,sparse:bool,width:f32,cx:&mut Context<Self>)->(Option<gpui::AnyElement>,Option<String>){
        if !self.git_history_sidebar_open{return (None,None);}
        let identity=(self.workspace_generation,self.git_history_request,self.git_history_options.merged_visibility,sparse,filter.to_owned());
        if self.git_sidebar_commit_filter.as_ref()!=Some(&identity){
            // A replacement page/refresh with the same visible perspective
            // retains valid expansions. Local search/visibility changes still
            // close them so hidden commits cannot leave misleading panels.
            let changed_perspective=self.git_sidebar_commit_filter.as_ref().is_none_or(|previous|
                previous.0!=identity.0 || previous.2!=identity.2 || previous.3!=identity.3 || previous.4!=identity.4);
            self.git_sidebar_commit_filter=Some(identity);
            if changed_perspective {
                self.git_sidebar_commit_inspector.close();
                self.git_sidebar_commit_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
            }
        }
        let (prepared,_,projection)=self.prepared_git_graph_for_filter(filter,sparse,cx);
        let lanes=prepared.as_ref().map_or(1,|graph|graph.lane_count.max(1));
        let geometry=GraphRowGeometry::new(width,lanes,true);
        let working=self.render_graph_working_boundary(filter,geometry.rail,true,cx);
        let note=if self.git_graph_local_filter_pending(){Some("Filtering loaded commits…".into())}
            else if self.git_graph_loading_older(){Some("Loading older commits…".into())}
            else if sparse{Some("Search results omit parent rails".into())}else{
            prepared.as_ref().and_then(|graph|graph.topology_error.as_ref().map(|error|format!("Topology unavailable: {error}")))
                .or_else(|| (lanes>12).then(|| if geometry.pitch<2. {format!("{lanes} graph lanes · Open central Graph for more detail")}else{format!("{lanes} graph lanes")}))
        };
        let viewport=prepared.zip(projection).and_then(|(graph,projection)|{
            let count=projection.len();
            if count==0{return None;}
            Some(gpui::uniform_list("git-sidebar-graph-virtual-commits",count,cx.processor(move |view,range:std::ops::Range<usize>,window,cx|{
                let Some(interactive)=view.graph_viewport_interaction(&graph,&projection)else{
                    return range.map(|_|div().h(px(SIDEBAR_ROW_HEIGHT)).w_full().into_any_element()).collect();
                };
                if interactive {view.observe_graph_auto_page(&graph,&projection,&range,true,window,cx);}
                projection.viewport(range).filter_map(|entry|match entry{
                    GraphViewportEntry::Commit(index)=>graph.rows.get(index).map(|row|view.render_sidebar_git_commit(index,row,lanes,geometry,interactive,cx)),
                    GraphViewportEntry::Boundary{anchor,boundary}=>graph.rows.get(anchor).map(|row|view.render_graph_tracking_boundary(boundary,row.topology.clone(),geometry.rail,true,interactive,cx)),
                }).collect::<Vec<_>>()
            })).track_scroll(&self.git_sidebar_commit_scroll).h(px(SIDEBAR_ROW_HEIGHT*count.min(5) as f32)).w_full().flex_shrink_0().into_any_element())
        });
        (Some(div().id("git-graph-commits").flex().flex_col().flex_shrink_0().w_full().min_w_0()
            .when_some(working,|body,row|body.child(row))
            .when_some(viewport,|body,list|body.child(list))
            .when_some(self.render_sidebar_commit_inspector(cx),|body,inspector|body.child(inspector))
            .into_any_element()),note)
    }

    pub(super) fn current_graph_range_anchor(&self,cx:&App)->Option<&GraphRangeAnchor>{
        self.git_graph_range_anchor.as_ref().filter(|anchor|anchor.matches(self,self.git_graph_search_input.read(cx).query()))
    }

    pub(super) fn select_graph_commit_row(&mut self,oid:String,modifiers:gpui::Modifiers,generation:u64,request:u64,cx:&mut Context<Self>){
        if self.workspace_generation!=generation || self.git_history_request!=request || self.git_history_loading || !self.git_history_tab_open
            || !self.git_history.as_ref().is_some_and(|history|history.commits.iter().any(|commit|commit.oid==oid)){return;}
        if !range_modifier(modifiers) {
            self.preview_git_graph_commit(oid,cx);return;
        }
        if let Some(anchor)=self.current_graph_range_anchor(cx).cloned(){
            if anchor.oid==oid{return;}
            if self.git_history.as_ref().is_some_and(|history|history.commits.iter().any(|commit|commit.oid==anchor.oid)){
                self.git_graph_range_anchor=None;
                self.preview_git_graph_selection(oid.clone(),ComparisonIntent::CommitRange{base:anchor.oid,head:oid},cx);
                return;
            }
        }
        self.git_graph_range_anchor=Some(GraphRangeAnchor{
            oid,generation,request,filter:self.git_graph_search_input.read(cx).query().to_owned(),perspective:self.git_history_options.clone(),
        });
        cx.notify();
    }

    pub(super) fn render_graph_range_hint(&self,cx:&mut Context<Self>)->Option<gpui::AnyElement>{
        let anchor=self.current_graph_range_anchor(cx)?;
        let short=anchor.oid.chars().take(8).collect::<String>();
        let modifier=if cfg!(target_os="macos"){"Cmd"}else{"Ctrl"};
        Some(div().id("git-graph-range-anchor").h(px(28.)).flex_shrink_0().flex().items_center().gap_2().px_2().bg(rgb(ELEVATED)).border_b_1().border_color(rgb(BORDER))
            .child(icon(UiIcon::GitCompare,14.,TEXT))
             .child(div().flex_1().min_w_0().truncate().text_xs().child(if self.git_history_loading {format!("Base {short} · Loading older history…")}else{format!("Base {short} · {modifier}+click another commit")}))
            .child(icon_button("git-graph-range-clear",UiIcon::Close,"Clear comparison base",false)
                .on_click(cx.listener(|view,_,_,cx|{view.git_graph_range_anchor=None;cx.notify();})))
            .into_any_element())
    }

    /// A single badge renderer for both Graph surfaces. Right-click always
    /// resolves the exact Ref, and favorite actions never propagate to rows.
    pub(super) fn render_graph_ref_badges(&self,oid:&str,labels:&[String],limit:usize,max_width:f32,_compact:bool,sidebar:bool,interactive:bool,cx:&mut Context<Self>)->Vec<gpui::AnyElement>{
        labels.iter().take(limit).enumerate().map(|(label_index,label)| {
            let color = if label.starts_with("refs/remotes/") {
                native_git_graph_ui::REF_REMOTE_COLOR
            } else if label.starts_with("refs/tags/") {
                native_git_graph_ui::REF_TAG_COLOR
            } else { native_git_graph_ui::REF_LOCAL_COLOR };
            let display = label.strip_prefix("refs/tags/").or_else(|| label.strip_prefix("refs/remotes/"))
                .or_else(|| label.strip_prefix("refs/heads/")).unwrap_or(label);
            // Truncate by measured pixels, not a character count: Unicode
            // names and wide panes should use the actual allocated space.
            let display = display.to_owned();
            let key = label.strip_prefix("refs/heads/").unwrap_or(label).to_owned();
            let ref_target = GraphRefTarget::from_label(self,label,oid);
            let can_star = self.git_history_options.supports_shared_favorites() && !label.starts_with("refs/tags/") && ref_target.is_some();
            let favorite=can_star && self.git_history_options.graph_favorites().contains(&key);
            let current=ref_target.as_ref().is_some_and(GraphRefTarget::is_current_branch);
            let (fill,outline)=ref_badge_colors(color,current,favorite);
            let star_target=ref_target.clone();
            let star_enabled = interactive && self.can_edit_graph_git_favorites() && !self.git_history_loading;
            let badge = div().id((if sidebar {"git-sidebar-ref-badge"}else{"git-center-ref-badge"},label_index)).flex().items_center()
                .max_w(px(max_width)).min_w_0().flex_shrink_0().h(px(if can_star {REF_STAR_HEIGHT}else{REF_TAG_HEIGHT}))
                .px(px(6.)).rounded_full().border_1()
                .when(current,|pill|pill.border_2().shadow(vec![
                    gpui::BoxShadow::new(px(0.),px(0.),gpui::rgba((ACCENT<<8)|0x2e).into())
                        .blur_radius(px(6.)).spread_radius(px(1.))
                ]))
                .border_color(gpui::rgba(outline)).bg(gpui::rgba(fill))
                .text_size(px(10.)).line_height(px(12.))
                .font_weight(if current{gpui::FontWeight::EXTRA_BOLD}else{gpui::FontWeight::BOLD}).text_color(rgb(color))
                .tooltip({let full=if favorite {format!("{label} · Favorite")}else{label.clone()};move |window,cx|gpui_kit::component::tooltip::Tooltip::new(full.clone()).build(window,cx)})
                .when(can_star, |badge| {
                    let button=Button::new((if sidebar {"git-sidebar-ref-star"}else{"git-center-ref-star"},label_index)).small().ghost().w(px(20.)).h(px(20.)).p_0().flex_shrink_0()
                        .child(div().text_size(px(16.)).line_height(px(20.)).text_color(rgb(if favorite {native_git_graph_ui::REF_TAG_COLOR}else{MUTED})).child(if favorite {"★"}else{"☆"})).selected(favorite)
                        .disabled(!star_enabled).tooltip(if favorite { "Remove From Favorites" } else { "Add To Favorites" })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            cx.stop_propagation();
                            if star_target.as_ref().is_some_and(|target|target.current_in(view))
                                && view.git_history_options.graph_favorites().contains(&key) == favorite
                                {
                                view.persist_shared_git_favorite(key.clone(), cx);
                            }
                        }));
                    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
                    if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1") {
                        return badge.child(crate::native_git_graph_workbench_smoke::probe_favorite_star(sidebar,oid.to_owned(),label.clone(),favorite,star_enabled,button));
                    }
                    badge.child(button)
                })
                .child(div().min_w_0().truncate().child(display));
            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
            let badge=if sidebar && std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1") {
                let oid=oid.to_owned();let label=label.clone();
                badge.relative().child(gpui::canvas(|bounds,_,_|bounds,move |bounds,_,_,_|{
                    crate::native_git_graph_workbench_smoke::record_sidebar_badge(oid.clone(),label.clone(),bounds);
                }).absolute().top_0().left_0().w_full().h_full())
            }else{badge};
            let badge=if let Some(target) = ref_target.filter(|_|interactive) {
                badge.context_menu(Self::kit_git_graph_ref_menu(cx.entity().downgrade(), target)).into_any_element()
            } else { badge.into_any_element() };
            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
            let badge=if !sidebar && std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1") {
                // Probe the outer box from a borderless wrapper. A probe
                // inside the pill sees its padding box, not the painted border.
                let key=format!("badge:{oid}:{label}");
                div().relative().flex_shrink_0().child(badge)
                    .child(probe_commit_column(key)).into_any_element()
            }else{badge};
            badge
        }).collect()
    }

    pub(super) fn render_git_graph_viewport_row(
        &mut self, index: usize, row: &PreparedGitGraphRow, lane_count: usize,
        geometry:GraphRowGeometry, interactive:bool, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let oid = row.commit.oid.clone();
        let menu_subject = row.commit.subject.clone();
        let menu_oid = oid.clone();
        let is_merge = row.commit.parent_ids.len() > 1;
        let selected = self.git_graph_selected_commit.as_deref() == Some(oid.as_str());
        let is_anchor=self.current_graph_range_anchor(cx).is_some_and(|anchor|anchor.oid==oid);
        let generation = self.workspace_generation;
        let history_request = self.git_history_request;
        let budget=geometry.refs(row.labels.len(),is_anchor);
        let badge_limit=budget.visible;
        let hidden_labels = row.labels.len().saturating_sub(badge_limit);
        let overflow_menu = (interactive && hidden_labels > 0).then(|| Self::kit_git_graph_ref_overflow_menu(cx.entity().downgrade(), oid.clone(), Arc::clone(&row.labels), badge_limit, generation, self.git_history_request));
        let badges=self.render_graph_ref_badges(&row.commit.oid,&row.labels,badge_limit,budget.max_width,geometry.compact,false,interactive,cx);
        let subject=div().id(("git-graph-subject",index)).flex_1().min_w_0().truncate()
            .text_size(px(GRAPH_SUBJECT_FONT)).line_height(px(GRAPH_SUBJECT_LINE)).font_weight(gpui::FontWeight::NORMAL).text_color(rgb(TEXT))
            .tooltip({let detail=commit_metadata_tooltip(&row.commit);
                move |window,cx|gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(window,cx)})
            .child(row.commit.subject.clone());
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        let subject=if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){
            let oid=oid.clone();
            subject.relative().child(gpui::canvas(|bounds,_,_|bounds,move |bounds,_,_,_|{
                crate::native_git_graph_workbench_smoke::record_graph_subject(oid.clone(),bounds);
            }).absolute().top_0().left_0().w_full().h_full())
        }else{subject};
        let overflow=overflow_menu.map(|menu|{
            let button=Button::new(("git-center-ref-overflow",index)).small().ghost().w(px(REF_OVERFLOW_WIDTH)).h(px(22.)).p_0().flex_shrink_0()
                .label(format!("+{hidden_labels}")).tooltip("Show remaining references").dropdown_menu(menu);
            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
            if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){
                return crate::native_git_graph_workbench_smoke::probe_graph_overflow(oid.clone(),hidden_labels,button);
            }
            button.into_any_element()
        });
        let (background,hover)=graph_row_colors(row.is_head,selected,is_anchor);
        let item=div().id(("git-center-graph-commit", index))
            .h(px(ROW_HEIGHT)).flex_shrink_0().w_full().min_w_0()
            .flex().items_center().gap_1().pl_2().pr_3().when(interactive,|item|item.cursor_pointer())
            .when_some(background,|item,color|item.bg(rgb(color)))
            .relative().when(row.is_head,|item|item.child(head_row_accent(false,oid.clone())))
            .when(interactive,|item|item.hover(move |style| style.bg(rgb(hover))))
            .child(native_git_graph_ui::graph_lane_with_density(
                row.topology.clone(), lane_count, is_merge, row.is_head, geometry.rail,
            ))
            .child(div().flex_1().min_w_0().flex().items_center().gap_1().overflow_hidden()
                .when(cfg!(all(feature="workbench-graph-smoke",debug_assertions)) && std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"),
                    |column|column.relative().child(probe_commit_column(format!("column:{oid}"))))
                .when(geometry.anchor_chip(is_anchor),|item|item.child(native_components::status_tag("Base",ELEVATED,TEXT)))
                .children(badges)
                .when_some(overflow,|item,button|item.child(button))
                .when(!interactive && hidden_labels>0,|item|item.child(Button::new(("git-center-ref-overflow",index)).small().ghost().w(px(REF_OVERFLOW_WIDTH)).h(px(22.)).p_0().flex_shrink_0().label(format!("+{hidden_labels}")).disabled(true)))
                .child(subject))
            .when(geometry.author>0.,|entry|entry.child(center_meta_cell(row.commit.author.clone(),geometry.author)))
            .when(geometry.date>0.,|entry|entry.child(date_cell(relative_commit_time(row.commit.timestamp,chrono::Utc::now().timestamp()),geometry.date,oid.clone())))
            .when(geometry.hash>0.,|entry|entry.child(center_meta_cell(row.commit.short.clone(),geometry.hash)));
        if !interactive{return item.into_any_element();}
        item.on_click(cx.listener(move |this,event:&gpui::ClickEvent,_,cx| {
                this.select_graph_commit_row(oid.clone(),event.modifiers(),generation,history_request,cx);
            }))
            .context_menu(Self::kit_git_graph_commit_menu(
                cx.entity().downgrade(), GraphCommitTarget::commit(self, menu_oid, menu_subject), row.commit.parents,
            )).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ref_budget_reserves_subject_and_overflow_for_every_supported_lane_count(){
        for sidebar in [false,true]{
            for width in [180.,200.,240.,300.,315.,359.,400.,540.,699.,700.,1024.,1600.]{
                for lanes in 1..=12{
                    let g=GraphRowGeometry::new(width,lanes,sidebar);
                    assert!(g.pitch>=6. && g.pitch<=16.);
                    for count in [0,1,2,3,20,2337]{
                        for anchor in [false,true]{
                            let budget=g.refs(count,anchor);
                            assert!(budget.visible<=count);
                            let used=budget.visible as f32*(budget.max_width+REF_GAP)
                                +if count>budget.visible{REF_OVERFLOW_WIDTH+REF_GAP}else{0.}
                                +if g.anchor_chip(anchor){44.}else{0.};
                            // Below 180 logical pixels the window manager can
                            // squeeze the entire pane; never drop graph lanes.
                            assert!(used<=g.content+2., "{width}/{lanes}/{sidebar}/{count}/{anchor}: {used} > {}",g.content);
                            if width>=200.{
                                assert!(g.content-used>=if sidebar||width<260.{31.}else{63.},"no subject reserve {width}/{lanes}/{count}");
                            }
                        }
                    }
                }
            }
        }
        let wide=GraphRowGeometry::new(1200.,3,false);
        assert_eq!((wide.author,wide.date,wide.hash),(140.,88.,76.));
        let narrow=GraphRowGeometry::new(230.,12,false);
        assert_eq!((narrow.author,narrow.date,narrow.hash),(0.,0.,0.));
        assert_eq!(narrow.refs(20,false).visible,0);
    }

    #[test]
    fn compact_many_refs_prioritize_commit_subject() {
        for lanes in 1..=12 {
            let g=GraphRowGeometry::new(473.6,lanes,false);
            let budget=g.refs(21,false);
            let used=budget.visible as f32*(budget.max_width+REF_GAP)+REF_OVERFLOW_WIDTH+REF_GAP;
            assert!(g.content-used>=COMPACT_SUBJECT_PREFERRED-1., "{lanes}: {}",g.content-used);
            assert!(budget.visible>=1);
        }
        assert_eq!(GRAPH_SUBJECT_FONT,12.);
        assert_eq!(GRAPH_META_FONT,10.);
        assert!(GRAPH_META_LINE<GRAPH_SUBJECT_LINE && GRAPH_SUBJECT_LINE<ROW_HEIGHT);
    }

    #[test]
    fn ref_badge_colors_match_classic() {
        let green=native_git_graph_ui::REF_LOCAL_COLOR;
        let yellow=native_git_graph_ui::REF_TAG_COLOR;
        assert_eq!(ref_badge_colors(green,false,false),((green<<8)|0x24,(green<<8)|0xb8));
        assert_eq!(ref_badge_colors(green,true,false),((green<<8)|0x47,(ACCENT<<8)|0xff));
        assert_eq!(ref_badge_colors(green,false,true),((yellow<<8)|0x29,(yellow<<8)|0xff));
        assert_eq!(ref_badge_colors(green,true,true),((yellow<<8)|0x29,(ACCENT<<8)|0xff));
        assert!(REF_STAR_HEIGHT<=ROW_HEIGHT && REF_TAG_HEIGHT<REF_STAR_HEIGHT);
    }

    #[test]
    fn hover_does_not_replace_selection_or_compare_anchor() {
        assert_eq!(graph_row_colors(false,false,false),(None,ELEVATED));
        assert_eq!(graph_row_colors(true,false,false),(Some(HEAD_ROW_BACKGROUND),0x292929));
        for head in [false,true] {
            assert_eq!(graph_row_colors(head,true,false),(Some(ACTIVE),ACTIVE));
            assert_eq!(graph_row_colors(head,false,true),(Some(PANEL),PANEL));
            assert_eq!(graph_row_colors(head,true,true),(Some(PANEL),PANEL));
        }
    }

    #[test]
    fn head_outline_is_inside_row_and_does_not_shift_columns() {
        for (width,height) in [(473.6,28.),(1242.4,28.),(314.4,44.),(2.,28.)] {
            let row = gpui::Bounds::new(gpui::point(px(12.),px(30.)),gpui::size(px(width),px(height)));
            let [stripe,top,right,bottom] = head_outline_bounds(row);
            assert_eq!(stripe.size.width, px(3.).min(row.size.width));
            assert_eq!(stripe.size.height, row.size.height);
            assert_eq!(stripe.left(), row.left());
            assert_eq!(top.left(), stripe.right());
            assert_eq!(top.right(), row.right());
            assert_eq!(right.right(), row.right());
            assert_eq!(bottom.bottom(), row.bottom());
            assert_eq!(top.bottom(), right.top());
            assert_eq!(right.bottom(), bottom.top());
        }
    }

    #[test]
    fn tooltip_keeps_full_commit_identity_author_and_exact_local_time(){
        let row=GitCommitRow{oid:"1234567890abcdef1234567890abcdef12345678".into(),short:"1234567".into(),
            subject:"Full commit subject".into(),full_message:None,author:"Fixture author".into(),timestamp:1700000000,parents:0,parent_ids:vec![],labels:vec![]};
        let expected=chrono::DateTime::<chrono::Utc>::from_timestamp(row.timestamp,0).unwrap()
            .with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S %:z").to_string();
        assert_eq!(commit_metadata_tooltip(&row),format!("{}\n{}\n{}\n{}",row.subject,row.author,expected,row.oid));
    }

    #[test]
    fn commit_time_uses_stable_compact_units() {
        assert_eq!(relative_commit_time(100,100),"just now");
        assert_eq!(relative_commit_time(100,99),"just now");
        assert_eq!(relative_commit_time(100,159),"just now");
        assert_eq!(relative_commit_time(100,160),"1m ago");
        assert_eq!(relative_commit_time(100, 220), "2m ago");
        assert_eq!(relative_commit_time(100, 7300), "2h ago");
        assert_eq!(relative_commit_time(100, 172900), "2d ago");
        assert_eq!(relative_commit_time(0,864000),"10d ago");
        assert_eq!(relative_commit_time(0,2591999),"29d ago");
        let local_date=chrono::DateTime::<chrono::Utc>::from_timestamp(0,0).unwrap().with_timezone(&chrono::Local).format("%Y-%m-%d").to_string();
        assert_eq!(relative_commit_time(0,2592000),local_date);
    }
}
