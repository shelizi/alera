//! Viewport-only central Git Graph row rendering. Header and commits share
//! identical logical column geometry, including sparse search results.
use super::*;

const ROW_HEIGHT: f32 = 28.0;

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

pub(super) struct GitGraphViewCache {
    pub workspace_generation: u64,
    pub history_request: u64,
    pub visibility: GitMergedBranchVisibility,
    pub sparse_search: bool,
    pub prepared: Arc<PreparedGitGraph>,
    pub matching: Option<(String,Arc<Vec<usize>>)>,
}

fn relative_commit_time(timestamp: i64, now: i64) -> String {
    let age = now.saturating_sub(timestamp).max(0);
    match age {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m ago", age / 60),
        3600..=86399 => format!("{}h ago", age / 3600),
        86400..=604799 => format!("{}d ago", age / 86400),
        _ => chrono::DateTime::<chrono::Utc>::from_timestamp(timestamp, 0)
            .map(|date| date.format("%Y-%m-%d").to_string()).unwrap_or_else(|| "—".into()),
    }
}

fn meta_cell(label: impl Into<gpui::SharedString>, width: f32) -> impl IntoElement {
    div().w(px(width)).flex_shrink_0().min_w_0().truncate().text_xs()
        .text_color(rgb(MUTED)).child(label.into())
}

/// Shared width budget for the header, commit rows and boundary rails.
/// Inputs are logical pane widths after sidebar/split chrome is accounted for.
#[derive(Clone,Copy,Debug)]
pub(super) struct GraphRowGeometry{
    pub pitch:f32,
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
        let available=(width-24.).max(0.);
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
        let meta=if sidebar{0.}else{[author,date,hash].into_iter().filter(|w|*w>0.).map(|w|w+8.).sum()};
        Self{pitch,compact,author,date,hash,content:(body-meta).max(0.),width,sidebar}
    }

    fn anchor_chip(self,anchor:bool)->bool{anchor && self.content>=216. && !self.sidebar}

    fn refs(self,count:usize,anchor:bool)->RefBudget{
        let reserved=if self.sidebar{32.}else if self.width<260.{32.}else{64.};
        let available=(self.content-reserved-if self.anchor_chip(anchor){44.}else{0.}).max(0.);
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
        .flex().items_center().gap_2().px_2()
        .bg(rgb(PANEL)).border_b_1().border_color(rgb(BORDER))
        .child(meta_cell("Graph", native_git_graph_ui::center_graph_lane_width(lanes, geometry.pitch)))
        .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).child(if compact {"Commit"}else if cfg!(target_os="macos") {"Commit - Cmd+click two commits to compare"}else{"Commit - Ctrl+click two commits to compare"}))
        .when(geometry.author>0.,|row|row.child(meta_cell("Author",geometry.author)))
        .when(geometry.date>0.,|row|row.child(meta_cell("Date",geometry.date)))
        .when(geometry.hash>0.,|row|row.child(meta_cell("Hash",geometry.hash))).into_any_element()
}

impl Workbench {
    /// Central and sidebar use the same immutable history projection and
    /// matching-index allocation. Repaint/scroll do not rebuild topology.
    pub(super) fn prepared_git_graph_for_filter(&mut self,filter:&str,sparse:bool)->(Option<Arc<PreparedGitGraph>>,Arc<Vec<usize>>){
        let visibility=self.git_history_options.merged_visibility;
        let stale=self.git_graph_render_cache.as_ref().is_none_or(|cache|
            cache.workspace_generation!=self.workspace_generation || cache.history_request!=self.git_history_request
                || cache.visibility!=visibility || cache.sparse_search!=sparse);
        if stale {
            self.git_graph_render_cache=self.git_history.as_ref().map(|history|GitGraphViewCache{
                workspace_generation:self.workspace_generation,history_request:self.git_history_request,
                visibility,sparse_search:sparse,
                prepared:Arc::new(PreparedGitGraph::new(history,visibility,sparse)),
                matching:None,
            });
        }
        let Some(cache)=self.git_graph_render_cache.as_mut()else{return (None,Arc::new(Vec::new()));};
        if self.git_history_loading && sparse {return (Some(Arc::clone(&cache.prepared)),Arc::new(Vec::new()));}
        let key=if sparse{""}else{filter.trim()};
        if cache.matching.as_ref().is_none_or(|(previous,_)|previous!=key){
            cache.matching=Some((key.to_owned(),Arc::new(cache.prepared.matching_indices(&GitGraphSearch::parse(key),sparse))));
        }
        (Some(Arc::clone(&cache.prepared)),Arc::clone(&cache.matching.as_ref().unwrap().1))
    }

    /// Compact fixed-height commit rows, identical targets to central Graph.
    fn render_sidebar_git_commit(&mut self,index:usize,row:&PreparedGitGraphRow,lanes:usize,geometry:GraphRowGeometry,cx:&mut Context<Self>)->gpui::AnyElement {
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){
            crate::native_git_graph_workbench_smoke::record_sidebar_commit(index);
        }
        let oid=row.commit.oid.clone();
        let menu_oid=oid.clone();
        let generation=self.workspace_generation;
        let request=self.git_history_request;
        let anchor=self.current_graph_range_anchor(cx).is_some_and(|anchor|anchor.oid==oid);
        let selected=self.git_graph_selected_commit.as_deref()==Some(oid.as_str());
        let budget=geometry.refs(row.labels.len(),false);
        let badge_limit=budget.visible;
        let hidden=row.labels.len().saturating_sub(badge_limit);
        let overflow=(hidden>0).then(||Self::kit_git_graph_ref_overflow_menu(cx.entity().downgrade(),oid.clone(),row.labels[badge_limit..].to_vec(),generation,request));
        let badges=self.render_graph_ref_badges(&oid,&row.labels,badge_limit,budget.max_width,true,true,cx);
        div().id(("git-graph-commit",index)).h(px(44.)).w_full().min_w_0().flex_shrink_0()
            .flex().items_stretch().gap_2().px_2().cursor_pointer().text_xs()
            .when(selected || anchor,|item|item.bg(rgb(ACTIVE)))
            .when(!selected && !anchor && row.is_head,|item|item.bg(rgb(ELEVATED)))
            .hover(|style|style.bg(rgb(ACTIVE)))
            .child(native_git_graph_ui::graph_lane_stretched_compact(row.topology.clone(),lanes,row.commit.parent_ids.len()>1,row.is_head,geometry.pitch))
            .child(div().flex_1().min_w_0().flex().flex_col().justify_center().overflow_hidden()
                .child(div().flex().items_center().gap_1().h(px(18.)).min_w_0()
                    .when(anchor && geometry.content>=180.,|line|line.child(native_components::status_tag("Base",ELEVATED,TEXT)))
                    .child(div().flex_1().min_w_0().truncate().text_color(rgb(TEXT))
                        .when(row.is_head,|line|line.font_weight(gpui::FontWeight::SEMIBOLD))
                        .child(row.commit.subject.clone()))
                    .when(geometry.hash>0.,|line|line.child(meta_cell(row.commit.short.clone(),geometry.hash))))
                .child(div().flex().items_center().gap_1().h(px(24.)).min_w_0().overflow_hidden()
                    .children(badges)
                    .when_some(overflow,|line,menu|line.child(Button::new(("git-sidebar-ref-overflow",index)).small().ghost().w(px(REF_OVERFLOW_WIDTH)).h(px(22.)).p_0().flex_shrink_0().label(format!("+{hidden}")).tooltip("Show remaining references").dropdown_menu(menu)))
                    .child(div().flex_1().min_w_0().truncate().text_color(rgb(MUTED)).child(row.commit.author.clone()))))
            .on_click(cx.listener(move |view,event:&gpui::ClickEvent,_,cx|{
                if view.workspace_generation!=generation || view.git_history_request!=request || view.git_history_loading{return;}
                if view.git_history_tab_open && range_modifier(event.modifiers()){
                    view.select_graph_commit_row(oid.clone(),event.modifiers(),generation,request,cx);
                }else{view.preview_git_history(GitReadRequest::Commit(oid.clone()),cx);}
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
            self.git_sidebar_commit_filter=Some(identity);
            self.git_sidebar_commit_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
        }
        let (prepared,indices)=self.prepared_git_graph_for_filter(filter,sparse);
        let lanes=prepared.as_ref().map_or(1,|graph|graph.lane_count.max(1));
        let geometry=GraphRowGeometry::new(width,lanes,true);
        let working=self.render_graph_working_boundary(filter,lanes,geometry.pitch,true,cx);
        let note=if sparse{Some("Search results omit parent rails".into())}else{prepared.as_ref().and_then(|graph|graph.topology_error.as_ref().map(|error|format!("Topology unavailable: {error}")))};
        let boundaries=if self.git_history_loading{Vec::new()}else{self.git_history.as_ref().map(|history|history.tracking_boundaries(&self.git_history_options,filter)).unwrap_or_default()};
        let viewport=prepared.and_then(|graph|{
            let projection=GraphViewportProjection::new(indices,&graph,boundaries);
            let count=projection.len();
            if count==0{return None;}
            Some(gpui::uniform_list("git-sidebar-graph-virtual-commits",count,cx.processor(move |view,range:std::ops::Range<usize>,_,cx|{
                projection.viewport(range).filter_map(|entry|match entry{
                    GraphViewportEntry::Commit(index)=>graph.rows.get(index).map(|row|view.render_sidebar_git_commit(index,row,lanes,geometry,cx)),
                    GraphViewportEntry::Boundary{anchor,boundary}=>graph.rows.get(anchor).map(|row|view.render_graph_tracking_boundary(boundary,row.topology.clone(),lanes,geometry.pitch,true,cx)),
                }).collect::<Vec<_>>()
            })).track_scroll(&self.git_sidebar_commit_scroll).h(px(44.*count.min(4) as f32)).w_full().flex_shrink_0().into_any_element())
        });
        (Some(div().id("git-graph-commits").flex().flex_col().flex_shrink_0().w_full().min_w_0()
            .when_some(working,|body,row|body.child(row))
            .when_some(viewport,|body,list|body.child(list)).into_any_element()),note)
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
    pub(super) fn render_graph_ref_badges(&self,oid:&str,labels:&[String],limit:usize,max_width:f32,compact:bool,sidebar:bool,cx:&mut Context<Self>)->Vec<gpui::AnyElement>{
        labels.iter().take(limit).enumerate().map(|(label_index,label)| {
            let color = if label.starts_with("refs/remotes/") {
                native_git_graph_ui::REF_REMOTE_COLOR
            } else if label.starts_with("refs/tags/") {
                native_git_graph_ui::REF_TAG_COLOR
            } else { native_git_graph_ui::REF_LOCAL_COLOR };
            let display = label.strip_prefix("refs/tags/").or_else(|| label.strip_prefix("refs/remotes/"))
                .or_else(|| label.strip_prefix("refs/heads/")).unwrap_or(label);
            let limit = if sidebar { 16 } else if compact { 12 } else { 24 };
            let display = if display.chars().count() > limit {
                format!("{}…", display.chars().take(limit - 1).collect::<String>())
            } else { display.to_owned() };
            let key = label.strip_prefix("refs/heads/").unwrap_or(label).to_owned();
            let ref_target = GraphRefTarget::from_label(self,label,oid);
            let can_star = self.git_history_options.supports_shared_favorites() && !label.starts_with("refs/tags/") && ref_target.is_some();
            let favorite=self.git_history_options.graph_favorites().contains(&key);
            let star_target=ref_target.clone();
            let star_enabled = self.can_edit_graph_git_favorites() && !self.git_history_loading;
            let badge = div().id((if sidebar {"git-sidebar-ref-badge"}else{"git-center-ref-badge"},label_index)).flex().items_center().gap_1()
                .max_w(px(max_width)).min_w_0().flex_shrink_0()
                .px_1().rounded_sm().bg(rgb(ELEVATED)).text_xs().text_color(rgb(color))
                .tooltip({let full=label.clone();move |window,cx|gpui_kit::component::tooltip::Tooltip::new(full.clone()).build(window,cx)})
                .child(div().min_w_0().truncate().child(display))
                .when(can_star, |badge| {
                    let button=Button::new((if sidebar {"git-sidebar-ref-star"}else{"git-center-ref-star"},label_index)).small().ghost().w(px(20.)).h(px(20.)).p_0().flex_shrink_0()
                        .label(if favorite { "★" } else { "☆" }).selected(favorite)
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
                });
            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
            let badge=if sidebar && std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1") {
                let oid=oid.to_owned();let label=label.clone();
                badge.relative().child(gpui::canvas(|bounds,_,_|bounds,move |bounds,_,_,_|{
                    crate::native_git_graph_workbench_smoke::record_sidebar_badge(oid.clone(),label.clone(),bounds);
                }).absolute().top_0().left_0().w_full().h_full())
            }else{badge};
            if let Some(target) = ref_target {
                badge.context_menu(Self::kit_git_graph_ref_menu(cx.entity().downgrade(), target)).into_any_element()
            } else { badge.into_any_element() }
        }).collect()
    }

    pub(super) fn render_git_graph_viewport_row(
        &mut self, index: usize, row: &PreparedGitGraphRow, lane_count: usize,
        geometry:GraphRowGeometry, cx: &mut Context<Self>,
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
        let overflow_menu = (hidden_labels > 0).then(|| Self::kit_git_graph_ref_overflow_menu(cx.entity().downgrade(), oid.clone(), row.labels[badge_limit..].to_vec(), generation, self.git_history_request));
        let badges=self.render_graph_ref_badges(&row.commit.oid,&row.labels,badge_limit,budget.max_width,geometry.compact,false,cx);
        let subject=div().id(("git-graph-subject",index)).flex_1().min_w_0().truncate().text_sm().text_color(rgb(TEXT))
            .tooltip({let detail=format!("{}\n{} · {}\n{}",row.commit.subject,row.commit.author,relative_commit_time(row.commit.timestamp,chrono::Utc::now().timestamp()),row.commit.oid);
                move |window,cx|gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(window,cx)})
            .when(row.is_head,|subject|subject.font_weight(gpui::FontWeight::SEMIBOLD))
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
        div().id(("git-center-graph-commit", index))
            .h(px(ROW_HEIGHT)).flex_shrink_0().w_full().min_w_0()
            .flex().items_center().gap_2().px_2().cursor_pointer()
            .when(selected || is_anchor, |item| item.bg(rgb(ACTIVE)))
            .when(!selected && !is_anchor && row.is_head, |item| item.bg(rgb(ELEVATED)))
            .hover(|style| style.bg(rgb(ACTIVE)))
            .child(native_git_graph_ui::graph_lane_with_density(
                row.topology.clone(), lane_count, is_merge, row.is_head, geometry.pitch,
            ))
            .child(div().flex_1().min_w_0().flex().items_center().gap_1().overflow_hidden()
                .when(geometry.anchor_chip(is_anchor),|item|item.child(native_components::status_tag("Base",ELEVATED,TEXT)))
                .children(badges)
                .when_some(overflow,|item,button|item.child(button))
                .child(subject))
            .when(geometry.author>0.,|entry|entry.child(meta_cell(row.commit.author.clone(),geometry.author)))
            .when(geometry.date>0.,|entry|entry.child(meta_cell(relative_commit_time(row.commit.timestamp,chrono::Utc::now().timestamp()),geometry.date)))
            .when(geometry.hash>0.,|entry|entry.child(meta_cell(row.commit.short.clone(),geometry.hash)))
            .on_click(cx.listener(move |this,event:&gpui::ClickEvent,_,cx| {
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
    fn commit_time_uses_stable_compact_units() {
        assert_eq!(relative_commit_time(100, 100), "now");
        assert_eq!(relative_commit_time(100, 220), "2m ago");
        assert_eq!(relative_commit_time(100, 7300), "2h ago");
        assert_eq!(relative_commit_time(100, 172900), "2d ago");
        assert_eq!(relative_commit_time(0, 864000), "1970-01-01");
    }
}
